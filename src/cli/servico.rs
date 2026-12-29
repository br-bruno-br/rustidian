//! O serviço do `nota` headless: uma cópia viva do cofre que entra na sync como mais um aparelho.
//!
//! Ele sobe TRANCADO: sem a chave K, sem ciclo de sync. O dono destrava com a frase-senha
//! ([`Servico::destravar`]): o serviço baixa a `cofre.chave` embrulhada do servidor, desembrulha
//! com a frase e guarda K só na memória, e então roda o `SyncRunner` do app (ciclo a cada 60 s,
//! sob demanda e logo depois de uma mudança local). [`Servico::trancar`] derruba o runner e zera
//! K. A frase nunca é gravada nem registrada; K nunca vai para o disco.
//!
//! `destravar`, `trancar` e `estado` são funções da lib, sem TCP: o canal de controle local
//! (`controle`) as chama. O HTTP da Tailscale (`http`, H3a) é só de leitura e só chama `estado`:
//! destravar e trancar nunca passam por ele.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use nota_sync::remoto::Remoto;
use nota_sync::{Config, RemotoHttp};
use serde::{Deserialize, Serialize};

use crate::sync::config::SyncConfig;
use crate::sync::connect::{ConnectError, unwrap_key};
use crate::sync::gate::SaveGate;
use crate::sync::runner::{SyncRunner, Timing, start_for_vault};
use crate::sync::secrets::{Secret, SecretStore, account};
use crate::sync::status::{Phase, SyncStatus};

use super::estado::Estado;
use super::segredos::ArmazemHeadless;
use super::token::{OrigemToken, TokenServico};

/// Quanto esperar o ciclo em andamento ao trancar ou sair.
const ESPERA_AO_PARAR: Duration = Duration::from_secs(5);

/// O nome da credencial do systemd com a frase-senha do cofre (`LoadCredentialEncrypted=nota-frase:...`).
pub const NOME_DA_FRASE: &str = "nota-frase";

/// As esperas entre as tentativas de destravar pela credencial quando o erro pode passar sozinho
/// (servidor ou rede ainda fora do ar logo depois do boot): 5, 10, 20, 40 s e depois 60 s, até
/// uns 10 minutos no total. Frase errada não repete.
const ESPERAS_DA_CREDENCIAL: [Duration; 14] = [
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(20),
    Duration::from_secs(40),
    Duration::from_secs(60),
    Duration::from_secs(60),
    Duration::from_secs(60),
    Duration::from_secs(60),
    Duration::from_secs(60),
    Duration::from_secs(60),
    Duration::from_secs(60),
    Duration::from_secs(60),
    Duration::from_secs(60),
    Duration::from_secs(60),
];

/// Como terminou uma tentativa de destravar pela credencial `nota-frase`.
#[derive(Debug, PartialEq, Eq)]
pub enum PorCredencial {
    /// Não há credencial `nota-frase` (nem pasta de credenciais): o serviço segue como sempre.
    Ausente,
    /// Alguém (o `nota destravar`) já tinha destravado: nada a fazer.
    JaDestravado,
    /// A credencial abriu a chave e a sync está ligada.
    Destravado,
    /// Não adianta repetir: frase errada ou vazia, token recusado, chave estragada. Segue trancado.
    Recusado(String),
    /// Falhou por algo que pode passar (servidor fora do ar, disco): tenta de novo.
    Falhou(String),
}

/// O que `nota estado` mostra (e o que o canal de controle devolve em JSON).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EstadoServico {
    pub destravado: bool,
    /// `trancado`, `iniciando`, `sincronizando`, `sincronizado`, `sem conexão` ou `falhou`.
    pub fase: String,
    /// Quando o último ciclo que chegou ao servidor terminou (hora local), se houve.
    pub ultimo_ciclo: Option<String>,
    /// Ciclos terminados desde que o serviço foi destravado.
    pub ciclos: u64,
    pub erro: Option<String>,
    pub offline: Option<String>,
    /// Cópias de conflito (`nota (conflito aparelho data).md`) que estão no cofre.
    pub conflitos: Vec<String>,
    /// O que o último ciclo deixou de fora e por quê.
    pub recusados: Vec<String>,
    /// Notas (`.md`) na pasta do cofre.
    pub notas: usize,
    /// De onde veio o token do aparelho: `systemd` ou `arquivo`. Nunca o valor.
    #[serde(default)]
    pub token: String,
}

#[derive(Default)]
struct Interno {
    runner: Option<SyncRunner>,
    /// O último estado visto, guardado ao trancar: `estado` ainda mostra o último ciclo.
    ultimo: Option<SyncStatus>,
}

