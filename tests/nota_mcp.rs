//! O servidor MCP do `nota` (H3b do plano headless): o transporte "Streamable HTTP" em
//! `POST /mcp`, dentro do mesmo servidor do `--http`, e o `nota mcp` por stdio.
//!
//! Os testes de HTTP sobem o servidor pela lib, em `127.0.0.1` e porta 0, com um cofre temporário;
//! os de stdio rodam o binário `nota` de verdade (`CARGO_BIN_EXE_nota`). Nada usa rede externa.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use rustidian::cli::estado::Estado;
use rustidian::cli::http::{ConfigHttp, Limites, ServidorHttp};
use rustidian::cli::servico::EstadoServico;
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};

const SEGREDO_DE_FORA: &str = "SEGREDO-QUE-FICA-FORA-DO-COFRE";

struct Cenario {
    cofre: TempDir,
    estado: TempDir,
}

impl Cenario {
    fn novo() -> Self {
        let cofre = tempdir().unwrap();
        let raiz = cofre.path();
        fs::create_dir_all(raiz.join("projetos")).unwrap();
        fs::create_dir_all(raiz.join(".obsidian")).unwrap();
        fs::write(
            raiz.join("Inicio.md"),
            "---\naliases: [Casa]\ntags: [base]\n---\n# Início\n\nVeja [[Cafeteira]] e [[Projeto Alfa]].\n",
        )
        .unwrap();
        fs::write(
            raiz.join("Cafeteira.md"),
            "# Cafeteira\r\n\r\nA cafeteira moka faz café forte. #cozinha\r\n\r\nVeja também [[Inicio]].\r\n",
        )
        .unwrap();
        fs::write(
            raiz.join("projetos/Projeto Alfa.md"),
            "---\ntags: [projeto]\n---\n# Projeto Alfa\n\nRelacionado à [[Inicio]]. Prazo: sexta.\n",
        )
        .unwrap();
        Self {
            cofre,
            estado: tempdir().unwrap(),
        }
    }

    fn estado_str(&self) -> &str {
        self.estado.path().to_str().unwrap()
    }

    fn cofre_str(&self) -> &str {
        self.cofre.path().to_str().unwrap()
    }

    fn token(&self, nome: &str) -> String {
        let args = [
            "http-token".to_owned(),
            "novo".into(),
            "--nome".into(),
            nome.into(),
            "--estado".into(),
            self.estado_str().to_owned(),
        ];
        let saida = rustidian::cli::executar(&args, None);
        assert_eq!(saida.codigo, 0, "{}", saida.stderr);
        saida.stdout.trim().to_owned()
    }

    fn subir(&self) -> ServidorHttp {
        self.subir_com(Limites::default())
    }

    fn subir_com(&self, limites: Limites) -> ServidorHttp {
        ServidorHttp::iniciar(
            ConfigHttp {
                endereco: "127.0.0.1:0".parse().unwrap(),
                cofre: self.cofre.path().to_path_buf(),
                estado: Estado::em(self.estado.path()),
                limites,
            },
            Arc::new(|| EstadoServico {
                destravado: false,
                fase: "trancado".into(),
                notas: 3,
                token: "arquivo".into(),
                ..EstadoServico::default()
            }),
        )
        .expect("subir o servidor HTTP")
    }
}

struct Resposta {
    status: u16,
    cabecalhos: Vec<(String, String)>,
    corpo: String,
}

impl Resposta {
    fn json(&self) -> Value {
        serde_json::from_str(&self.corpo)
            .unwrap_or_else(|e| panic!("JSON inválido ({e}): {:?}", self.corpo))
    }

    fn cabecalho(&self, nome: &str) -> Option<&str> {
        self.cabecalhos
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(nome))
            .map(|(_, v)| v.as_str())
    }
}

fn cru(endereco: SocketAddr, bruto: &[u8]) -> Resposta {
    let mut conexao = TcpStream::connect(endereco).unwrap();
    conexao
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let _ = conexao.write_all(bruto);
    let mut recebido = Vec::new();
    let _ = conexao.read_to_end(&mut recebido);
    let texto = String::from_utf8_lossy(&recebido).into_owned();
    let (cabeca, corpo) = texto.split_once("\r\n\r\n").unwrap_or((&texto, ""));
    let mut linhas = cabeca.lines();
    let status = linhas
        .next()
        .and_then(|linha| linha.split_whitespace().nth(1))
        .and_then(|codigo| codigo.parse().ok())
        .unwrap_or_else(|| panic!("resposta sem status: {texto:?}"));
    let cabecalhos = linhas
        .filter_map(|linha| linha.split_once(':'))
        .map(|(n, v)| (n.trim().to_owned(), v.trim().to_owned()))
        .collect();
    Resposta {
        status,
        cabecalhos,
        corpo: corpo.to_owned(),
    }
}

