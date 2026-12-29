//! Tudo que toca o disco do cofre: varredura, escrita atômica, lixeira e a checagem de
//! caminho. Nenhuma função daqui decide o que sincronizar.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::caminhos::{PREFIXO_TEMP, caminho_valido, eh_ignorado, eh_temporario_do_app};
use crate::motor::Hash;

/// Um arquivo achado na varredura.
#[derive(Debug, Clone)]
pub struct ArquivoLocal {
    /// Caminho normalizado (NFC, `/`): o que vai para o id e para o protocolo.
    pub caminho: String,
    /// Caminho como está no disco (pode ser NFD num Linux/macOS), com `/`.
    pub real: String,
    pub hash: Hash,
}

/// Resultado da varredura.
#[derive(Debug, Default)]
pub struct Varredura {
    pub arquivos: Vec<ArquivoLocal>,
    /// O que ficou de fora e por quê (sem conteúdo de nota).
    pub recusados: Vec<String>,
    /// Caminhos que existem (ou existiam há um instante) e não foram lidos: recusados, ilegíveis,
    /// atalhos, sumidos no meio da varredura. Uma pasta vale por tudo dentro dela. **Não é
    /// exclusão**: quem sincroniza não pode mandar lápide deles.
    pub retidos: Vec<String>,
}

impl Varredura {
    /// `true` se o caminho (normalizado) está retido, ele mesmo ou por uma pasta acima.
    pub fn retem(&self, caminho: &str) -> bool {
        self.retidos.iter().any(|r| {
            caminho
                .strip_prefix(r.as_str())
                .is_some_and(|resto| resto.is_empty() || resto.starts_with('/'))
        })
    }

    fn reter(&mut self, real: &str) {
        if let Ok(caminho) = nota_cripto::normalizar(real) {
            self.retidos.push(caminho);
        }
    }

    /// Uma entrada que não deu para ler. Some no meio da varredura é normal (gravação atômica,
    /// renomeação): fica retida em silêncio e o próximo ciclo decide. O resto é avisado.
    fn falhou(&mut self, real: &str, erro: &io::Error) {
        self.reter(real);
        if erro.kind() != io::ErrorKind::NotFound {
            self.recusados
                .push(format!("não consegui ler {real}: {}", erro.kind()));
        }
    }
}

pub fn hash_de(bytes: &[u8]) -> Hash {
    *blake3::hash(bytes).as_bytes()
}

/// Temporário do sincronizador mais velho que isto é resto de uma queda.
const IDADE_TEMP_ORFAO: Duration = Duration::from_secs(10 * 60);

/// Varre o cofre. Não segue symlink, não entra em `.trash/`, `.rustidian/`, `.git/` nem nas
/// pastas temporárias do app, e ignora `.obsidian/workspace*` e temporários. Nunca falha por
/// causa de um arquivo ou subpasta ruim: ele vai para `retidos` (e `recusados`). Só a raiz
/// ilegível é erro.
pub fn varrer(cofre: &Path) -> io::Result<Varredura> {
    varrer_com(cofre, &mut |_| {})
}

/// Quanto a data de um arquivo precisa ter ficado para trás para o hash dele valer na varredura
/// seguinte: duas gravações no mesmo tique do relógio do disco (2 s no FAT) têm a mesma data.
const FOLGA_DO_RELOGIO: Duration = Duration::from_secs(3);
/// A primeira varredura e, depois, uma a cada tantas lê tudo de novo, qualquer que seja o
/// tamanho e a data.
pub const CONFERIR_A_CADA: u32 = 10;

/// O que identifica o conteúdo de um arquivo sem lê-lo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Assinatura {
    tamanho: u64,
    modificado: SystemTime,
    /// Unix: dispositivo, inode e hora da última mudança no inode (que nenhum programa volta
    /// atrás). Windows: hora de criação.
    extra: (u64, u64, i64, i64),
}

impl Assinatura {
    fn de(m: &fs::Metadata) -> Option<Self> {
        Some(Self {
            tamanho: m.len(),
            modificado: m.modified().ok()?,
            extra: extra(m),
        })
    }
}

#[cfg(unix)]
fn extra(m: &fs::Metadata) -> (u64, u64, i64, i64) {
    use std::os::unix::fs::MetadataExt;
    (m.dev(), m.ino(), m.ctime(), m.ctime_nsec())
}

