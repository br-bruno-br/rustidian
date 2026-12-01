//! O HTTP do `nota servico` (H3a do plano headless): outros aparelhos da Tailscale consultam o
//! cofre do HP. As rotas `/v1/*` são só de leitura e só GET: nada nelas escreve no cofre, destrava,
//! tranca nem sincroniza (a frase só entra pelo canal de controle local, em `controle.rs`). A
//! ÚNICA escrita remota é pelo `POST /mcp` (H3b e H4), e só para um token criado com `--escrita`
//! (`tokens_http.rs`); o conteúdo e as regras dela estão em `escrita.rs`.
//!
//! - **Endereço** (`--http IP:PORTA`): só o IPv4 da Tailscale (`100.64.0.0/10`), o IPv6 dela
//!   (`fd7a:115c:a1e0::/48`) ou o loopback (para teste). `0.0.0.0`, `::` e qualquer outro são
//!   recusados ([`validar_endereco`]).
//! - **Token por aparelho**: `Authorization: Bearer <token>` (`tokens_http.rs`, relido a cada pedido,
//!   então revogar vale na hora). O token e o cabeçalho nunca vão para log. 10 falhas seguidas de um
//!   mesmo IP levam a 429 por 60 s ([`Limites`]); durante o bloqueio nem o token certo passa.
//! - **Rotas** (GET, sempre JSON): `/v1/estado`, `/v1/buscar?q=&limite=`, `/v1/ler?caminho=`,
//!   `/v1/listar?pasta=&tag=&limite=` e `/v1/backlinks?caminho=&limite=`. Rota desconhecida: 404;
//!   outro método: 405; URL acima de 8 KB: 414; cabeçalhos acima de 16 KB: 431; corpo acima de
//!   64 KB (ou em pedaços): 413 e 400. Cada rota chama o mesmo código do `nota ... --json`
//!   (`comandos::executar`), então a busca, a leitura e a recusa de caminho fora do cofre são as do CLI.
//! - **Sem dependência pesada**: threads e `std::net`, mais o `httparse` (o parser, já no lock).
//!   No máximo 32 conexões ao mesmo tempo, uma requisição por conexão (`Connection: close`) e 10 s
//!   para o cliente falar.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::json;

use super::comandos;
use super::estado::Estado;
use super::mcp;
use super::servico::EstadoServico;
use super::tokens_http::Tokens;
use super::{Comando, Falha, Opcoes};
use crate::index_photo::IndexPhoto;
use crate::vault::Vault;

/// A URL (caminho e consulta) mais longa aceita.
pub const MAIOR_URL: usize = 8 * 1024;
/// Linha de pedido e cabeçalhos juntos.
const MAIORES_CABECALHOS: usize = 16 * 1024;
const MAIOR_CORPO: u64 = 64 * 1024;
const MAX_CABECALHOS: usize = 64;
const MAX_CONEXOES: usize = 32;
/// O cliente tem isto para mandar o pedido inteiro.
const ESPERA: Duration = Duration::from_secs(10);
/// O índice em memória vale isto; depois é aberto de novo (pega o que a sync trouxe).
const VALIDADE_DO_INDICE: Duration = Duration::from_secs(3);
const MAIOR_LIMITE: usize = 10_000;
const LIMITE_PADRAO: usize = 1_000;
const MAX_IPS_NA_MEMORIA: usize = 4096;

const FORMATO: &str = "100.64.0.0/10 ou fd7a:115c:a1e0::/48";

/// Confere o `--http`: `IP:PORTA` com o IP da Tailscale ou o loopback.
pub fn validar_endereco(texto: &str) -> Result<SocketAddr, String> {
    let endereco: SocketAddr = texto.trim().parse().map_err(|_| {
        format!(
            "--http pede IP:PORTA com o IP da Tailscale deste computador ({FORMATO}; veja \"tailscale ip\") ou 127.0.0.1 para teste, como 100.101.102.103:8081; recebi \"{texto}\"."
        )
    })?;
    validar_ip(endereco)
}

/// O que `validar_endereco` faz depois de ler o texto (a lib também o usa ao subir o servidor).
pub fn validar_ip(endereco: SocketAddr) -> Result<SocketAddr, String> {
    let ip = endereco.ip();
    if ip.is_unspecified() {
        return Err(format!(
            "--http não aceita {ip}: isso abriria o servidor em todas as interfaces. Use o IP da Tailscale deste computador ({FORMATO}; veja \"tailscale ip\") ou 127.0.0.1 para teste."
        ));
    }
    let permitido = match ip {
        IpAddr::V4(v4) => v4 == Ipv4Addr::LOCALHOST || tailscale_v4(v4),
        IpAddr::V6(v6) => v6 == Ipv6Addr::LOCALHOST || tailscale_v6(v6),
    };
    if !permitido {
        return Err(format!(
            "--http não aceita {ip}: só vale o IP da Tailscale deste computador ({FORMATO}; veja \"tailscale ip\") ou 127.0.0.1 / ::1 para teste."
        ));
    }
    Ok(endereco)
}