/// Um pedido HTTP com corpo; `extras` são cabeçalhos a mais (`"Origin: x"`).
fn montar(
    metodo: &str,
    alvo: &str,
    token: Option<&str>,
    tipo: Option<&str>,
    corpo: &[u8],
    extras: &[&str],
) -> Vec<u8> {
    let mut texto = format!("{metodo} {alvo} HTTP/1.1\r\nHost: nota\r\nConnection: close\r\n");
    if let Some(token) = token {
        texto.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    if let Some(tipo) = tipo {
        texto.push_str(&format!("Content-Type: {tipo}\r\n"));
    }
    for extra in extras {
        texto.push_str(extra);
        texto.push_str("\r\n");
    }
    if metodo == "POST" {
        texto.push_str(&format!("Content-Length: {}\r\n", corpo.len()));
    }
    texto.push_str("\r\n");
    let mut bytes = texto.into_bytes();
    bytes.extend_from_slice(corpo);
    bytes
}

fn post_mcp(a: SocketAddr, token: Option<&str>, corpo: &str) -> Resposta {
    cru(
        a,
        &montar(
            "POST",
            "/mcp",
            token,
            Some("application/json"),
            corpo.as_bytes(),
            &["Accept: application/json, text/event-stream"],
        ),
    )
}

fn rpc(a: SocketAddr, token: &str, mensagem: &Value) -> Value {
    let resposta = post_mcp(a, Some(token), &mensagem.to_string());
    assert_eq!(resposta.status, 200, "{}", resposta.corpo);
    resposta.json()
}

fn chamar(a: SocketAddr, token: &str, ferramenta: &str, argumentos: &Value) -> Value {
    rpc(
        a,
        token,
        &json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": ferramenta, "arguments": argumentos }
        }),
    )
}

fn get(a: SocketAddr, alvo: &str, token: &str) -> Resposta {
    cru(a, &montar("GET", alvo, Some(token), None, b"", &[]))
}

/// O texto da primeira parte do `content` de um resultado de ferramenta.
fn texto_do_resultado(resposta: &Value) -> &str {
    let content = resposta["result"]["content"].as_array().expect("content");
    assert_eq!(content.len(), 1, "{resposta}");
    assert_eq!(content[0]["type"], "text");
    content[0]["text"].as_str().expect("text")
}

fn deu_erro(resposta: &Value) -> bool {
    resposta["result"]["isError"] == Value::Bool(true)
}

// ---------------------------------------------------------------------------------------------
// Transporte HTTP
// ---------------------------------------------------------------------------------------------

#[test]
fn sem_token_401_e_a_autenticacao_vem_antes_de_tudo() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir();
    let a = servidor.endereco();
    let ping = json!({"jsonrpc":"2.0","id":1,"method":"ping"}).to_string();

    let sem = post_mcp(a, None, &ping);
    assert_eq!(sem.status, 401);
    assert_eq!(sem.cabecalho("WWW-Authenticate"), Some("Bearer"));
    assert_eq!(post_mcp(a, Some("token-errado"), &ping).status, 401);
    // Nem o Origin, nem o método, nem o JSON quebrado aparecem antes do 401.
    let com_origem = cru(
        a,
        &montar(
            "POST",
            "/mcp",
            None,
            Some("application/json"),
            ping.as_bytes(),
            &["Origin: http://exemplo.com"],
        ),
    );
    assert_eq!(com_origem.status, 401);
    assert_eq!(
        cru(a, &montar("GET", "/mcp", None, None, b"", &[])).status,
        401
    );
    assert_eq!(post_mcp(a, None, "{quebrado").status, 401);
    // E com o token certo passa.
    assert_eq!(post_mcp(a, Some(&token), &ping).status, 200);
}

#[test]
fn falhas_no_mcp_levam_ao_429_como_no_resto() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir_com(Limites {
        falhas: 3,
        bloqueio: Duration::from_secs(60),
    });
    let a = servidor.endereco();
    let ping = json!({"jsonrpc":"2.0","id":1,"method":"ping"}).to_string();
    for _ in 0..3 {
        assert_eq!(post_mcp(a, Some("errado"), &ping).status, 401);
    }
    let bloqueado = post_mcp(a, Some(&token), &ping);
    assert_eq!(bloqueado.status, 429);
    assert!(bloqueado.cabecalho("Retry-After").is_some());
}

