//! O `nota` como aparelho de sincronização (H2 do plano headless): `conectar`, `servico`,
//! `destravar`, `trancar` e `estado`, contra um `nota-servidor` de verdade em `127.0.0.1`.
//!
//! O "outro aparelho" (o PC) é montado como em `tests/sync_behavior.rs`: `connect_vault` e
//! `start_for_vault` com um cofre de credenciais em memória. O `nota` roda como o executável de
//! verdade (`CARGO_BIN_EXE_nota`) ou, quando o teste precisa de tempos curtos, pela lib.
//! Nada aqui usa o token real nem a rede externa.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nota_servidor::{ConfigServidor, ServidorLocal, tokens};
use rustidian::cli::controle::{self, Canal};
use rustidian::cli::estado::Estado;
use rustidian::cli::servico::{
    EstadoServico, NOME_DA_FRASE, PorCredencial, Servico, destravar_ao_subir, vigiar,
};
use rustidian::cli::token::{OrigemToken, TokenServico};
use rustidian::sync::config::SyncFiles;
use rustidian::sync::connect::ConnectError;
use rustidian::sync::connect::{Credentials, Outcome, connect_vault, load_secrets};
use rustidian::sync::gate::SaveGate;
use rustidian::sync::runner::{SyncRunner, Timing, start_for_vault};
use rustidian::sync::secrets::MemoryStore;

const FRASE: &str = "correct horse battery staple";
const ESPERA: Duration = Duration::from_secs(60);

struct Servidor {
    dados: tempfile::TempDir,
    _rodando: ServidorLocal,
}

impl Servidor {
    fn novo() -> Self {
        let dados = tempfile::tempdir().unwrap();
        let rodando = ServidorLocal::iniciar(ConfigServidor {
            dados: dados.path().to_path_buf(),
            escutar: "127.0.0.1:0".parse().unwrap(),
            permitir_todas_interfaces: false,
        })
        .unwrap();
        Self {
            dados,
            _rodando: rodando,
        }
    }

    fn url(&self) -> String {
        format!("http://{}", self._rodando.endereco())
    }

    fn token(&self, aparelho: &str) -> String {
        tokens::novo(self.dados.path(), aparelho).unwrap()
    }
}

/// O PC: um aparelho do app, com chave K e um cofre próprio. É quem cria K.
struct Pc {
    cofre: tempfile::TempDir,
    _estado: tempfile::TempDir,
    store: Arc<MemoryStore>,
    runner: SyncRunner,
}

fn rapido() -> Timing {
    Timing {
        interval: Duration::from_secs(3600),
        after_save: Duration::from_millis(200),
        longest_wait: Duration::from_secs(2),
    }
}

impl Pc {
    fn novo(servidor: &Servidor) -> Self {
        let cofre = tempfile::tempdir().unwrap();
        let estado = tempfile::tempdir().unwrap();
        let arquivos = SyncFiles {
            config: estado.path().join("sync.json"),
            database: estado.path().join("sync.redb"),
        };
        let store = Arc::new(MemoryStore::default());
        let resultado = connect_vault(
            &arquivos,
            &*store,
            cofre.path(),
            &Credentials {
                server: servidor.url(),
                device: "pc".into(),
                token: servidor.token("pc"),
                passphrase: FRASE.into(),
            },
        )
        .unwrap();
        assert_eq!(resultado, Outcome::Created);
        let runner = start_for_vault(
            &arquivos,
            &*store,
            cofre.path(),
            Arc::new(SaveGate::default()),
            rapido(),
            || {},
        )
        .unwrap();
        runner
            .wait_for_cycle(0, ESPERA)
            .expect("primeiro ciclo do pc");
        Self {
            cofre,
            _estado: estado,
            store,
            runner,
        }
    }

    fn escrever(&self, relativo: &str, texto: &str) {
        let caminho = self.cofre.path().join(relativo);
        fs::create_dir_all(caminho.parent().unwrap()).unwrap();
        fs::write(caminho, texto).unwrap();
    }

    fn ler(&self, relativo: &str) -> Option<String> {
        fs::read_to_string(self.cofre.path().join(relativo)).ok()
    }

    fn sincronizar(&self) {
        let antes = self.runner.status().cycles;
        self.runner.sync_now();
        self.runner
            .wait_for_cycle(antes, ESPERA)
            .expect("ciclo do pc");
    }

    /// Os bytes de K, para a varredura do disco.
    fn chave(&self) -> [u8; 32] {
        let (chave, _) = load_secrets(&*self.store, self.cofre.path()).unwrap();
        *chave.bytes()
    }
}

/// O que o `nota` imprimiu e como terminou.
struct Saida {
    codigo: i32,
    stdout: String,
    stderr: String,
}

fn executavel() -> Command {
    let mut comando = Command::new(env!("CARGO_BIN_EXE_nota"));
    comando.env_remove("NOTA_COFRE");
    comando.env_remove("NOTA_ESTADO");
    comando.env_remove("CREDENTIALS_DIRECTORY");
    comando
}

fn nota(args: &[&str], stdin: &str) -> Saida {
    let mut filho = executavel()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Um filho que sai sem ler o stdin fecha o pipe: a falha de escrita não é do teste.
    let _ = filho.stdin.take().unwrap().write_all(stdin.as_bytes());
    let saida = filho.wait_with_output().unwrap();
    Saida {
        codigo: saida.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&saida.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&saida.stderr).into_owned(),
    }
}

/// O aparelho headless: um cofre e uma pasta de estado, e o arquivo com o token.
struct Headless {
    cofre: tempfile::TempDir,
    estado: tempfile::TempDir,
    /// Só segura a pasta do arquivo do token até o fim do teste.
    _fora: tempfile::TempDir,
    token_arquivo: PathBuf,
    /// O token em claro, só para o teste procurá-lo no disco.
    token: String,
}

impl Headless {
    fn novo(servidor: &Servidor) -> Self {
        let fora = tempfile::tempdir().unwrap();
        let token_arquivo = fora.path().join("token.txt");
        let token = servidor.token("re-servidor");
        fs::write(&token_arquivo, format!("{token}\n")).unwrap();
        Self {
            cofre: tempfile::tempdir().unwrap(),
            estado: tempfile::tempdir().unwrap(),
            _fora: fora,
            token_arquivo,
            token,
        }
    }

    fn cofre(&self) -> &str {
        self.cofre.path().to_str().unwrap()
    }

    fn estado(&self) -> &str {
        self.estado.path().to_str().unwrap()
    }

    fn token_arquivo(&self) -> &str {
        self.token_arquivo.to_str().unwrap()
    }