pub struct Servico {
    cofre: PathBuf,
    estado: Estado,
    /// A origem do token; o valor só está na memória do `armazem`.
    origem_do_token: OrigemToken,
    armazem: Arc<ArmazemHeadless>,
    gate: Arc<SaveGate>,
    timing: Timing,
    interno: Mutex<Interno>,
    /// Destravar e trancar não se misturam (a chamada de rede de `destravar` é lenta e `estado`
    /// não pode esperar por ela, por isso é outra trava).
    transicao: Mutex<()>,
}

impl Servico {
    /// Prepara o serviço (trancado). Falha se o cofre não é uma pasta ou se `nota conectar` ainda
    /// não rodou para ele. O `token` (do systemd ou do `--token-arquivo`) vai só para a memória.
    pub fn novo(
        cofre: &Path,
        estado: Estado,
        timing: Timing,
        token: TokenServico,
    ) -> Result<Self, String> {
        if !cofre.is_dir() {
            return Err(format!(
                "O cofre \"{}\" não é uma pasta que existe.",
                cofre.display()
            ));
        }
        let config = SyncConfig::load(&estado.sync.config)?;
        if !config.connected {
            return Err(
                "Este cofre ainda não foi conectado ao servidor: rode \"nota conectar\" antes."
                    .into(),
            );
        }
        let armazem = Arc::new(ArmazemHeadless::novo(cofre));
        armazem.set(&account(cofre, Secret::Token), token.valor().as_bytes())?;
        Ok(Self {
            cofre: cofre.to_path_buf(),
            estado,
            origem_do_token: token.origem,
            armazem,
            // A mesma trava que o MCP e o HTTP tomam para gravar (`cli::escrita`): com uma própria,
            // a sync podia sobrescrever um `editar` feito no meio do ciclo.
            gate: Arc::clone(crate::sync::gate::global()),
            timing,
            interno: Mutex::new(Interno::default()),
            transicao: Mutex::new(()),
        })
    }

    pub fn cofre(&self) -> &Path {
        &self.cofre
    }

    pub fn estado_arquivos(&self) -> &Estado {
        &self.estado
    }

    fn interno(&self) -> MutexGuard<'_, Interno> {
        self.interno.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn destravado(&self) -> bool {
        self.interno().runner.is_some()
    }

    /// Destrava: baixa K do servidor, desembrulha com `frase`, guarda só na memória e liga a
    /// sync. Frase errada volta `ConnectError::WrongPassphrase` e nada muda. Já destravado: não
    /// faz nada. Nada daqui grava a frase nem K no disco.
    pub fn destravar(&self, frase: &str) -> Result<(), ConnectError> {
        let _transicao = self
            .transicao
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self.destravado() {
            return Ok(());
        }
        if frase.is_empty() {
            return Err(ConnectError::Passphrase("Digite a frase secreta.".into()));
        }
        let config = SyncConfig::load(&self.estado.sync.config).map_err(ConnectError::Local)?;
        let token = self
            .armazem
            .get(&account(&self.cofre, Secret::Token))
            .map_err(ConnectError::Local)?
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or_else(|| ConnectError::Local("O serviço está sem o token do aparelho.".into()))?;
        let mut remoto = RemotoHttp::novo(&Config {
            servidor: config.server,
            token,
            aparelho: config.device,
        })
        .map_err(ConnectError::Settings)?;
        // Só abre a chave que já existe: criar uma nova é coisa do `conectar`, nunca do destravar.
        let embrulhada = remoto
            .baixar_chave()
            .map_err(|e| ConnectError::Server(e.to_string()))?
            .ok_or_else(|| {
                ConnectError::Server(
                    "o servidor ainda não tem a chave do cofre; rode \"nota conectar\"".into(),
                )
            })?;
        let chave = unwrap_key(&embrulhada, frase)?;
        let conta = account(&self.cofre, Secret::Key);
        self.armazem
            .set(&conta, &chave.bytes()[..])
            .map_err(ConnectError::Local)?;
        drop(chave);
        let iniciado = start_for_vault(
            &self.estado.sync,
            &*self.armazem,
            &self.cofre,
            Arc::clone(&self.gate),
            self.timing,
            || {},
        );
        // O runner já copiou K; a cópia do armazém não precisa mais existir.
        let _ = self.armazem.delete(&conta);
        let runner = iniciado.map_err(ConnectError::Local)?;
        let mut interno = self.interno();
        interno.runner = Some(runner);
        interno.ultimo = None;
        Ok(())
    }

