//! Desenhos do Excalidraw (`.excalidraw.md` do plugin do Obsidian e `.excalidraw` puro), plano
//! `docs/bruno/EXCALIDRAW-PLANO.md`. A leitura detecta o arquivo, parte o texto em pedaços com as
//! faixas de bytes de cada um, descomprime o LZ-String e monta a cena em memória; `desenho` vira a
//! cena em primitivas, `vista` pinta e `svg`/`exportar` exportam. `escrita` edita a cena e produz
//! o texto novo do arquivo; `editor` é a edição na tela, que entrega esse texto ao documento da
//! aba ao fim de cada gesto (o salvar de sempre grava). O SVG que o dono pede vai num arquivo
//! `.svg` escolhido por ele.
//!
//! A régua é o arquivo do dono: o `original` nunca é alterado e o JSON de cada elemento fica
//! guardado como veio (`bruto`), com as chaves na mesma ordem, para a escrita devolver ao
//! Obsidian o que ele entregou.

/// O texto de uma amostra de `tests/fixtures/excalidraw/` (só nos testes). Os fins de linha das
/// amostras são preservados pelo `.gitattributes` da pasta: o CRLF é parte do que se testa.
#[cfg(test)]
macro_rules! amostra {
    ($nome:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/excalidraw/",
            $nome
        ))
    };
}

/// A biblioteca de formas do cofre.
#[cfg_attr(not(feature = "desktop"), allow(dead_code))]
mod biblioteca;
/// A busca de texto dentro do desenho.
#[cfg(feature = "desktop")]
mod busca;
pub mod cena;
pub mod desenho;
/// A edição na aba de desenho: ferramentas, gestos e teclado.
#[cfg(feature = "desktop")]
mod editor;
pub mod envelope;
pub mod escrita;
/// Exportar o desenho para um arquivo escolhido pelo dono (diálogo do sistema): coisa de tela.
#[cfg(feature = "desktop")]
pub mod exportar;
#[cfg(feature = "desktop")]
mod icones;
/// Onde as pontas das setas presas encostam.
mod ligacoes;
pub mod lz;
pub mod secoes;
pub mod svg;
/// A aba de desenho e o desenho embutido numa nota.
#[cfg(feature = "desktop")]
pub mod vista;

pub use cena::{Cena, Elemento, Geometria};
pub use envelope::{Envelope, EstiloJson, Faixa, FimDeLinha, TipoBloco};
pub use escrita::{CaixaNova, CenaEditavel, ErroEscrita, TextoMedido, desenho_novo, texto_novo};
pub use lz::{comprimir_base64, descomprimir_base64};
pub use secoes::{ArquivoEmbutido, TextoDaSecao, ler_arquivos, ler_links, ler_textos};

use crate::vault::Vault;
use std::borrow::Cow;
use std::fmt;
use std::path::{Path, PathBuf};

/// A nota se mostra como desenho: é Markdown (ou `.excalidraw` puro) e o nome ou o frontmatter
/// dizem que é um desenho. Uma imagem, um quadro ou um texto qualquer não contam.
pub fn e_nota_de_desenho(caminho: &Path, texto: &str) -> bool {
    (crate::vault::is_markdown(caminho) || nome_de_desenho_puro(caminho))
        && e_desenho(caminho, texto)
}

/// O desenho que o alvo de um `![[alvo]]` aponta, visto de `de`; `None` se não é um desenho (ou
/// não existe).
pub fn resolver_desenho(vault: &Vault, de: &Path, alvo: &str) -> Option<PathBuf> {
    let nome = alvo.split('|').next()?.split('#').next()?.trim();
    if nome.is_empty() || nome.contains("://") {
        return None;
    }
    let caminho = vault.resolve(de, nome)?;
    let nota = vault.note(&caminho)?;
    e_nota_de_desenho(&caminho, &nota.text).then_some(caminho)
}

/// O texto sem o miolo do bloco `## Drawing` (o comprimido é lixo para a busca). O que não é
/// desenho, ou não deu para partir, volta como veio.
pub fn texto_sem_desenho<'a>(caminho: &Path, texto: &'a str) -> Cow<'a, str> {
    if !pode_ser_desenho(caminho, texto)
        || !e_nota_de_desenho(caminho, texto)
        || nome_de_desenho_puro(caminho)
    {
        return Cow::Borrowed(texto);
    }
    match Envelope::ler(texto) {
        Ok(envelope) => Cow::Owned(format!(
            "{}{}",
            &texto[..envelope.bloco.start],
            &texto[envelope.bloco.end..]
        )),
        Err(_) => Cow::Borrowed(texto),
    }
}

