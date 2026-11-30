//! O canal de controle local do serviço: `nota estado`, `destravar` e `trancar` falam por aqui.
//!
//! - TCP em `127.0.0.1`, numa porta que o serviço escolhe (porta 0) e grava, junto de um
//!   segredo aleatório, em `controle.json` na pasta de estado (0600 no Linux). Funciona igual no
//!   Linux e no Windows, e dá para testar sem systemd nem soquete Unix.
//! - O protocolo é uma linha JSON por pedido e uma linha JSON por resposta:
//!   `{"segredo":"...","comando":"estado|destravar|trancar|ciclo","frase":"..."}` e
//!   `{"ok":true,"estado":{...}}` ou `{"ok":false,"erro":"..."}`.
//! - Quem não manda o segredo certo é recusado antes de qualquer coisa. Só quem lê o arquivo (o
//!   mesmo usuário do Linux, por causa do 0600) o conhece.
//! - A frase só passa pela conexão local, num campo do pedido. Nenhuma estrutura daqui
//!   deriva `Debug`, e nenhuma mensagem de erro repete o pedido: a frase não vai para log.
//!
//! `Servico::destravar` é a função que faz o trabalho; o canal só a chama. O HTTP da Tailscale
//! (H3a) é só de leitura e nunca destrava: a frase só entra por aqui.
//! - Frase errada tem freio: 5 erros seguidos travam o `destravar` por 60 s (nem a frase certa
//!   passa nesse tempo), e cada nova rodada de 5 erros dobra a espera, até 15 min. O freio só
//!   conta `WrongPassphrase` (rede fora do ar não é chute) e vive na memória do serviço.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::sync::connect::ConnectError;
use nota_cripto::ChaveCofre;
use serde::{Deserialize, Serialize};

use super::entrada::apagar;
use super::estado::{Estado, gravar_privado};
use super::servico::{EstadoServico, Servico};

/// Um pedido maior que isto é recusado (a frase mais longa cabe folgada).
const MAIOR_PEDIDO: u64 = 64 * 1024;
/// Um cliente que conecta e não fala é largado depois disto.
const ESPERA_DO_PEDIDO: Duration = Duration::from_secs(10);
/// O cliente espera até isto pela resposta: destravar baixa a chave e roda o Argon2id.
const ESPERA_DA_RESPOSTA: Duration = Duration::from_secs(150);

/// Quantas frases erradas seguidas travam o `destravar`, e a primeira espera (ela dobra a cada
/// nova rodada de erros, até o teto). Quem chuta a frase pelo canal local esbarra aqui.
const ERROS_ATE_ESPERAR: u32 = 5;
const ESPERA_INICIAL: Duration = Duration::from_secs(60);
const ESPERA_MAXIMA: Duration = Duration::from_secs(15 * 60);

/// O freio do `destravar` com frase errada, só na memória do serviço.
#[derive(Default)]
struct Freio {
    erros: u32,
    rodadas: u32,
    ate: Option<Instant>,
}

impl Freio {
    /// Quanto falta para poder tentar de novo, se está travado.
    fn espera(&self, agora: Instant) -> Option<Duration> {
        self.ate
            .filter(|ate| agora < *ate)
            .map(|ate| ate.duration_since(agora))
    }

    fn errou(&mut self, agora: Instant) {
        self.erros += 1;
        if self.erros >= ERROS_ATE_ESPERAR {
            let espera = ESPERA_INICIAL
                .saturating_mul(1u32 << self.rodadas.min(10))
                .min(ESPERA_MAXIMA);
            self.ate = Some(agora + espera);
            self.rodadas += 1;
            self.erros = 0;
        }
    }

    fn acertou(&mut self) {
        *self = Self::default();
    }
}

#[derive(Serialize, Deserialize)]
struct Arquivo {
    porta: u16,
    segredo: String,
}

#[derive(Deserialize)]
struct PedidoBruto {
    #[serde(default)]
    segredo: String,
    #[serde(default)]
    comando: String,
    #[serde(default)]
    frase: Option<String>,
}

/// A resposta do serviço. Nunca carrega a frase nem K.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Resposta {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub erro: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estado: Option<EstadoServico>,
}

impl Resposta {
    fn erro(mensagem: impl Into<String>) -> Self {
        Self {
            ok: false,
            erro: Some(mensagem.into()),
            estado: None,
        }
    }
}

