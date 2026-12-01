//! A escrita no cofre (H4 do plano headless): `criar`, `editar` e `acrescentar`. Uma só camada,
//! usada pelo MCP (`mcp.rs`, pelo HTTP e pelo stdio) e pela CLI (`nota criar|editar|acrescentar`),
//! para as duas pontas terem exatamente as mesmas regras e nunca perderem o texto de ninguém.
//!
//! # Regras comuns
//! - **Só notas `.md`.** Um caminho sem extensão ganha `.md`; qualquer outra extensão é recusada.
//! - **Dentro do cofre.** Recusa `..`, caminho absoluto (`/x`, `\x`, `C:` e UNC `\\servidor\...`),
//!   NUL e caracteres que o Obsidian não aceita em nome (`: * ? " < > |`). Recusa também pasta
//!   ou arquivo oculto (nome com ponto: `.obsidian`, `.trash`, `.git`), pasta vinculada
//!   (symlink) e nomes que o Windows reescreveria (terminados em ponto ou espaço). As pastas
//!   intermediárias são criadas dentro do cofre, uma a uma, sem seguir symlink.
//! - **Limite de 1 MB por texto** ([`MAIOR_TEXTO`]) e uma nota que passaria de
//!   [`MAX_NOTE_BYTES`] (o teto do índice) também é recusada. Pelo MCP o pedido inteiro ainda
//!   tem o teto de 64 KB do transporte (`http.rs`, `mcp.rs`); o 1 MB vale para a CLI e aqui.
//! - **Fim de linha.** `editar` e `acrescentar` mantêm o CRLF ou o LF do arquivo (o que domina
//!   nele): um texto só com LF entra como CRLF numa nota CRLF, e vice-versa. Texto que já mistura
//!   os dois é gravado como veio. Nada além disso é normalizado, nem o BOM nem o resto.
//!
//! # Versão e conflito
//! A **versão** de uma nota é o SHA-256, em hexadecimal minúsculo, dos BYTES do arquivo
//! ([`versao_de`]); `ler` a devolve. `editar` só grava se a versão pedida for a de agora; se não
//! for, devolve [`ErroEscrita::Conflito`] com a versão atual e NÃO grava. Quem chamou lê de novo,
//! refaz a edição sobre o texto novo e manda com a versão nova. `acrescentar` não pede versão
//! (acrescentar ao fim não apaga nada do que outra ponta escreveu) e `criar` não sobrescreve.
//!
//! # Gravação atômica
//! O texto vai para um arquivo temporário NA MESMA pasta, com nome `.nota-XXXXXX.tmp` (o ponto
//! no começo e o `.tmp` fazem o vigia do serviço e a sync o ignorarem: `vault::is_watch_noise`),
//! é levado ao disco (`sync_all`) e só então trocado pelo destino com `rename` (`criar` usa o
//! rename que recusa sobrescrever, então dois `criar` ao mesmo tempo nunca se atropelam). O
//! destino nunca fica pela metade. Nada sobra no caminho de falha: o temporário é apagado ao
//! ser largado. Só um `kill -9` NO MEIO da gravação deixaria um `.nota-*.tmp` escondido.
//!
//! # A corrida que sobra
//! Dentro do processo, toda gravação toma o `sync::gate` global, o mesmo que o ciclo da sync e o
//! app usam: o `nota servico` (que serve o MCP por HTTP) nunca troca o arquivo ao mesmo tempo que
//! o ciclo o confere e o substitui. Entre PROCESSOS (o `nota criar` da CLI com o serviço rodando,
//! o Obsidian, um Syncthing), o que se faz é conferir a versão, escrever o temporário, CONFERIR DE
//! NOVO e só então dar o `rename`: a janela é a de um `read` + um `rename`, microssegundos.
//! Se outro processo gravar justo nessa janela, o texto dele é o que a troca substitui: sem
//! lock entre processos não dá para fechar essa porta. O que sobra de proteção é a sync:
//! o texto que a outra ponta tinha já subiu (ou sobe no próximo ciclo) e, quando duas pontas
//! mudam o mesmo arquivo, o motor cria a cópia `nome (conflito <aparelho> <data>).md` com o
//! lado local (`nota-sync`, `motor.rs`, `Acao::GravarConflito`; o app mostra as cópias).

use std::borrow::Cow;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use super::{Comando, Opcoes, Saida, uso_errado};
use crate::vault::MAX_NOTE_BYTES;

/// O maior texto de uma gravação: 1 MB.
pub const MAIOR_TEXTO: usize = 1024 * 1024;

const MAIOR_COMPONENTE: usize = 255;
const MAIOR_CAMINHO: usize = 1024;
/// Quantas vezes `acrescentar` recomeça se o arquivo mudar entre a leitura e o `rename`.
const TENTATIVAS: usize = 4;

