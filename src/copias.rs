//! Cópia dos bancos ao mudar de versão, com volta.
//!
//! A atualização automática troca o programa, nunca os dados do usuário. Os bancos (`redb`) são o
//! único risco: uma versão nova pode gravar neles num formato que a anterior não lê. Por isso, na
//! primeira vez que um cofre abre depois de o **build** mudar, os bancos desse cofre são copiados
//! para fora do cofre, antes de qualquer abertura deles:
//!
//! - `<cofre>/.rustidian/historico.redb` (o histórico das notas);
//! - `sync.redb` da pasta de estado do cofre (o estado da sincronização).
//!
//! As notas `.md` nunca entram aqui: elas não mudam de formato.
//!
//! # Onde fica cada coisa (tudo fora do cofre, que pode estar no Google Drive)
//!
//! - O marcador do último build que abriu o cofre: `paths::state_file(cofre, "build", "txt")`.
//! - As cópias: `<estado>/rustidian/copias/<hash-do-cofre>/<AAAAMMDD-HHMMSS>_<build-anterior>/`.
//!   Ficam as 3 mais novas. Com `nota --estado <pasta>`, o marcador é `<pasta>/build.txt` e as
//!   cópias ficam em `<pasta>/copias/`.
//!
//! # Regras
//!
//! - **Primeira execução** (sem marcador): grava o marcador. Se já existirem bancos (um cofre de
//!   antes desta função), eles são copiados como `anterior-desconhecido`: foi o build anterior,
//!   que não deixava marcador, que os gravou.
//! - **Build igual**: nada. **`+local` para `+local`** (desenvolvimento): nada copiado, só o
//!   marcador acompanha, para não encher o disco a cada compilação.
//! - **Qualquer outra troca**: copia, e só depois da cópia dar certo grava o marcador.
//! - **A cópia nunca trava o programa.** Banco aberto por outro processo, disco cheio ou pasta sem
//!   permissão viram um aviso ([`Desfecho::Falhou`]) e o marcador fica como estava: a próxima
//!   abertura tenta de novo. A cópia só é feita com o arquivo fechado: o banco é travado
//!   (`flock`/`LockFileEx`, o mesmo do `redb`) enquanto se lê.
//! - **Volta**: [`listar`] mostra as cópias e [`restaurar`] devolve os arquivos, depois de guardar
//!   os atuais numa cópia `antes-de-restaurar`. Recusa se algum banco estiver aberto.
//!
//! Quem chama (o app, ao carregar o cofre, e o `nota`, antes do estado da sincronização) chama
//! **antes** de abrir qualquer banco.

use crate::{historico_fundo, paths};
use chrono::{DateTime, NaiveDateTime, Utc};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// O build deste binário: `<versão>+<12 primeiros do commit>` na CI, `<versão>+local` fora dela
/// (ver `build.rs`; `RUSTIDIAN_COMMIT` vale mais que `GITHUB_SHA`).
pub const BUILD: &str = env!("RUSTIDIAN_BUILD");

/// Quantas cópias ficam por cofre.
pub const MANTER: usize = 3;

const ARQ_HISTORICO: &str = "historico.redb";
const ARQ_SYNC: &str = "sync.redb";
const BANCOS: [&str; 2] = [ARQ_HISTORICO, ARQ_SYNC];
const ANTES_DE_RESTAURAR: &str = "antes-de-restaurar";
const SEM_MARCADOR: &str = "anterior-desconhecido";
const FORMATO_DATA: &str = "%Y%m%d-%H%M%S";

/// Onde estão os bancos de um cofre e onde ficam o marcador e as cópias.
#[derive(Clone, Debug)]
pub struct Locais {
    historico: PathBuf,
    sync: PathBuf,
    marcador: PathBuf,
    copias: PathBuf,
}

impl Locais {
    /// Com a pasta de estado do usuário dada (os testes passam uma temporária).
    pub fn na_base(base: &Path, cofre: &Path) -> Self {
        let marcador = paths::state_file_in(base, cofre, "build", "txt");
        let hash = marcador
            .file_stem()
            .map(ToOwned::to_owned)
            .unwrap_or_default();
        // As cópias guardadas com o nome antigo do cofre continuam aparecendo.
        let todas = paths::app_directory(base).join("copias");
        let mut copias = todas.join(hash);
        let antigas = todas.join(paths::chave_antiga(cofre));
        if !copias.exists() && antigas.is_dir() && fs::rename(&antigas, &copias).is_err() {
            copias = antigas;
        }
        Self {
            historico: historico_fundo::arquivo_do_cofre(cofre),
            sync: paths::state_file_in(base, cofre, "sync", "redb"),
            copias,
            marcador,
        }
    }

    /// Com a pasta de estado do `nota --estado <pasta>`: tudo do cofre mora nela.
    pub fn na_pasta_de_estado(cofre: &Path, estado: &Path) -> Self {
        Self {
            historico: historico_fundo::arquivo_do_cofre(cofre),
            sync: estado.join(ARQ_SYNC),
            marcador: estado.join("build.txt"),
            copias: estado.join("copias"),
        }
    }

    /// A pasta de estado do sistema (`None` se o sistema não tem uma).
    pub fn do_sistema(cofre: &Path) -> Option<Self> {
        Some(Self::na_base(&paths::state_base()?, cofre))
    }

    /// O que o `nota` usa: `--estado`/`NOTA_ESTADO` se houver, senão a pasta de estado do app.
    pub fn da_cli(cofre: &Path, estado: Option<&Path>) -> Option<Self> {
        match estado {
            Some(pasta) => Some(Self::na_pasta_de_estado(cofre, pasta)),
            None => Self::do_sistema(cofre),
        }
    }