/// O serviço escutando o canal. Ao ser largado, para a escuta e apaga o `controle.json`.
pub struct Canal {
    porta: u16,
    arquivo: PathBuf,
    parar: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// Um segredo de 256 bits do gerador do sistema. Reaproveita o gerador da chave do cofre
/// (`OsRng`) em vez de trazer um crate: os bytes aqui nunca são usados como K.
fn segredo_novo() -> String {
    let bytes = ChaveCofre::nova().bytes();
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Comparação que não para no primeiro byte diferente (a do canal de controle e a dos tokens do
/// HTTP, que comparam os hashes de mesmo tamanho).
pub(super) fn iguais(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

impl Canal {
    pub fn iniciar(servico: Arc<Servico>) -> Result<Self, String> {
        let estado = servico.estado_arquivos().clone();
        // Outro serviço vivo para este cofre: não sobe um segundo (dois ciclos disputando a mesma
        // pasta). Um arquivo velho de um serviço que caiu é simplesmente trocado.
        if lido(&estado).is_ok_and(|arquivo| conectar(arquivo.porta).is_ok()) {
            return Err(format!(
                "Já existe um serviço rodando para este cofre (veja {}).",
                estado.controle.display()
            ));
        }
        let escuta = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|e| format!("Não foi possível abrir o canal de controle local: {e}"))?;
        escuta
            .set_nonblocking(true)
            .map_err(|e| format!("Não foi possível abrir o canal de controle local: {e}"))?;
        let porta = escuta
            .local_addr()
            .map_err(|e| format!("Não foi possível abrir o canal de controle local: {e}"))?
            .port();
        let segredo = segredo_novo();
        let conteudo = serde_json::to_vec(&Arquivo {
            porta,
            segredo: segredo.clone(),
        })
        .map_err(|e| e.to_string())?;
        gravar_privado(&estado.controle, &conteudo)
            .map_err(|e| format!("Não foi possível gravar o arquivo de controle: {e}"))?;

        let freio = Arc::new(Mutex::new(Freio::default()));
        let parar = Arc::new(AtomicBool::new(false));
        let parar_da_thread = Arc::clone(&parar);
        let thread = std::thread::Builder::new()
            .name("nota-controle".into())
            .spawn(move || {
                while !parar_da_thread.load(Ordering::Relaxed) {
                    match escuta.accept() {
                        Ok((conexao, _)) => {
                            let servico = Arc::clone(&servico);
                            let segredo = segredo.clone();
                            let freio = Arc::clone(&freio);
                            let _ = std::thread::Builder::new()
                                .name("nota-controle-pedido".into())
                                .spawn(move || atender(conexao, &servico, &segredo, &freio));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(50)),
                    }
                }
            })
            .map_err(|e| format!("Não foi possível abrir o canal de controle local: {e}"))?;
        Ok(Self {
            porta,
            arquivo: estado.controle,
            parar,
            thread: Some(thread),
        })
    }

    pub fn porta(&self) -> u16 {
        self.porta
    }
}

impl Drop for Canal {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = std::fs::remove_file(&self.arquivo);
    }
}

fn atender(mut conexao: TcpStream, servico: &Servico, segredo: &str, freio: &Mutex<Freio>) {
    let _ = conexao.set_nonblocking(false);
    let _ = conexao.set_read_timeout(Some(ESPERA_DO_PEDIDO));
    let resposta = match ler_pedido(&conexao) {
        Some(pedido) => responder(pedido, servico, segredo, freio),
        None => Resposta::erro("Pedido inválido."),
    };
    if let Ok(mut linha) = serde_json::to_vec(&resposta) {
        linha.push(b'\n');
        let _ = conexao.write_all(&linha);
    }
}

fn ler_pedido(conexao: &TcpStream) -> Option<PedidoBruto> {
    let mut linha = String::new();
    BufReader::new(conexao.take(MAIOR_PEDIDO))
        .read_line(&mut linha)
        .ok()?;
    // O erro do serde pode repetir pedaços do texto: só o fato de ser inválido sai daqui.
    let pedido = serde_json::from_str(&linha).ok();
    apagar(linha);
    pedido
}

fn responder(
    pedido: PedidoBruto,
    servico: &Servico,
    segredo: &str,
    freio: &Mutex<Freio>,
) -> Resposta {
    if !iguais(&pedido.segredo, segredo) {
        return Resposta::erro("Segredo do canal de controle incorreto.");
    }
    let resposta = match pedido.comando.as_str() {
        "estado" => Ok(()),
        "destravar" => match pedido.frase {
            Some(frase) => destravar_com_freio(servico, frase, freio),
            None => Err("O pedido de destravar veio sem a frase.".to_owned()),
        },
        "trancar" => {
            servico.trancar();
            Ok(())
        }
        "ciclo" => {
            if servico.ciclo_agora() {
                Ok(())
            } else {
                Err("O serviço está trancado: destrave antes.".to_owned())
            }
        }
        _ => Err("Comando desconhecido.".to_owned()),
    };
    match resposta {
        Ok(()) => Resposta {
            ok: true,
            erro: None,
            estado: Some(servico.estado()),
        },
        Err(mensagem) => Resposta::erro(mensagem),
    }
}

/// `destravar` com o freio das frases erradas: depois de 5 erros seguidos o serviço nem tenta
/// (nem com a frase certa) até a espera acabar. Só `WrongPassphrase` conta: servidor fora do
/// ar ou token recusado não são chute.
fn destravar_com_freio(
    servico: &Servico,
    frase: String,
    freio: &Mutex<Freio>,
) -> Result<(), String> {
    let travar = || freio.lock().unwrap_or_else(PoisonError::into_inner);
    // Já destravado, a frase nem é conferida: não há o que proteger nem o que contar.
    let confere = !servico.destravado();
    if confere && let Some(falta) = travar().espera(Instant::now()) {
        apagar(frase);
        return Err(format!(
            "Muitas frases erradas seguidas: espere {} s antes de tentar destravar de novo.",
            falta.as_secs() + 1
        ));
    }
    let resultado = servico.destravar(&frase);
    apagar(frase);
    if confere {
        match &resultado {
            Ok(()) => travar().acertou(),
            Err(ConnectError::WrongPassphrase) => travar().errou(Instant::now()),
            Err(_) => {}
        }
    }
    resultado.map_err(|e| e.to_string())
}

fn lido(estado: &Estado) -> Result<Arquivo, String> {
    let bytes = std::fs::read(&estado.controle).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

fn conectar(porta: u16) -> std::io::Result<TcpStream> {
    TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, porta)),
        Duration::from_secs(3),
    )
}