/// Por que uma escrita não aconteceu. Em todos os casos NADA foi gravado.
#[derive(Debug, PartialEq, Eq)]
pub enum ErroEscrita {
    /// O pedido é inválido: caminho, extensão, tamanho, texto (CLI: código 2).
    Recusa(String),
    /// O estado do cofre não deixa: a nota já existe, não existe, o disco falhou (CLI: código 1).
    Falha(String),
    /// `editar` com uma versão que já não é a do arquivo (CLI: código 3).
    Conflito { versao_atual: String },
}

impl ErroEscrita {
    fn recusa(mensagem: impl Into<String>) -> Self {
        Self::Recusa(mensagem.into())
    }

    fn falha(mensagem: impl Into<String>) -> Self {
        Self::Falha(mensagem.into())
    }

    /// A frase, em português, para o stderr e para o modelo.
    pub fn mensagem(&self) -> String {
        match self {
            Self::Recusa(mensagem) | Self::Falha(mensagem) => mensagem.clone(),
            Self::Conflito { versao_atual } => format!(
                "Conflito: a nota mudou depois da leitura (versão atual {versao_atual}). Nada foi gravado. Leia a nota de novo com ler, refaça a edição sobre o texto novo e envie com a versão nova."
            ),
        }
    }

    /// O conflito como objeto JSON (`conflito`, `versao_atual`, `mensagem`); `None` nos outros.
    pub fn conflito_json(&self) -> Option<Value> {
        match self {
            Self::Conflito { versao_atual } => Some(json!({
                "conflito": true,
                "versao_atual": versao_atual,
                "mensagem": self.mensagem(),
            })),
            _ => None,
        }
    }
}

/// O que foi gravado.
#[derive(Debug, PartialEq, Eq)]
pub struct Gravada {
    /// O caminho da nota dentro do cofre, com `/` e com o `.md`.
    pub caminho: String,
    /// A versão (SHA-256) do conteúdo que ficou no arquivo.
    pub versao: String,
    /// `true` se o arquivo não existia.
    pub criada: bool,
    /// O tamanho do arquivo, em bytes.
    pub bytes: usize,
}

impl Gravada {
    pub fn json(&self) -> Value {
        json!({
            "caminho": self.caminho,
            "versao": self.versao,
            "criada": self.criada,
            "bytes": self.bytes,
        })
    }
}