    fn banco(&self, nome: &str) -> Option<&Path> {
        match nome {
            ARQ_HISTORICO => Some(&self.historico),
            ARQ_SYNC => Some(&self.sync),
            _ => None,
        }
    }
}

/// O que [`ao_abrir_o_cofre`] fez.
#[derive(Debug, PartialEq, Eq)]
pub enum Desfecho {
    /// O sistema não tem pasta de estado: nada a fazer.
    SemPastaDeEstado,
    /// Não havia marcador e não havia bancos: só gravou o marcador.
    PrimeiraVez,
    /// O build é o mesmo do marcador.
    Igual,
    /// Desenvolvimento (`+local` para `+local`): nada copiado, o marcador acompanhou.
    SoLocal,
    /// O build mudou, mas ainda não havia bancos para copiar.
    SemBancos,
    /// Copiou os bancos (nomes dos arquivos) para `pasta` e gravou o marcador.
    Copiou {
        pasta: PathBuf,
        arquivos: Vec<String>,
    },
    /// Não deu para copiar (ou gravar o marcador); o app segue e tenta de novo na próxima abertura.
    Falhou(String),
}

/// Chamada do app e da CLI: confere o build deste binário contra o marcador do cofre, copia se
/// preciso e fala no stderr se algo falhou. Nunca devolve erro: não pode atrapalhar a abertura.
pub fn conferir_ao_abrir(locais: Option<&Locais>) -> Desfecho {
    let Some(locais) = locais else {
        return Desfecho::SemPastaDeEstado;
    };
    let desfecho = ao_abrir_o_cofre(locais, BUILD, Utc::now());
    match &desfecho {
        Desfecho::Falhou(motivo) => {
            eprintln!("Rustidian: os bancos não foram copiados para a volta de versão: {motivo}");
        }
        Desfecho::Copiou { pasta, .. } => {
            eprintln!(
                "Rustidian: build novo ({BUILD}); os bancos foram copiados para {}",
                pasta.display()
            );
        }
        _ => {}
    }
    desfecho
}

/// O coração, sem nada global: `build` e `agora` entram de fora para os testes.
pub fn ao_abrir_o_cofre(locais: &Locais, build: &str, agora: DateTime<Utc>) -> Desfecho {
    let anterior = match fs::read_to_string(&locais.marcador) {
        Ok(texto) if !texto.trim().is_empty() => texto.trim().to_owned(),
        Ok(_) => return sem_marcador(locais, build, agora),
        Err(e) if e.kind() == ErrorKind::NotFound => return sem_marcador(locais, build, agora),
        Err(e) => {
            return Desfecho::Falhou(format!(
                "não li o marcador de build {}: {e}",
                locais.marcador.display()
            ));
        }
    };
    if anterior == build {
        return Desfecho::Igual;
    }
    if e_local(&anterior) && e_local(build) {
        return match gravar_marcador(locais, build) {
            Ok(()) => Desfecho::SoLocal,
            Err(e) => Desfecho::Falhou(e),
        };
    }
    copiar_e_marcar(locais, build, &anterior, agora)
}

fn sem_marcador(locais: &Locais, build: &str, agora: DateTime<Utc>) -> Desfecho {
    if tem_bancos(locais) {
        // Um cofre de antes desta função: quem gravou os bancos foi um build sem marcador.
        return copiar_e_marcar(locais, build, SEM_MARCADOR, agora);
    }
    match gravar_marcador(locais, build) {
        Ok(()) => Desfecho::PrimeiraVez,
        Err(e) => Desfecho::Falhou(e),
    }
}

fn copiar_e_marcar(locais: &Locais, build: &str, anterior: &str, agora: DateTime<Utc>) -> Desfecho {
    let existentes = bancos_existentes(locais);
    if existentes.is_empty() {
        return match gravar_marcador(locais, build) {
            Ok(()) => Desfecho::SemBancos,
            Err(e) => Desfecho::Falhou(e),
        };
    }
    let nome = format!("{}_{}", agora.format(FORMATO_DATA), sanear(anterior));
    let pasta = match copiar_para_pasta(&locais.copias, &nome, &existentes) {
        Ok(pasta) => pasta,
        Err(e) => return Desfecho::Falhou(e),
    };
    if let Err(e) = gravar_marcador(locais, build) {
        return Desfecho::Falhou(format!("a cópia foi feita, mas {e}"));
    }
    podar(&locais.copias, MANTER);
    Desfecho::Copiou {
        pasta,
        arquivos: existentes
            .iter()
            .map(|(nome, _)| (*nome).to_owned())
            .collect(),
    }
}

fn e_local(build: &str) -> bool {
    build.ends_with("+local")
}