#[cfg(windows)]
fn extra(m: &fs::Metadata) -> (u64, u64, i64, i64) {
    use std::os::windows::fs::MetadataExt;
    (m.creation_time(), 0, 0, 0)
}

#[cfg(not(any(unix, windows)))]
fn extra(_: &fs::Metadata) -> (u64, u64, i64, i64) {
    (0, 0, 0, 0)
}

/// O hash que cada arquivo tinha na última varredura, para não relê-lo enquanto nada nele mudar.
/// Só na memória. Um hash velho aqui nunca custa um texto: todo efeito relê o arquivo antes de
/// trocar ou mover.
#[derive(Debug, Default)]
pub struct Lembrados {
    /// Caminho como no disco → (assinatura, hash).
    arquivos: HashMap<String, (Assinatura, Hash)>,
    varreduras: u32,
    lidos: usize,
}

impl Lembrados {
    /// A próxima varredura lê tudo.
    pub fn esquecer(&mut self) {
        self.arquivos.clear();
        self.varreduras = 0;
    }

    /// Quantos arquivos a última varredura leu (contador de custo).
    pub fn lidos(&self) -> usize {
        self.lidos
    }

    /// O arquivo foi lido fora da varredura e tem `bytes`: se não é o lembrado, esquece.
    pub fn conferir(&mut self, real: &str, bytes: &[u8]) {
        if self
            .arquivos
            .get(real)
            .is_some_and(|(_, hash)| *hash != hash_de(bytes))
        {
            self.arquivos.remove(real);
        }
    }
}

/// `varrer` sem reler o que não mudou (tamanho, data e identidade) desde a última varredura que
/// usou os mesmos `lembrados`.
pub fn varrer_com_memoria(cofre: &Path, lembrados: &mut Lembrados) -> io::Result<Varredura> {
    let conferir_tudo = lembrados.varreduras.is_multiple_of(CONFERIR_A_CADA);
    lembrados.varreduras = lembrados.varreduras.wrapping_add(1);
    let mut passada = Passada {
        antigos: std::mem::take(&mut lembrados.arquivos),
        novos: HashMap::new(),
        conferir_tudo,
        lembrar: true,
        agora: SystemTime::now(),
        lidos: 0,
    };
    let v = varrer_passada(cofre, &mut passada, &mut |_| {});
    lembrados.lidos = passada.lidos;
    lembrados.arquivos = passada.novos;
    v
}

/// O estado de uma varredura sobre o que já se sabia.
struct Passada {
    antigos: HashMap<String, (Assinatura, Hash)>,
    novos: HashMap<String, (Assinatura, Hash)>,
    conferir_tudo: bool,
    lembrar: bool,
    agora: SystemTime,
    lidos: usize,
}

/// `varrer` chamando `antes` com o caminho de cada entrada antes de olhar para ela (os testes
/// mexem no cofre no meio da varredura).
fn varrer_com(cofre: &Path, antes: &mut dyn FnMut(&str)) -> io::Result<Varredura> {
    let mut passada = Passada {
        antigos: HashMap::new(),
        novos: HashMap::new(),
        conferir_tudo: true,
        lembrar: false,
        agora: SystemTime::now(),
        lidos: 0,
    };
    varrer_passada(cofre, &mut passada, antes)
}

fn varrer_passada(
    cofre: &Path,
    passada: &mut Passada,
    antes: &mut dyn FnMut(&str),
) -> io::Result<Varredura> {
    let mut v = Varredura::default();
    varrer_dir(cofre, "", &mut v, passada, antes)?;
    v.arquivos.sort_by(|a, b| a.caminho.cmp(&b.caminho));
    Ok(v)
}