/// `100.64.0.0/10`.
fn tailscale_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (b & 0b1100_0000) == 0b0100_0000
}

/// `fd7a:115c:a1e0::/48`.
fn tailscale_v6(ip: Ipv6Addr) -> bool {
    let [a, b, c, ..] = ip.segments();
    a == 0xfd7a && b == 0x115c && c == 0xa1e0
}

/// Quantas falhas seguidas de um IP bloqueiam esse IP, e por quanto tempo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limites {
    pub falhas: u32,
    pub bloqueio: Duration,
}

impl Default for Limites {
    fn default() -> Self {
        Self {
            falhas: 10,
            bloqueio: Duration::from_secs(60),
        }
    }
}

/// O que o servidor precisa para subir.
pub struct ConfigHttp {
    pub endereco: SocketAddr,
    pub cofre: PathBuf,
    /// A pasta de estado: de lá vêm `http-tokens.json` e, para a foto do índice, a própria pasta.
    pub estado: Estado,
    pub limites: Limites,
}

/// De onde `/v1/estado` tira o estado do serviço (o `Servico::estado`, nos binários).
pub type FonteDoEstado = Arc<dyn Fn() -> EstadoServico + Send + Sync>;

#[derive(Default)]
struct Registro {
    falhas: u32,
    bloqueado_ate: Option<Instant>,
}

/// As falhas seguidas por IP, só na memória.
#[derive(Default)]
struct Tentativas {
    por_ip: HashMap<IpAddr, Registro>,
}

impl Tentativas {
    /// Quanto falta para o IP poder tentar de novo, se está bloqueado.
    fn bloqueado(&mut self, ip: IpAddr, agora: Instant) -> Option<Duration> {
        let ate = self.por_ip.get(&ip)?.bloqueado_ate?;
        if agora < ate {
            return Some(ate - agora);
        }
        // O bloqueio passou: recomeça do zero.
        self.por_ip.remove(&ip);
        None
    }

    fn falhou(&mut self, ip: IpAddr, agora: Instant, limites: &Limites) {
        if self.por_ip.len() >= MAX_IPS_NA_MEMORIA {
            self.por_ip
                .retain(|_, registro| registro.bloqueado_ate.is_some_and(|ate| ate > agora));
            if self.por_ip.len() >= MAX_IPS_NA_MEMORIA && !self.por_ip.contains_key(&ip) {
                return;
            }
        }
        let registro = self.por_ip.entry(ip).or_default();
        registro.falhas += 1;
        if registro.falhas >= limites.falhas {
            registro.bloqueado_ate = Some(agora + limites.bloqueio);
        }
    }

    fn acertou(&mut self, ip: IpAddr) {
        self.por_ip.remove(&ip);
    }
}

/// O que as consultas precisam, sem rede nem token: o cofre, o índice aberto e de onde vem o estado.
/// O HTTP (`/v1/*` e `/mcp`) e o `nota mcp` por stdio usam o mesmo `Nucleo`, então a busca, a leitura
/// e a recusa de caminho fora do cofre são sempre as mesmas. As ferramentas de escrita do MCP
/// também passam por ele: gravam em `cofre()` e depois soltam o índice (`invalidar_indice`).
pub(super) struct Nucleo {
    cofre: PathBuf,
    foto: IndexPhoto,
    fonte: FonteDoEstado,
    /// O índice aberto e quando. Um pedido por vez abre ou usa o índice (a memória do HP é curta).
    vault: Mutex<Option<(Instant, Vault)>>,
}

struct Interno {
    nucleo: Nucleo,
    tokens: Tokens,
    limites: Limites,
    tentativas: Mutex<Tentativas>,
    ativas: AtomicUsize,
}

