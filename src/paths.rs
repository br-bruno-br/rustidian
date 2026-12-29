use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use std::path::{Component, Path, PathBuf};

/// Read one small, ordinary settings file; never follow a linked profile.
pub fn read_obsidian<T: serde::de::DeserializeOwned + Default>(
    root: &Path,
    name: &str,
) -> Result<T, String> {
    let folder = root.join(".obsidian");
    match std::fs::symlink_metadata(&folder) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {}
        _ => {
            return Err(
                "Não foi possível importar as configurações de notas de uma pasta .obsidian vinculada ou ilegível.".into(),
            );
        }
    }
    let path = folder.join(name);
    let meta = match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(error) => {
            return Err(format!(
                "Não foi possível ler as configurações de notas: {error}"
            ));
        }
        Ok(meta) => meta,
    };
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > 65536 {
        return Err("As configurações de notas devem ser arquivos JSON comuns e pequenos.".into());
    }
    let bytes = std::fs::read(path)
        .map_err(|error| format!("Não foi possível ler as configurações de notas: {error}"))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("Não foi possível importar as configurações de notas: {error}"))
}

/// The user's home folder: `HOME`, or `USERPROFILE` on Windows.
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| {
            cfg!(windows)
                .then(|| std::env::var_os("USERPROFILE"))
                .flatten()
        })
        .map(PathBuf::from)
}

/// Where the app keeps per-user state (sessions, recovery history, the agent's context file):
/// `XDG_STATE_HOME` or `~/.local/state`, and `%LOCALAPPDATA%` on Windows.
pub fn state_base() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    }
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|home| home.join(".local/state")))
}

/// Where the app keeps per-user data (the vault list): `XDG_DATA_HOME` or `~/.local/share`,
/// and `%LOCALAPPDATA%` on Windows.
pub fn data_base() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    }
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|home| home.join(".local/share")))
}

pub fn state_file(root: &Path, group: &str, extension: &str) -> Option<PathBuf> {
    Some(state_file_in(&state_base()?, root, group, extension))
}

/// `state_file` over a state folder given by the caller (tests inject a temporary one).
///
/// The name is a fixed hash of the vault path, so it survives a new Rust toolchain. A file left
/// under the name an earlier version gave it is moved to the new one the first time it is asked
/// for (or used where it is when it cannot be moved). The sync files are not moved: see
/// [`dos_dois_nomes`].
pub fn state_file_in(base: &Path, root: &Path, group: &str, extension: &str) -> PathBuf {
    let folder = app_directory(base).join(group);
    let file = folder.join(format!("{}.{extension}", vault_key(root)));
    let old = folder.join(format!("{}.{extension}", chave_antiga(root)));
    if group == "sync" {
        return dos_dois_nomes(file, old);
    }
    if !file.exists() && old.is_file() && std::fs::rename(&old, &file).is_err() && !file.exists() {
        return old;
    }
    file
}

/// The sync files stay under the old name too, so that an earlier version (a window still open,
/// or a downgrade) does not find the vault disconnected. The new name starts as a hard link to
/// the old file (a copy where linking is not possible); once the two go their own ways, the one
/// written last counts.
fn dos_dois_nomes(novo: PathBuf, antigo: PathBuf) -> PathBuf {
    if !antigo.is_file() {
        return novo;
    }
    if !novo.exists() {
        let adotado = std::fs::hard_link(&antigo, &novo).is_ok() || copiar(&antigo, &novo);
        return if adotado || novo.exists() {
            novo
        } else {
            antigo
        };
    }
    let data = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
    if data(&antigo) > data(&novo) {
        antigo
    } else {
        novo
    }
}

/// `de` copiado para `para` sem que um meio arquivo apareça com o nome final.
fn copiar(de: &Path, para: &Path) -> bool {
    let mut temporario = para.as_os_str().to_owned();
    temporario.push(".adotando");
    let temporario = PathBuf::from(temporario);
    let copiado = std::fs::copy(de, &temporario)
        .and_then(|_| std::fs::rename(&temporario, para))
        .is_ok();
    if !copiado {
        let _ = std::fs::remove_file(&temporario);
    }
    copiado
}

/// Os dois nomes (o de agora e o antigo) do arquivo de estado `file` do cofre `root`; só `file`
/// quando ele não tem um deles.
pub(crate) fn state_file_names(file: &Path, root: &Path) -> Vec<PathBuf> {
    let nomes = [vault_key(root), chave_antiga(root)];
    match (
        file.file_stem().and_then(|s| s.to_str()),
        file.extension().and_then(|e| e.to_str()),
    ) {
        (Some(nome), Some(extensao)) if nomes.iter().any(|n| n == nome) => nomes
            .iter()
            .map(|n| file.with_file_name(format!("{n}.{extensao}")))
            .collect(),
        _ => vec![file.to_owned()],
    }
}

