//! Áudio embutido na Leitura (sem Dioxus; testa no Windows): achar o anexo no cofre, montar a
//! URL `/cofre-audio/...` que a WebView pede e responder a esse pedido (com `Range`).
//!
//! Segurança (o ponto central): a página só consegue ler áudio, de dentro do cofre, sem `..`,
//! sem pasta ou arquivo oculto (`.trash`, `.rustidian`...) e sem atalho (link simbólico) que
//! saia da raiz. Tudo isso é conferido em `caminho_da_url`, que é a única porta de entrada.

// Sem renderer (build de testes e do CI) só os testes usam o servidor de áudio.
#![cfg_attr(not(any(feature = "desktop", feature = "mobile")), allow(dead_code))]

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

pub const EXTENSOES_AUDIO: &[&str] = &[
    "webm", "ogg", "oga", "opus", "m4a", "mp3", "wav", "flac", "3gp",
];

/// O 1º segmento da URL que a WebView pede (nome do `use_asset_handler`).
pub const PREFIXO_URL: &str = "cofre-audio";

/// Mais que isto numa resposta só nunca é lido (memória do celular).
pub const MAX_RESPOSTA: u64 = 2 * 1024 * 1024;

/// Quantos itens do cofre olhar no máximo ao procurar um anexo pelo nome.
const MAX_VISTOS: usize = 50_000;
const MAX_NIVEIS: usize = 24;

fn extensao(nome: &str) -> Option<String> {
    let ultimo = nome.rsplit('/').next().unwrap_or(nome);
    let (_, ext) = ultimo.rsplit_once('.')?;
    Some(ext.to_ascii_lowercase())
}

/// `true` se o nome termina numa extensão de áudio (sem diferenciar maiúsculas).
pub fn eh_audio(nome: &str) -> bool {
    extensao(nome).is_some_and(|e| EXTENSOES_AUDIO.contains(&e.as_str()))
}

pub fn tipo_mime(nome: &str) -> &'static str {
    match extensao(nome).as_deref() {
        Some("webm") => "audio/webm",
        Some("ogg" | "oga" | "opus") => "audio/ogg",
        Some("m4a") => "audio/mp4",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("flac") => "audio/flac",
        Some("3gp") => "audio/3gpp",
        _ => "application/octet-stream",
    }
}

/// Junta `rel` à pasta `base` resolvendo `.` e `..`; `None` se sai da raiz ou ficou vazio.
fn juntar(base: &Path, rel: &str) -> Option<PathBuf> {
    let mut partes: Vec<String> = base
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    for p in rel.split(['/', '\\']) {
        match p {
            "" | "." => {}
            ".." => {
                partes.pop()?;
            }
            outro => partes.push(outro.to_string()),
        }
    }
    if partes.is_empty() {
        None
    } else {
        Some(partes.iter().collect())
    }
}

fn eh_arquivo_comum(raiz: &Path, rel: &Path) -> bool {
    fs::symlink_metadata(raiz.join(rel)).is_ok_and(|m| m.is_file())
}

fn oculto(nome: &str) -> bool {
    nome.starts_with('.')
}

fn tem_segmento_oculto(rel: &Path) -> bool {
    rel.components().any(|c| match c {
        Component::Normal(s) => oculto(&s.to_string_lossy()),
        _ => true,
    })
}