/// O servidor no ar. Ao ser largado, para de aceitar conexões.
pub struct ServidorHttp {
    endereco: SocketAddr,
    parar: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ServidorHttp {
    pub fn iniciar(config: ConfigHttp, fonte: FonteDoEstado) -> Result<Self, String> {
        let endereco = validar_ip(config.endereco)?;
        let escuta = TcpListener::bind(endereco)
            .map_err(|e| format!("Não foi possível abrir o HTTP em {endereco}: {e}"))?;
        escuta
            .set_nonblocking(true)
            .map_err(|e| format!("Não foi possível abrir o HTTP em {endereco}: {e}"))?;
        let endereco = escuta
            .local_addr()
            .map_err(|e| format!("Não foi possível abrir o HTTP em {endereco}: {e}"))?;
        let pasta = config
            .estado
            .controle
            .parent()
            .map(PathBuf::from)
            .unwrap_or_default();
        let interno = Arc::new(Interno {
            nucleo: Nucleo::novo(
                config.cofre,
                IndexPhoto::At(pasta.join("indice-http.photo")),
                fonte,
            ),
            tokens: Tokens::em(&config.estado),
            limites: config.limites,
            tentativas: Mutex::new(Tentativas::default()),
            ativas: AtomicUsize::new(0),
        });
        let parar = Arc::new(AtomicBool::new(false));
        let parar_da_thread = Arc::clone(&parar);
        let thread = std::thread::Builder::new()
            .name("nota-http".into())
            .spawn(move || aceitar(&escuta, &interno, &parar_da_thread))
            .map_err(|e| format!("Não foi possível abrir o HTTP em {endereco}: {e}"))?;
        Ok(Self {
            endereco,
            parar,
            thread: Some(thread),
        })
    }

    /// O endereço de verdade (a porta que o sistema deu, se foi pedida a 0).
    pub fn endereco(&self) -> SocketAddr {
        self.endereco
    }
}

impl Drop for ServidorHttp {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Conta a conexão enquanto ela vive.
struct Ativa(Arc<Interno>);

impl Drop for Ativa {
    fn drop(&mut self) {
        self.0.ativas.fetch_sub(1, Ordering::Relaxed);
    }
}

fn aceitar(escuta: &TcpListener, interno: &Arc<Interno>, parar: &AtomicBool) {
    let mut ultima_limpeza = Instant::now();
    while !parar.load(Ordering::Relaxed) {
        match escuta.accept() {
            Ok((conexao, par)) => {
                if interno.ativas.fetch_add(1, Ordering::Relaxed) >= MAX_CONEXOES {
                    interno.ativas.fetch_sub(1, Ordering::Relaxed);
                    recusar_ocupado(conexao);
                    continue;
                }
                let ativa = Ativa(Arc::clone(interno));
                let ip = par.ip().to_canonical();
                let criada = std::thread::Builder::new()
                    .name("nota-http-pedido".into())
                    .spawn(move || {
                        atender(&ativa.0, conexao, ip);
                        drop(ativa);
                    });
                // Se a thread não nasceu, a closure (e a `Ativa`) foi descartada e a conta baixou.
                drop(criada);
            }
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
        // O índice parado ocupa memória à toa: solta depois de um tempo sem uso.
        if ultima_limpeza.elapsed() >= Duration::from_millis(500) {
            ultima_limpeza = Instant::now();
            interno.nucleo.soltar_o_indice_parado();
        }
    }
}

fn recusar_ocupado(mut conexao: TcpStream) {
    let _ = conexao.set_nonblocking(false);
    let _ = conexao.set_write_timeout(Some(Duration::from_secs(2)));
    let resposta = Resposta::erro(503, "Servidor ocupado: tente de novo daqui a pouco.");
    escrever(&mut conexao, &resposta, false);
    let _ = conexao.shutdown(Shutdown::Both);
}

pub(super) struct Resposta {
    pub(super) codigo: u16,
    pub(super) corpo: String,
    extras: Vec<(&'static str, String)>,
}

impl Resposta {
    fn json(codigo: u16, corpo: String) -> Self {
        Self {
            codigo,
            corpo,
            extras: Vec::new(),
        }
    }

    fn erro(codigo: u16, mensagem: &str) -> Self {
        Self::json(codigo, json!({ "erro": mensagem }).to_string())
    }

    fn com(mut self, nome: &'static str, valor: impl Into<String>) -> Self {
        self.extras.push((nome, valor.into()));
        self
    }
}

fn razao(codigo: u16) -> &'static str {
    match codigo {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Content Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

fn escrever(conexao: &mut TcpStream, resposta: &Resposta, com_corpo: bool) {
    // Sem corpo (o 202 do MCP) não há o que tipar.
    let tipo = if resposta.corpo.is_empty() {
        ""
    } else {
        "Content-Type: application/json; charset=utf-8\r\n"
    };
    let mut bruto = format!(
        "HTTP/1.1 {} {}\r\n{tipo}Content-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n",
        resposta.codigo,
        razao(resposta.codigo),
        resposta.corpo.len()
    );
    for (nome, valor) in &resposta.extras {
        bruto.push_str(&format!("{nome}: {valor}\r\n"));
    }
    bruto.push_str("\r\n");
    if com_corpo {
        bruto.push_str(&resposta.corpo);
    }
    let _ = conexao.write_all(bruto.as_bytes());
    let _ = conexao.flush();
}

/// Fecha sem RST: o que o cliente ainda mandava (um corpo que não lemos) é descartado por um
/// instante, senão o sistema pode jogar fora a resposta que acabamos de escrever.
fn encerrar(mut conexao: TcpStream) {
    let _ = conexao.shutdown(Shutdown::Write);
    let _ = conexao.set_read_timeout(Some(Duration::from_millis(300)));
    let fim = Instant::now() + Duration::from_secs(1);
    let mut lixo = [0u8; 4096];
    let mut total = 0usize;
    while Instant::now() < fim && total < 64 * 1024 {
        match conexao.read(&mut lixo) {
            Ok(0) | Err(_) => break,
            Ok(n) => total += n,
        }
    }
}

/// O que sobra do pedido depois de lido. Sem `Debug`: o cabeçalho `Authorization` não vai a log.
struct Pedido {
    metodo: String,
    alvo: String,
    token: Option<String>,
    /// Veio um cabeçalho `Origin` (de um navegador): o `/mcp` recusa qualquer um.
    origem: bool,
    tipo: Option<String>,
    /// O corpo, só do POST (os outros métodos o descartam).
    corpo: Vec<u8>,
}

fn atender(interno: &Interno, mut conexao: TcpStream, ip: IpAddr) {
    let _ = conexao.set_nonblocking(false);
    let _ = conexao.set_write_timeout(Some(ESPERA));
    let (resposta, com_corpo) = match ler_pedido(&mut conexao) {
        Ok(pedido) => {
            let com_corpo = pedido.metodo != "HEAD";
            (tratar(interno, &pedido, ip, Instant::now()), com_corpo)
        }
        Err(resposta) => (resposta, true),
    };
    escrever(&mut conexao, &resposta, com_corpo);
    encerrar(conexao);
}

fn ler_pedido(conexao: &mut TcpStream) -> Result<Pedido, Resposta> {
    let fim = Instant::now() + ESPERA;
    let mut lido: Vec<u8> = Vec::with_capacity(2048);
    let mut bloco = [0u8; 2048];
    let (tamanho_da_cabeca, pedido, corpo) = loop {
        if !lido.is_empty() {
            let mut cabecalhos = [httparse::EMPTY_HEADER; MAX_CABECALHOS];
            let mut analise = httparse::Request::new(&mut cabecalhos);
            match analise.parse(&lido) {
                Ok(httparse::Status::Complete(tamanho)) => {
                    let (pedido, corpo) = extrair(&analise)?;
                    break (tamanho, pedido, corpo);
                }
                Ok(httparse::Status::Partial) => {
                    if lido.len() >= MAIORES_CABECALHOS {
                        return Err(Resposta::erro(
                            431,
                            "Cabeçalhos grandes demais (o limite é 16 KB).",
                        ));
                    }
                    // A linha do pedido ainda nem acabou e já passou do limite da URL.
                    if lido.len() > MAIOR_URL + 64 && !lido.contains(&b'\n') {
                        return Err(Resposta::erro(414, "URL grande demais (o limite é 8 KB)."));
                    }
                }
                Err(httparse::Error::TooManyHeaders) => {
                    return Err(Resposta::erro(431, "Cabeçalhos demais."));
                }
                Err(_) => return Err(Resposta::erro(400, "Pedido HTTP inválido.")),
            }
        }
        let resta = fim.saturating_duration_since(Instant::now());
        if resta.is_zero() {
            return Err(Resposta::erro(408, "O pedido demorou demais."));
        }
        let _ = conexao.set_read_timeout(Some(resta));
        match conexao.read(&mut bloco) {
            Ok(0) | Err(_) => return Err(Resposta::erro(400, "Pedido incompleto.")),
            Ok(n) => lido.extend_from_slice(&bloco[..n]),
        }
    };
    if corpo > MAIOR_CORPO {
        return Err(Resposta::erro(
            413,
            "Corpo grande demais (o limite é 64 KB).",
        ));
    }
    // O corpo é lido até o fim: o do POST fica no pedido e o dos outros métodos (que não deveriam
    // ter) é jogado fora, para fechar sem RST. Cabe em 64 KB, então a memória é pequena.
    let mut pedido = pedido;
    let mut lido_do_corpo = lido[tamanho_da_cabeca..].to_vec();
    let mut falhou: Option<Resposta> = None;
    while (lido_do_corpo.len() as u64) < corpo {
        let resta = fim.saturating_duration_since(Instant::now());
        if resta.is_zero() {
            falhou = Some(Resposta::erro(408, "O pedido demorou demais."));
            break;
        }
        let _ = conexao.set_read_timeout(Some(resta));
        match conexao.read(&mut bloco) {
            Ok(0) | Err(_) => {
                falhou = Some(Resposta::erro(400, "Corpo incompleto."));
                break;
            }
            Ok(n) => lido_do_corpo.extend_from_slice(&bloco[..n]),
        }
    }
    if pedido.metodo == "POST" {
        if let Some(resposta) = falhou {
            return Err(resposta);
        }
        lido_do_corpo.truncate(corpo as usize);
        pedido.corpo = lido_do_corpo;
    }
    Ok(pedido)
}

/// Confere o pedido já analisado e devolve o que importa e o `Content-Length`.
fn extrair(analise: &httparse::Request) -> Result<(Pedido, u64), Resposta> {
    let (Some(metodo), Some(alvo), Some(versao)) = (analise.method, analise.path, analise.version)
    else {
        return Err(Resposta::erro(400, "Pedido HTTP inválido."));
    };
    if versao > 1 {
        return Err(Resposta::erro(400, "Só HTTP/1.0 e HTTP/1.1."));
    }
    if alvo.len() > MAIOR_URL {
        return Err(Resposta::erro(414, "URL grande demais (o limite é 8 KB)."));
    }
    let mut token = None;
    let mut origem = false;
    let mut tipo = None;
    let mut corpo = 0u64;
    for cabecalho in analise.headers.iter() {
        let nome = cabecalho.name;
        if nome.eq_ignore_ascii_case("transfer-encoding") {
            return Err(Resposta::erro(400, "Corpo em pedaços não é aceito."));
        } else if nome.eq_ignore_ascii_case("content-length") {
            corpo = std::str::from_utf8(cabecalho.value)
                .ok()
                .and_then(|valor| valor.trim().parse().ok())
                .ok_or_else(|| Resposta::erro(400, "Content-Length inválido."))?;
        } else if nome.eq_ignore_ascii_case("authorization") && token.is_none() {
            token = bearer(cabecalho.value);
        } else if nome.eq_ignore_ascii_case("origin") {
            origem = true;
        } else if nome.eq_ignore_ascii_case("content-type") && tipo.is_none() {
            tipo = std::str::from_utf8(cabecalho.value)
                .ok()
                .map(|valor| valor.trim().to_owned());
        }
    }
    Ok((
        Pedido {
            metodo: metodo.to_owned(),
            alvo: alvo.to_owned(),
            token,
            origem,
            tipo,
            corpo: Vec::new(),
        },
        corpo,
    ))
}

/// O token de `Bearer <token>` (o esquema não liga para a caixa).
fn bearer(valor: &[u8]) -> Option<String> {
    let texto = std::str::from_utf8(valor).ok()?.trim();
    let (esquema, token) = texto.split_once(' ')?;
    let token = token.trim();
    (esquema.eq_ignore_ascii_case("bearer") && !token.is_empty() && token.len() <= 512)
        .then(|| token.to_owned())
}

fn tratar(interno: &Interno, pedido: &Pedido, ip: IpAddr, agora: Instant) -> Resposta {
    {
        let mut tentativas = interno
            .tentativas
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(falta) = tentativas.bloqueado(ip, agora) {
            let segundos = falta.as_secs() + u64::from(falta.subsec_nanos() > 0);
            return Resposta::erro(429, "Muitas tentativas com token errado: espere um pouco.")
                .com("Retry-After", segundos.max(1).to_string());
        }
    }
    let dono = match &pedido.token {
        Some(token) => interno.tokens.conferir(token),
        None => Ok(None),
    };
    let escrita = matches!(&dono, Ok(Some(acesso)) if acesso.escrita);
    match dono {
        Err(_) => {
            return Resposta::erro(500, "O arquivo de tokens do serviço está com problema.");
        }
        Ok(None) => {
            interno
                .tentativas
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .falhou(ip, agora, &interno.limites);
            return Resposta::erro(401, "Token ausente ou inválido.")
                .com("WWW-Authenticate", "Bearer");
        }
        Ok(Some(_)) => interno
            .tentativas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .acertou(ip),
    }
    let caminho = pedido.alvo.split('?').next().unwrap_or_default();
    if caminho == "/mcp" {
        return tratar_mcp(interno, pedido, escrita);
    }
    if pedido.metodo != "GET" {
        return Resposta::erro(405, "Só GET: este servidor é somente leitura.").com("Allow", "GET");
    }
    rotear(&interno.nucleo, &pedido.alvo)
}

/// `POST /mcp`: o transporte "Streamable HTTP" do MCP, só com resposta `application/json` (sem SSE).
/// Já passou pela autenticação e pelo freio de falhas; `escrita` diz se o token pode usar as
/// ferramentas que escrevem no cofre.
fn tratar_mcp(interno: &Interno, pedido: &Pedido, escrita: bool) -> Resposta {
    // Um navegador sempre manda Origin; clientes de linha de comando, não. Recusa qualquer um
    // (proteção contra DNS rebinding).
    if pedido.origem {
        return Resposta::erro(403, "O MCP não aceita pedidos com o cabeçalho Origin.");
    }
    if pedido.metodo != "POST" {
        return Resposta::erro(405, "O /mcp só aceita POST: não há fluxo do servidor.")
            .com("Allow", "POST");
    }
    let json = pedido.tipo.as_deref().is_some_and(|tipo| {
        tipo.split(';')
            .next()
            .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
    });
    if !json {
        return Resposta::erro(415, "O corpo precisa ser application/json.");
    }
    match mcp::tratar(&pedido.corpo, &interno.nucleo, escrita) {
        mcp::Retorno::Nenhum => Resposta::json(202, String::new()),
        mcp::Retorno::Resposta(corpo) => Resposta::json(200, corpo),
        mcp::Retorno::Invalida(corpo) => Resposta::json(400, corpo),
    }
}

fn rotear(nucleo: &Nucleo, alvo: &str) -> Resposta {
    let (caminho, consulta) = alvo.split_once('?').unwrap_or((alvo, ""));
    let parametros = match parametros(consulta) {
        Ok(parametros) => parametros,
        Err(mensagem) => return Resposta::erro(400, &mensagem),
    };
    match nucleo.rota(caminho, &parametros) {
        Ok(resposta) | Err(resposta) => resposta,
    }
}

impl Nucleo {
    pub(super) fn novo(cofre: PathBuf, foto: IndexPhoto, fonte: FonteDoEstado) -> Self {
        Self {
            cofre,
            foto,
            fonte,
            vault: Mutex::new(None),
        }
    }

    /// A pasta do cofre (onde a escrita do MCP grava).
    pub(super) fn cofre(&self) -> &std::path::Path {
        &self.cofre
    }

    /// Solta o índice em memória: depois de uma escrita, o pedido seguinte já vê a nota nova (o
    /// índice só se renovaria depois de `VALIDADE_DO_INDICE`).
    pub(super) fn invalidar_indice(&self) {
        *self.vault.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// As rotas de leitura, pelo caminho (`/v1/buscar`...) e os parâmetros já decodificados. O
    /// `/mcp` chama isto mesmo com os argumentos da ferramenta, para valer as mesmas regras.
    pub(super) fn rota(
        &self,
        caminho: &str,
        parametros: &HashMap<String, String>,
    ) -> Result<Resposta, Resposta> {
        let obrigatorio = |nome: &str| -> Result<&str, Resposta> {
            parametros
                .get(nome)
                .map(|valor| valor.trim())
                .filter(|valor| !valor.is_empty())
                .ok_or_else(|| Resposta::erro(400, &format!("Faltou o parâmetro {nome}.")))
        };
        let limite = |padrao: Option<usize>| -> Result<Option<usize>, Resposta> {
            match parametros.get("limite") {
                None => Ok(padrao),
                Some(texto) => match texto.trim().parse::<usize>() {
                    Ok(limite) if limite > 0 => Ok(Some(limite.min(MAIOR_LIMITE))),
                    _ => Err(Resposta::erro(
                        400,
                        &format!("limite pede um número inteiro maior que zero, não \"{texto}\"."),
                    )),
                },
            }
        };
        let opcoes = |limite| Opcoes {
            json: true,
            limite,
            ..Opcoes::default()
        };
        match caminho {
            "/v1/estado" => {
                let estado = (self.fonte)();
                Ok(Resposta::json(
                    200,
                    serde_json::to_string(&estado).unwrap_or_else(|_| "{}".into()),
                ))
            }
            "/v1/buscar" => {
                let q = obrigatorio("q")?;
                Ok(self.consultar(Comando::Buscar, q, &opcoes(limite(None)?)))
            }
            "/v1/ler" => {
                let nota = nota_dentro_do_cofre(obrigatorio("caminho")?)?;
                Ok(self.consultar(Comando::Ler, nota, &opcoes(None)))
            }
            "/v1/backlinks" => {
                let nota = nota_dentro_do_cofre(obrigatorio("caminho")?)?;
                Ok(self.consultar(
                    Comando::Backlinks,
                    nota,
                    &opcoes(limite(Some(LIMITE_PADRAO))?),
                ))
            }
            "/v1/listar" => {
                let mut opcoes = opcoes(limite(Some(MAIOR_LIMITE))?);
                opcoes.pasta = parametros.get("pasta").cloned();
                opcoes.tag = parametros.get("tag").cloned();
                Ok(self.consultar(Comando::Listar, "", &opcoes))
            }
            _ => Err(Resposta::erro(404, "Rota desconhecida.")),
        }
    }

    /// Roda o comando do CLI sobre o índice e traduz o resultado: `[]` é 200, "não achei" é 404
    /// e uso errado (uma busca que o app recusa) é 400.
    fn consultar(&self, comando: Comando, texto: &str, opcoes: &Opcoes) -> Resposta {
        let resultado = self.com_vault(|vault| comandos::executar(comando, texto, opcoes, vault));
        match resultado {
            Err(mensagem) => Resposta::erro(500, &mensagem),
            Ok(Ok(saida)) => Resposta::json(200, saida.trim_end().to_owned()),
            Ok(Err(Falha::Uso(mensagem))) => Resposta::erro(400, &mensagem),
            Ok(Err(Falha::Nada { mensagem, stdout })) => {
                if stdout.trim().is_empty() {
                    Resposta::erro(404, &mensagem)
                } else {
                    Resposta::json(200, stdout.trim_end().to_owned())
                }
            }
        }
    }

    fn com_vault<T>(&self, usar: impl FnOnce(&Vault) -> T) -> Result<T, String> {
        let mut guarda = self.vault.lock().unwrap_or_else(PoisonError::into_inner);
        if guarda
            .as_ref()
            .is_none_or(|(quando, _)| quando.elapsed() > VALIDADE_DO_INDICE)
        {
            // Solta o índice velho antes de abrir o novo: dois juntos estourariam a memória.
            *guarda = None;
            let vault = Vault::open_with_photo(&self.cofre, self.foto.clone())?;
            *guarda = Some((Instant::now(), vault));
        }
        match guarda.as_ref() {
            Some((_, vault)) => Ok(usar(vault)),
            None => Err("O índice do cofre não abriu.".into()),
        }
    }

    /// O índice parado ocupa memória à toa: solta depois de um tempo sem uso.
    pub(super) fn soltar_o_indice_parado(&self) {
        if let Ok(mut vault) = self.vault.try_lock()
            && vault
                .as_ref()
                .is_some_and(|(quando, _)| quando.elapsed() > VALIDADE_DO_INDICE)
        {
            *vault = None;
        }
    }
}

/// Recusa já na entrada o que sai do cofre (`..`, caminho absoluto, `C:`, NUL). Não é a única
/// defesa: `Vault::resolve` e `Vault::read` do CLI recusam o resto, symlinks inclusive.
fn nota_dentro_do_cofre(caminho: &str) -> Result<&str, Resposta> {
    let fora = caminho.contains('\0')
        || caminho.starts_with(['/', '\\'])
        || caminho.as_bytes().get(1) == Some(&b':')
        || caminho.split(['/', '\\']).any(|parte| parte == "..");
    if fora {
        return Err(Resposta::erro(
            400,
            "O caminho precisa ficar dentro do cofre (sem .. nem caminho absoluto).",
        ));
    }
    Ok(caminho)
}

/// `a=1&b=dois+tres%21` em pares decodificados; vale o primeiro de cada nome.
fn parametros(consulta: &str) -> Result<HashMap<String, String>, String> {
    let mut achados = HashMap::new();
    for parte in consulta.split('&').filter(|parte| !parte.is_empty()) {
        let (nome, valor) = parte.split_once('=').unwrap_or((parte, ""));
        let (nome, valor) = (decodificar(nome)?, decodificar(valor)?);
        achados.entry(nome).or_insert(valor);
    }
    Ok(achados)
}

fn decodificar(texto: &str) -> Result<String, String> {
    let com_espacos = texto.replace('+', " ");
    let decodificado = percent_encoding::percent_decode_str(&com_espacos)
        .decode_utf8()
        .map_err(|_| "Um parâmetro não é UTF-8 válido.".to_owned())?;
    if decodificado.contains('\0') {
        return Err("Um parâmetro tem um caractere nulo.".into());
    }
    Ok(decodificado.into_owned())
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ip(texto: &str) -> IpAddr {
        texto.parse().unwrap()
    }

    #[test]
    fn os_blocos_da_tailscale_nas_pontas() {
        assert!(tailscale_v4("100.64.0.0".parse().unwrap()));
        assert!(tailscale_v4("100.127.255.255".parse().unwrap()));
        assert!(!tailscale_v4("100.63.255.255".parse().unwrap()));
        assert!(!tailscale_v4("100.128.0.0".parse().unwrap()));
        assert!(!tailscale_v4("101.64.0.0".parse().unwrap()));
        assert!(tailscale_v6("fd7a:115c:a1e0::".parse().unwrap()));
        assert!(tailscale_v6(
            "fd7a:115c:a1e0:ffff:ffff:ffff:ffff:ffff".parse().unwrap()
        ));
        assert!(!tailscale_v6("fd7a:115c:a1e1::".parse().unwrap()));
        assert!(!tailscale_v6("fd7a:115d:a1e0::".parse().unwrap()));
        assert!(!tailscale_v6("fd7b:115c:a1e0::".parse().unwrap()));
    }

    #[test]
    fn so_o_loopback_127_0_0_1_e_aceito_nao_o_bloco_127_inteiro() {
        assert!(validar_endereco("127.0.0.1:1").is_ok());
        assert!(validar_endereco("[::1]:1").is_ok());
        assert!(validar_endereco("127.1.2.3:1").is_err());
        assert!(validar_endereco("[::ffff:127.0.0.1]:1").is_err());
    }

    #[test]
    fn as_recusas_dizem_o_motivo_em_portugues() {
        for ruim in ["0.0.0.0:80", "[::]:80", "8.8.8.8:80", "x", "100.64.0.1"] {
            let erro = validar_endereco(ruim).unwrap_err();
            assert!(erro.starts_with("--http "), "{erro}");
            assert!(erro.contains("Tailscale"), "{erro}");
        }
        assert!(
            validar_endereco("0.0.0.0:80")
                .unwrap_err()
                .contains("todas as interfaces")
        );
    }

    #[test]
    fn dez_falhas_bloqueiam_um_ip_so_e_o_tempo_libera() {
        let limites = Limites::default();
        let mut t = Tentativas::default();
        let (a, b) = (ip("100.64.0.1"), ip("100.64.0.2"));
        let inicio = Instant::now();
        for _ in 0..9 {
            t.falhou(a, inicio, &limites);
        }
        assert_eq!(t.bloqueado(a, inicio), None, "9 falhas ainda não bloqueiam");
        t.falhou(a, inicio, &limites);
        assert_eq!(t.bloqueado(a, inicio), Some(Duration::from_secs(60)));
        assert_eq!(t.bloqueado(b, inicio), None, "outro IP não é afetado");
        assert_eq!(
            t.bloqueado(a, inicio + Duration::from_secs(59)),
            Some(Duration::from_secs(1))
        );
        assert_eq!(t.bloqueado(a, inicio + Duration::from_secs(60)), None);
        // Passado o bloqueio, a contagem recomeça: uma falha não bloqueia de novo.
        t.falhou(a, inicio + Duration::from_secs(61), &limites);
        assert_eq!(t.bloqueado(a, inicio + Duration::from_secs(61)), None);
    }

    #[test]
    fn um_acerto_zera_as_falhas() {
        let limites = Limites::default();
        let mut t = Tentativas::default();
        let (a, agora) = (ip("100.64.0.1"), Instant::now());
        for _ in 0..9 {
            t.falhou(a, agora, &limites);
        }
        t.acertou(a);
        for _ in 0..9 {
            t.falhou(a, agora, &limites);
        }
        assert_eq!(t.bloqueado(a, agora), None);
    }

    #[test]
    fn a_memoria_das_falhas_tem_teto() {
        let limites = Limites::default();
        let mut t = Tentativas::default();
        let agora = Instant::now();
        for i in 0..(MAX_IPS_NA_MEMORIA as u32 + 500) {
            t.falhou(IpAddr::V4(Ipv4Addr::from(0x6440_0000 + i)), agora, &limites);
        }
        assert!(t.por_ip.len() <= MAX_IPS_NA_MEMORIA);
    }

    #[test]
    fn a_consulta_e_decodificada_e_o_primeiro_valor_vale() {
        let p = parametros("q=caf%C3%A9+forte&limite=3&q=outro&vazio&x=").unwrap();
        assert_eq!(p["q"], "café forte");
        assert_eq!(p["limite"], "3");
        assert_eq!(p["vazio"], "");
        assert_eq!(p["x"], "");
        assert!(parametros("").unwrap().is_empty());
        assert!(parametros("q=%FF").is_err());
        assert!(parametros("q=a%00b").is_err());
    }

    #[test]
    fn caminho_que_sai_do_cofre_e_recusado_na_entrada() {
        for fora in [
            "../x",
            "a/../../x",
            "..\\x",
            "/etc/passwd",
            "\\\\srv\\x",
            "C:/x",
            "c:\\x",
            "a\0b",
        ] {
            assert!(nota_dentro_do_cofre(fora).is_err(), "{fora:?}");
        }
        for dentro in ["Inicio", "projetos/Projeto Alfa.md", "a..b.md", "..hidden"] {
            assert!(nota_dentro_do_cofre(dentro).is_ok(), "{dentro:?}");
        }
    }

    #[test]
    fn o_bearer_nao_liga_para_a_caixa_e_recusa_o_resto() {
        assert_eq!(bearer(b"Bearer abc").as_deref(), Some("abc"));
        assert_eq!(bearer(b"bearer   abc ").as_deref(), Some("abc"));
        assert_eq!(bearer(b"BEARER abc").as_deref(), Some("abc"));
        assert_eq!(bearer(b"Basic abc"), None);
        assert_eq!(bearer(b"Bearer"), None);
        assert_eq!(bearer(b"Bearer "), None);
        assert_eq!(bearer(b"abc"), None);
        assert_eq!(bearer(&[b'B', 0xff]), None);
        assert_eq!(
            bearer(format!("Bearer {}", "x".repeat(600)).as_bytes()),
            None
        );
    }
}
