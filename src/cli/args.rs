//! Leitura dos argumentos do `nota`, à mão (sem crate de CLI): o subcomando, o texto livre e
//! as opções, que podem vir em qualquer posição.

/// Texto de ajuda do `nota --ajuda`.
pub const AJUDA: &str = "\
nota: lê e escreve num cofre de notas em pasta (compatível com o Obsidian), sem tela.

Uso: nota <comando> [texto...] [opções]

Comandos:
  buscar <texto>       busca no cofre inteiro, com a linguagem de busca do app
                       (tag:, path:, file:, content:, line:, [propriedade:valor], OR, -, parênteses, /regex/);
                       mostra caminho, linha e trecho
  ler <nota>           imprime a nota; <nota> é o caminho (com ou sem .md) ou o nome, como um [[link]]
  listar               lista as notas (filtros: --pasta, --tag)
  backlinks <nota>     quem linka para a nota, com a linha
  mencoes <nota>       menções sem link ao título ou apelido da nota
  consulta <expressão> as notas que casam com a expressão (a mesma linguagem de buscar)

Escrita (só notas .md, dentro do cofre, fora das pastas ocultas; grava direto em --cofre):
  criar <caminho>      cria a nota com o texto (--texto T ou stdin); falha se o arquivo já existe
  editar <caminho> --versao <V>
                       troca o texto inteiro, só se <V> (o campo \"versao\" de `nota ler --json`,
                       o SHA-256 do arquivo) ainda for a versão do arquivo: senão sai com 3 (conflito),
                       diz a versão atual e NÃO grava; leia de novo, refaça e envie com a versão nova
  acrescentar <caminho>
                       acrescenta o texto ao fim (com uma quebra de linha entre o que havia e o novo)
                       e cria a nota se faltar; não pede versão
                       O caminho sem extensão ganha .md; o texto vai até 1 MB; o CRLF ou LF do arquivo
                       é mantido; a gravação é atômica (temporário na mesma pasta e rename). Com --json
                       a saída tem caminho, versao, criada e bytes.

Sincronização (o aparelho headless; a chave do cofre só fica na memória do serviço):
  conectar             primeiro pareamento: --servidor <URL> --token-arquivo <arquivo> [--aparelho <nome>];
                       lê a frase-senha do stdin, prova que ela abre a chave e NÃO guarda a chave nem
                       o token (diz como entregar o token ao serviço com systemd-creds)
  servico              o processo de longa duração (systemd): sobe trancado, destrava pelo canal local,
                       sincroniza e vigia a pasta; sai limpo com SIGTERM ou Ctrl+C.
                       O token vem de $CREDENTIALS_DIRECTORY/nota-token (LoadCredentialEncrypted=
                       nota-token no unit) ou, para teste, de --token-arquivo. Se o systemd também
                       entrega a credencial nota-frase (a frase-senha cifrada com systemd-creds), o
                       serviço destrava sozinho ao subir; frase errada: segue trancado e avisa no log
  destravar            lê a frase-senha do stdin e a manda ao serviço, que guarda a chave na memória
  trancar              o serviço esquece a chave e para de sincronizar
  estado               trancado ou destravado, último ciclo, erros, conflitos e número de notas (--json)

