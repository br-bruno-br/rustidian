//! O servidor HTTP só de leitura do `nota servico` (H3a do plano headless): `--http`, os tokens
//! por aparelho (`nota http-token`), o limite de falhas e as rotas `/v1/...`.
//!
//! A maior parte dos testes sobe o servidor pela lib, em `127.0.0.1` e porta 0, com um cofre
//! temporário. Alguns rodam o `nota servico` de verdade (`CARGO_BIN_EXE_nota`) para provar a
//! ligação: o `--http`, as leituras com o serviço trancado e o que vai para o stderr.
//! Nada aqui usa rede externa; os tokens vêm de `nota http-token novo`.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rustidian::cli::estado::Estado;
use rustidian::cli::http::{ConfigHttp, Limites, ServidorHttp, validar_endereco};
use rustidian::cli::servico::EstadoServico;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tempfile::{TempDir, tempdir};

const SEGREDO_DE_FORA: &str = "SEGREDO-QUE-FICA-FORA-DO-COFRE";

/// Um cofre pequeno, uma pasta de estado e, fora do cofre, um arquivo que ninguém pode ler.
struct Cenario {
    cofre: TempDir,
    estado: TempDir,
    fora: TempDir,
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
        let fora = tempdir().unwrap();
        fs::write(fora.path().join("segredo.md"), SEGREDO_DE_FORA).unwrap();
        // Um arquivo irmão do cofre: `../segredo-irmao.md` sai do cofre sem sair da pasta temporária.
        Self {
            cofre,
            estado: tempdir().unwrap(),
            fora,
        }
    }

    fn estado(&self) -> Estado {
        Estado::em(self.estado.path())
    }

    fn estado_str(&self) -> &str {
        self.estado.path().to_str().unwrap()
    }

    fn cofre_str(&self) -> &str {
        self.cofre.path().to_str().unwrap()
    }

    fn arquivo_de_tokens(&self) -> PathBuf {
        self.estado.path().join("http-tokens.json")
    }

    /// `nota <args> --estado <estado>` pela lib (os comandos de token não precisam de cofre).
    fn nota(&self, args: &[&str]) -> rustidian::cli::Saida {
        let mut todos: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        todos.extend(["--estado".into(), self.estado_str().to_owned()]);
        rustidian::cli::executar(&todos, None)
    }

    /// Emite um token para `nome` e devolve o que o `nota http-token novo` imprimiu.
    fn token(&self, nome: &str) -> String {
        let saida = self.nota(&["http-token", "novo", "--nome", nome]);
        assert_eq!(saida.codigo, 0, "{}", saida.stderr);
        let token = saida.stdout.trim().to_owned();
        assert!(!token.is_empty() && !token.contains(char::is_whitespace));
        token
    }

    fn subir(&self) -> ServidorHttp {
        self.subir_com(Limites::default())
    }

    fn subir_com(&self, limites: Limites) -> ServidorHttp {
        ServidorHttp::iniciar(
            ConfigHttp {
                endereco: "127.0.0.1:0".parse().unwrap(),
                cofre: self.cofre.path().to_path_buf(),
                estado: self.estado(),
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

/// Manda `bruto` e lê a resposta até o servidor fechar (ele sempre fecha: `Connection: close`).
fn cru(endereco: SocketAddr, bruto: &[u8]) -> Resposta {
    let mut conexao = TcpStream::connect(endereco).unwrap();
    conexao
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    // O servidor pode responder e fechar antes de ler tudo (URL grande demais): a falha de
    // escrita não é do teste.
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

fn pedido(metodo: &str, alvo: &str, token: Option<&str>) -> Vec<u8> {
    let mut texto = format!("{metodo} {alvo} HTTP/1.1\r\nHost: nota\r\nConnection: close\r\n");
    if let Some(token) = token {
        texto.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    texto.push_str("\r\n");
    texto.into_bytes()
}

fn get(endereco: SocketAddr, alvo: &str, token: Option<&str>) -> Resposta {
    cru(endereco, &pedido("GET", alvo, token))
}

fn codificar(texto: &str) -> String {
    texto
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Tokens
// ---------------------------------------------------------------------------------------------

#[test]
fn sem_token_401_com_token_errado_401_e_com_o_certo_200() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let servidor = c.subir();
    let a = servidor.endereco();

    let sem = get(a, "/v1/estado", None);
    assert_eq!(sem.status, 401);
    assert_eq!(sem.cabecalho("WWW-Authenticate"), Some("Bearer"));
    assert!(sem.json()["erro"].is_string());
    assert_eq!(get(a, "/v1/estado", Some("token-errado")).status, 401);
    // Um token que só difere no último caractere.
    let quase = format!("{}x", &token[..token.len() - 1]);
    assert_eq!(get(a, "/v1/estado", Some(&quase)).status, 401);
    // O esquema errado (Basic) e um cabeçalho sem token também.
    let basico = cru(
        a,
        format!("GET /v1/estado HTTP/1.1\r\nHost: x\r\nAuthorization: Basic {token}\r\n\r\n")
            .as_bytes(),
    );
    assert_eq!(basico.status, 401);
    let vazio = cru(
        a,
        b"GET /v1/estado HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer \r\n\r\n",
    );
    assert_eq!(vazio.status, 401);

    let certo = get(a, "/v1/estado", Some(&token));
    assert_eq!(certo.status, 200);
    assert!(
        certo
            .cabecalho("Content-Type")
            .is_some_and(|tipo| tipo.starts_with("application/json"))
    );
    // O esquema não liga para a caixa (RFC 7235).
    let minusculo = cru(
        a,
        format!("GET /v1/estado HTTP/1.1\r\nHost: x\r\nauthorization: bearer {token}\r\n\r\n")
            .as_bytes(),
    );
    assert_eq!(minusculo.status, 200);
}

#[test]
fn token_revogado_da_401_na_hora_e_o_outro_continua() {
    let c = Cenario::novo();
    let do_celular = c.token("celular");
    let do_tablet = c.token("tablet");
    let servidor = c.subir();
    let a = servidor.endereco();
    assert_eq!(get(a, "/v1/estado", Some(&do_celular)).status, 200);
    assert_eq!(get(a, "/v1/estado", Some(&do_tablet)).status, 200);

    let saida = c.nota(&["http-token", "revogar", "--nome", "celular"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(get(a, "/v1/estado", Some(&do_celular)).status, 401);
    assert_eq!(get(a, "/v1/estado", Some(&do_tablet)).status, 200);

    // Revogar o que não existe é erro (1) e não mexe em nada.
    let saida = c.nota(&["http-token", "revogar", "--nome", "celular"]);
    assert_eq!(saida.codigo, 1);
    assert!(saida.stderr.contains("celular"), "{}", saida.stderr);
    assert_eq!(get(a, "/v1/estado", Some(&do_tablet)).status, 200);
}

#[test]
fn o_arquivo_de_tokens_so_tem_o_hash_o_nome_e_a_data_nunca_o_token() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let bruto = fs::read_to_string(c.arquivo_de_tokens()).unwrap();
    assert!(!bruto.contains(&token), "o token em claro está no arquivo");
    let hash: String = Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let json: Value = serde_json::from_str(&bruto).unwrap();
    let registro = &json["tokens"][0];
    assert_eq!(registro["nome"], "celular");
    assert_eq!(registro["hash"], hash.as_str());
    assert!(
        registro["criado"]
            .as_str()
            .is_some_and(|data| data.len() >= 10 && data.starts_with("20")),
        "{registro}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let modo = fs::metadata(c.arquivo_de_tokens())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(modo & 0o777, 0o600);
    }
    // Nada na pasta de estado tem o token em claro.
    for entrada in walkdir::WalkDir::new(c.estado.path()).into_iter().flatten() {
        if entrada.file_type().is_file() {
            let bytes = fs::read(entrada.path()).unwrap();
            assert!(
                !bytes
                    .windows(token.len())
                    .any(|janela| janela == token.as_bytes()),
                "{}",
                entrada.path().display()
            );
        }
    }
}

#[test]
fn o_token_e_forte_e_diferente_a_cada_vez_e_listar_nunca_mostra_o_hash() {
    let c = Cenario::novo();
    let um = c.token("um");
    let dois = c.token("dois");
    assert_ne!(um, dois);
    // 32 bytes em base64url dão 43 caracteres; o prefixo não conta.
    assert!(um.len() >= 43, "{um}");
    let corpo = um.rsplit('_').next().unwrap();
    assert!(
        corpo
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "{um}"
    );

    let hash_do_um: String = Sha256::digest(um.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let texto = c.nota(&["http-token", "listar"]);
    assert_eq!(texto.codigo, 0, "{}", texto.stderr);
    assert!(texto.stdout.contains("um") && texto.stdout.contains("dois"));
    for saida in [
        &texto.stdout,
        &texto.stderr,
        &c.nota(&["http-token", "listar", "--json"]).stdout,
    ] {
        assert!(!saida.contains(&hash_do_um), "{saida}");
        assert!(!saida.contains(&um), "{saida}");
    }
    let json: Value =
        serde_json::from_str(&c.nota(&["http-token", "listar", "--json"]).stdout).unwrap();
    assert_eq!(json.as_array().unwrap().len(), 2);
    assert_eq!(json[0]["nome"], "um");
    assert!(json[0]["criado"].is_string());
    assert!(json[0].get("hash").is_none());
    assert!(json[0].get("token").is_none());

    // O mesmo nome duas vezes: recusado, e o primeiro token continua valendo.
    let repetido = c.nota(&["http-token", "novo", "--nome", "UM"]);
    assert_eq!(repetido.codigo, 1);
    assert!(repetido.stderr.contains("Já existe"), "{}", repetido.stderr);
    let servidor = c.subir();
    assert_eq!(
        get(servidor.endereco(), "/v1/estado", Some(&um)).status,
        200
    );
}

#[test]
fn http_token_pede_o_subcomando_e_o_nome() {
    let c = Cenario::novo();
    for args in [
        &["http-token"][..],
        &["http-token", "voar"][..],
        &["http-token", "novo"][..],
        &["http-token", "revogar"][..],
        &["http-token", "novo", "--nome", ""][..],
        &["http-token", "listar", "--nome", "x"][..],
        &["estado", "--nome", "x"][..],
    ] {
        let saida = c.nota(args);
        assert_eq!(saida.codigo, 2, "{args:?}: {}", saida.stderr);
        assert!(saida.stdout.is_empty(), "{args:?}");
    }
    assert!(!c.arquivo_de_tokens().exists(), "nada foi gravado");
}

// ---------------------------------------------------------------------------------------------
// Limite de falhas
// ---------------------------------------------------------------------------------------------

#[test]
fn dez_falhas_seguidas_do_mesmo_ip_levam_a_429_por_um_tempo() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let servidor = c.subir();
    let a = servidor.endereco();
    for tentativa in 1..=10 {
        let resposta = get(a, "/v1/estado", Some("chute"));
        assert_eq!(resposta.status, 401, "tentativa {tentativa}");
    }
    let bloqueada = get(a, "/v1/estado", Some("chute"));
    assert_eq!(bloqueada.status, 429);
    assert!(
        bloqueada
            .cabecalho("Retry-After")
            .and_then(|s| s.parse::<u64>().ok())
            .is_some_and(|s| (1..=60).contains(&s)),
        "{:?}",
        bloqueada.cabecalhos
    );
    // Durante o bloqueio nem o token certo passa: o atacante não descobre se acertou.
    assert_eq!(get(a, "/v1/estado", Some(&token)).status, 429);
}

#[test]
fn o_bloqueio_acaba_e_um_acerto_zera_a_contagem() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let servidor = c.subir_com(Limites {
        falhas: 3,
        bloqueio: Duration::from_secs(1),
    });
    let a = servidor.endereco();
    // Duas falhas, um acerto, duas falhas: a contagem recomeçou, nada de 429.
    for _ in 0..2 {
        assert_eq!(get(a, "/v1/estado", Some("chute")).status, 401);
    }
    assert_eq!(get(a, "/v1/estado", Some(&token)).status, 200);
    for _ in 0..2 {
        assert_eq!(get(a, "/v1/estado", Some("chute")).status, 401);
    }
    assert_eq!(get(a, "/v1/estado", Some("chute")).status, 401);
    assert_eq!(get(a, "/v1/estado", Some("chute")).status, 429);
    std::thread::sleep(Duration::from_millis(1300));
    assert_eq!(get(a, "/v1/estado", Some(&token)).status, 200);
}

// ---------------------------------------------------------------------------------------------
// Rotas
// ---------------------------------------------------------------------------------------------

#[test]
fn estado_e_o_estado_do_servico_sem_segredos() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let servidor = c.subir();
    let resposta = get(servidor.endereco(), "/v1/estado", Some(&token));
    assert_eq!(resposta.status, 200);
    let json = resposta.json();
    assert_eq!(json["destravado"], false);
    assert_eq!(json["fase"], "trancado");
    assert_eq!(json["notas"], 3);
    assert_eq!(json["token"], "arquivo");
    let texto = resposta.corpo.to_lowercase();
    for proibido in ["segredo", "frase", "chave", &token.to_lowercase()] {
        assert!(!texto.contains(proibido), "{proibido} em {texto}");
    }
}

#[test]
fn buscar_devolve_o_json_do_cli() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let servidor = c.subir();
    let a = servidor.endereco();
    let resposta = get(a, "/v1/buscar?q=caf%C3%A9%20forte", Some(&token));
    assert_eq!(resposta.status, 200, "{}", resposta.corpo);
    let json = resposta.json();
    let lista = json.as_array().unwrap();
    assert_eq!(lista.len(), 1, "{json}");
    assert_eq!(lista[0]["caminho"], "Cafeteira.md");
    assert_eq!(lista[0]["titulo"], "Cafeteira");
    assert_eq!(lista[0]["linha"], 3);
    assert!(lista[0]["trecho"].as_str().unwrap().contains("café forte"));

    // Sem resultado: 200 e lista vazia (não é erro). `+` é espaço, como no formulário.
    let vazio = get(a, "/v1/buscar?q=nada+disso+existe", Some(&token));
    assert_eq!(vazio.status, 200);
    assert_eq!(vazio.json(), serde_json::json!([]));

    // O limite vale; um limite ruim e a falta do `q` são 400.
    let todas = get(a, "/v1/buscar?q=Inicio", Some(&token)).json();
    assert!(todas.as_array().unwrap().len() >= 2);
    let uma = get(a, "/v1/buscar?q=Inicio&limite=1", Some(&token)).json();
    assert_eq!(uma.as_array().unwrap().len(), 1);
    for alvo in [
        "/v1/buscar",
        "/v1/buscar?q=",
        "/v1/buscar?q=x&limite=0",
        "/v1/buscar?q=x&limite=abc",
        "/v1/buscar?q=x&limite=-1",
        "/v1/buscar?q=%FF%FE",
    ] {
        let ruim = get(a, alvo, Some(&token));
        assert_eq!(ruim.status, 400, "{alvo}: {}", ruim.corpo);
        assert!(ruim.json()["erro"].is_string());
    }
    // Uma busca que o app recusa (parêntese aberto) também é 400, com o motivo.
    assert_eq!(get(a, "/v1/buscar?q=%28x", Some(&token)).status, 400);
}

#[test]
fn o_texto_da_busca_nunca_vira_opcao() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let servidor = c.subir();
    // `--cofre` e `--estado` seriam opções do CLI se o texto fosse mal repassado.
    for q in ["--cofre etc", "--json", "-h", "--estado x"] {
        let resposta = get(
            servidor.endereco(),
            &format!("/v1/buscar?q={}", codificar(q)),
            Some(&token),
        );
        assert_eq!(resposta.status, 200, "{q}: {}", resposta.corpo);
        // Texto de busca, não opção: a resposta é a lista JSON (o `-` na frente é negação).
        assert!(resposta.json().is_array(), "{q}: {}", resposta.corpo);
        assert!(!resposta.corpo.contains("Uso:"), "{q}");
    }
}

#[test]
fn ler_devolve_a_nota_em_json_com_os_bytes_do_arquivo() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let servidor = c.subir();
    let a = servidor.endereco();
    let resposta = get(a, "/v1/ler?caminho=Cafeteira", Some(&token));
    assert_eq!(resposta.status, 200, "{}", resposta.corpo);
    let json = resposta.json();
    assert_eq!(json["caminho"], "Cafeteira.md");
    assert_eq!(json["titulo"], "Cafeteira");
    assert_eq!(json["tags"], serde_json::json!(["cozinha"]));
    assert!(
        json["texto"].as_str().unwrap().contains("\r\n"),
        "CRLF fica"
    );

    let com_pasta = get(
        a,
        &format!("/v1/ler?caminho={}", codificar("projetos/Projeto Alfa.md")),
        Some(&token),
    );
    assert_eq!(com_pasta.status, 200);
    assert_eq!(com_pasta.json()["caminho"], "projetos/Projeto Alfa.md");
    let apelido = get(a, "/v1/ler?caminho=Inicio", Some(&token)).json();
    assert_eq!(apelido["apelidos"], serde_json::json!(["Casa"]));

    assert_eq!(get(a, "/v1/ler", Some(&token)).status, 400);
    let sumida = get(a, "/v1/ler?caminho=Fantasma", Some(&token));
    assert_eq!(sumida.status, 404);
    assert!(sumida.json()["erro"].as_str().unwrap().contains("Fantasma"));
}

#[test]
fn ler_fora_do_cofre_e_recusado_de_todo_jeito() {
    let c = Cenario::novo();
    let token = c.token("celular");
    // A nota de fora, ao lado do cofre e num caminho absoluto.
    let irmao = c
        .cofre
        .path()
        .parent()
        .unwrap()
        .join("segredo-irmao-h3a.md");
    fs::write(&irmao, SEGREDO_DE_FORA).unwrap();
    let absoluto = c.fora.path().join("segredo.md");
    let absoluto = absoluto.to_str().unwrap().to_owned();
    // Um atalho dentro do cofre que aponta para fora: só onde o sistema deixa criar.
    let atalho = c.cofre.path().join("atalho.md");
    let tem_atalho = criar_atalho(&absoluto, &atalho);

    let servidor = c.subir();
    let a = servidor.endereco();
    let mut pedidos: Vec<String> = vec![
        "../segredo-irmao-h3a".into(),
        "../segredo-irmao-h3a.md".into(),
        "..\\segredo-irmao-h3a.md".into(),
        "projetos/../../segredo-irmao-h3a.md".into(),
        "%2e%2e/segredo-irmao-h3a.md".into(),
        absoluto.clone(),
        absoluto.replace('\\', "/"),
        "/etc/passwd".into(),
        "C:/Windows/win.ini".into(),
        "C:\\Windows\\win.ini".into(),
        "\\\\servidor\\pasta\\x.md".into(),
        "Inicio.md\0".into(),
    ];
    if tem_atalho {
        pedidos.push("atalho".into());
        pedidos.push("atalho.md".into());
    }
    for caminho in &pedidos {
        // Duas formas: o valor já codificado e o `%2e%2e` cru que o servidor decodifica.
        let alvos = [
            format!("/v1/ler?caminho={}", codificar(caminho)),
            format!("/v1/ler?caminho={caminho}"),
        ];
        for alvo in alvos {
            if alvo.contains(' ') || alvo.contains('\0') || alvo.contains('\\') {
                continue;
            }
            let resposta = get(a, &alvo, Some(&token));
            assert!(
                matches!(resposta.status, 400 | 404),
                "{caminho:?} deu {} ({})",
                resposta.status,
                resposta.corpo
            );
            assert!(
                !resposta.corpo.contains(SEGREDO_DE_FORA),
                "{caminho:?} vazou o arquivo de fora"
            );
        }
    }
    // O mesmo vale para os backlinks de uma nota de fora.
    let fora = get(
        a,
        "/v1/backlinks?caminho=..%2Fsegredo-irmao-h3a.md",
        Some(&token),
    );
    assert!(matches!(fora.status, 400 | 404), "{}", fora.corpo);
    assert!(!fora.corpo.contains(SEGREDO_DE_FORA));
    // E uma nota de dentro continua abrindo (o teste não passou por tudo ser recusado).
    assert_eq!(get(a, "/v1/ler?caminho=Inicio", Some(&token)).status, 200);
    let _ = fs::remove_file(irmao);
}

/// Cria `atalho` apontando para `alvo`. `false` quando o sistema não deixa (Windows sem permissão).
fn criar_atalho(alvo: &str, atalho: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(alvo, atalho).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(alvo, atalho).is_ok()
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (alvo, atalho);
        false
    }
}

