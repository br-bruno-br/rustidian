//! O servidor MCP (Model Context Protocol) do `nota` (H3b e H4 do plano headless): o Claude de
//! outro aparelho consulta o cofre e, com permissão, escreve nele.
//!
//! **Permissão**: cada pedido chega com `escrita` (o token do HTTP foi criado com `--escrita`, ou o
//! `nota mcp` foi chamado com `--escrita`). Sem ela, `tools/list` só mostra as cinco ferramentas
//! de leitura e chamar `criar`, `editar` ou `acrescentar` volta como `isError` com uma mensagem
//! clara (e nada é gravado). Com ela entram as três de escrita, que chamam `escrita.rs`: a mesma
//! camada da CLI, com as mesmas regras (só `.md`, dentro do cofre, 1 MB, atômica, CRLF mantido) e
//! o `editar` com versão: se a nota mudou desde o `ler`, volta o conflito com a versão atual e
//! NADA é gravado. O pedido todo tem o teto de 64 KB do transporte, então por aqui o texto cabe em
//! algo um pouco abaixo disso; o 1 MB vale para a CLI.
//!
//! Um único despachante JSON-RPC 2.0 ([`tratar`]) serve os dois transportes:
//! - `POST /mcp` no servidor do `--http` (`http.rs`): autenticação, `Origin`, tipo do corpo e
//!   limite de 64 KB ficam lá; a resposta é `application/json`, sem SSE.
//! - `nota mcp` por stdio ([`rodar_stdio`]): uma mensagem JSON por linha, sobre o cofre local e sem
//!   token (é um processo local). O stdout só tem JSON-RPC; avisos vão para o stderr.
//!
//! As ferramentas não repetem a lógica das rotas `/v1/*`: cada uma vira os mesmos parâmetros da
//! rota e chama `Nucleo::rota`, então a busca, a leitura e a recusa de caminho fora do cofre são
//! as mesmas. Um erro da ferramenta (nota inexistente, caminho recusado) volta como `isError`
//! dentro do resultado, como pede a especificação; só o que é do protocolo vira erro JSON-RPC.
//!
//! O servidor não guarda sessão: `initialize` só negocia a versão e cada pedido vale sozinho. Nada
//! do corpo dos pedidos nem do token vai para log.

use std::collections::HashMap;
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::escrita;
use super::http::{FonteDoEstado, Nucleo};
use super::servico::{EstadoServico, contar_notas};
use super::uso_errado;
use crate::index_photo::IndexPhoto;

/// As versões do protocolo que sabemos falar, da mais nova para a mais antiga.
const VERSOES: [&str; 2] = ["2025-06-18", "2025-03-26"];

/// O maior pedido aceito por linha no stdio (o mesmo teto do corpo do HTTP).
const MAIOR_LINHA: usize = 64 * 1024;

const INSTRUCOES_SO_LEITURA: &str = "Consulta somente leitura a um cofre de notas em Markdown (compatível com o Obsidian). \
Use buscar para achar notas (aceita tag:, path:, file:, content:, OR, - e /regex/), ler para abrir \
uma nota pelo caminho ou pelo nome, listar para ver as notas de uma pasta ou tag, backlinks para ver \
quem linka para uma nota e estado para saber se a sincronização está em dia. Nenhuma ferramenta \
escreve no cofre: este acesso é somente leitura.";

const INSTRUCOES_COM_ESCRITA: &str = "Acesso de leitura e escrita a um cofre de notas em Markdown (compatível com o Obsidian). \
Ler: buscar (aceita tag:, path:, file:, content:, OR, - e /regex/), ler (pelo caminho ou pelo nome; \
devolve a versao), listar, backlinks e estado. Escrever, só em notas .md fora das pastas ocultas: \
criar (nota nova; falha se já existe), acrescentar (põe texto no fim e cria a nota se faltar; é o mais \
seguro, não pede versao) e editar (troca o texto inteiro). Para editar: 1) ler a nota e guardar a \
versao; 2) mandar o texto COMPLETO novo com essa versao; 3) se voltar conflito, a nota mudou desde a \
leitura e nada foi gravado: ler de novo, refazer a edição sobre o texto novo e mandar com a versao nova. \
Nunca invente a versao.";