/// A versão de um conteúdo: SHA-256 em hexadecimal minúsculo.
pub fn versao_de(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// As três operações
// ---------------------------------------------------------------------------------------------

/// Cria a nota `caminho` com `texto`; falha se o arquivo já existir.
pub fn criar(cofre: &Path, caminho: &str, texto: &str) -> Result<Gravada, ErroEscrita> {
    checar_texto(texto)?;
    let partes = partes_do_caminho(caminho)?;
    let _portao = crate::sync::gate::global().hold();
    let alvo = alvo_no_cofre(cofre, &partes, true)?;
    criar_sem_sobrescrever(&alvo, texto.as_bytes())?.ok_or_else(|| {
        ErroEscrita::falha(format!(
            "A nota {} já existe. Para mudar o que está nela use editar (com a versao de ler) ou acrescentar.",
            alvo.relativo
        ))
    })
}

/// Troca o texto inteiro da nota, só se `versao` for a versão do arquivo agora.
pub fn editar(
    cofre: &Path,
    caminho: &str,
    texto: &str,
    versao: &str,
) -> Result<Gravada, ErroEscrita> {
    checar_texto(texto)?;
    let partes = partes_do_caminho(caminho)?;
    let _portao = crate::sync::gate::global().hold();
    let alvo = alvo_no_cofre(cofre, &partes, false)?;
    let atual = ler_existente(&alvo)?.ok_or_else(|| {
        ErroEscrita::falha(format!(
            "A nota {} não existe: para criar uma nota use criar.",
            alvo.relativo
        ))
    })?;
    let versao_atual = versao_de(&atual.bytes);
    if !versao.trim().eq_ignore_ascii_case(&versao_atual) {
        return Err(ErroEscrita::Conflito { versao_atual });
    }
    let novo = ajustar_fim_de_linha(texto, estilo_de(&atual.bytes)).into_owned();
    if novo.as_bytes() == atual.bytes.as_slice() {
        // Nada a mudar: não mexe no arquivo (nem acorda a sync à toa).
        return Ok(gravada(&alvo, &atual.bytes, false));
    }
    checar_tamanho_final(novo.len())?;
    trocar(&alvo, novo.as_bytes(), &atual)?;
    Ok(gravada(&alvo, novo.as_bytes(), false))
}

/// Acrescenta `texto` ao fim da nota, criando-a se não existir. Garante uma quebra de linha entre
/// o que havia e o texto novo; não pede versão.
pub fn acrescentar(cofre: &Path, caminho: &str, texto: &str) -> Result<Gravada, ErroEscrita> {
    checar_texto(texto)?;
    let partes = partes_do_caminho(caminho)?;
    for _ in 0..TENTATIVAS {
        let _portao = crate::sync::gate::global().hold();
        let alvo = alvo_no_cofre(cofre, &partes, true)?;
        let Some(atual) = ler_existente(&alvo)? else {
            // Não existe: cria sem sobrescrever; se alguém criou no meio, recomeça como acréscimo.
            match criar_sem_sobrescrever(&alvo, texto.as_bytes())? {
                Some(gravada) => return Ok(gravada),
                None => continue,
            }
        };
        if texto.is_empty() {
            return Ok(gravada(&alvo, &atual.bytes, false));
        }
        let estilo = estilo_de(&atual.bytes);
        let mut novo = atual.bytes.clone();
        if !novo.is_empty() && !novo.ends_with(b"\n") {
            novo.extend_from_slice(match estilo {
                Some(Estilo::Crlf) => b"\r\n",
                _ => b"\n",
            });
        }
        novo.extend_from_slice(ajustar_fim_de_linha(texto, estilo).as_bytes());
        checar_tamanho_final(novo.len())?;
        match trocar(&alvo, &novo, &atual) {
            Ok(()) => return Ok(gravada(&alvo, &novo, false)),
            // Mudou entre a leitura e o rename: recomeça sobre o que está lá agora.
            Err(ErroEscrita::Conflito { .. }) => {}
            Err(outro) => return Err(outro),
        }
    }
    Err(ErroEscrita::falha(
        "A nota não parou de mudar durante a gravação. Nada foi gravado: tente de novo.",
    ))
}

// ---------------------------------------------------------------------------------------------
// Caminho
// ---------------------------------------------------------------------------------------------

/// Os componentes do caminho já limpos, o último com `.md`.
fn partes_do_caminho(pedido: &str) -> Result<Vec<String>, ErroEscrita> {
    let fora = || {
        ErroEscrita::recusa(
            "O caminho precisa ficar dentro do cofre (sem .. nem caminho absoluto, e fora das pastas ocultas como .obsidian).",
        )
    };
    let pedido = pedido.trim();
    if pedido.is_empty() {
        return Err(ErroEscrita::recusa("Faltou o caminho da nota."));
    }
    if pedido.len() > MAIOR_CAMINHO || pedido.chars().any(char::is_control) {
        return Err(ErroEscrita::recusa(
            "O caminho é longo demais ou tem caracteres de controle.",
        ));
    }
    let unificado = pedido.replace('\\', "/");
    // `/x`, `\x`, `\\servidor\pasta` (UNC) e `C:...`.
    if unificado.starts_with('/') || unificado.as_bytes().get(1) == Some(&b':') {
        return Err(fora());
    }
    if unificado.ends_with('/') {
        return Err(ErroEscrita::recusa(
            "O caminho precisa terminar no nome da nota, não numa pasta.",
        ));
    }
    let mut partes: Vec<String> = Vec::new();
    for parte in unificado.split('/') {
        match parte {
            "" | "." => {}
            ".." => return Err(fora()),
            _ => {
                if parte.starts_with('.') {
                    return Err(fora());
                }
                if parte.chars().any(|c| ":*?\"<>|".contains(c)) {
                    return Err(ErroEscrita::recusa(
                        "O nome não pode ter : * ? \" < > | (o Obsidian também recusa).",
                    ));
                }
                if parte.ends_with(['.', ' ']) || parte.len() > MAIOR_COMPONENTE {
                    return Err(ErroEscrita::recusa(
                        "O nome não pode terminar em ponto ou espaço nem passar de 255 bytes.",
                    ));
                }
                partes.push(parte.to_owned());
            }
        }
    }
    let Some(nome) = partes.last_mut() else {
        return Err(ErroEscrita::recusa("Faltou o caminho da nota."));
    };
    match Path::new(nome.as_str()).extension() {
        None => nome.push_str(".md"),
        Some(extensao) if extensao.eq_ignore_ascii_case("md") => {}
        Some(_) => {
            return Err(ErroEscrita::recusa(
                "Só dá para escrever notas .md. (Um nome com ponto, como \"Versão 1.2\", precisa terminar em .md.)",
            ));
        }
    }
    Ok(partes)
}

struct Alvo {
    /// O caminho no cofre, com `/` (o que volta ao chamador).
    relativo: String,
    pasta: PathBuf,
    absoluto: PathBuf,
}

/// Acha a pasta da nota dentro do cofre, sem seguir symlink, criando as pastas que faltam se
/// `criar_pastas`. Sem `criar_pastas` e com uma pasta faltando, a nota simplesmente não existe.
fn alvo_no_cofre(cofre: &Path, partes: &[String], criar_pastas: bool) -> Result<Alvo, ErroEscrita> {
    if !cofre.is_dir() {
        return Err(ErroEscrita::falha(format!(
            "O cofre \"{}\" não é uma pasta que existe.",
            cofre.display()
        )));
    }
    let (nome, pastas) = partes
        .split_last()
        .ok_or_else(|| ErroEscrita::recusa("Faltou o caminho da nota."))?;
    let mut pasta = cofre.to_path_buf();
    for parte in pastas {
        pasta.push(parte);
        match fs::symlink_metadata(&pasta) {
            Ok(metadados) if metadados.file_type().is_symlink() => {
                return Err(ErroEscrita::recusa(
                    "Pastas vinculadas (symlink) não podem receber notas.",
                ));
            }
            Ok(metadados) if !metadados.is_dir() => {
                return Err(ErroEscrita::recusa(
                    "Um nome do caminho é um arquivo, não uma pasta.",
                ));
            }
            Ok(_) => {}
            Err(erro) if erro.kind() == io::ErrorKind::NotFound && criar_pastas => {
                match fs::create_dir(&pasta) {
                    Ok(()) => {}
                    // Outro processo criou agora: serve, se for uma pasta.
                    Err(erro) if erro.kind() == io::ErrorKind::AlreadyExists && pasta.is_dir() => {}
                    Err(erro) => {
                        return Err(ErroEscrita::falha(format!(
                            "Não foi possível criar a pasta: {erro}"
                        )));
                    }
                }
            }
            Err(erro) if erro.kind() == io::ErrorKind::NotFound => {
                return Err(ErroEscrita::falha(format!(
                    "A nota {} não existe: para criar uma nota use criar.",
                    partes.join("/")
                )));
            }
            Err(erro) => {
                return Err(ErroEscrita::falha(format!(
                    "Não foi possível acessar a pasta: {erro}"
                )));
            }
        }
    }
    Ok(Alvo {
        relativo: partes.join("/"),
        absoluto: pasta.join(nome),
        pasta,
    })
}

// ---------------------------------------------------------------------------------------------
// Texto e fim de linha
// ---------------------------------------------------------------------------------------------

fn checar_texto(texto: &str) -> Result<(), ErroEscrita> {
    if texto.len() > MAIOR_TEXTO {
        return Err(ErroEscrita::recusa(format!(
            "O texto passa de 1 MB ({} bytes): divida em partes menores (acrescentar aceita várias).",
            texto.len()
        )));
    }
    if texto.contains('\0') {
        return Err(ErroEscrita::recusa(
            "O texto tem um caractere nulo (NUL): notas são só texto.",
        ));
    }
    Ok(())
}

fn checar_tamanho_final(bytes: usize) -> Result<(), ErroEscrita> {
    if bytes as u64 > MAX_NOTE_BYTES {
        return Err(ErroEscrita::recusa(format!(
            "A nota passaria de {} MB e sairia do índice. Nada foi gravado.",
            MAX_NOTE_BYTES / (1024 * 1024)
        )));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Estilo {
    Lf,
    Crlf,
}

/// Quantos `\r\n` e quantos `\n` soltos há.
fn contar_quebras(bytes: &[u8]) -> (usize, usize) {
    let (mut crlf, mut lf) = (0, 0);
    for (posicao, byte) in bytes.iter().enumerate() {
        if *byte == b'\n' {
            if posicao > 0 && bytes[posicao - 1] == b'\r' {
                crlf += 1;
            } else {
                lf += 1;
            }
        }
    }
    (crlf, lf)
}

/// O fim de linha que domina no arquivo; sem quebras (ou empatado), nenhum.
fn estilo_de(bytes: &[u8]) -> Option<Estilo> {
    let (crlf, lf) = contar_quebras(bytes);
    match crlf.cmp(&lf) {
        std::cmp::Ordering::Greater => Some(Estilo::Crlf),
        std::cmp::Ordering::Less => Some(Estilo::Lf),
        std::cmp::Ordering::Equal => None,
    }
}

/// Põe o texto novo no fim de linha do arquivo, se o texto for de um só tipo e o outro. Um texto
/// que mistura os dois, ou um arquivo sem estilo, fica como veio.
fn ajustar_fim_de_linha(texto: &str, estilo: Option<Estilo>) -> Cow<'_, str> {
    let (crlf, lf) = contar_quebras(texto.as_bytes());
    match estilo {
        Some(Estilo::Crlf) if crlf == 0 && lf > 0 => Cow::Owned(texto.replace('\n', "\r\n")),
        Some(Estilo::Lf) if lf == 0 && crlf > 0 => Cow::Owned(texto.replace("\r\n", "\n")),
        _ => Cow::Borrowed(texto),
    }
}

// ---------------------------------------------------------------------------------------------
// Disco
// ---------------------------------------------------------------------------------------------

struct Existente {
    bytes: Vec<u8>,
    permissoes: fs::Permissions,
}

/// Os bytes do arquivo, ou `None` se não existe. Recusa symlink, pasta e arquivo binário.
fn ler_existente(alvo: &Alvo) -> Result<Option<Existente>, ErroEscrita> {
    match fs::symlink_metadata(&alvo.absoluto) {
        Ok(metadados) if metadados.file_type().is_symlink() => Err(ErroEscrita::recusa(
            "Arquivos vinculados (symlink) não podem ser editados.",
        )),
        Ok(metadados) if !metadados.is_file() => Err(ErroEscrita::recusa(format!(
            "{} não é um arquivo.",
            alvo.relativo
        ))),
        Ok(metadados) => {
            if metadados.len() > MAX_NOTE_BYTES {
                return Err(ErroEscrita::recusa(format!(
                    "A nota {} passa de {} MB: o índice não a abre, e aqui ela não é editada.",
                    alvo.relativo,
                    MAX_NOTE_BYTES / (1024 * 1024)
                )));
            }
            let bytes = fs::read(&alvo.absoluto)
                .map_err(|e| ErroEscrita::falha(format!("Não foi possível ler a nota: {e}")))?;
            if bytes.contains(&0) {
                return Err(ErroEscrita::recusa(
                    "Este arquivo tem dados binários e não pode ser editado como texto.",
                ));
            }
            Ok(Some(Existente {
                bytes,
                permissoes: metadados.permissions(),
            }))
        }
        Err(erro) if erro.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(erro) => Err(ErroEscrita::falha(format!(
            "Não foi possível acessar a nota: {erro}"
        ))),
    }
}

/// O arquivo temporário na pasta da nota, já escrito e levado ao disco.
fn preparar(
    pasta: &Path,
    bytes: &[u8],
    permissoes: Option<&fs::Permissions>,
) -> Result<NamedTempFile, ErroEscrita> {
    let erro = |e: io::Error| ErroEscrita::falha(format!("Não foi possível gravar a nota: {e}"));
    let mut temporario = tempfile::Builder::new()
        .prefix(".nota-")
        .suffix(".tmp")
        .tempfile_in(pasta)
        .map_err(erro)?;
    temporario.write_all(bytes).map_err(erro)?;
    if let Some(permissoes) = permissoes {
        temporario
            .as_file()
            .set_permissions(permissoes.clone())
            .map_err(erro)?;
    }
    temporario.as_file().sync_all().map_err(erro)?;
    Ok(temporario)
}

/// Cria o arquivo só se ele não existir (o rename recusa sobrescrever). `None` se já existia.
fn criar_sem_sobrescrever(alvo: &Alvo, bytes: &[u8]) -> Result<Option<Gravada>, ErroEscrita> {
    // Um symlink (até quebrado) no lugar também conta como "já existe".
    if fs::symlink_metadata(&alvo.absoluto).is_ok() {
        return Ok(None);
    }
    let temporario = preparar(&alvo.pasta, bytes, None)?;
    match temporario.persist_noclobber(&alvo.absoluto) {
        Ok(_) => Ok(Some(gravada(alvo, bytes, true))),
        Err(erro) if erro.error.kind() == io::ErrorKind::AlreadyExists => Ok(None),
        Err(erro) => Err(ErroEscrita::falha(format!(
            "Não foi possível criar a nota: {}",
            erro.error
        ))),
    }
}

/// Troca o conteúdo do arquivo por `novo`, se ele ainda for o `lido`. É a janela da corrida do
/// cabeçalho do módulo: o arquivo é conferido de novo DEPOIS de escrito o temporário e logo antes
/// do rename. Mudou: `Conflito` com a versão de agora, sem gravar.
fn trocar(alvo: &Alvo, novo: &[u8], lido: &Existente) -> Result<(), ErroEscrita> {
    let temporario = preparar(&alvo.pasta, novo, Some(&lido.permissoes))?;
    match fs::read(&alvo.absoluto) {
        Ok(agora) if agora == lido.bytes => {}
        Ok(agora) => {
            return Err(ErroEscrita::Conflito {
                versao_atual: versao_de(&agora),
            });
        }
        Err(erro) => {
            return Err(ErroEscrita::falha(format!(
                "A nota sumiu ou não pode ser lida durante a gravação: {erro}"
            )));
        }
    }
    temporario.persist(&alvo.absoluto).map_err(|erro| {
        ErroEscrita::falha(format!(
            "Não foi possível gravar a nota (nada foi perdido: o arquivo continua como estava): {}",
            erro.error
        ))
    })?;
    Ok(())
}

fn gravada(alvo: &Alvo, bytes: &[u8], criada: bool) -> Gravada {
    Gravada {
        caminho: alvo.relativo.clone(),
        versao: versao_de(bytes),
        criada,
        bytes: bytes.len(),
    }
}

// ---------------------------------------------------------------------------------------------
// CLI: `nota criar|editar|acrescentar`
// ---------------------------------------------------------------------------------------------

/// Roda um dos três comandos sobre o cofre. `caminho` é o texto livre da linha de comando; o
/// texto novo vem de `--texto` ou do stdin. Códigos: 0 gravou; 1 já existe, não existe ou falha
/// do disco; 2 uso errado (caminho, extensão, tamanho); 3 conflito do `editar`.
pub(super) fn executar_cli(
    comando: Comando,
    caminho: &str,
    opcoes: &Opcoes,
    cofre: &Path,
    ler_stdin: &dyn Fn() -> Result<Vec<u8>, String>,
) -> Saida {
    if !cofre.is_dir() {
        return uso_errado(&format!(
            "O cofre \"{}\" não é uma pasta que existe.",
            cofre.display()
        ));
    }
    let texto = match &opcoes.texto_novo {
        Some(texto) => texto.clone(),
        None => {
            let bytes = match ler_stdin() {
                Ok(bytes) => bytes,
                Err(mensagem) => return uso_errado(&mensagem),
            };
            if bytes.len() > MAIOR_TEXTO {
                return uso_errado(&format!(
                    "O texto passa de 1 MB ({} bytes ou mais): divida em partes menores.",
                    bytes.len()
                ));
            }
            match String::from_utf8(bytes) {
                Ok(texto) => texto,
                Err(_) => return uso_errado("O texto do stdin não é UTF-8 válido."),
            }
        }
    };
    let resultado = match comando {
        Comando::Criar => criar(cofre, caminho, &texto),
        Comando::Acrescentar => acrescentar(cofre, caminho, &texto),
        _ => editar(
            cofre,
            caminho,
            &texto,
            opcoes.versao.as_deref().unwrap_or_default(),
        ),
    };
    match resultado {
        Ok(gravada) => {
            let stdout = if opcoes.json {
                format!("{}\n", gravada.json())
            } else {
                let verbo = match (comando, gravada.criada) {
                    (_, true) => "Criada",
                    (Comando::Acrescentar, false) => "Acrescentada",
                    _ => "Gravada",
                };
                format!("{verbo}: {}\nversao: {}\n", gravada.caminho, gravada.versao)
            };
            Saida {
                codigo: 0,
                stdout,
                stderr: String::new(),
            }
        }
        Err(erro @ ErroEscrita::Conflito { .. }) => Saida {
            codigo: 3,
            stdout: match (opcoes.json, erro.conflito_json()) {
                (true, Some(json)) => format!("{json}\n"),
                _ => String::new(),
            },
            stderr: format!("nota: {}\n", erro.mensagem()),
        },
        Err(ErroEscrita::Recusa(mensagem)) => uso_errado(&mensagem),
        Err(ErroEscrita::Falha(mensagem)) => Saida {
            codigo: 1,
            stdout: String::new(),
            stderr: format!("nota: {mensagem}\n"),
        },
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cofre() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn lido(cofre: &Path, relativo: &str) -> Vec<u8> {
        fs::read(cofre.join(relativo)).unwrap()
    }

    #[test]
    fn a_versao_e_o_sha256_em_hexadecimal_minusculo() {
        assert_eq!(
            versao_de(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn o_caminho_ganha_md_e_perde_o_que_nao_e_nome() {
        let partes = |texto: &str| partes_do_caminho(texto).unwrap();
        assert_eq!(partes("Nota"), ["Nota.md"]);
        assert_eq!(partes("a/b\\c.MD"), ["a", "b", "c.MD"]);
        assert_eq!(partes(" ./a//b/Nota "), ["a", "b", "Nota.md"]);
        assert_eq!(partes("Café com leite"), ["Café com leite.md"]);
        for ruim in [
            "",
            " ",
            "../a",
            "a/../b",
            "..",
            "/a",
            "\\a",
            "C:/a",
            "c:a",
            "\\\\s\\p\\a",
            ".obsidian/a",
            "a/.trash/b",
            ".git",
            "a/",
            "x.txt",
            "a.md.txt",
            "Versão 1.2",
            "a:b",
            "a|b",
            "a?b",
            "a*b",
            "a<b",
            "a\"b",
            "nome.",
            "a\0b",
            "a\nb",
        ] {
            assert!(partes_do_caminho(ruim).is_err(), "{ruim:?}");
        }
    }

    #[test]
    fn o_fim_de_linha_acompanha_o_arquivo_e_o_texto_misto_fica_como_veio() {
        let estilo = |texto: &str| estilo_de(texto.as_bytes());
        assert_eq!(estilo("a\r\nb\r\n"), Some(Estilo::Crlf));
        assert_eq!(estilo("a\nb\n"), Some(Estilo::Lf));
        assert_eq!(estilo("a\r\nb\nc\n"), Some(Estilo::Lf));
        assert_eq!(estilo("a\r\nb\n"), None);
        assert_eq!(estilo("sem quebra"), None);
        let ajustar = |texto: &str, estilo| ajustar_fim_de_linha(texto, estilo).into_owned();
        assert_eq!(ajustar("a\nb", Some(Estilo::Crlf)), "a\r\nb");
        assert_eq!(ajustar("a\r\nb", Some(Estilo::Crlf)), "a\r\nb");
        assert_eq!(ajustar("a\r\nb", Some(Estilo::Lf)), "a\nb");
        assert_eq!(ajustar("a\r\nb\nc", Some(Estilo::Crlf)), "a\r\nb\nc");
        assert_eq!(ajustar("a\nb", None), "a\nb");
        assert_eq!(ajustar("a\r\nb", None), "a\r\nb");
    }

    #[test]
    fn criar_nao_sobrescreve_e_nao_deixa_temporario() {
        let pasta = cofre();
        let feito = criar(pasta.path(), "a/b/Nota", "oi").unwrap();
        assert_eq!(feito.caminho, "a/b/Nota.md");
        assert!(feito.criada);
        assert_eq!(lido(pasta.path(), "a/b/Nota.md"), b"oi");
        let erro = criar(pasta.path(), "a/b/Nota.md", "outro").unwrap_err();
        assert!(
            matches!(&erro, ErroEscrita::Falha(m) if m.contains("já existe")),
            "{erro:?}"
        );
        assert_eq!(lido(pasta.path(), "a/b/Nota.md"), b"oi");
        let nomes: Vec<_> = fs::read_dir(pasta.path().join("a/b")).unwrap().collect();
        assert_eq!(nomes.len(), 1, "só a nota, sem temporário");
    }

    #[test]
    fn editar_confere_a_versao_antes_e_de_novo_antes_do_rename() {
        let pasta = cofre();
        fs::write(pasta.path().join("N.md"), "um").unwrap();
        let v1 = versao_de(b"um");
        assert_eq!(
            editar(pasta.path(), "N", "dois", "0000"),
            Err(ErroEscrita::Conflito {
                versao_atual: v1.clone()
            })
        );
        assert_eq!(lido(pasta.path(), "N.md"), b"um");
        // A versão em maiúsculas e com espaços também vale.
        let feito = editar(
            pasta.path(),
            "N",
            "dois",
            &format!(" {} ", v1.to_uppercase()),
        )
        .unwrap();
        assert_eq!(feito.versao, versao_de(b"dois"));
        assert!(!feito.criada);
        // Igual ao que já está: nada é regravado.
        let antes = fs::metadata(pasta.path().join("N.md"))
            .unwrap()
            .modified()
            .unwrap();
        editar(pasta.path(), "N", "dois", &feito.versao).unwrap();
        assert_eq!(
            fs::metadata(pasta.path().join("N.md"))
                .unwrap()
                .modified()
                .unwrap(),
            antes
        );
        // `trocar` sozinha: o arquivo mudou depois da leitura, então não grava.
        let alvo = alvo_no_cofre(pasta.path(), &["N.md".into()], false).unwrap();
        let lido_antes = ler_existente(&alvo).unwrap().unwrap();
        fs::write(pasta.path().join("N.md"), "de outra ponta").unwrap();
        let erro = trocar(&alvo, b"perdido", &lido_antes).unwrap_err();
        assert_eq!(
            erro,
            ErroEscrita::Conflito {
                versao_atual: versao_de(b"de outra ponta")
            }
        );
        assert_eq!(lido(pasta.path(), "N.md"), b"de outra ponta");
        let escondidos = fs::read_dir(pasta.path()).unwrap().count();
        assert_eq!(escondidos, 1, "o temporário foi apagado");
    }

    #[test]
    fn editar_nota_que_nao_existe_nem_cria_pasta() {
        let pasta = cofre();
        let erro = editar(pasta.path(), "nova/Nota", "x", &versao_de(b"")).unwrap_err();
        assert!(
            matches!(&erro, ErroEscrita::Falha(m) if m.contains("não existe")),
            "{erro:?}"
        );
        assert!(!pasta.path().join("nova").exists());
    }

    #[test]
    fn acrescentar_poe_a_quebra_entre_o_velho_e_o_novo() {
        let pasta = cofre();
        assert!(acrescentar(pasta.path(), "D/Dia", "- um").unwrap().criada);
        acrescentar(pasta.path(), "D/Dia", "- dois\n").unwrap();
        acrescentar(pasta.path(), "D/Dia", "- três").unwrap();
        assert_eq!(
            lido(pasta.path(), "D/Dia.md"),
            "- um\n- dois\n- três".as_bytes()
        );
        fs::write(pasta.path().join("W.md"), "a\r\nb").unwrap();
        acrescentar(pasta.path(), "W", "c\nd").unwrap();
        assert_eq!(lido(pasta.path(), "W.md"), b"a\r\nb\r\nc\r\nd");
        // Texto vazio não muda nada, nem para criar uma quebra.
        acrescentar(pasta.path(), "W", "").unwrap();
        assert_eq!(lido(pasta.path(), "W.md"), b"a\r\nb\r\nc\r\nd");
        // Arquivo vazio: sem quebra a mais.
        fs::write(pasta.path().join("V.md"), "").unwrap();
        acrescentar(pasta.path(), "V", "x").unwrap();
        assert_eq!(lido(pasta.path(), "V.md"), b"x");
    }

    #[test]
    fn o_limite_de_1_mb_e_exato_e_o_nul_e_recusado() {
        let pasta = cofre();
        let cabe = "a".repeat(MAIOR_TEXTO);
        assert!(criar(pasta.path(), "Cabe", &cabe).is_ok());
        let demais = "a".repeat(MAIOR_TEXTO + 1);
        for erro in [
            criar(pasta.path(), "Demais", &demais).unwrap_err(),
            acrescentar(pasta.path(), "Cabe", &demais).unwrap_err(),
            editar(pasta.path(), "Cabe", &demais, "x").unwrap_err(),
        ] {
            assert!(
                matches!(&erro, ErroEscrita::Recusa(m) if m.contains("1 MB")),
                "{erro:?}"
            );
        }
        assert!(!pasta.path().join("Demais.md").exists());
        assert!(criar(pasta.path(), "Nul", "a\0b").is_err());
    }

    #[test]
    fn arquivo_binario_e_pasta_no_lugar_da_nota_sao_recusados() {
        let pasta = cofre();
        fs::write(pasta.path().join("Bin.md"), b"a\0b").unwrap();
        fs::create_dir(pasta.path().join("Dir.md")).unwrap();
        fs::write(pasta.path().join("Arq"), "x").unwrap();
        assert!(matches!(
            acrescentar(pasta.path(), "Bin", "x"),
            Err(ErroEscrita::Recusa(_))
        ));
        assert!(matches!(
            editar(pasta.path(), "Bin", "x", "v"),
            Err(ErroEscrita::Recusa(_))
        ));
        assert!(matches!(
            acrescentar(pasta.path(), "Dir", "x"),
            Err(ErroEscrita::Recusa(_))
        ));
        // Um arquivo no lugar de uma pasta do caminho.
        assert!(matches!(
            criar(pasta.path(), "Arq/Nota", "x"),
            Err(ErroEscrita::Recusa(_))
        ));
        assert_eq!(lido(pasta.path(), "Bin.md"), b"a\0b");
    }

    #[cfg(unix)]
    #[test]
    fn symlink_nao_e_seguido() {
        let pasta = cofre();
        let fora = cofre();
        std::os::unix::fs::symlink(fora.path(), pasta.path().join("Ponte")).unwrap();
        std::os::unix::fs::symlink(fora.path().join("alvo.md"), pasta.path().join("L.md")).unwrap();
        assert!(matches!(
            criar(pasta.path(), "Ponte/Nota", "x"),
            Err(ErroEscrita::Recusa(_))
        ));
        assert!(matches!(
            acrescentar(pasta.path(), "Ponte/Nota", "x"),
            Err(ErroEscrita::Recusa(_))
        ));
        // Nem um link quebrado no lugar da nota vira escrita fora do cofre.
        assert!(criar(pasta.path(), "L", "x").is_err());
        assert!(acrescentar(pasta.path(), "L", "x").is_err());
        assert_eq!(fs::read_dir(fora.path()).unwrap().count(), 0);
    }
}