#[test]
fn listar_e_backlinks_devolvem_json() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let servidor = c.subir();
    let a = servidor.endereco();

    let listar = get(a, "/v1/listar", Some(&token));
    assert_eq!(listar.status, 200, "{}", listar.corpo);
    let notas = listar.json();
    let caminhos: Vec<&str> = notas
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["caminho"].as_str().unwrap())
        .collect();
    assert_eq!(caminhos.len(), 3, "{caminhos:?}");
    assert!(caminhos.contains(&"projetos/Projeto Alfa.md"));
    assert!(
        !caminhos.iter().any(|c| c.contains(".obsidian")),
        "{caminhos:?}"
    );
    let filtrada = get(a, "/v1/listar?tag=projeto", Some(&token)).json();
    assert_eq!(filtrada.as_array().unwrap().len(), 1);
    let pasta = get(a, "/v1/listar?pasta=projetos", Some(&token)).json();
    assert_eq!(pasta[0]["caminho"], "projetos/Projeto Alfa.md");
    let limitada = get(a, "/v1/listar?limite=2", Some(&token)).json();
    assert_eq!(limitada.as_array().unwrap().len(), 2);

    let backlinks = get(a, "/v1/backlinks?caminho=Inicio", Some(&token));
    assert_eq!(backlinks.status, 200, "{}", backlinks.corpo);
    let origens: Vec<String> = backlinks
        .json()
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["origem"].as_str().unwrap().to_owned())
        .collect();
    assert!(origens.contains(&"Cafeteira.md".to_owned()), "{origens:?}");
    assert!(origens.contains(&"projetos/Projeto Alfa.md".to_owned()));
    let primeiro = &backlinks.json()[0];
    assert!(primeiro["linha"].is_number() && primeiro["trecho"].is_string());

    // Nota que existe e ninguém linka: lista vazia. Nota que não existe: 404. Sem o parâmetro: 400.
    let ninguem = get(a, "/v1/backlinks?caminho=Cafeteira", Some(&token));
    assert_eq!(ninguem.status, 200);
    assert!(!ninguem.json().as_array().unwrap().is_empty());
    assert_eq!(
        get(a, "/v1/backlinks?caminho=Fantasma", Some(&token)).status,
        404
    );
    assert_eq!(get(a, "/v1/backlinks", Some(&token)).status, 400);
}