/// Falso só quando não há como ser desenho: nem o nome, nem um frontmatter. A busca pergunta isto
/// de cada nota, sem desmontar o caminho. O texto pode vir em minúsculas: o `---` não muda.
pub(crate) fn pode_ser_desenho(caminho: &Path, texto: &str) -> bool {
    let fim = caminho.as_os_str().as_encoded_bytes();
    crate::fold::ends_with(fim, ".excalidraw.md")
        || crate::fold::ends_with(fim, ".excalidraw")
        || faixa_do_frontmatter(texto).is_some()
}

/// Tudo o que pode dar errado ao ler um desenho. Nunca vira `panic`: a tela mostra a mensagem e
/// deixa abrir o arquivo como Markdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroDesenho {
    /// Não há `## Drawing` seguido de um bloco `json` ou `compressed-json`.
    SemBloco,
    /// O bloco abre, mas a cerca de fechamento nunca vem.
    BlocoSemFim,
    /// O comprimido tem caractere fora do alfabeto, fluxo truncado ou código impossível.
    ComprimidoInvalido,
    /// O texto descomprimido é UTF-16 com metade de par substituto (possível no JavaScript e
    /// impossível numa `String`).
    TextoInvalido,
    /// O JSON não é um JSON válido (o detalhe é a explicação curta).
    JsonInvalido(String),
    /// O JSON não tem `elements`, ou `elements` não é uma lista.
    SemElementos,
    /// O desenho descomprimido passa do limite de segurança.
    Grande,
}

impl fmt::Display for ErroDesenho {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SemBloco => {
                f.write_str("Este arquivo não tem o bloco \"Drawing\" do Excalidraw.")
            }
            Self::BlocoSemFim => f.write_str("O bloco do desenho não foi fechado."),
            Self::ComprimidoInvalido => {
                f.write_str("Os dados comprimidos do desenho estão corrompidos.")
            }
            Self::TextoInvalido => f.write_str("O desenho tem um texto que não é Unicode válido."),
            Self::JsonInvalido(detalhe) => {
                write!(f, "O desenho não é um JSON válido: {detalhe}")
            }
            Self::SemElementos => f.write_str("O desenho não tem a lista \"elements\"."),
            Self::Grande => f.write_str("O desenho é grande demais para abrir com segurança."),
        }
    }
}

impl std::error::Error for ErroDesenho {}

/// Como o plugin mostra os textos: `parsed` e `locked` interpretam os links (`[[a|b]]` aparece
/// como "b"); qualquer outro valor mostra o texto cru, com a marcação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoTexto {
    Interpretado,
    Cru,
}

/// Verdadeiro se o arquivo é um desenho do Excalidraw: o nome termina em `.excalidraw.md` ou
/// `.excalidraw`, ou o frontmatter (a primeira linha do arquivo é `---`) tem a chave
/// `excalidraw-plugin`, qualquer que seja o nome. A chave no corpo da nota não conta.
pub fn e_desenho(caminho: &Path, texto: &str) -> bool {
    nome_de_desenho(caminho) || chave_do_frontmatter(texto, "excalidraw-plugin").is_some()
}

/// `excalidraw-open-md: true` no frontmatter: o dono pediu para abrir este desenho como texto.
pub fn abrir_como_markdown(texto: &str) -> bool {
    chave_do_frontmatter(texto, "excalidraw-open-md")
        .is_some_and(|valor| valor.eq_ignore_ascii_case("true"))
}

/// O modo de texto do arquivo. Sem a chave `excalidraw-plugin` (desenho reconhecido só pelo
/// nome) vale `Interpretado`, o padrão do plugin **[S]**.
pub fn modo_texto(texto: &str) -> ModoTexto {
    match chave_do_frontmatter(texto, "excalidraw-plugin") {
        Some(valor) if !matches!(valor.as_str(), "parsed" | "locked") => ModoTexto::Cru,
        _ => ModoTexto::Interpretado,
    }
}

/// O nome termina em `.excalidraw.md` (o plugin) ou `.excalidraw` (o formato antigo, JSON puro).
pub(crate) fn nome_de_desenho(caminho: &Path) -> bool {
    crate::fold::name_ends_with(caminho, ".excalidraw.md")
        || crate::fold::name_ends_with(caminho, ".excalidraw")
}