/// Acha o anexo como o Obsidian: 1) caminho relativo à raiz, exato; 2) o mesmo nome na pasta da
/// nota; 3) o primeiro arquivo com esse nome no cofre (ordem alfabética do caminho), ignorando
/// pastas ocultas e `.trash`. Devolve o caminho RELATIVO à raiz.
pub fn resolver_anexo(raiz: &Path, alvo: &str, pasta_da_nota: &Path) -> Option<PathBuf> {
    let alvo = alvo.trim();
    if alvo.is_empty() || alvo.starts_with('/') || alvo.starts_with('\\') {
        return None;
    }
    for base in [Path::new(""), pasta_da_nota] {
        if let Some(rel) = juntar(base, alvo)
            && !tem_segmento_oculto(&rel)
            && eh_arquivo_comum(raiz, &rel)
        {
            return Some(rel);
        }
    }
    // Só o nome (ou o fim do caminho): vale em qualquer pasta.
    let fim = alvo
        .replace('\\', "/")
        .trim_matches('/')
        .to_ascii_lowercase();
    if fim.is_empty()
        || fim
            .split('/')
            .any(|p| p == ".." || p == "." || p.is_empty())
    {
        return None;
    }
    let sufixo = format!("/{fim}");
    let mut achados: Vec<String> = Vec::new();
    let mut vistos = 0usize;
    let mut pilha: Vec<(PathBuf, String, usize)> = vec![(raiz.to_path_buf(), String::new(), 0)];
    while let Some((pasta, prefixo, nivel)) = pilha.pop() {
        let Ok(itens) = fs::read_dir(&pasta) else {
            continue;
        };
        for item in itens.flatten() {
            vistos += 1;
            if vistos > MAX_VISTOS {
                break;
            }
            let nome = item.file_name().to_string_lossy().into_owned();
            if oculto(&nome) {
                continue;
            }
            let Ok(tipo) = item.file_type() else {
                continue;
            };
            let rel = if prefixo.is_empty() {
                nome.clone()
            } else {
                format!("{prefixo}/{nome}")
            };
            if tipo.is_dir() {
                if nivel < MAX_NIVEIS {
                    pilha.push((item.path(), rel, nivel + 1));
                }
            } else if tipo.is_file() {
                let k = format!("/{}", rel.to_ascii_lowercase());
                if k.ends_with(&sufixo) {
                    achados.push(rel);
                }
            }
        }
    }
    achados.sort();
    achados.into_iter().next().map(|r| r.split('/').collect())
}