#[test]
fn uma_nota_nova_no_disco_aparece_logo_nas_leituras() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let servidor = c.subir();
    let a = servidor.endereco();
    assert_eq!(get(a, "/v1/ler?caminho=Nova", Some(&token)).status, 404);
    fs::write(
        c.cofre.path().join("Nova.md"),
        "# Nova\n\nchegou pela sync\n",
    )
    .unwrap();
    // O índice em memória pode demorar alguns segundos para notar; a nota em si já está no disco.
    let inicio = Instant::now();
    loop {
        let resposta = get(a, "/v1/ler?caminho=Nova", Some(&token));
        if resposta.status == 200 {
            assert!(resposta.json()["texto"].as_str().unwrap().contains("sync"));
            break;
        }
        assert!(inicio.elapsed() < Duration::from_secs(15), "nunca apareceu");
        std::thread::sleep(Duration::from_millis(300));
    }
}

#[test]
fn rota_desconhecida_404_e_outro_metodo_405() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let servidor = c.subir();
    let a = servidor.endereco();
    for alvo in [
        "/",
        "/v1",
        "/v1/",
        "/v1/estado/",
        "/v1/nao-existe",
        "/v1/destravar?frase=x",
        "/v2/estado",
        "/estado",
        "http://exemplo.com/v1/estado",
    ] {
        let resposta = get(a, alvo, Some(&token));
        assert_eq!(resposta.status, 404, "{alvo}");
        assert!(resposta.json()["erro"].is_string());
    }
    for metodo in ["POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"] {
        let resposta = cru(a, &pedido(metodo, "/v1/estado", Some(&token)));
        assert_eq!(resposta.status, 405, "{metodo}");
        assert_eq!(resposta.cabecalho("Allow"), Some("GET"), "{metodo}");
    }
    // Quem não tem token não descobre quais rotas existem: 401 primeiro.
    assert_eq!(get(a, "/v1/nao-existe", None).status, 401);
    assert_eq!(cru(a, &pedido("POST", "/v1/estado", None)).status, 401);
}