/// O que fazer com a resposta de uma mensagem.
pub(super) enum Retorno {
    /// Notificação (ou resposta de cliente): nada a responder (HTTP 202).
    Nenhum,
    /// Resposta JSON-RPC a um pedido, de sucesso ou de erro (HTTP 200).
    Resposta(String),
    /// A mensagem nem chegou a ser um pedido (JSON quebrado, lote, sem `id` válido): o erro vai com
    /// `id` nulo (HTTP 400).
    Invalida(String),
}

/// Trata uma mensagem JSON-RPC inteira (o corpo do POST ou uma linha do stdio). `escrita`: quem
/// pede pode usar as ferramentas que escrevem no cofre.
pub(super) fn tratar(corpo: &[u8], nucleo: &Nucleo, escrita: bool) -> Retorno {
    let mensagem: Value = match serde_json::from_slice(corpo) {
        Ok(mensagem) => mensagem,
        Err(_) => return falha(&Value::Null, -32700, "JSON inválido."),
    };
    let objeto = match mensagem {
        Value::Object(objeto) => objeto,
        Value::Array(_) => {
            return falha(
                &Value::Null,
                -32600,
                "Lote (array) não é aceito: mande uma mensagem por pedido.",
            );
        }
        _ => {
            return falha(
                &Value::Null,
                -32600,
                "A mensagem precisa ser um objeto JSON-RPC.",
            );
        }
    };
    // O `id` do MCP é número ou texto, nunca nulo.
    let id = match objeto.get("id") {
        None => None,
        Some(id) if id.is_number() || id.is_string() => Some(id.clone()),
        Some(_) => {
            return falha(
                &Value::Null,
                -32600,
                "O id precisa ser um número ou um texto.",
            );
        }
    };
    let id_da_resposta = id.clone().unwrap_or(Value::Null);
    if objeto.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return falha(&id_da_resposta, -32600, "Falta \"jsonrpc\": \"2.0\".");
    }
    let metodo = match objeto.get("method") {
        Some(Value::String(metodo)) => metodo.as_str(),
        // A resposta de um cliente a um pedido do servidor (nunca fazemos um): só se engole.
        None if objeto.contains_key("result") || objeto.contains_key("error") => {
            return Retorno::Nenhum;
        }
        _ => return falha(&id_da_resposta, -32600, "Falta o método."),
    };
    // Sem id é notificação: `notifications/initialized` e qualquer outra são só engolidas.
    let Some(id) = id else {
        return Retorno::Nenhum;
    };
    let resultado = match metodo {
        "initialize" => inicializar(objeto.get("params"), escrita),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": ferramentas(escrita) })),
        "tools/call" => chamar(objeto.get("params"), nucleo, escrita),
        _ => Err((
            -32601,
            format!(
                "Método desconhecido: {}.",
                metodo.chars().take(80).collect::<String>()
            ),
        )),
    };
    Retorno::Resposta(match resultado {
        Ok(resultado) => json!({ "jsonrpc": "2.0", "id": id, "result": resultado }).to_string(),
        Err((codigo, mensagem)) => erro_json(&id, codigo, &mensagem),
    })
}

fn erro_json(id: &Value, codigo: i32, mensagem: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": codigo, "message": mensagem } })
        .to_string()
}

/// Um erro que ainda tem `id` para voltar é uma resposta normal; sem `id`, é inválida.
fn falha(id: &Value, codigo: i32, mensagem: &str) -> Retorno {
    let corpo = erro_json(id, codigo, mensagem);
    if id.is_null() {
        Retorno::Invalida(corpo)
    } else {
        Retorno::Resposta(corpo)
    }
}

type Erro = (i32, String);