fn varrer_dir(
    cofre: &Path,
    rel_dir: &str,
    v: &mut Varredura,
    passada: &mut Passada,
    antes: &mut dyn FnMut(&str),
) -> io::Result<()> {
    let dir = if rel_dir.is_empty() {
        cofre.to_path_buf()
    } else {
        cofre.join(rel_dir)
    };
    let leitura = match fs::read_dir(&dir) {
        Ok(l) => l,
        Err(e) if rel_dir.is_empty() => return Err(e),
        Err(e) => {
            v.falhou(rel_dir, &e);
            return Ok(());
        }
    };
    for entrada in leitura {
        let entrada = match entrada {
            Ok(e) => e,
            Err(e) if rel_dir.is_empty() => return Err(e),
            Err(e) => {
                v.falhou(rel_dir, &e);
                return Ok(());
            }
        };
        let Some(nome) = entrada.file_name().to_str().map(str::to_owned) else {
            v.recusados
                .push(format!("nome que não é UTF-8 em '{rel_dir}'"));
            continue;
        };
        let real = if rel_dir.is_empty() {
            nome.clone()
        } else {
            format!("{rel_dir}/{nome}")
        };
        antes(&real);
        let tipo = match entrada.file_type() {
            Ok(t) => t,
            Err(e) => {
                v.falhou(&real, &e);
                continue;
            }
        };
        if tipo.is_symlink() {
            v.reter(&real);
            v.recusados
                .push(format!("atalho (symlink) ignorado: {real}"));
            continue;
        }
        if tipo.is_dir() {
            // Podar a pasta inteira cedo: `.trash/`, `.rustidian/`, `.git/`, temporárias.
            if eh_temporario_do_app(&nome)
                || (rel_dir.is_empty() && eh_ignorado(&format!("{nome}/x")))
            {
                continue;
            }
            varrer_dir(cofre, &real, v, passada, antes)?;
            continue;
        }
        if !tipo.is_file() {
            v.reter(&real);
            continue;
        }
        if eh_temp_nosso(&nome) {
            limpar_temp_orfao(&entrada.path());
            continue;
        }
        let Ok(caminho) = nota_cripto::normalizar(&real) else {
            v.recusados.push(format!("caminho recusado: {real}"));
            continue;
        };
        if eh_ignorado(&caminho) {
            continue;
        }
        if !caminho_valido(&caminho) {
            v.reter(&real);
            v.recusados.push(format!(
                "nome que não cabe em todos os aparelhos: {caminho}"
            ));
            continue;
        }
        // No Windows os dados que vêm da listagem da pasta podem estar atrasados (arquivo ainda
        // aberto por quem grava): pergunta-se ao arquivo.
        #[cfg(windows)]
        let metadados = fs::symlink_metadata(entrada.path());
        #[cfg(not(windows))]
        let metadados = entrada.metadata();
        let metadados = match metadados {
            Ok(m) => m,
            Err(e) => {
                v.falhou(&real, &e);
                continue;
            }
        };
        if metadados.len() > nota_cripto::TAMANHO_MAXIMO as u64 {
            v.reter(&real);
            v.recusados
                .push(format!("arquivo acima de 50 MiB: {caminho}"));
            continue;
        }
        let assinatura = Assinatura::de(&metadados);
        if !passada.conferir_tudo
            && let Some(assinatura) = assinatura
            && let Some((antiga, hash)) = passada.antigos.remove(&real)
            && antiga == assinatura
        {
            passada.novos.insert(real.clone(), (assinatura, hash));
            v.arquivos.push(ArquivoLocal {
                caminho,
                real,
                hash,
            });
            continue;
        }
        passada.lidos += 1;
        match fs::read(entrada.path()) {
            Ok(bytes) => {
                let hash = hash_de(&bytes);
                // Data recente demais (ou no futuro) não distingue a próxima gravação.
                if passada.lembrar
                    && let Some(assinatura) = assinatura
                    && passada
                        .agora
                        .duration_since(assinatura.modificado)
                        .is_ok_and(|idade| idade > FOLGA_DO_RELOGIO)
                {
                    passada.novos.insert(real.clone(), (assinatura, hash));
                }
                v.arquivos.push(ArquivoLocal {
                    caminho,
                    real,
                    hash,
                });
            }
            Err(e) => v.falhou(&real, &e),
        }
    }
    Ok(())
}