HTTP somente leitura (para os outros aparelhos da Tailscale consultarem o cofre; a escrita vem depois):
  servico --http <IP:PORTA>
                       liga o HTTP dentro do serviço. Só o IP da Tailscale deste computador
                       (100.64.0.0/10 ou fd7a:115c:a1e0::/48) ou 127.0.0.1/::1; 0.0.0.0 e :: são
                       recusados. Rotas GET, em JSON, com \"Authorization: Bearer <token>\":
                       /v1/estado, /v1/buscar?q=&limite=, /v1/ler?caminho=, /v1/listar?pasta=&tag=&limite=,
                       /v1/backlinks?caminho=&limite=. Funciona com o serviço trancado.
                       Também POST /mcp: o servidor MCP (JSON-RPC 2.0 em application/json) com as
                       ferramentas buscar, ler, listar, backlinks e estado, só de leitura e com o
                       mesmo token. Para o Claude Code de outro aparelho:
                       claude mcp add --transport http rustidian http://IP:PORTA/mcp --header \"Authorization: Bearer <token>\"
  http-token novo --nome <aparelho> [--escrita]
                       gera o token deste aparelho e o mostra UMA vez; só o hash fica em
                       http-tokens.json, na pasta de estado (--estado). Nasce SOMENTE LEITURA; com
                       --escrita o token também usa as ferramentas criar, editar e acrescentar do
                       MCP (as rotas /v1/* continuam só de leitura)
  http-token listar    nomes, datas e se o token escreve (--json); nunca o hash
  http-token revogar --nome <aparelho>
                       apaga o token; o serviço deixa de aceitá-lo na hora

MCP local, por stdio (sem token: é um processo local, sobre --cofre ou NOTA_COFRE):
  mcp [--escrita]      o mesmo servidor MCP, uma mensagem JSON-RPC por linha no stdin e no stdout
                       (o stdout só tem JSON-RPC; avisos vão para o stderr). Só lê, a menos que receba
                       --escrita (aí também criar, editar e acrescentar). Para o Claude Code desta
                       máquina: claude mcp add rustidian -- nota mcp --cofre <pasta> [--escrita]

Cópias dos bancos (o histórico e o estado da sincronização, copiados quando o programa muda de versão):
  copias               lista as cópias deste cofre: id, data (UTC), build de onde vieram, tamanho e
                       arquivos; ficam as 3 mais novas, fora do cofre (--json; --estado muda a pasta)
  copias restaurar <id>
                       devolve os bancos dessa cópia (o começo do id basta), depois de guardar os
                       atuais numa cópia \"antes-de-restaurar\". Recusa se algum banco estiver aberto:
                       feche o Rustidian e o serviço do nota antes

Opções:
  --cofre <pasta>      a pasta do cofre (ou a variável de ambiente NOTA_COFRE)
  --json               saída em JSON (uma lista; ler devolve um objeto)
  --limite <N>         no máximo N resultados (buscar usa 50 se não houver)
  --pasta <P>          listar: só as notas dessa pasta do cofre
  --tag <T>            listar: só as notas com essa tag (a tag pai inclui as filhas)
  --estado <pasta>     a pasta de estado da sincronização (ou NOTA_ESTADO); sem ela, a do app
  --servidor <URL>     conectar: o endereço do servidor de sincronização
  --token-arquivo <F>  conectar: o arquivo com o token deste aparelho (emitido pelo servidor);
                       servico: o token, quando não há CREDENTIALS_DIRECTORY (teste e desenvolvimento)
  --aparelho <nome>    conectar: o nome deste aparelho nas cópias de conflito (padrão: o do computador)
  --http <IP:PORTA>    servico: liga o HTTP somente leitura (veja acima)
  --nome <aparelho>    http-token novo e revogar: o nome do aparelho dono do token
  --texto <T>          criar, editar, acrescentar: o texto (sem ele, vem do stdin; até 1 MB)
  --versao <V>         editar: a versão da nota que se leu (campo \"versao\" de `nota ler --json`)
  --escrita            http-token novo e mcp: autoriza a escrita no cofre (sem ela, só leitura)
  --sem-foto           não lê nem grava a foto do índice (vale também no mcp)
  --verboso            mostra no stderr o que o índice fez (notas lidas e reaproveitadas)
  -h, --ajuda          esta ajuda
  --version, -V        o build deste programa (versão e commit), como \"nota 0.1.6+abc123def456\"

Saída: 0 deu certo; 1 nada encontrado, nota inexistente, nota que já existe (criar) ou falha do disco;
2 uso errado (caminho recusado, texto grande demais); 3 conflito (editar com versão velha: nada foi gravado).
O índice fica na pasta de estado do app (a \"foto do índice\"), nunca dentro do cofre.
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comando {
    Buscar,
    Ler,
    Listar,
    Backlinks,
    Mencoes,
    Consulta,
    Conectar,
    Servico,
    Destravar,
    Trancar,
    Estado,
    HttpToken,
    Mcp,
    Copias,
    Criar,
    Editar,
    Acrescentar,
}

impl Comando {
    /// Os comandos da sincronização: não abrem o índice do cofre.
    pub fn e_de_sincronizacao(self) -> bool {
        matches!(
            self,
            Self::Conectar
                | Self::Servico
                | Self::Destravar
                | Self::Trancar
                | Self::Estado
                | Self::HttpToken
        )
    }

    /// Os comandos que escrevem no cofre (`escrita.rs`): não abrem o índice.
    pub fn e_de_escrita(self) -> bool {
        matches!(self, Self::Criar | Self::Editar | Self::Acrescentar)
    }

    fn de(nome: &str) -> Option<Self> {
        Some(match nome {
            "buscar" => Self::Buscar,
            "ler" => Self::Ler,
            "listar" => Self::Listar,
            "backlinks" => Self::Backlinks,
            "mencoes" | "menções" => Self::Mencoes,
            "consulta" => Self::Consulta,
            "conectar" => Self::Conectar,
            "servico" | "serviço" => Self::Servico,
            "destravar" => Self::Destravar,
            "trancar" => Self::Trancar,
            "estado" => Self::Estado,
            "http-token" => Self::HttpToken,
            "mcp" => Self::Mcp,
            "copias" | "cópias" => Self::Copias,
            "criar" => Self::Criar,
            "editar" => Self::Editar,
            "acrescentar" => Self::Acrescentar,
            _ => return None,
        })
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Opcoes {
    pub cofre: Option<String>,
    pub json: bool,
    pub limite: Option<usize>,
    pub pasta: Option<String>,
    pub tag: Option<String>,
    pub sem_foto: bool,
    pub verboso: bool,
    pub estado: Option<String>,
    pub servidor: Option<String>,
    pub token_arquivo: Option<String>,
    pub aparelho: Option<String>,
    /// `servico --http`: o endereço já conferido (Tailscale ou loopback).
    pub http: Option<std::net::SocketAddr>,
    /// `http-token`: o nome do aparelho.
    pub nome: Option<String>,
    /// `criar`, `editar` e `acrescentar`: o texto, se veio por `--texto` (senão vem do stdin).
    pub texto_novo: Option<String>,
    /// `editar`: a versão da nota que se leu.
    pub versao: Option<String>,
    /// `http-token novo` e `mcp`: também escreve no cofre.
    pub escrita: bool,
}

#[derive(Debug, PartialEq, Eq)]
// Um `Pedido` existe uma vez por execução: o tamanho das opções não importa.
#[allow(clippy::large_enum_variant)]
pub enum Pedido {
    Ajuda,
    Executar {
        comando: Comando,
        /// Os argumentos que não são opções, juntados com espaço: `nota ler Projeto Alfa`.
        texto: String,
        opcoes: Opcoes,
    },
}

/// Lê os argumentos (sem o nome do programa). O erro é a mensagem do uso errado.
pub fn interpretar(args: &[String]) -> Result<Pedido, String> {
    let mut opcoes = Opcoes::default();
    let mut posicionais: Vec<&str> = Vec::new();
    let mut ajuda = false;
    let mut resto = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if resto || (!arg.starts_with("--") && arg != "-h") {
            posicionais.push(arg);
            continue;
        }
        if arg == "--" {
            resto = true;
            continue;
        }
        if arg == "-h" {
            ajuda = true;
            continue;
        }
        let (nome, junto) = match arg.split_once('=') {
            Some((nome, valor)) => (nome, Some(valor.to_owned())),
            None => (arg.as_str(), None),
        };
        let mut valor = |nome: &str| -> Result<String, String> {
            junto
                .clone()
                .or_else(|| iter.next().cloned())
                .ok_or_else(|| format!("A opção {nome} precisa de um valor."))
        };
        match nome {
            "--ajuda" | "--help" => ajuda = true,
            "--json" => opcoes.json = true,
            "--sem-foto" => opcoes.sem_foto = true,
            "--verboso" => opcoes.verboso = true,
            "--estado" => opcoes.estado = Some(valor(nome)?),
            "--servidor" => opcoes.servidor = Some(valor(nome)?),
            "--token-arquivo" => opcoes.token_arquivo = Some(valor(nome)?),
            "--aparelho" => opcoes.aparelho = Some(valor(nome)?),
            "--http" => opcoes.http = Some(super::http::validar_endereco(&valor(nome)?)?),
            "--nome" => opcoes.nome = Some(valor(nome)?),
            "--texto" => opcoes.texto_novo = Some(valor(nome)?),
            "--versao" => opcoes.versao = Some(valor(nome)?),
            "--escrita" => opcoes.escrita = true,
            "--cofre" => opcoes.cofre = Some(valor(nome)?),
            "--pasta" => opcoes.pasta = Some(valor(nome)?),
            "--tag" => opcoes.tag = Some(valor(nome)?),
            "--limite" => {
                let texto = valor(nome)?;
                opcoes.limite = match texto.parse::<usize>() {
                    Ok(limite) if limite > 0 => Some(limite),
                    _ => {
                        return Err(format!(
                            "--limite pede um número inteiro maior que zero, não \"{texto}\"."
                        ));
                    }
                };
            }
            _ => return Err(format!("Opção desconhecida: {nome}.")),
        }
    }
    if ajuda {
        return Ok(Pedido::Ajuda);
    }
    let Some((&nome, texto)) = posicionais.split_first() else {
        return Err("Faltou o comando.".into());
    };
    let comando = Comando::de(nome).ok_or_else(|| format!("Comando desconhecido: {nome}."))?;
    let texto = texto.join(" ").trim().to_owned();
    if (opcoes.texto_novo.is_some() || opcoes.versao.is_some()) && !comando.e_de_escrita() {
        return Err("--texto e --versao só valem para criar, editar e acrescentar.".into());
    }
    if opcoes.escrita && !matches!(comando, Comando::HttpToken | Comando::Mcp) {
        return Err("--escrita só vale para http-token novo e para mcp.".into());
    }
    if comando == Comando::HttpToken {
        return http_token(texto, opcoes);
    }
    if comando == Comando::Mcp {
        return mcp(texto, opcoes);
    }
    if comando == Comando::Copias {
        return copias(texto, opcoes);
    }
    if opcoes.http.is_some() && comando != Comando::Servico {
        return Err("--http só vale para o comando servico.".into());
    }
    if opcoes.nome.is_some() {
        return Err("--nome só vale para o comando http-token.".into());
    }
    if comando.e_de_escrita() {
        return escrita(comando, nome, texto, opcoes);
    }
    if comando.e_de_sincronizacao() {
        if !texto.is_empty() {
            return Err(format!("O comando {nome} não recebe texto."));
        }
        if comando != Comando::Conectar && (opcoes.servidor.is_some() || opcoes.aparelho.is_some())
        {
            return Err("--servidor e --aparelho só valem para o comando conectar.".into());
        }
        if !matches!(comando, Comando::Conectar | Comando::Servico)
            && opcoes.token_arquivo.is_some()
        {
            return Err("--token-arquivo só vale para os comandos conectar e servico.".into());
        }
        if opcoes.pasta.is_some() || opcoes.tag.is_some() || opcoes.limite.is_some() {
            return Err(
                "--pasta, --tag e --limite não valem para os comandos de sincronização.".into(),
            );
        }
        return Ok(Pedido::Executar {
            comando,
            texto,
            opcoes,
        });
    }
    if opcoes.estado.is_some()
        || opcoes.servidor.is_some()
        || opcoes.token_arquivo.is_some()
        || opcoes.aparelho.is_some()
    {
        return Err(
            "--estado, --servidor, --token-arquivo e --aparelho só valem para os comandos de sincronização."
                .into(),
        );
    }
    if comando == Comando::Listar {
        if !texto.is_empty() {
            return Err("O comando listar não recebe texto; use --pasta e --tag.".into());
        }
    } else if texto.is_empty() {
        return Err(format!("O comando {nome} precisa de um texto."));
    }
    if comando != Comando::Listar && (opcoes.pasta.is_some() || opcoes.tag.is_some()) {
        return Err("--pasta e --tag só valem para o comando listar.".into());
    }
    if comando == Comando::Ler && opcoes.limite.is_some() {
        return Err("--limite não vale para o comando ler.".into());
    }
    Ok(Pedido::Executar {
        comando,
        texto,
        opcoes,
    })
}

/// `nota criar|editar|acrescentar <caminho>`: o texto livre é o caminho; o texto da nota vem de
/// `--texto` ou do stdin.
fn escrita(
    comando: Comando,
    nome: &str,
    caminho: String,
    opcoes: Opcoes,
) -> Result<Pedido, String> {
    if caminho.is_empty() {
        return Err(format!("O comando {nome} precisa do caminho da nota."));
    }
    if opcoes.estado.is_some()
        || opcoes.servidor.is_some()
        || opcoes.token_arquivo.is_some()
        || opcoes.aparelho.is_some()
        || opcoes.pasta.is_some()
        || opcoes.tag.is_some()
        || opcoes.limite.is_some()
    {
        return Err(format!(
            "O comando {nome} só aceita --cofre, --texto, --json{}.",
            if comando == Comando::Editar {
                " e --versao"
            } else {
                ""
            }
        ));
    }
    match (comando, opcoes.versao.as_deref().map(str::trim)) {
        (Comando::Editar, None | Some("")) => {
            return Err(
                "O comando editar precisa de --versao <versão>: o campo \"versao\" de `nota ler --json`."
                    .into(),
            );
        }
        (Comando::Editar, Some(_)) => {}
        (_, Some(_)) => {
            return Err(format!(
                "--versao só vale para o comando editar, não {nome}."
            ));
        }
        (_, None) => {}
    }
    Ok(Pedido::Executar {
        comando,
        texto: caminho,
        opcoes,
    })
}

/// `nota mcp`: sem texto e só com `--cofre`, `--sem-foto` e `--escrita` (o stdout é só do protocolo).
fn mcp(texto: String, opcoes: Opcoes) -> Result<Pedido, String> {
    let so_as_dele = Opcoes {
        cofre: opcoes.cofre.clone(),
        sem_foto: opcoes.sem_foto,
        escrita: opcoes.escrita,
        ..Opcoes::default()
    };
    if !texto.is_empty() || so_as_dele != opcoes {
        return Err(
            "O comando mcp não recebe texto e só aceita --cofre, --sem-foto e --escrita.".into(),
        );
    }
    Ok(Pedido::Executar {
        comando: Comando::Mcp,
        texto,
        opcoes,
    })
}

/// `nota copias` e `nota copias restaurar <id>`: só `--cofre`, `--estado` e `--json`.
fn copias(texto: String, opcoes: Opcoes) -> Result<Pedido, String> {
    let so_as_dele = Opcoes {
        cofre: opcoes.cofre.clone(),
        estado: opcoes.estado.clone(),
        json: opcoes.json,
        ..Opcoes::default()
    };
    if so_as_dele != opcoes {
        return Err("O comando copias só aceita --cofre, --estado e --json.".into());
    }
    let mut palavras = texto.split_whitespace();
    match (palavras.next(), palavras.next(), palavras.next()) {
        (None, ..) => {}
        (Some("restaurar"), Some(_), None) if !opcoes.json => {}
        (Some("restaurar"), Some(_), None) => {
            return Err("--json só vale para listar as cópias, não para restaurar.".into());
        }
        (Some("restaurar"), None, _) => {
            return Err(
                "O comando copias restaurar precisa do id da cópia (veja: nota copias).".into(),
            );
        }
        _ => {
            return Err(
                "Use \"nota copias\" para listar ou \"nota copias restaurar <id>\".".into(),
            );
        }
    }
    Ok(Pedido::Executar {
        comando: Comando::Copias,
        texto,
        opcoes,
    })
}

/// `nota http-token novo|listar|revogar`: o subcomando vem no texto e `--nome` só vale em dois deles.
fn http_token(sub: String, opcoes: Opcoes) -> Result<Pedido, String> {
    let nome_dado = opcoes.nome.as_deref().map(str::trim);
    match sub.as_str() {
        "novo" | "revogar" => {
            if nome_dado.is_none_or(str::is_empty) {
                return Err(format!(
                    "O comando http-token {sub} precisa de --nome <aparelho>."
                ));
            }
            if sub == "revogar" && opcoes.escrita {
                return Err("--escrita só vale para http-token novo.".into());
            }
        }
        "listar" => {
            if opcoes.nome.is_some() {
                return Err("http-token listar não recebe --nome.".into());
            }
            if opcoes.escrita {
                return Err("--escrita só vale para http-token novo.".into());
            }
        }
        _ => {
            return Err(
                "Use: nota http-token novo --nome <aparelho> | listar | revogar --nome <aparelho>."
                    .into(),
            );
        }
    }
    if opcoes.http.is_some()
        || opcoes.servidor.is_some()
        || opcoes.aparelho.is_some()
        || opcoes.token_arquivo.is_some()
        || opcoes.pasta.is_some()
        || opcoes.tag.is_some()
        || opcoes.limite.is_some()
    {
        return Err("O comando http-token só aceita --nome, --estado, --cofre e --json.".into());
    }
    Ok(Pedido::Executar {
        comando: Comando::HttpToken,
        texto: sub,
        opcoes,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn args(texto: &str) -> Vec<String> {
        texto.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn opcoes_podem_vir_em_qualquer_posicao_e_o_texto_se_junta() {
        let Ok(Pedido::Executar {
            comando,
            texto,
            opcoes,
        }) = interpretar(&args("--json buscar café forte --limite=3 --cofre /c"))
        else {
            panic!("deveria interpretar");
        };
        assert_eq!(comando, Comando::Buscar);
        assert_eq!(texto, "café forte");
        assert_eq!(opcoes.limite, Some(3));
        assert_eq!(opcoes.cofre.as_deref(), Some("/c"));
        assert!(opcoes.json);
    }

    #[test]
    fn um_hifen_na_frente_e_negacao_e_dois_sao_opcao() {
        let Ok(Pedido::Executar { texto, .. }) = interpretar(&args("consulta tag:a -file:b"))
        else {
            panic!("deveria interpretar");
        };
        assert_eq!(texto, "tag:a -file:b");
        assert!(interpretar(&args("consulta --nao-existe")).is_err());
        // Depois de `--` tudo é texto.
        let Ok(Pedido::Executar { texto, .. }) = interpretar(&args("buscar -- --json")) else {
            panic!("deveria interpretar");
        };
        assert_eq!(texto, "--json");
    }

    #[test]
    fn os_comandos_da_sincronizacao_e_as_opcoes_deles() {
        let Ok(Pedido::Executar {
            comando, opcoes, ..
        }) = interpretar(&args(
            "conectar --cofre /c --estado=/e --servidor http://h:1 --token-arquivo /t --aparelho re",
        ))
        else {
            panic!("deveria interpretar");
        };
        assert_eq!(comando, Comando::Conectar);
        assert_eq!(opcoes.estado.as_deref(), Some("/e"));
        assert_eq!(opcoes.servidor.as_deref(), Some("http://h:1"));
        assert_eq!(opcoes.token_arquivo.as_deref(), Some("/t"));
        assert_eq!(opcoes.aparelho.as_deref(), Some("re"));
        for (texto, esperado) in [
            ("servico", Comando::Servico),
            ("servico --token-arquivo /t", Comando::Servico),
            ("destravar", Comando::Destravar),
            ("trancar", Comando::Trancar),
            ("estado --json", Comando::Estado),
        ] {
            let Ok(Pedido::Executar { comando, .. }) = interpretar(&args(texto)) else {
                panic!("{texto}");
            };
            assert_eq!(comando, esperado);
        }
    }

    #[test]
    fn uso_errado_vira_mensagem() {
        for ruim in [
            "",
            "voar",
            "buscar",
            "listar x",
            "ler x --limite 2",
            "buscar x --pasta p",
            "buscar x --limite 0",
            "buscar x --limite -1",
            "buscar x --cofre",
        ] {
            assert!(interpretar(&args(ruim)).is_err(), "{ruim:?}");
        }
        assert_eq!(interpretar(&args("listar --ajuda")), Ok(Pedido::Ajuda));
        // Os comandos da sincronização não recebem texto, e as opções deles só valem neles.
        for ruim in [
            "estado agora",
            "conectar x",
            "estado --servidor http://x",
            "estado --token-arquivo /t",
            "destravar --token-arquivo /t",
            "buscar x --estado /e",
            "estado --limite 2",
        ] {
            assert!(interpretar(&args(ruim)).is_err(), "{ruim:?}");
        }
        assert_eq!(interpretar(&args("-h")), Ok(Pedido::Ajuda));
    }

    #[test]
    fn chave_salva_nao_existe_mais() {
        // A chave só fica na memória, em definitivo: a opção é uma opção desconhecida.
        for comando in ["conectar", "servico", "destravar", "listar", "buscar x"] {
            let erro = interpretar(&args(&format!("{comando} --chave-salva"))).unwrap_err();
            assert_eq!(erro, "Opção desconhecida: --chave-salva.", "{comando}");
        }
        assert!(!AJUDA.contains("chave-salva"));
        assert!(!AJUDA.contains("decisão pendente"));
    }
}