/// O cliente: lê o `controle.json`, manda um pedido ao serviço e devolve a resposta.
/// `comando` é `estado`, `destravar`, `trancar` ou `ciclo`; `frase` só vale para `destravar`.
pub fn pedir(estado: &Estado, comando: &str, frase: Option<&str>) -> Result<Resposta, String> {
    let arquivo = match lido(estado) {
        Ok(arquivo) => arquivo,
        Err(_) if !estado.controle.exists() => {
            return Err(format!(
                "O serviço não está rodando (não achei {}). Suba com \"nota servico\".",
                estado.controle.display()
            ));
        }
        Err(e) => return Err(format!("O arquivo de controle está danificado: {e}")),
    };
    let mut conexao = conectar(arquivo.porta).map_err(|_| {
        format!(
            "O serviço não responde na porta {}: ele caiu? Suba de novo com \"nota servico\".",
            arquivo.porta
        )
    })?;
    let _ = conexao.set_read_timeout(Some(ESPERA_DA_RESPOSTA));
    let mut pedido = serde_json::json!({
        "segredo": arquivo.segredo,
        "comando": comando,
        "frase": frase,
    })
    .to_string();
    pedido.push('\n');
    let enviado = conexao.write_all(pedido.as_bytes());
    apagar(pedido);
    enviado.map_err(|e| format!("Não foi possível falar com o serviço: {e}"))?;
    let mut linha = String::new();
    BufReader::new(conexao)
        .read_line(&mut linha)
        .map_err(|e| format!("O serviço não respondeu: {e}"))?;
    serde_json::from_str(&linha).map_err(|_| "O serviço respondeu algo ilegível.".to_owned())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cinco_erros_seguidos_travam_o_destravar_e_a_espera_cresce() {
        let mut freio = Freio::default();
        let t0 = Instant::now();
        for _ in 0..4 {
            freio.errou(t0);
        }
        assert_eq!(freio.espera(t0), None, "4 erros ainda deixam tentar");
        freio.errou(t0);
        assert_eq!(freio.espera(t0), Some(Duration::from_secs(60)));
        assert_eq!(
            freio.espera(t0 + Duration::from_secs(59)),
            Some(Duration::from_secs(1))
        );
        assert_eq!(freio.espera(t0 + Duration::from_secs(60)), None);

        // Passada a espera, mais 5 erros dobram o castigo (120 s); depois 240 s...
        let t1 = t0 + Duration::from_secs(61);
        for _ in 0..5 {
            freio.errou(t1);
        }
        assert_eq!(freio.espera(t1), Some(Duration::from_secs(120)));
        let t2 = t1 + Duration::from_secs(121);
        for _ in 0..5 {
            freio.errou(t2);
        }
        assert_eq!(freio.espera(t2), Some(Duration::from_secs(240)));
    }

    #[test]
    fn a_espera_tem_teto_de_15_minutos() {
        let mut freio = Freio::default();
        let mut agora = Instant::now();
        for _ in 0..20 {
            for _ in 0..5 {
                freio.errou(agora);
            }
            assert!(freio.espera(agora).unwrap() <= Duration::from_secs(15 * 60));
            agora += Duration::from_secs(16 * 60);
        }
        assert_eq!(
            freio.espera(agora - Duration::from_secs(16 * 60)),
            Some(Duration::from_secs(15 * 60))
        );
    }

    #[test]
    fn um_acerto_zera_os_erros_e_a_espera() {
        let mut freio = Freio::default();
        let agora = Instant::now();
        for _ in 0..4 {
            freio.errou(agora);
        }
        freio.acertou();
        for _ in 0..4 {
            freio.errou(agora);
        }
        assert_eq!(freio.espera(agora), None, "a contagem recomeçou do zero");
        freio.errou(agora);
        assert!(freio.espera(agora).is_some());
        freio.acertou();
        assert_eq!(freio.espera(agora), None);
        // E a espera volta a ser a de 60 s, não a de uma rodada mais alta.
        for _ in 0..5 {
            freio.errou(agora);
        }
        assert_eq!(freio.espera(agora), Some(Duration::from_secs(60)));
    }
}
