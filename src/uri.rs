//! Links `obsidian://open?…` e `rustidian://open?…` (a mesma forma nos dois) e caminhos absolutos
//! escritos num link. Só trata o texto, sem tocar o disco: quem confere se o arquivo existe no
//! cofre, e o abre, é o app.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// `file=`: caminho (ou nome curto) dentro do cofre, sempre com `/`.
    File(String),
    /// `path=`: caminho absoluto no disco.
    Path(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub vault: Option<String>,
    /// `None` só quando o link nomeia apenas o cofre.
    pub target: Option<Target>,
    pub heading: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Outro esquema, ou uma ação que não é `open`.
    Unsupported,
    NoFile,
    /// `..`, caminho absoluto em `file=` ou relativo em `path=`.
    Outside,
    Encoding,
}

impl Error {
    /// A chave do texto em `i18n::t`.
    pub fn message_key(self) -> &'static str {
        match self {
            Error::Unsupported => "Only obsidian://open and rustidian://open links are supported.",
            Error::NoFile => "This link does not name a file.",
            Error::Outside => "This link points outside the vault.",
            Error::Encoding => "This link has invalid encoding.",
        }
    }
}

fn strip_scheme<'a>(text: &'a str, scheme: &str) -> Option<&'a str> {
    text.get(..scheme.len())?
        .eq_ignore_ascii_case(scheme)
        .then(|| &text[scheme.len()..])
}

/// Se o texto é um link que abre aqui dentro.
pub fn is_app_uri(text: &str) -> bool {
    strip_scheme(text, "obsidian://").is_some() || is_rustidian_uri(text)
}

/// Só o esquema do próprio app: o único que o sistema pode entregar como argumento.
pub fn is_rustidian_uri(text: &str) -> bool {
    strip_scheme(text, "rustidian://").is_some()
}

/// `C:\…` ou `C:/…`: a letra da unidade não é um esquema de URL.
pub fn is_drive_path(text: &str) -> bool {
    matches!(text.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic())
}

/// Separa `Nota#Título`. Vale o `.md#`; sem ele, só o último trecho do caminho é olhado (uma pasta
/// pode ter `#` no nome) e um nome terminado em `.md` é todo ele o arquivo (`C# dicas.md`).
pub fn split_heading(text: &str) -> (&str, Option<&str>) {
    // `to_ascii_lowercase` não muda o tamanho de nada: as posições valem no texto original.
    let lower = text.to_ascii_lowercase();
    let at = lower.find(".md#").map(|at| at + 3).or_else(|| {
        let start = text.rfind(['/', '\\']).map_or(0, |at| at + 1);
        if lower.ends_with(".md") {
            None
        } else {
            text[start..].find('#').map(|at| start + at)
        }
    });
    match at {
        Some(at) => (
            &text[..at],
            Some(&text[at + 1..]).filter(|heading| !heading.is_empty()),
        ),
        None => (text, None),
    }
}

fn has_parent(path: &str) -> bool {
    path.split(['/', '\\']).any(|part| part == "..")
}

fn decode(value: &str) -> Result<String, Error> {
    crate::paths::decode(value)
        .filter(|value| !value.chars().any(char::is_control))
        .ok_or(Error::Encoding)
}

/// `obsidian://open?vault=Nome&file=caminho` ou `…?path=absoluto`, com `#Título` ou `heading=`.
/// `path=` vale mais que `file=`, como no Obsidian.
pub fn parse(text: &str) -> Result<Request, Error> {
    let text = text.trim();
    let rest = strip_scheme(text, "obsidian://")
        .or_else(|| strip_scheme(text, "rustidian://"))
        .ok_or(Error::Unsupported)?;
    let (rest, fragment) = match rest.split_once('#') {
        Some((rest, fragment)) => (rest, Some(fragment)),
        None => (rest, None),
    };
    let (action, query) = rest.split_once('?').unwrap_or((rest, ""));
    if !action.trim_end_matches('/').eq_ignore_ascii_case("open") {
        return Err(Error::Unsupported);
    }
    let (mut vault, mut file, mut path, mut heading) = (None, None, None, None);
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = decode(value)?;
        if value.is_empty() {
            continue;
        }
        match key {
            "vault" => vault = Some(value),
            "file" => file = Some(value),
            "path" => path = Some(value),
            "heading" => heading = Some(value),
            _ => {}
        }
    }
    if heading.is_none() {
        heading = match fragment {
            Some(fragment) => Some(decode(fragment)?).filter(|value| !value.is_empty()),
            None => None,
        };
    }
    let target = if let Some(path) = path {
        let (name, title) = split_heading(&path);
        let absolute = is_drive_path(name) || name.starts_with('/') || name.starts_with(r"\\");
        if !absolute || has_parent(name) {
            return Err(Error::Outside);
        }
        heading = heading.or_else(|| title.map(str::to_owned));
        Some(Target::Path(name.to_owned()))
    } else if let Some(file) = file {
        let (name, title) = split_heading(&file);
        let name = name.replace('\\', "/");
        if name.starts_with('/') || is_drive_path(&name) || has_parent(&name) {
            return Err(Error::Outside);
        }
        if name.is_empty() {
            return Err(Error::NoFile);
        }
        heading = heading.or_else(|| title.map(str::to_owned));
        Some(Target::File(name))
    } else {
        None
    };
    if target.is_none() && vault.is_none() {
        return Err(Error::NoFile);
    }
    Ok(Request {
        vault,
        target,
        heading,
    })
}