/// O desenho antigo, só JSON, sem frontmatter nem seções (termina em `.excalidraw`, não `.md`).
pub fn nome_de_desenho_puro(caminho: &Path) -> bool {
    caminho.file_name().is_some_and(|nome| {
        nome.to_string_lossy()
            .to_ascii_lowercase()
            .ends_with(".excalidraw")
    })
}

/// A faixa de bytes do corpo do frontmatter (entre a linha `---` de abertura, que tem de ser a
/// primeira do arquivo, e a próxima linha `---`). Aceita BOM no começo e CRLF.
pub(crate) fn faixa_do_frontmatter(texto: &str) -> Option<Faixa> {
    let comeco = if texto.starts_with('\u{feff}') { 3 } else { 0 };
    let mut linhas = texto[comeco..].split_inclusive('\n');
    let primeira = linhas.next()?;
    if primeira.trim_end() != "---" {
        return None;
    }
    let corpo_ini = comeco + primeira.len();
    let mut posicao = corpo_ini;
    for linha in linhas {
        if linha.trim_end() == "---" {
            return Some(corpo_ini..posicao);
        }
        posicao += linha.len();
    }
    None
}

/// O valor (sem aspas) da chave de primeiro nível do frontmatter, se existir. Uma chave sem valor
/// devolve o texto vazio.
fn chave_do_frontmatter(texto: &str, chave: &str) -> Option<String> {
    let corpo = &texto[faixa_do_frontmatter(texto)?];
    corpo.lines().find_map(|linha| {
        let resto = linha.strip_prefix(chave)?.trim_start();
        let valor = resto.strip_prefix(':')?.trim();
        let valor = valor
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .or_else(|| valor.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
            .unwrap_or(valor);
        Some(valor.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Junta as linhas com `\n` (os arquivos-fonte podem virar CRLF no checkout do Windows, então
    /// nenhum teste usa literal de várias linhas).
    fn doc(linhas: &[&str]) -> String {
        let mut texto = linhas.join("\n");
        texto.push('\n');
        texto
    }

    fn caminho(nome: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(nome)
    }

    #[test]
    fn detecta_por_nome_e_por_frontmatter() {
        // Pelo nome, mesmo vazio ou sem a chave.
        assert!(e_desenho(&caminho("Desenhos/Plano.excalidraw.md"), ""));
        assert!(e_desenho(&caminho("Plano.EXCALIDRAW.MD"), "# Nota comum\n"));
        assert!(e_desenho(&caminho("antigo.excalidraw"), "{}"));
        // Pela chave do frontmatter, com qualquer nome.
        let com_chave = doc(&[
            "---",
            "excalidraw-plugin: parsed",
            "tags: [excalidraw]",
            "---",
            "texto",
        ]);
        assert!(e_desenho(&caminho("Nota.md"), &com_chave));
        // Chave sem valor também é a chave.
        assert!(e_desenho(
            &caminho("Nota.md"),
            &doc(&["---", "excalidraw-plugin:", "---"])
        ));
        // Nota comum, nome parecido.
        assert!(!e_desenho(&caminho("Nota.md"), "# Nota\n"));
        assert!(!e_desenho(&caminho("excalidraw.md"), "# Nota\n"));
        assert!(!e_desenho(&caminho("Nota.excalidraw.txt"), "# Nota\n"));
        assert!(!e_desenho(
            &caminho("Nota.md"),
            &doc(&["---", "tags: [x]", "---"])
        ));
    }

    #[test]
    fn chave_fora_do_frontmatter_nao_conta() {
        // No corpo da nota.
        let no_corpo = doc(&["# Título", "", "excalidraw-plugin: parsed", "texto"]);
        assert!(!e_desenho(&caminho("Nota.md"), &no_corpo));
        // Depois do frontmatter, num segundo bloco `---`.
        let depois = doc(&[
            "---",
            "tags: [x]",
            "---",
            "",
            "---",
            "excalidraw-plugin: parsed",
            "---",
        ]);
        assert!(!e_desenho(&caminho("Nota.md"), &depois));
        // O frontmatter não começa na primeira linha.
        let adiante = doc(&["", "---", "excalidraw-plugin: parsed", "---"]);
        assert!(!e_desenho(&caminho("Nota.md"), &adiante));
        // Frontmatter que nunca fecha: não é frontmatter.
        let aberto = doc(&["---", "excalidraw-plugin: parsed", "texto"]);
        assert!(!e_desenho(&caminho("Nota.md"), &aberto));
        // Chave indentada (valor de outra chave) e chave com nome parecido.
        let indentada = doc(&["---", "outra:", "  excalidraw-plugin: parsed", "---"]);
        assert!(!e_desenho(&caminho("Nota.md"), &indentada));
        let parecida = doc(&["---", "excalidraw-plugins: parsed", "---"]);
        assert!(!e_desenho(&caminho("Nota.md"), &parecida));
    }

    #[test]
    fn frontmatter_com_bom_e_crlf() {
        let com_bom =
            "\u{feff}---\r\nexcalidraw-plugin: parsed\r\ntags: [excalidraw]\r\n---\r\ncorpo\r\n";
        assert!(e_desenho(&caminho("Nota.md"), com_bom));
        assert_eq!(modo_texto(com_bom), ModoTexto::Interpretado);
        let faixa = faixa_do_frontmatter(com_bom).unwrap();
        assert_eq!(
            &com_bom[faixa],
            "excalidraw-plugin: parsed\r\ntags: [excalidraw]\r\n"
        );
        let cru = "\u{feff}---\r\nexcalidraw-plugin: raw\r\nexcalidraw-open-md: true\r\n---\r\n";
        assert_eq!(modo_texto(cru), ModoTexto::Cru);
        assert!(abrir_como_markdown(cru));
        // Espaços perdidos no fim das linhas de `---`.
        assert!(e_desenho(
            &caminho("Nota.md"),
            "---  \r\nexcalidraw-plugin: parsed\r\n--- \r\n"
        ));
    }

    #[test]
    fn modo_parsed_locked_e_raw() {
        let com = |valor: &str| doc(&["---", &format!("excalidraw-plugin: {valor}"), "---"]);
        assert_eq!(modo_texto(&com("parsed")), ModoTexto::Interpretado);
        assert_eq!(modo_texto(&com("locked")), ModoTexto::Interpretado);
        assert_eq!(modo_texto(&com("raw")), ModoTexto::Cru);
        assert_eq!(modo_texto(&com("\"raw\"")), ModoTexto::Cru);
        assert_eq!(modo_texto(&com("\"parsed\"")), ModoTexto::Interpretado);
        assert_eq!(modo_texto(&com("qualquer-coisa")), ModoTexto::Cru);
        // Sem a chave (desenho reconhecido pelo nome) ou sem frontmatter: o padrão do plugin.
        assert_eq!(modo_texto("# Nota\n"), ModoTexto::Interpretado);
        assert_eq!(
            modo_texto(&doc(&["---", "tags: [x]", "---"])),
            ModoTexto::Interpretado
        );
    }

    #[test]
    fn open_md_verdadeiro_e_falso() {
        let com = |valor: &str| {
            doc(&[
                "---",
                "excalidraw-plugin: parsed",
                &format!("excalidraw-open-md: {valor}"),
                "---",
            ])
        };
        assert!(abrir_como_markdown(&com("true")));
        assert!(abrir_como_markdown(&com("True")));
        assert!(abrir_como_markdown(&com("\"true\"")));
        assert!(!abrir_como_markdown(&com("false")));
        assert!(!abrir_como_markdown(&com("")));
        assert!(!abrir_como_markdown(&com("sim")));
        assert!(!abrir_como_markdown(&doc(&[
            "---",
            "excalidraw-plugin: parsed",
            "---"
        ])));
        assert!(!abrir_como_markdown("excalidraw-open-md: true\n"));
    }

    #[test]
    fn texto_para_busca_sem_o_bloco_do_desenho() {
        let original = amostra!("minimo-json.excalidraw.md");
        let limpo = texto_sem_desenho(&caminho("Plano.excalidraw.md"), original);
        assert!(!limpo.contains("\"elements\""));
        assert!(limpo.contains("## Text Elements") && limpo.contains("## Drawing"));
        // Nota comum e desenho quebrado voltam como vieram.
        let nota = "# Nota\n```json\n{\"elements\":[]}\n```\n";
        assert_eq!(texto_sem_desenho(&caminho("Nota.md"), nota), nota);
        let quebrado = amostra!("bloco-aberto.excalidraw.md");
        assert_eq!(
            texto_sem_desenho(&caminho("X.excalidraw.md"), quebrado),
            quebrado
        );
        // Só Markdown (e o `.excalidraw` puro) é nota de desenho.
        assert!(!e_nota_de_desenho(&caminho("Quadro.canvas"), original));
        assert!(e_nota_de_desenho(&caminho("Nota.md"), original));
    }
}