/// Só o formato exato que `nome_temp` cria (`.nota-sync-<16 hex>.tmp`) é apagado como órfão.
/// Uma nota do dono que só comece com o prefixo nunca é apagada.
fn eh_temp_nosso(nome: &str) -> bool {
    nome.strip_prefix(PREFIXO_TEMP)
        .and_then(|r| r.strip_suffix(".tmp"))
        .is_some_and(|hex| hex.len() == 16 && hex.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn limpar_temp_orfao(path: &Path) {
    let velho = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|idade| idade > IDADE_TEMP_ORFAO);
    if velho {
        // Temporário do próprio sincronizador (nunca uma nota).
        let _ = fs::remove_file(path);
    }
}

/// Resolve `rel` (relativo, com `/`) dentro do cofre e confere que **nenhum componente
/// existente é symlink** e que nenhum pai é arquivo. Não cria nada.
pub fn caminho_dentro(cofre: &Path, rel: &str) -> io::Result<PathBuf> {
    let ruim = |m: &str| io::Error::new(io::ErrorKind::InvalidInput, m.to_string());
    if rel.is_empty() {
        return Err(ruim("caminho vazio"));
    }
    let mut atual = cofre.to_path_buf();
    let partes: Vec<&str> = rel.split('/').collect();
    let mut existe = true;
    for (i, parte) in partes.iter().enumerate() {
        if parte.is_empty() || *parte == "." || *parte == ".." || parte.contains('\0') {
            return Err(ruim("componente inválido"));
        }
        let p = Path::new(parte);
        if p.components().count() != 1
            || !matches!(p.components().next(), Some(Component::Normal(_)))
        {
            return Err(ruim("componente inválido"));
        }
        atual.push(parte);
        if !existe {
            continue;
        }
        match fs::symlink_metadata(&atual) {
            Ok(m) => {
                if m.file_type().is_symlink() {
                    return Err(ruim("há um symlink no caminho"));
                }
                if i + 1 < partes.len() && !m.is_dir() {
                    return Err(ruim("um pai do caminho é arquivo"));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => existe = false,
            Err(e) => return Err(e),
        }
    }
    if !atual.starts_with(cofre) {
        return Err(ruim("caminho fora do cofre"));
    }
    Ok(atual)
}

/// O caminho como está de fato no disco. O protocolo usa NFC, mas um Linux pode ter o arquivo
/// em NFD: sem isto, escrever o "mesmo" caminho criaria um segundo arquivo ao lado.
/// Componentes que não existem ficam como vieram.
pub fn achar_real(cofre: &Path, rel: &str) -> String {
    let partes: Vec<&str> = rel.split('/').collect();
    let mut atual = cofre.to_path_buf();
    let mut saida: Vec<String> = Vec::with_capacity(partes.len());
    for (i, p) in partes.iter().enumerate() {
        let candidato = atual.join(p);
        if fs::symlink_metadata(&candidato).is_ok() {
            saida.push((*p).to_string());
            atual = candidato;
            continue;
        }
        let achado = fs::read_dir(&atual).ok().and_then(|rd| {
            rd.filter_map(Result::ok)
                .filter_map(|e| e.file_name().into_string().ok())
                .find(|n| nota_cripto::normalizar(n).is_ok_and(|x| x == *p))
        });
        match achado {
            Some(n) => {
                atual = atual.join(&n);
                saida.push(n);
            }
            None => {
                saida.extend(partes[i..].iter().map(|s| (*s).to_string()));
                return saida.join("/");
            }
        }
    }
    saida.join("/")
}

/// Lê o arquivo; `None` se não existe. Recusa symlink.
pub fn ler(cofre: &Path, rel: &str) -> io::Result<Option<Vec<u8>>> {
    let p = caminho_dentro(cofre, rel)?;
    match fs::symlink_metadata(&p) {
        Ok(m) if m.is_file() => fs::read(&p).map(Some),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "o caminho não é um arquivo",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn nome_temp(dir: &Path) -> PathBuf {
    use rand_core::{OsRng, RngCore};
    let mut b = [0u8; 8];
    OsRng.fill_bytes(&mut b);
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    dir.join(format!("{PREFIXO_TEMP}{hex}.tmp"))
}

/// Cria os diretórios pai de `destino` (dentro do cofre, já checado por `caminho_dentro`).
fn criar_pais(destino: &Path) -> io::Result<()> {
    if let Some(pai) = destino.parent() {
        fs::create_dir_all(pai)?;
    }
    Ok(())
}

/// Escrita atômica: temporário no mesmo diretório, `sync_all`, rename por cima.
/// Quem chama confere antes que o arquivo não mudou desde a varredura.
pub fn escrever_atomico(cofre: &Path, rel: &str, bytes: &[u8]) -> io::Result<()> {
    let destino = caminho_dentro(cofre, rel)?;
    criar_pais(&destino)?;
    let pai = destino.parent().unwrap_or(cofre);
    let temp = nome_temp(pai);
    let r = (|| {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temp, &destino)
    })();
    if r.is_err() {
        let _ = fs::remove_file(&temp); // o temporário é nosso
    }
    #[cfg(unix)]
    if r.is_ok()
        && let Ok(d) = fs::File::open(pai)
    {
        let _ = d.sync_all();
    }
    r
}

/// Grava `bytes` num nome que não existe ainda. Se o nome existe com **o mesmo conteúdo**, não
/// grava nada (repetir a operação depois de uma queda não duplica). Se existe com conteúdo
/// diferente, tenta `nome 2`, `nome 3`... Devolve o caminho em que o conteúdo ficou.
pub fn gravar_unico(cofre: &Path, rel: &str, bytes: &[u8]) -> io::Result<String> {
    for n in 1..=1000u32 {
        let candidato = if n == 1 {
            rel.to_string()
        } else {
            com_sufixo(rel, n)
        };
        if !caminho_valido(&candidato) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "nome de conflito inválido",
            ));
        }
        match ler(cofre, &candidato)? {
            None => {
                escrever_atomico(cofre, &candidato, bytes)?;
                return Ok(candidato);
            }
            Some(existente) if existente == bytes => return Ok(candidato),
            Some(_) => {}
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "nomes de conflito esgotados",
    ))
}

/// `true` se já existe, na mesma pasta, uma cópia de conflito do mesmo arquivo que `nome` (de
/// qualquer aparelho ou hora) com exatamente `bytes` e que `vale` aceita (recebe o caminho
/// normalizado). Evita duplicar a cópia ao repetir o efeito.
pub fn tem_copia(cofre: &Path, nome: &str, bytes: &[u8], vale: impl Fn(&str) -> bool) -> bool {
    let (dir, arq) = match nome.rfind('/') {
        Some(i) => (&nome[..i], &nome[i + 1..]),
        None => ("", nome),
    };
    let Some(marca) = arq.rfind(" (conflito ") else {
        return false;
    };
    let comeco = &arq[..marca + " (conflito ".len()];
    let extensao = arq.rsplit_once(')').map_or("", |(_, e)| e);
    let pasta = if dir.is_empty() {
        cofre.to_path_buf()
    } else {
        cofre.join(achar_real(cofre, dir))
    };
    let Ok(entradas) = fs::read_dir(pasta) else {
        return false;
    };
    entradas.filter_map(Result::ok).any(|e| {
        e.file_name()
            .to_str()
            .and_then(|n| nota_cripto::normalizar(n).ok())
            .filter(|n| n.starts_with(comeco) && n.ends_with(extensao))
            .is_some_and(|n| match dir {
                "" => vale(&n),
                _ => vale(&format!("{dir}/{n}")),
            })
            && e.file_type().is_ok_and(|t| t.is_file())
            && e.metadata().is_ok_and(|m| m.len() == bytes.len() as u64)
            && fs::read(e.path()).is_ok_and(|b| b == bytes)
    })
}

fn com_sufixo(rel: &str, n: u32) -> String {
    let (dir, arq) = match rel.rfind('/') {
        Some(i) => (&rel[..=i], &rel[i + 1..]),
        None => ("", rel),
    };
    match arq.rfind('.') {
        Some(i) if i > 0 => format!("{dir}{} {n}{}", &arq[..i], &arq[i..]),
        _ => format!("{dir}{arq} {n}"),
    }
}

/// Move o arquivo para `.trash/` do cofre, mantendo a pasta e acrescentando o carimbo ao nome.
/// Nunca apaga: é `rename`. Devolve o caminho dentro da lixeira.
pub fn mover_para_lixeira(cofre: &Path, rel: &str, carimbo: &str) -> io::Result<String> {
    let origem = caminho_dentro(cofre, rel)?;
    let destino_rel_base = {
        let (dir, arq) = match rel.rfind('/') {
            Some(i) => (&rel[..=i], &rel[i + 1..]),
            None => ("", rel),
        };
        match arq.rfind('.') {
            Some(i) if i > 0 => format!(".trash/{dir}{} {carimbo}{}", &arq[..i], &arq[i..]),
            _ => format!(".trash/{dir}{arq} {carimbo}"),
        }
    };
    for n in 1..=1000u32 {
        let alvo_rel = if n == 1 {
            destino_rel_base.clone()
        } else {
            com_sufixo(&destino_rel_base, n)
        };
        let alvo = caminho_dentro(cofre, &alvo_rel)?;
        if fs::symlink_metadata(&alvo).is_ok() {
            continue;
        }
        criar_pais(&alvo)?;
        fs::rename(&origem, &alvo)?;
        return Ok(alvo_rel);
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "nomes na lixeira esgotados",
    ))
}