/// 16 hex digits of the SHA-256 of the path's components, so `a/b` and `a/b/` are one vault.
fn vault_key(root: &Path) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for component in root.components() {
        hash.update(component.as_os_str().as_encoded_bytes());
        hash.update([0]);
    }
    hash.finalize()
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The name used until 2026-12: `DefaultHasher`, whose algorithm a new Rust may change. Only to
/// find and adopt what an earlier version wrote.
pub(crate) fn chave_antiga(root: &Path) -> String {
    use std::{
        collections::hash_map::DefaultHasher,
        hash::{Hash, Hasher},
    };
    let mut hash = DefaultHasher::new();
    root.hash(&mut hash);
    format!("{:016x}", hash.finish())
}

/// Keep settings and recovery when upgrading, including windows still running.
pub fn app_directory(base: &Path) -> PathBuf {
    let current = base.join("rustidian");
    let previous = base.join("rust-notes");
    if current.exists() || !previous.is_dir() {
        return current;
    }
    if let Err(error) = std::fs::rename(&previous, &current) {
        eprintln!(
            "Não foi possível mover as configurações atuais do Rustidian: {error}. Usando o local anterior."
        );
        return previous;
    }
    #[cfg(unix)]
    if let Err(error) = std::os::unix::fs::symlink("rustidian", &previous) {
        eprintln!("Cannot keep the settings link for an older running window: {error}");
    }
    current
}

/// A relative path as it is written in links and searched: components joined with `/` on every
/// system. On Windows the separator is `\`, which a wiki link cannot hold; on Linux a `\` is an
/// ordinary character of a name and stays.
pub fn slashed(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.into_owned()
    }
}

/// Whether the Markdown note at `path` reads as an image or a script once its `.md` is left out
/// (`Foto.png.md`, `Node.js.md`), so a link to it has to keep it.
pub fn name_needs_md(path: &Path) -> bool {
    let stem = path.with_extension("");
    crate::assets::is_image(&stem) || crate::vault::is_text_document(&stem)
}

pub fn wiki_destination(path: &Path) -> String {
    if crate::vault::is_markdown(path) {
        let stem = slashed(&path.with_extension(""));
        // A name ending in `]` would close the wiki link one character early.
        if name_needs_md(path) || stem.ends_with(']') {
            slashed(path)
        } else {
            stem
        }
    } else {
        slashed(path)
            .replace('%', "%25")
            .replace('#', "%23")
            .replace('|', "%7C")
            .replace('\\', "%5C")
            .replace('\n', "%0A")
            .replace('\r', "%0D")
            .replace("]]", "%5D%5D")
            .replace("mailto:", "mailto%3A")
    }
}

/// What the rename dialog selects in `path`, in characters: the name, without its folders and
/// its extension (a dot that starts the name is not one). A folder is selected whole.
pub fn rename_selection(path: &str, folder: bool) -> std::ops::Range<usize> {
    if folder {
        return 0..path.chars().count();
    }
    let start = path.rfind(std::path::is_separator).map_or(0, |at| at + 1);
    let end = path[start..]
        .rfind('.')
        .filter(|&dot| dot > 0)
        .map_or(path.len(), |dot| start + dot);
    path[..start].chars().count()..path[..end].chars().count()
}

pub fn display_path(path: &Path) -> String {
    if crate::vault::is_markdown(path) {
        slashed(&path.with_extension(""))
    } else {
        slashed(path)
    }
}

/// O caminho como o cabeçalho de uma aba o mostra: como `display_path`, e um quadro também sem
/// `.canvas` (o modo já está no seletor Nota | Quadro | Lista).
pub fn header_path(path: &Path) -> String {
    if crate::canvas::is_canvas(path) {
        slashed(&path.with_extension(""))
    } else {
        display_path(path)
    }
}

pub fn wiki_path_supported(path: &Path) -> bool {
    if path.to_str().is_none() {
        return false;
    }
    if !crate::vault::is_markdown(path) {
        return true;
    }
    let raw = slashed(path);
    let name = &raw[..raw.len() - 3];
    !name.is_empty()
        && name.trim() == name
        && !name.contains("]]")
        && !name
            .chars()
            .any(|character| matches!(character, '#' | '|' | '\\' | '\n' | '\r'))
}

pub fn moved_path(path: &Path, from: &Path, to: &Path, folder: bool) -> PathBuf {
    if path == from {
        to.to_owned()
    } else if folder && let Ok(suffix) = path.strip_prefix(from) {
        to.join(suffix)
    } else {
        path.to_owned()
    }
}

pub fn normalise(path: &Path) -> Option<PathBuf> {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => result.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                if !result.pop() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some(result)
}