#[test]
fn get_no_mcp_e_405_e_post_nas_outras_rotas_continua_405() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir();
    let a = servidor.endereco();

    for metodo in ["GET", "DELETE", "PUT"] {
        let resposta = cru(a, &montar(metodo, "/mcp", Some(&token), None, b"", &[]));
        assert_eq!(resposta.status, 405, "{metodo}");
        assert_eq!(resposta.cabecalho("Allow"), Some("POST"), "{metodo}");
    }
    for alvo in ["/v1/buscar?q=cafe", "/v1/estado", "/v1/ler?caminho=Inicio"] {
        let resposta = cru(
            a,
            &montar(
                "POST",
                alvo,
                Some(&token),
                Some("application/json"),
                b"{}",
                &[],
            ),
        );
        assert_eq!(resposta.status, 405, "{alvo}");
        assert_eq!(resposta.cabecalho("Allow"), Some("GET"), "{alvo}");
    }
    // O GET das rotas de leitura segue igual.
    assert_eq!(get(a, "/v1/estado", &token).status, 200);
    // Um pedido que não é JSON-RPC válido (sem id para responder) é 400, não 405.
    let outro = post_mcp(a, Some(&token), "{}");
    assert_eq!(outro.status, 400);
    assert_eq!(outro.json()["error"]["code"], -32600);
    // Outro caminho debaixo de /mcp não existe: o POST só abre em /mcp.
    let fora = cru(
        a,
        &montar(
            "POST",
            "/mcp/x",
            Some(&token),
            Some("application/json"),
            b"{}",
            &[],
        ),
    );
    assert_eq!(fora.status, 405);
}

#[test]
fn qualquer_origin_e_recusado_com_403() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir();
    let a = servidor.endereco();
    let ping = json!({"jsonrpc":"2.0","id":1,"method":"ping"}).to_string();
    for origem in [
        "http://exemplo.com",
        "http://127.0.0.1",
        "http://localhost:3000",
        "null",
    ] {
        let resposta = cru(
            a,
            &montar(
                "POST",
                "/mcp",
                Some(&token),
                Some("application/json"),
                ping.as_bytes(),
                &[&format!("Origin: {origem}")],
            ),
        );
        assert_eq!(resposta.status, 403, "{origem}");
        assert!(!resposta.corpo.contains("result"), "{origem}");
    }
    // Sem Origin (um cliente de linha de comando) passa.
    assert_eq!(post_mcp(a, Some(&token), &ping).status, 200);
}

#[test]
fn content_type_errado_415_corpo_grande_413_e_corpo_vazio_e_json_quebrado() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir();
    let a = servidor.endereco();
    let ping = br#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

    for tipo in [
        Some("text/plain"),
        Some("application/x-www-form-urlencoded"),
        None,
    ] {
        let resposta = cru(a, &montar("POST", "/mcp", Some(&token), tipo, ping, &[]));
        assert_eq!(resposta.status, 415, "{tipo:?}");
    }
    // O parâmetro charset não atrapalha.
    let com_charset = cru(
        a,
        &montar(
            "POST",
            "/mcp",
            Some(&token),
            Some("Application/JSON; charset=utf-8"),
            ping,
            &[],
        ),
    );
    assert_eq!(com_charset.status, 200);

    let grande = vec![b' '; 70 * 1024];
    let resposta = cru(
        a,
        &montar(
            "POST",
            "/mcp",
            Some(&token),
            Some("application/json"),
            &grande,
            &[],
        ),
    );
    assert_eq!(resposta.status, 413);

    let vazio = post_mcp(a, Some(&token), "");
    assert_eq!(vazio.json()["error"]["code"], -32700);
}

// ---------------------------------------------------------------------------------------------
// Protocolo
// ---------------------------------------------------------------------------------------------

#[test]
fn initialize_negocia_a_versao_e_devolve_o_basico() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir();
    let a = servidor.endereco();

    for (pedida, esperada) in [
        ("2025-06-18", "2025-06-18"),
        ("2025-03-26", "2025-03-26"),
        ("2024-11-05", "2025-06-18"),
        ("2099-01-01", "2025-06-18"),
        ("lixo", "2025-06-18"),
    ] {
        let resposta = rpc(
            a,
            &token,
            &json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {
                    "protocolVersion": pedida,
                    "capabilities": {},
                    "clientInfo": { "name": "teste", "version": "1" }
                }
            }),
        );
        assert_eq!(resposta["jsonrpc"], "2.0");
        assert_eq!(resposta["id"], 1);
        assert!(resposta.get("error").is_none(), "{resposta}");
        let r = &resposta["result"];
        assert_eq!(r["protocolVersion"], esperada, "pediu {pedida}");
        assert_eq!(r["capabilities"], json!({ "tools": {} }));
        assert_eq!(r["serverInfo"]["name"], "rustidian-nota");
        assert_eq!(r["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
        let instrucoes = r["instructions"].as_str().unwrap();
        assert!(!instrucoes.is_empty() && instrucoes.len() < 1500);
    }
    // Sem protocolVersion: parâmetros ruins.
    let ruim = rpc(
        a,
        &token,
        &json!({"jsonrpc":"2.0","id":2,"method":"initialize","params":{}}),
    );
    assert_eq!(ruim["error"]["code"], -32602);
    let sem_params = rpc(
        a,
        &token,
        &json!({"jsonrpc":"2.0","id":3,"method":"initialize"}),
    );
    assert_eq!(sem_params["error"]["code"], -32602);
}

