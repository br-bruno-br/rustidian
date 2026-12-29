//! O que a tela calculava a cada quadro a partir do texto (sumário, links de saída e de entrada,
//! contagem de palavras) fica guardado enquanto o que foi lido não muda. A comparação é com o
//! próprio texto, não com um resumo dele: muito mais barata que refazer a conta, e sem engano.
use super::*;
use rustidian::{structure::Heading, vault::LinkedMention};
use std::ops::Range;

/// O texto de cada aba aberta, com o caminho.
type OpenTexts = Vec<(PathBuf, String)>;

/// Um valor e o que o produziu.
pub(super) struct Memo<K, V> {
    last: Option<(K, V)>,
    /// Quantas vezes o valor foi calculado.
    #[cfg(test)]
    pub(super) runs: usize,
}

impl<K, V> Default for Memo<K, V> {
    fn default() -> Self {
        Self {
            last: None,
            #[cfg(test)]
            runs: 0,
        }
    }
}

impl<K, V: Clone> Memo<K, V> {
    /// O valor guardado, se `same` reconhece a chave dele; senão o que `make` calcular agora.
    pub(super) fn get(
        &mut self,
        same: impl FnOnce(&K) -> bool,
        make: impl FnOnce() -> (K, V),
    ) -> V {
        if let Some((key, value)) = &self.last
            && same(key)
        {
            return value.clone();
        }
        #[cfg(test)]
        {
            self.runs += 1;
        }
        let (key, value) = make();
        self.last = Some((key, value.clone()));
        value
    }
}

#[derive(Default)]
pub(super) struct Memos {
    outline: Memo<String, Vec<Heading>>,
    /// Caminho, revisão do cofre e texto.
    outgoing: Memo<(PathBuf, u64, String), Vec<String>>,
    /// Caminho, revisão do cofre e o texto de cada aba.
    backlinks: Memo<(PathBuf, u64, OpenTexts), Vec<LinkedMention>>,
    /// Palavras e caracteres do texto da barra de status.
    counts: Memo<String, (usize, usize)>,
    /// O mesmo para o trecho selecionado: o texto e a faixa em caracteres.
    selection: Memo<(String, Range<usize>), (usize, usize)>,
}

fn count(text: &str) -> (usize, usize) {
    (
        crate::word_goal::contar_palavras(text),
        text.chars().count(),
    )
}

impl Memos {
    pub(super) fn outline(&mut self, text: &str) -> Vec<Heading> {
        self.outline.get(
            |last| last == text,
            || (text.to_owned(), rustidian::structure::outline(text)),
        )
    }

    pub(super) fn outgoing(&mut self, vault: &Vault, document: &Document) -> Vec<String> {
        let revision = vault.revision();
        self.outgoing.get(
            |(path, last, text)| {
                *path == document.path && *last == revision && *text == document.text
            },
            || {
                (
                    (document.path.clone(), revision, document.text.clone()),
                    vault.outgoing_links(&document.path, &document.text),
                )
            },
        )
    }

    pub(super) fn backlinks(
        &mut self,
        vault: &Vault,
        path: &Path,
        tabs: &[Tab],
    ) -> Vec<LinkedMention> {
        let revision = vault.revision();
        self.backlinks.get(
            |(last_path, last, open)| {
                last_path == path
                    && *last == revision
                    && open.len() == tabs.len()
                    && open.iter().zip(tabs).all(|((open_path, text), tab)| {
                        *open_path == tab.document.path && *text == tab.document.text
                    })
            },
            || {
                let open: OpenTexts = tabs
                    .iter()
                    .map(|tab| (tab.document.path.clone(), tab.document.text.clone()))
                    .collect();
                let found = vault.backlink_mentions(
                    path,
                    &open
                        .iter()
                        .map(|(path, text)| (path.as_path(), text.as_str()))
                        .collect::<Vec<_>>(),
                );
                ((path.to_owned(), revision, open), found)
            },
        )
    }

    /// Palavras e caracteres de `text`.
    pub(super) fn counts(&mut self, text: &str) -> (usize, usize) {
        self.counts
            .get(|last| last == text, || (text.to_owned(), count(text)))
    }

    /// Palavras e caracteres da faixa `range` (em caracteres) de `text`.
    pub(super) fn selection(&mut self, text: &str, range: Range<usize>) -> (usize, usize) {
        self.selection.get(
            |(last, last_range)| *last_range == range && last == text,
            || {
                let part: String = text.chars().skip(range.start).take(range.len()).collect();
                ((text.to_owned(), range.clone()), count(&part))
            },
        )
    }

    /// Quantas vezes a barra de status contou o texto e a seleção.
    #[cfg(test)]
    pub(super) fn count_runs(&self) -> [usize; 2] {
        [self.counts.runs, self.selection.runs]
    }

    /// Quantas vezes sumário, links de saída e links de entrada foram calculados.
    #[cfg(test)]
    pub(super) fn runs(&self) -> [usize; 3] {
        [self.outline.runs, self.outgoing.runs, self.backlinks.runs]
    }
}