#[test]
fn url_cabecalhos_e_corpo_grandes_demais_sao_recusados() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let servidor = c.subir();
    let a = servidor.endereco();

    let longa = format!("/v1/buscar?q={}", "a".repeat(9 * 1024));
    assert_eq!(get(a, &longa, Some(&token)).status, 414);
    // Uns 8 KB de URL ainda passam.
    let quase = format!("/v1/buscar?q={}", "a".repeat(7 * 1024));
    assert_eq!(get(a, &quase, Some(&token)).status, 200);

    let mut muitos = pedido("GET", "/v1/estado", Some(&token));
    muitos.truncate(muitos.len() - 2);
    muitos.extend_from_slice(format!("X-Enchimento: {}\r\n\r\n", "b".repeat(40 * 1024)).as_bytes());
    assert_eq!(cru(a, &muitos).status, 431);

    let mut corpo = format!(
        "GET /v1/estado HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nContent-Length: 10485760\r\n\r\n"
    )
    .into_bytes();
    corpo.extend_from_slice(&[b'x'; 2048]);
    assert_eq!(cru(a, &corpo).status, 413);
    let chunked = cru(
        a,
        format!(
            "GET /v1/estado HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
        )
        .as_bytes(),
    );
    assert_eq!(chunked.status, 400);

    // Lixo no lugar de uma requisição.
    assert_eq!(cru(a, b"isto nao e http\r\n\r\n").status, 400);
    // E o servidor segue de pé.
    assert_eq!(get(a, "/v1/estado", Some(&token)).status, 200);
}