#[test]
fn o_id_pode_ser_numero_ou_texto_e_volta_igual() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir();
    let a = servidor.endereco();
    for id in [json!(0), json!(42), json!("abc-123"), json!("")] {
        let resposta = rpc(a, &token, &json!({"jsonrpc":"2.0","id":id,"method":"ping"}));
        assert_eq!(resposta["id"], id);
        assert_eq!(resposta["result"], json!({}));
    }
    // Também no erro.
    let erro = rpc(
        a,
        &token,
        &json!({"jsonrpc":"2.0","id":"x-9","method":"nao/existe"}),
    );
    assert_eq!(erro["id"], "x-9");
}

#[test]
fn notificacao_responde_202_sem_corpo() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir();
    let a = servidor.endereco();
    for mensagem in [
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}),
        // Uma notificação de método que nem existe também é só engolida.
        json!({"jsonrpc":"2.0","method":"nao/existe"}),
        // A resposta de um cliente a um pedido do servidor (que nunca fazemos).
        json!({"jsonrpc":"2.0","id":5,"result":{}}),
    ] {
        let resposta = post_mcp(a, Some(&token), &mensagem.to_string());
        assert_eq!(resposta.status, 202, "{mensagem}");
        assert!(resposta.corpo.is_empty(), "{:?}", resposta.corpo);
    }
}

#[test]
fn erros_do_json_rpc_tem_os_codigos_da_especificacao() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir();
    let a = servidor.endereco();

    // -32601: método desconhecido (com id).
    let r = rpc(
        a,
        &token,
        &json!({"jsonrpc":"2.0","id":1,"method":"resources/list"}),
    );
    assert_eq!(r["error"]["code"], -32601);
    assert!(r["error"]["message"].is_string());
    assert!(r.get("result").is_none());

    // -32700: JSON quebrado, com id nulo.
    for quebrado in ["{\"jsonrpc\":", "não é json", "[1,", "{'a':1}"] {
        let resposta = post_mcp(a, Some(&token), quebrado);
        let corpo = resposta.json();
        assert_eq!(corpo["error"]["code"], -32700, "{quebrado}");
        assert_eq!(corpo["id"], Value::Null);
        assert_eq!(corpo["jsonrpc"], "2.0");
    }

    // -32600: lote (array) e mensagem que não é um pedido.
    let lote = post_mcp(
        a,
        Some(&token),
        &json!([{"jsonrpc":"2.0","id":1,"method":"ping"}]).to_string(),
    );
    assert_eq!(lote.json()["error"]["code"], -32600);
    for invalida in [
        json!(42),
        json!("ping"),
        json!({"id":1,"method":"ping"}),
        json!({"jsonrpc":"1.0","id":1,"method":"ping"}),
        json!({"jsonrpc":"2.0","id":1}),
        json!({"jsonrpc":"2.0","id":1,"method":5}),
        json!({"jsonrpc":"2.0","id":null,"method":"ping"}),
        json!({"jsonrpc":"2.0","id":[1],"method":"ping"}),
    ] {
        let resposta = post_mcp(a, Some(&token), &invalida.to_string());
        assert_eq!(
            resposta.json()["error"]["code"],
            -32600,
            "{invalida} -> {}",
            resposta.corpo
        );
    }
}

#[test]
fn parametros_ruins_do_tools_call_dao_32602() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir();
    let a = servidor.endereco();
    for params in [
        None,
        Some(json!({})),
        Some(json!({"name": 5})),
        Some(json!({"name": "ler", "arguments": "x"})),
        Some(json!({"name": "ler", "arguments": []})),
        Some(json!({"name": "ferramenta-que-nao-existe", "arguments": {}})),
        Some(json!({"name": "ler", "arguments": {}})),
        Some(json!({"name": "ler", "arguments": {"caminho": 3}})),
        Some(json!({"name": "buscar", "arguments": {"consulta": "a", "limite": "dez"}})),
        Some(json!({"name": "buscar", "arguments": {"consulta": "a", "limite": -1}})),
        Some(json!({"name": "listar", "arguments": {"pasta": 1}})),
    ] {
        let mut mensagem = json!({"jsonrpc":"2.0","id":1,"method":"tools/call"});
        if let Some(params) = &params {
            mensagem["params"] = params.clone();
        }
        let r = rpc(a, &token, &mensagem);
        assert_eq!(r["error"]["code"], -32602, "{params:?} -> {r}");
    }
}