fn inicializar(params: Option<&Value>, escrita: bool) -> Result<Value, Erro> {
    let pedida = params
        .and_then(|params| params.get("protocolVersion"))
        .and_then(Value::as_str)
        .ok_or((
            -32602,
            "initialize pede params.protocolVersion (um texto).".to_owned(),
        ))?;
    // A mesma versão, se a conhecemos; senão a mais nova (o cliente decide se aceita).
    let versao = VERSOES
        .iter()
        .find(|versao| **versao == pedida)
        .unwrap_or(&VERSOES[0]);
    Ok(json!({
        "protocolVersion": versao,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": "rustidian-nota", "version": env!("CARGO_PKG_VERSION") },
        "instructions": if escrita { INSTRUCOES_COM_ESCRITA } else { INSTRUCOES_SO_LEITURA },
    }))
}

/// As ferramentas que `tools/list` mostra: as cinco de leitura e, para quem escreve, as três de
/// escrita.
fn ferramentas(escrita: bool) -> Value {
    let mut lista = ferramentas_de_leitura();
    if escrita && let Value::Array(lista) = &mut lista {
        lista.extend(ferramentas_de_escrita());
    }
    lista
}

fn ferramentas_de_escrita() -> Vec<Value> {
    // Não apagam nada que já estava lá sem a versão certa: nenhuma é "destrutiva".
    let anotacoes =
        json!({ "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false });
    vec![
        json!({
            "name": "criar",
            "description": "Cria uma nota nova no cofre. Falha se o arquivo já existir (nunca sobrescreve): para mudar uma nota que existe use editar ou acrescentar. Só notas .md dentro do cofre (sem .., caminho absoluto nem pastas ocultas como .obsidian); as pastas que faltam são criadas. Devolve caminho, versao (use-a para editar) e criada.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "caminho": { "type": "string", "description": "Onde criar, dentro do cofre, por exemplo: ideias/Café novo. O .md é acrescentado se faltar." },
                    "texto": { "type": "string", "description": "O texto inteiro da nota, em Markdown (até 1 MB, e o pedido todo cabe em 64 KB)." }
                },
                "required": ["caminho", "texto"]
            },
            "annotations": anotacoes,
        }),
        json!({
            "name": "editar",
            "description": "Troca o texto inteiro de uma nota que já existe, sem perder o que outra pessoa ou aparelho escreveu. Fluxo: 1) use ler e guarde o campo versao; 2) mande aqui o texto COMPLETO novo (não um trecho) com essa versao; 3) se voltar conflito, a nota mudou depois da sua leitura e NADA foi gravado: use ler de novo, refaça a edição sobre o texto novo e envie com a versao nova. O fim de linha (CRLF ou LF) da nota é mantido. Devolve caminho e a nova versao. Para só adicionar ao fim, acrescentar é mais simples.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "caminho": { "type": "string", "description": "A nota a editar (dentro do cofre, com ou sem .md)." },
                    "texto": { "type": "string", "description": "O texto completo novo da nota (até 1 MB, e o pedido todo cabe em 64 KB)." },
                    "versao": { "type": "string", "description": "O campo versao que ler devolveu para esta nota (um SHA-256 em hexadecimal). Sem a versão certa a edição vira conflito." }
                },
                "required": ["caminho", "texto", "versao"]
            },
            "annotations": anotacoes,
        }),
        json!({
            "name": "acrescentar",
            "description": "Acrescenta texto ao fim de uma nota, com uma quebra de linha entre o que havia e o texto novo, e cria a nota se ela não existir. Não pede versao: acrescentar ao fim não apaga o que já estava lá. É o jeito certo de anotar uma ideia ou um item numa nota existente. Devolve caminho, versao e criada.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "caminho": { "type": "string", "description": "A nota, dentro do cofre, com ou sem .md; criada se faltar." },
                    "texto": { "type": "string", "description": "O texto a acrescentar (até 1 MB, e o pedido todo cabe em 64 KB)." }
                },
                "required": ["caminho", "texto"]
            },
            "annotations": anotacoes,
        }),
    ]
}