/// Codifica um segmento: só letras, números e `-_.~` passam crus (espaço, acento, `#`, `?` e
/// `%` viram `%XX` dos bytes UTF-8).
fn codificar(segmento: &str) -> String {
    let mut s = String::with_capacity(segmento.len());
    for b in segmento.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// A URL (só o caminho) que a página pede para tocar o anexo `relativo` (relativo à raiz).
pub fn url_do_audio(relativo: &Path) -> String {
    let segmentos: Vec<String> = relativo
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(codificar(&s.to_string_lossy())),
            _ => None,
        })
        .collect();
    format!("/{PREFIXO_URL}/{}", segmentos.join("/"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recusa {
    Vazio,
    Absoluto,
    /// `..`, `.`, segmento vazio, `\`, `:`, controle ou percentual que não é UTF-8.
    Invalido,
    Oculto,
    NaoEhAudio,
    ForaDaRaiz,
}

fn valor_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decodificar(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut saida = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let alto = valor_hex(*b.get(i + 1)?)?;
            let baixo = valor_hex(*b.get(i + 2)?)?;
            saida.push(alto * 16 + baixo);
            i += 3;
        } else {
            saida.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(saida).ok()
}

/// Traduz o que vem DEPOIS de `/cofre-audio/` (ainda com percentuais) no caminho real do
/// arquivo de áudio dentro de `raiz`. Se o arquivo existe, o caminho devolvido é o canônico
/// (já sem atalhos) e confirmado dentro da raiz; se não existe, devolve o caminho simples
/// (quem abre responde 404).
pub fn caminho_da_url(raiz: &Path, caminho_url: &str) -> Result<PathBuf, Recusa> {
    if caminho_url.is_empty() {
        return Err(Recusa::Vazio);
    }
    let decodificado = decodificar(caminho_url).ok_or(Recusa::Invalido)?;
    if decodificado.is_empty() {
        return Err(Recusa::Vazio);
    }
    if decodificado.starts_with('/') {
        return Err(Recusa::Absoluto);
    }
    let mut rel = PathBuf::new();
    for seg in decodificado.split('/') {
        if seg.is_empty()
            || seg == "."
            || seg == ".."
            || seg.contains(['\\', ':'])
            || seg.chars().any(char::is_control)
        {
            return Err(Recusa::Invalido);
        }
        if oculto(seg) {
            return Err(Recusa::Oculto);
        }
        rel.push(seg);
    }
    if !eh_audio(&decodificado) {
        return Err(Recusa::NaoEhAudio);
    }
    let simples = raiz.join(&rel);
    let Ok(canonico) = simples.canonicalize() else {
        // Não existe (ou não dá para abrir): 404 adiante, e nada é lido.
        return Ok(simples);
    };
    let raiz_canonica = raiz.canonicalize().map_err(|_| Recusa::ForaDaRaiz)?;
    if !canonico.starts_with(&raiz_canonica) {
        return Err(Recusa::ForaDaRaiz);
    }
    // Um atalho para dentro do cofre que cai numa pasta oculta também não vale.
    let dentro = canonico
        .strip_prefix(&raiz_canonica)
        .map_err(|_| Recusa::ForaDaRaiz)?;
    if tem_segmento_oculto(dentro) {
        return Err(Recusa::Oculto);
    }
    Ok(canonico)
}

/// Lê o cabeçalho `Range`. `Ok(None)` sem cabeçalho; `Ok(Some((inicio, fim)))` com `fim`
/// inclusivo e já dentro do arquivo; `Err` se for inválido ou cair fora do arquivo (416).
#[allow(clippy::result_unit_err)]
pub fn faixa(cabecalho: Option<&str>, tamanho: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(c) = cabecalho else {
        return Ok(None);
    };
    let c = c.trim();
    let spec = c.strip_prefix("bytes=").ok_or(())?.trim();
    if spec.contains(',') || tamanho == 0 {
        return Err(());
    }
    let (a, b) = spec.split_once('-').ok_or(())?;
    let (a, b) = (a.trim(), b.trim());
    let numero = |s: &str| -> Result<u64, ()> {
        if s.is_empty() || !s.bytes().all(|x| x.is_ascii_digit()) {
            return Err(());
        }
        s.parse::<u64>().map_err(|_| ())
    };
    let ultimo = tamanho - 1;
    if a.is_empty() {
        // "-n": os últimos n bytes.
        let n = numero(b)?;
        if n == 0 {
            return Err(());
        }
        return Ok(Some((tamanho.saturating_sub(n), ultimo)));
    }
    let inicio = numero(a)?;
    if inicio > ultimo {
        return Err(());
    }
    if b.is_empty() {
        return Ok(Some((inicio, ultimo)));
    }
    let fim = numero(b)?;
    if fim < inicio {
        return Err(());
    }
    Ok(Some((inicio, fim.min(ultimo))))
}

/// A resposta HTTP pronta (a tela só repassa à WebView).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resposta {
    pub status: u16,
    pub cabecalhos: Vec<(&'static str, String)>,
    pub corpo: Vec<u8>,
}

impl Resposta {
    fn sem_corpo(status: u16, extra: Vec<(&'static str, String)>) -> Self {
        let mut cabecalhos = vec![
            ("Content-Length", "0".to_string()),
            ("X-Content-Type-Options", "nosniff".to_string()),
        ];
        cabecalhos.extend(extra);
        Self {
            status,
            cabecalhos,
            corpo: Vec::new(),
        }
    }
}

/// Responde ao pedido de `/cofre-audio/<caminho_url>`. `range` é o valor do cabeçalho `Range`.
/// 200 (arquivo inteiro, até 2 MiB sem `Range`), 206 (faixa, até 2 MiB por resposta), 403
/// (caminho recusado), 404 (não existe) e 416 (faixa fora do arquivo).
pub fn servir(raiz: &Path, caminho_url: &str, range: Option<&str>) -> Resposta {
    let caminho = match caminho_da_url(raiz, caminho_url) {
        Ok(c) => c,
        Err(_) => return Resposta::sem_corpo(403, vec![]),
    };
    let Ok(mut arquivo) = File::open(&caminho) else {
        return Resposta::sem_corpo(404, vec![]);
    };
    let tamanho = match arquivo.metadata() {
        Ok(m) if m.is_file() => m.len(),
        _ => return Resposta::sem_corpo(404, vec![]),
    };
    let nome = caminho.to_string_lossy();
    let tipo = tipo_mime(&nome);
    let pedida = match faixa(range, tamanho) {
        Ok(f) => f,
        Err(()) => {
            return Resposta::sem_corpo(416, vec![("Content-Range", format!("bytes */{tamanho}"))]);
        }
    };
    let (status, inicio, fim) = match pedida {
        None if tamanho <= MAX_RESPOSTA => (200, 0, tamanho.saturating_sub(1)),
        None => (206, 0, MAX_RESPOSTA - 1),
        Some((a, b)) => (206, a, b.min(a + MAX_RESPOSTA - 1)),
    };
    let tamanho_corpo = if tamanho == 0 { 0 } else { fim - inicio + 1 };
    let mut corpo = vec![0u8; tamanho_corpo as usize];
    let lido = arquivo
        .seek(SeekFrom::Start(inicio))
        .and_then(|_| arquivo.read_exact(&mut corpo));
    if lido.is_err() {
        // Arquivo encolheu entre a conferência e a leitura: melhor 404 que bytes tortos.
        return Resposta::sem_corpo(404, vec![]);
    }
    let mut cabecalhos = vec![
        ("Content-Type", tipo.to_string()),
        ("Accept-Ranges", "bytes".to_string()),
        ("Content-Length", tamanho_corpo.to_string()),
        ("X-Content-Type-Options", "nosniff".to_string()),
    ];
    if status == 206 {
        cabecalhos.push(("Content-Range", format!("bytes {inicio}-{fim}/{tamanho}")));
    }
    Resposta {
        status,
        cabecalhos,
        corpo,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cofre() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn criar(raiz: &Path, rel: &str, bytes: &[u8]) {
        let p = raiz.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }

    #[test]
    fn extensoes_e_tipos() {
        assert!(eh_audio("a.webm") && eh_audio("Pasta/B.OGG") && eh_audio("c.3gp"));
        assert!(!eh_audio("a.png") && !eh_audio("webm") && !eh_audio("a.md") && !eh_audio(""));
        for e in EXTENSOES_AUDIO {
            assert!(eh_audio(&format!("x.{e}")), "{e}");
            assert!(tipo_mime(&format!("x.{e}")).starts_with("audio/"), "{e}");
        }
        assert_eq!(tipo_mime("a.webm"), "audio/webm");
        assert_eq!(tipo_mime("a.OGG"), "audio/ogg");
        assert_eq!(tipo_mime("a.oga"), "audio/ogg");
        assert_eq!(tipo_mime("a.opus"), "audio/ogg");
        assert_eq!(tipo_mime("a.m4a"), "audio/mp4");
        assert_eq!(tipo_mime("a.mp3"), "audio/mpeg");
        assert_eq!(tipo_mime("a.wav"), "audio/wav");
        assert_eq!(tipo_mime("a.flac"), "audio/flac");
        assert_eq!(tipo_mime("a.3gp"), "audio/3gpp");
    }

    #[test]
    fn resolver_pela_raiz_pela_pasta_da_nota_e_pelo_nome() {
        let t = cofre();
        let r = t.path();
        criar(r, "Anexos/a.webm", b"1");
        criar(r, "Notas/Anexos/a.webm", b"2");
        criar(r, "Notas/b.webm", b"3");
        criar(r, "Zeta/c.webm", b"4");
        criar(r, "Alfa/Fundo/c.webm", b"5");
        // 1) caminho exato a partir da raiz (vence o da pasta da nota).
        assert_eq!(
            resolver_anexo(r, "Anexos/a.webm", Path::new("Notas")),
            Some(PathBuf::from("Anexos/a.webm"))
        );
        // 2) mesmo nome na pasta da nota.
        assert_eq!(
            resolver_anexo(r, "b.webm", Path::new("Notas")),
            Some(PathBuf::from("Notas/b.webm"))
        );
        // 3) em qualquer lugar: o primeiro em ordem alfabética do caminho.
        assert_eq!(
            resolver_anexo(r, "c.webm", Path::new("Notas")),
            Some(PathBuf::from("Alfa/Fundo/c.webm"))
        );
        assert_eq!(resolver_anexo(r, "nao-tem.webm", Path::new("")), None);
        assert_eq!(resolver_anexo(r, "", Path::new("")), None);
        assert_eq!(resolver_anexo(r, "/a.webm", Path::new("")), None);
    }

    #[test]
    fn resolver_ignora_pastas_ocultas_e_lixeira() {
        let t = cofre();
        let r = t.path();
        criar(r, ".trash/a.webm", b"1");
        criar(r, ".rustidian/b.webm", b"2");
        criar(r, "Pasta/.oculta/c.webm", b"3");
        assert_eq!(resolver_anexo(r, "a.webm", Path::new("")), None);
        assert_eq!(resolver_anexo(r, "b.webm", Path::new("")), None);
        assert_eq!(resolver_anexo(r, "c.webm", Path::new("Pasta")), None);
        assert_eq!(resolver_anexo(r, ".trash/a.webm", Path::new("")), None);
        criar(r, "Z/a.webm", b"4");
        assert_eq!(
            resolver_anexo(r, "a.webm", Path::new("")),
            Some(PathBuf::from("Z/a.webm"))
        );
    }

    #[test]
    fn resolver_nao_sai_do_cofre_com_ponto_ponto() {
        let t = cofre();
        let r = t.path().join("cofre");
        fs::create_dir_all(&r).unwrap();
        fs::write(t.path().join("fora.webm"), b"x").unwrap();
        assert_eq!(resolver_anexo(&r, "../fora.webm", Path::new("")), None);
        assert_eq!(resolver_anexo(&r, "../../fora.webm", Path::new("A")), None);
    }

    #[test]
    fn url_ida_e_volta_com_espaco_e_acento() {
        let t = cofre();
        let r = t.path();
        criar(r, "Gravações/Reunião #1 (50%).webm", b"x");
        let rel = Path::new("Gravações").join("Reunião #1 (50%).webm");
        let url = url_do_audio(&rel);
        assert!(
            url.starts_with("/cofre-audio/Grava%C3%A7%C3%B5es/"),
            "{url}"
        );
        for c in [' ', '#', 'ç'] {
            assert!(!url.contains(c), "{url}");
        }
        // `?` não existe em nome de arquivo do Windows: só confere a codificação.
        assert_eq!(
            url_do_audio(Path::new("a?b#c.webm")),
            "/cofre-audio/a%3Fb%23c.webm"
        );
        let resto = url.strip_prefix("/cofre-audio/").unwrap();
        let caminho = caminho_da_url(r, resto).unwrap();
        assert_eq!(caminho, r.join(&rel).canonicalize().unwrap());
    }

    #[test]
    fn caminho_da_url_recusa_o_perigoso() {
        let t = cofre();
        let r = t.path();
        criar(r, "a.webm", b"x");
        criar(r, "n.md", b"x");
        criar(r, ".trash/a.webm", b"x");
        assert_eq!(caminho_da_url(r, ""), Err(Recusa::Vazio));
        assert_eq!(caminho_da_url(r, "%2Fetc%2Fa.webm"), Err(Recusa::Absoluto));
        assert_eq!(caminho_da_url(r, "/a.webm"), Err(Recusa::Absoluto));
        assert_eq!(caminho_da_url(r, "../a.webm"), Err(Recusa::Invalido));
        assert_eq!(caminho_da_url(r, "x/%2e%2e/a.webm"), Err(Recusa::Invalido));
        assert_eq!(caminho_da_url(r, "x/..%2fa.webm"), Err(Recusa::Invalido));
        assert_eq!(caminho_da_url(r, "x//a.webm"), Err(Recusa::Invalido));
        assert_eq!(caminho_da_url(r, "C:/a.webm"), Err(Recusa::Invalido));
        assert_eq!(caminho_da_url(r, "x%5Ca.webm"), Err(Recusa::Invalido));
        assert_eq!(caminho_da_url(r, "%FF.webm"), Err(Recusa::Invalido));
        assert_eq!(caminho_da_url(r, "%zz.webm"), Err(Recusa::Invalido));
        assert_eq!(caminho_da_url(r, ".trash/a.webm"), Err(Recusa::Oculto));
        assert_eq!(caminho_da_url(r, "%2Etrash/a.webm"), Err(Recusa::Oculto));
        assert_eq!(caminho_da_url(r, "n.md"), Err(Recusa::NaoEhAudio));
        assert_eq!(caminho_da_url(r, "a.webm.txt"), Err(Recusa::NaoEhAudio));
        assert!(caminho_da_url(r, "a.webm").is_ok());
        // Não existe: passa (vira 404 adiante).
        assert!(caminho_da_url(r, "nao.webm").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn caminho_da_url_recusa_atalho_que_sai_da_raiz() {
        let t = cofre();
        let r = t.path().join("cofre");
        fs::create_dir_all(&r).unwrap();
        fs::write(t.path().join("segredo.webm"), b"x").unwrap();
        std::os::unix::fs::symlink(t.path().join("segredo.webm"), r.join("atalho.webm")).unwrap();
        std::os::unix::fs::symlink(t.path(), r.join("pasta")).unwrap();
        assert_eq!(caminho_da_url(&r, "atalho.webm"), Err(Recusa::ForaDaRaiz));
        assert_eq!(
            caminho_da_url(&r, "pasta/segredo.webm"),
            Err(Recusa::ForaDaRaiz)
        );
    }

    /// No Windows nem sempre dá para criar atalho: aqui vale a lógica do prefixo, com um
    /// cofre irmão cujo nome começa igual (`cofre` x `cofre-outro`).
    #[test]
    fn prefixo_irmao_nao_conta_como_dentro() {
        let t = cofre();
        let r = t.path().join("cofre");
        fs::create_dir_all(&r).unwrap();
        let irmao = t.path().join("cofre-outro");
        fs::create_dir_all(&irmao).unwrap();
        let c = irmao.canonicalize().unwrap();
        assert!(!c.starts_with(r.canonicalize().unwrap()));
    }

    #[test]
    fn faixa_formatos() {
        assert_eq!(faixa(None, 100), Ok(None));
        assert_eq!(faixa(Some("bytes=0-9"), 100), Ok(Some((0, 9))));
        assert_eq!(faixa(Some("bytes=10-"), 100), Ok(Some((10, 99))));
        assert_eq!(faixa(Some("bytes=-10"), 100), Ok(Some((90, 99))));
        assert_eq!(faixa(Some("bytes=-500"), 100), Ok(Some((0, 99))));
        assert_eq!(faixa(Some("bytes=90-500"), 100), Ok(Some((90, 99))));
        assert_eq!(faixa(Some("bytes=99-99"), 100), Ok(Some((99, 99))));
        assert_eq!(faixa(Some(" bytes=0-0 "), 100), Ok(Some((0, 0))));
    }

    #[test]
    fn faixa_invalida_ou_fora() {
        for c in [
            "bytes=100-",
            "bytes=100-200",
            "bytes=5-2",
            "bytes=-0",
            "bytes=-",
            "bytes=",
            "bytes=a-b",
            "bytes=0-9,20-29",
            "items=0-9",
            "0-9",
            "bytes=0",
            "bytes=-1-2",
            "bytes=99999999999999999999-",
            "",
        ] {
            assert_eq!(faixa(Some(c), 100), Err(()), "{c:?}");
        }
        assert_eq!(faixa(Some("bytes=0-0"), 0), Err(()));
    }

    fn cab<'a>(r: &'a Resposta, nome: &str) -> Option<&'a str> {
        r.cabecalhos
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(nome))
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn servir_arquivo_pequeno_inteiro_e_faixas() {
        let t = cofre();
        let r = t.path();
        let dados: Vec<u8> = (0..=255u8).collect();
        criar(r, "Gravações/a b.webm", &dados);
        let u = "Grava%C3%A7%C3%B5es/a%20b.webm";
        let tudo = servir(r, u, None);
        assert_eq!(tudo.status, 200);
        assert_eq!(tudo.corpo, dados);
        assert_eq!(cab(&tudo, "Content-Type"), Some("audio/webm"));
        assert_eq!(cab(&tudo, "Accept-Ranges"), Some("bytes"));
        assert_eq!(cab(&tudo, "Content-Length"), Some("256"));
        let f = servir(r, u, Some("bytes=10-19"));
        assert_eq!(f.status, 206);
        assert_eq!(f.corpo, &dados[10..20]);
        assert_eq!(cab(&f, "Content-Range"), Some("bytes 10-19/256"));
        assert_eq!(cab(&f, "Content-Length"), Some("10"));
        let fim = servir(r, u, Some("bytes=-4"));
        assert_eq!(fim.corpo, &dados[252..]);
        assert_eq!(cab(&fim, "Content-Range"), Some("bytes 252-255/256"));
        let ruim = servir(r, u, Some("bytes=300-"));
        assert_eq!(ruim.status, 416);
        assert_eq!(cab(&ruim, "Content-Range"), Some("bytes */256"));
        assert_eq!(servir(r, "nao.webm", None).status, 404);
        assert_eq!(servir(r, "../x.webm", None).status, 403);
        assert_eq!(servir(r, "Grava%C3%A7%C3%B5es", None).status, 403);
    }

    #[test]
    fn servir_arquivo_grande_corta_em_2_mib() {
        let t = cofre();
        let r = t.path();
        let total = (MAX_RESPOSTA * 2 + 1000) as usize;
        let dados: Vec<u8> = (0..total).map(|i| (i % 251) as u8).collect();
        criar(r, "g.ogg", &dados);
        // Sem Range e grande: 206 com a 1ª fatia.
        let a = servir(r, "g.ogg", None);
        assert_eq!(a.status, 206);
        assert_eq!(a.corpo.len() as u64, MAX_RESPOSTA);
        assert_eq!(
            cab(&a, "Content-Range"),
            Some(format!("bytes 0-{}/{total}", MAX_RESPOSTA - 1).as_str())
        );
        // Faixa aberta no meio: cortada em 2 MiB, e lê do ponto certo.
        let b = servir(r, "g.ogg", Some("bytes=1000-"));
        assert_eq!(b.status, 206);
        assert_eq!(b.corpo.len() as u64, MAX_RESPOSTA);
        assert_eq!(b.corpo[0], dados[1000]);
        assert_eq!(cab(&b, "Content-Type"), Some("audio/ogg"));
        // Faixa até o fim.
        let c = servir(r, "g.ogg", Some("bytes=-100"));
        assert_eq!(c.corpo, &dados[total - 100..]);
    }

    #[test]
    fn servir_nao_entrega_o_que_nao_e_audio_nem_oculto() {
        let t = cofre();
        let r = t.path();
        criar(r, "n.md", b"segredo");
        criar(r, ".rustidian/token.webm", b"segredo");
        assert_eq!(servir(r, "n.md", None).status, 403);
        assert_eq!(servir(r, ".rustidian/token.webm", None).status, 403);
    }
}