#[test]
fn tools_list_traz_as_cinco_ferramentas_com_esquema() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir();
    let a = servidor.endereco();
    let r = rpc(
        a,
        &token,
        &json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
    );
    let ferramentas = r["result"]["tools"].as_array().unwrap();
    let mut nomes: Vec<&str> = ferramentas
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    nomes.sort_unstable();
    assert_eq!(nomes, ["backlinks", "buscar", "estado", "ler", "listar"]);

    let obrigatorios = |nome: &str| -> Vec<String> {
        let f = ferramentas.iter().find(|f| f["name"] == nome).unwrap();
        f["inputSchema"]["required"]
            .as_array()
            .map(|lista| {
                lista
                    .iter()
                    .map(|v| v.as_str().unwrap().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    assert_eq!(obrigatorios("buscar"), ["consulta"]);
    assert_eq!(obrigatorios("ler"), ["caminho"]);
    assert_eq!(obrigatorios("backlinks"), ["caminho"]);
    assert!(obrigatorios("listar").is_empty());
    assert!(obrigatorios("estado").is_empty());

    for f in ferramentas {
        let nome = f["name"].as_str().unwrap();
        assert!(
            f["description"].as_str().is_some_and(|d| d.len() > 20),
            "{nome} sem descrição"
        );
        let esquema = &f["inputSchema"];
        assert_eq!(esquema["type"], "object", "{nome}");
        assert!(esquema["properties"].is_object(), "{nome}");
        // Só leitura: a H3b não escreve.
        assert_eq!(f["annotations"]["readOnlyHint"], true, "{nome}");
    }
    let props = |nome: &str| -> Vec<String> {
        let f = ferramentas.iter().find(|f| f["name"] == nome).unwrap();
        let mut chaves: Vec<String> = f["inputSchema"]["properties"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        chaves.sort();
        chaves
    };
    assert_eq!(props("buscar"), ["consulta", "limite"]);
    assert_eq!(props("ler"), ["caminho"]);
    assert_eq!(props("listar"), ["limite", "pasta", "tag"]);
    assert_eq!(props("backlinks"), ["caminho", "limite"]);
    assert!(props("estado").is_empty());
    let buscar = ferramentas.iter().find(|f| f["name"] == "buscar").unwrap();
    assert_eq!(
        buscar["inputSchema"]["properties"]["limite"]["type"],
        "integer"
    );
    assert_eq!(
        buscar["inputSchema"]["properties"]["consulta"]["type"],
        "string"
    );
}

// ---------------------------------------------------------------------------------------------
// As ferramentas
// ---------------------------------------------------------------------------------------------

#[test]
fn buscar_devolve_o_mesmo_json_da_rota() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir();
    let a = servidor.endereco();
    let r = chamar(a, &token, "buscar", &json!({"consulta": "cafeteira moka"}));
    assert!(!deu_erro(&r), "{r}");
    let lista: Value = serde_json::from_str(texto_do_resultado(&r)).unwrap();
    let esperado = get(a, "/v1/buscar?q=cafeteira+moka", &token).json();
    assert_eq!(lista, esperado);
    assert_eq!(lista[0]["caminho"], "Cafeteira.md");
    assert!(lista[0]["trecho"].is_string());

    // O limite vale, e a linguagem do app (tag:) também.
    let r = chamar(
        a,
        &token,
        "buscar",
        &json!({"consulta": "Inicio", "limite": 1}),
    );
    let lista: Value = serde_json::from_str(texto_do_resultado(&r)).unwrap();
    assert_eq!(lista.as_array().unwrap().len(), 1);
    let r = chamar(a, &token, "buscar", &json!({"consulta": "tag:projeto"}));
    let lista: Value = serde_json::from_str(texto_do_resultado(&r)).unwrap();
    assert_eq!(lista[0]["caminho"], "projetos/Projeto Alfa.md");
    // Sem resultado é uma lista vazia, não erro.
    let r = chamar(
        a,
        &token,
        "buscar",
        &json!({"consulta": "palavra-que-nao-existe-xyz"}),
    );
    assert!(!deu_erro(&r));
    assert_eq!(texto_do_resultado(&r).trim(), "[]");
    // Uma busca que o app recusa é erro da ferramenta, com a mensagem.
    let r = chamar(a, &token, "buscar", &json!({"consulta": "(("}));
    assert!(deu_erro(&r), "{r}");
    assert!(!texto_do_resultado(&r).is_empty());
    // Consulta vazia: erro da ferramenta.
    let r = chamar(a, &token, "buscar", &json!({"consulta": "  "}));
    assert!(deu_erro(&r), "{r}");
}

#[test]
fn ler_devolve_a_nota_como_a_rota() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir();
    let a = servidor.endereco();
    let r = chamar(a, &token, "ler", &json!({"caminho": "Cafeteira"}));
    assert!(!deu_erro(&r), "{r}");
    let nota: Value = serde_json::from_str(texto_do_resultado(&r)).unwrap();
    assert_eq!(nota, get(a, "/v1/ler?caminho=Cafeteira", &token).json());
    assert_eq!(nota["caminho"], "Cafeteira.md");
    assert!(nota["texto"].as_str().unwrap().contains("café forte"));
    // Com subpasta e extensão.
    let r = chamar(
        a,
        &token,
        "ler",
        &json!({"caminho": "projetos/Projeto Alfa.md"}),
    );
    assert!(texto_do_resultado(&r).contains("Prazo: sexta"));
    // Nota inexistente: erro da ferramenta, não do protocolo.
    let r = chamar(a, &token, "ler", &json!({"caminho": "Fantasma"}));
    assert!(deu_erro(&r), "{r}");
    assert!(r.get("error").is_none());
    assert!(texto_do_resultado(&r).contains("Fantasma"));
}

#[test]
fn ler_fora_do_cofre_da_is_error_sem_vazar_nada() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let irmao = c
        .cofre
        .path()
        .parent()
        .unwrap()
        .join("segredo-irmao-h3b.md");
    fs::write(&irmao, SEGREDO_DE_FORA).unwrap();
    let fora = tempdir().unwrap();
    fs::write(fora.path().join("segredo.md"), SEGREDO_DE_FORA).unwrap();
    let absoluto = fora.path().join("segredo.md").to_str().unwrap().to_owned();
    let servidor = c.subir();
    let a = servidor.endereco();
    for caminho in [
        "../segredo-irmao-h3b".to_owned(),
        "../segredo-irmao-h3b.md".to_owned(),
        "..\\segredo-irmao-h3b.md".to_owned(),
        "projetos/../../segredo-irmao-h3b.md".to_owned(),
        absoluto.clone(),
        absoluto.replace('\\', "/"),
        "/etc/passwd".to_owned(),
        "C:/Windows/win.ini".to_owned(),
        "C:\\Windows\\win.ini".to_owned(),
        "\\\\servidor\\pasta\\x.md".to_owned(),
        "Inicio.md\0".to_owned(),
    ] {
        for ferramenta in ["ler", "backlinks"] {
            let r = chamar(a, &token, ferramenta, &json!({ "caminho": caminho }));
            assert!(deu_erro(&r), "{ferramenta} {caminho:?}: {r}");
            assert!(
                !r.to_string().contains(SEGREDO_DE_FORA),
                "{ferramenta} {caminho:?} vazou"
            );
        }
    }
    let _ = fs::remove_file(irmao);
    // E uma nota de dentro continua abrindo.
    assert!(!deu_erro(&chamar(
        a,
        &token,
        "ler",
        &json!({"caminho": "Inicio"})
    )));
}

#[test]
fn listar_e_backlinks_e_estado_batem_com_as_rotas() {
    let c = Cenario::novo();
    let token = c.token("claude");
    let servidor = c.subir();
    let a = servidor.endereco();

    let r = chamar(a, &token, "listar", &json!({}));
    let todas: Value = serde_json::from_str(texto_do_resultado(&r)).unwrap();
    assert_eq!(todas, get(a, "/v1/listar", &token).json());
    assert_eq!(todas.as_array().unwrap().len(), 3);

    let r = chamar(a, &token, "listar", &json!({"pasta": "projetos"}));
    let lista: Value = serde_json::from_str(texto_do_resultado(&r)).unwrap();
    assert_eq!(lista.as_array().unwrap().len(), 1);
    assert_eq!(lista[0]["caminho"], "projetos/Projeto Alfa.md");

    let r = chamar(a, &token, "listar", &json!({"tag": "cozinha"}));
    let lista: Value = serde_json::from_str(texto_do_resultado(&r)).unwrap();
    assert_eq!(lista, get(a, "/v1/listar?tag=cozinha", &token).json(),);
    let r = chamar(a, &token, "listar", &json!({"limite": 2}));
    let lista: Value = serde_json::from_str(texto_do_resultado(&r)).unwrap();
    assert_eq!(lista.as_array().unwrap().len(), 2);

    let r = chamar(a, &token, "backlinks", &json!({"caminho": "Inicio"}));
    let links: Value = serde_json::from_str(texto_do_resultado(&r)).unwrap();
    assert_eq!(links, get(a, "/v1/backlinks?caminho=Inicio", &token).json());
    let mut origens: Vec<&str> = links
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["origem"].as_str().unwrap())
        .collect();
    origens.sort_unstable();
    assert_eq!(origens, ["Cafeteira.md", "projetos/Projeto Alfa.md"]);
    let r = chamar(
        a,
        &token,
        "backlinks",
        &json!({"caminho": "Inicio", "limite": 1}),
    );
    let links: Value = serde_json::from_str(texto_do_resultado(&r)).unwrap();
    assert_eq!(links.as_array().unwrap().len(), 1);
    let r = chamar(a, &token, "backlinks", &json!({"caminho": "Fantasma"}));
    assert!(deu_erro(&r));

    let r = chamar(a, &token, "estado", &json!({}));
    assert!(!deu_erro(&r));
    let estado: Value = serde_json::from_str(texto_do_resultado(&r)).unwrap();
    assert_eq!(estado, get(a, "/v1/estado", &token).json());
    assert_eq!(estado["fase"], "trancado");
    assert_eq!(estado["notas"], 3);
    // `arguments` pode faltar numa ferramenta sem parâmetros.
    let r = rpc(
        a,
        &token,
        &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"estado"}}),
    );
    assert!(!deu_erro(&r), "{r}");
}