pub fn markdown_name(path: &Path) -> PathBuf {
    if crate::vault::is_markdown(path) {
        return path.to_owned();
    }
    let mut name = path.as_os_str().to_os_string();
    name.push(".md");
    PathBuf::from(name)
}

pub fn decode(value: &str) -> Option<String> {
    percent_decode_str(value)
        .decode_utf8()
        .ok()
        .map(|value| value.into_owned())
}

/// Characters a path may not carry unescaped inside a link or a `file://` URI.
const RESERVED: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'(')
    .add(b')')
    .add(b'#')
    .add(b'%')
    .add(b'?')
    .add(b'[')
    .add(b']')
    .add(b'\\');

/// The `file://` URI of an absolute path on this system. On Windows `canonicalize` yields the
/// verbatim form `\\?\C:\dir\file`, and the URI must be `file:///C:/dir/file`, never the
/// `file:////%3F/C:/...` that treating the prefix as a folder produced.
pub fn file_uri(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        return windows_file_uri(&text);
    }
    format!("file://{}", utf8_percent_encode(&text, RESERVED))
}

/// `file_uri` for a Windows path written as text (`C:\x`, `\\?\C:\x`, `\\?\UNC\srv\share\x`,
/// `\\srv\share\x`). Pure, so it is tested on every system.
pub fn windows_file_uri(text: &str) -> String {
    let slashed = text.replace('\\', "/");
    let rest = slashed
        .strip_prefix("//?/")
        .or_else(|| slashed.strip_prefix("//./"))
        .unwrap_or(&slashed);
    let encoded = |value: &str| utf8_percent_encode(value, RESERVED).to_string();
    if let Some(unc) = rest.strip_prefix("UNC/") {
        return format!("file://{}", encoded(unc));
    }
    if let Some(unc) = rest.strip_prefix("//") {
        return format!("file://{}", encoded(unc));
    }
    let drive = rest.as_bytes();
    if drive.len() >= 2 && drive[0].is_ascii_alphabetic() && drive[1] == b':' {
        return format!("file:///{}", encoded(rest));
    }
    format!("file://{}", encoded(rest))
}

pub fn markdown_destination(from: &Path, to: &Path) -> String {
    let parent: Vec<_> = from
        .parent()
        .unwrap_or(Path::new(""))
        .components()
        .collect();
    let destination: Vec<_> = to.components().collect();
    let common = parent
        .iter()
        .zip(&destination)
        .take_while(|(a, b)| a == b)
        .count();
    let mut relative = PathBuf::new();
    for _ in common..parent.len() {
        relative.push("..");
    }
    for component in &destination[common..] {
        relative.push(component.as_os_str());
    }
    utf8_percent_encode(&relative.to_string_lossy().replace('\\', "/"), RESERVED).to_string()
}

#[cfg(test)]
mod tests {
    use super::{
        chave_antiga, header_path, rename_selection, state_file_in, wiki_destination,
        windows_file_uri,
    };
    use std::path::Path;

    #[test]
    fn o_nome_do_arquivo_de_estado_e_fixo() {
        let base = tempfile::tempdir().unwrap();
        let nome = |cofre: &str| {
            let caminho = state_file_in(base.path(), Path::new(cofre), "sync", "redb");
            caminho.file_name().unwrap().to_string_lossy().into_owned()
        };
        // SHA-256 de "cofres\0notas\0": não muda com a versão do Rust.
        assert_eq!(nome("cofres/notas"), "e0c983bc5d664ea5.redb");
        assert_eq!(nome("cofres/notas/"), "e0c983bc5d664ea5.redb");
        assert_ne!(nome("cofres/outras"), nome("cofres/notas"));
    }

    #[test]
    fn o_arquivo_de_estado_com_o_nome_antigo_e_adotado() {
        let base = tempfile::tempdir().unwrap();
        let cofre = Path::new("cofres/notas");
        let pasta = base.path().join("rustidian").join("workspaces");
        std::fs::create_dir_all(&pasta).unwrap();
        let antigo = pasta.join(format!("{}.json", chave_antiga(cofre)));
        std::fs::write(&antigo, "guardado").unwrap();
        let novo = state_file_in(base.path(), cofre, "workspaces", "json");
        assert_eq!(novo, pasta.join("e0c983bc5d664ea5.json"));
        assert_eq!(std::fs::read_to_string(&novo).unwrap(), "guardado");
        assert!(!antigo.exists());
        // Com o novo no lugar, um antigo que apareça depois não passa por cima.
        std::fs::write(&antigo, "velho").unwrap();
        state_file_in(base.path(), cofre, "workspaces", "json");
        assert_eq!(std::fs::read_to_string(&novo).unwrap(), "guardado");
    }