#[test]
fn um_cliente_que_conecta_e_nao_fala_nao_trava_os_outros() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let servidor = c.subir();
    let a = servidor.endereco();
    let parados: Vec<TcpStream> = (0..5).map(|_| TcpStream::connect(a).unwrap()).collect();
    assert_eq!(get(a, "/v1/estado", Some(&token)).status, 200);
    drop(parados);
}

// ---------------------------------------------------------------------------------------------
// Endereço
// ---------------------------------------------------------------------------------------------

#[test]
fn so_aceita_tailscale_e_loopback() {
    for bom in [
        "100.64.0.1:8080",
        "100.100.100.100:80",
        "100.127.255.254:1",
        "127.0.0.1:0",
        "127.0.0.1:8081",
        "[::1]:8081",
        "[fd7a:115c:a1e0::1]:8081",
        "[fd7a:115c:a1e0:ab12:4843:cd96:6200:1]:9",
    ] {
        assert!(validar_endereco(bom).is_ok(), "{bom}");
    }
    for ruim in [
        "0.0.0.0:8080",
        "[::]:8080",
        "192.168.1.10:80",
        "10.0.0.1:80",
        "8.8.8.8:80",
        "100.63.255.255:80",
        "100.128.0.0:80",
        "[fd7a:115c:a1e1::1]:80",
        "[fd7b:115c:a1e0::1]:80",
        "[::ffff:100.64.0.1]:80",
        "[::ffff:127.0.0.1]:80",
        "127.0.0.2:80",
        "100.64.0.1",
        "100.64.0.1:",
        "100.64.0.1:99999",
        "localhost:80",
        "exemplo.com:80",
        "",
    ] {
        let erro = validar_endereco(ruim).expect_err(ruim);
        assert!(!erro.is_empty(), "{ruim}");
    }
    let todas = validar_endereco("0.0.0.0:8080").unwrap_err();
    assert!(
        todas.contains("0.0.0.0") && todas.contains("Tailscale"),
        "{todas}"
    );
}