/// Todos os arquivos vivos do cofre (para testes e diagnóstico): caminho → conteúdo.
pub fn listar_vivos(cofre: &Path) -> io::Result<BTreeMap<String, Vec<u8>>> {
    let v = varrer(cofre)?;
    let mut m = BTreeMap::new();
    for a in v.arquivos {
        let bytes = fs::read(cofre.join(&a.real))?;
        m.insert(a.caminho, bytes);
    }
    Ok(m)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn varredura_ignora_o_que_deve() {
        let d = dir();
        let c = d.path();
        for (p, t) in [
            ("a.md", "1"),
            ("pasta/b.md", "2"),
            (".trash/c.md", "x"),
            (".rustidian/s", "x"),
            (".obsidian/workspace.json", "x"),
            (".obsidian/app.json", "3"),
            ("d.md.tmp", "x"),
            ("e.md~", "x"),
        ] {
            let alvo = c.join(p);
            fs::create_dir_all(alvo.parent().unwrap()).unwrap();
            fs::write(alvo, t).unwrap();
        }
        let v = varrer(c).unwrap();
        let nomes: Vec<&str> = v.arquivos.iter().map(|a| a.caminho.as_str()).collect();
        assert_eq!(nomes, vec![".obsidian/app.json", "a.md", "pasta/b.md"]);
    }

    #[test]
    fn varredura_pula_temporarios_do_app_em_qualquer_nivel() {
        let d = dir();
        let c = d.path();
        for p in [
            "a.md",
            "p/.tmpAb12Cd",
            "p/.rustidian-copy-Ab12Cd.tmp",
            "p/.rustidian-copy-Ef34Gh/nota.md",
            ".tmpZz99Yy/x.md",
        ] {
            let alvo = c.join(p);
            fs::create_dir_all(alvo.parent().unwrap()).unwrap();
            fs::write(alvo, "1").unwrap();
        }
        let v = varrer(c).unwrap();
        let nomes: Vec<&str> = v.arquivos.iter().map(|a| a.caminho.as_str()).collect();
        assert_eq!(nomes, vec!["a.md"]);
        assert!(v.retidos.is_empty() && v.recusados.is_empty(), "{v:?}");
    }

    #[test]
    fn entrada_que_some_no_meio_da_varredura_e_pulada_e_retida() {
        let d = dir();
        let c = d.path();
        for p in ["a.md", "some.md", "pasta/b.md", "outra/c.md"] {
            let alvo = c.join(p);
            fs::create_dir_all(alvo.parent().unwrap()).unwrap();
            fs::write(alvo, "1").unwrap();
        }
        let v = varrer_com(c, &mut |real| match real {
            "some.md" => fs::remove_file(c.join(real)).unwrap(),
            "pasta" => fs::rename(c.join(real), c.join(".trash")).unwrap(),
            _ => {}
        })
        .unwrap();
        let nomes: Vec<&str> = v.arquivos.iter().map(|a| a.caminho.as_str()).collect();
        assert_eq!(nomes, vec!["a.md", "outra/c.md"]);
        assert!(v.retem("some.md") && v.retem("pasta/b.md"), "{v:?}");
        assert!(!v.retem("pasta2/b.md") && !v.retem("a.md"));
        assert!(v.recusados.is_empty(), "{v:?}");
    }

    #[cfg(unix)]
    #[test]
    fn subpasta_ilegivel_e_recusada_sem_derrubar_a_varredura() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir();
        let c = d.path();
        fs::create_dir_all(c.join("fechada")).unwrap();
        fs::write(c.join("fechada/a.md"), "1").unwrap();
        fs::write(c.join("b.md"), "2").unwrap();
        let modo = |m| fs::set_permissions(c.join("fechada"), fs::Permissions::from_mode(m));
        modo(0o000).unwrap();
        // Como root a permissão não vale nada: aí não há o que testar.
        let vale = fs::read_dir(c.join("fechada")).is_err();
        let v = varrer(c);
        modo(0o755).unwrap();
        if !vale {
            return;
        }
        let v = v.unwrap();
        assert_eq!(v.arquivos.len(), 1);
        assert!(v.retem("fechada/a.md"));
        assert_eq!(v.recusados.len(), 1, "{v:?}");
    }

    #[test]
    fn caminho_dentro_recusa_fuga_e_pai_arquivo() {
        let d = dir();
        let c = d.path();
        fs::write(c.join("arq"), "x").unwrap();
        assert!(caminho_dentro(c, "../x").is_err());
        assert!(caminho_dentro(c, "a/../../x").is_err());
        assert!(caminho_dentro(c, "arq/filho.md").is_err());
        assert!(caminho_dentro(c, "novo/filho.md").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn caminho_dentro_recusa_symlink() {
        let d = dir();
        let fora = dir();
        let c = d.path();
        std::os::unix::fs::symlink(fora.path(), c.join("atalho")).unwrap();
        assert!(caminho_dentro(c, "atalho/x.md").is_err());
        assert!(escrever_atomico(c, "atalho/x.md", b"y").is_err());
        assert!(fs::read_dir(fora.path()).unwrap().next().is_none());
    }

    #[test]
    fn escrita_atomica_substitui_e_nao_deixa_temporario() {
        let d = dir();
        let c = d.path();
        escrever_atomico(c, "p/a.md", b"um").unwrap();
        escrever_atomico(c, "p/a.md", b"dois").unwrap();
        assert_eq!(fs::read(c.join("p/a.md")).unwrap(), b"dois");
        let restos: Vec<_> = fs::read_dir(c.join("p")).unwrap().collect();
        assert_eq!(restos.len(), 1);
    }

    #[test]
    fn gravar_unico_nao_duplica_e_nao_sobrescreve() {
        let d = dir();
        let c = d.path();
        assert_eq!(gravar_unico(c, "a (c).md", b"1").unwrap(), "a (c).md");
        assert_eq!(gravar_unico(c, "a (c).md", b"1").unwrap(), "a (c).md");
        assert_eq!(gravar_unico(c, "a (c).md", b"2").unwrap(), "a (c) 2.md");
        assert_eq!(fs::read(c.join("a (c).md")).unwrap(), b"1");
    }

    #[test]
    fn lixeira_move_e_nao_apaga() {
        let d = dir();
        let c = d.path();
        escrever_atomico(c, "p/a.md", b"um").unwrap();
        let alvo = mover_para_lixeira(c, "p/a.md", "2026-11-15 143000").unwrap();
        assert_eq!(alvo, ".trash/p/a 2026-11-15 143000.md");
        assert!(!c.join("p/a.md").exists());
        assert_eq!(fs::read(c.join(&alvo)).unwrap(), b"um");
        // o mesmo nome de novo não sobrescreve a lixeira
        escrever_atomico(c, "p/a.md", b"dois").unwrap();
        let alvo2 = mover_para_lixeira(c, "p/a.md", "2026-11-15 143000").unwrap();
        assert_ne!(alvo, alvo2);
        assert_eq!(fs::read(c.join(&alvo)).unwrap(), b"um");
        assert_eq!(fs::read(c.join(&alvo2)).unwrap(), b"dois");
    }

    /// Põe a data de modificação `segundos` no passado (longe do tique do relógio).
    fn datar(p: &Path, quando: SystemTime) {
        fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(quando)
            .unwrap();
    }

    fn retrato(v: &Varredura) -> (Vec<(String, String, Hash)>, Vec<String>, Vec<String>) {
        let arquivos = v
            .arquivos
            .iter()
            .map(|a| (a.caminho.clone(), a.real.clone(), a.hash))
            .collect();
        let mut recusados = v.recusados.clone();
        let mut retidos = v.retidos.clone();
        recusados.sort();
        retidos.sort();
        (arquivos, recusados, retidos)
    }

    /// A10, equivalência: depois de qualquer sequência de gravações, exclusões e renomeações, a
    /// varredura que lembra dá o mesmo que a que lê tudo.
    #[test]
    fn varredura_com_memoria_da_o_mesmo_que_a_completa() {
        let d = dir();
        let c = d.path();
        fs::create_dir_all(c.join("p")).unwrap();
        fs::write(c.join("nome que: não cabe?.md"), "x").ok();
        let nomes = ["a.md", "b.md", "p/c.md", "p/d.md", "e.md"];
        let base = SystemTime::now() - Duration::from_secs(10_000);
        let mut lembrados = Lembrados::default();
        let mut sorte = 7u64;
        let mut reaproveitados = 0;
        for passo in 0..300u64 {
            sorte = sorte
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let nome = nomes[(sorte >> 33) as usize % nomes.len()];
            let outro = nomes[(sorte >> 40) as usize % nomes.len()];
            match (sorte >> 50) % 6 {
                0 | 1 => {
                    fs::write(c.join(nome), format!("texto {passo}")).unwrap();
                    datar(&c.join(nome), base + Duration::from_secs(passo));
                }
                // Gravação recente (dentro da folga do relógio): mesmo tamanho, sem mexer na data.
                2 => fs::write(c.join(nome), format!("{:08}", passo)).unwrap(),
                3 => {
                    let _ = fs::remove_file(c.join(nome));
                }
                4 => {
                    let _ = fs::rename(c.join(nome), c.join(outro));
                }
                _ => {}
            }
            let com = varrer_com_memoria(c, &mut lembrados).unwrap();
            let completa = varrer(c).unwrap();
            assert_eq!(retrato(&com), retrato(&completa), "passo {passo}");
            reaproveitados += com.arquivos.len() - lembrados.lidos();
        }
        assert!(
            reaproveitados > 100,
            "a memória não serviu: {reaproveitados}"
        );
    }

    /// A10, custo: sem mudança, a segunda varredura não lê nada; uma a cada `CONFERIR_A_CADA`
    /// lê tudo de novo.
    #[test]
    fn varredura_sem_mudanca_nao_rele() {
        let d = dir();
        let c = d.path();
        let antes = SystemTime::now() - Duration::from_secs(3600);
        for p in ["a.md", "b.md"] {
            fs::write(c.join(p), "1").unwrap();
            datar(&c.join(p), antes);
        }
        let mut lembrados = Lembrados::default();
        let mut lidos = Vec::new();
        for _ in 0..=CONFERIR_A_CADA {
            varrer_com_memoria(c, &mut lembrados).unwrap();
            lidos.push(lembrados.lidos());
        }
        assert_eq!(lidos[0], 2);
        assert!(
            lidos[1..CONFERIR_A_CADA as usize].iter().all(|n| *n == 0),
            "{lidos:?}"
        );
        assert_eq!(lidos[CONFERIR_A_CADA as usize], 2, "{lidos:?}");
        // Pedir para conferir tudo relê na hora.
        lembrados.esquecer();
        varrer_com_memoria(c, &mut lembrados).unwrap();
        assert_eq!(lembrados.lidos(), 2);
        // Data recente não é lembrada.
        fs::write(c.join("a.md"), "2").unwrap();
        varrer_com_memoria(c, &mut lembrados).unwrap();
        varrer_com_memoria(c, &mut lembrados).unwrap();
        assert_eq!(lembrados.lidos(), 1);
    }

    /// Mesmo tamanho e mesma data (um `rsync -t`): no Unix a hora do inode denuncia na hora; em
    /// todo sistema, a conferência completa pega.
    #[test]
    fn mudanca_de_mesmo_tamanho_e_data_aparece_ate_a_conferencia_completa() {
        let d = dir();
        let c = d.path();
        let antes = SystemTime::now() - Duration::from_secs(3600);
        fs::write(c.join("a.md"), "aaaa").unwrap();
        datar(&c.join("a.md"), antes);
        let mut lembrados = Lembrados::default();
        varrer_com_memoria(c, &mut lembrados).unwrap();
        fs::write(c.join("a.md"), "bbbb").unwrap();
        datar(&c.join("a.md"), antes);
        let mut visto = Vec::new();
        for _ in 0..CONFERIR_A_CADA {
            let v = varrer_com_memoria(c, &mut lembrados).unwrap();
            visto.push(v.arquivos[0].hash == hash_de(b"bbbb"));
        }
        assert!(visto.last().unwrap(), "{visto:?}");
        if cfg!(unix) {
            assert!(visto[0], "{visto:?}");
        }
    }

    #[test]
    fn so_o_temporario_exato_e_reconhecido_como_nosso() {
        assert!(super::eh_temp_nosso(".nota-sync-0123456789abcdef.tmp"));
        assert!(!super::eh_temp_nosso(".nota-sync-ideias.md"));
        assert!(!super::eh_temp_nosso(".nota-sync-0123456789abcdef.md"));
        assert!(!super::eh_temp_nosso(".nota-sync-xyz.tmp"));
    }
}