    /// A9: o arquivo da sync continua também no nome antigo, e vale o escrito por último.
    #[test]
    fn o_arquivo_da_sync_fica_nos_dois_nomes_e_vale_o_mais_recente() {
        let base = tempfile::tempdir().unwrap();
        let cofre = Path::new("cofres/notas");
        let pasta = base.path().join("rustidian").join("sync");
        std::fs::create_dir_all(&pasta).unwrap();
        let antigo = pasta.join(format!("{}.json", chave_antiga(cofre)));
        std::fs::write(&antigo, "conectado").unwrap();
        let perguntar = || state_file_in(base.path(), cofre, "sync", "json");
        let novo = perguntar();
        assert_eq!(novo, pasta.join("e0c983bc5d664ea5.json"));
        assert_eq!(std::fs::read_to_string(&novo).unwrap(), "conectado");
        assert_eq!(std::fs::read_to_string(&antigo).unwrap(), "conectado");
        assert_eq!(perguntar(), novo);
        // Trocado por inteiro (como `SyncConfig::save`) por um lado e depois pelo outro.
        let trocar = |alvo: &Path, texto: &str, segundos: u64| {
            let temporario = pasta.join("t");
            std::fs::write(&temporario, texto).unwrap();
            std::fs::File::options()
                .write(true)
                .open(&temporario)
                .unwrap()
                .set_modified(
                    std::time::SystemTime::now() + std::time::Duration::from_secs(segundos),
                )
                .unwrap();
            std::fs::rename(&temporario, alvo).unwrap();
        };
        trocar(&antigo, "a versão antiga desconectou", 60);
        assert_eq!(perguntar(), antigo);
        trocar(&novo, "a nova conectou de novo", 120);
        assert_eq!(perguntar(), novo);
        // Sem o antigo (desconectado pela versão antiga), o novo segue.
        std::fs::remove_file(&antigo).unwrap();
        assert_eq!(perguntar(), novo);
        assert_eq!(
            super::state_file_names(&novo, cofre),
            [novo.clone(), antigo.clone()]
        );
        let fora = pasta.join("sync.json");
        assert_eq!(
            super::state_file_names(&fora, cofre),
            std::slice::from_ref(&fora)
        );
    }

    #[test]
    fn a_name_that_would_read_as_something_else_keeps_its_md() {
        for (path, link) in [
            ("Plano.md", "Plano"),
            ("Pasta/Plano.md", "Pasta/Plano"),
            ("v1.2.md", "v1.2"),
            ("Reunião [2026].md", "Reunião [2026].md"),
            ("[2026] Reunião.md", "[2026] Reunião"),
            ("Node.js.md", "Node.js.md"),
            ("Pasta/Node.js.md", "Pasta/Node.js.md"),
            ("Foto.png.md", "Foto.png.md"),
        ] {
            assert_eq!(wiki_destination(Path::new(path)), link, "{path}");
        }
    }

    #[test]
    fn renaming_selects_the_name_without_folders_or_extension() {
        let selected = |path: &str, folder: bool| {
            let range = rename_selection(path, folder);
            path.chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>()
        };
        assert_eq!(selected("Plano.md", false), "Plano");
        assert_eq!(selected("Ações/Reunião.final.md", false), "Reunião.final");
        assert_eq!(selected("Pasta.v2/Sem ponto", false), "Sem ponto");
        assert_eq!(selected("Pasta/.oculto", false), ".oculto");
        assert_eq!(selected("Pasta/Sub.v2", true), "Pasta/Sub.v2");
    }

    #[test]
    fn o_cabecalho_mostra_nota_e_quadro_sem_extensao() {
        assert_eq!(header_path(Path::new("Pasta/Plano.canvas")), "Pasta/Plano");
        assert_eq!(header_path(Path::new("Plano.md")), "Plano");
        assert_eq!(header_path(Path::new("img/foto.png")), "img/foto.png");
    }

    #[test]
    fn windows_paths_become_file_uris_without_the_verbatim_prefix() {
        for (path, uri) in [
            (
                r"\\?\C:\Users\me\record #1.json",
                "file:///C:/Users/me/record%20%231.json",
            ),
            (r"C:\Users\me\a.json", "file:///C:/Users/me/a.json"),
            (
                r"\\?\D:\Notas (x)\é.pdf",
                "file:///D:/Notas%20%28x%29/%C3%A9.pdf",
            ),
            (r"\\?\UNC\srv\share\a b.pdf", "file://srv/share/a%20b.pdf"),
            (r"\\srv\share\a.pdf", "file://srv/share/a.pdf"),
        ] {
            assert_eq!(windows_file_uri(path), uri, "{path}");
            assert!(!uri.contains("%3F"));
        }
    }
}