// ---------------------------------------------------------------------------------------------
// stdio (`nota mcp`)
// ---------------------------------------------------------------------------------------------

fn comando_nota() -> Command {
    let mut comando = Command::new(env!("CARGO_BIN_EXE_nota"));
    comando
        .env_remove("NOTA_COFRE")
        .env_remove("NOTA_ESTADO")
        .env_remove("CREDENTIALS_DIRECTORY")
        .env_remove("RUSTIDIAN_DEFAULT_VAULT")
        .env_remove("RUST_NOTES_DEFAULT_VAULT");
    comando
}

/// Um `nota mcp` rodando; as linhas do stdout chegam por um canal para o teste nunca travar.
struct Stdio2 {
    filho: std::process::Child,
    entrada: Option<std::process::ChildStdin>,
    linhas: mpsc::Receiver<String>,
}

impl Stdio2 {
    fn subir(cofre: &str) -> Self {
        let mut filho = comando_nota()
            .args(["mcp", "--cofre", cofre])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("subir nota mcp");
        let saida = filho.stdout.take().unwrap();
        let (envia, linhas) = mpsc::channel();
        std::thread::spawn(move || {
            for linha in BufReader::new(saida).lines().map_while(Result::ok) {
                if envia.send(linha).is_err() {
                    break;
                }
            }
        });
        let entrada = filho.stdin.take();
        Self {
            filho,
            entrada,
            linhas,
        }
    }