    /// `nota servico` de verdade, com o token pelo `--token-arquivo` (o jeito do desenvolvimento).
    fn servico(&self) -> ProcessoServico {
        self.servico_com(&["--token-arquivo", self.token_arquivo()], None)
    }

    /// `nota servico` de verdade, com `extra` nos argumentos e, se houver, `CREDENTIALS_DIRECTORY`.
    fn servico_com(&self, extra: &[&str], credenciais: Option<&Path>) -> ProcessoServico {
        let mut comando = executavel();
        comando
            .args([
                "servico",
                "--cofre",
                self.cofre(),
                "--estado",
                self.estado(),
            ])
            .args(extra)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(pasta) = credenciais {
            comando.env("CREDENTIALS_DIRECTORY", pasta);
        }
        ProcessoServico(comando.spawn().unwrap())
    }

    fn conectar(&self, servidor: &Servidor, frase: &str) -> Saida {
        nota(
            &[
                "conectar",
                "--cofre",
                self.cofre(),
                "--estado",
                self.estado(),
                "--servidor",
                &servidor.url(),
                "--token-arquivo",
                self.token_arquivo.to_str().unwrap(),
                "--aparelho",
                "re-servidor",
            ],
            &format!("{frase}\n"),
        )
    }
}

/// Todo arquivo de uma pasta, com o conteúdo.
fn arquivos(pasta: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut achados = Vec::new();
    for entrada in walkdir::WalkDir::new(pasta).into_iter().flatten() {
        if entrada.file_type().is_file() {
            achados.push((
                entrada.path().to_path_buf(),
                fs::read(entrada.path()).unwrap_or_default(),
            ));
        }
    }
    achados
}

fn contem(palheiro: &[u8], agulha: &[u8]) -> bool {
    !agulha.is_empty()
        && palheiro
            .windows(agulha.len())
            .any(|janela| janela == agulha)
}

/// Procura K (bytes, hex minúsculo e maiúsculo, base64), a frase e o token em todo arquivo das
/// pastas. Devolve os arquivos que têm algum deles.
fn vazamentos(pastas: &[&Path], chave: &[u8; 32], frase: &str, token: &str) -> Vec<String> {
    use base64::Engine as _;
    let hex: String = chave.iter().map(|b| format!("{b:02x}")).collect();
    let mut agulhas: Vec<(&str, Vec<u8>)> = vec![
        ("K em bytes", chave.to_vec()),
        ("K em hex", hex.clone().into_bytes()),
        ("K em HEX", hex.to_uppercase().into_bytes()),
        ("frase", frase.as_bytes().to_vec()),
        ("token", token.as_bytes().to_vec()),
    ];
    for motor in [
        base64::engine::general_purpose::STANDARD,
        base64::engine::general_purpose::URL_SAFE,
        base64::engine::general_purpose::STANDARD_NO_PAD,
        base64::engine::general_purpose::URL_SAFE_NO_PAD,
    ] {
        agulhas.push(("K em base64", motor.encode(chave).into_bytes()));
    }
    let mut achados = Vec::new();
    for pasta in pastas {
        for (caminho, bytes) in arquivos(pasta) {
            for (nome, agulha) in &agulhas {
                if contem(&bytes, agulha) {
                    achados.push(format!("{}: {nome}", caminho.display()));
                }
            }
        }
    }
    achados
}

#[test]
fn conectar_com_frase_errada_falha_sem_gravar_nada() {
    let servidor = Servidor::novo();
    let _pc = Pc::novo(&servidor);
    let re = Headless::novo(&servidor);

    let saida = re.conectar(&servidor, "uma frase que nao abre nada");
    assert_ne!(saida.codigo, 0, "{}", saida.stderr);
    assert!(
        saida.stderr.contains("Frase secreta incorreta"),
        "{}",
        saida.stderr
    );
    assert!(
        arquivos(re.estado.path()).is_empty(),
        "nem token nem config: {:?}",
        arquivos(re.estado.path())
            .iter()
            .map(|(p, _)| p)
            .collect::<Vec<_>>()
    );
    assert!(!saida.stderr.contains("uma frase que nao abre nada"));
    assert!(!saida.stdout.contains("uma frase que nao abre nada"));
}

#[test]
fn conectar_grava_a_config_mas_nao_k_nem_a_frase_nem_o_token() {
    let servidor = Servidor::novo();
    let pc = Pc::novo(&servidor);
    let re = Headless::novo(&servidor);

    let saida = re.conectar(&servidor, FRASE);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert!(
        saida.stdout.contains("não foi guardada"),
        "{}",
        saida.stdout
    );
    // As instruções para o systemd-creds, com o arquivo de onde o token veio.
    assert!(
        saida.stdout.contains(&format!(
            "sudo systemd-creds encrypt --name=nota-token {} /etc/credstore.encrypted/nota-token",
            re.token_arquivo()
        )),
        "{}",
        saida.stdout
    );
    assert!(saida.stdout.contains("apague"), "{}", saida.stdout);
    assert!(!saida.stdout.contains(&re.token), "o token não é impresso");

    let config = fs::read_to_string(re.estado.path().join("sync.json")).unwrap();
    assert!(config.contains(&servidor.url()), "{config}");
    assert!(
        !re.estado.path().join("token").exists(),
        "nenhuma cópia do token na pasta de estado"
    );

    // Varredura: nem a pasta de estado nem o cofre têm K, a frase nem o token.
    let achados = vazamentos(
        &[re.estado.path(), re.cofre.path()],
        &pc.chave(),
        FRASE,
        &re.token,
    );
    assert!(achados.is_empty(), "vazou: {achados:?}");
}

#[test]
fn chave_salva_e_uma_opcao_desconhecida() {
    let servidor = Servidor::novo();
    let re = Headless::novo(&servidor);
    for comando in ["conectar", "servico", "destravar", "buscar x"] {
        let mut args: Vec<&str> = comando.split(' ').collect();
        args.extend(["--cofre", re.cofre(), "--estado", re.estado()]);
        args.push("--chave-salva");
        let saida = nota(&args, "");
        assert_eq!(saida.codigo, 2, "{comando}: {}", saida.stderr);
        assert!(
            saida.stderr.contains("Opção desconhecida: --chave-salva"),
            "{comando}: {}",
            saida.stderr
        );
        assert!(!saida.stderr.contains("decisão pendente"));
    }
    assert!(arquivos(re.estado.path()).is_empty());
    let ajuda = nota(&["--ajuda"], "");
    assert!(!ajuda.stdout.contains("chave-salva"), "{}", ajuda.stdout);
    assert!(!ajuda.stdout.contains("decisão pendente"));
}