/// O nome do build vira parte do nome da pasta: só letras, números, `.`, `+` e `-`.
fn sanear(build: &str) -> String {
    build
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn gravar_marcador(locais: &Locais, build: &str) -> Result<(), String> {
    let erro = |e: io::Error| {
        format!(
            "não gravei o marcador de build {}: {e}",
            locais.marcador.display()
        )
    };
    if let Some(pasta) = locais.marcador.parent() {
        fs::create_dir_all(pasta).map_err(erro)?;
    }
    let provisorio = locais.marcador.with_extension("txt.tmp");
    fs::write(&provisorio, format!("{build}\n")).map_err(erro)?;
    fs::rename(&provisorio, &locais.marcador).map_err(erro)
}

fn bancos_existentes(locais: &Locais) -> Vec<(&'static str, PathBuf)> {
    BANCOS
        .iter()
        .filter_map(|nome| {
            let caminho = locais.banco(nome)?;
            caminho.is_file().then(|| (*nome, caminho.to_owned()))
        })
        .collect()
}

fn tem_bancos(locais: &Locais) -> bool {
    !bancos_existentes(locais).is_empty()
}

/// Tenta travar `arquivo`; `Ok(false)` é "outro processo está com ele". Sistemas de arquivos que
/// não sabem travar (`Unsupported`) deixam passar: o `redb` também não travaria ali.
fn travar(arquivo: &File, exclusiva: bool) -> io::Result<bool> {
    let tentativa = if exclusiva {
        arquivo.try_lock()
    } else {
        arquivo.try_lock_shared()
    };
    match tentativa {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(e)) if e.kind() == ErrorKind::Unsupported => Ok(true),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

fn aberto_por_outro(nome: &str) -> String {
    format!("o banco {nome} está aberto por outro processo")
}

/// Copia o conteúdo de `origem` (do começo) para um arquivo novo em `destino`.
fn copiar_conteudo(origem: &mut File, destino: &Path) -> io::Result<()> {
    origem.seek(SeekFrom::Start(0))?;
    let mut saida = File::create(destino)?;
    io::copy(origem, &mut saida)?;
    saida.sync_all()
}

/// Copia um banco com ele travado (compartilhado): se o `redb` de outro processo está com o
/// arquivo, não copia.
fn copiar_fechado(nome: &str, origem: &Path, destino: &Path) -> Result<(), String> {
    let mut arquivo =
        File::open(origem).map_err(|e| format!("não abri {}: {e}", origem.display()))?;
    match travar(&arquivo, false) {
        Ok(true) => {}
        Ok(false) => return Err(aberto_por_outro(nome)),
        Err(e) => return Err(format!("não travei {}: {e}", origem.display())),
    }
    copiar_conteudo(&mut arquivo, destino)
        .map_err(|e| format!("não copiei {} para {}: {e}", nome, destino.display()))
}

/// Cria `<copias>/<nome>/` com os bancos, de forma atômica: copia numa pasta `.parcial` e só então
/// renomeia. Se qualquer arquivo falhar, a pasta parcial some e nada fica pela metade.
fn copiar_para_pasta(
    copias: &Path,
    nome: &str,
    bancos: &[(&'static str, PathBuf)],
) -> Result<PathBuf, String> {
    fs::create_dir_all(copias)
        .map_err(|e| format!("não criei a pasta das cópias {}: {e}", copias.display()))?;
    let mut final_ = copias.join(nome);
    let mut n = 1;
    while final_.exists() {
        n += 1;
        final_ = copias.join(format!("{nome}~{n}"));
    }
    let parcial = copias.join(format!(
        "{}.parcial",
        final_.file_name().unwrap_or_default().to_string_lossy()
    ));
    let _ = fs::remove_dir_all(&parcial);
    fs::create_dir(&parcial).map_err(|e| format!("não criei {}: {e}", parcial.display()))?;
    for (nome_do_banco, origem) in bancos {
        if let Err(e) = copiar_fechado(nome_do_banco, origem, &parcial.join(nome_do_banco)) {
            let _ = fs::remove_dir_all(&parcial);
            return Err(e);
        }
    }
    fs::rename(&parcial, &final_).map_err(|e| {
        let _ = fs::remove_dir_all(&parcial);
        format!("não finalizei a cópia {}: {e}", final_.display())
    })?;
    Ok(final_)
}

/// Uma cópia guardada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copia {
    /// O nome da pasta: o que se passa a `nota copias restaurar`.
    pub id: String,
    /// Quando foi feita, em UTC (`2026-12-02 14:30:15`).
    pub data: String,
    /// O build de onde os bancos vieram (ou `antes-de-restaurar`).
    pub build: String,
    /// Soma dos arquivos, em bytes.
    pub tamanho: u64,
    pub arquivos: Vec<String>,
    pub pasta: PathBuf,
}

/// As cópias do cofre, da mais nova para a mais antiga.
pub fn listar(locais: &Locais) -> Vec<Copia> {
    listar_em(&locais.copias)
}

fn listar_em(copias: &Path) -> Vec<Copia> {
    let Ok(entradas) = fs::read_dir(copias) else {
        return Vec::new();
    };
    let mut copias: Vec<Copia> = entradas
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            if id.ends_with(".parcial") {
                return None;
            }
            let (prefixo, build) = id.split_once('_').unwrap_or((&id, ""));
            let data = NaiveDateTime::parse_from_str(prefixo, FORMATO_DATA)
                .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
                .unwrap_or_else(|_| prefixo.to_owned());
            let mut tamanho = 0;
            let mut arquivos = Vec::new();
            for nome in BANCOS {
                if let Ok(meta) = fs::metadata(e.path().join(nome)) {
                    tamanho += meta.len();
                    arquivos.push(nome.to_owned());
                }
            }
            Some(Copia {
                data,
                build: build.to_owned(),
                tamanho,
                arquivos,
                pasta: e.path(),
                id,
            })
        })
        .collect();
    copias.sort_by(|a, b| b.id.cmp(&a.id));
    copias
}

/// Apaga as cópias além das `manter` mais novas. Falha ao apagar não é erro.
fn podar(copias: &Path, manter: usize) {
    for velha in listar_em(copias).into_iter().skip(manter) {
        let _ = fs::remove_dir_all(velha.pasta);
    }
}

/// O que [`restaurar`] fez.
#[derive(Debug, PartialEq, Eq)]
pub struct Restauracao {
    /// Os bancos devolvidos.
    pub restaurados: Vec<String>,
    /// Onde ficaram os bancos que estavam em uso (`None` se nenhum existia).
    pub guardados_em: Option<PathBuf>,
}

/// Acha uma cópia pelo id inteiro ou por um começo dele que só case com uma.
fn achar(locais: &Locais, id: &str) -> Result<Copia, String> {
    let todas = listar(locais);
    if let Some(exata) = todas.iter().find(|c| c.id == id) {
        return Ok(exata.clone());
    }
    let mut candidatas: Vec<&Copia> = todas.iter().filter(|c| c.id.starts_with(id)).collect();
    match (id.is_empty(), candidatas.len()) {
        (false, 1) => Ok(candidatas.remove(0).clone()),
        (false, 0) | (true, _) => Err(format!(
            "Não há cópia \"{id}\". Veja as cópias com: nota copias"
        )),
        (false, _) => Err(format!(
            "\"{id}\" casa com {} cópias; use o id inteiro (nota copias).",
            candidatas.len()
        )),
    }
}

/// Devolve os bancos de uma cópia. Antes, trava os bancos atuais (recusa se algum estiver aberto
/// por outro processo) e guarda os atuais numa cópia `antes-de-restaurar`, para a volta da volta.
pub fn restaurar(locais: &Locais, id: &str, agora: DateTime<Utc>) -> Result<Restauracao, String> {
    let copia = achar(locais, id)?;
    if copia.arquivos.is_empty() {
        return Err(format!("A cópia {} está vazia.", copia.id));
    }
    // 1. Trava o que existe hoje. Sem isso, nada muda.
    let mut atuais: Vec<(&'static str, PathBuf, File)> = Vec::new();
    let mut novos: Vec<(&'static str, PathBuf)> = Vec::new();
    for nome in BANCOS {
        if !copia.arquivos.iter().any(|a| a == nome) {
            continue;
        }
        let Some(destino) = locais.banco(nome) else {
            continue;
        };
        if destino.is_file() {
            let arquivo = OpenOptions::new()
                .read(true)
                .write(true)
                .open(destino)
                .map_err(|e| format!("Não abri {}: {e}", destino.display()))?;
            match travar(&arquivo, true) {
                Ok(true) => atuais.push((nome, destino.to_owned(), arquivo)),
                Ok(false) => {
                    return Err(format!(
                        "O banco {nome} está aberto por outro processo. Feche o Rustidian (e o serviço do nota) antes de restaurar."
                    ));
                }
                Err(e) => return Err(format!("Não travei {}: {e}", destino.display())),
            }
        } else {
            novos.push((nome, destino.to_owned()));
        }
    }
    // 2. Guarda os atuais.
    let guardados_em = if atuais.is_empty() {
        None
    } else {
        Some(guardar_atuais(locais, &mut atuais, agora)?)
    };
    // 3. Troca cada banco pelo da cópia (nunca meio banco), ainda travado por nós.
    let mut restaurados = Vec::new();
    for (nome, destino, arquivo) in &mut atuais {
        sobrescrever(arquivo, destino, &copia.pasta.join(*nome))
            .map_err(|e| format!("Não restaurei {}: {e}", destino.display()))?;
        restaurados.push((*nome).to_owned());
    }
    for (nome, destino) in novos {
        if let Some(pasta) = destino.parent() {
            fs::create_dir_all(pasta).map_err(|e| format!("Não criei {}: {e}", pasta.display()))?;
        }
        let temporario = temporario_de(&destino);
        fs::copy(copia.pasta.join(nome), &temporario)
            .and_then(|_| File::options().write(true).open(&temporario)?.sync_all())
            .and_then(|()| fs::rename(&temporario, &destino))
            .map_err(|e| {
                let _ = fs::remove_file(&temporario);
                format!("Não restaurei {}: {e}", destino.display())
            })?;
        restaurados.push(nome.to_owned());
    }
    Ok(Restauracao {
        restaurados,
        guardados_em,
    })
}

fn guardar_atuais(
    locais: &Locais,
    atuais: &mut [(&'static str, PathBuf, File)],
    agora: DateTime<Utc>,
) -> Result<PathBuf, String> {
    fs::create_dir_all(&locais.copias)
        .map_err(|e| format!("Não criei {}: {e}", locais.copias.display()))?;
    let nome = format!("{}_{ANTES_DE_RESTAURAR}", agora.format(FORMATO_DATA));
    let mut final_ = locais.copias.join(&nome);
    let mut n = 1;
    while final_.exists() {
        n += 1;
        final_ = locais.copias.join(format!("{nome}~{n}"));
    }
    let parcial = locais.copias.join(format!(
        "{}.parcial",
        final_.file_name().unwrap_or_default().to_string_lossy()
    ));
    let _ = fs::remove_dir_all(&parcial);
    fs::create_dir(&parcial).map_err(|e| format!("Não criei {}: {e}", parcial.display()))?;
    for (nome_do_banco, _, arquivo) in atuais.iter_mut() {
        if let Err(e) = copiar_conteudo(arquivo, &parcial.join(*nome_do_banco)) {
            let _ = fs::remove_dir_all(&parcial);
            return Err(format!(
                "Não guardei o banco {nome_do_banco} antes de restaurar (nada foi mudado): {e}"
            ));
        }
    }
    fs::rename(&parcial, &final_).map_err(|e| {
        let _ = fs::remove_dir_all(&parcial);
        format!("Não finalizei a cópia de segurança (nada foi mudado): {e}")
    })?;
    Ok(final_)
}

/// O temporário da restauração, ao lado do banco (mesma pasta: a troca é um `rename`).
fn temporario_de(destino: &Path) -> PathBuf {
    let mut nome = destino.file_name().unwrap_or_default().to_os_string();
    nome.push(".restaurando");
    destino.with_file_name(nome)
}

/// Troca `destino` (já travado por nós em `atual`) por uma cópia de `origem`: escreve num
/// temporário ao lado, leva ao disco e só então renomeia por cima. Uma falha no meio deixa o
/// banco como estava. Ao voltar, `atual` é o arquivo novo, também travado.
fn sobrescrever(atual: &mut File, destino: &Path, origem: &Path) -> io::Result<()> {
    sobrescrever_com(atual, destino, origem, cfg!(windows), |de, para| {
        fs::rename(de, para)
    })
}

/// `sobrescrever` com a troca de nome dada por quem chama (os testes a fazem falhar).
fn sobrescrever_com(
    atual: &mut File,
    destino: &Path,
    origem: &Path,
    windows: bool,
    mut trocar: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let mut fonte = File::open(origem)?;
    let temporario = temporario_de(destino);
    let resultado = (|| -> io::Result<()> {
        let mut novo = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temporario)?;
        if !travar(&novo, true)? {
            return Err(io::Error::new(
                ErrorKind::WouldBlock,
                "há outra restauração em andamento",
            ));
        }
        io::copy(&mut fonte, &mut novo)?;
        novo.set_permissions(atual.metadata()?.permissions())?;
        novo.sync_all()?;
        let velho = std::mem::replace(atual, novo);
        match trocar(&temporario, destino) {
            Ok(()) => Ok(()),
            // Um Windows que não troca um arquivo aberto: solta o velho só agora e repete.
            Err(e) if windows && e.kind() == ErrorKind::PermissionDenied => {
                drop(velho);
                trocar(&temporario, destino).inspect_err(|_| retravar(atual, destino))
            }
            // Nada mudou: o banco que segue travado é o original.
            Err(e) => {
                *atual = velho;
                Err(e)
            }
        }
    })();
    if resultado.is_err() {
        let _ = fs::remove_file(&temporario);
    }
    #[cfg(unix)]
    if resultado.is_ok()
        && let Some(pasta) = destino.parent()
    {
        let _ = File::open(pasta).and_then(|d| d.sync_all());
    }
    resultado
}

/// Depois de a troca falhar com o banco original já solto: reabre e trava de novo.
fn retravar(atual: &mut File, destino: &Path) {
    if let Ok(original) = OpenOptions::new().read(true).write(true).open(destino)
        && travar(&original, true).is_ok_and(|travado| travado)
    {
        *atual = original;
    }
}

/// "1,2 MB", "340 KB", "12 B".
pub fn tamanho_legivel(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.0} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / (KB * KB)).replace('.', ",")
    } else {
        format!("{:.2} GB", b / (KB * KB * KB)).replace('.', ",")
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use chrono::TimeZone;

    struct Cenario {
        _pasta: tempfile::TempDir,
        base: PathBuf,
        cofre: PathBuf,
        locais: Locais,
    }

    fn cenario() -> Cenario {
        let pasta = tempfile::tempdir().unwrap();
        let base = pasta.path().join("estado");
        let cofre = pasta.path().join("cofre");
        fs::create_dir_all(cofre.join(".rustidian")).unwrap();
        let locais = Locais::na_base(&base, &cofre);
        Cenario {
            _pasta: pasta,
            base,
            cofre,
            locais,
        }
    }

    fn dia(n: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, n, 10, 30, 15).unwrap()
    }

    impl Cenario {
        fn escrever_bancos(&self, historico: &str, sync: Option<&str>) {
            fs::write(&self.locais.historico, historico).unwrap();
            if let Some(sync) = sync {
                fs::create_dir_all(self.locais.sync.parent().unwrap()).unwrap();
                fs::write(&self.locais.sync, sync).unwrap();
            }
        }

        fn marcador(&self) -> Option<String> {
            fs::read_to_string(&self.locais.marcador)
                .ok()
                .map(|t| t.trim().to_owned())
        }
    }

    #[test]
    fn o_build_deste_binario_traz_versao_e_commit_ou_local() {
        let (versao, sufixo) = BUILD.split_once('+').expect("versão+sufixo");
        assert_eq!(versao, env!("CARGO_PKG_VERSION"));
        assert!(
            sufixo == "local"
                || (sufixo.len() == 12 && sufixo.bytes().all(|b| b.is_ascii_hexdigit())),
            "{BUILD}"
        );
    }

    #[test]
    fn primeira_vez_sem_bancos_so_grava_o_marcador() {
        let c = cenario();
        assert_eq!(
            ao_abrir_o_cofre(&c.locais, "0.1.6+aaaaaaaaaaaa", dia(1)),
            Desfecho::PrimeiraVez
        );
        assert_eq!(c.marcador().as_deref(), Some("0.1.6+aaaaaaaaaaaa"));
        assert!(listar(&c.locais).is_empty());
        assert!(!c.locais.copias.exists(), "nada criado além do marcador");
    }

    #[test]
    fn primeira_vez_com_bancos_de_um_build_sem_marcador_copia_como_desconhecido() {
        let c = cenario();
        c.escrever_bancos("historico antigo", Some("sync antigo"));
        let Desfecho::Copiou { pasta, arquivos } =
            ao_abrir_o_cofre(&c.locais, "0.1.6+aaaaaaaaaaaa", dia(1))
        else {
            panic!("devia copiar");
        };
        assert_eq!(arquivos, ["historico.redb", "sync.redb"]);
        assert!(
            pasta
                .file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with("_anterior-desconhecido")
        );
        assert_eq!(c.marcador().as_deref(), Some("0.1.6+aaaaaaaaaaaa"));
    }

    #[test]
    fn mesmo_build_nao_copia() {
        let c = cenario();
        c.escrever_bancos("h", Some("s"));
        ao_abrir_o_cofre(&c.locais, "0.1.6+aaaaaaaaaaaa", dia(1));
        let antes = listar(&c.locais).len();
        assert_eq!(
            ao_abrir_o_cofre(&c.locais, "0.1.6+aaaaaaaaaaaa", dia(2)),
            Desfecho::Igual
        );
        assert_eq!(listar(&c.locais).len(), antes);
    }

    #[test]
    fn local_para_local_nao_copia_mas_o_marcador_acompanha() {
        let c = cenario();
        c.escrever_bancos("h", None);
        // Sem marcador e com banco, a primeira vez copia; parte-se de um marcador já gravado.
        gravar_marcador(&c.locais, "0.1.6+local").unwrap();
        assert_eq!(
            ao_abrir_o_cofre(&c.locais, "0.1.7+local", dia(1)),
            Desfecho::SoLocal
        );
        assert!(listar(&c.locais).is_empty());
        assert_eq!(c.marcador().as_deref(), Some("0.1.7+local"));
    }

    #[test]
    fn troca_de_build_copia_os_dois_bancos_e_so_depois_grava_o_marcador() {
        let c = cenario();
        c.escrever_bancos("historico do build A", Some("sync do build A"));
        gravar_marcador(&c.locais, "0.1.6+aaaaaaaaaaaa").unwrap();
        let Desfecho::Copiou { pasta, arquivos } =
            ao_abrir_o_cofre(&c.locais, "0.1.7+bbbbbbbbbbbb", dia(2))
        else {
            panic!("devia copiar");
        };
        assert_eq!(arquivos, ["historico.redb", "sync.redb"]);
        assert_eq!(
            pasta.file_name().unwrap().to_string_lossy(),
            "20261202-103015_0.1.6+aaaaaaaaaaaa"
        );
        assert_eq!(
            fs::read_to_string(pasta.join("historico.redb")).unwrap(),
            "historico do build A"
        );
        assert_eq!(
            fs::read_to_string(pasta.join("sync.redb")).unwrap(),
            "sync do build A"
        );
        assert_eq!(c.marcador().as_deref(), Some("0.1.7+bbbbbbbbbbbb"));
        // Fica fora do cofre.
        assert!(!pasta.starts_with(&c.cofre));
        // Sem sync.redb (cofre que nunca sincronizou): copia só o histórico.
        let c2 = cenario();
        c2.escrever_bancos("so historico", None);
        gravar_marcador(&c2.locais, "0.1.6+aaaaaaaaaaaa").unwrap();
        let Desfecho::Copiou { arquivos, .. } =
            ao_abrir_o_cofre(&c2.locais, "0.1.7+bbbbbbbbbbbb", dia(2))
        else {
            panic!("devia copiar");
        };
        assert_eq!(arquivos, ["historico.redb"]);
    }

    #[test]
    fn troca_de_build_sem_bancos_so_atualiza_o_marcador() {
        let c = cenario();
        gravar_marcador(&c.locais, "0.1.6+aaaaaaaaaaaa").unwrap();
        assert_eq!(
            ao_abrir_o_cofre(&c.locais, "0.1.7+bbbbbbbbbbbb", dia(2)),
            Desfecho::SemBancos
        );
        assert_eq!(c.marcador().as_deref(), Some("0.1.7+bbbbbbbbbbbb"));
    }

    #[test]
    fn de_local_para_ci_e_de_ci_para_local_copiam() {
        let c = cenario();
        c.escrever_bancos("h", None);
        gravar_marcador(&c.locais, "0.1.6+local").unwrap();
        assert!(matches!(
            ao_abrir_o_cofre(&c.locais, "0.1.7+bbbbbbbbbbbb", dia(2)),
            Desfecho::Copiou { .. }
        ));
        assert!(matches!(
            ao_abrir_o_cofre(&c.locais, "0.1.7+local", dia(3)),
            Desfecho::Copiou { .. }
        ));
    }

    #[test]
    fn ficam_so_as_tres_copias_mais_novas() {
        let c = cenario();
        c.escrever_bancos("h", None);
        gravar_marcador(&c.locais, "0.1.0+000000000000").unwrap();
        for n in 1..=5u32 {
            let build = format!("0.1.{n}+{n:012}");
            assert!(matches!(
                ao_abrir_o_cofre(&c.locais, &build, dia(n)),
                Desfecho::Copiou { .. }
            ));
        }
        let copias = listar(&c.locais);
        assert_eq!(copias.len(), MANTER);
        // As de 5, 4 e 3 de dezembro (vieram dos builds 4, 3 e 2).
        let datas: Vec<&str> = copias.iter().map(|c| &c.data[..10]).collect();
        assert_eq!(datas, ["2026-12-05", "2026-12-04", "2026-12-03"]);
        assert_eq!(copias[0].build, "0.1.4+000000000004");
    }

    #[test]
    fn banco_aberto_por_outro_processo_nao_copia_nem_grava_o_marcador_e_tenta_de_novo() {
        let c = cenario();
        // Um banco de verdade, aberto (o redb trava o arquivo).
        let aberto = redb::Database::create(&c.locais.historico).unwrap();
        gravar_marcador(&c.locais, "0.1.6+aaaaaaaaaaaa").unwrap();
        let Desfecho::Falhou(motivo) = ao_abrir_o_cofre(&c.locais, "0.1.7+bbbbbbbbbbbb", dia(2))
        else {
            panic!("devia falhar com o banco aberto");
        };
        assert!(motivo.contains("aberto por outro processo"), "{motivo}");
        assert_eq!(c.marcador().as_deref(), Some("0.1.6+aaaaaaaaaaaa"));
        assert!(listar(&c.locais).is_empty(), "nada pela metade");
        // Fechado, a próxima abertura copia.
        drop(aberto);
        assert!(matches!(
            ao_abrir_o_cofre(&c.locais, "0.1.7+bbbbbbbbbbbb", dia(3)),
            Desfecho::Copiou { .. }
        ));
        assert_eq!(c.marcador().as_deref(), Some("0.1.7+bbbbbbbbbbbb"));
        // A cópia é um banco que abre.
        let copia = &listar(&c.locais)[0];
        redb::Database::open(copia.pasta.join("historico.redb")).unwrap();
    }

    #[test]
    fn falha_de_disco_nao_grava_o_marcador() {
        let c = cenario();
        c.escrever_bancos("h", None);
        gravar_marcador(&c.locais, "0.1.6+aaaaaaaaaaaa").unwrap();
        // A pasta das cópias não pode ser criada: já existe um ARQUIVO no lugar dela.
        fs::create_dir_all(c.locais.copias.parent().unwrap()).unwrap();
        fs::write(&c.locais.copias, "sou um arquivo").unwrap();
        assert!(matches!(
            ao_abrir_o_cofre(&c.locais, "0.1.7+bbbbbbbbbbbb", dia(2)),
            Desfecho::Falhou(_)
        ));
        assert_eq!(c.marcador().as_deref(), Some("0.1.6+aaaaaaaaaaaa"));
    }

    #[test]
    fn restaurar_devolve_os_arquivos_e_guarda_os_atuais() {
        let c = cenario();
        c.escrever_bancos("historico A", Some("sync A"));
        gravar_marcador(&c.locais, "0.1.6+aaaaaaaaaaaa").unwrap();
        ao_abrir_o_cofre(&c.locais, "0.1.7+bbbbbbbbbbbb", dia(2));
        // O build B mexeu nos bancos.
        c.escrever_bancos("historico B (formato novo)", Some("sync B"));
        let id = listar(&c.locais)[0].id.clone();
        let r = restaurar(&c.locais, &id, dia(3)).unwrap();
        assert_eq!(r.restaurados, ["historico.redb", "sync.redb"]);
        assert_eq!(
            fs::read_to_string(&c.locais.historico).unwrap(),
            "historico A"
        );
        assert_eq!(fs::read_to_string(&c.locais.sync).unwrap(), "sync A");
        let guardados = r.guardados_em.expect("guardou os atuais");
        assert!(
            guardados
                .file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with("_antes-de-restaurar")
        );
        assert_eq!(
            fs::read_to_string(guardados.join("historico.redb")).unwrap(),
            "historico B (formato novo)"
        );
        assert_eq!(
            fs::read_to_string(guardados.join("sync.redb")).unwrap(),
            "sync B"
        );
        // Aparece na lista, e dá para voltar da volta.
        assert!(
            listar(&c.locais)
                .iter()
                .any(|c| c.build == "antes-de-restaurar")
        );
        let de_volta = restaurar(&c.locais, "20261203", dia(4)).unwrap();
        assert_eq!(de_volta.restaurados.len(), 2);
        assert_eq!(
            fs::read_to_string(&c.locais.historico).unwrap(),
            "historico B (formato novo)"
        );
    }

    #[test]
    fn restaurar_cria_o_banco_que_nao_existe_mais() {
        let c = cenario();
        c.escrever_bancos("historico A", None);
        gravar_marcador(&c.locais, "0.1.6+aaaaaaaaaaaa").unwrap();
        ao_abrir_o_cofre(&c.locais, "0.1.7+bbbbbbbbbbbb", dia(2));
        fs::remove_file(&c.locais.historico).unwrap();
        let id = listar(&c.locais)[0].id.clone();
        let r = restaurar(&c.locais, &id, dia(3)).unwrap();
        assert_eq!(r.restaurados, ["historico.redb"]);
        assert!(r.guardados_em.is_none());
        assert_eq!(
            fs::read_to_string(&c.locais.historico).unwrap(),
            "historico A"
        );
    }

    #[test]
    fn restaurar_recusa_com_o_banco_aberto_e_nao_muda_nada() {
        let c = cenario();
        // Um banco de verdade vira a cópia...
        drop(redb::Database::create(&c.locais.historico).unwrap());
        gravar_marcador(&c.locais, "0.1.6+aaaaaaaaaaaa").unwrap();
        ao_abrir_o_cofre(&c.locais, "0.1.7+bbbbbbbbbbbb", dia(2));
        let id = listar(&c.locais)[0].id.clone();
        // ...e outro processo está com o atual aberto.
        let aberto = redb::Database::open(&c.locais.historico).unwrap();
        let antes = fs::metadata(&c.locais.historico).unwrap().len();
        let erro = restaurar(&c.locais, &id, dia(3)).unwrap_err();
        assert!(erro.contains("aberto por outro processo"), "{erro}");
        assert!(erro.contains("Feche o Rustidian"), "{erro}");
        assert_eq!(listar(&c.locais).len(), 1, "nenhuma cópia de segurança");
        assert_eq!(fs::metadata(&c.locais.historico).unwrap().len(), antes);
        drop(aberto);
    }

    #[test]
    fn restaurar_acha_por_comeco_do_id_e_recusa_o_que_nao_existe_ou_e_ambiguo() {
        let c = cenario();
        c.escrever_bancos("h", None);
        gravar_marcador(&c.locais, "0.1.0+000000000000").unwrap();
        ao_abrir_o_cofre(&c.locais, "0.1.1+000000000001", dia(2));
        ao_abrir_o_cofre(&c.locais, "0.1.2+000000000002", dia(3));
        assert!(restaurar(&c.locais, "20261202", dia(9)).is_ok());
        let erro = restaurar(&c.locais, "20261", dia(9)).unwrap_err();
        assert!(erro.contains("casa com"), "{erro}");
        let erro = restaurar(&c.locais, "2099", dia(9)).unwrap_err();
        assert!(erro.contains("Não há cópia"), "{erro}");
        let erro = restaurar(&c.locais, "", dia(9)).unwrap_err();
        assert!(erro.contains("Não há cópia"), "{erro}");
    }

    #[test]
    fn com_estado_dado_tudo_mora_na_pasta_dele() {
        let pasta = tempfile::tempdir().unwrap();
        let cofre = pasta.path().join("cofre");
        fs::create_dir_all(cofre.join(".rustidian")).unwrap();
        let estado = pasta.path().join("estado");
        fs::create_dir_all(&estado).unwrap();
        fs::write(estado.join("sync.redb"), "sync").unwrap();
        let locais = Locais::na_pasta_de_estado(&cofre, &estado);
        assert!(matches!(
            ao_abrir_o_cofre(&locais, "0.1.6+aaaaaaaaaaaa", dia(1)),
            Desfecho::Copiou { .. }
        ));
        assert_eq!(
            fs::read_to_string(estado.join("build.txt")).unwrap().trim(),
            "0.1.6+aaaaaaaaaaaa"
        );
        assert_eq!(listar(&locais).len(), 1);
        assert!(listar(&locais)[0].pasta.starts_with(estado.join("copias")));
    }

    #[test]
    fn o_caminho_do_sync_e_o_mesmo_que_a_sincronizacao_usa() {
        let Some(base) = paths::state_base() else {
            return;
        };
        let cofre = Path::new("cofre-qualquer-para-o-teste");
        let locais = Locais::na_base(&base, cofre);
        let do_sync = crate::sync::config::SyncFiles::for_vault(cofre).unwrap();
        assert_eq!(locais.sync, do_sync.database);
        assert_eq!(
            locais.historico,
            historico_fundo::arquivo_do_cofre(cofre),
            "o histórico mora no cofre"
        );
    }

    #[test]
    fn restaurar_que_falha_no_meio_nao_estraga_o_banco() {
        let pasta = tempfile::tempdir().unwrap();
        let banco = pasta.path().join("sync.redb");
        fs::write(&banco, "banco atual").unwrap();
        let mut atual = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&banco)
            .unwrap();
        // Uma pasta como origem: no Linux abre, e a leitura falha no meio da restauração.
        assert!(sobrescrever(&mut atual, &banco, pasta.path()).is_err());
        drop(atual);
        assert_eq!(fs::read_to_string(&banco).unwrap(), "banco atual");
        assert_eq!(fs::read_dir(pasta.path()).unwrap().count(), 1);
    }

    #[test]
    fn restaurar_troca_o_arquivo_inteiro_e_segue_travado() {
        let pasta = tempfile::tempdir().unwrap();
        let banco = pasta.path().join("sync.redb");
        let copia = pasta.path().join("copia.redb");
        fs::write(&banco, "atual, bem mais comprido que a cópia").unwrap();
        fs::write(&copia, "cópia").unwrap();
        let mut atual = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&banco)
            .unwrap();
        assert!(travar(&atual, true).unwrap());
        sobrescrever(&mut atual, &banco, &copia).unwrap();
        let outro = File::open(&banco).unwrap();
        assert!(!travar(&outro, true).unwrap(), "o banco novo ficou solto");
        drop((outro, atual));
        assert_eq!(fs::read_to_string(&banco).unwrap(), "cópia");
        assert!(!temporario_de(&banco).exists());
    }

    /// A5: a troca que falha (nos dois caminhos) deixa o banco original como estava e travado.
    #[test]
    fn troca_que_falha_deixa_o_banco_original_travado() {
        for (windows, tentativas) in [(false, 1), (true, 2)] {
            let pasta = tempfile::tempdir().unwrap();
            let banco = pasta.path().join("sync.redb");
            let copia = pasta.path().join("copia.redb");
            fs::write(&banco, "atual").unwrap();
            fs::write(&copia, "cópia").unwrap();
            let mut atual = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&banco)
                .unwrap();
            assert!(travar(&atual, true).unwrap());
            let mut chamadas = 0;
            let resultado = sobrescrever_com(&mut atual, &banco, &copia, windows, |_, _| {
                chamadas += 1;
                Err(io::Error::from(ErrorKind::PermissionDenied))
            });
            assert!(resultado.is_err());
            assert_eq!(chamadas, tentativas);
            let outro = File::open(&banco).unwrap();
            assert!(!travar(&outro, true).unwrap(), "windows={windows}: solto");
            drop((outro, atual));
            assert_eq!(fs::read_to_string(&banco).unwrap(), "atual");
            assert!(!temporario_de(&banco).exists());
        }
    }

    #[test]
    fn a_copia_guardada_acompanha_o_cofre_quando_o_nome_muda() {
        let pasta = tempfile::tempdir().unwrap();
        let cofre = Path::new("cofres/notas");
        let copias = paths::app_directory(pasta.path()).join("copias");
        let antiga = copias
            .join(paths::chave_antiga(cofre))
            .join("20261201-000000_x");
        fs::create_dir_all(&antiga).unwrap();
        fs::write(antiga.join(ARQ_SYNC), "guardado").unwrap();
        let locais = Locais::na_base(pasta.path(), cofre);
        assert_eq!(
            fs::read_to_string(locais.copias.join("20261201-000000_x").join(ARQ_SYNC)).unwrap(),
            "guardado"
        );
    }

    #[test]
    fn tamanhos_legiveis() {
        assert_eq!(tamanho_legivel(12), "12 B");
        assert_eq!(tamanho_legivel(340 * 1024), "340 KB");
        assert_eq!(tamanho_legivel(1_300_000), "1,2 MB");
    }

    #[test]
    fn a_base_dada_nao_toca_a_pasta_do_usuario() {
        // Só confere que `na_base` usa a base injetada para tudo.
        let c = cenario();
        for caminho in [&c.locais.sync, &c.locais.marcador, &c.locais.copias] {
            assert!(caminho.starts_with(&c.base), "{}", caminho.display());
        }
    }
}