    /// Uma tentativa de destravar com a credencial `nota-frase` de `pasta` (o
    /// `$CREDENTIALS_DIRECTORY` do systemd). Usa o mesmo [`Servico::destravar`] do canal de
    /// controle (mesma Argon2id, mesmo desembrulho), só que SEM o freio do canal: o serviço não
    /// repete frase errada. A frase só existe aqui por um instante: o texto lido é sobrescrito
    /// antes de sair, e nada daqui a mostra nem a grava.
    pub fn destravar_pela_credencial(&self, pasta: Option<&Path>) -> PorCredencial {
        let Some(pasta) = pasta.filter(|pasta| !pasta.as_os_str().is_empty()) else {
            return PorCredencial::Ausente;
        };
        let arquivo = pasta.join(NOME_DA_FRASE);
        let bytes = match std::fs::read(&arquivo) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return PorCredencial::Ausente,
            Err(e) => {
                return PorCredencial::Falhou(format!(
                    "não foi possível ler a credencial \"{}\": {e}",
                    arquivo.display()
                ));
            }
        };
        let mut frase = match String::from_utf8(bytes) {
            Ok(frase) => frase,
            Err(e) => {
                let mut bytes = e.into_bytes();
                bytes.fill(0);
                std::hint::black_box(&bytes);
                return PorCredencial::Recusado(format!(
                    "a credencial \"{}\" não é texto UTF-8",
                    arquivo.display()
                ));
            }
        };
        // Como `frase_do_stdin`: o fim de linha não faz parte da frase.
        while frase.ends_with(['\n', '\r']) {
            frase.pop();
        }
        if frase.is_empty() {
            return PorCredencial::Recusado(format!(
                "a credencial \"{}\" está vazia",
                arquivo.display()
            ));
        }
        let resultado = self.destravar(&frase);
        super::entrada::apagar(frase);
        match resultado {
            Ok(()) => PorCredencial::Destravado,
            Err(e @ (ConnectError::Server(_) | ConnectError::Local(_))) => {
                PorCredencial::Falhou(e.to_string())
            }
            Err(e) => PorCredencial::Recusado(e.to_string()),
        }
    }

    /// Tranca: derruba a sync e esquece K. Trancado já: não faz nada.
    pub fn trancar(&self) {
        let _transicao = self
            .transicao
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let runner = {
            let mut interno = self.interno();
            let runner = interno.runner.take();
            if let Some(runner) = &runner {
                interno.ultimo = Some(runner.status());
            }
            runner
        };
        if let Some(runner) = runner {
            runner.stop(ESPERA_AO_PARAR);
        }
        let _ = self.armazem.delete(&account(&self.cofre, Secret::Key));
    }

    /// Uma mudança local foi vista: um ciclo roda daqui a pouco (`Timing::after_save`). Trancado,
    /// não faz nada: o primeiro ciclo depois de destravar já leva o que mudou.
    pub fn mudou_localmente(&self) {
        if let Some(runner) = &self.interno().runner {
            runner.notify_saved();
        }
    }

    /// Pede um ciclo agora (destravado).
    pub fn ciclo_agora(&self) -> bool {
        match &self.interno().runner {
            Some(runner) => {
                runner.sync_now();
                true
            }
            None => false,
        }
    }

    /// Espera um ciclo além do número `depois` terminar (ou `limite`). Para testes e scripts.
    pub fn aguardar_ciclo(&self, depois: u64, limite: Duration) -> Option<SyncStatus> {
        let fim = std::time::Instant::now() + limite;
        loop {
            {
                let interno = self.interno();
                let runner = interno.runner.as_ref()?;
                let atual = runner.status();
                if atual.cycles > depois && atual.phase != Phase::Syncing {
                    return Some(atual);
                }
            }
            if std::time::Instant::now() >= fim {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn estado(&self) -> EstadoServico {
        let (destravado, status) = {
            let interno = self.interno();
            match &interno.runner {
                Some(runner) => (true, Some(runner.status())),
                None => (false, interno.ultimo.clone()),
            }
        };
        let mut estado = EstadoServico {
            destravado,
            fase: if destravado {
                String::new()
            } else {
                "trancado".into()
            },
            notas: contar_notas(&self.cofre),
            token: self.origem_do_token.nome().into(),
            ..EstadoServico::default()
        };
        if let Some(status) = status {
            if destravado {
                estado.fase = fase(status.phase).into();
            }
            estado.ultimo_ciclo = status
                .last_sync
                .map(|hora| hora.format("%Y-%m-%d %H:%M:%S").to_string());
            estado.ciclos = status.cycles;
            estado.erro = status.error;
            estado.offline = status.offline_reason;
            estado.conflitos = status.conflicts;
            estado.recusados = status.refused;
        }
        estado
    }
}

impl Drop for Servico {
    fn drop(&mut self) {
        self.trancar();
    }
}

/// O vigia da pasta do cofre: quando um arquivo muda ali, pede ao serviço um ciclo (o serviço
/// espera `Timing::after_save` sem outra mudança, o debounce, e não passa de `longest_wait`).
/// Mudanças dentro de pastas de ponto (`.trash`, `.obsidian`, `.git`) e arquivos temporários do
/// motor (que começam com ponto) não pedem ciclo. Vale enquanto o `Vigia` existir.
pub struct Vigia {
    _watcher: notify::RecommendedWatcher,
}

pub fn vigiar(servico: Arc<Servico>) -> Result<Vigia, String> {
    use notify::{EventKind, RecursiveMode, Watcher};
    let raiz = servico.cofre().to_path_buf();
    let base = raiz.clone();
    let mut watcher = notify::recommended_watcher(move |evento: notify::Result<notify::Event>| {
        let Ok(evento) = evento else { return };
        if matches!(evento.kind, EventKind::Access(_)) {
            return;
        }
        if evento.paths.iter().any(|caminho| conta(&base, caminho)) {
            servico.mudou_localmente();
        }
    })
    .map_err(|e| format!("Não foi possível vigiar a pasta do cofre: {e}"))?;
    watcher
        .watch(&raiz, RecursiveMode::Recursive)
        .map_err(|e| format!("Não foi possível vigiar a pasta do cofre: {e}"))?;
    Ok(Vigia { _watcher: watcher })
}

/// O caminho muda o que se sincroniza? Não, se alguma parte dele (dentro do cofre) começa com ponto.
fn conta(raiz: &Path, caminho: &Path) -> bool {
    let Ok(relativo) = caminho.strip_prefix(raiz) else {
        return true;
    };
    !relativo
        .components()
        .any(|parte| parte.as_os_str().to_string_lossy().starts_with('.'))
}

/// Destrava com a credencial `nota-frase`, se houver, tentando de novo (com `esperas` entre as
/// tentativas) enquanto o erro puder passar sozinho e `parar` não vier. Escreve no stderr (o
/// journald): "destravado pela credencial" ou o motivo, nunca a frase. Frase errada ou recusada
/// termina na hora e o serviço fica trancado, sem sair (sem laço de reinício do systemd).
pub fn destravar_ao_subir(
    servico: &Servico,
    pasta: Option<&Path>,
    parar: &AtomicBool,
    esperas: &[Duration],
) -> PorCredencial {
    let mut tentativa = 0usize;
    loop {
        if servico.destravado() {
            return PorCredencial::JaDestravado;
        }
        let resultado = servico.destravar_pela_credencial(pasta);
        match &resultado {
            PorCredencial::Ausente | PorCredencial::JaDestravado => return resultado,
            PorCredencial::Destravado => {
                eprintln!("nota servico: destravado pela credencial {NOME_DA_FRASE}.");
                return resultado;
            }
            PorCredencial::Recusado(motivo) => {
                eprintln!(
                    "nota servico: a credencial {NOME_DA_FRASE} não destravou ({motivo}); o serviço segue TRANCADO (use \"nota destravar\")."
                );
                return resultado;
            }
            PorCredencial::Falhou(motivo) => {
                let Some(&espera) = esperas.get(tentativa) else {
                    eprintln!(
                        "nota servico: a credencial {NOME_DA_FRASE} não destravou ({motivo}); desisti depois de {} tentativas e o serviço segue TRANCADO (use \"nota destravar\").",
                        tentativa + 1
                    );
                    return resultado;
                };
                eprintln!(
                    "nota servico: a credencial {NOME_DA_FRASE} ainda não destravou ({motivo}); tento de novo em {} s.",
                    espera.as_secs()
                );
                tentativa += 1;
                let fim = std::time::Instant::now() + espera;
                while std::time::Instant::now() < fim {
                    if parar.load(Ordering::Relaxed) {
                        return resultado;
                    }
                    std::thread::sleep(Duration::from_millis(100).min(espera));
                }
                if parar.load(Ordering::Relaxed) {
                    return resultado;
                }
            }
        }
    }
}

/// O processo de longa duração (`nota servico`): o canal de controle e o vigia no ar, o serviço
/// trancado até alguém destravar. Volta quando `parar` vira `true` (SIGTERM, Ctrl+C), depois de
/// tranca-lo: a sync para, K é zerada e o `controle.json` some.
pub fn rodar(
    servico: Arc<Servico>,
    parar: &AtomicBool,
    http: Option<std::net::SocketAddr>,
) -> Result<(), String> {
    let canal = super::controle::Canal::iniciar(Arc::clone(&servico))?;
    let vigia = vigiar(Arc::clone(&servico))?;
    // O HTTP somente leitura (H3a): sobe junto, lê o cofre em claro e o estado do serviço.
    let servidor_http = match http {
        Some(endereco) => {
            let fonte = Arc::clone(&servico);
            Some(super::http::ServidorHttp::iniciar(
                super::http::ConfigHttp {
                    endereco,
                    cofre: servico.cofre().to_path_buf(),
                    estado: servico.estado_arquivos().clone(),
                    limites: super::http::Limites::default(),
                },
                Arc::new(move || fonte.estado()),
            )?)
        }
        None => None,
    };
    eprintln!(
        "nota servico: cofre {}; canal de controle em 127.0.0.1:{}; TRANCADO (destrave com \"nota destravar\".",
        servico.cofre().display(),
        canal.porta()
    );
    if let Some(servidor) = &servidor_http {
        eprintln!(
            "nota servico: HTTP somente leitura em {} (tokens: nota http-token).",
            servidor.endereco()
        );
    }
    // A credencial `nota-frase` (se o systemd a entregou) destrava o serviço sem o dono digitar;
    // numa thread, para o canal de controle e o HTTP já estarem no ar enquanto ela tenta.
    let credenciais = std::env::var_os("CREDENTIALS_DIRECTORY").map(PathBuf::from);
    std::thread::scope(|escopo| {
        escopo.spawn(|| {
            destravar_ao_subir(
                &servico,
                credenciais.as_deref(),
                parar,
                &ESPERAS_DA_CREDENCIAL,
            );
        });
        while !parar.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    eprintln!("nota servico: saindo (trancando, K esquecida).");
    drop(servidor_http);
    drop(vigia);
    drop(canal);
    servico.trancar();
    Ok(())
}

fn fase(fase: Phase) -> &'static str {
    match fase {
        Phase::Starting => "iniciando",
        Phase::Syncing => "sincronizando",
        Phase::Synced => "sincronizado",
        Phase::Offline => "sem conexão",
        Phase::Failed => "falhou",
    }
}

/// As notas `.md` da pasta, sem entrar em pastas de ponto (`.trash`, `.obsidian`, `.git`).
pub(super) fn contar_notas(cofre: &Path) -> usize {
    walkdir::WalkDir::new(cofre)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'))
        .flatten()
        .filter(|e| {
            e.file_type().is_file()
                && e.path()
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        })
        .count()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn sem_conectar_o_servico_nao_sobe() {
        let cofre = tempfile::tempdir().unwrap();
        let estado = tempfile::tempdir().unwrap();
        let token = || TokenServico::novo("nst_x", OrigemToken::Arquivo).unwrap();
        let erro = Servico::novo(
            cofre.path(),
            Estado::em(estado.path()),
            Timing::default(),
            token(),
        )
        .err()
        .expect("deveria recusar");
        assert!(erro.contains("nota conectar"), "{erro}");
        let erro = Servico::novo(
            &cofre.path().join("nao-existe"),
            Estado::em(estado.path()),
            Timing::default(),
            token(),
        )
        .err()
        .expect("deveria recusar");
        assert!(erro.contains("não é uma pasta"), "{erro}");
    }

    #[test]
    fn a_sync_do_servico_usa_a_mesma_trava_das_escritas() {
        let cofre = tempfile::tempdir().unwrap();
        let pasta = tempfile::tempdir().unwrap();
        let estado = Estado::em(pasta.path());
        SyncConfig {
            server: "http://127.0.0.1:1".into(),
            device: "hp".into(),
            connected: true,
            enabled: true,
        }
        .save(&estado.sync.config)
        .unwrap();
        let token = TokenServico::novo("nst_x", OrigemToken::Arquivo).unwrap();
        let servico = Servico::novo(cofre.path(), estado, Timing::default(), token).unwrap();
        assert!(Arc::ptr_eq(&servico.gate, crate::sync::gate::global()));
    }

    #[test]
    fn conta_so_notas_fora_das_pastas_de_ponto() {
        let cofre = tempfile::tempdir().unwrap();
        for relativo in ["a.md", "p/b.MD", "p/c.txt", ".trash/d.md", ".obsidian/e.md"] {
            let caminho = cofre.path().join(relativo);
            std::fs::create_dir_all(caminho.parent().unwrap()).unwrap();
            std::fs::write(caminho, "x").unwrap();
        }
        assert_eq!(contar_notas(cofre.path()), 2);
    }
}