/// Um aparelho headless já conectado (pelo `nota conectar` de verdade) e o serviço dele, em
/// processo, com tempos curtos. O serviço nasce trancado.
fn headless_conectado(servidor: &Servidor) -> (Headless, Servico) {
    let re = Headless::novo(servidor);
    let saida = re.conectar(servidor, FRASE);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let token = TokenServico::novo(&re.token, OrigemToken::Arquivo).unwrap();
    let servico = Servico::novo(
        re.cofre.path(),
        Estado::em(re.estado.path()),
        rapido(),
        token,
    )
    .unwrap();
    (re, servico)
}

#[test]
fn o_servico_sobe_trancado_recusa_frase_errada_e_com_a_certa_baixa_o_que_o_pc_subiu() {
    let servidor = Servidor::novo();
    let pc = Pc::novo(&servidor);
    pc.escrever("Notas/do-pc.md", "vindo do pc");
    pc.sincronizar();
    let (re, servico) = headless_conectado(&servidor);

    // Trancado: sem ciclo, sem nota.
    let estado: EstadoServico = servico.estado();
    assert!(!estado.destravado);
    assert_eq!(estado.fase, "trancado");
    assert_eq!(estado.ciclos, 0);
    assert!(
        servico
            .aguardar_ciclo(0, Duration::from_millis(600))
            .is_none()
    );
    assert!(!re.cofre.path().join("Notas/do-pc.md").exists());

    // Frase errada: recusada, continua trancado, e nada foi baixado.
    let erro = servico
        .destravar("uma frase que nao abre nada")
        .unwrap_err();
    assert_eq!(erro, ConnectError::WrongPassphrase);
    assert!(!servico.estado().destravado);
    assert!(!re.cofre.path().join("Notas/do-pc.md").exists());

    // Frase certa: o primeiro ciclo baixa a nota.
    servico.destravar(FRASE).unwrap();
    let ciclo = servico.aguardar_ciclo(0, ESPERA).expect("o primeiro ciclo");
    assert_eq!(ciclo.error, None);
    assert_eq!(
        fs::read_to_string(re.cofre.path().join("Notas/do-pc.md")).unwrap(),
        "vindo do pc"
    );
    let estado = servico.estado();
    assert!(estado.destravado);
    assert_eq!(estado.fase, "sincronizado");
    assert_eq!(estado.notas, 1);
    assert!(estado.ultimo_ciclo.is_some());

    // Destravado, a pasta de estado e o cofre continuam sem K e sem a frase (o banco da sync
    // e o token já existem aqui).
    assert!(re.estado.path().join("sync.redb").exists());
    let achados = vazamentos(
        &[re.estado.path(), re.cofre.path()],
        &pc.chave(),
        FRASE,
        &re.token,
    );
    assert!(achados.is_empty(), "vazou: {achados:?}");

    // Trancar: os ciclos param e K é esquecida. Uma nota nova do PC não chega.
    servico.trancar();
    let trancado = servico.estado();
    assert!(!trancado.destravado);
    assert_eq!(trancado.fase, "trancado");
    assert!(
        trancado.ultimo_ciclo.is_some(),
        "o último ciclo continua à vista"
    );
    pc.escrever("Notas/depois.md", "depois de trancar");
    pc.sincronizar();
    assert!(
        servico
            .aguardar_ciclo(0, Duration::from_millis(800))
            .is_none()
    );
    assert!(!re.cofre.path().join("Notas/depois.md").exists());
    assert!(
        !servico.ciclo_agora(),
        "trancado não sincroniza nem sob demanda"
    );

    // E destrava de novo com a frase certa, sem reiniciar.
    servico.destravar(FRASE).unwrap();
    servico
        .aguardar_ciclo(0, ESPERA)
        .expect("ciclo depois de destravar de novo");
    assert_eq!(
        fs::read_to_string(re.cofre.path().join("Notas/depois.md")).unwrap(),
        "depois de trancar"
    );
    let achados = vazamentos(
        &[re.estado.path(), re.cofre.path()],
        &pc.chave(),
        FRASE,
        &re.token,
    );
    assert!(achados.is_empty(), "vazou: {achados:?}");
}

