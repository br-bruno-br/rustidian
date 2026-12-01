//! Desenhos do Excalidraw (`.excalidraw.md` do plugin do Obsidian e `.excalidraw` puro): a parte
//! sem tela. Aqui fica só a leitura (fatia 9a do plano `docs/bruno/EXCALIDRAW-PLANO.md`): detectar
//! o arquivo, partir o texto em pedaços com as faixas de bytes de cada um, descomprimir o
//! LZ-String e montar a cena em memória. **Nada aqui grava em disco.**
//!
//! A régua é o arquivo do dono: o `original` nunca é alterado e o JSON de cada elemento fica
//! guardado como veio (`bruto`), com as chaves na mesma ordem, para a escrita das fatias
//! seguintes devolver ao Obsidian o que ele entregou.

pub mod lz;
pub mod secoes;

pub use lz::descomprimir_base64;
pub use secoes::{ArquivoEmbutido, TextoDaSecao, ler_arquivos, ler_links, ler_textos};

use std::fmt;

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