fn ferramentas_de_leitura() -> Value {
    let so_leitura = json!({ "readOnlyHint": true, "openWorldHint": false });
    json!([
        {
            "name": "buscar",
            "description": "Busca notas no cofre inteiro com a linguagem de busca do app (tag:, path:, file:, content:, line:, [propriedade:valor], OR, -, parênteses, /regex/). Devolve uma lista JSON com caminho, título, linha e trecho de cada nota achada.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "consulta": { "type": "string", "description": "O que buscar, por exemplo: cafeteira, tag:projeto ou path:projetos OR file:inicio." },
                    "limite": { "type": "integer", "minimum": 1, "description": "No máximo quantos resultados (padrão 50)." }
                },
                "required": ["consulta"]
            },
            "annotations": so_leitura,
        },
        {
            "name": "ler",
            "description": "Lê uma nota do cofre. Devolve um objeto JSON com caminho, título, tags, apelidos, o texto exato da nota e a versao (o SHA-256 do arquivo, que o editar pede de volta).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "caminho": { "type": "string", "description": "O caminho da nota dentro do cofre, com ou sem .md (projetos/Projeto Alfa), ou só o nome, como um [[link]]. Caminhos que saem do cofre são recusados." }
                },
                "required": ["caminho"]
            },
            "annotations": so_leitura,
        },
        {
            "name": "listar",
            "description": "Lista as notas do cofre, com caminho, título, tags e apelidos. Pode filtrar por pasta e por tag.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "pasta": { "type": "string", "description": "Só as notas dessa pasta do cofre (e das subpastas), por exemplo: projetos." },
                    "tag": { "type": "string", "description": "Só as notas com essa tag; a tag pai inclui as filhas (cozinha alcança cozinha/doce)." },
                    "limite": { "type": "integer", "minimum": 1, "description": "No máximo quantas notas (padrão 10000)." }
                }
            },
            "annotations": so_leitura,
        },
        {
            "name": "backlinks",
            "description": "Mostra quais notas linkam para uma nota, com a linha e o trecho de cada link.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "caminho": { "type": "string", "description": "A nota que recebe os links: caminho dentro do cofre, com ou sem .md, ou só o nome." },
                    "limite": { "type": "integer", "minimum": 1, "description": "No máximo quantos links (padrão 1000)." }
                },
                "required": ["caminho"]
            },
            "annotations": so_leitura,
        },
        {
            "name": "estado",
            "description": "O estado do serviço do cofre: trancado ou destravado, fase e último ciclo da sincronização, erros, conflitos e número de notas.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": so_leitura,
        }
    ])
}

/// O resultado de uma ferramenta: um texto, com `isError` se deu errado.
fn resultado(texto: String, erro: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": texto }], "isError": erro })
}

