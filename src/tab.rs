use crate::{navigation::History, vault::Document};
use serde::{Deserialize, Serialize};
use std::{
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum View {
    Live,
    Source,
    Read,
    Split,
    Graph,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageScale {
    Fit,
    Actual,
}

pub struct Tab {
    id: u64,
    pub document: Document,
    pub history: History,
    pub view: View,
    pub pinned: bool,
    /// Quadro mostrado como Lista (H2b): a visão de leitura em forma de nota, gerada na hora.
    /// Só vale para um quadro `.canvas` desenhado; o modo é da aba e volta com a sessão.
    pub board_list: bool,
    editing_view: View,
    // A plain-text document borrows the tab in Source mode; the note's modes return after it.
    note_views: Option<(View, View)>,
    pub image_scale: ImageScale,
    pub edited_at: Option<Instant>,
    pub autosave_failed: bool,
    /// How far the page was scrolled when last drawn, and the offset a restored
    /// tab applies once when it is first drawn (a restart brings the page back
    /// where Masih was reading).
    pub scroll_y: f32,
    pub restore_scroll: Option<f32>,
    // Editing state follows a moved file, but never leaks into another document.
    editor_path: std::path::PathBuf,
}

/// A closed view retains its identity and navigation, without retaining file text.
pub struct ClosedTab {
    id: u64,
    path: PathBuf,
    editor_path: PathBuf,
    history: History,
    view: View,
    editing_view: View,
    note_views: Option<(View, View)>,
    pinned: bool,
    board_list: bool,
    image_scale: ImageScale,
    saved_fingerprint: Option<u64>,
}

fn saved_fingerprint(document: &Document) -> Option<u64> {
    document.saved_text().map(|text| {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hash);
        hash.finish()
    })
}

impl ClosedTab {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn matches_saved_text(&self, document: &Document) -> bool {
        self.saved_fingerprint.is_some() && self.saved_fingerprint == saved_fingerprint(document)
    }

    pub fn rename_path(&mut self, source: &Path, destination: &Path) {
        self.path = crate::paths::moved_path(&self.path, source, destination, true);
        self.history.rename_path(source, destination);
    }

    pub fn restore(self, document: Document) -> Tab {
        let mut tab = Tab::new(document);
        tab.id = self.id;
        tab.editor_path = self.editor_path;
        tab.history = self.history;
        tab.view = self.view;
        tab.editing_view = self.editing_view;
        tab.note_views = self.note_views;
        tab.pinned = self.pinned;
        tab.board_list = self.board_list;
        tab.image_scale = self.image_scale;
        tab
    }
}

/// Preserve the selected view and every pinned view, in existing tab order.
pub fn other_tab_indices(tabs: &[Tab], keep: u64) -> Vec<usize> {
    if !tabs.iter().any(|tab| tab.id() == keep) {
        return Vec::new();
    }
    tabs.iter()
        .enumerate()
        .filter(|(_, tab)| tab.id() != keep && !tab.pinned)
        .map(|(index, _)| index)
        .collect()
}

pub fn right_tab_indices(tabs: &[Tab], keep: u64) -> Vec<usize> {
    let Some(index) = tabs.iter().position(|tab| tab.id() == keep) else {
        return Vec::new();
    };
    tabs.iter()
        .enumerate()
        .skip(index + 1)
        .filter(|(_, tab)| !tab.pinned)
        .map(|(index, _)| index)
        .collect()
}

/// Um desenho do Excalidraw (pelo nome ou pelo frontmatter): a visão de leitura dele é a figura.
fn drawing_document(document: &Document) -> bool {
    !document.is_blank()
        && !document.is_image()
        && crate::excalidraw::e_nota_de_desenho(&document.path, &document.text)
}

/// Um desenho abre desenhado, a não ser que o frontmatter peça o Markdown.
fn opens_drawn(document: &Document) -> bool {
    drawing_document(document) && !crate::excalidraw::abrir_como_markdown(&document.text)
}

/// Um documento que pega a aba emprestada em modo de código-fonte (texto puro ou desenho).
fn borrows_tab(document: &Document) -> bool {
    document.is_plain_text() || drawing_document(document)
}

impl Tab {
    pub fn new(document: Document) -> Self {
        let editor_path = document.path.clone();
        let editing_view = if borrows_tab(&document) {
            View::Source
        } else {
            View::Live
        };
        let note_views = borrows_tab(&document).then_some((View::Live, View::Live));
        let view = if document.is_image()
            || crate::canvas::is_canvas(&document.path)
            || opens_drawn(&document)
        {
            View::Read
        } else {
            editing_view
        };
        let mut history = History::default();
        if !document.is_blank() {
            history.visit(&document.path);
        }
        Self {
            id: NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed),
            document,
            history,
            view,
            pinned: false,
            board_list: false,
            editing_view,
            note_views,
            image_scale: ImageScale::Fit,
            edited_at: None,
            autosave_failed: false,
            scroll_y: 0.0,
            restore_scroll: None,
            editor_path,
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn title(&self) -> String {
        if self.view == View::Graph {
            "Visão de grafo".into()
        } else {
            self.document.title()
        }
    }

    pub fn into_closed(self) -> Option<ClosedTab> {
        if self.document.is_blank() && self.view != View::Graph {
            return None;
        }
        let fingerprint = if self.document.dirty() {
            None
        } else {
            saved_fingerprint(&self.document)
        };
        Some(ClosedTab {
            id: self.id,
            path: self.document.path,
            editor_path: self.editor_path,
            history: self.history,
            view: self.view,
            editing_view: self.editing_view,
            note_views: self.note_views,
            pinned: self.pinned,
            board_list: self.board_list,
            image_scale: self.image_scale,
            saved_fingerprint: fingerprint,
        })
    }

    pub fn editor_path(&self) -> &std::path::Path {
        &self.editor_path
    }

    pub fn open(&mut self, document: Document) -> Result<(), &'static str> {
        if self.document.dirty() {
            return Err("Salve esta nota antes de sair daqui.");
        }
        self.history.visit(&document.path);
        self.replace(document);
        self.show_document();
        Ok(())
    }

    pub fn replace(&mut self, document: Document) {
        let graph = self.view == View::Graph;
        let moved = self.document.path != document.path;
        let was_borrowed = borrows_tab(&self.document);
        let borrowed = borrows_tab(&document);
        if moved {
            self.editor_path = document.path.clone();
            self.board_list = false;
        }
        if moved
            && was_borrowed
            && !borrowed
            && let Some((view, editing_view)) = self.note_views.take()
        {
            self.view = view;
            self.editing_view = editing_view;
        }
        if document.is_image() {
            self.view = View::Read;
            if self.document.path != document.path {
                self.image_scale = ImageScale::Fit;
            }
        } else if borrowed && moved {
            if !was_borrowed {
                let view = if self.document.is_image() || self.view == View::Graph {
                    self.editing_view
                } else {
                    self.view
                };
                self.note_views = Some((view, self.editing_view));
            }
            self.view = View::Source;
            self.editing_view = View::Source;
            // Um quadro ou desenho abre desenhado (Read); o código-fonte fica a um clique.
            if crate::canvas::is_canvas(&document.path) || opens_drawn(&document) {
                self.view = View::Read;
            }
        } else if self.document.is_image() {
            self.view = self.editing_view;
        }
        self.document = document;
        if graph {
            self.view = View::Graph;
        }
        self.edited_at = None;
        self.autosave_failed = false;
    }

    pub fn edited(&mut self) {
        self.edited_at = Some(Instant::now());
        self.autosave_failed = false;
    }

    pub fn set_view(&mut self, view: View) {
        if self.document.is_image() && view != View::Graph {
            return;
        }
        // Um desenho só tem dois modos: desenhado (Read) e código-fonte.
        let view = if matches!(view, View::Live | View::Split) && self.is_drawing() {
            View::Source
        } else {
            view
        };
        if matches!(view, View::Source | View::Live) {
            self.editing_view = view;
        }
        self.view = view;
    }

    /// A aba tem um desenho do Excalidraw.
    pub fn is_drawing(&self) -> bool {
        drawing_document(&self.document)
    }

    /// A aba está mostrando a figura (e não o Markdown, o grafo…).
    pub fn is_drawing_tab(&self) -> bool {
        self.view == View::Read && self.is_drawing()
    }

    /// Uma aba recém-aberta num desenho mostra a figura, quaisquer que sejam as preferências do
    /// editor (ou o Markdown, se o arquivo pede).
    pub fn open_drawing_view(&mut self) {
        if !self.is_drawing() {
            return;
        }
        self.editing_view = View::Source;
        self.view = if opens_drawn(&self.document) {
            View::Read
        } else {
            View::Source
        };
    }

    pub fn editing_view(&self) -> View {
        self.editing_view
    }

    pub fn show_document(&mut self) {
        if self.view == View::Graph {
            self.view = if self.document.is_image() {
                View::Read
            } else {
                self.editing_view
            };
        }
    }

    pub fn toggle_reading(&mut self) {
        if self.document.is_image() || self.view == View::Graph {
            return;
        }
        self.view = if self.view == View::Read {
            self.editing_view
        } else {
            View::Read
        };
    }
}

#[cfg(test)]
mod drawing_tests {
    use super::*;

    fn document(path: &str, text: &str) -> Document {
        let mut document = Document::new(PathBuf::from(path));
        document.text = text.to_owned();
        document
    }

    #[test]
    fn a_drawing_opens_drawn_and_gives_the_note_modes_back() {
        let mut tab = Tab::new(document("Plano.excalidraw.md", ""));
        assert!(tab.is_drawing_tab());
        tab.set_view(View::Live);
        assert_eq!(tab.view, View::Source);
        assert!(!tab.is_drawing_tab());
        tab.toggle_reading();
        assert!(tab.is_drawing_tab());
        tab.replace(document("Nota.md", "# Nota\n"));
        assert_eq!((tab.view, tab.editing_view()), (View::Live, View::Live));
        tab.set_view(View::Read);
        tab.replace(document("Plano.excalidraw.md", ""));
        assert!(tab.is_drawing_tab());
        tab.replace(document("Nota.md", "# Nota\n"));
        assert_eq!((tab.view, tab.editing_view()), (View::Read, View::Live));
    }

    #[test]
    fn the_front_matter_may_ask_for_markdown() {
        let text = "---\nexcalidraw-plugin: parsed\nexcalidraw-open-md: true\n---\n";
        let mut tab = Tab::new(document("Plano.excalidraw.md", text));
        assert_eq!(tab.view, View::Source);
        tab.set_view(View::Live);
        tab.open_drawing_view();
        assert_eq!(tab.view, View::Source);
        let mut note = Tab::new(document("Nota.md", "# Nota\n"));
        note.open_drawing_view();
        assert_eq!(note.view, View::Live);
    }
}