/// O que sobra de `address` abaixo de `root`, comparando só o texto: um endereço de fora do cofre
/// (ou de outro servidor de rede) nem chega a ser consultado. No Windows não distingue maiúsculas.
pub fn inside(root: &Path, address: &str) -> Option<PathBuf> {
    fn parts(text: &str) -> (bool, Vec<&str>) {
        let (network, rest) = if let Some(rest) = text.strip_prefix("//?/UNC/") {
            (true, rest)
        } else if let Some(rest) = text.strip_prefix("//?/") {
            (false, rest)
        } else if let Some(rest) = text.strip_prefix("//") {
            (true, rest)
        } else {
            (false, text)
        };
        let parts = rest
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect();
        (network, parts)
    }
    let root = root.to_str()?.replace('\\', "/");
    let address = address.replace('\\', "/");
    let ((root_network, root), (network, address)) = (parts(&root), parts(&address));
    if network != root_network || address.len() <= root.len() || address.contains(&"..") {
        return None;
    }
    let same = |a: &str, b: &str| {
        if cfg!(windows) {
            a.to_lowercase() == b.to_lowercase()
        } else {
            a == b
        }
    };
    root.iter()
        .zip(&address)
        .all(|(a, b)| same(a, b))
        .then(|| address[root.len()..].iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> Option<Target> {
        Some(Target::File(name.into()))
    }

    #[test]
    fn open_com_cofre_e_arquivo_decodifica_os_dois() {
        let request = parse("obsidian://open?vault=Meu%20Cofre&file=Notas%2FReuni%C3%A3o").unwrap();
        assert_eq!(request.vault.as_deref(), Some("Meu Cofre"));
        assert_eq!(request.target, file("Notas/Reunião"));
        assert_eq!(request.heading, None);
        let ours = parse("RUSTIDIAN://open/?file=C%2B%2B+e+mais.md").unwrap();
        assert_eq!(ours.target, file("C+++e+mais.md"), "o + fica como está");
    }

    #[test]
    fn o_titulo_vem_do_heading_do_cerquilha_ou_do_arquivo() {
        for uri in [
            "obsidian://open?file=Nota%23Meu%20t%C3%ADtulo",
            "obsidian://open?file=Nota#Meu%20t%C3%ADtulo",
            "obsidian://open?file=Nota&heading=Meu%20t%C3%ADtulo",
        ] {
            let request = parse(uri).unwrap();
            assert_eq!(request.target, file("Nota"), "{uri}");
            assert_eq!(request.heading.as_deref(), Some("Meu título"), "{uri}");
        }
        assert_eq!(split_heading("a.md#X/Y"), ("a.md", Some("X/Y")));
        assert_eq!(split_heading("C#/nota.md"), ("C#/nota.md", None));
        assert_eq!(
            split_heading("Pasta/C# dicas.md"),
            ("Pasta/C# dicas.md", None)
        );
        assert_eq!(split_heading("Nota#^bloco"), ("Nota", Some("^bloco")));
    }

    #[test]
    fn path_absoluto_vale_mais_que_o_arquivo() {
        let request = parse("obsidian://open?path=C%3A%5Ccofre%5Ca.md&file=outra").unwrap();
        assert_eq!(request.target, Some(Target::Path(r"C:\cofre\a.md".into())));
        let unix = parse("obsidian://open?path=%2Fhome%2Fa.md%23T").unwrap();
        assert_eq!(unix.target, Some(Target::Path("/home/a.md".into())));
        assert_eq!(unix.heading.as_deref(), Some("T"));
    }

    #[test]
    fn o_que_sai_do_cofre_ou_nao_e_open_e_recusado() {
        for uri in [
            "obsidian://open?file=..%2Ffora",
            "obsidian://open?file=a%5C..%5C..%5Cfora",
            "obsidian://open?file=%2Fetc%2Fpasswd",
            "obsidian://open?file=C%3A%2Ffora.md",
            "obsidian://open?path=relativo.md",
            "obsidian://open?path=C%3A%2Fcofre%2F..%2Ffora.md",
        ] {
            assert_eq!(parse(uri), Err(Error::Outside), "{uri}");
        }
        assert_eq!(
            parse("obsidian://new?file=Criada"),
            Err(Error::Unsupported),
            "um link nunca cria"
        );
        assert_eq!(parse("https://open?file=a"), Err(Error::Unsupported));
        assert_eq!(parse("obsidian://open"), Err(Error::NoFile));
        assert_eq!(parse("obsidian://open?file=%FF"), Err(Error::Encoding));
        assert_eq!(parse("obsidian://open?vault=X").unwrap().target, None);
    }

    #[test]
    fn a_letra_de_unidade_nao_e_esquema() {
        assert!(is_drive_path(r"C:\a.md"));
        assert!(is_drive_path("d:/a.md"));
        for other in ["https://x", "C:a.md", "obsidian://open", "ab:/x", ""] {
            assert!(!is_drive_path(other), "{other}");
        }
        assert!(is_app_uri("Obsidian://open?file=a"));
        assert!(!is_rustidian_uri("obsidian://open?file=a"));
    }

    #[test]
    fn inside_compara_o_texto_e_nunca_sai_da_raiz() {
        let root = Path::new(r"\\?\C:\Cofres\Meu");
        assert_eq!(
            inside(root, r"C:\Cofres\Meu\Notas\a.md"),
            Some(PathBuf::from_iter(["Notas", "a.md"]))
        );
        for outside in [
            r"C:\Cofres\Meu",
            r"C:\Cofres\Meu2\a.md",
            r"C:\Cofres\Meu\..\a.md",
            r"\\servidor\C:\Cofres\Meu\a.md",
            r"D:\Cofres\Meu\a.md",
        ] {
            assert_eq!(inside(root, outside), None, "{outside}");
        }
        assert_eq!(
            inside(root, "c:/cofres/meu/a.md").is_some(),
            cfg!(windows),
            "só o Windows ignora maiúsculas"
        );
    }
}