/// `tools/call`: confere os argumentos (o que for do protocolo vira -32602), vira os parâmetros
/// da rota `/v1/*` equivalente e roda a rota. As ferramentas de escrita vão para `gravar_no_cofre`.
fn chamar(params: Option<&Value>, nucleo: &Nucleo, escrita: bool) -> Result<Value, Erro> {
    let ruim = |mensagem: String| (-32602, mensagem);
    let Some(Value::Object(params)) = params else {
        return Err(ruim("tools/call pede params com name e arguments.".into()));
    };
    let Some(Value::String(nome)) = params.get("name") else {
        return Err(ruim("tools/call pede params.name (um texto).".into()));
    };
    let vazio = Map::new();
    let argumentos = match params.get("arguments") {
        None | Some(Value::Null) => &vazio,
        Some(Value::Object(argumentos)) => argumentos,
        Some(_) => return Err(ruim("params.arguments precisa ser um objeto.".into())),
    };
    if matches!(nome.as_str(), "criar" | "editar" | "acrescentar") {
        if !escrita {
            // Antes de olhar os argumentos: quem só lê não aprende nada sobre a escrita.
            return Ok(resultado(
                "Esta ferramenta escreve no cofre e este acesso é somente leitura: nada foi gravado. Para escrever, crie o token com `nota http-token novo --nome <aparelho> --escrita` (ou rode `nota mcp --escrita`, no stdio).".into(),
                true,
            ));
        }
        return gravar_no_cofre(nome, argumentos, nucleo);
    }
    let mut parametros: HashMap<String, String> = HashMap::new();
    let rota = match nome.as_str() {
        "buscar" => {
            parametros.insert(
                "q".into(),
                texto(argumentos, "consulta", true)?.unwrap_or_default(),
            );
            limite(argumentos, &mut parametros)?;
            "/v1/buscar"
        }
        "ler" => {
            parametros.insert(
                "caminho".into(),
                texto(argumentos, "caminho", true)?.unwrap_or_default(),
            );
            "/v1/ler"
        }
        "backlinks" => {
            parametros.insert(
                "caminho".into(),
                texto(argumentos, "caminho", true)?.unwrap_or_default(),
            );
            limite(argumentos, &mut parametros)?;
            "/v1/backlinks"
        }
        "listar" => {
            for nome in ["pasta", "tag"] {
                if let Some(valor) = texto(argumentos, nome, false)? {
                    parametros.insert(nome.into(), valor);
                }
            }
            limite(argumentos, &mut parametros)?;
            "/v1/listar"
        }
        "estado" => "/v1/estado",
        _ => {
            let nome: String = nome.chars().take(80).collect();
            return Err(ruim(format!("Ferramenta desconhecida: {nome}.")));
        }
    };
    let resposta = match nucleo.rota(rota, &parametros) {
        Ok(resposta) | Err(resposta) => resposta,
    };
    let deu_certo = resposta.codigo == 200;
    let texto = if deu_certo {
        resposta.corpo
    } else {
        // A rota diz o erro como {"erro": "..."}: o modelo só precisa da frase.
        serde_json::from_str::<Value>(&resposta.corpo)
            .ok()
            .and_then(|corpo| corpo.get("erro").and_then(Value::as_str).map(str::to_owned))
            .unwrap_or(resposta.corpo)
    };
    Ok(resultado(texto, !deu_certo))
}

/// `criar`, `editar` e `acrescentar`: chamam `escrita.rs` e, gravado ou não, soltam o índice (o
/// `ler` seguinte já vê a nota nova). Recusa, falha e conflito voltam como `isError`; no conflito o
/// texto é um objeto JSON com `conflito`, `versao_atual` e a `mensagem`.
fn gravar_no_cofre(
    nome: &str,
    argumentos: &Map<String, Value>,
    nucleo: &Nucleo,
) -> Result<Value, Erro> {
    let caminho = texto(argumentos, "caminho", true)?.unwrap_or_default();
    let conteudo = texto(argumentos, "texto", true)?.unwrap_or_default();
    let feito = match nome {
        "criar" => escrita::criar(nucleo.cofre(), &caminho, &conteudo),
        "acrescentar" => escrita::acrescentar(nucleo.cofre(), &caminho, &conteudo),
        _ => {
            let versao = texto(argumentos, "versao", true)?.unwrap_or_default();
            escrita::editar(nucleo.cofre(), &caminho, &conteudo, &versao)
        }
    };
    nucleo.invalidar_indice();
    Ok(match feito {
        Ok(gravada) => resultado(gravada.json().to_string(), false),
        Err(erro) => match erro.conflito_json() {
            Some(conflito) => resultado(conflito.to_string(), true),
            None => resultado(erro.mensagem(), true),
        },
    })
}

/// Um argumento de texto. Faltando um obrigatório ou com outro tipo, é erro de parâmetro.
fn texto(
    argumentos: &Map<String, Value>,
    nome: &str,
    obrigatorio: bool,
) -> Result<Option<String>, Erro> {
    match argumentos.get(nome) {
        None | Some(Value::Null) if !obrigatorio => Ok(None),
        None | Some(Value::Null) => Err((-32602, format!("Falta o argumento {nome}."))),
        Some(Value::String(valor)) => Ok(Some(valor.clone())),
        Some(_) => Err((-32602, format!("O argumento {nome} precisa ser um texto."))),
    }
}