/// Espera `tentar` devolver algo, até `ESPERA`.
fn esperar<T>(mut tentar: impl FnMut() -> Option<T>) -> T {
    let limite = Instant::now() + ESPERA;
    loop {
        if let Some(valor) = tentar() {
            return valor;
        }
        assert!(Instant::now() < limite, "tempo esgotado");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn uma_mudanca_local_na_pasta_dispara_o_watcher_e_o_pc_recebe() {
    let servidor = Servidor::novo();
    let pc = Pc::novo(&servidor);
    let (re, servico) = headless_conectado(&servidor);
    let servico = Arc::new(servico);
    servico.destravar(FRASE).unwrap();
    servico.aguardar_ciclo(0, ESPERA).expect("primeiro ciclo");
    // O ciclo periódico está a uma hora de distância: só o watcher pode mandar esta nota.
    let _vigia = vigiar(Arc::clone(&servico)).unwrap();
    fs::create_dir_all(re.cofre.path().join("Diario")).unwrap();
    fs::write(
        re.cofre.path().join("Diario/hoje.md"),
        "escrito no re-servidor",
    )
    .unwrap();
    let texto = esperar(|| {
        pc.sincronizar();
        pc.ler("Diario/hoje.md")
    });
    assert_eq!(texto, "escrito no re-servidor");

    // Um arquivo de pasta de ponto (.trash, .obsidian) não pede ciclo.
    // Antes, espera os ciclos que as mudanças da nota ainda puxam assentarem.
    let mut ciclos = servico.estado().ciclos;
    loop {
        std::thread::sleep(Duration::from_millis(1000));
        let agora = servico.estado().ciclos;
        if agora == ciclos {
            break;
        }
        ciclos = agora;
    }
    fs::create_dir_all(re.cofre.path().join(".obsidian")).unwrap();
    fs::write(re.cofre.path().join(".obsidian/app.json"), "{}").unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(
        servico.estado().ciclos,
        ciclos,
        "pasta de ponto não sincroniza"
    );
}

/// Uma linha JSON crua no canal, como um cliente qualquer faria.
fn linha_crua(estado: &Estado, pedido: &str) -> String {
    let arquivo: serde_json::Value =
        serde_json::from_slice(&fs::read(&estado.controle).unwrap()).unwrap();
    let porta = arquivo["porta"].as_u64().unwrap();
    let mut conexao = TcpStream::connect(("127.0.0.1", porta as u16)).unwrap();
    conexao.write_all(format!("{pedido}\n").as_bytes()).unwrap();
    let mut resposta = String::new();
    BufReader::new(conexao).read_line(&mut resposta).unwrap();
    resposta
}

#[test]
fn o_canal_de_controle_so_atende_com_o_segredo_certo() {
    let servidor = Servidor::novo();
    let _pc = Pc::novo(&servidor);
    let (re, servico) = headless_conectado(&servidor);
    let servico = Arc::new(servico);
    let canal = Canal::iniciar(Arc::clone(&servico)).unwrap();
    let estado = Estado::em(re.estado.path());

    // O arquivo de controle tem a porta e o segredo; o segredo não é K nem a frase.
    let arquivo = fs::read_to_string(&estado.controle).unwrap();
    assert!(arquivo.contains(&canal.porta().to_string()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let modo = fs::metadata(&estado.controle).unwrap().permissions().mode();
        assert_eq!(modo & 0o777, 0o600);
    }

    // Sem o segredo, com o errado ou sem o campo: recusado, e nada acontece (nem destravar).
    for pedido in [
        r#"{"comando":"estado"}"#.to_owned(),
        r#"{"segredo":"errado","comando":"estado"}"#.to_owned(),
        format!(r#"{{"segredo":"errado","comando":"destravar","frase":"{FRASE}"}}"#),
        "isto não é json".to_owned(),
    ] {
        let resposta = linha_crua(&estado, &pedido);
        assert!(resposta.contains(r#""ok":false"#), "{pedido} -> {resposta}");
        assert!(!resposta.contains("destravado"), "{resposta}");
        assert!(!resposta.contains(FRASE));
    }
    assert!(!servico.destravado(), "o pedido recusado não destravou");

    // Com o segredo (o cliente da lib lê o arquivo): estado, frase errada, frase certa, trancar.
    let resposta = controle::pedir(&estado, "estado", None).unwrap();
    assert!(resposta.ok);
    assert!(!resposta.estado.unwrap().destravado);
    let resposta = controle::pedir(&estado, "destravar", Some("frase que nao serve")).unwrap();
    assert!(!resposta.ok);
    assert!(
        resposta.erro.unwrap().contains("Frase secreta incorreta"),
        "a recusa diz o motivo"
    );
    assert!(!servico.destravado());
    let resposta = controle::pedir(&estado, "destravar", Some(FRASE)).unwrap();
    assert!(resposta.ok, "{:?}", resposta.erro);
    assert!(resposta.estado.unwrap().destravado);
    servico.aguardar_ciclo(0, ESPERA).expect("ciclo");
    let resposta = controle::pedir(&estado, "trancar", None).unwrap();
    assert!(resposta.ok && !resposta.estado.unwrap().destravado);
    assert!(
        controle::pedir(&estado, "voar", None)
            .unwrap()
            .erro
            .is_some()
    );

    // Ao sair, o canal apaga o arquivo e ninguém mais responde.
    drop(canal);
    assert!(!estado.controle.exists());
    assert!(controle::pedir(&estado, "estado", None).is_err());
}

#[test]
fn cinco_frases_erradas_no_canal_travam_o_destravar_ate_a_certa_espera() {
    let servidor = Servidor::novo();
    let _pc = Pc::novo(&servidor);
    let (re, servico) = headless_conectado(&servidor);
    let servico = Arc::new(servico);
    let canal = Canal::iniciar(Arc::clone(&servico)).unwrap();
    let estado = Estado::em(re.estado.path());

    for tentativa in 1..=5 {
        let resposta = controle::pedir(&estado, "destravar", Some("frase errada")).unwrap();
        assert!(!resposta.ok);
        let erro = resposta.erro.unwrap();
        assert!(
            erro.contains("Frase secreta incorreta"),
            "{tentativa}: {erro}"
        );
    }
    // A sexta, mesmo com a frase CERTA, espera: o limite vale para quem chuta e para quem acerta.
    let resposta = controle::pedir(&estado, "destravar", Some(FRASE)).unwrap();
    assert!(!resposta.ok);
    let erro = resposta.erro.unwrap();
    assert!(erro.contains("Muitas frases erradas"), "{erro}");
    assert!(erro.contains("espere"), "{erro}");
    assert!(!erro.contains(FRASE) && !erro.contains("frase errada"));
    assert!(!servico.destravado());
    // O resto do canal segue atendendo.
    assert!(controle::pedir(&estado, "estado", None).unwrap().ok);
    assert!(controle::pedir(&estado, "trancar", None).unwrap().ok);
    drop(canal);
}

/// O `nota servico` de verdade, num processo.
struct ProcessoServico(std::process::Child);

impl Drop for ProcessoServico {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn o_processo_nota_servico_sobe_trancado_destrava_pelo_canal_e_tranca() {
    let servidor = Servidor::novo();
    let pc = Pc::novo(&servidor);
    pc.escrever("do-pc.md", "do pc para o re-servidor");
    pc.sincronizar();
    let re = Headless::novo(&servidor);
    assert_eq!(re.conectar(&servidor, FRASE).codigo, 0);

    // Sem serviço rodando: `estado` diz isso com clareza.
    let sem = nota(
        &["estado", "--cofre", re.cofre(), "--estado", re.estado()],
        "",
    );
    assert_eq!(sem.codigo, 1);
    assert!(sem.stderr.contains("não está rodando"), "{}", sem.stderr);

    let mut filho = re.servico();
    let controle = re.estado.path().join("controle.json");
    esperar(|| controle.exists().then_some(()));

    let json = |args: &[&str], stdin: &str| -> (i32, serde_json::Value, String) {
        let mut todos = vec![args[0], "--cofre", re.cofre(), "--estado", re.estado()];
        todos.extend_from_slice(&args[1..]);
        let saida = nota(&todos, stdin);
        let valor = serde_json::from_str(&saida.stdout).unwrap_or(serde_json::Value::Null);
        (saida.codigo, valor, saida.stderr)
    };

    // Sobe trancado.
    let (codigo, estado, _) = json(&["estado", "--json"], "");
    assert_eq!(codigo, 0);
    assert_eq!(estado["destravado"], false);
    assert_eq!(estado["fase"], "trancado");
    assert_eq!(estado["ciclos"], 0);
    let texto = nota(
        &["estado", "--cofre", re.cofre(), "--estado", re.estado()],
        "",
    );
    assert!(texto.stdout.contains("trancado"), "{}", texto.stdout);
    std::thread::sleep(Duration::from_millis(500));
    assert!(!re.cofre.path().join("do-pc.md").exists());

    // Frase errada: recusada. Certa: destrava e o primeiro ciclo baixa a nota.
    let (codigo, _, erro) = json(&["destravar"], "frase errada\n");
    assert_eq!(codigo, 1);
    assert!(erro.contains("Frase secreta incorreta"), "{erro}");
    assert!(!erro.contains("frase errada"));
    let (codigo, estado, erro) = json(&["destravar", "--json"], &format!("{FRASE}\n"));
    assert_eq!(codigo, 0, "{erro}");
    assert_eq!(estado["destravado"], true);
    let baixada = esperar(|| fs::read_to_string(re.cofre.path().join("do-pc.md")).ok());
    assert_eq!(baixada, "do pc para o re-servidor");
    let (_, estado, _) = json(&["estado", "--json"], "");
    assert_eq!(estado["destravado"], true);
    assert_eq!(estado["notas"], 1);

    // K e a frase nunca foram para o disco, nem com o serviço destravado.
    let achados = vazamentos(
        &[re.estado.path(), re.cofre.path()],
        &pc.chave(),
        FRASE,
        &re.token,
    );
    assert!(achados.is_empty(), "vazou: {achados:?}");

    // Trancar: volta a trancado, o processo continua de pé.
    let (codigo, estado, _) = json(&["trancar", "--json"], "");
    assert_eq!(codigo, 0);
    assert_eq!(estado["destravado"], false);
    assert!(
        filho.0.try_wait().unwrap().is_none(),
        "o serviço continua rodando"
    );
    let (_, estado, _) = json(&["estado", "--json"], "");
    assert_eq!(estado["fase"], "trancado");
    let achados = vazamentos(
        &[re.estado.path(), re.cofre.path()],
        &pc.chave(),
        FRASE,
        &re.token,
    );
    assert!(achados.is_empty(), "vazou: {achados:?}");
}

#[test]
fn a_varredura_acha_o_que_procura() {
    // A prova de que K e a frase não estão no disco só vale se a varredura enxerga um vazamento.
    let pasta = tempfile::tempdir().unwrap();
    let chave = [0xAB_u8; 32];
    assert!(vazamentos(&[pasta.path()], &chave, FRASE, "nst_xyz").is_empty());
    fs::write(pasta.path().join("a"), chave).unwrap();
    fs::write(pasta.path().join("b"), "abab".repeat(16)).unwrap();
    fs::write(pasta.path().join("c"), format!("x {FRASE} y")).unwrap();
    fs::write(pasta.path().join("d"), "token=nst_xyz\n").unwrap();
    let achados = vazamentos(&[pasta.path()], &chave, FRASE, "nst_xyz");
    assert_eq!(achados.len(), 4, "{achados:?}");
}

#[test]
fn o_servico_nao_sobe_sem_conectar_e_nao_sobe_dois() {
    let servidor = Servidor::novo();
    let _pc = Pc::novo(&servidor);
    let re = Headless::novo(&servidor);
    let sem = nota(
        &[
            "servico",
            "--cofre",
            re.cofre(),
            "--estado",
            re.estado(),
            "--token-arquivo",
            re.token_arquivo(),
        ],
        "",
    );
    assert_eq!(sem.codigo, 1);
    assert!(sem.stderr.contains("nota conectar"), "{}", sem.stderr);

    assert_eq!(re.conectar(&servidor, FRASE).codigo, 0);
    let _primeiro = re.servico();
    let controle = re.estado.path().join("controle.json");
    esperar(|| controle.exists().then_some(()));
    let segundo = nota(
        &[
            "servico",
            "--cofre",
            re.cofre(),
            "--estado",
            re.estado(),
            "--token-arquivo",
            re.token_arquivo(),
        ],
        "",
    );
    assert_eq!(segundo.codigo, 1);
    assert!(
        segundo.stderr.contains("Já existe um serviço"),
        "{}",
        segundo.stderr
    );
    assert!(
        controle.exists(),
        "o segundo não apagou o arquivo do primeiro"
    );
}

/// Só Linux: SIGTERM (o que o systemd manda) faz o serviço sair limpo, com código 0 e sem deixar
/// o arquivo de controle.
#[cfg(unix)]
#[test]
fn sigterm_faz_o_servico_sair_limpo() {
    let servidor = Servidor::novo();
    let _pc = Pc::novo(&servidor);
    let re = Headless::novo(&servidor);
    assert_eq!(re.conectar(&servidor, FRASE).codigo, 0);
    let mut filho = re.servico();
    let controle = re.estado.path().join("controle.json");
    esperar(|| controle.exists().then_some(()));
    // Destravado também, para provar que sair com a sync ligada não trava.
    assert_eq!(
        nota(
            &["destravar", "--cofre", re.cofre(), "--estado", re.estado()],
            &format!("{FRASE}\n")
        )
        .codigo,
        0
    );
    let status = Command::new("kill")
        .args(["-TERM", &filho.0.id().to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    let codigo = esperar(|| filho.0.try_wait().unwrap());
    assert!(codigo.success(), "saiu com {codigo:?}");
    assert!(!controle.exists(), "o arquivo de controle foi apagado");
}

/// Pasta de credenciais como o systemd monta: um arquivo `nota-token` (com quebra de linha no fim).
fn pasta_de_credenciais(token: &str) -> tempfile::TempDir {
    let pasta = tempfile::tempdir().unwrap();
    fs::write(pasta.path().join("nota-token"), format!("{token}\n")).unwrap();
    pasta
}

/// Espera o serviço subir e devolve `estado --json` dele.
fn estado_json(re: &Headless, filho: &mut ProcessoServico) -> serde_json::Value {
    let controle = re.estado.path().join("controle.json");
    esperar(|| {
        assert!(
            filho.0.try_wait().unwrap().is_none(),
            "o serviço saiu antes de subir"
        );
        controle.exists().then_some(())
    });
    let saida = nota(
        &[
            "estado",
            "--json",
            "--cofre",
            re.cofre(),
            "--estado",
            re.estado(),
        ],
        "",
    );
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    serde_json::from_str(&saida.stdout).unwrap()
}

#[test]
fn o_servico_le_o_token_de_credentials_directory_e_o_estado_diz_a_origem() {
    let servidor = Servidor::novo();
    let pc = Pc::novo(&servidor);
    pc.escrever("do-pc.md", "do pc");
    pc.sincronizar();
    let re = Headless::novo(&servidor);
    assert_eq!(re.conectar(&servidor, FRASE).codigo, 0);
    // O token só existe na pasta de credenciais (e no arquivo de origem, que o teste NÃO passa).
    let credenciais = pasta_de_credenciais(&re.token);

    let mut filho = re.servico_com(&[], Some(credenciais.path()));
    let estado = estado_json(&re, &mut filho);
    assert_eq!(estado["token"], "systemd");
    assert!(!estado.to_string().contains(&re.token), "{estado}");
    let texto = nota(
        &["estado", "--cofre", re.cofre(), "--estado", re.estado()],
        "",
    );
    assert!(texto.stdout.contains("systemd"), "{}", texto.stdout);
    assert!(!texto.stdout.contains(&re.token));

    // E o token serve: destrava e baixa a nota do PC.
    let saida = nota(
        &["destravar", "--cofre", re.cofre(), "--estado", re.estado()],
        &format!("{FRASE}\n"),
    );
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(
        esperar(|| fs::read_to_string(re.cofre.path().join("do-pc.md")).ok()),
        "do pc"
    );
    let achados = vazamentos(
        &[re.estado.path(), re.cofre.path()],
        &pc.chave(),
        FRASE,
        &re.token,
    );
    assert!(achados.is_empty(), "vazou: {achados:?}");
}

#[test]
fn credentials_directory_vale_mais_que_o_token_arquivo() {
    let servidor = Servidor::novo();
    let _pc = Pc::novo(&servidor);
    let re = Headless::novo(&servidor);
    assert_eq!(re.conectar(&servidor, FRASE).codigo, 0);
    let credenciais = pasta_de_credenciais(&re.token);
    let mut filho = re.servico_com(
        &["--token-arquivo", re.token_arquivo()],
        Some(credenciais.path()),
    );
    assert_eq!(estado_json(&re, &mut filho)["token"], "systemd");
}

#[test]
fn o_servico_com_token_arquivo_diz_arquivo() {
    let servidor = Servidor::novo();
    let _pc = Pc::novo(&servidor);
    let re = Headless::novo(&servidor);
    assert_eq!(re.conectar(&servidor, FRASE).codigo, 0);
    let mut filho = re.servico();
    let estado = estado_json(&re, &mut filho);
    assert_eq!(estado["token"], "arquivo");
    assert!(!estado.to_string().contains(&re.token), "{estado}");
}

#[test]
fn sem_token_o_servico_da_erro_claro_e_ignora_um_token_antigo_na_pasta_de_estado() {
    let servidor = Servidor::novo();
    let _pc = Pc::novo(&servidor);
    let re = Headless::novo(&servidor);
    assert_eq!(re.conectar(&servidor, FRASE).codigo, 0);
    // Um `token` de uma versão antiga, com um token válido: tem de ser ignorado.
    fs::write(re.estado.path().join("token"), &re.token).unwrap();

    let saida = nota(
        &["servico", "--cofre", re.cofre(), "--estado", re.estado()],
        "",
    );
    assert_eq!(saida.codigo, 1, "{}", saida.stderr);
    assert!(
        saida.stderr.contains(
            "Sem token: rode pelo systemd com LoadCredentialEncrypted=nota-token, ou passe --token-arquivo"
        ),
        "{}",
        saida.stderr
    );
    assert!(
        !re.estado.path().join("controle.json").exists(),
        "o serviço não subiu"
    );
    // Uma pasta de credenciais sem o `nota-token` também não vale.
    let vazia = tempfile::tempdir().unwrap();
    let saida = executavel()
        .args(["servico", "--cofre", re.cofre(), "--estado", re.estado()])
        .env("CREDENTIALS_DIRECTORY", vazia.path())
        .output()
        .unwrap();
    assert_eq!(saida.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&saida.stderr).contains("Sem token"));
}

#[test]
fn token_vazio_ou_arquivo_que_nao_existe_e_erro() {
    let servidor = Servidor::novo();
    let re = Headless::novo(&servidor);
    let vazia = pasta_de_credenciais("   ");
    let saida = executavel()
        .args(["servico", "--cofre", re.cofre(), "--estado", re.estado()])
        .env("CREDENTIALS_DIRECTORY", vazia.path())
        .output()
        .unwrap();
    assert_eq!(saida.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&saida.stderr).contains("vazio"));
    let saida = nota(
        &[
            "servico",
            "--cofre",
            re.cofre(),
            "--estado",
            re.estado(),
            "--token-arquivo",
            "/nao/existe/token",
        ],
        "",
    );
    assert_eq!(saida.codigo, 1);
    assert!(
        saida.stderr.contains("/nao/existe/token"),
        "{}",
        saida.stderr
    );
}

/// O unit de exemplo diz o que o código espera (não dá para rodar o systemd aqui).
#[test]
fn o_unit_de_exemplo_tem_as_diretivas_combinadas() {
    let unit = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/packaging/headless/nota.service"
    ))
    .unwrap();
    let linhas: Vec<&str> = unit
        .lines()
        .map(str::trim)
        .filter(|linha| !linha.starts_with('#'))
        .collect();
    for esperada in [
        "LoadCredentialEncrypted=nota-token:/etc/credstore.encrypted/nota-token",
        // A frase cifrada no HP: o serviço destrava sozinho ao subir (`destravar_ao_subir`).
        "LoadCredentialEncrypted=nota-frase:/etc/credstore.encrypted/nota-frase",
        // O modelo final já liga o HTTP (e o MCP) no IP da Tailscale do HP.
        "ExecStart=/usr/local/bin/nota servico --cofre /home/USUARIO/cofre --http 100.x.y.z:8081",
        // O cofre fica visível só para leitura e a lista de ReadWritePaths o libera: o arquivo
        // temporário e o rename da escrita do MCP (H4) acontecem na MESMA pasta da nota.
        "ProtectHome=read-only",
        "Restart=on-failure",
        "NoNewPrivileges=yes",
        "ProtectSystem=strict",
        "PrivateTmp=yes",
        "MemoryMax=128M",
    ] {
        assert!(linhas.contains(&esperada), "faltou {esperada}");
    }
    assert!(linhas.iter().any(|l| l.starts_with("User=")));
    assert!(linhas.iter().any(|l| l.starts_with("ReadWritePaths=")
        && l.contains("/home/USUARIO/cofre")
        && l.contains("/var/lib/nota")));
    // O nome da credencial no unit é o que o serviço procura.
    assert_eq!(rustidian::cli::token::NOME_DA_CREDENCIAL, "nota-token");
    assert_eq!(NOME_DA_FRASE, "nota-frase");

    // H4: o unit ensina o token que escreve, e a escrita não ganha nada além do cofre e do estado.
    let comentarios: String = unit
        .lines()
        .filter(|linha| linha.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join(
            "
",
        );
    assert!(
        comentarios.contains("nota http-token novo --nome") && comentarios.contains("--escrita"),
        "falta ensinar o token --escrita"
    );
    assert!(comentarios.contains("somente leitura"));
    assert!(
        !linhas
            .iter()
            .any(|l| l.starts_with("ReadWritePaths=") && l.contains("/home/USUARIO "))
    );
    assert!(linhas.contains(&"UMask=0077"));
}

/// Um `nota mcp --escrita` de verdade, falando JSON-RPC por linha (o Claude local do re-servidor).
fn mcp_chamar(
    entrada: &mut impl Write,
    saida: &mut impl BufRead,
    id: u32,
    ferramenta: &str,
    argumentos: serde_json::Value,
) -> serde_json::Value {
    let pedido = serde_json::json!({
        "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": ferramenta, "arguments": argumentos }
    });
    writeln!(entrada, "{pedido}").unwrap();
    entrada.flush().unwrap();
    let mut linha = String::new();
    let lidos = saida.read_line(&mut linha).unwrap();
    assert!(lidos > 0, "o nota mcp --escrita fechou sem responder");
    let resposta: serde_json::Value = serde_json::from_str(&linha).unwrap();
    assert_eq!(resposta["result"]["isError"], false, "{resposta}");
    serde_json::from_str(resposta["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

/// H4: o que o MCP grava na pasta do re-servidor é uma mudança de arquivo como qualquer outra:
/// o vigia a vê, o ciclo a manda ao `nota-servidor` e o outro aparelho a baixa. O arquivo
/// temporário da gravação (com ponto no nome) nunca sobe.
#[test]
fn uma_nota_criada_pelo_mcp_com_o_servico_destravado_sobe_e_o_pc_baixa() {
    let servidor = Servidor::novo();
    let pc = Pc::novo(&servidor);
    let (re, servico) = headless_conectado(&servidor);
    let servico = Arc::new(servico);
    servico.destravar(FRASE).unwrap();
    servico.aguardar_ciclo(0, ESPERA).expect("primeiro ciclo");
    // O ciclo periódico está a uma hora de distância: só o vigia pode mandar a nota.
    let _vigia = vigiar(Arc::clone(&servico)).unwrap();

    let mut filho = executavel()
        .args(["mcp", "--cofre", re.cofre(), "--escrita"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut entrada = filho.stdin.take().unwrap();
    let mut saida = BufReader::new(filho.stdout.take().unwrap());

    let feito = mcp_chamar(
        &mut entrada,
        &mut saida,
        1,
        "criar",
        serde_json::json!({"caminho":"Claude/Ideia","texto":"# Ideia\n\nCriada pelo MCP.\n"}),
    );
    assert_eq!(feito["caminho"], "Claude/Ideia.md");
    let texto = esperar(|| {
        pc.sincronizar();
        pc.ler("Claude/Ideia.md")
    });
    assert_eq!(texto, "# Ideia\n\nCriada pelo MCP.\n");

    // Um acréscimo depois também sobe (a captura rápida do Claude).
    mcp_chamar(
        &mut entrada,
        &mut saida,
        2,
        "acrescentar",
        serde_json::json!({"caminho":"Claude/Ideia","texto":"- e um acréscimo\n"}),
    );
    let texto = esperar(|| {
        pc.sincronizar();
        pc.ler("Claude/Ideia.md")
            .filter(|t| t.contains("acréscimo"))
    });
    assert_eq!(texto, "# Ideia\n\nCriada pelo MCP.\n- e um acréscimo\n");

    drop(entrada);
    let _ = filho.wait();
    // Nenhum arquivo temporário sobrou aqui nem foi parar no outro aparelho.
    for pasta in [re.cofre.path(), pc.cofre.path()] {
        let nomes: Vec<String> = arquivos(pasta)
            .into_iter()
            .map(|(caminho, _)| caminho.strip_prefix(pasta).unwrap().display().to_string())
            .collect();
        assert!(
            nomes.iter().all(|nome| {
                !nome
                    .split(std::path::is_separator)
                    .any(|parte| parte.starts_with('.'))
            }),
            "sobrou arquivo escondido em {}: {nomes:?}",
            pasta.display()
        );
    }
}

/// Pasta de credenciais com a frase (e, para o processo, o token), como o systemd monta.
fn pasta_com_frase(frase: &str, token: Option<&str>) -> tempfile::TempDir {
    let pasta = tempfile::tempdir().unwrap();
    // Com quebra de linha no fim, como um `echo` deixaria: ela não faz parte da frase.
    fs::write(pasta.path().join(NOME_DA_FRASE), format!("{frase}\n")).unwrap();
    if let Some(token) = token {
        fs::write(pasta.path().join("nota-token"), format!("{token}\n")).unwrap();
    }
    pasta
}

#[test]
fn a_credencial_nota_frase_destrava_pelo_mesmo_caminho_e_nada_vai_para_o_disco() {
    let servidor = Servidor::novo();
    let pc = Pc::novo(&servidor);
    pc.escrever("do-pc.md", "do pc");
    pc.sincronizar();
    let (re, servico) = headless_conectado(&servidor);
    let credenciais = pasta_com_frase(FRASE, None);

    let parar = std::sync::atomic::AtomicBool::new(false);
    let resultado = destravar_ao_subir(&servico, Some(credenciais.path()), &parar, &[]);
    assert_eq!(resultado, PorCredencial::Destravado);
    assert!(servico.estado().destravado);
    servico.aguardar_ciclo(0, ESPERA).expect("o primeiro ciclo");
    assert_eq!(
        fs::read_to_string(re.cofre.path().join("do-pc.md")).unwrap(),
        "do pc"
    );
    // Já destravado: uma segunda chamada não faz nada.
    assert_eq!(
        destravar_ao_subir(&servico, Some(credenciais.path()), &parar, &[]),
        PorCredencial::JaDestravado
    );
    // A frase só está no arquivo da pasta de credenciais (que o systemd mantém na memória):
    // nem o cofre nem a pasta de estado a têm.
    let achados = vazamentos(
        &[re.estado.path(), re.cofre.path()],
        &pc.chave(),
        FRASE,
        &re.token,
    );
    assert!(achados.is_empty(), "vazou: {achados:?}");
}

#[test]
fn credencial_com_frase_errada_vazia_ou_ausente_deixa_o_servico_trancado_sem_repetir() {
    let servidor = Servidor::novo();
    let _pc = Pc::novo(&servidor);
    let (_re, servico) = headless_conectado(&servidor);
    let parar = std::sync::atomic::AtomicBool::new(false);
    // Se repetisse, a lista de esperas teria sido gasta e o resultado seria outro.
    let esperas = [Duration::from_millis(10); 3];

    // Sem credencial: comportamento de sempre.
    assert_eq!(
        destravar_ao_subir(&servico, None, &parar, &esperas),
        PorCredencial::Ausente
    );
    let vazia = tempfile::tempdir().unwrap();
    assert_eq!(
        destravar_ao_subir(&servico, Some(vazia.path()), &parar, &esperas),
        PorCredencial::Ausente
    );
    assert_eq!(
        destravar_ao_subir(&servico, Some(Path::new("")), &parar, &esperas),
        PorCredencial::Ausente
    );

    // Frase errada: recusada de primeira, sem eco da frase, e continua trancado.
    let errada = "uma frase que nao abre nada";
    let credenciais = pasta_com_frase(errada, None);
    let resultado = destravar_ao_subir(&servico, Some(credenciais.path()), &parar, &esperas);
    let PorCredencial::Recusado(motivo) = resultado else {
        panic!("esperava Recusado, veio {resultado:?}");
    };
    assert!(motivo.contains("Frase secreta incorreta"), "{motivo}");
    assert!(!motivo.contains(errada));
    assert!(!servico.estado().destravado);

    // Frase vazia (só o fim de linha): recusada.
    let credenciais = pasta_com_frase("", None);
    assert!(matches!(
        destravar_ao_subir(&servico, Some(credenciais.path()), &parar, &esperas),
        PorCredencial::Recusado(_)
    ));
    assert!(!servico.estado().destravado);
}

#[test]
fn credencial_com_o_servidor_fora_do_ar_tenta_de_novo_e_desiste_sem_destravar() {
    let servidor = Servidor::novo();
    let _pc = Pc::novo(&servidor);
    let (_re, servico) = headless_conectado(&servidor);
    let credenciais = pasta_com_frase(FRASE, None);
    drop(servidor);
    let parar = std::sync::atomic::AtomicBool::new(false);
    let esperas = [Duration::from_millis(10); 2];
    let resultado = destravar_ao_subir(&servico, Some(credenciais.path()), &parar, &esperas);
    assert!(
        matches!(resultado, PorCredencial::Falhou(_)),
        "{resultado:?}"
    );
    assert!(!servico.estado().destravado);

    // `parar` interrompe a espera.
    parar.store(true, std::sync::atomic::Ordering::Relaxed);
    let inicio = Instant::now();
    let resultado = destravar_ao_subir(
        &servico,
        Some(credenciais.path()),
        &parar,
        &[Duration::from_secs(30)],
    );
    assert!(
        matches!(resultado, PorCredencial::Falhou(_)),
        "{resultado:?}"
    );
    assert!(inicio.elapsed() < Duration::from_secs(10));
}

/// O processo `nota servico` de verdade com `nota-token` e `nota-frase` na pasta de credenciais:
/// sobe e destrava sozinho, sem ninguém chamar `nota destravar`; o log diz só que destravou.
#[test]
fn o_processo_nota_servico_destrava_sozinho_com_a_credencial_nota_frase() {
    let servidor = Servidor::novo();
    let pc = Pc::novo(&servidor);
    pc.escrever("do-pc.md", "do pc para o re-servidor");
    pc.sincronizar();
    let re = Headless::novo(&servidor);
    assert_eq!(re.conectar(&servidor, FRASE).codigo, 0);
    let credenciais = pasta_com_frase(FRASE, Some(&re.token));
    let log = re._fora.path().join("servico.log");

    let mut comando = executavel();
    comando
        .args(["servico", "--cofre", re.cofre(), "--estado", re.estado()])
        .env("CREDENTIALS_DIRECTORY", credenciais.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(fs::File::create(&log).unwrap());
    let mut filho = ProcessoServico(comando.spawn().unwrap());

    let baixada = esperar(|| {
        assert!(
            filho.0.try_wait().unwrap().is_none(),
            "o serviço saiu: {}",
            fs::read_to_string(&log).unwrap_or_default()
        );
        fs::read_to_string(re.cofre.path().join("do-pc.md")).ok()
    });
    assert_eq!(baixada, "do pc para o re-servidor");
    let estado = estado_json(&re, &mut filho);
    assert_eq!(estado["destravado"], true);
    assert_eq!(estado["token"], "systemd");
    let registro = fs::read_to_string(&log).unwrap();
    assert!(
        registro.contains("destravado pela credencial"),
        "{registro}"
    );
    assert!(!registro.contains(FRASE), "a frase foi para o log");
    assert!(!registro.contains(&re.token), "o token foi para o log");
    let achados = vazamentos(
        &[re.estado.path(), re.cofre.path()],
        &pc.chave(),
        FRASE,
        &re.token,
    );
    assert!(achados.is_empty(), "vazou: {achados:?}");
}

/// Frase errada na credencial: o processo NÃO sai (nada de laço de reinício), segue trancado e
/// o log diz o motivo sem repetir a frase.
#[test]
fn o_processo_com_a_frase_errada_na_credencial_segue_de_pe_e_trancado() {
    let servidor = Servidor::novo();
    let _pc = Pc::novo(&servidor);
    let re = Headless::novo(&servidor);
    assert_eq!(re.conectar(&servidor, FRASE).codigo, 0);
    let errada = "frase que esta errada de proposito";
    let credenciais = pasta_com_frase(errada, Some(&re.token));
    let log = re._fora.path().join("servico.log");

    let mut comando = executavel();
    comando
        .args(["servico", "--cofre", re.cofre(), "--estado", re.estado()])
        .env("CREDENTIALS_DIRECTORY", credenciais.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(fs::File::create(&log).unwrap());
    let mut filho = ProcessoServico(comando.spawn().unwrap());

    let registro = esperar(|| {
        let texto = fs::read_to_string(&log).unwrap_or_default();
        texto.contains("não destravou").then_some(texto)
    });
    assert!(registro.contains("TRANCADO"), "{registro}");
    assert!(!registro.contains(errada), "a frase foi para o log");
    assert!(
        filho.0.try_wait().unwrap().is_none(),
        "o serviço não pode sair (o systemd o reiniciaria em laço)"
    );
    let estado = estado_json(&re, &mut filho);
    assert_eq!(estado["destravado"], false);
    assert_eq!(estado["fase"], "trancado");
    // E o dono ainda destrava à mão com a frase certa.
    let saida = nota(
        &["destravar", "--cofre", re.cofre(), "--estado", re.estado()],
        &format!("{FRASE}\n"),
    );
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
}