    fn enviar(&mut self, linha: &str) {
        let entrada = self.entrada.as_mut().unwrap();
        writeln!(entrada, "{linha}").unwrap();
        entrada.flush().unwrap();
    }

    fn receber(&self) -> String {
        self.linhas
            .recv_timeout(Duration::from_secs(30))
            .expect("o nota mcp não respondeu a tempo")
    }

    fn pedir(&mut self, mensagem: &Value) -> Value {
        self.enviar(&mensagem.to_string());
        let linha = self.receber();
        serde_json::from_str(&linha)
            .unwrap_or_else(|e| panic!("o stdout tem de ser só JSON-RPC ({e}): {linha:?}"))
    }
}

impl Drop for Stdio2 {
    fn drop(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

#[test]
fn nota_mcp_fala_json_rpc_por_linha_no_stdio() {
    let c = Cenario::novo();
    let mut p = Stdio2::subir(c.cofre_str());

    let r = p.pedir(&json!({
        "jsonrpc":"2.0","id":"a","method":"initialize",
        "params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"t","version":"1"}}
    }));
    assert_eq!(r["id"], "a");
    assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(r["result"]["serverInfo"]["name"], "rustidian-nota");

    // Notificação não gera linha de resposta: a próxima linha lida é a do ping.
    p.enviar(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}).to_string());
    let r = p.pedir(&json!({"jsonrpc":"2.0","id":2,"method":"ping"}));
    assert_eq!(r["id"], 2);
    assert_eq!(r["result"], json!({}));