/// O argumento `limite` (um inteiro; o zero e o teto são decididos pela rota).
fn limite(
    argumentos: &Map<String, Value>,
    parametros: &mut HashMap<String, String>,
) -> Result<(), Erro> {
    match argumentos.get("limite") {
        None | Some(Value::Null) => Ok(()),
        Some(valor) => match valor.as_u64() {
            Some(limite) => {
                parametros.insert("limite".into(), limite.to_string());
                Ok(())
            }
            None => Err((
                -32602,
                "O argumento limite precisa ser um número inteiro maior que zero.".into(),
            )),
        },
    }
}

// ---------------------------------------------------------------------------------------------
// stdio
// ---------------------------------------------------------------------------------------------

/// `nota mcp`: lê o stdin e escreve o stdout até o stdin fechar. Sem serviço de sincronização
/// por trás: o `estado` diz que é um processo local. Só escreve no cofre com `escrita`
/// (`nota mcp --escrita`).
pub(super) fn executar_stdio(cofre: &Path, sem_foto: bool, escrita: bool) -> super::Saida {
    if !cofre.is_dir() {
        return uso_errado(&format!(
            "O cofre \"{}\" não é uma pasta que existe.",
            cofre.display()
        ));
    }
    let raiz = cofre.to_path_buf();
    let fonte: FonteDoEstado = Arc::new(move || EstadoServico {
        destravado: false,
        fase: "local (sem serviço de sincronização)".into(),
        notas: contar_notas(&raiz),
        token: "nenhum".into(),
        ..EstadoServico::default()
    });
    let foto = if sem_foto {
        IndexPhoto::Off
    } else {
        IndexPhoto::Auto
    };
    let nucleo = Nucleo::novo(cofre.to_path_buf(), foto, fonte);
    eprintln!("nota mcp: pronto, lendo pedidos JSON-RPC do stdin (uma mensagem por linha).");
    let stdin = io::stdin();
    let stdout = io::stdout();
    match rodar_stdio(&nucleo, stdin.lock(), stdout.lock(), escrita) {
        Ok(()) => super::Saida::default(),
        // Um pipe fechado do outro lado é o fim normal da conversa.
        Err(erro) if erro.kind() == io::ErrorKind::BrokenPipe => super::Saida::default(),
        Err(erro) => super::Saida {
            codigo: 1,
            stdout: String::new(),
            stderr: format!("nota: o stdio do MCP falhou: {erro}\n"),
        },
    }
}

/// O laço do stdio: uma mensagem por linha, uma resposta por linha (notificações não têm).
fn rodar_stdio(
    nucleo: &Nucleo,
    mut entrada: impl BufRead,
    mut saida: impl Write,
    escrita: bool,
) -> io::Result<()> {
    let mut linha: Vec<u8> = Vec::new();
    loop {
        linha.clear();
        let lidos = (&mut entrada)
            .take(MAIOR_LINHA as u64 + 1)
            .read_until(b'\n', &mut linha)?;
        if lidos == 0 {
            return Ok(());
        }
        if !linha.ends_with(b"\n") && linha.len() > MAIOR_LINHA {
            // Linha enorme: responde, joga fora o resto dela e segue.
            escrever(
                &mut saida,
                &erro_json(
                    &Value::Null,
                    -32600,
                    "Mensagem grande demais (o limite é 64 KB).",
                ),
            )?;
            descartar_ate_a_quebra(&mut entrada)?;
            continue;
        }
        let texto = linha.trim_ascii();
        if texto.is_empty() {
            continue;
        }
        match tratar(texto, nucleo, escrita) {
            Retorno::Nenhum => {}
            Retorno::Resposta(corpo) | Retorno::Invalida(corpo) => escrever(&mut saida, &corpo)?,
        }
    }
}

fn escrever(saida: &mut impl Write, corpo: &str) -> io::Result<()> {
    saida.write_all(corpo.as_bytes())?;
    saida.write_all(b"\n")?;
    saida.flush()
}