#[test]
fn a_lib_tambem_recusa_um_endereco_que_nao_e_da_tailscale() {
    let c = Cenario::novo();
    for ruim in ["0.0.0.0:0", "[::]:0", "192.168.0.5:0"] {
        let resultado = ServidorHttp::iniciar(
            ConfigHttp {
                endereco: ruim.parse().unwrap(),
                cofre: c.cofre.path().to_path_buf(),
                estado: c.estado(),
                limites: Limites::default(),
            },
            Arc::new(EstadoServico::default),
        );
        assert!(resultado.is_err(), "{ruim}");
    }
}

// ---------------------------------------------------------------------------------------------
// O processo `nota servico --http`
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

/// O `nota servico` de verdade, com o stderr guardado para a varredura de segredos.
struct Processo {
    filho: Child,
    stderr: Arc<Mutex<String>>,
    leitor: Option<std::thread::JoinHandle<()>>,
}

impl Processo {
    fn esperar_a_linha(&self, trecho: &str) -> String {
        let inicio = Instant::now();
        loop {
            if let Some(linha) = self
                .stderr
                .lock()
                .unwrap()
                .lines()
                .find(|linha| linha.contains(trecho))
            {
                return linha.to_owned();
            }
            assert!(
                inicio.elapsed() < Duration::from_secs(60),
                "o serviço não escreveu {trecho:?}: {}",
                self.stderr.lock().unwrap()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn parar(&mut self) -> String {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
        if let Some(leitor) = self.leitor.take() {
            let _ = leitor.join();
        }
        self.stderr.lock().unwrap().clone()
    }
}

impl Drop for Processo {
    fn drop(&mut self) {
        self.parar();
    }
}

/// Um aparelho "conectado" só no papel (a config tem `connected`), sem servidor: dá para subir
/// o serviço trancado, que é o que as leituras precisam.
fn servico_com_http(c: &Cenario, token_do_sync: &Path, http: &str) -> Processo {
    fs::write(
        c.estado.path().join("sync.json"),
        r#"{"server":"http://127.0.0.1:1","device":"teste","connected":true,"enabled":true}"#,
    )
    .unwrap();
    let mut filho = comando_nota()
        .args([
            "servico",
            "--cofre",
            c.cofre_str(),
            "--estado",
            c.estado_str(),
        ])
        .args(["--token-arquivo", token_do_sync.to_str().unwrap()])
        .args(["--http", http])
        .env("LOCALAPPDATA", c.estado.path())
        .env("XDG_STATE_HOME", c.estado.path())
        .env("HOME", c.estado.path())
        .env("USERPROFILE", c.estado.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let saida = filho.stderr.take().unwrap();
    let guardado = Arc::new(Mutex::new(String::new()));
    let destino = Arc::clone(&guardado);
    let leitor = std::thread::spawn(move || {
        for linha in BufReader::new(saida).lines().map_while(Result::ok) {
            let mut texto = destino.lock().unwrap();
            texto.push_str(&linha);
            texto.push('\n');
        }
    });
    Processo {
        filho,
        stderr: guardado,
        leitor: Some(leitor),
    }
}

fn endereco_do_processo(processo: &Processo) -> SocketAddr {
    let linha = processo.esperar_a_linha("HTTP somente leitura em ");
    let depois = linha.split("HTTP somente leitura em ").nth(1).unwrap();
    depois
        .split_whitespace()
        .next()
        .unwrap()
        .trim_end_matches(['.', ';', ','])
        .parse()
        .unwrap_or_else(|e| panic!("endereço ilegível em {linha:?}: {e}"))
}

#[test]
fn o_servico_com_http_le_com_o_cofre_trancado_e_nunca_destrava_pelo_http() {
    let c = Cenario::novo();
    let token = c.token("celular");
    let token_do_sync = c.fora.path().join("token-do-sync.txt");
    fs::write(&token_do_sync, "nst_token_do_sync_nao_vaza\n").unwrap();
    let mut processo = servico_com_http(&c, &token_do_sync, "127.0.0.1:0");
    let a = endereco_do_processo(&processo);

    assert_eq!(get(a, "/v1/estado", None).status, 401);
    let estado = get(a, "/v1/estado", Some(&token));
    assert_eq!(estado.status, 200, "{}", estado.corpo);
    let json = estado.json();
    assert_eq!(json["destravado"], false);
    assert_eq!(json["fase"], "trancado");
    assert_eq!(json["token"], "arquivo");
    assert_eq!(json["notas"], 3);
    // Trancado, e mesmo assim lê, busca, lista e vê os backlinks: os .md estão em claro no disco.
    assert_eq!(get(a, "/v1/ler?caminho=Inicio", Some(&token)).status, 200);
    assert_eq!(get(a, "/v1/buscar?q=cafeteira", Some(&token)).status, 200);
    assert_eq!(get(a, "/v1/listar", Some(&token)).status, 200);
    assert_eq!(
        get(a, "/v1/backlinks?caminho=Inicio", Some(&token)).status,
        200
    );

    // Nada de destravar (nem de trancar) pelo HTTP: a frase só entra pelo canal local.
    for (metodo, alvo) in [
        ("GET", "/v1/destravar?frase=qualquer"),
        ("POST", "/v1/destravar"),
        ("GET", "/v1/trancar"),
        ("POST", "/v1/estado"),
    ] {
        let resposta = cru(a, &pedido(metodo, alvo, Some(&token)));
        assert!(matches!(resposta.status, 404 | 405), "{metodo} {alvo}");
    }
    let depois = get(a, "/v1/estado", Some(&token)).json();
    assert_eq!(depois["destravado"], false);

    let stderr = processo.parar();
    assert!(stderr.contains("HTTP somente leitura"), "{stderr}");
    for proibido in [
        token.as_str(),
        "nst_token_do_sync_nao_vaza",
        "Bearer",
        "Authorization",
    ] {
        assert!(!stderr.contains(proibido), "o stderr tem {proibido:?}");
    }
}

#[test]
fn o_servico_recusa_endereco_fora_da_tailscale_com_codigo_2() {
    let c = Cenario::novo();
    fs::write(c.estado.path().join("sync.json"), "{}").unwrap();
    let token_do_sync = c.fora.path().join("token.txt");
    fs::write(&token_do_sync, "nst_x\n").unwrap();
    for ruim in ["0.0.0.0:8080", "[::]:8080", "192.168.0.9:80", "100.64.0.1"] {
        let saida = comando_nota()
            .args([
                "servico",
                "--cofre",
                c.cofre_str(),
                "--estado",
                c.estado_str(),
            ])
            .args(["--token-arquivo", token_do_sync.to_str().unwrap()])
            .args(["--http", ruim])
            .output()
            .unwrap();
        assert_eq!(saida.status.code(), Some(2), "{ruim}");
        assert!(saida.stdout.is_empty());
        let erro = String::from_utf8_lossy(&saida.stderr);
        assert!(erro.contains("--http"), "{ruim}: {erro}");
        assert!(erro.contains("Tailscale"), "{ruim}: {erro}");
    }
    // `--http` só vale para o `servico`.
    let saida = comando_nota()
        .args(["listar", "--cofre", c.cofre_str(), "--http", "127.0.0.1:0"])
        .output()
        .unwrap();
    assert_eq!(saida.status.code(), Some(2));
}

#[test]
fn o_comentario_do_unit_ensina_o_http_o_token_e_cria_a_pasta_antes() {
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
    assert!(comentarios.contains("--http"), "falta o --http");
    assert!(comentarios.contains("nota http-token novo --nome"));
    assert!(comentarios.contains("nota http-token revogar --nome"));
    assert!(comentarios.contains("sudo install -d -o USUARIO -m 0700 /var/lib/nota"));
    // A pasta é criada ANTES do `nota conectar`.
    let pasta = comentarios
        .find("install -d -o USUARIO -m 0700 /var/lib/nota")
        .unwrap();
    let conectar = comentarios.find("nota conectar --cofre").unwrap();
    assert!(pasta < conectar, "criar a pasta vem antes de conectar");
}

/// No Windows, Ctrl+C e Ctrl+Break fazem o serviço sair limpo (código 0, `controle.json` apagado),
/// como o SIGTERM no Linux. O evento só chega a um processo que divide o console com o teste;
/// sem console (um agente sem terminal) o teste avisa e não prova nada.
#[cfg(windows)]
#[test]
fn ctrl_break_no_windows_faz_o_servico_sair_limpo() {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent};
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

    let c = Cenario::novo();
    fs::write(
        c.estado.path().join("sync.json"),
        r#"{"server":"http://127.0.0.1:1","device":"teste","connected":true,"enabled":true}"#,
    )
    .unwrap();
    let token = c.fora.path().join("t.txt");
    fs::write(
        &token, "nst_x
",
    )
    .unwrap();
    let mut filho = comando_nota()
        .args([
            "servico",
            "--cofre",
            c.cofre_str(),
            "--estado",
            c.estado_str(),
        ])
        .args(["--token-arquivo", token.to_str().unwrap()])
        .creation_flags(CREATE_NEW_PROCESS_GROUP)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let controle = c.estado.path().join("controle.json");
    let inicio = Instant::now();
    while !controle.exists() {
        assert!(
            inicio.elapsed() < Duration::from_secs(30),
            "o serviço não subiu"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // SAFETY: só pede o evento ao grupo do filho.
    let enviado = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, filho.id()) };
    if enviado == 0 {
        let _ = filho.kill();
        let _ = filho.wait();
        eprintln!("sem console neste teste: o Ctrl+Break não pôde ser enviado (nada provado)");
        return;
    }
    let inicio = Instant::now();
    let codigo = loop {
        if let Some(status) = filho.try_wait().unwrap() {
            break status;
        }
        if inicio.elapsed() > Duration::from_secs(20) {
            let _ = filho.kill();
            let _ = filho.wait();
            panic!("o serviço não saiu com Ctrl+Break");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(codigo.success(), "saiu com {codigo:?}");
    assert!(!controle.exists(), "o arquivo de controle foi apagado");
}
