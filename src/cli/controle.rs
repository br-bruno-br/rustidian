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
//! `Servico::destravar` é a função que faz o trabalho; o canal só a chama. A H3 (o endpoint HTTP
//! na Tailscale) chama a mesma função, sem este canal.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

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
                            let _ = std::thread::Builder::new()
                                .name("nota-controle-pedido".into())
                                .spawn(move || atender(conexao, &servico, &segredo));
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

fn atender(mut conexao: TcpStream, servico: &Servico, segredo: &str) {
    let _ = conexao.set_nonblocking(false);
    let _ = conexao.set_read_timeout(Some(ESPERA_DO_PEDIDO));
    let resposta = match ler_pedido(&conexao) {
        Some(pedido) => responder(pedido, servico, segredo),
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

fn responder(pedido: PedidoBruto, servico: &Servico, segredo: &str) -> Resposta {
    if !iguais(&pedido.segredo, segredo) {
        return Resposta::erro("Segredo do canal de controle incorreto.");
    }
    let resposta = match pedido.comando.as_str() {
        "estado" => Ok(()),
        "destravar" => match pedido.frase {
            Some(frase) => {
                let resultado = servico.destravar(&frase);
                apagar(frase);
                resultado.map_err(|e| e.to_string())
            }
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