fn descartar_ate_a_quebra(entrada: &mut impl BufRead) -> io::Result<()> {
    loop {
        let (usados, achou) = {
            let bloco = entrada.fill_buf()?;
            if bloco.is_empty() {
                return Ok(());
            }
            match bloco.iter().position(|&byte| byte == b'\n') {
                Some(posicao) => (posicao + 1, true),
                None => (bloco.len(), false),
            }
        };
        entrada.consume(usados);
        if achou {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn nucleo() -> Nucleo {
        let dir = std::env::temp_dir();
        Nucleo::novo(dir, IndexPhoto::Off, Arc::new(EstadoServico::default))
    }

    fn resposta(corpo: &str) -> Value {
        match tratar(corpo.as_bytes(), &nucleo(), false) {
            Retorno::Resposta(texto) | Retorno::Invalida(texto) => {
                serde_json::from_str(&texto).unwrap()
            }
            Retorno::Nenhum => Value::Null,
        }
    }

    #[test]
    fn a_negociacao_da_versao_cai_na_mais_nova() {
        for (pedida, esperada) in [
            ("2025-06-18", "2025-06-18"),
            ("2025-03-26", "2025-03-26"),
            ("2024-11-05", "2025-06-18"),
        ] {
            let r = resposta(&format!(
                r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"{pedida}"}}}}"#
            ));
            assert_eq!(r["result"]["protocolVersion"], esperada);
        }
    }

    #[test]
    fn o_id_volta_igual_e_notificacao_nao_responde() {
        let r = resposta(r#"{"jsonrpc":"2.0","id":"a","method":"ping"}"#);
        assert_eq!(r["id"], "a");
        assert!(resposta(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_null());
    }

    #[test]
    fn erros_de_protocolo_tem_codigo() {
        assert_eq!(resposta("{")["error"]["code"], -32700);
        assert_eq!(resposta("[]")["error"]["code"], -32600);
        assert_eq!(
            resposta(r#"{"jsonrpc":"2.0","id":1,"method":"x"}"#)["error"]["code"],
            -32601
        );
    }

    #[test]
    fn as_cinco_ferramentas_tem_nome_e_esquema() {
        let lista = ferramentas(false);
        let nomes: Vec<&str> = lista
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap())
            .collect();
        assert_eq!(nomes, ["buscar", "ler", "listar", "backlinks", "estado"]);
        let com_escrita = ferramentas(true);
        let nomes: Vec<&str> = com_escrita
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            nomes,
            [
                "buscar",
                "ler",
                "listar",
                "backlinks",
                "estado",
                "criar",
                "editar",
                "acrescentar"
            ]
        );
    }

    #[test]
    fn as_instrucoes_cabem_e_cada_uma_diz_o_que_vale() {
        assert!(INSTRUCOES_SO_LEITURA.len() < 1500 && INSTRUCOES_COM_ESCRITA.len() < 1500);
        assert!(!INSTRUCOES_SO_LEITURA.contains("acrescentar"));
        assert!(INSTRUCOES_COM_ESCRITA.contains("versao"));
    }

    #[test]
    fn o_laco_do_stdio_pula_linhas_vazias_e_recusa_linha_enorme() {
        let mut entrada = Vec::new();
        entrada.extend_from_slice(b"\n  \n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n");
        entrada.extend_from_slice(&vec![b'x'; MAIOR_LINHA + 10]);
        entrada.extend_from_slice(b"\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}");
        let mut saida = Vec::new();
        rodar_stdio(&nucleo(), io::Cursor::new(entrada), &mut saida, false).unwrap();
        let linhas: Vec<Value> = String::from_utf8(saida)
            .unwrap()
            .lines()
            .map(|linha| serde_json::from_str(linha).unwrap())
            .collect();
        assert_eq!(linhas.len(), 3);
        assert_eq!(linhas[0]["id"], 1);
        assert_eq!(linhas[1]["error"]["code"], -32600);
        // A última linha, sem quebra no fim, também é atendida.
        assert_eq!(linhas[2]["id"], 2);
    }
}