    let r = p.pedir(&json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}));
    assert_eq!(r["result"]["tools"].as_array().unwrap().len(), 5);

    let r = p.pedir(&json!({
        "jsonrpc":"2.0","id":4,"method":"tools/call",
        "params":{"name":"ler","arguments":{"caminho":"Cafeteira"}}
    }));
    assert!(!deu_erro(&r), "{r}");
    assert!(texto_do_resultado(&r).contains("café forte"));

    let r = p.pedir(&json!({
        "jsonrpc":"2.0","id":5,"method":"tools/call",
        "params":{"name":"buscar","arguments":{"consulta":"moka"}}
    }));
    let lista: Value = serde_json::from_str(texto_do_resultado(&r)).unwrap();
    assert_eq!(lista[0]["caminho"], "Cafeteira.md");

    let r = p.pedir(&json!({
        "jsonrpc":"2.0","id":6,"method":"tools/call",
        "params":{"name":"ler","arguments":{"caminho":"../x"}}
    }));
    assert!(deu_erro(&r));

    let r = p.pedir(&json!({
        "jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"estado","arguments":{}}
    }));
    assert!(!deu_erro(&r), "{r}");
    let estado: Value = serde_json::from_str(texto_do_resultado(&r)).unwrap();
    assert_eq!(estado["notas"], 3);

    // JSON quebrado e método desconhecido não derrubam o laço.
    let quebrado = p.pedir(&json!("x"));
    assert_eq!(quebrado["error"]["code"], -32600);
    p.enviar("{quebrado");
    let r: Value = serde_json::from_str(&p.receber()).unwrap();
    assert_eq!(r["error"]["code"], -32700);
    assert_eq!(r["id"], Value::Null);
    let r = p.pedir(&json!({"jsonrpc":"2.0","id":8,"method":"nao/existe"}));
    assert_eq!(r["error"]["code"], -32601);
    // Linha em branco é ignorada.
    p.enviar("");
    let r = p.pedir(&json!({"jsonrpc":"2.0","id":9,"method":"ping"}));
    assert_eq!(r["id"], 9);

    // Fechar o stdin encerra com 0 e o stderr não guarda o que foi pedido.
    drop(p.entrada.take());
    let inicio = std::time::Instant::now();
    let status = loop {
        if let Some(status) = p.filho.try_wait().unwrap() {
            break status;
        }
        assert!(inicio.elapsed() < Duration::from_secs(20), "não saiu");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(status.code(), Some(0));
    let mut stderr = String::new();
    p.filho
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(!stderr.contains("Cafeteira"), "{stderr}");
    assert!(!stderr.contains("moka"), "{stderr}");
}

#[test]
fn nota_mcp_usa_a_variavel_nota_cofre_e_recusa_o_que_nao_e_dele() {
    let c = Cenario::novo();
    // Sem cofre: uso errado.
    let saida = comando_nota()
        .arg("mcp")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(saida.status.code(), Some(2));
    assert!(saida.stdout.is_empty());
    // Opções que não são dele, e texto.
    for extra in [
        vec!["--http", "127.0.0.1:0"],
        vec!["--json"],
        vec!["--limite", "3"],
        vec!["--token-arquivo", "x"],
        vec!["texto"],
    ] {
        let saida = comando_nota()
            .arg("mcp")
            .args(["--cofre", c.cofre_str()])
            .args(&extra)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(saida.status.code(), Some(2), "{extra:?}");
        assert!(saida.stdout.is_empty(), "{extra:?}");
    }
    // Uma pasta que não existe.
    let saida = comando_nota()
        .args(["mcp", "--cofre", "/nao/existe/mesmo"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(saida.status.code(), Some(2));
    // Com NOTA_COFRE e stdin fechado: sai com 0 sem escrever nada.
    let saida = comando_nota()
        .arg("mcp")
        .env("NOTA_COFRE", c.cofre_str())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(saida.status.code(), Some(0), "{:?}", saida.stderr);
    assert!(saida.stdout.is_empty());
}

// ---------------------------------------------------------------------------------------------
// Documentação
// ---------------------------------------------------------------------------------------------

#[test]
fn o_cabecalho_e_o_unit_ensinam_a_registrar_o_mcp_no_claude_code() {
    let mod_rs =
        fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/cli/mod.rs")).unwrap();
    let cabecalho: String = mod_rs
        .lines()
        .take_while(|linha| linha.starts_with("//!"))
        .collect::<Vec<_>>()
        .join("\n");
    let unit = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/packaging/headless/nota.service"
    ))
    .unwrap();
    let comentarios: String = unit
        .lines()
        .filter(|linha| linha.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    for (onde, texto) in [("mod.rs", &cabecalho), ("nota.service", &comentarios)] {
        assert!(
            texto.contains("claude mcp add --transport http rustidian http://100"),
            "{onde}: falta o claude mcp add por HTTP"
        );
        assert!(texto.contains("/mcp"), "{onde}");
        assert!(
            texto.contains("--header \"Authorization: Bearer"),
            "{onde}: falta o cabeçalho"
        );
    }
    assert!(cabecalho.contains("nota mcp"), "mod.rs: falta o stdio");
}
