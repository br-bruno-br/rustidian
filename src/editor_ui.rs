use eframe::egui::{
    self, Color32, FontFamily, FontId, Key, RichText, Stroke, TextEdit,
    text::{CCursor, CCursorRange, LayoutJob},
    widgets::text_edit::TextEditState,
};
use rustidian::{
    editor::{
        BlockKind, EditTool, Markdown, SlashItem, complete_link, find_matches, link_at,
        link_completion_with, wrap,
    },
    highlight::Color,
    search::FileMatcher,
    tab::Tab,
};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

#[derive(Default)]
pub struct Find {
    pub open: bool,
    pub focus: bool,
    query: String,
    replace: String,
    replacing: bool,
    selected: usize,
    restore: Option<Range<usize>>,
    /// When the closed bar began waiting for the editor to take focus.
    restore_since: Option<f64>,
    found: Found,
}

/// A última busca: o texto e o que se procurava, e onde foi achado. A barra e o editor pedem a
/// mesma no mesmo quadro, e um quadro sem edição não busca de novo.
#[derive(Default)]
struct Found {
    text: String,
    query: String,
    matches: Arc<[Range<usize>]>,
    #[cfg(test)]
    searches: usize,
}

impl Find {
    fn matches(&mut self, text: &str) -> Arc<[Range<usize>]> {
        if self.found.query != self.query || self.found.text != text {
            self.found.matches = find_matches(text, &self.query).into();
            self.found.query.clone_from(&self.query);
            self.found.text.clear();
            self.found.text.push_str(text);
            #[cfg(test)]
            {
                self.found.searches += 1;
            }
        }
        self.found.matches.clone()
    }
}

struct LinkCandidate {
    label: String,
    target: String,
    block: Option<(std::path::PathBuf, rustidian::structure::Block)>,
}

impl LinkCandidate {
    fn probe(&self) -> String {
        self.block.as_ref().map_or_else(
            || self.target.clone(),
            |(path, block)| {
                format!(
                    "unmarked-block:{}:{}:{}",
                    path.display(),
                    block.range.start,
                    block.range.end
                )
            },
        )
    }
}

pub struct BlockCompletion {
    pub tab: u64,
    pub path: std::path::PathBuf,
    pub block: rustidian::structure::Block,
    pub completion: rustidian::editor::LinkCompletion,
    pub prefix: String,
}

fn link_candidates(
    vault: Option<&rustidian::vault::Vault>,
    document: &rustidian::vault::Document,
    completion: &rustidian::editor::LinkCompletion,
    files: &mut FileMatcher,
    open_notes: &[(&std::path::Path, &str)],
) -> Vec<LinkCandidate> {
    let query = &completion.query;
    let Some((note, fragment)) = query.split_once('#') else {
        return files
            .rank_links(query, 8)
            .into_iter()
            .map(|path| LinkCandidate {
                label: rustidian::paths::display_path(&path),
                target: rustidian::paths::wiki_destination(&path),
                block: None,
            })
            .collect();
    };
    let Some(vault) = vault else {
        return Vec::new();
    };
    let path = vault.resolve(&document.path, note).or_else(|| {
        let query = note.trim().to_lowercase();
        let mut matches = vault.notes.iter().filter(|note| {
            note.aliases
                .iter()
                .any(|alias| alias.to_lowercase() == query)
        });
        let path = matches.next()?.path.clone();
        matches.next().is_none().then_some(path)
    });
    let Some(path) = path else {
        return Vec::new();
    };
    let text = if path == document.path {
        document.text.as_str()
    } else if let Some(text) = open_notes
        .iter()
        .find_map(|(candidate, text)| (*candidate == path.as_path()).then_some(*text))
    {
        text
    } else if let Some(note) = vault.notes.iter().find(|note| note.path == path) {
        note.text.as_str()
    } else {
        return Vec::new();
    };
    let prefix = if note.trim().is_empty() {
        String::new()
    } else {
        rustidian::paths::wiki_destination(&path)
    };
    if let Some(query) = fragment.strip_prefix('^') {
        let query = query.trim().to_lowercase();
        let mut matches: Vec<_> = rustidian::structure::blocks(text)
            .into_iter()
            .filter(|block| {
                !(path == document.path
                    && block.range.start < completion.range.end
                    && block.range.end > completion.range.start)
            })
            .filter(|block| {
                block.label.to_lowercase().contains(&query)
                    || block
                        .id
                        .as_ref()
                        .is_some_and(|id| id.to_lowercase().contains(&query))
            })
            .collect();
        matches.sort_by_key(|block| {
            let id = block.id.as_deref().unwrap_or_default().to_lowercase();
            if block.id.is_none() {
                3
            } else if id == query {
                0
            } else if id.starts_with(&query) {
                1
            } else if id.contains(&query) {
                2
            } else {
                3
            }
        });
        return matches
            .into_iter()
            .take(8)
            .map(|block| {
                let label: String = block.label.chars().take(100).collect();
                if let Some(id) = &block.id {
                    LinkCandidate {
                        label: if label.contains(&format!("^{id}")) {
                            label
                        } else {
                            format!("{label}  ^{id}")
                        },
                        target: format!("{prefix}#^{id}"),
                        block: None,
                    }
                } else {
                    LinkCandidate {
                        label,
                        target: format!("{prefix}#^"),
                        block: Some((path.clone(), block)),
                    }
                }
            })
            .collect();
    }
    let query = fragment.trim().to_lowercase();
    let mut seen = HashSet::new();
    rustidian::structure::outline(text)
        .into_iter()
        .map(|heading| heading.title)
        .filter(|anchor| {
            anchor.to_lowercase().contains(&query)
                && !anchor.contains("]]")
                && !anchor.contains('|')
                && seen.insert(anchor.clone())
        })
        .take(8)
        .map(|label| LinkCandidate {
            target: format!("{prefix}#{label}"),
            label,
            block: None,
        })
        .collect()
}

#[derive(Default)]
pub struct Editor {
    /// O nome que vai nos comentários novos (o ajuste "Seu nome nos comentários").
    pub comment_author: String,
    comment_prompt: Option<CommentPrompt>,
    /// Se há comentário onde o menu foi aberto, por (aba, versão do texto, tamanho, byte).
    menu_comment: Option<((u64, u64, usize, usize), bool)>,
    /// Onde foi o clique direito que abriu o menu da nota: aba e caractere.
    menu_at: Option<(u64, usize)>,
    /// Um comando recusado pela paleta devolve o teclado ao editor.
    refocus: bool,
    /// Colunas, cartões de link e comentários do texto em `source`.
    marks: live_blocks::Marks,
    /// Os blocos desenhados no quadro anterior.
    drawn_blocks: Vec<live_blocks::LiveBlock>,
    blocks_cache: egui_commonmark::CommonMarkCache,
    pub jump: Option<usize>,
    pub reveal: Option<(u64, Range<usize>)>,
    pub focus: bool,
    pub error: Option<String>,
    pending_edit: Option<PendingEdit>,
    pub image_request: Option<ImageRequest>,
    selection: Option<(u64, CCursorRange)>,
    source: String,
    /// Bumped whenever `source` is replaced, so a cached layout can name its text.
    source_version: u64,
    parsed: Markdown,
    /// The images written in `source`: finding them parses the whole note.
    embeds: Vec<rustidian::assets::EmbeddedImage>,
    sections: rustidian::folding::Sections,
    layout_cache: Option<LayoutCache>,
    tables: crate::table_ui::Tables,
    completion_key: String,
    completion_selected: usize,
    completion_dismissed: bool,
    completion_popup: Option<(egui::Id, egui::Rect)>,
    pub block_completion: Option<BlockCompletion>,
    pub embed_actions: Vec<crate::page_preview::Action>,
    embed_cache: egui_commonmark::CommonMarkCache,
    focus_range: Option<(egui::Id, CCursorRange)>,
    image_cursor: Option<(usize, usize)>,
    image_cursor_time: f64,
    pressed_link: Option<(u64, egui::PointerButton, String)>,
    /// The release of a right-click that opened the note menu, held back from egui.
    menu_release: bool,
    /// Text the note menu asked the sidebar search to find.
    pub search_request: Option<String>,
    /// H4: o item do menu da nota que o app deve atender (comando da paleta).
    pub history_request: Option<&'static str>,
    deferred_input: Option<(u64, Vec<egui::Event>)>,
    /// R10: o corretor ortografico (dicionario, lista pessoal e as palavras da nota aberta).
    pub spelling: rustidian::spell::SpellService,
    /// As palavras sublinhadas no ultimo quadro, para achar a do clique direito.
    spell_words: Vec<rustidian::spell::Word>,
    /// Onde cada palavra sublinhada ficou na tela (bytes no texto e retângulo), para os testes de
    /// tela acharem a palavra sem coordenada fixa.
    #[cfg(test)]
    spell_rects: Vec<(Range<usize>, egui::Rect)>,
    /// Onde o menu do botão direito ficou no último quadro em que estava aberto (só os testes).
    #[cfg(test)]
    spell_menu_rect: Option<egui::Rect>,
    /// A palavra errada sob o ultimo clique direito, para o menu da nota.
    spell_target: Option<SpellTarget>,
    /// Quando o texto mudou pela ultima vez: a palavra sendo digitada nao e marcada.
    spell_changed_at: f64,
    /// R17: os cursores extras (Alt+clique, Ctrl+D, Ctrl+Alt+setas).
    multi: crate::multicursor_ui::MultiCursor,
    /// UX v1: a barra de formatação que flutua acima do texto selecionado.
    format_bar: crate::format_bar_ui::FormatBar,
    /// Modo foco (máquina de escrever): ao digitar ou mover o cursor pelo teclado, a rolagem leva a
    /// linha do cursor ao meio da área do editor. O app liga isto a cada quadro.
    pub typewriter: bool,
    /// Pede um único centramento (ao entrar no foco), assim que o editor tiver o foco.
    pub typewriter_enter: bool,
    /// Onde o cursor estava no quadro anterior: só um cursor que andou puxa a rolagem, então a roda
    /// do mouse solta a linha até a próxima digitação.
    typewriter_cursor: Option<usize>,
    /// Item 15: o menu "/" de blocos.
    slash: crate::slash_menu_ui::SlashMenu,
    /// Item 19: a alça que arrasta blocos e o arrasto em andamento.
    block_drag: crate::block_drag_ui::BlockDrag,
}

/// O que o editor guarda do texto que desenhou por último (R15). Com duas notas na tela, o painel
/// sem foco usa o seu próprio jogo, trocado para dentro do editor só durante o desenho dele; assim
/// as duas notas não refazem a análise e o layout uma da outra a cada quadro.
#[derive(Default)]
pub struct DocCaches {
    source: String,
    source_version: u64,
    parsed: Markdown,
    embeds: Vec<rustidian::assets::EmbeddedImage>,
    sections: rustidian::folding::Sections,
    layout_cache: Option<LayoutCache>,
    tables: crate::table_ui::Tables,
    marks: live_blocks::Marks,
    drawn_blocks: Vec<live_blocks::LiveBlock>,
}

impl Editor {
    /// Máquina de escrever do modo foco: leva a linha do cursor ao meio da área do editor quando o
    /// cursor andou pelo teclado (digitar, setas, desfazer) e no centramento pedido ao entrar.
    /// Clicar, arrastar a seleção e rolar com a roda não puxam nada. A rolagem é a animação normal
    /// do egui até um alvo fixo na coordenada do texto, então não há ida e volta entre quadros.
    fn typewriter_scroll(&mut self, ui: &egui::Ui, output: &egui::text_edit::TextEditOutput) {
        let cursor = output.cursor_range.map(|range| range.primary.index.0);
        let focused = output.response.has_focus();
        let pointer = ui.input(|input| input.pointer.any_down() || input.pointer.any_released());
        let moved = cursor.is_some() && cursor != self.typewriter_cursor;
        if focused && (self.typewriter_enter || (moved && !pointer)) {
            self.typewriter_enter = false;
            if let Some(range) = output.cursor_range {
                let caret = output
                    .galley
                    .pos_from_cursor(range.primary)
                    .translate(output.galley_pos.to_vec2());
                ui.scroll_to_rect(caret, Some(egui::Align::Center));
            }
        }
        self.typewriter_cursor = cursor;
    }

    /// R17: quantos cursores o editor tem agora (só os testes de tela olham).
    #[cfg(test)]
    pub fn multi_cursor_count(&self) -> usize {
        self.multi.count()
    }

    /// Quantos cursores a aba `tab` tem agora (1 quando não há vários).
    pub fn cursors_in(&self, tab: u64) -> usize {
        self.multi.cursors_in(tab)
    }

    /// O texto das linhas que têm altura no último layout: as dobradas ficam com altura zero
    /// (só os testes de tela olham).
    #[cfg(test)]
    pub fn visible_text(&self) -> String {
        let Some(cache) = &self.layout_cache else {
            return String::new();
        };
        let text: Vec<char> = cache.galley.text().chars().collect();
        let mut shown = String::new();
        let mut at = 0;
        for row in &cache.galley.rows {
            let end = (at + row.char_count_including_newline().0).min(text.len());
            if row.height() > 0.0 {
                shown.extend(&text[at..end]);
            }
            at = end;
        }
        shown
    }

    /// Os retângulos das palavras sublinhadas no último quadro (só os testes de tela olham).
    #[cfg(test)]
    pub fn spell_rects(&self) -> &[(Range<usize>, egui::Rect)] {
        &self.spell_rects
    }

    /// O retângulo do menu do botão direito no último quadro em que estava aberto, ou `None`
    /// se ele fechou (só os testes de tela olham).
    #[cfg(test)]
    pub fn spell_menu_rect(&self) -> Option<egui::Rect> {
        self.spell_menu_rect
    }

    /// Troca o que o editor guarda do texto pelo jogo dado (chamar de novo desfaz a troca).
    pub fn swap_caches(&mut self, other: &mut DocCaches) {
        std::mem::swap(&mut self.source, &mut other.source);
        std::mem::swap(&mut self.source_version, &mut other.source_version);
        std::mem::swap(&mut self.parsed, &mut other.parsed);
        std::mem::swap(&mut self.embeds, &mut other.embeds);
        std::mem::swap(&mut self.sections, &mut other.sections);
        std::mem::swap(&mut self.layout_cache, &mut other.layout_cache);
        std::mem::swap(&mut self.tables, &mut other.tables);
        std::mem::swap(&mut self.marks, &mut other.marks);
        std::mem::swap(&mut self.drawn_blocks, &mut other.drawn_blocks);
    }
}

/// Onde o menu do corretor pode abrir em volta da linha da palavra, na ordem de preferência:
/// embaixo (alinhado à esquerda ou, perto da borda direita, à direita), em cima, e por último ao
/// lado. Nenhuma delas cobre a palavra.
const SPELL_MENU_ALIGNS: [egui::RectAlign; 6] = [
    egui::RectAlign::BOTTOM_START,
    egui::RectAlign::BOTTOM_END,
    egui::RectAlign::TOP_START,
    egui::RectAlign::TOP_END,
    egui::RectAlign::RIGHT_START,
    egui::RectAlign::LEFT_START,
];

/// A palavra errada em que o dono clicou com o botao direito e as correcoes dela.
#[derive(Clone)]
struct SpellTarget {
    tab: u64,
    word: String,
    chars: Range<usize>,
    /// A linha da palavra onde o clique caiu, na tela: o menu abre embaixo dela, não em cima.
    line: egui::Rect,
    suggestions: Vec<String>,
}

/// Where a right-click opens the note's own menu before egui sees it: egui's
/// press would first place the caret and drop the selection the menu acts on.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum MenuArea {
    #[default]
    Editor,
    Reading,
    /// A control inside the note with a menu of its own, such as a formula.
    Native,
}

/// Edições de linha inteira (UX v1): mover, duplicar e marcar a tarefa.
#[derive(Clone, Copy)]
enum LineEdit {
    Move { up: bool },
    Duplicate { down: bool },
    Checklist,
}

#[derive(Clone)]
struct MenuTarget {
    rect: egui::Rect,
    layer: egui::LayerId,
    area: MenuArea,
}

fn menu_targets_id() -> egui::Id {
    egui::Id::unique("note-menu-targets")
}

fn menu_click_id() -> egui::Id {
    egui::Id::unique("note-menu-click")
}

/// Let a right-click inside `rect` open the menu of `area` in the next frame.
pub fn menu_target(ui: &egui::Ui, rect: egui::Rect, area: MenuArea) {
    let rect = rect.intersect(ui.clip_rect());
    if rect.is_positive() {
        let target = MenuTarget {
            rect,
            layer: ui.layer_id(),
            area,
        };
        ui.ctx().data_mut(|data| {
            data.get_temp_mut_or_default::<Vec<MenuTarget>>(menu_targets_id())
                .push(target)
        });
    }
}

/// The right-click held back for `area` in this frame, if any.
pub fn take_menu_click(ctx: &egui::Context, area: MenuArea) -> Option<egui::Pos2> {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        let (pos, owner, at) = data.get_temp::<(egui::Pos2, MenuArea, u64)>(menu_click_id())?;
        if at == frame && owner != area {
            return None;
        }
        data.remove::<(egui::Pos2, MenuArea, u64)>(menu_click_id());
        (at == frame).then_some(pos)
    })
}

type Histories = HashMap<std::path::PathBuf, TextEditState>;

fn histories(root: &std::path::Path) -> egui::Id {
    egui::Id::unique(("document-edit-histories", root))
}

pub fn document_history(
    ctx: &egui::Context,
    root: &std::path::Path,
    path: &std::path::Path,
) -> TextEditState {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Histories>(histories(root))
            .entry(path.to_owned())
            .or_default()
            .clone()
    })
}

pub fn clear_layout_history(ctx: &egui::Context, root: &std::path::Path) {
    let states = ctx.data(|data| {
        data.get_temp::<Histories>(histories(root))
            .unwrap_or_default()
    });
    for mut state in states.into_values() {
        let mut history = state.undoer();
        history.clear_markers();
        state.set_undoer(history);
    }
}

pub fn record_document_edit(
    ctx: &egui::Context,
    root: &std::path::Path,
    before: &rustidian::vault::Document,
    after: &rustidian::vault::Document,
) {
    let mut state = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Histories>(histories(root))
            .entry(before.path.clone())
            .or_default()
            .clone()
    });
    let range = state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(0)));
    let mut undoer = state.undoer();
    undoer.add_undo(&(range, before.text.clone()));
    undoer.feed_state(ctx.input(|input| input.time), &(range, after.text.clone()));
    undoer.add_undo(&(range, after.text.clone()));
    state.set_undoer(undoer);
}

/// Esquece o desfazer guardado de uma nota cujo texto não é o último que ele conhece.
pub fn forget_stale_history(
    ctx: &egui::Context,
    root: &std::path::Path,
    document: &rustidian::vault::Document,
) {
    let mut state = document_history(ctx, root, &document.path);
    let cursor = state.cursor.char_range().unwrap_or_default();
    let undoer = state.undoer();
    if undoer.knows(&(cursor, document.text.clone())) == Some(false) {
        state.clear_undoer();
    }
}

/// Uma mudança feita no painel de propriedades entra no desfazer da nota. Digitar num campo
/// (`typing`) é um passo só enquanto não para (`goes_on`); o resto é um passo por ação.
pub fn record_property_edit(
    ctx: &egui::Context,
    root: &std::path::Path,
    after: &rustidian::vault::Document,
    before: String,
    typing: bool,
    goes_on: bool,
) {
    let mut state = document_history(ctx, root, &after.path);
    let cursor = state.cursor.char_range().unwrap_or_default();
    let mut undoer = state.undoer();
    if !goes_on || !undoer.is_in_flux() {
        undoer.add_undo(&(cursor, before));
    }
    let after = (cursor, after.text.clone());
    undoer.feed_state(ctx.input(|input| input.time), &after);
    if !typing {
        undoer.add_undo(&after);
    }
    state.set_undoer(undoer);
}

/// Ctrl+Z e Ctrl+Y (ou Ctrl+Shift+Z) de um passo que mudou as propriedades. Com o cursor no corpo
/// (`in_body`), vale todo passo que muda as propriedades: o editor não deixa nada do que ele faz
/// mexer nelas, e desfaria sem efeito. Fora dele, só o que não toca no corpo, que se desfaz com o
/// cursor nele. Com o foco num valor (`in_field`), a tecla nunca chega ao campo: o desfazer dele
/// não sabe do que o da nota já desfez.
pub fn undo_property_edit(
    ui: &egui::Ui,
    tab: &mut rustidian::tab::Tab,
    state: &mut TextEditState,
    in_field: bool,
    in_body: bool,
) {
    let (undo, redo) = ui.input(|input| {
        let command = input.modifiers.command && !input.modifiers.alt;
        let z = command && input.key_pressed(Key::Z);
        (
            z && !input.modifiers.shift,
            z && input.modifiers.shift || command && input.key_pressed(Key::Y),
        )
    });
    if !undo && !redo {
        return;
    }
    // Num quadro lento, o que se digitou antes da tecla chega junto com ela, e é isso que o
    // editor tem de desfazer primeiro.
    let typed_first = in_body
        && ui.input(|input| {
            input
                .events
                .iter()
                .take_while(|event| {
                    !matches!(
                        event,
                        egui::Event::Key {
                            key: Key::Z | Key::Y,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.command
                    )
                })
                .any(|event| {
                    matches!(
                        event,
                        egui::Event::Text(_)
                            | egui::Event::Paste(_)
                            | egui::Event::Cut
                            | egui::Event::Ime(_)
                            | egui::Event::Key {
                                key: Key::Backspace | Key::Delete | Key::Enter | Key::Tab,
                                pressed: true,
                                ..
                            }
                    )
                })
        });
    if typed_first {
        return;
    }
    let consume = || {
        ui.input_mut(|input| {
            input.consume_key(egui::Modifiers::COMMAND, Key::Z);
            input.consume_key(egui::Modifiers::COMMAND, Key::Y);
        });
    };
    if in_field {
        consume();
    }
    let header = |text: &str| {
        rustidian::metadata::frontmatter(text)
            .ok()
            .flatten()
            .map_or(0, |properties| properties.range.end)
    };
    let current = (
        state.cursor.char_range().unwrap_or_default(),
        tab.document.text.clone(),
    );
    let mut undoer = state.undoer();
    let step = if undo {
        undoer.undo(&current)
    } else {
        undoer.redo(&current)
    };
    let Some((_, text)) = step.cloned() else {
        return;
    };
    let now = &tab.document.text;
    let (old, new) = (&now[..header(now)], &text[..header(&text)]);
    let applies = if in_body {
        old != new
    } else {
        text != *now && now[old.len()..].trim_start() == text[new.len()..].trim_start()
    };
    if !applies {
        return;
    }
    consume();
    state.set_undoer(undoer);
    // O cursor fica no mesmo lugar do corpo.
    if let Some(mut range) = state.cursor.char_range() {
        let (old, new) = (old.chars().count(), new.chars().count());
        let len = text.chars().count();
        for cursor in [&mut range.primary, &mut range.secondary] {
            cursor.index.0 = (cursor.index.0.saturating_sub(old) + new).min(len);
        }
        state.cursor.set_char_range(Some(range));
    }
    tab.document.text = text;
    tab.edited();
    ui.ctx().request_repaint();
}

/// H3: semeia o Ctrl+Z de uma nota que acabou de abrir com os textos que a árvore de desfazer
/// guardou da sessão anterior (`ancestrais`, do mais antigo ao mais novo) mais o texto de agora.
/// Só vale se o desfazer da nota ainda está vazio: se o usuário já digitou, o que ele fez
/// nesta sessão não é trocado. Devolve se semeou.
pub fn seed_undoer(
    ctx: &egui::Context,
    root: &std::path::Path,
    path: &std::path::Path,
    ancestors: &[String],
    current: &str,
) -> bool {
    let mut state = document_history(ctx, root, path);
    let probe = (CCursorRange::one(CCursor::new(0)), current.to_owned());
    if ancestors.is_empty() || state.undoer().has_undo(&probe) {
        return false;
    }
    state.clear_undoer();
    let mut undoer = state.undoer();
    let prefix = |a: &str, b: &str| a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    for (i, text) in ancestors.iter().enumerate() {
        let next = ancestors.get(i + 1).map_or(current, String::as_str);
        let at = CCursor::new(prefix(text, next));
        undoer.add_undo(&(CCursorRange::one(at), text.clone()));
    }
    let last = ancestors.last().map_or("", String::as_str);
    let end = current.chars().count()
        - current
            .chars()
            .rev()
            .zip(last.chars().rev())
            .take_while(|(x, y)| x == y)
            .count()
            .min(
                current
                    .chars()
                    .count()
                    .saturating_sub(prefix(current, last)),
            );
    undoer.add_undo(&(CCursorRange::one(CCursor::new(end)), current.to_owned()));
    state.set_undoer(undoer);
    true
}

pub fn relocate_histories(
    ctx: &egui::Context,
    root: &std::path::Path,
    from: &std::path::Path,
    to: &std::path::Path,
) {
    ctx.data_mut(|data| {
        let entries = data.get_temp_mut_or_default::<Histories>(histories(root));
        let moving: Vec<_> = entries
            .keys()
            .filter(|path| path.starts_with(from))
            .cloned()
            .collect();
        for path in moving {
            if let Some(state) = entries.remove(&path) {
                entries.insert(rustidian::paths::moved_path(&path, from, to, true), state);
            }
        }
    });
    crate::table_layout::relocate(ctx, from, to);
}

pub fn clear_document_history(ctx: &egui::Context, root: &std::path::Path, path: &std::path::Path) {
    let state = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Histories>(histories(root))
            .get(path)
            .cloned()
    });
    if let Some(mut state) = state {
        state.clear_undoer();
    }
}

#[path = "live_blocks_ui.rs"]
mod live_blocks;

struct PendingEdit {
    tab: u64,
    path: std::path::PathBuf,
    source: String,
    operation: Edit,
    selection: Option<CCursorRange>,
}

enum Edit {
    Highlight(Color),
    NativeHighlight(rustidian::highlight::NativeColor),
    Insert {
        text: String,
        caret_back: usize,
    },
    Wrap(&'static str, &'static str),
    Heading(usize),
    Table(TableEdit),
    /// Comentar o trecho `bytes`.
    Comment {
        bytes: Range<usize>,
        message: String,
    },
    /// Resolver o comentário que está no byte `at`.
    ResolveComment {
        at: usize,
    },
    /// A barra de formatação: o tipo de bloco das linhas tocadas pela seleção.
    Block(rustidian::editor::BlockKind),
    /// A barra de formatação: `[seleção]()` com o cursor entre os parênteses.
    ExternalLink,
    /// A barra de formatação: tira a formatação inline da seleção.
    ClearFormatting,
    /// `<u>…</u>` nas linhas da seleção (ou tira).
    Underline,
    /// Um bloco novo no cursor (botão direito e paleta).
    InsertBlock(SlashItem),
    /// A imagem escolhida: `![[link]]` onde o pedido foi feito.
    PlaceImage {
        target: ImageTarget,
        link: String,
    },
}

/// A janelinha do "Comentar": o trecho pedido e o que já foi digitado.
struct CommentPrompt {
    tab: u64,
    path: std::path::PathBuf,
    source: String,
    bytes: Range<usize>,
    message: String,
    focus: bool,
    /// Por que o comentário não entrou; some quando se digita.
    refused: Option<&'static str>,
}

/// O byte do caractere `character` (o fim do texto se passar dele).
fn byte_of(text: &str, character: usize) -> usize {
    text.char_indices()
        .nth(character)
        .map_or(text.len(), |(at, _)| at)
}

/// O editor quer uma imagem: o app escolhe o arquivo e devolve o link por `place_image`. Guarda a
/// nota como estava, para nada entrar no lugar errado.
pub struct ImageRequest {
    pub tab: u64,
    pub path: std::path::PathBuf,
    pub source: String,
    pub target: ImageTarget,
}

/// Onde o `![[ ]]` da imagem vai.
#[derive(Clone)]
pub enum ImageTarget {
    /// No lugar da barra do menu "/".
    Slash(rustidian::editor::SlashQuery),
    /// No cursor (botão direito e paleta).
    Cursor(Option<CCursorRange>),
}

/// O submenu "Formatar" do botão direito: rótulo (chave do `i18n::t`), atalho e a ação.
const FORMAT_MENU: [(&str, &str, EditTool); 10] = [
    ("Bold", "Ctrl+B", EditTool::Wrap("**", "**")),
    ("Italic", "Ctrl+I", EditTool::Wrap("*", "*")),
    ("Underline", "", EditTool::Underline),
    ("Strikethrough", "", EditTool::Wrap("~~", "~~")),
    ("Code", "", EditTool::Wrap("`", "`")),
    ("Highlight", "Ctrl+Shift+H", EditTool::Wrap("==", "==")),
    ("Equation", "", EditTool::Wrap("$", "$")),
    ("Internal link", "", EditTool::Wrap("[[", "]]")),
    ("External link", "", EditTool::ExternalLink),
    ("Clear formatting", "", EditTool::ClearFormatting),
];

/// "Transformar em", dentro de "Formatar".
const TURN_MENU: [(&str, BlockKind); 10] = [
    ("Text", BlockKind::Paragraph),
    ("Heading 1", BlockKind::Heading(1)),
    ("Heading 2", BlockKind::Heading(2)),
    ("Heading 3", BlockKind::Heading(3)),
    ("Heading 4", BlockKind::Heading(4)),
    ("Bulleted list", BlockKind::Bullet),
    ("Numbered list", BlockKind::Numbered),
    ("To-do list", BlockKind::Task),
    ("Quote", BlockKind::Quote),
    ("Code block", BlockKind::CodeBlock),
];

/// O submenu "Inserir": os blocos do menu "/" que não são transformar uma linha.
const INSERT_MENU: [SlashItem; 11] = [
    SlashItem::Table,
    SlashItem::Rule,
    SlashItem::Callout,
    SlashItem::Columns(2),
    SlashItem::Columns(3),
    SlashItem::CodeBlock,
    SlashItem::Equation,
    SlashItem::Mermaid,
    SlashItem::Image,
    SlashItem::NoteEmbed,
    SlashItem::Contents,
];

const NO_HEADINGS: &str = "This note has no headings, so there is no table of contents to insert.";
const NO_UNDERLINE: &str =
    "Underline does not work here: code, properties, equations, rules, link definitions or HTML.";
const OPEN_FENCE: &str = "This code block was never closed. Close it before inserting a block.";

/// Um submenu do botão direito: rola se a janela for baixa.
fn menu_list(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    crate::theme::menu_style(ui);
    let height = (ui.ctx().content_rect().height() - 32.0).max(120.0);
    egui::ScrollArea::vertical()
        .max_height(height)
        .show(ui, |ui| {
            ui.set_min_width(200.0);
            add(ui);
        });
}

/// Um item de submenu; `probe` é o nome dele nos testes de tela.
fn menu_entry(ui: &mut egui::Ui, probe: &str, label: &str, shortcut: &str, enabled: bool) -> bool {
    let mut button = egui::Button::new(rustidian::i18n::t(label));
    if !shortcut.is_empty() {
        button = button.shortcut_text(shortcut);
    }
    let response = ui.add_enabled(enabled, button);
    crate::ui_probe::record(ui.ctx(), format!("editor-menu:{probe}"), response.rect);
    response.clicked()
}

/// What the palette's table commands do to the note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableEdit {
    /// A new table (already written as Markdown) where the caret is, as a paragraph of its own.
    New(String),
    /// The selected text, tab, `;` or `,` separated, as a table.
    FromSelection,
    /// Align the pipes of the table the caret is in.
    FormatAtCaret,
    /// Align the pipes of every table in the note.
    FormatAll,
}

impl TableEdit {
    /// The note after the command and the caret (in characters) that follows it, or a message
    /// for the person when there is nothing to do. `characters` is the selection.
    fn apply(&self, text: &str, characters: Range<usize>) -> Result<(String, usize), &'static str> {
        let byte = |character: usize| {
            text.char_indices()
                .nth(character)
                .map_or(text.len(), |(index, _)| index)
        };
        let (start, end) = (byte(characters.start), byte(characters.end));
        let block = |markdown: &str| {
            let (before, after) = rustidian::tables::block_padding(text, start, end);
            let mut result = text.to_owned();
            result.replace_range(start..end, &format!("{before}{markdown}{after}"));
            // The caret goes into the first cell of the header.
            (result, characters.start + before.chars().count() + 2)
        };
        match self {
            Self::New(markdown) => Ok(block(markdown)),
            Self::FromSelection => rustidian::tables::selection_grid(&text[start..end])
                .map(|grid| block(&rustidian::tables::grid_markdown(&grid)))
                .ok_or(
                    "Selecione linhas com colunas separadas por tabulação, ponto e vírgula ou vírgula (o mesmo número em cada linha).",
                ),
            Self::FormatAtCaret => rustidian::tables::format_at(text, start)
                .map(|result| (result, characters.start))
                .ok_or("O cursor não está numa tabela, ou ela já está alinhada."),
            Self::FormatAll => rustidian::tables::format_all(text)
                .map(|result| (result, characters.start))
                .ok_or("Nenhuma tabela precisa de alinhamento."),
        }
    }
}

/// The note menu's formatting, in Obsidian's order: label, shortcut, markers.
pub(crate) const FORMATS: [(&str, &str, &str, &str); 6] = [
    ("Bold", "Ctrl+B", "**", "**"),
    ("Italic", "Ctrl+I", "*", "*"),
    ("Strikethrough", "", "~~", "~~"),
    ("Highlight", "Ctrl+Shift+H", "==", "=="),
    ("Code", "", "`", "`"),
    ("Link", "", "[[", "]]"),
];

#[derive(Clone, PartialEq)]
struct LiveImage {
    range: Range<usize>,
    block: Option<Range<usize>>,
    uri: String,
    size: egui::Vec2,
    math: Option<usize>,
    note: Option<crate::note_embed_ui::Embed>,
    /// O diagrama e a posição dele entre os da nota, que não muda quando outro está em edição.
    diagram: Option<(usize, crate::diagram_view::Diagram)>,
}

// Keep the original allocation alive so its pointer identifies the font
// layout safely. One cached value bounds memory while avoiding row/mesh
// cloning again on idle frames and repeated layout passes during typing.
/// Names the statements of the editor's frame that took long (5 Nov: one frame of a note with
/// many links froze for 80 s outside every timed step). `at(line)` charges the time since the
/// last call to the lines before `line`; the report is printed when the frame is dropped.
pub(crate) struct Checkpoints {
    start: std::time::Instant,
    last: std::time::Instant,
    slow: Vec<(u32, u128)>,
}

impl Checkpoints {
    pub(crate) fn new() -> Self {
        let now = std::time::Instant::now();
        Self {
            start: now,
            last: now,
            slow: Vec::new(),
        }
    }

    pub(crate) fn at(&mut self, line: u32) {
        let now = std::time::Instant::now();
        let took = (now - self.last).as_micros();
        self.last = now;
        if took > 100_000 {
            self.slow.push((line, took));
        }
    }
}

impl Drop for Checkpoints {
    fn drop(&mut self) {
        if self.start.elapsed() > std::time::Duration::from_millis(200) {
            for (line, took) in &self.slow {
                eprintln!(
                    "slow: editor show spent {} ms before line {line}",
                    took / 1000
                );
            }
        }
    }
}

/// Run `work`; a step that takes over 200 ms is named on stderr with the note's size, so a
/// large note that stalls shows which step it is (5 Nov: a 611 KB note froze for 83 s).
pub(crate) fn slow<T>(step: &str, bytes: usize, work: impl FnOnce() -> T) -> T {
    let started = std::time::Instant::now();
    let result = work();
    let elapsed = started.elapsed();
    if elapsed > std::time::Duration::from_millis(200) {
        eprintln!(
            "slow: {step} took {} ms ({bytes} bytes)",
            elapsed.as_millis()
        );
    }
    result
}

/// The last galley with everything it was built from. Rebuilding the layout
/// job for an unchanged note costs milliseconds in a large note, so a frame
/// without edits (or a second layouter call in the same frame) reuses it.
struct LayoutCache {
    key: LayoutKey,
    /// The font layout before folds, tables and images reshape it, by
    /// paragraph: an edit lays out only the paragraphs it changed.
    paragraphs: egui::text::ParagraphLayout,
    galley: Arc<egui::Galley>,
}

#[derive(Clone, PartialEq)]
struct LayoutKey {
    version: u64,
    width: f32,
    live: bool,
    plain_text: bool,
    path: std::path::PathBuf,
    active_line: Option<Range<usize>>,
    matched: Option<Range<usize>>,
    images: Vec<LiveImage>,
    hidden: Vec<Range<usize>>,
    tables: Vec<crate::table_ui::Placement>,
    blocks: Vec<live_blocks::LiveBlock>,
    theme: ThemeKey,
    syntax: u64,
    /// Galleys point into the font atlas; a new atlas or scale needs new ones.
    fonts: (u64, f32),
}

/// Everything `layout` reads from the theme.
#[derive(Clone, PartialEq)]
struct ThemeKey {
    style: usize,
    dark: bool,
    scale: f32,
    text: Color32,
    weak: Color32,
    code_background: Color32,
    accent: Color32,
}

impl ThemeKey {
    fn new(ui: &egui::Ui) -> Self {
        let visuals = ui.visuals();
        Self {
            style: Arc::as_ptr(&ui.ctx().global_style()) as usize,
            dark: visuals.dark_mode,
            scale: crate::theme::document_size(ui, 1.0),
            text: visuals.text_color(),
            weak: visuals.weak_text_color(),
            code_background: visuals.code_bg_color,
            accent: visuals.hyperlink_color,
        }
    }
}

struct Decorations<'a> {
    live: bool,
    active_line: Option<&'a Range<usize>>,
    matched: Option<&'a Range<usize>>,
    images: &'a [LiveImage],
}

/// Index the final wrapped rows once; decoration lookups must not rescan the galley.
struct PositionedText<'a> {
    output: &'a egui::text_edit::TextEditOutput,
    row_ends: Vec<usize>,
}

impl<'a> PositionedText<'a> {
    fn new(output: &'a egui::text_edit::TextEditOutput) -> Self {
        let mut character = 0;
        let row_ends = output
            .galley
            .rows
            .iter()
            .map(|row| {
                character += row.char_count_excluding_newline().0;
                let end = character;
                character += usize::from(row.ends_with_newline);
                end
            })
            .collect();
        Self { output, row_ends }
    }

    // Decoration positions prefer the preceding row at a soft-wrap boundary,
    // exactly as CCursor::new does. Interactive caret affinity stays in egui.
    fn at(&self, character: usize) -> egui::Rect {
        self.at_row(character, self.row_of(character))
    }

    fn row_of(&self, character: usize) -> usize {
        self.row_ends
            .partition_point(|&end| end < character)
            .min(self.row_ends.len().saturating_sub(1))
    }

    /// `at(character).bottom()` without finding where in the row the character is.
    fn bottom(&self, character: usize) -> f32 {
        self.output
            .galley
            .rows
            .get(self.row_of(character))
            .map_or(0.0, |row| row.max_y())
    }

    /// Like `at`, but a soft-wrap boundary belongs to the following row, where
    /// an inline image that begins there is laid out.
    fn at_start(&self, character: usize) -> egui::Rect {
        let rows = &self.output.galley.rows;
        let mut row = self
            .row_ends
            .partition_point(|&end| end < character)
            .min(self.row_ends.len().saturating_sub(1));
        if self.row_ends.get(row) == Some(&character)
            && rows
                .get(row)
                .is_some_and(|placed| !placed.ends_with_newline)
            && row + 1 < rows.len()
        {
            row += 1;
        }
        self.at_row(character, row)
    }

    fn at_row(&self, character: usize, row: usize) -> egui::Rect {
        let Some(placed) = self.output.galley.rows.get(row) else {
            return egui::Rect::ZERO;
        };
        let start = if row == 0 {
            0
        } else {
            self.row_ends[row - 1] + usize::from(self.output.galley.rows[row - 1].ends_with_newline)
        };
        let x = placed.pos.x + placed.x_offset((character - start).into());
        egui::Rect::from_min_max(egui::pos2(x, placed.min_y()), egui::pos2(x, placed.max_y()))
    }
}

/// Os retangulos (em coordenadas da tela) de uma faixa de caracteres, um por linha do texto.
fn word_rects(positioned: &PositionedText<'_>, chars: &Range<usize>) -> Vec<egui::Rect> {
    let output = positioned.output;
    let rows = &output.galley.rows;
    let mut out = Vec::new();
    let mut row = positioned
        .row_ends
        .partition_point(|&end| end <= chars.start);
    while row < rows.len() {
        let placed = &rows[row];
        let row_start = if row == 0 {
            0
        } else {
            positioned.row_ends[row - 1] + usize::from(rows[row - 1].ends_with_newline)
        };
        if row_start >= chars.end {
            break;
        }
        let from = chars.start.max(row_start) - row_start;
        let to = chars.end.min(positioned.row_ends[row]) - row_start;
        for mut rect in placed.selection_rects(from..to) {
            rect.max.y = placed.height();
            out.push(rect.translate(output.galley_pos.to_vec2() + placed.pos.to_vec2()));
        }
        row += 1;
    }
    out
}

/// Linha ondulada embaixo de `rect`.
fn squiggle(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    let y = rect.bottom() - 1.5;
    let mut points = Vec::new();
    let mut x = rect.left();
    let mut up = false;
    while x < rect.right() {
        points.push(egui::pos2(x, if up { y - 1.5 } else { y }));
        x += 2.5;
        up = !up;
    }
    points.push(egui::pos2(rect.right(), y));
    painter.add(egui::Shape::line(points, Stroke::new(1.0, color)));
}

fn embedded_images(
    ui: &egui::Ui,
    text: &str,
    vault: Option<&rustidian::vault::Vault>,
    from: &std::path::Path,
    maths: &[rustidian::math::Span],
    embeds: &[rustidian::assets::EmbeddedImage],
) -> Vec<LiveImage> {
    let width_limit = (ui.available_width() - 4.0).max(1.0);
    embeds
        .iter()
        .filter_map(|image| {
            if maths.iter().any(|math| {
                math.range.start < image.range.end && math.range.end > image.range.start
            }) {
                return None;
            }
            if text[image.range.clone()].contains('\n') {
                return None;
            }
            let uri = rustidian::assets::image_uri(vault, from, &image.target)?;
            let natural = match ui
                .ctx()
                .try_load_image(&uri, egui::load::SizeHint::Width(width_limit.ceil() as u32))
            {
                Ok(egui::load::ImagePoll::Ready { image }) => {
                    egui::vec2(image.size[0] as f32, image.size[1] as f32)
                }
                Ok(egui::load::ImagePoll::Pending { size: Some(size) }) => size,
                _ => egui::vec2(image.width.unwrap_or(180.0), image.height.unwrap_or(120.0)),
            };
            let width = image.width.unwrap_or(natural.x).min(width_limit);
            let height = image
                .height
                .unwrap_or(natural.y * width / natural.x.max(1.0));
            Some(LiveImage {
                range: image.range.clone(),
                block: None,
                uri,
                size: egui::vec2(width, height),
                math: None,
                note: None,
                diagram: None,
            })
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn live_images(
    ui: &egui::Ui,
    text: &str,
    vault: Option<&rustidian::vault::Vault>,
    from: &std::path::Path,
    parsed: &Markdown,
    active_line: Option<&Range<usize>>,
    open_notes: &[(&std::path::Path, &str)],
    embeds: &[rustidian::assets::EmbeddedImage],
) -> Vec<LiveImage> {
    let mut images = embedded_images(ui, text, vault, from, &parsed.maths, embeds);
    if let Some(vault) = vault {
        let mut occurrences = HashMap::new();
        for image in embeds {
            if !text[image.range.clone()].starts_with("![[")
                || !crate::note_embed_ui::is_note(&image.target)
                || parsed.maths.iter().any(|math| {
                    math.range.start < image.range.end && math.range.end > image.range.start
                })
            {
                continue;
            }
            let occurrence = occurrences.entry(image.target.clone()).or_insert(0usize);
            let id = ui.make_persistent_id(("note-embed", from, &image.target, *occurrence));
            *occurrence += 1;
            let width = (ui.available_width() - 4.0).max(1.0);
            images.push(LiveImage {
                range: image.range.clone(),
                block: None,
                uri: String::new(),
                math: None,
                size: egui::vec2(width, crate::note_embed_ui::height(ui.ctx(), id, width)),
                note: Some(crate::note_embed_ui::Embed {
                    id,
                    source: crate::note_embed_ui::resolve(
                        vault,
                        from,
                        text,
                        open_notes,
                        from,
                        &image.target,
                    ),
                    target: image.target.clone(),
                }),
                diagram: None,
            });
        }
    }
    let diagrams = parsed
        .code_blocks
        .iter()
        .filter(|block| block.language.eq_ignore_ascii_case("mermaid"));
    for (ordinal, block) in diagrams.enumerate() {
        if active_line
            .is_some_and(|line| line.start < block.range.end && line.end >= block.range.start)
        {
            continue;
        }
        let Some(closing) = &block.closing else {
            continue;
        };
        let body = &text[(block.opening.end + 1).min(closing.start)..closing.start];
        if let Ok(Some(diagram)) = crate::diagrams::image(ui, body) {
            let width = (ui.available_width() - 4.0).max(1.0);
            images.push(LiveImage {
                range: block.opening.clone(),
                block: Some(block.range.clone()),
                uri: diagram.uri.clone(),
                size: crate::diagram_view::frame_size(&diagram, width),
                math: None,
                note: None,
                diagram: Some((ordinal, diagram)),
            });
        }
    }
    for (ordinal, math) in parsed.maths.iter().enumerate() {
        if parsed
            .callouts
            .iter()
            .any(|callout| callout.header.contains(&math.range.start))
        {
            continue;
        }
        if active_line
            .is_some_and(|line| line.start < math.range.end && line.end >= math.range.start)
        {
            continue;
        }
        // Inline line breaks cannot be collapsed without moving editing positions.
        if !math.display && text[math.range.clone()].contains('\n') {
            continue;
        }
        let style = parsed
            .spans
            .get(
                parsed
                    .spans
                    .partition_point(|span| span.range.end <= math.range.start),
            )
            .filter(|span| span.range.contains(&math.range.start))
            .map(|span| span.style)
            .unwrap_or_default();
        let color = if let Some([r, g, b, a]) = style.html.color {
            Color32::from_rgba_unmultiplied(r, g, b, a)
        } else if style.link {
            crate::theme::accent(ui)
        } else if style.heading > 0 {
            crate::theme::heading(ui, style.heading)
        } else {
            ui.visuals().text_color()
        };
        if let Ok(Some(formula)) = crate::math_ui::image(
            ui,
            &math.formula,
            math.display,
            crate::theme::prose_size(ui, style.heading),
            color,
        ) {
            let scale = (ui.available_width().max(1.0) / formula.size.x).min(1.0);
            let opening_end = text[math.range.clone()]
                .find('\n')
                .map_or(math.range.end, |offset| math.range.start + offset);
            images.push(LiveImage {
                range: if math.display {
                    math.range.start..opening_end
                } else {
                    math.range.clone()
                },
                block: math.display.then(|| math.range.clone()),
                uri: formula.uri,
                size: formula.size * scale,
                math: Some(ordinal),
                note: None,
                diagram: None,
            });
        }
    }
    images.sort_by_key(|image| image.range.start);
    images
}

pub fn find_bar(ui: &mut egui::Ui, find: &mut Find, tab: &mut Tab, id: egui::Id) {
    if !find.open {
        // A busca guardada tem uma cópia do texto: não fica com a barra fechada.
        find.found = Found::default();
        return;
    }
    let matches = find.matches(&tab.document.text);
    find.selected = find.selected.min(matches.len().saturating_sub(1));
    let mut select = false;
    crate::theme::control_row(ui, |ui| {
        crate::ui_probe::record(ui.ctx(), "find-bar", ui.max_rect());
        let label = ui.add_sized(
            egui::vec2(
                crate::theme::space::XXL + crate::theme::space::S,
                crate::theme::space::CONTROL,
            ),
            egui::Label::new(RichText::new("Buscar").size(14.0)),
        );
        let response = ui.add(crate::theme::text_field(
            TextEdit::singleline(&mut find.query)
                .id_salt("find-note")
                .desired_width(220.0),
        ));
        crate::ui_probe::record(ui.ctx(), "find-input", response.rect);
        crate::ui_probe::record(ui.ctx(), "find-label", label.rect);
        if find.focus {
            response.request_focus();
            find.focus = false;
        }
        if response.changed() {
            find.selected = 0;
            select = true;
        }
        ui.label(
            RichText::new(if matches.is_empty() {
                "Sem resultados".into()
            } else {
                format!("{} / {}", find.selected + 1, matches.len())
            })
            .size(14.0)
            .weak(),
        );
        let previous = ui.button("Anterior");
        crate::ui_probe::record(ui.ctx(), "find-previous", previous.rect);
        if previous.clicked() && !matches.is_empty() {
            find.selected = (find.selected + matches.len() - 1) % matches.len();
            select = true;
        }
        if (ui.button("Próximo").clicked()
            || response.has_focus()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)))
            && !matches.is_empty()
        {
            find.selected = (find.selected + 1) % matches.len();
            select = true;
        }
        ui.toggle_value(&mut find.replacing, "Substituir");
        if ui.button("×").clicked()
            || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            find.open = false;
            select = true;
            ui.memory_mut(|m| m.request_focus(id));
        }
    });
    if find.replacing {
        crate::theme::control_row(ui, |ui| {
            ui.add_sized(
                egui::vec2(
                    crate::theme::space::XXL + crate::theme::space::S,
                    crate::theme::space::CONTROL,
                ),
                egui::Label::new(RichText::new("Por").size(14.0)),
            );
            ui.add(crate::theme::text_field(
                TextEdit::singleline(&mut find.replace).desired_width(220.0),
            ));
            if ui
                .add_enabled(!matches.is_empty(), egui::Button::new("Substituir"))
                .clicked()
                && let Some(range) = matches.get(find.selected)
            {
                let before = tab.document.text.clone();
                replace_chars(&mut tab.document.text, range.clone(), &find.replace);
                replace_undo_step(ui.ctx(), id, find, before, &tab.document.text);
                tab.edited();
            }
            if ui
                .add_enabled(!matches.is_empty(), egui::Button::new("Substituir tudo"))
                .clicked()
            {
                let replaced = replace_every(&tab.document.text, &matches, &find.replace);
                let before = std::mem::replace(&mut tab.document.text, replaced);
                replace_undo_step(ui.ctx(), id, find, before, &tab.document.text);
                tab.edited();
            }
        });
    }
    if select {
        let matches = find.matches(&tab.document.text);
        if let Some(range) = matches.get(find.selected.min(matches.len().saturating_sub(1))) {
            find.restore = Some(range.clone());
            find.restore_since = None;
            let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(range.start),
                CCursor::new(range.end),
            )));
            state.store(ui.ctx(), id);
        }
    }
    ui.separator();
}

/// Um passo no desfazer da nota para a troca da barra de busca, que muda o texto por fora do
/// TextEdit. A seleção do ponto de depois é a que o editor vai ter ao receber o foco (a
/// ocorrência que a barra devolve ao fechar), senão o primeiro Ctrl+Z só moveria o cursor.
fn replace_undo_step(
    ctx: &egui::Context,
    id: egui::Id,
    find: &mut Find,
    before: String,
    after: &str,
) {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    let current = state.cursor.char_range().unwrap_or_default();
    let matches = find.matches(after);
    let next = matches
        .get(find.selected.min(matches.len().saturating_sub(1)))
        .map_or(current, |range| {
            CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end))
        });
    let length = after.chars().count();
    let next = CCursorRange::two(
        CCursor::new(next.secondary.index.0.min(length)),
        CCursor::new(next.primary.index.0.min(length)),
    );
    let mut undoer = state.undoer();
    undoer.add_undo(&(current, before));
    undoer.add_undo(&(next, after.to_owned()));
    state.set_undoer(undoer);
    state.cursor.set_char_range(Some(next));
    state.store(ctx, id);
}

/// Nota CRLF: o cursor entre o `\r` e o `\n` (End, clique no fim da linha, dobras) volta para
/// antes do `\r`; escrever ali deixaria um `\r` solto. `None` se nada precisa mudar.
fn snap_crlf(text: &str, range: CCursorRange) -> Option<CCursorRange> {
    let mut snapped = range;
    let mut changed = false;
    for cursor in [&mut snapped.primary, &mut snapped.secondary] {
        if rustidian::editor::char_byte(text, cursor.index.0)
            .is_some_and(|byte| rustidian::editor::between_crlf(text, byte))
        {
            cursor.index.0 -= 1;
            changed = true;
        }
    }
    changed.then_some(snapped)
}

/// Nota CRLF: antes do TextEdit, Backspace no começo da linha, Delete no fim dela e a seta para a
/// direita passam pelo `\r\n` como por uma quebra só.
///
/// Um cursor que já está entre o `\r` e o `\n` (posto pela busca, por um salto) sai dali antes
/// de a tecla agir, senão o Backspace apagaria só o `\r`.
fn cross_crlf(ui: &egui::Ui, id: egui::Id, text: &str) {
    // Quadro sem tecla que edite ou ande sobre a quebra: nada a contar.
    let relevant = ui.input(|input| input.events.iter().any(touches_line_break));
    if !relevant {
        return;
    }
    let Some(mut state) = TextEditState::load(ui.ctx(), id) else {
        return;
    };
    let Some(mut range) = state.cursor.char_range() else {
        return;
    };
    let mut changed = false;
    if let Some(snapped) = snap_crlf(text, range) {
        range = snapped;
        changed = true;
    }
    if let Some(crossed) = crossed_range(ui, text, range) {
        range = crossed;
        changed = true;
    }
    if changed {
        state.cursor.set_char_range(Some(range));
        state.store(ui.ctx(), id);
    }
}

/// Se o evento escreve, apaga ou anda para a direita a partir do cursor.
fn touches_line_break(event: &egui::Event) -> bool {
    match event {
        egui::Event::Key {
            key: Key::Backspace | Key::Delete | Key::ArrowRight | Key::Enter | Key::Tab,
            pressed: true,
            ..
        }
        | egui::Event::Cut
        | egui::Event::Ime(egui::ImeEvent::Commit(_)) => true,
        egui::Event::Text(text) | egui::Event::Paste(text) => !text.is_empty(),
        _ => false,
    }
}

/// A seleção com que Backspace, Delete e a seta para a direita passam pelo `\r\n` inteiro.
/// `None` se a tecla não é uma dessas ou o cursor não está junto de uma quebra CRLF.
fn crossed_range(ui: &egui::Ui, text: &str, mut range: CCursorRange) -> Option<CCursorRange> {
    let at = range.primary.index.0;
    let byte = rustidian::editor::char_byte(text, at)?;
    let before = text[..byte].ends_with("\r\n");
    let after = text[byte..].starts_with("\r\n");
    if !before && !after {
        return None;
    }
    let key = ui.input(|input| {
        input.events.iter().find_map(|event| match event {
            egui::Event::Key {
                key: key @ (Key::Backspace | Key::Delete | Key::ArrowRight),
                pressed: true,
                modifiers,
                ..
            } => Some((*key, *modifiers)),
            _ => None,
        })
    });
    let (key, modifiers) = key?;
    let empty = at == range.secondary.index.0;
    let plain = !modifiers.ctrl && !modifiers.alt && !modifiers.command;
    match key {
        Key::ArrowRight if after && (empty || modifiers.shift) => {
            range.primary = CCursor::new(at + 1);
            if empty && !modifiers.shift {
                range.secondary = range.primary;
            }
        }
        Key::Backspace if before && empty && plain => range.secondary = CCursor::new(at - 2),
        Key::Delete if after && empty && plain && !modifiers.shift => {
            range.secondary = CCursor::new(at + 2);
        }
        _ => return None,
    }
    Some(range)
}

/// A range copied from a spreadsheet (tab-separated lines) pasted into the text becomes a
/// Markdown table in a paragraph of its own; any other paste is left as it came. Not inside a
/// code fence or on a table line, where the tabs are what the person wants to paste.
fn paste_spreadsheet(ui: &egui::Ui, text: &str, id: egui::Id) {
    let Some(selection) = TextEditState::load(ui.ctx(), id)
        .and_then(|state| state.cursor.char_range())
        .map(|range| range.as_sorted_char_range())
    else {
        return;
    };
    let byte = |character: usize| {
        text.char_indices()
            .nth(character)
            .map_or(text.len(), |(index, _)| index)
    };
    let (start, end) = (byte(selection.start.0), byte(selection.end.0));
    let line = text[..start].rfind('\n').map_or(0, |index| index + 1);
    let fences = text[..line]
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            line.starts_with("```") || line.starts_with("~~~")
        })
        .count();
    if fences % 2 == 1 || text[line..start].trim_start().starts_with('|') {
        return;
    }
    ui.input_mut(|input| {
        for event in &mut input.events {
            if let egui::Event::Paste(pasted) = event
                && let Some(grid) = rustidian::tables::paste_grid(pasted)
            {
                let (before, after) = rustidian::tables::block_padding(text, start, end);
                *pasted = format!("{before}{}{after}", rustidian::tables::grid_markdown(&grid));
                return;
            }
        }
    });
}

fn replace_chars(text: &mut String, range: Range<usize>, replacement: &str) {
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    text.replace_range(offsets[range.start]..offsets[range.end], replacement);
}

/// `text` with every range of `matches` (in characters, in order, not overlapping) replaced,
/// built in one pass: redoing the offsets for each match froze the app on thousands of them.
fn replace_every(text: &str, matches: &[Range<usize>], replacement: &str) -> String {
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    let mut result = String::with_capacity(text.len());
    let mut copied = 0;
    for range in matches {
        result.push_str(&text[copied..offsets[range.start]]);
        result.push_str(replacement);
        copied = offsets[range.end];
    }
    result.push_str(&text[copied..]);
    result
}

/// Make each line the selection touches a heading of `level`, or body text when
/// every one already is that heading, like Obsidian's heading commands; blank
/// lines among several stay blank. Takes and returns the selection in characters.
fn toggle_heading(text: &mut String, characters: Range<usize>, level: usize) -> Range<usize> {
    let byte = |character: usize| {
        text.char_indices()
            .nth(character)
            .map_or(text.len(), |(index, _)| index)
    };
    let (start, end) = (byte(characters.start), byte(characters.end));
    let first = text[..start].rfind('\n').map_or(0, |index| index + 1);
    let last = text[end..]
        .find('\n')
        .map_or(text.len(), |index| end + index);
    let lines: Vec<&str> = text[first..last].split('\n').collect();
    let several = lines.len() > 1;
    let skipped = |line: &str| several && line.trim().is_empty();
    let marker = format!("{} ", "#".repeat(level));
    let prefix = |line: &str| {
        let hashes = line.bytes().take_while(|byte| *byte == b'#').count();
        if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
            hashes + 1
        } else {
            0
        }
    };
    let remove = lines
        .iter()
        .filter(|line| !skipped(line))
        .all(|line| line.starts_with(&marker));
    let mut rebuilt = String::new();
    let mut ends = [characters.start, characters.end];
    let mut mapped = [false; 2];
    let mut old_line = text[..first].chars().count();
    let mut new_line = old_line;
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            rebuilt.push('\n');
        }
        let (old_prefix, new_prefix) = if skipped(line) {
            (0, "")
        } else if remove {
            (prefix(line), "")
        } else {
            (prefix(line), marker.as_str())
        };
        rebuilt.push_str(new_prefix);
        rebuilt.push_str(&line[old_prefix..]);
        let length = line.chars().count();
        for (end, done) in ends.iter_mut().zip(&mut mapped) {
            if !*done && *end <= old_line + length {
                *end = new_line + new_prefix.len() + (*end - old_line).saturating_sub(old_prefix);
                *done = true;
            }
        }
        old_line += length + 1;
        new_line += new_prefix.len() + length - old_prefix + 1;
    }
    text.replace_range(first..last, &rebuilt);
    ends[0]..ends[1]
}

// Completion and Markdown Enter run before TextEdit. Apply only the plain text
// preceding their first key; other editing/navigation stays with TextEdit in order.
fn text_before_action(events: &mut Vec<egui::Event>) -> Option<String> {
    let Some(end) = events.iter().position(|event| {
        matches!(
            event,
            egui::Event::Key {
                key: Key::Tab | Key::Enter,
                pressed: true,
                ..
            }
        )
    }) else {
        return Some(String::new());
    };
    if !events[..end].iter().all(|event| match event {
        egui::Event::Text(_) | egui::Event::Key { pressed: false, .. } => true,
        egui::Event::ModifiersChanged(_) => true,
        egui::Event::Key {
            key:
                Key::ShiftLeft
                | Key::ShiftRight
                | Key::ControlLeft
                | Key::ControlRight
                | Key::AltLeft
                | Key::AltRight
                | Key::SuperLeft
                | Key::SuperRight,
            ..
        } => true,
        egui::Event::Key { key, modifiers, .. } => {
            !modifiers.command
                && !modifiers.ctrl
                && !modifiers.alt
                && !matches!(
                    key,
                    Key::ArrowDown
                        | Key::ArrowLeft
                        | Key::ArrowRight
                        | Key::ArrowUp
                        | Key::Home
                        | Key::End
                        | Key::PageUp
                        | Key::PageDown
                        | Key::Backspace
                        | Key::Delete
                        | Key::Insert
                        | Key::Escape
                        | Key::Copy
                        | Key::Cut
                        | Key::Paste
                )
        }
        _ => false,
    }) {
        return None;
    }
    let mut text = String::new();
    let mut index = 0;
    events.retain(|event| {
        let before = index < end;
        index += 1;
        if before && let egui::Event::Text(value) = event {
            if value != "\n" && value != "\r" {
                text.push_str(value);
            }
            false
        } else {
            true
        }
    });
    Some(text)
}

fn action_matches(
    input: &egui::InputState,
    modifiers: egui::Modifiers,
    keys: &[Key],
) -> Option<usize> {
    let (index, key, event_modifiers) =
        input.events.iter().enumerate().find_map(|(index, event)| {
            if let egui::Event::Key {
                key: key @ (Key::Tab | Key::Enter),
                pressed: true,
                modifiers,
                ..
            } = event
            {
                Some((index, *key, *modifiers))
            } else {
                None
            }
        })?;
    (keys.contains(&key) && event_modifiers.matches_exact(modifiers)).then_some(index)
}

fn consume_action(ui: &egui::Ui, modifiers: egui::Modifiers, keys: &[Key]) -> bool {
    ui.input_mut(|input| {
        if let Some(index) = action_matches(input, modifiers, keys) {
            input.events.remove(index);
            true
        } else {
            false
        }
    })
}

impl Editor {
    pub fn raw_input(
        &mut self,
        ctx: &egui::Context,
        raw: &mut egui::RawInput,
        editing_tab: Option<u64>,
        live: bool,
    ) {
        if let Some((owner, events)) = self.deferred_input.take()
            && Some(owner) == editing_tab
        {
            raw.events.splice(0..0, events);
        }
        self.hold_menu_click(ctx, raw);
        self.tables
            .raw_input(ctx, raw, editing_tab.filter(|_| live));
    }

    /// Keep a right-click on selected or reading text from egui and open the
    /// note menu for it; elsewhere egui places the caret and opens it itself.
    fn hold_menu_click(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let targets = ctx
            .data_mut(|data| data.remove_temp::<Vec<MenuTarget>>(menu_targets_id()))
            .unwrap_or_default();
        let frame = ctx.cumulative_frame_nr();
        raw.events.retain(|event| {
            let egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                ..
            } = event
            else {
                return true;
            };
            if !pressed {
                return !std::mem::take(&mut self.menu_release);
            }
            let layer = ctx.layer_id_at(*pos);
            let under =
                |target: &&MenuTarget| Some(target.layer) == layer && target.rect.contains(*pos);
            if targets
                .iter()
                .filter(under)
                .any(|target| target.area == MenuArea::Native)
            {
                return true;
            }
            let Some(target) = targets.iter().find(under) else {
                return true;
            };
            ctx.data_mut(|data| data.insert_temp(menu_click_id(), (*pos, target.area, frame)));
            self.menu_release = true;
            false
        });
    }

    pub fn highlight(&mut self, tab: &Tab, color: Color) {
        self.edit(tab, Edit::Highlight(color));
    }

    pub fn native_highlight(&mut self, tab: &Tab, color: rustidian::highlight::NativeColor) {
        self.edit(tab, Edit::NativeHighlight(color));
    }

    pub fn insert_text(&mut self, tab: &Tab, text: String) {
        self.edit(
            tab,
            Edit::Insert {
                text,
                caret_back: 0,
            },
        );
    }

    /// H4: a faixa selecionada na nota, em caracteres (ordenada). `None` se não há seleção.
    pub fn selected_chars(&self, tab: &Tab) -> Option<Range<usize>> {
        let (id, range) = self.selection?;
        if id != tab.id() || range.primary.index == range.secondary.index {
            return None;
        }
        let sorted = range.as_sorted_char_range();
        Some(sorted.start.0..sorted.end.0)
    }

    /// H4: troca os caracteres `range` por `text` pelo caminho da edição normal (o Ctrl+Z desfaz).
    pub fn replace_chars(&mut self, tab: &Tab, range: Range<usize>, text: String) {
        self.replace_chars_with(tab, range, text);
    }

    pub fn insert_wiki_link(&mut self, tab: &Tab, text: String) {
        self.edit(
            tab,
            Edit::Insert {
                text,
                caret_back: 2,
            },
        );
    }

    /// The palette's table commands: new table, selection to table, align the pipes.
    pub fn table_command(&mut self, tab: &Tab, command: TableEdit) {
        self.edit(tab, Edit::Table(command));
    }

    fn edit(&mut self, tab: &Tab, operation: Edit) {
        self.pending_edit = Some(PendingEdit {
            tab: tab.id(),
            path: tab.document.path.clone(),
            source: tab.document.text.clone(),
            operation,
            selection: self
                .selection
                .filter(|(id, _)| *id == tab.id())
                .map(|(_, range)| range),
        });
        self.focus = true;
    }

    /// UX v1: a barra de formatação acima do texto selecionado (ver `format_bar_ui`). Sem
    /// seleção não faz nada além de olhar o cursor; a ação escolhida vai pelo mesmo caminho das
    /// edições do menu da nota.
    fn show_format_bar(
        &mut self,
        ui: &egui::Ui,
        tab: &Tab,
        id: egui::Id,
        output: &egui::text_edit::TextEditOutput,
        images: &[LiveImage],
        context_menu_open: bool,
    ) {
        if ui.is_sizing_pass() {
            return;
        }
        let focused = output.response.has_focus();
        let sorted = |range: CCursorRange| {
            let range = range.as_sorted_char_range();
            range.start.0..range.end.0
        };
        // Um clique na barra tirou o foco do editor e o `TextEdit` encolheu a seleção para o
        // cursor; ao recuperar o foco, ela volta como estava.
        let restored = if focused {
            self.format_bar.take_restore(ui.ctx(), tab.id())
        } else {
            None
        };
        if let Some(range) = &restored {
            let both = CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end));
            set_cursor_range(ui.ctx(), id, both);
            self.selection = Some((tab.id(), both));
        }
        let cursor = output
            .cursor_range
            .filter(|range| focused && range.primary.index != range.secondary.index)
            .map(sorted)
            .or_else(|| restored.clone());
        let stored = self
            .selection
            .filter(|(owner, range)| {
                *owner == tab.id() && range.primary.index != range.secondary.index
            })
            .map(|(_, range)| sorted(range));
        let allowed = !context_menu_open
            && self.completion_popup.is_none()
            && !self.multi.is_active(id)
            && !tab.document.is_plain_text()
            && !tab.document.is_image()
            && ui.is_enabled()
            && ui.memory(|memory| memory.allows_interaction(ui.layer_id()));
        let text = &tab.document.text;
        let outcome = self.format_bar.show(
            ui,
            crate::format_bar_ui::Input {
                tab: tab.id(),
                text,
                version: self.source_version,
                focused,
                allowed,
                cursor,
                stored,
            },
            |range| {
                selection_rects(
                    output,
                    CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end)),
                    images,
                    text,
                )
            },
        );
        if outcome.refocus {
            self.focus = true;
            ui.ctx().request_repaint();
        }
        if let Some(action) = outcome.action {
            self.bar_action(ui.ctx(), tab, action);
        }
    }

    /// O texto da seleção guardada para a nota.
    fn selected_text(&self, tab: &Tab) -> Option<String> {
        let range = self.selected_chars(tab)?;
        Some(
            tab.document
                .text
                .chars()
                .skip(range.start)
                .take(range.end - range.start)
                .collect(),
        )
    }

    /// Aplica o que a barra de formatação pediu à seleção guardada.
    fn bar_action(&mut self, ctx: &egui::Context, tab: &Tab, action: crate::format_bar_ui::Action) {
        use crate::format_bar_ui::Action;
        match action {
            Action::Wrap(opening, closing) => self.run_tool(tab, EditTool::Wrap(opening, closing)),
            Action::Underline => self.run_tool(tab, EditTool::Underline),
            Action::Block(kind) => self.run_tool(tab, EditTool::Turn(kind)),
            Action::ExternalLink => self.run_tool(tab, EditTool::ExternalLink),
            Action::ClearFormatting => self.run_tool(tab, EditTool::ClearFormatting),
            Action::Color(color) => self.edit(tab, Edit::NativeHighlight(color)),
            Action::Copy => {
                if let Some(text) = self.selected_text(tab) {
                    ctx.copy_text(text);
                }
                self.focus = true;
            }
            Action::Cut => {
                if let Some(text) = self.selected_text(tab) {
                    ctx.copy_text(text);
                    self.edit(
                        tab,
                        Edit::Insert {
                            text: String::new(),
                            caret_back: 0,
                        },
                    );
                }
            }
            Action::SearchSelection => {
                if let Some(text) = self.selected_text(tab) {
                    self.search_request =
                        Some(text.split_whitespace().collect::<Vec<_>>().join(" "));
                }
            }
            Action::History => self.history_request = Some(rustidian::commands::PASSAGE_HISTORY),
            Action::Comment => self.run_tool(tab, EditTool::Comment),
            Action::ResolveComment => self.run_tool(tab, EditTool::ResolveComment),
        }
    }

    /// A entrada única das ações de edição: barra, botão direito e paleta.
    pub fn run_tool(&mut self, tab: &Tab, tool: EditTool) {
        match tool {
            EditTool::Wrap(opening, closing) => self.edit(tab, Edit::Wrap(opening, closing)),
            EditTool::Underline => self.edit(tab, Edit::Underline),
            EditTool::ExternalLink => self.edit(tab, Edit::ExternalLink),
            EditTool::ClearFormatting => self.edit(tab, Edit::ClearFormatting),
            EditTool::Turn(kind) => self.edit(tab, Edit::Block(kind)),
            EditTool::Insert(SlashItem::Image) => {
                let selection = self
                    .selection
                    .filter(|(id, _)| *id == tab.id())
                    .map(|(_, range)| range);
                self.request_image(tab, ImageTarget::Cursor(selection));
            }
            EditTool::Insert(item) => self.edit(tab, Edit::InsertBlock(item)),
            EditTool::Comment => self.start_comment(tab),
            EditTool::ResolveComment => {
                let character = self
                    .selection
                    .filter(|(id, _)| *id == tab.id())
                    .map_or(0, |(_, range)| range.primary.index.0);
                let at = byte_of(&tab.document.text, character);
                self.edit(tab, Edit::ResolveComment { at });
            }
        }
    }

    /// Abre a janelinha do comentário para o trecho selecionado, ou diz por que ali não dá.
    fn start_comment(&mut self, tab: &Tab) {
        use rustidian::blocks::{Refusal, comment_target};
        let text = &tab.document.text;
        let bytes = self
            .selection
            .filter(|(id, _)| *id == tab.id())
            .map_or(0..0, |(_, range)| {
                let range = range.as_sorted_char_range();
                byte_of(text, range.start.0)..byte_of(text, range.end.0)
            });
        let refusal = if rustidian::excalidraw::e_desenho(&tab.document.path, text) {
            Some(Refusal::Forbidden)
        } else {
            comment_target(text, bytes.clone()).err()
        };
        if let Some(refusal) = refusal {
            self.error = Some(refusal.message().into());
            self.refocus = true;
            return;
        }
        self.comment_prompt = Some(CommentPrompt {
            tab: tab.id(),
            path: tab.document.path.clone(),
            source: text.clone(),
            bytes,
            message: String::new(),
            focus: true,
            refused: None,
        });
        // A barra devolve o teclado ao editor; aqui ele vai para o campo da janelinha.
        self.focus = false;
    }

    fn show_comment_prompt(&mut self, ui: &egui::Ui, tab: &Tab) {
        let Some(prompt) = self
            .comment_prompt
            .as_mut()
            .filter(|prompt| prompt.tab == tab.id() && !ui.is_sizing_pass())
        else {
            return;
        };
        let t = rustidian::i18n::t;
        let (mut submit, mut cancel) = (false, false);
        let modal = egui::Modal::new(egui::Id::unique("comment-prompt")).show(ui.ctx(), |ui| {
            ui.set_width(360.0);
            ui.strong(t("Comment"));
            let quoted = prompt.source.get(prompt.bytes.clone()).unwrap_or("").trim();
            ui.add(egui::Label::new(RichText::new(quoted).weak()).truncate());
            ui.add_space(crate::theme::space::S);
            let field = ui.add(
                TextEdit::singleline(&mut prompt.message)
                    .desired_width(f32::INFINITY)
                    .hint_text(t("Write the comment")),
            );
            if field.changed() {
                prompt.refused = None;
            }
            crate::ui_probe::record(ui.ctx(), "comment-prompt:field", field.rect);
            // Pede até o campo ter o teclado: no quadro em que a janelinha abre, o editor ainda
            // pode tomá-lo de volta.
            if prompt.focus {
                if field.has_focus() {
                    prompt.focus = false;
                } else {
                    field.request_focus();
                    ui.ctx().request_repaint();
                }
            }
            submit |= field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            if let Some(reason) = prompt.refused {
                ui.add_space(crate::theme::space::S);
                let shown = ui.colored_label(ui.visuals().error_fg_color, reason);
                crate::ui_probe::record(ui.ctx(), "comment-prompt:refused", shown.rect);
            }
            ui.add_space(crate::theme::space::S);
            ui.horizontal(|ui| {
                let confirm = ui.button(t("Comment"));
                crate::ui_probe::record(ui.ctx(), "comment-prompt:confirm", confirm.rect);
                submit |= confirm.clicked();
                cancel |= ui.button(t("Cancel")).clicked();
            });
        });
        cancel |= modal.should_close();
        if cancel {
            self.comment_prompt = None;
            self.focus = true;
        } else if submit && !prompt.message.trim().is_empty() {
            // Ensaia antes de fechar: recusado, a janelinha fica, com o que foi digitado.
            let refused = if prompt.path != tab.document.path || prompt.source != tab.document.text
            {
                Some(t("This note changed: select the text again."))
            } else {
                rustidian::blocks::add_comment(
                    &mut prompt.source.clone(),
                    prompt.bytes.clone(),
                    &self.comment_author,
                    &prompt.message,
                    chrono::Local::now().date_naive(),
                )
                .err()
                .map(rustidian::blocks::Refusal::message)
            };
            if refused.is_some() {
                prompt.refused = refused;
                prompt.focus = true;
                ui.ctx().request_repaint();
                return;
            }
            let Some(prompt) = self.comment_prompt.take() else {
                return;
            };
            self.focus = true;
            let characters = |byte: usize| CCursor::new(prompt.source[..byte].chars().count());
            let selection =
                CCursorRange::two(characters(prompt.bytes.start), characters(prompt.bytes.end));
            self.edit(
                tab,
                Edit::Comment {
                    bytes: prompt.bytes.clone(),
                    message: prompt.message.clone(),
                },
            );
            if let Some(pending) = self.pending_edit.as_mut() {
                pending.selection = Some(selection);
            }
        }
        ui.ctx().request_repaint();
    }

    fn request_image(&mut self, tab: &Tab, target: ImageTarget) {
        // Numa cerca aberta não há onde pôr a imagem: avisa antes de abrir o seletor.
        if let ImageTarget::Cursor(range) = &target {
            let end = tab.document.text.chars().count();
            let selection = range.map_or(end..end, |range| {
                let range = range.as_sorted_char_range();
                range.start.0..range.end.0
            });
            if rustidian::editor::inside_open_fence(&tab.document.text, selection) {
                self.error = Some(rustidian::i18n::t(OPEN_FENCE).into());
                return;
            }
        }
        self.image_request = Some(ImageRequest {
            tab: tab.id(),
            path: tab.document.path.clone(),
            source: tab.document.text.clone(),
            target,
        });
    }

    /// Põe `![[link]]` onde a imagem foi pedida, num passo só do desfazer.
    pub fn place_image(&mut self, tab: &Tab, target: ImageTarget, link: String) {
        let selection = match &target {
            ImageTarget::Cursor(range) => *range,
            ImageTarget::Slash(query) => Some(CCursorRange::one(CCursor::new(query.range.end))),
        };
        self.edit(tab, Edit::PlaceImage { target, link });
        if let Some(pending) = self.pending_edit.as_mut() {
            pending.selection = selection.or(pending.selection);
        }
    }

    /// Os submenus "Formatar" e "Inserir" do botão direito; `true` se algo foi escolhido.
    fn note_menu_tools(&mut self, ui: &mut egui::Ui, tab: &Tab, selected: bool) -> bool {
        let t = rustidian::i18n::t;
        let mut chosen = None;
        let format = ui.menu_button(t("Format"), |ui| {
            menu_list(ui, |ui| {
                for (label, shortcut, tool) in FORMAT_MENU {
                    let enabled = selected || tool != EditTool::ClearFormatting;
                    if menu_entry(ui, &format!("format:{label}"), label, shortcut, enabled) {
                        chosen = Some(tool);
                    }
                }
                ui.separator();
                let turn = ui.menu_button(t("Turn into"), |ui| {
                    menu_list(ui, |ui| {
                        for (label, kind) in TURN_MENU {
                            if menu_entry(ui, &format!("turn:{label}"), label, "", true) {
                                chosen = Some(EditTool::Turn(kind));
                            }
                        }
                    });
                });
                crate::ui_probe::record(ui.ctx(), "editor-menu:Turn into", turn.response.rect);
            });
        });
        crate::ui_probe::record(ui.ctx(), "editor-menu:Format", format.response.rect);
        let insert = ui.menu_button(t("Insert"), |ui| {
            menu_list(ui, |ui| {
                for item in INSERT_MENU {
                    let label = item.english();
                    if menu_entry(ui, &format!("insert:{label}"), label, "", true) {
                        chosen = Some(EditTool::Insert(item));
                    }
                }
            });
        });
        crate::ui_probe::record(ui.ctx(), "editor-menu:Insert", insert.response.rect);
        let Some(tool) = chosen else {
            return false;
        };
        self.run_tool(tab, tool);
        true
    }

    /// Item do menu "/" escolhido. Imagem pede o arquivo antes de mexer na nota, e o sumário de
    /// uma nota sem títulos só avisa.
    fn choose_slash(
        &mut self,
        ctx: &egui::Context,
        tab: &mut Tab,
        id: egui::Id,
        query: &rustidian::editor::SlashQuery,
        item: SlashItem,
    ) {
        match item {
            SlashItem::Image => {
                self.slash.dismiss();
                self.request_image(tab, ImageTarget::Slash(query.clone()));
            }
            SlashItem::Contents if !rustidian::editor::has_headings(&tab.document.text) => {
                self.slash.dismiss();
                self.error = Some(rustidian::i18n::t(NO_HEADINGS).into());
            }
            _ => apply_slash_item(ctx, tab, id, query, item),
        }
    }

    /// Troca os caracteres `range` por `text` pelo mesmo caminho do menu da nota
    /// (desfazer, `tab.edited()` e autosave).
    fn replace_chars_with(&mut self, tab: &Tab, range: Range<usize>, text: String) {
        self.edit(
            tab,
            Edit::Insert {
                text,
                caret_back: 0,
            },
        );
        if let Some(pending) = self.pending_edit.as_mut() {
            pending.selection = Some(CCursorRange::two(
                CCursor::new(range.start),
                CCursor::new(range.end),
            ));
        }
    }

    /// Item 19: aplica o bloco que a alça soltou. O texto muda de uma vez só, então um Ctrl+Z
    /// devolve tudo; a seleção fica no bloco movido. Roda no fim do quadro, depois de tudo o que
    /// lê o texto por posição.
    fn apply_block_move(
        &mut self,
        ctx: &egui::Context,
        tab: &mut Tab,
        id: egui::Id,
        movement: crate::block_drag_ui::Move,
    ) {
        let before = tab.document.text.clone();
        let mut state = TextEditState::load(ctx, id).unwrap_or_default();
        let selection = state.cursor.char_range().unwrap_or_default();
        let Some(range) = self.block_drag.apply(&mut tab.document.text, movement) else {
            return;
        };
        let text = &tab.document.text;
        let cursor = CCursorRange::two(
            CCursor::new(text[..range.start].chars().count()),
            CCursor::new(text[..range.end].chars().count()),
        );
        let mut undoer = state.undoer();
        undoer.add_undo(&(selection, before));
        undoer.add_undo(&(cursor, text.clone()));
        state.set_undoer(undoer);
        state.cursor.set_char_range(Some(cursor));
        state.store(ctx, id);
        self.selection = Some((tab.id(), cursor));
        tab.edited();
        self.focus = true;
        ctx.request_repaint();
    }

    /// A palavra errada sob `pos` (ponto da tela), com as correcoes dela; `None` fora de uma.
    fn spell_target_at(
        &self,
        tab: &Tab,
        output: &egui::text_edit::TextEditOutput,
        pos: egui::Pos2,
    ) -> Option<SpellTarget> {
        if !self.spelling.active() {
            return None;
        }
        let character = output
            .galley
            .cursor_from_pos(pos - output.galley_pos)
            .index
            .0;
        let word = self
            .spell_words
            .iter()
            .find(|word| word.chars.start <= character && character <= word.chars.end)?;
        // Um clique bem a direita do fim da linha cai no ultimo caractere: tem de estar em cima.
        let positioned = PositionedText::new(output);
        let line = word_rects(&positioned, &word.chars)
            .into_iter()
            .find(|rect| rect.expand(2.0).contains(pos))?;
        let text = tab.document.text.get(word.bytes.clone())?.to_string();
        let suggestions = self.spelling.suggestions(&text);
        Some(SpellTarget {
            tab: tab.id(),
            word: text,
            chars: word.chars.clone(),
            line,
            suggestions,
        })
    }

    /// Sublinha em ondas vermelhas as palavras erradas da parte visivel da nota.
    fn paint_spelling(
        &mut self,
        ui: &egui::Ui,
        positioned: &PositionedText<'_>,
        tab: &Tab,
        live: bool,
    ) {
        self.spell_words.clear();
        #[cfg(test)]
        self.spell_rects.clear();
        if !self.spelling.active() || tab.document.is_plain_text() || tab.document.is_image() {
            return;
        }
        let output = positioned.output;
        let clip = output.text_clip_rect.intersect(ui.clip_rect());
        let rows = &output.galley.rows;
        let (top, bottom) = (
            clip.min.y - output.galley_pos.y,
            clip.max.y - output.galley_pos.y,
        );
        let first = rows.partition_point(|row| row.max_y() < top);
        let last = rows.partition_point(|row| row.min_y() <= bottom);
        if first >= last {
            return;
        }
        let start = if first == 0 {
            0
        } else {
            positioned.row_ends[first - 1] + usize::from(rows[first - 1].ends_with_newline)
        };
        let end = positioned.row_ends[last - 1];
        let (words, incomplete) = self.spelling.flagged(&tab.document.text, start..end, 400);
        if incomplete {
            ui.ctx().request_repaint();
        }
        // A palavra que esta sendo digitada so e marcada depois de uma pausa.
        let now = ui.input(|input| input.time);
        let typing = output.response.has_focus() && now - self.spell_changed_at < 1.2;
        if typing {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(1300));
        }
        let caret = output
            .cursor_range
            .filter(|range| range.primary == range.secondary)
            .map(|range| range.primary.index.0);
        let color = ui.visuals().error_fg_color;
        let painter = ui.painter().with_clip_rect(clip);
        for word in words {
            if live
                && self.parsed.tables.iter().any(|table| {
                    table.range.start < word.bytes.end && table.range.end > word.bytes.start
                })
            {
                continue;
            }
            if typing && caret.is_some_and(|c| word.chars.start <= c && c <= word.chars.end) {
                continue;
            }
            if self
                .drawn_blocks
                .iter()
                .any(|block| block.characters.contains(&word.chars.start))
            {
                continue;
            }
            for rect in word_rects(positioned, &word.chars) {
                if rect.height() > 2.0 && rect.intersects(clip) {
                    squiggle(&painter, rect, color);
                    #[cfg(test)]
                    self.spell_rects.push((word.bytes.clone(), rect));
                }
            }
            self.spell_words.push(word);
        }
    }

    /// Obsidian's editor menu: the clipboard, then formatting for the selection.
    /// Actions run on the selection the editor held when the menu opened.
    fn note_menu(&mut self, ui: &mut egui::Ui, tab: &Tab, id: egui::Id, body_start: usize) {
        crate::theme::menu_style(ui);
        ui.set_min_width(240.0);
        let selected = self
            .selection
            .filter(|(owner, range)| {
                *owner == tab.id() && range.primary.index != range.secondary.index
            })
            .map(|(_, range)| {
                let range = range.as_sorted_char_range();
                tab.document
                    .text
                    .chars()
                    .skip(range.start.0)
                    .take(range.end.0 - range.start.0)
                    .collect::<String>()
            });
        let item = |ui: &mut egui::Ui, label: &str, shortcut: &str, enabled: bool| {
            let mut button = egui::Button::new(rustidian::i18n::t(label));
            if !shortcut.is_empty() {
                button = button.shortcut_text(shortcut);
            }
            let response = ui.add_enabled(enabled, button);
            crate::ui_probe::record(ui.ctx(), format!("editor-menu:{label}"), response.rect);
            response.clicked()
        };
        let mut done = false;
        let spell_target = self.spell_target.clone().filter(|t| t.tab == tab.id());
        if let Some(target) = spell_target.clone() {
            // As sugestões com título e em negrito: no meio dos comandos se confundiam com eles.
            // Recuado como o texto dos botões, para alinhar com as sugestões, e com respiro da
            // borda de cima do menu.
            ui.add_space(crate::theme::space::XS);
            ui.horizontal(|ui| {
                ui.add_space(ui.spacing().button_padding.x);
                ui.label(RichText::new("Sugestões").small().weak());
            });
            for suggestion in &target.suggestions {
                let response = ui.add(egui::Button::new(RichText::new(suggestion).strong()));
                crate::ui_probe::record(
                    ui.ctx(),
                    format!("editor-menu:{suggestion}"),
                    response.rect,
                );
                if response.clicked() {
                    self.replace_chars_with(tab, target.chars.clone(), suggestion.clone());
                    done = true;
                }
            }
            if target.suggestions.is_empty() {
                item(ui, "Sem sugestões", "", false);
            }
            ui.separator();
            if item(ui, "Adicionar ao dicionário", "", true) {
                if let Err(error) = self.spelling.add_to_personal(&target.word) {
                    self.error = Some(format!("Não consegui gravar a lista pessoal: {error}"));
                }
                done = true;
            }
            if item(ui, "Ignorar nesta sessão", "", true) {
                self.spelling.ignore(&target.word);
                done = true;
            }
            ui.separator();
        }
        if item(ui, "Cut", "Ctrl+X", selected.is_some())
            && let Some(text) = &selected
        {
            ui.ctx().copy_text(text.clone());
            self.edit(
                tab,
                Edit::Insert {
                    text: String::new(),
                    caret_back: 0,
                },
            );
            done = true;
        }
        if item(ui, "Copy", "Ctrl+C", selected.is_some())
            && let Some(text) = &selected
        {
            ui.ctx().copy_text(text.clone());
            self.focus = true;
            done = true;
        }
        if item(ui, "Paste", "Ctrl+V", true) {
            // The editor takes focus again in the next frame, then receives the paste.
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            self.focus = true;
            done = true;
        }
        if item(ui, "Select all", "Ctrl+A", true) {
            set_cursor_range(
                ui.ctx(),
                id,
                CCursorRange::two(
                    CCursor::new(body_start),
                    CCursor::new(tab.document.text.chars().count()),
                ),
            );
            self.focus = true;
            done = true;
        }
        ui.separator();
        // Num clique em palavra errada, formatação e histórico vão para um submenu: o menu tinha
        // 25 itens e chegava à borda da janela.
        if spell_target.is_some() {
            let formatted = ui
                .menu_button(rustidian::i18n::t("Formatar e mais"), |ui| {
                    crate::theme::menu_style(ui);
                    self.note_menu_formatting(ui, tab, selected.as_deref())
                })
                .inner;
            done |= formatted == Some(true);
        } else {
            done |= self.note_menu_formatting(ui, tab, selected.as_deref());
        }
        if done {
            ui.close();
            ui.ctx().request_repaint();
        }
    }

    /// Formatação, títulos, busca e histórico do menu da nota; `true` se algum foi escolhido.
    fn note_menu_formatting(
        &mut self,
        ui: &mut egui::Ui,
        tab: &Tab,
        selected: Option<&str>,
    ) -> bool {
        let item = |ui: &mut egui::Ui, label: &str, shortcut: &str, enabled: bool| {
            let mut button = egui::Button::new(rustidian::i18n::t(label));
            if !shortcut.is_empty() {
                button = button.shortcut_text(shortcut);
            }
            let response = ui.add_enabled(enabled, button);
            crate::ui_probe::record(ui.ctx(), format!("editor-menu:{label}"), response.rect);
            response.clicked()
        };
        // Num arquivo de código, "Formatar" e "Inserir" não aparecem: não é Markdown.
        let mut done =
            !tab.document.is_plain_text() && self.note_menu_tools(ui, tab, selected.is_some());
        if !tab.document.is_plain_text() {
            if item(ui, "Comment", "", selected.is_some()) {
                self.run_tool(tab, EditTool::Comment);
                done = true;
            }
            // O comentário do clique direito (ou, pelo teclado, o do cursor).
            let character = self
                .menu_at
                .filter(|(owner, _)| *owner == tab.id())
                .map_or_else(
                    || {
                        self.selection
                            .filter(|(owner, _)| *owner == tab.id())
                            .map_or(0, |(_, range)| range.primary.index.0)
                    },
                    |(_, character)| character,
                );
            let at = byte_of(&tab.document.text, character);
            let key = (tab.id(), self.source_version, tab.document.text.len(), at);
            let commented = match self.menu_comment {
                Some((found, commented)) if found == key => commented,
                _ => {
                    let text = &tab.document.text;
                    let commented = !rustidian::excalidraw::e_desenho(&tab.document.path, text)
                        && rustidian::blocks::note_at(text, at).is_some();
                    self.menu_comment = Some((key, commented));
                    commented
                }
            };
            if commented && item(ui, "Resolve comment", "", true) {
                self.edit(tab, Edit::ResolveComment { at });
                done = true;
            }
        }
        for (label, shortcut, opening, closing) in FORMATS {
            if item(ui, label, shortcut, true) {
                self.edit(tab, Edit::Wrap(opening, closing));
                done = true;
            }
        }
        ui.separator();
        for level in 1..=3 {
            if item(ui, format!("Heading {level}").as_str(), "", true) {
                self.edit(tab, Edit::Heading(level));
                done = true;
            }
        }
        if let Some(text) = selected {
            ui.separator();
            if item(ui, "Search for selection", "", true) {
                self.search_request = Some(text.split_whitespace().collect::<Vec<_>>().join(" "));
                done = true;
            }
        }
        // Histórico H3/H4
        ui.separator();
        if item(ui, "Achar o que apaguei", "", true) {
            self.history_request = Some(rustidian::commands::FIND_ERASED);
            done = true;
        }
        if item(ui, "Versões deste trecho", "", selected.is_some()) {
            self.history_request = Some(rustidian::commands::PASSAGE_HISTORY);
            done = true;
        }
        if done {
            ui.close();
        }
        done
    }

    fn import_images(
        &mut self,
        ui: &egui::Ui,
        tab: &Tab,
        id: egui::Id,
        vault: Option<&mut rustidian::vault::Vault>,
    ) -> Option<(String, egui::Pos2)> {
        use image::ImageEncoder;
        if !ui.is_enabled()
            || ui.is_sizing_pass()
            || !ui
                .ctx()
                .memory(|memory| memory.allows_interaction(ui.layer_id()))
            || tab.document.is_plain_text()
        {
            return None;
        }
        let vault = vault?;
        let paste = self.has_focus(ui.ctx(), id);
        let drop_rect = egui::Rect::from_min_max(
            ui.cursor().min,
            egui::pos2(ui.max_rect().right(), ui.clip_rect().bottom()),
        )
        .intersect(ui.clip_rect());
        let drop_at = ui
            .input(|input| input.pointer.hover_pos())
            .filter(|pos| drop_rect.contains(*pos));
        crate::ui_probe::record(ui.ctx(), "image-drop-target", drop_rect);
        ui.input_mut(|input| {
            if paste {
                for event in &mut input.events {
                    if let egui::Event::PasteImage(image) = event {
                        let saved = (|| {
                            let rgba: Vec<u8> = image
                                .pixels
                                .iter()
                                .flat_map(|pixel| pixel.to_srgba_unmultiplied())
                                .collect();
                            let mut png = Vec::new();
                            image::codecs::png::PngEncoder::new_with_quality(
                                &mut png,
                                image::codecs::png::CompressionType::Fast,
                                image::codecs::png::FilterType::Adaptive,
                            )
                            .write_image(
                                &rgba,
                                image.size[0]
                                    .try_into()
                                    .map_err(|_| "A imagem é larga demais.")?,
                                image.size[1]
                                    .try_into()
                                    .map_err(|_| "A imagem é alta demais.")?,
                                image::ExtendedColorType::Rgba8,
                            )
                            .map_err(|error| {
                                format!("Não foi possível codificar a imagem colada: {error}")
                            })?;
                            let name = format!(
                                "Pasted image {}.png",
                                chrono::Local::now().format("%Y%m%d%H%M%S")
                            );
                            vault.import_attachment(std::path::Path::new(&name), &png)
                        })();
                        *event = match saved {
                            Ok(path) => egui::Event::Paste(format!(
                                "![[{}]]",
                                rustidian::paths::wiki_destination(&path)
                            )),
                            Err(error) => {
                                self.error = Some(error);
                                egui::Event::Paste(String::new())
                            }
                        };
                    }
                }
            }
            let pos = drop_at?;
            let mut links = Vec::new();
            for file in std::mem::take(&mut input.raw.dropped_files) {
                if !rustidian::assets::is_image(file.path()) {
                    input.raw.dropped_files.push(file);
                    continue;
                }
                let saved = (|| {
                    if let Ok(relative) = file.path().strip_prefix(&vault.root)
                        && vault.attachments.iter().any(|path| path == relative)
                    {
                        return Ok(relative.to_path_buf());
                    }
                    let bytes = file.bytes()?;
                    let name = file.path().file_name().ok_or("Nome de imagem inválido.")?;
                    vault.import_attachment(std::path::Path::new(name), &bytes)
                })();
                match saved {
                    Ok(path) => links.push(format!(
                        "![[{}]]",
                        rustidian::paths::wiki_destination(&path)
                    )),
                    Err(error) => self.error = Some(error),
                }
            }
            (!links.is_empty()).then(|| (links.join("\n"), pos))
        })
    }

    pub fn has_focus(&self, ctx: &egui::Context, id: egui::Id) -> bool {
        ctx.memory(|memory| memory.has_focus(id)) || self.tables.has_focus(ctx, id)
    }

    fn choose_link_candidate(
        &mut self,
        ctx: &egui::Context,
        tab: &mut Tab,
        id: egui::Id,
        completion: &rustidian::editor::LinkCompletion,
        candidate: &LinkCandidate,
    ) {
        if let Some((path, block)) = &candidate.block {
            self.block_completion = Some(BlockCompletion {
                tab: tab.id(),
                path: path.clone(),
                block: block.clone(),
                completion: completion.clone(),
                prefix: candidate.target.clone(),
            });
        } else {
            let caret = complete_link(&mut tab.document.text, completion, &candidate.target);
            set_cursor(ctx, id, caret);
            tab.edited();
        }
        ctx.memory_mut(|memory| memory.request_focus(id));
    }

    /// O menu "/" no cursor, se há um (ver `slash_menu_ui`). Fica de fora a nota de texto puro, a
    /// seleção não vazia e a linha em que o autocompletar do `[[` já está aberto.
    fn slash_open(
        &mut self,
        tab: &Tab,
        cursor: CCursorRange,
    ) -> Option<crate::slash_menu_ui::Open> {
        if tab.document.is_plain_text()
            || cursor.primary != cursor.secondary
            || self
                .completion_at(&tab.document.text, cursor.primary.index.0)
                .is_some()
        {
            return None;
        }
        self.slash.sync(
            &tab.document.path,
            &tab.document.text,
            cursor.primary.index.0,
        )
    }

    /// O link `[[` sendo escrito em `caret`, com a análise que o editor já tem deste texto.
    fn completion_at(&self, text: &str, caret: usize) -> Option<rustidian::editor::LinkCompletion> {
        link_completion_with(text, caret, || {
            (self.source == text).then_some(&self.parsed)
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        tab: &mut Tab,
        id: egui::Id,
        find: &mut Find,
        files: &mut FileMatcher,
        mut vault: Option<&mut rustidian::vault::Vault>,
        open_notes: &[(&std::path::Path, &str)],
    ) -> Option<String> {
        let mut cp = Checkpoints::new();
        cp.at(1349);
        if self
            .reveal
            .as_ref()
            .is_some_and(|(target, _)| *target == tab.id())
        {
            let (_, range) = self.reveal.take().expect("target tab was checked");
            self.jump = Some(range.start);
            self.focus_range = Some((
                id,
                CCursorRange::two(CCursor::new(range.end), CCursor::new(range.start)),
            ));
            self.focus = true;
        }
        cp.at(1362);
        let dropped = self.import_images(ui, tab, id, vault.as_deref_mut());
        if !tab.document.is_plain_text() && ui.memory(|memory| memory.has_focus(id)) {
            paste_spreadsheet(ui, &tab.document.text, id);
        }
        cp.at(1363);
        let vault = vault.as_deref();
        cp.at(1364);
        if let Some(vault) = vault {
            let mut local = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            let shared = ui.ctx().data_mut(|data| {
                data.get_temp_mut_or_default::<Histories>(histories(&vault.root))
                    .entry(tab.document.path.clone())
                    .or_insert_with(|| local.clone())
                    .clone()
            });
            local.share_undoer_with(&shared);
            local.store(ui.ctx(), id);
        }
        cp.at(1375);
        self.show_comment_prompt(ui, tab);
        if self.pending_edit.as_ref().is_some_and(|edit| {
            edit.tab != tab.id()
                || edit.path != tab.document.path
                || edit.source != tab.document.text
        }) {
            self.pending_edit = None;
            self.error = Some("Esta nota mudou antes de a edição ser aplicada. Selecione o texto ou o ponto de inserção de novo.".into());
            ui.ctx().request_repaint();
        }
        cp.at(1384);
        if self.refocus && ui.memory(|memory| memory.allows_interaction(ui.layer_id())) {
            ui.memory_mut(|memory| memory.request_focus(id));
            self.refocus = false;
        }
        if self.focus {
            // A closing modal remains the top interaction layer for one pass.
            // Keep the request until the editor can register its focus interest.
            if !ui.is_sizing_pass() && ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
            {
                ui.memory_mut(|memory| memory.request_focus(id));
            }
            ui.ctx().request_repaint();
        }
        cp.at(1393);
        let live = tab.view == rustidian::tab::View::Live;
        cp.at(1394);
        let callout_input = ui.input(|input| input.events.iter().any(|event| matches!(
            event,
            egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Cut | egui::Event::Ime(_)
        ) || matches!(event, egui::Event::Key { key, pressed: true, .. } if !matches!(key, Key::S | Key::Escape))));
        cp.at(1398);
        self.tables.begin(ui, tab, id, live);
        cp.at(1399);
        let mut callout_change = None;
        cp.at(1400);
        let mut follow = None;
        cp.at(1401);
        let header_end = if live {
            rustidian::metadata::frontmatter(&tab.document.text)
                .ok()
                .flatten()
                .map_or(0, |properties| properties.range.end)
        } else {
            0
        };
        cp.at(1409);
        let body_start = tab.document.text[..header_end].chars().count();
        cp.at(1410);
        cp.at(1426);
        if body_start > 0 && ui.memory(|memory| memory.has_focus(id)) {
            let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            if let Some(mut cursor) = state.cursor.char_range() {
                cursor.primary.index.0 = cursor.primary.index.0.max(body_start);
                cursor.secondary.index.0 = cursor.secondary.index.0.max(body_start);
                if ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, Key::A)) {
                    cursor = CCursorRange::two(
                        CCursor::new(body_start),
                        CCursor::new(tab.document.text.chars().count()),
                    );
                }
                if cursor.is_empty() && cursor.primary.index.0 == body_start {
                    ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Backspace));
                }
                state.cursor.set_char_range(Some(cursor));
                state.store(ui.ctx(), id);
            }
        }
        cp.at(1444);
        let jump = self.jump.take();
        cp.at(1445);
        if let Some(character) = jump {
            set_cursor(ui.ctx(), id, character);
        }
        cp.at(1448);
        if let Some((target, range)) = self.focus_range {
            if target != id {
                self.focus_range = None;
            } else {
                ui.memory_mut(|memory| memory.request_focus(id));
                if ui.memory(|memory| memory.owns_ime_events(id)) {
                    set_cursor_range(ui.ctx(), id, range);
                    self.focus_range = None;
                }
                ui.ctx().request_repaint();
            }
        }
        cp.at(1460);
        // R17: com vários cursores o teclado passa por `multicursor` antes do TextEdit.
        self.multi.before_show(ui, tab, id, header_end);
        let mut action_handled = false;
        cp.at(1461);
        let mut action_ready = true;
        cp.at(1462);
        if ui.memory(|m| m.has_focus(id)) {
            let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            if let Some(mut selection) = state.cursor.char_range() {
                if let Some(text) = ui.input_mut(|input| {
                    // Let the text widget pair punctuation before a queued editor action.
                    let native_text = !tab.document.is_plain_text()
                        && input
                            .events
                            .iter()
                            .take_while(|event| {
                                !matches!(
                                    event,
                                    egui::Event::Key {
                                        key: Key::Tab | Key::Enter,
                                        pressed: true,
                                        ..
                                    }
                                )
                            })
                            .any(|event| {
                                matches!(event, egui::Event::Text(text)
                            if text.chars().any(|c| !c.is_alphanumeric() && !c.is_whitespace()))
                            });
                    if native_text {
                        None
                    } else {
                        text_before_action(&mut input.events)
                    }
                }) {
                    if !text.is_empty() {
                        let mut undoer = state.undoer();
                        if !selection.is_empty() {
                            undoer.add_undo(&(selection, tab.document.text.clone()));
                        }
                        undoer.feed_state(
                            ui.input(|input| input.time),
                            &(selection, tab.document.text.clone()),
                        );
                        let range = selection.as_sorted_char_range();
                        let caret = range.start.0 + text.chars().count();
                        replace_chars(&mut tab.document.text, range.start.0..range.end.0, &text);
                        selection = CCursorRange::one(CCursor::new(caret));
                        state.cursor.set_char_range(Some(selection));
                        undoer.feed_state(
                            ui.input(|input| input.time),
                            &(selection, tab.document.text.clone()),
                        );
                        state.set_undoer(undoer);
                        state.store(ui.ctx(), id);
                        tab.edited();
                    }
                } else {
                    action_ready = false;
                    // Apply preceding native edits before a queued Tab or Enter.
                    let events = ui.input_mut(|input| {
                        let index = input.events.iter().position(|event| {
                            matches!(
                                event,
                                egui::Event::Key {
                                    key: Key::Tab | Key::Enter,
                                    pressed: true,
                                    ..
                                }
                            )
                        })?;
                        Some(input.events.split_off(index))
                    });
                    if let Some(events) = events {
                        self.deferred_input = Some((tab.id(), events));
                        ui.ctx().request_repaint();
                    }
                }
            } else {
                action_ready = false;
            }
        }
        cp.at(1538);
        if action_ready && !self.multi.is_active(id) && ui.memory(|m| m.has_focus(id)) {
            let cursor_range =
                TextEditState::load(ui.ctx(), id).and_then(|s| s.cursor.char_range());
            let cursor = cursor_range.map(|c| c.primary.index.0);
            if let Some(cursor) = cursor {
                let completion = self.completion_at(&tab.document.text, cursor);
                let key = completion
                    .as_ref()
                    .map(|c| {
                        format!(
                            "{}:{}:{}",
                            tab.document.path.display(),
                            c.range.start,
                            c.query
                        )
                    })
                    .unwrap_or_default();
                if self.completion_key != key {
                    self.completion_key = key;
                    self.completion_selected = 0;
                    self.completion_dismissed = false;
                }
                // Ctrl+Enter segue o link numa aba nova; Ctrl+Alt+Enter, no outro painel; Alt+Enter,
                // na mesma aba (como no Obsidian), e Alt+← volta.
                if consume_action(ui, egui::Modifiers::COMMAND, &[Key::Enter])
                    || consume_action(ui, egui::Modifiers::ALT, &[Key::Enter])
                    || consume_action(
                        ui,
                        egui::Modifiers::COMMAND | egui::Modifiers::ALT,
                        &[Key::Enter],
                    )
                {
                    follow = link_at(&tab.document.text, cursor);
                    action_handled = true;
                } else if let Some(completion) = completion
                    && !self.completion_dismissed
                {
                    let candidates =
                        link_candidates(vault, &tab.document, &completion, files, open_notes);
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                        self.completion_dismissed = true;
                    }
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown)) {
                        self.completion_selected =
                            (self.completion_selected + 1).min(candidates.len().saturating_sub(1));
                    }
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp)) {
                        self.completion_selected = self.completion_selected.saturating_sub(1);
                    }
                    if let Some(candidate) = candidates.get(self.completion_selected)
                        && consume_action(ui, egui::Modifiers::NONE, &[Key::Tab, Key::Enter])
                    {
                        self.choose_link_candidate(ui.ctx(), tab, id, &completion, candidate);
                        action_handled = true;
                    }
                } else if let Some(open) =
                    cursor_range.and_then(|range| self.slash_open(tab, range))
                {
                    // O menu "/" aberto: as teclas são dele antes do TextEdit (e do Enter da lista).
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                        self.slash.dismiss();
                    } else {
                        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown)) {
                            self.slash.step(true, &open);
                        }
                        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp)) {
                            self.slash.step(false, &open);
                        }
                        if consume_action(ui, egui::Modifiers::NONE, &[Key::Tab, Key::Enter]) {
                            let item = self.slash.selected(&open);
                            self.choose_slash(ui.ctx(), tab, id, &open.query, item);
                            action_handled = true;
                        }
                    }
                }
            }
        }
        cp.at(1587);
        if action_ready && !action_handled && ui.memory(|memory| memory.has_focus(id)) {
            let modifiers = [egui::Modifiers::NONE, egui::Modifiers::SHIFT]
                .into_iter()
                .find(|modifiers| {
                    ui.input(|input| action_matches(input, *modifiers, &[Key::Tab]).is_some())
                });
            let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            if let Some(modifiers) = modifiers
                && let Some(selection) = state.cursor.char_range()
            {
                let selected = selection.as_sorted_char_range();
                let before = tab.document.text.clone();
                if (!tab.document.is_plain_text() || !selection.is_empty() || modifiers.shift)
                    && let Some(range) = rustidian::editor::markdown_indent(
                        &mut tab.document.text,
                        selected.start.0..selected.end.0,
                        modifiers.shift,
                    )
                {
                    // Preserve event order, including another Tab queued in this frame.
                    let events = ui.input_mut(|input| {
                        let index = action_matches(input, modifiers, &[Key::Tab]).unwrap();
                        input.events.split_off(index + 1)
                    });
                    consume_action(ui, modifiers, &[Key::Tab]);
                    self.deferred_input = Some((tab.id(), events));
                    ui.ctx().request_repaint();
                    action_handled = true;
                    if tab.document.text != before {
                        let mut undoer = state.undoer();
                        undoer.add_undo(&(selection, before));
                        let (primary, secondary) =
                            if selection.primary.index < selection.secondary.index {
                                (range.start, range.end)
                            } else {
                                (range.end, range.start)
                            };
                        let cursor =
                            CCursorRange::two(CCursor::new(secondary), CCursor::new(primary));
                        state.cursor.set_char_range(Some(cursor));
                        undoer.add_undo(&(cursor, tab.document.text.clone()));
                        state.set_undoer(undoer);
                        state.store(ui.ctx(), id);
                        tab.edited();
                    }
                }
            }
        }
        cp.at(1635);
        if action_ready
            && !action_handled
            && !tab.document.is_plain_text()
            && ui.memory(|memory| memory.has_focus(id))
            && ui.input(|input| {
                action_matches(input, egui::Modifiers::NONE, &[Key::Enter]).is_some()
            })
        {
            let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            if let Some(selection) = state.cursor.char_range() {
                let selection = selection.as_sorted_char_range();
                if let Some(range) = rustidian::editor::markdown_enter(
                    &mut tab.document.text,
                    selection.start.0..selection.end.0,
                ) {
                    consume_action(ui, egui::Modifiers::NONE, &[Key::Enter]);
                    state.cursor.set_char_range(Some(CCursorRange::two(
                        CCursor::new(range.start),
                        CCursor::new(range.end),
                    )));
                    state.store(ui.ctx(), id);
                    tab.edited();
                }
            }
        }
        cp.at(1660);
        if !find.open && find.restore.is_some() {
            if ui.memory(|m| m.owns_ime_events(id)) {
                let range = find.restore.take().unwrap();
                find.restore_since = None;
                let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
                state.cursor.set_char_range(Some(CCursorRange::two(
                    CCursor::new(range.start),
                    CCursor::new(range.end),
                )));
                state.store(ui.ctx(), id);
            } else {
                // Focus went elsewhere as the bar closed. Wait briefly for the
                // editor to take it, then drop the selection instead of
                // redrawing an idle window forever.
                let now = ui.input(|input| input.time);
                if now - *find.restore_since.get_or_insert(now) < 0.5 {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(16));
                } else {
                    find.restore = None;
                    find.restore_since = None;
                }
            }
        }
        cp.at(1684);
        if ui.memory(|m| m.has_focus(id)) {
            let pending = self.pending_edit.take();
            // Typing `*`, `_`, a backtick, `~` or `=` over a selection wraps it instead of
            // replacing it, so `**` makes bold. The typed character never reaches TextEdit.
            let typed = {
                let selected = TextEditState::load(ui.ctx(), id)
                    .and_then(|state| state.cursor.char_range())
                    .is_some_and(|range| range.primary.index != range.secondary.index);
                selected
                    .then(|| {
                        ui.input_mut(|input| {
                            let position = input.events.iter().position(|event| {
                                matches!(event, egui::Event::Text(text)
                                    if text.chars().count() == 1
                                        && text.chars().next().is_some_and(|c| rustidian::editor::WRAP_ON_TYPE.contains(&c)))
                            })?;
                            match input.events.remove(position) {
                                egui::Event::Text(text) => text.chars().next(),
                                _ => None,
                            }
                        })
                    })
                    .flatten()
            };
            if let Some(marker) = typed {
                let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
                if let Some(selection) = state.cursor.char_range() {
                    let mut undoer = state.undoer();
                    undoer.add_undo(&(selection, tab.document.text.clone()));
                    let sorted = selection.as_sorted_char_range();
                    let range = rustidian::editor::surround(
                        &mut tab.document.text,
                        sorted.start.0..sorted.end.0,
                        marker,
                    );
                    let cursor =
                        CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end));
                    state.cursor.set_char_range(Some(cursor));
                    undoer.add_undo(&(cursor, tab.document.text.clone()));
                    state.set_undoer(undoer);
                    state.store(ui.ctx(), id);
                    tab.edited();
                }
            }
            // UX v1: Alt+↑/↓ move a linha, Shift+Alt+↑/↓ duplica e Ctrl+L marca a tarefa, como
            // no Obsidian e no VS Code. Com vários cursores (R17) ficam de fora.
            let line_edit = (!self.multi.is_active(id))
                .then(|| {
                    ui.input_mut(|input| {
                        let shift_alt = egui::Modifiers::SHIFT | egui::Modifiers::ALT;
                        if input.consume_key(shift_alt, Key::ArrowUp) {
                            Some(LineEdit::Duplicate { down: false })
                        } else if input.consume_key(shift_alt, Key::ArrowDown) {
                            Some(LineEdit::Duplicate { down: true })
                        } else if input.consume_key(egui::Modifiers::ALT, Key::ArrowUp) {
                            Some(LineEdit::Move { up: true })
                        } else if input.consume_key(egui::Modifiers::ALT, Key::ArrowDown) {
                            Some(LineEdit::Move { up: false })
                        } else if !tab.document.is_plain_text()
                            && input.consume_key(egui::Modifiers::COMMAND, Key::L)
                        {
                            Some(LineEdit::Checklist)
                        } else {
                            None
                        }
                    })
                })
                .flatten();
            if let Some(edit) = line_edit {
                let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
                if let Some(selection) = state.cursor.char_range() {
                    let sorted = selection.as_sorted_char_range();
                    let characters = sorted.start.0..sorted.end.0;
                    let before = tab.document.text.clone();
                    // Em Live o front matter fica escondido: a primeira linha do corpo não sobe
                    // para dentro dele.
                    let into_properties = header_end > 0
                        && matches!(edit, LineEdit::Move { up: true })
                        && rustidian::editor::char_byte(&before, characters.start).is_some_and(
                            |byte| before[..byte].rfind('\n').map_or(0, |at| at + 1) <= header_end,
                        );
                    let result = match edit {
                        LineEdit::Move { .. } if into_properties => None,
                        LineEdit::Move { up } => {
                            rustidian::editor::move_lines(&mut tab.document.text, characters, up)
                        }
                        LineEdit::Duplicate { down } => rustidian::editor::duplicate_lines(
                            &mut tab.document.text,
                            characters,
                            down,
                        ),
                        LineEdit::Checklist => {
                            rustidian::editor::toggle_checklist(&mut tab.document.text, characters)
                        }
                    };
                    if let Some(range) = result {
                        let mut undoer = state.undoer();
                        undoer.add_undo(&(selection, before));
                        let cursor =
                            CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end));
                        state.cursor.set_char_range(Some(cursor));
                        undoer.add_undo(&(cursor, tab.document.text.clone()));
                        state.set_undoer(undoer);
                        state.store(ui.ctx(), id);
                        tab.edited();
                    }
                }
            }
            let shortcut = [
                (Key::B, egui::Modifiers::COMMAND, "**"),
                (Key::I, egui::Modifiers::COMMAND, "*"),
                (
                    Key::H,
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    "==",
                ),
            ]
            .into_iter()
            .find_map(|(key, modifiers, marker)| {
                ui.input_mut(|i| i.consume_key(modifiers, key))
                    .then_some((marker, marker))
            });
            let operation = pending.as_ref().map(|edit| &edit.operation);
            let markers = match operation {
                Some(Edit::Highlight(color)) => Some(color.markers()),
                Some(Edit::Wrap(opening, closing)) => Some((*opening, *closing)),
                Some(_) => None,
                None => shortcut,
            };
            if markers.is_some() || operation.is_some() {
                let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
                // Um bloco novo sem cursor nenhum vai para o fim da nota.
                let at_end = matches!(
                    operation,
                    Some(Edit::InsertBlock(_) | Edit::PlaceImage { .. })
                )
                .then(|| CCursorRange::one(CCursor::new(tab.document.text.chars().count())));
                if let Some(selection) = pending
                    .as_ref()
                    .and_then(|edit| edit.selection)
                    .or_else(|| state.cursor.char_range())
                    .or(at_end)
                {
                    let mut undoer = state.undoer();
                    undoer.add_undo(&(selection, tab.document.text.clone()));
                    let selection_range = selection.as_sorted_char_range();
                    let characters = selection_range.start.0..selection_range.end.0;
                    let mut refused = false;
                    let range = if let Some(Edit::NativeHighlight(color)) = operation {
                        rustidian::highlight::toggle_native(
                            &mut tab.document.text,
                            characters,
                            *color,
                        )
                    } else if let Some(Edit::Insert { text, caret_back }) = operation {
                        let caret =
                            characters.start + text.chars().count().saturating_sub(*caret_back);
                        replace_chars(&mut tab.document.text, characters, text);
                        caret..caret
                    } else if let Some(Edit::Heading(level)) = operation {
                        toggle_heading(&mut tab.document.text, characters, *level)
                    } else if let Some(Edit::Block(kind)) = operation {
                        // Nada a mudar (já é esse tipo, front matter...): a nota não fica editada.
                        rustidian::editor::turn_into(
                            &mut tab.document.text,
                            characters.clone(),
                            *kind,
                        )
                        .unwrap_or_else(|| {
                            refused = true;
                            characters
                        })
                    } else if let Some(Edit::Underline) = operation {
                        rustidian::editor::toggle_underline(
                            &mut tab.document.text,
                            characters.clone(),
                        )
                        .unwrap_or_else(|| {
                            refused = true;
                            // Só espaço selecionado: não há o que marcar, nem o que avisar.
                            let blank = !characters.is_empty()
                                && tab
                                    .document
                                    .text
                                    .chars()
                                    .skip(characters.start)
                                    .take(characters.len())
                                    .all(char::is_whitespace);
                            if !blank {
                                self.error = Some(rustidian::i18n::t(NO_UNDERLINE).into());
                            }
                            characters
                        })
                    } else if let Some(Edit::InsertBlock(item)) = operation {
                        let text = &mut tab.document.text;
                        if rustidian::editor::inside_open_fence(text, characters.clone()) {
                            self.error = Some(rustidian::i18n::t(OPEN_FENCE).into());
                        } else if *item == SlashItem::Contents
                            && !rustidian::editor::has_headings(text)
                        {
                            self.error = Some(rustidian::i18n::t(NO_HEADINGS).into());
                        }
                        match rustidian::editor::insert_block(text, characters.clone(), *item) {
                            Some(caret) => caret..caret,
                            None => {
                                refused = true;
                                characters
                            }
                        }
                    } else if let Some(Edit::PlaceImage { target, link }) = operation {
                        let original = tab.document.text.clone();
                        let text = &mut tab.document.text;
                        let empty = match target {
                            ImageTarget::Slash(query) => {
                                rustidian::editor::apply_slash(text, query, SlashItem::Image)
                            }
                            ImageTarget::Cursor(_) => rustidian::editor::insert_block(
                                text,
                                characters.clone(),
                                SlashItem::Image,
                            ),
                        };
                        match empty.and_then(|at| rustidian::editor::fill_embed(text, at, link)) {
                            Some(caret) => caret..caret,
                            None => {
                                if rustidian::editor::inside_open_fence(
                                    &original,
                                    characters.clone(),
                                ) {
                                    self.error = Some(rustidian::i18n::t(OPEN_FENCE).into());
                                }
                                *text = original;
                                refused = true;
                                characters
                            }
                        }
                    } else if let Some(Edit::Comment { bytes, message }) = operation {
                        let text = &mut tab.document.text;
                        match rustidian::blocks::add_comment(
                            text,
                            bytes.clone(),
                            &self.comment_author,
                            message,
                            chrono::Local::now().date_naive(),
                        ) {
                            Ok(trecho) => {
                                let start = text[..trecho.start].chars().count();
                                start..start + text[trecho].chars().count()
                            }
                            Err(refusal) => {
                                self.error = Some(refusal.message().into());
                                refused = true;
                                characters
                            }
                        }
                    } else if let Some(Edit::ResolveComment { at }) = operation {
                        let text = &mut tab.document.text;
                        match rustidian::blocks::resolve_at(&tab.document.path, text, *at) {
                            Some(note) => {
                                let start = text[..note.highlight.start].chars().count();
                                start..start
                            }
                            None => {
                                self.error =
                                    Some(rustidian::i18n::t("There is no comment here.").into());
                                refused = true;
                                characters
                            }
                        }
                    } else if let Some(Edit::ExternalLink) = operation {
                        rustidian::editor::external_link(&mut tab.document.text, characters)
                    } else if let Some(Edit::ClearFormatting) = operation {
                        let length = tab.document.text.len();
                        let range = rustidian::editor::clear_inline_formatting(
                            &mut tab.document.text,
                            characters,
                        );
                        refused = tab.document.text.len() == length;
                        range
                    } else if let Some(Edit::Table(command)) = operation {
                        match command.apply(&tab.document.text, characters.clone()) {
                            Ok((text, caret)) => {
                                tab.document.text = text;
                                caret..caret
                            }
                            Err(message) => {
                                // Nothing changes: keep the selection and say why.
                                self.error = Some(message.into());
                                refused = true;
                                characters
                            }
                        }
                    } else {
                        let (opening, closing) = markers.unwrap();
                        wrap(&mut tab.document.text, characters, opening, closing)
                    };
                    let cursor =
                        CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end));
                    state.cursor.set_char_range(Some(cursor));
                    undoer.add_undo(&(cursor, tab.document.text.clone()));
                    state.set_undoer(undoer);
                    state.store(ui.ctx(), id);
                    if !refused {
                        tab.edited();
                    }
                }
            }
        }
        cp.at(1792);
        if self.source != tab.document.text {
            let bytes = tab.document.text.len();
            self.parsed = slow("parse", bytes, || Markdown::shown(&tab.document.text));
            self.sections = slow("sections", bytes, || {
                rustidian::folding::Sections::new(&tab.document.text, &self.parsed)
            });
            self.embeds = slow("images", bytes, || {
                rustidian::assets::embedded_images(&tab.document.text)
            });
            self.marks = slow("blocks", bytes, || {
                live_blocks::Marks::new(&tab.document.path, &tab.document.text, &self.parsed)
            });
            self.source.clone_from(&tab.document.text);
            self.source_version += 1;
        }
        cp.at(1801);
        let folds_id = id.with("editing-folds");
        cp.at(1802);
        let callouts_id = id.with("callout-folds");
        cp.at(1803);
        let mut callout_folds = ui
            .ctx()
            .data(|data| data.get_temp::<HashMap<String, bool>>(callouts_id))
            .unwrap_or_default();
        cp.at(1807);
        let reveal = jump.or_else(|| find.restore.as_ref().map(|range| range.start));
        cp.at(1808);
        if let Some(character) = reveal {
            reveal_callouts(
                &tab.document.text,
                &self.parsed,
                character,
                &mut callout_folds,
            );
        }
        cp.at(1816);
        let mut collapsed = ui.ctx().data(|data| {
            data.get_temp::<HashSet<String>>(folds_id)
                .unwrap_or_default()
        });
        cp.at(1820);
        if let Some(character) = jump {
            self.sections.reveal(character, &mut collapsed);
        }
        cp.at(1823);
        if let Some(range) = &find.restore {
            self.sections.reveal(range.start, &mut collapsed);
        }
        cp.at(1826);
        if !self.multi.is_active(id) && ui.memory(|memory| memory.has_focus(id)) {
            cross_crlf(ui, id, &tab.document.text);
        }
        let cursor = TextEditState::load(ui.ctx(), id).and_then(|s| s.cursor.char_range());
        cp.at(1827);
        if let Some(cursor) = cursor {
            self.sections
                .expand_at(cursor.primary.index.0, &mut collapsed);
        }
        // One walk over the text per cursor end; a caret needs only one.
        cp.at(1832);
        let byte_of = |character: usize| {
            rustidian::editor::char_byte(&tab.document.text, character)
                .unwrap_or(tab.document.text.len())
        };
        cp.at(1839);
        let cursor_bytes = cursor.map(|cursor| {
            let [first, last] = cursor.sorted_cursors();
            let first_byte = byte_of(first.index.0);
            let last_byte = if last.index == first.index {
                first_byte
            } else {
                byte_of(last.index.0)
            };
            (first_byte, last_byte)
        });
        cp.at(1849);
        let active_line = if live && ui.memory(|m| m.has_focus(id)) {
            cursor_bytes.map(|(first_byte, byte)| {
                let start = tab.document.text[..first_byte]
                    .rfind('\n')
                    .map_or(0, |i| i + 1);
                let end = tab.document.text[byte..]
                    .find('\n')
                    .map_or(tab.document.text.len(), |i| byte + i);
                start..end
            })
        } else {
            None
        };
        cp.at(1862);
        let caret = active_line.as_ref().and(cursor.zip(cursor_bytes)).and_then(
            |(cursor, (first_byte, _))| (cursor.primary == cursor.secondary).then_some(first_byte),
        );
        cp.at(1865);
        let selected_match = if find.open {
            let matches = find.matches(&tab.document.text);
            matches.get(find.selected).cloned()
        } else {
            None
        };
        cp.at(1872);
        let source = &self.source;
        cp.at(1873);
        let parsed = &self.parsed;
        let embeds = &self.embeds;
        cp.at(1874);
        let sections = &self.sections;
        cp.at(1875);
        let layout_cache = &mut self.layout_cache;
        cp.at(1876);
        let source_version = self.source_version;
        cp.at(1877);
        let tables = &mut self.tables;
        let marks = &self.marks;
        let previous_blocks = std::mem::take(&mut self.drawn_blocks);
        let mut drawn_blocks: Vec<live_blocks::LiveBlock> = Vec::new();
        // Com vários cursores a nota fica em Markdown.
        let many_cursors = self.multi.is_active(id);
        cp.at(1878);
        let mut table_placements = Vec::new();
        cp.at(1879);
        let from = &tab.document.path;
        cp.at(1880);
        let plain_text = tab.document.is_plain_text();
        cp.at(1881);
        let mut images = if live {
            live_images(
                ui,
                source,
                vault,
                from,
                parsed,
                active_line.as_ref(),
                open_notes,
                embeds,
            )
        } else {
            Vec::new()
        };
        cp.at(1894);
        retain_visible_images(&mut images, sections, &collapsed);
        cp.at(1895);
        let active_image = images.iter().any(|image| {
            active_line
                .as_ref()
                .is_some_and(|line| line.start < image.range.end && line.end >= image.range.start)
        });
        cp.at(1900);
        let mut updated_parsed = None;
        cp.at(1901);
        let mut layouter = |ui: &egui::Ui,
                            buffer: &dyn egui::TextBuffer,
                            width: f32|
         -> Arc<egui::Galley> {
            let text = buffer.as_str();
            if text == source && updated_parsed.take().is_some() && live {
                images = live_images(
                    ui,
                    source,
                    vault,
                    from,
                    parsed,
                    active_line.as_ref(),
                    open_notes,
                    embeds,
                );
                retain_visible_images(&mut images, sections, &collapsed);
            }
            // An edit moves the caret to its end; the line there is the active one,
            // which the next frame's caret confirms. Using the pre-edit line would
            // style the new text as inactive for one frame and lay out twice.
            let active_line = match &active_line {
                Some(line) if text != source => Some(edited_line(source, text, line)),
                line => line.clone(),
            };
            let parsed = if text == source {
                parsed
            } else {
                updated_parsed = Some(Markdown::shown(text));
                if live {
                    images = live_images(
                        ui,
                        text,
                        vault,
                        from,
                        updated_parsed.as_ref().unwrap(),
                        active_line.as_ref(),
                        open_notes,
                        &rustidian::assets::embedded_images(text),
                    );
                }
                updated_parsed.as_ref().unwrap()
            };
            let updated_sections;
            let current_sections = if text != source && !collapsed.is_empty() {
                updated_sections = rustidian::folding::Sections::new(text, parsed);
                &updated_sections
            } else {
                sections
            };
            retain_visible_images(&mut images, current_sections, &collapsed);
            images.retain(|image| {
                !parsed
                    .tables
                    .iter()
                    .any(|table| table.range.contains(&image.range.start))
            });
            let mut hidden = current_sections.hidden(&collapsed);
            if live {
                hidden = live_hidden(
                    text,
                    parsed,
                    &callout_folds,
                    active_line.as_ref(),
                    &mut images,
                    hidden,
                );
            }
            let updated_marks;
            let marks = if text == source || !live {
                marks
            } else {
                updated_marks = live_blocks::Marks::new(from, text, parsed);
                &updated_marks
            };
            drawn_blocks = if live && !plain_text && !many_cursors {
                let mut drawn = marks.drawn(
                    ui.ctx(),
                    width,
                    active_line.as_ref(),
                    selected_match.as_ref(),
                    &previous_blocks,
                );
                // O que está numa seção recolhida não se desenha.
                drawn.retain(|block| {
                    !hidden
                        .iter()
                        .any(|range| range.contains(&block.characters.start))
                });
                drawn
            } else {
                Vec::new()
            };
            images.retain(|image| {
                drawn_blocks
                    .binary_search_by(|block| {
                        if block.bytes.end <= image.range.start {
                            std::cmp::Ordering::Less
                        } else if block.bytes.start > image.range.start {
                            std::cmp::Ordering::Greater
                        } else {
                            std::cmp::Ordering::Equal
                        }
                    })
                    .is_err()
            });
            table_placements = if live {
                // As tabelas de dentro de uma coluna desenhada são dela.
                let covered: Vec<_> = hidden
                    .iter()
                    .cloned()
                    .chain(drawn_blocks.iter().map(|block| block.characters.clone()))
                    .collect();
                tables.prepare(
                    ui,
                    (&tab.document.path, text),
                    &parsed.tables,
                    active_line.as_ref(),
                    caret,
                    &covered,
                )
            } else {
                Vec::new()
            };
            let key = LayoutKey {
                version: if text == source {
                    source_version
                } else {
                    source_version + 1
                },
                width,
                live,
                plain_text,
                path: from.to_owned(),
                active_line: active_line.clone(),
                matched: selected_match.clone(),
                images: images.clone(),
                hidden,
                tables: table_placements.clone(),
                blocks: drawn_blocks.clone(),
                theme: ThemeKey::new(ui),
                syntax: crate::syntax::generation(),
                fonts: (
                    ui.fonts(|fonts| fonts.layout_generation()),
                    ui.ctx().pixels_per_point(),
                ),
            };
            if text == source
                && let Some(cached) = layout_cache.as_ref()
                && cached.key == key
            {
                return cached.galley.clone();
            }
            let hidden = &key.hidden;
            let job = if plain_text {
                slow("source job", text.len(), || {
                    crate::syntax::source_job(ui, text, from, width, selected_match.as_ref())
                })
            } else {
                slow("layout job", text.len(), || {
                    layout(
                        ui,
                        text,
                        parsed,
                        width,
                        Decorations {
                            live,
                            active_line: active_line.as_ref(),
                            matched: selected_match.as_ref(),
                            images: &images,
                        },
                    )
                })
            };
            let mut job = job;
            if live && !plain_text {
                live_blocks::fade(&mut job, &marks.comments, ui.visuals().weak_text_color());
            }
            let previous = layout_cache
                .as_ref()
                .filter(|cached| cached.key.fonts == key.fonts)
                .map(|cached| &cached.paragraphs);
            let indents = if live && !plain_text {
                slow("quote indents", text.len(), || {
                    quote_indents(text, parsed, &job)
                })
            } else {
                Vec::new()
            };
            let (original, paragraphs) = slow("font layout", text.len(), || {
                ui.fonts_mut(|fonts| fonts.layout_job_incremental_indented(job, previous, &indents))
            });
            let mut galley = original;
            slow("space rows", text.len(), || {
                space_rows(
                    &mut galley,
                    text,
                    parsed,
                    live,
                    &images,
                    active_line.as_ref(),
                )
            });
            reserve_table_rows(&mut galley, &table_placements);
            let reserved: Vec<_> = drawn_blocks
                .iter()
                .map(|block| (block.characters.clone(), block.height + 2.0))
                .collect();
            reserve_rows(&mut galley, &reserved);
            if !hidden.is_empty() {
                collapse_rows(&mut galley, hidden);
            }
            if live && !plain_text {
                center_rows(&mut galley, text, &parsed.html_centered);
            }
            *layout_cache = Some(LayoutCache {
                key,
                paragraphs,
                galley: galley.clone(),
            });
            galley
        };
        cp.at(2091);
        let text_height = layouter(ui, &tab.document.text, ui.available_width())
            .size()
            .y;
        cp.at(2094);
        let minimum_height = text_height + ui.clip_rect().height() / 2.0;
        cp.at(2095);
        let selection = ui.visuals().selection.bg_fill;
        cp.at(2096);
        let cursor_style = ui.visuals().text_cursor.clone();
        cp.at(2097);
        let code_background = ui.painter().add(egui::Shape::Noop);
        cp.at(2098);
        let callout_background = ui.painter().add(egui::Shape::Noop);
        cp.at(2099);
        let selection_shape = ui.painter().add(egui::Shape::Noop);
        cp.at(2100);
        let bulk_edit = ui.memory(|memory| memory.has_focus(id))
            && ui.input(|input| {
                input.events.iter().any(|event| match event {
                    egui::Event::Paste(text) => !text.is_empty(),
                    egui::Event::Cut => cursor.is_some_and(|range| !range.is_empty()),
                    egui::Event::Key {
                        key: Key::Backspace | Key::Delete,
                        pressed: true,
                        ..
                    } => cursor.is_some_and(|range| !range.is_empty()),
                    _ => false,
                })
            });
        cp.at(2113);
        let selection_typing = ui.memory(|memory| memory.has_focus(id))
            && cursor.is_some_and(|range| !range.is_empty())
            && ui.input(|input| {
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Text(text) if !text.is_empty()))
            });
        cp.at(2121);
        let save_undo = |ctx: &egui::Context, text: &str| {
            if let Some(mut state) = TextEditState::load(ctx, id)
                && let Some(range) = state.cursor.char_range()
            {
                let mut undoer = state.undoer();
                undoer.add_undo(&(range, text.to_owned()));
                state.set_undoer(undoer);
                state.store(ctx, id);
            }
        };
        cp.at(2131);
        if bulk_edit || selection_typing {
            save_undo(ui.ctx(), &tab.document.text);
        }
        cp.at(2134);
        // Com vários cursores, o principal fica fixo como os extras (R17), que não piscam: um
        // piscando e os outros não parecia um cursor a menos.
        let steady_caret = self.multi.is_active(id);
        let mut output = slow("text edit", tab.document.text.len(), || {
            ui.scope(|ui| {
                if active_image {
                    ui.visuals_mut().selection.bg_fill = Color32::TRANSPARENT;
                    ui.visuals_mut().text_cursor.stroke.color = Color32::TRANSPARENT;
                }
                if steady_caret {
                    ui.visuals_mut().text_cursor.blink = false;
                }
                // O egui pinta o texto selecionado com a cor do traço da seleção (a dos links):
                // a seleção parecia um link e destoava dos cursores extras (R17), cujo texto
                // fica na cor normal. Na nota, o texto selecionado fica na cor do texto.
                let text_color = ui.visuals().text_color();
                ui.visuals_mut().selection.stroke.color = text_color;
                TextEdit::multiline(&mut tab.document.text)
                    .id(id)
                    .auto_pair(!plain_text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(1)
                    .min_size(egui::vec2(0.0, minimum_height))
                    .frame(egui::Frame::NONE)
                    .font(FontId::new(
                        crate::theme::document_size(ui, 18.0),
                        crate::theme::fonts::text("regular"),
                    ))
                    .layouter(&mut layouter)
                    .event_filter(egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    })
                    .show(ui)
            })
            .inner
        });
        cp.at(2162);
        if !self.multi.is_active(id)
            && let Some(range) = output.cursor_range
            && let Some(snapped) = snap_crlf(&tab.document.text, range)
        {
            output.cursor_range = Some(snapped);
            output.state.cursor.set_char_range(Some(snapped));
            output.state.clone().store(ui.ctx(), id);
            ui.ctx().request_repaint();
        }
        if bulk_edit && output.response.changed() {
            save_undo(ui.ctx(), &tab.document.text);
        }
        self.multi.after_show(ui, &output, tab, id, body_start);
        cp.at(2165);
        if self.focus
            && !ui.is_sizing_pass()
            && ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
        {
            output.response.request_focus();
            // Window activation can follow later. Once the real editor owns
            // keyboard input, repeated requests would steal it from other fields.
            self.focus = !ui.memory(|memory| memory.has_focus(id));
            ui.ctx().request_repaint();
        }
        cp.at(2175);
        crate::ui_probe::record(ui.ctx(), "editor", output.response.rect);
        cp.at(2176);
        if crate::ui_probe::enabled() {
            crate::ui_probe::metric(
                ui.ctx(),
                "window-focused",
                f32::from(u8::from(ui.input(|input| input.focused))),
            );
            crate::ui_probe::metric(
                ui.ctx(),
                "editor-memory-focus",
                f32::from(u8::from(ui.memory(|memory| memory.has_focus(id)))),
            );
            crate::ui_probe::metric(
                ui.ctx(),
                "editor-focus-request",
                f32::from(u8::from(self.focus)),
            );
        }
        cp.at(2193);
        if output.response.has_focus() {
            crate::ui_probe::record(ui.ctx(), "editor-focused", output.response.rect);
            if let Some(range) = output.cursor_range {
                let caret = output.galley.pos_from_cursor(range.primary);
                crate::ui_probe::record(
                    ui.ctx(),
                    "editor-caret",
                    caret
                        .translate(output.galley_pos.to_vec2())
                        .expand2(egui::vec2(1.0, 0.0)),
                );
            }
        }
        cp.at(2206);
        if output.response.has_focus()
            && let Some(range) = output.cursor_range
        {
            self.selection = Some((tab.id(), range));
        }
        // A right-click on the selection keeps it for the menu (see hold_menu_click).
        cp.at(2212);
        if output.response.has_focus()
            && let Some(range) = output.cursor_range
            && range.primary.index != range.secondary.index
            && ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
        {
            for rect in selection_rects(&output, range, &images, &tab.document.text) {
                menu_target(ui, rect, MenuArea::Editor);
            }
        }
        cp.at(2221);
        let mut menu = egui::Popup::context_menu(&output.response);
        cp.at(2222);
        let held_click = take_menu_click(ui.ctx(), MenuArea::Editor);
        if held_click.is_some() {
            menu = menu.open_memory(Some(egui::SetOpenCommand::Bool(true)));
        }
        // Clique direito numa palavra sublinhada: o menu ganha as correcoes dela.
        let right_click = held_click.or_else(|| {
            output
                .response
                .secondary_clicked()
                .then(|| ui.input(|input| input.pointer.interact_pos()))
                .flatten()
        });
        if let Some(pos) = right_click {
            self.spell_target = self.spell_target_at(tab, &output, pos);
            let character = output
                .galley
                .cursor_from_pos(pos - output.galley_pos)
                .index
                .0;
            self.menu_at = Some((tab.id(), character));
        }
        // Numa palavra errada o menu abre embaixo da linha dela (ou em cima, se embaixo não couber)
        // e nunca sobre a palavra; em qualquer outro lugar abre no ponteiro, como sempre.
        if let Some(target) = self.spell_target.as_ref().filter(|t| t.tab == tab.id()) {
            menu = menu
                .anchor(target.line)
                .align(SPELL_MENU_ALIGNS[0])
                .align_alternatives(&SPELL_MENU_ALIGNS)
                .gap(crate::theme::space::XS);
        }
        cp.at(2225);
        let context_menu_open =
            if let Some(menu) = menu.show(|ui| self.note_menu(ui, tab, id, body_start)) {
                crate::ui_probe::record(ui.ctx(), "editor-menu", menu.response.rect);
                #[cfg(test)]
                {
                    self.spell_menu_rect = Some(menu.response.rect);
                }
                true
            } else {
                #[cfg(test)]
                {
                    self.spell_menu_rect = None;
                }
                false
            };
        cp.at(2228);
        // As propriedades escondidas não mudam pelo editor. O tamanho delas é o do texto que o
        // TextEdit recebeu (`self.source`), e a conta é em bytes: nunca corta um caractere.
        if header_end > 0 && tab.document.text != self.source {
            let header = rustidian::metadata::frontmatter(&self.source)
                .ok()
                .flatten()
                .map_or(0, |properties| properties.range.end);
            if !tab
                .document
                .text
                .as_bytes()
                .starts_with(&self.source.as_bytes()[..header])
            {
                tab.document.text.clone_from(&self.source);
                let body = self.source[..header].chars().count();
                self.focus_range = Some((id, CCursorRange::one(CCursor::new(body))));
                ui.ctx().request_repaint();
                images.clear();
                updated_parsed = None;
            }
        }
        cp.at(2235);
        if let Some(parsed) = updated_parsed {
            self.sections = rustidian::folding::Sections::new(&tab.document.text, &parsed);
            self.parsed = parsed;
            self.source.clone_from(&tab.document.text);
            self.marks =
                live_blocks::Marks::new(&tab.document.path, &tab.document.text, &self.parsed);
            self.embeds = rustidian::assets::embedded_images(&self.source);
            // The layouter's last call laid out this text under the next version.
            self.source_version += 1;
        }
        self.drawn_blocks.clone_from(&drawn_blocks);
        cp.at(2242);
        if output.response.changed() {
            tab.edited();
            self.spell_changed_at = ui.input(|input| input.time);
            ui.ctx().request_repaint();
        }
        cp.at(2246);
        if callout_input
            && output.response.has_focus()
            && let Some(cursor) = output.cursor_range
            && reveal_callouts(
                &tab.document.text,
                &self.parsed,
                cursor.primary.index.0,
                &mut callout_folds,
            )
        {
            ui.ctx().request_repaint();
        }
        cp.at(2258);
        let positioned = slow("row ends", tab.document.text.len(), || {
            PositionedText::new(&output)
        });
        cp.at(2260);
        self.paint_spelling(ui, &positioned, tab, live);
        if !active_image && output.response.has_focus() {
            paint_extra_cursors(
                ui,
                &positioned,
                self.multi.extras(id),
                &images,
                &tab.document.text,
                selection_shape,
                selection,
                &cursor_style,
            );
        }
        cp.at(2261);
        slow("heading folds", tab.document.text.len(), || {
            paint_heading_folds(ui, &positioned, &self.sections, &mut collapsed)
        });
        slow("list folds", tab.document.text.len(), || {
            paint_list_folds(ui, &positioned, &self.sections, &mut collapsed)
        });
        cp.at(2264);
        let drawn_bytes: Vec<Range<usize>> = drawn_blocks
            .iter()
            .map(|block| block.bytes.clone())
            .collect();
        if live {
            let mut hidden = self.sections.hidden(&collapsed);
            hidden.extend(drawn_blocks.iter().map(|block| block.characters.clone()));
            for (callout, key) in self.parsed.callouts.iter().zip(callout_keys(&self.parsed)) {
                if callout_folds
                    .get(&key)
                    .copied()
                    .unwrap_or(callout.folded.unwrap_or(false))
                {
                    let start = tab.document.text[..callout.body.start].chars().count();
                    hidden.push(
                        start..start + tab.document.text[callout.body.clone()].chars().count(),
                    );
                }
            }
            let task_clip = output.text_clip_rect.intersect(ui.clip_rect());
            for (ordinal, task) in self.parsed.tasks.iter().enumerate() {
                let character = task.character;
                if hidden.iter().any(|range| range.contains(&character)) {
                    continue;
                }
                let point = positioned
                    .at(character)
                    .translate(output.galley_pos.to_vec2());
                let size = crate::theme::document_size(ui, 18.0);
                let rect = egui::Rect::from_center_size(
                    egui::pos2(point.min.x + size / 2.0, point.center().y),
                    egui::vec2(size, size),
                );
                if !rect.intersects(task_clip) {
                    continue;
                }
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt((id, "task", ordinal))
                        .max_rect(rect),
                );
                child.set_clip_rect(task_clip);
                let mut checked = task.checked;
                let response = crate::theme::checkbox(&mut child, &mut checked);
                crate::ui_probe::record(ui.ctx(), format!("task-live:{ordinal}"), response.rect);
                if response.clicked() {
                    crate::table_ui::checkpoint(ui.ctx(), id, &tab.document.text);
                    if rustidian::editor::toggle_task(&mut tab.document.text, ordinal) {
                        crate::table_ui::checkpoint(ui.ctx(), id, &tab.document.text);
                        ui.memory_mut(|memory| memory.request_focus(id));
                        tab.edited();
                        ui.ctx().request_repaint();
                    }
                }
            }
            if let Some(action) = paint_callouts(
                ui,
                &positioned,
                &self.source,
                &self.parsed,
                &drawn_bytes,
                active_line.as_ref(),
                &mut callout_folds,
                callout_background,
            ) {
                match action {
                    CalloutAction::Follow(link) => follow = Some(link),
                    CalloutAction::Kind(ordinal, kind) => {
                        callout_change = Some((self.parsed.callouts[ordinal].clone(), kind));
                        ui.ctx().request_repaint();
                    }
                }
            }
            ui.ctx()
                .data_mut(|data| data.insert_temp(callouts_id, callout_folds));
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(folds_id, collapsed));
        cp.at(2336);
        paint_code_blocks(
            ui,
            &positioned,
            &self.source,
            self.parsed
                .code_blocks
                .iter()
                .enumerate()
                .filter(|(_, block)| {
                    !images
                        .iter()
                        .any(|image| image.block.as_ref() == Some(&block.range))
                        && !rustidian::blocks::covers(&drawn_bytes, block.range.start)
                }),
            live,
            active_line.as_ref(),
            code_background,
        );
        cp.at(2353);
        paint_markers(
            ui,
            &positioned,
            &self.source,
            &self.parsed,
            &drawn_bytes,
            live,
            active_line.as_ref(),
        );
        let mut block_rects = Vec::new();
        if !drawn_blocks.is_empty() {
            let galley_pos = output.galley_pos;
            // Para os lados vale o que a tela mostra: o recorte do texto acaba na linha mais
            // comprida, e um bloco é mais largo que ela.
            let text_clip = output.text_clip_rect.intersect(ui.clip_rect());
            let mut clip = ui.clip_rect();
            clip.min.y = text_clip.min.y;
            clip.max.y = text_clip.max.y;
            let outcome = live_blocks::paint(
                ui,
                &mut self.blocks_cache,
                &drawn_blocks,
                &live_blocks::Area {
                    id,
                    text: &self.source,
                    path: &tab.document.path,
                    vault,
                    left: galley_pos.x,
                    clip,
                },
                |character| galley_pos.y + positioned.at(character).top(),
            );
            block_rects = outcome.rects;
            if outcome.follow.is_some() {
                follow = outcome.follow;
            }
            if let Some(ordinal) = outcome.task {
                crate::table_ui::checkpoint(ui.ctx(), id, &tab.document.text);
                if rustidian::editor::toggle_task(&mut tab.document.text, ordinal) {
                    crate::table_ui::checkpoint(ui.ctx(), id, &tab.document.text);
                    tab.edited();
                    ui.ctx().request_repaint();
                }
                // Como na caixa de tarefa do texto, o teclado continua no editor.
                ui.memory_mut(|memory| memory.request_focus(id));
            }
            if let Some(character) = outcome.place {
                set_cursor(ui.ctx(), id, character);
                ui.memory_mut(|memory| memory.request_focus(id));
                ui.ctx().request_repaint();
            }
        }
        cp.at(2361);
        for (ordinal, image) in images.iter().enumerate() {
            let active = active_line
                .as_ref()
                .is_some_and(|line| line.start < image.range.end && line.end >= image.range.start);
            let character = tab.document.text[..image.range.start].chars().count();
            let caret = if active || image.block.is_some() {
                positioned.at(character)
            } else {
                positioned.at_start(character)
            };
            let mut origin = output.galley_pos + caret.min.to_vec2();
            if image.block.is_some() && image.math.is_none() {
                origin.x = output.galley_pos.x;
            }
            let rect = egui::Rect::from_min_size(
                origin
                    + egui::vec2(
                        if active || image.block.is_some() && image.math.is_none() {
                            0.0
                        } else {
                            -image.size.x
                        },
                        if active {
                            29.16
                        } else if image.math.is_some() && image.block.is_none() {
                            (caret.height() - image.size.y).max(0.0) / 2.0
                        } else {
                            0.0
                        },
                    ),
                image.size,
            );
            ui.expand_to_include_rect(rect);
            if let Some(note) = &image.note {
                if let Some(vault) = vault
                    && ui.is_rect_visible(rect)
                {
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt((id, "note-embed", note.id))
                            .max_rect(egui::Rect::from_min_size(
                                rect.min,
                                egui::vec2(rect.width(), f32::INFINITY),
                            )),
                    );
                    child.set_clip_rect(rect.intersect(ui.clip_rect()));
                    let mut context = crate::note_embed_ui::Context::new(
                        vault,
                        &tab.document,
                        open_notes,
                        &mut self.embed_actions,
                        &mut self.error,
                    );
                    if context.show(
                        &mut child,
                        &mut self.embed_cache,
                        &tab.document.path,
                        note,
                        true,
                    ) {
                        let start = tab.document.text[..image.range.start].chars().count();
                        let end = tab.document.text[..image.range.end].chars().count();
                        self.focus_range = Some((
                            id,
                            CCursorRange::two(CCursor::new(end), CCursor::new(start)),
                        ));
                        ui.ctx().request_repaint();
                    }
                    crate::ui_probe::record(ui.ctx(), format!("embed:{ordinal}"), rect);
                    if active {
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("embed-source:{ordinal}"),
                            egui::Rect::from_min_size(
                                origin,
                                egui::vec2(ui.available_width(), 29.16),
                            ),
                        );
                    }
                }
                continue;
            }
            let widget = egui::Image::new(&image.uri)
                .fit_to_exact_size(image.size)
                .sense(egui::Sense::click());
            let response = if let Some((ordinal, diagram)) = &image.diagram {
                crate::diagram_view::show(ui, rect, id.with(("live-diagram", ordinal)), diagram)
            } else if let Some(math) = image.math {
                // Revealing one source removes its image. Keep the remaining
                // formulas' interaction identities stable across that change.
                ui.push_id((id, "live-math", math), |ui| ui.put(rect, widget))
                    .inner
            } else {
                ui.put(rect, widget)
            };
            crate::ui_probe::record(ui.ctx(), format!("embed:{ordinal}"), response.rect);
            if let Some(math) = image.math {
                crate::ui_probe::record(
                    ui.ctx(),
                    format!(
                        "math-live:{}:{math}",
                        if image.block.is_some() {
                            "display"
                        } else {
                            "inline"
                        }
                    ),
                    response.rect,
                );
            } else if image.block.is_some() {
                crate::ui_probe::record(ui.ctx(), "mermaid-live", response.rect);
            }
            if active {
                crate::ui_probe::record(
                    ui.ctx(),
                    format!("embed-source:{ordinal}"),
                    egui::Rect::from_min_size(origin, egui::vec2(ui.available_width(), 29.16)),
                );
            }
            if response.clicked() {
                let source_range = image.block.as_ref().unwrap_or(&image.range);
                let start = tab.document.text[..source_range.start].chars().count();
                let end = tab.document.text[..source_range.end].chars().count();
                self.focus_range = Some((
                    id,
                    CCursorRange::two(CCursor::new(end), CCursor::new(start)),
                ));
                ui.ctx().request_repaint();
            }
        }
        cp.at(2489);
        let table_origins: Vec<_> = table_placements
            .iter()
            .map(|table| {
                let caret = positioned.at(table.characters.start);
                egui::pos2(output.galley_pos.x, output.galley_pos.y + caret.top())
            })
            .collect();
        cp.at(2496);
        if let Some(link) = self
            .tables
            .show(ui, tab, id, &table_placements, &table_origins)
        {
            follow = Some(link);
        }
        cp.at(2502);
        if let Some(character) = self.tables.take_exit() {
            self.focus_range = Some((id, CCursorRange::one(CCursor::new(character))));
        }
        cp.at(2505);
        if active_image && output.response.has_focus() {
            paint_image_selection(
                ui,
                &output,
                &images,
                &tab.document.text,
                selection_shape,
                selection,
            );
            if let Some(range) = output.cursor_range {
                let key = (range.primary.index.0, range.secondary.index.0);
                let now = ui.input(|input| input.time);
                if self.image_cursor != Some(key) || output.response.changed() {
                    self.image_cursor = Some(key);
                    self.image_cursor_time = now;
                }
                let cycle = (cursor_style.on_duration + cursor_style.off_duration) as f64;
                if !cursor_style.blink
                    || (now - self.image_cursor_time) % cycle < cursor_style.on_duration as f64
                {
                    let caret = output.galley.pos_from_cursor(range.primary);
                    let top = output.galley_pos + caret.min.to_vec2();
                    ui.painter()
                        .line_segment([top, top + egui::vec2(0.0, 29.16)], cursor_style.stroke);
                }
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        cp.at(2534);
        if let Some(character) = jump {
            output.response.request_focus();
            ui.ctx().request_repaint();
            let rect = output
                .galley
                .pos_from_cursor(CCursor::new(character))
                .translate(output.galley_pos.to_vec2());
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
        }
        if self.typewriter {
            self.typewriter_scroll(ui, &output);
        } else {
            self.typewriter_cursor = None;
        }
        cp.at(2543);
        // Alt+clique acrescenta um cursor (R17); não segue o link sob ele.
        let pressed_button = ui.input(|input| {
            (!input.modifiers.alt || input.modifiers.command)
                .then(|| {
                    [egui::PointerButton::Primary, egui::PointerButton::Middle]
                        .into_iter()
                        .find(|button| input.pointer.button_pressed(*button))
                })
                .flatten()
        });
        cp.at(2548);
        if pressed_button.is_some() {
            self.pressed_link = None;
        }
        cp.at(2551);
        if let Some(pointer) = output.response.hover_pos()
            && !block_rects.iter().any(|rect| rect.contains(pointer))
        {
            let character = output
                .galley
                .cursor_from_pos(pointer - output.galley_pos)
                .index
                .0;
            let byte = rustidian::editor::char_byte(&tab.document.text, character)
                .unwrap_or(tab.document.text.len());
            let index = self
                .parsed
                .spans
                .partition_point(|span| span.range.end <= byte);
            let link =
                self.parsed.spans.get(index).is_some_and(|span| {
                    span.style.link && !span.style.code && !span.style.property
                });
            let rendered = live
                && !active_line
                    .as_ref()
                    .is_some_and(|line| line.contains(&byte));
            if link && (rendered || ui.input(|input| input.modifiers.command)) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if ui.input(|input| input.modifiers.command)
                    && let Some(target) = link_at(&tab.document.text, character)
                    && let Some(span) = self.parsed.spans.get(index)
                {
                    let start = tab.document.text[..span.range.start].chars().count();
                    let end = start + tab.document.text[span.range.clone()].chars().count();
                    let first = output.galley.pos_from_cursor(CCursor::new(start));
                    let last = output.galley.pos_from_cursor(CCursor::new(end));
                    let anchor = first.union(last).translate(output.galley_pos.to_vec2());
                    crate::page_preview::offer(ui, &tab.document.path, &target, anchor);
                }
                if let Some(button) = pressed_button
                    && let Some(target) = link_at(&tab.document.text, character)
                {
                    self.pressed_link = Some((tab.id(), button, target));
                }
            }
        }
        cp.at(2595);
        if self
            .pressed_link
            .as_ref()
            .is_some_and(|(_, button, _)| ui.input(|input| input.pointer.button_released(*button)))
            && let Some((tab_id, button, target)) = self.pressed_link.take()
            && tab_id == tab.id()
            && output.response.clicked_by(button)
        {
            follow = Some(target);
        }
        cp.at(2605);
        if crate::ui_probe::enabled() {
            // Table cells can edit the document after this frame's text layout.
            // Probe the same source that owns the parsed ranges and galley.
            let mut character = 0;
            for span in &self.parsed.spans {
                let length = self.source[span.range.clone()].chars().count();
                if span.style.link
                    && !span.style.hidden
                    && !span.style.code
                    && !span.style.property
                    && let Some(target) = link_at(&self.source, character)
                {
                    let first = output.galley.pos_from_cursor(CCursor::new(character));
                    let last = output
                        .galley
                        .pos_from_cursor(CCursor::new(character + length.min(3)));
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("editor-link:{target}"),
                        first.union(last).translate(output.galley_pos.to_vec2()),
                    );
                }
                character += length;
            }
        }
        // Keep the popup alive while its button owns the press/release sequence.
        cp.at(2631);
        let pointer_in_completion = self.completion_popup.take().is_some_and(|(target, rect)| {
            target == id
                && ui.input(|input| {
                    input
                        .pointer
                        .interact_pos()
                        .is_some_and(|pos| rect.contains(pos))
                })
        });
        cp.at(2640);
        let completion_cursor = output.cursor_range.or_else(|| {
            pointer_in_completion
                .then(|| {
                    TextEditState::load(ui.ctx(), id).and_then(|state| state.cursor.char_range())
                })
                .flatten()
        });
        cp.at(2647);
        if (output.response.has_focus() || pointer_in_completion)
            && !self.multi.is_active(id)
            && !self.completion_dismissed
            && let Some(cursor) = completion_cursor
            && let Some(completion) = self.completion_at(&tab.document.text, cursor.primary.index.0)
        {
            let candidates = link_candidates(vault, &tab.document, &completion, files, open_notes);
            let caret = output
                .galley
                .pos_from_cursor(cursor.primary)
                .translate(output.galley_pos.to_vec2());
            let screen = ui.ctx().content_rect();
            // + 22 px da linha de dica embaixo da lista.
            let height = (candidates.len().max(1) as f32 * 34.0 + 40.0).min(332.0);
            let position = egui::pos2(
                caret.left().min(screen.right() - 350.0).max(screen.left()),
                if caret.bottom() + height < screen.bottom() {
                    caret.bottom() + 4.0
                } else {
                    (caret.top() - height).max(screen.top())
                },
            );
            let mut chosen = None;
            let popup = egui::Area::new(id.with("link-completion"))
                .order(egui::Order::Foreground)
                .fixed_pos(position)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(330.0);
                        for (index, candidate) in candidates.iter().enumerate() {
                            let response = ui.add(
                                egui::Button::new(RichText::new(&candidate.label).size(14.0))
                                    .selected(index == self.completion_selected)
                                    // O item da vez com fundo: é o que o Enter insere.
                                    .frame_when_inactive(index == self.completion_selected)
                                    .min_size(egui::vec2(330.0, crate::theme::space::CONTROL)),
                            );
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("link-completion:{}", candidate.probe()),
                                response.rect,
                            );
                            if response.clicked() {
                                chosen = Some(index);
                            }
                        }
                        if candidates.is_empty() {
                            ui.label(
                                RichText::new(if completion.query.contains('#') {
                                    "Nenhum título ou bloco encontrado."
                                } else {
                                    "Nenhum arquivo encontrado. Termine o link para criar uma nota."
                                })
                                .size(13.0)
                                .weak(),
                            );
                        } else {
                            // Como inserir, e como seguir o link depois (nenhuma tela dizia).
                            ui.add_space(crate::theme::space::XS);
                            ui.label(
                                RichText::new(
                                    "Enter: inserir · Esc: fechar · Alt+Enter: seguir o link",
                                )
                                .size(11.0)
                                .weak(),
                            );
                        }
                    });
                });
            self.completion_popup = Some((id, popup.response.rect));
            if let Some(candidate) = chosen.and_then(|index| candidates.get(index)) {
                self.choose_link_candidate(ui.ctx(), tab, id, &completion, candidate);
            }
        }
        // O menu "/" de blocos (item 15), o mesmo padrão do popup do `[[`: o clique num item tira
        // o foco do editor, então o retângulo do popup vale como "ainda aberto" (completion_popup).
        if (output.response.has_focus() || pointer_in_completion)
            && !self.multi.is_active(id)
            && let Some(cursor) = completion_cursor
            && let Some(open) = self.slash_open(tab, cursor)
        {
            let anchor = output
                .galley
                .pos_from_cursor(CCursor::new(open.query.range.start))
                .translate(output.galley_pos.to_vec2());
            let (chosen, rect) = self.slash.show(ui, id, &open, anchor);
            self.completion_popup = Some((id, rect));
            if let Some(item) = chosen {
                self.choose_slash(ui.ctx(), tab, id, &open.query, item);
            }
        }
        cp.at(2705);
        self.show_format_bar(ui, tab, id, &output, &images, context_menu_open);
        cp.at(2706);
        let block_move = {
            let origin = output.galley_pos.to_vec2();
            let char_rect = |character: usize| positioned.at(character).translate(origin);
            let char_at = |point: egui::Pos2| {
                output
                    .galley
                    .cursor_from_pos(point - output.galley_pos)
                    .index
                    .0
            };
            // A seta de dobra do bloco (a de um título com corpo ou a de um item com filhos),
            // para a alça não ficar em cima dela: `first` é o caractere do começo do bloco e
            // `last` o do marcador do item, depois do recuo.
            let fold_rect = |first: usize, last: usize| {
                let folds = &self.sections.1;
                let at = folds.partition_point(|fold| fold.marker_chars < first);
                if let Some(fold) = folds.get(at).filter(|fold| fold.marker_chars <= last) {
                    let marker = char_rect(fold.marker_chars);
                    return Some(egui::Rect::from_center_size(
                        egui::pos2(marker.min.x - 16.0, marker.center().y),
                        egui::vec2(16.0, 18.0),
                    ));
                }
                let headings = &self.sections.0;
                let at = headings.partition_point(|section| section.heading_chars.start < first);
                headings
                    .get(at)
                    .filter(|section| {
                        section.heading_chars.start == first && !section.body_chars.is_empty()
                    })
                    .map(|_| {
                        let row = char_rect(first);
                        egui::Rect::from_center_size(
                            egui::pos2(output.response.rect.left() - 16.0, row.center().y),
                            egui::vec2(16.0, 18.0),
                        )
                    })
            };
            let allowed = live
                && !ui.is_sizing_pass()
                && !tab.document.is_plain_text()
                && !tab.document.is_image()
                && !context_menu_open
                && self.completion_popup.is_none()
                && !self.multi.is_active(id)
                && ui.is_enabled()
                && ui.memory(|memory| memory.allows_interaction(ui.layer_id()));
            let outcome = self.block_drag.show(
                ui,
                &crate::block_drag_ui::Input {
                    tab: tab.id(),
                    text: &tab.document.text,
                    version: self.source_version,
                    allowed,
                    area: output.response.rect,
                    char_rect: &char_rect,
                    char_at: &char_at,
                    fold_rect: &fold_rect,
                },
            );
            if outcome.refocus {
                output.response.request_focus();
            }
            outcome.drop
        };
        // Finish source-indexed overlays before changing a marker's byte length.
        cp.at(2709);
        if let Some((callout, kind)) = callout_change {
            crate::table_ui::checkpoint(ui.ctx(), id, &tab.document.text);
            if callout.change_kind(&mut tab.document.text, kind) {
                crate::table_ui::checkpoint(ui.ctx(), id, &tab.document.text);
                tab.edited();
                self.focus = true;
                ui.ctx().request_repaint();
            }
        }
        if let Some(movement) = block_move {
            self.apply_block_move(ui.ctx(), tab, id, movement);
        }
        // As dobras e o menu põem o cursor depois do TextEdit: a mesma regra do CRLF.
        if !self.multi.is_active(id)
            && let Some(mut state) = TextEditState::load(ui.ctx(), id)
            && let Some(range) = state.cursor.char_range()
            && let Some(snapped) = snap_crlf(&tab.document.text, range)
        {
            state.cursor.set_char_range(Some(snapped));
            state.store(ui.ctx(), id);
            ui.ctx().request_repaint();
        }
        cp.at(2718);
        if let Some(vault) = vault
            && let Some(state) = TextEditState::load(ui.ctx(), id)
        {
            ui.ctx().data_mut(|data| {
                data.get_temp_mut_or_default::<Histories>(histories(&vault.root))
                    .insert(tab.document.path.clone(), state);
            });
        }
        cp.at(2726);
        if let Some((text, pos)) = dropped {
            let cursor = output.galley.cursor_from_pos(pos - output.galley_pos);
            self.selection = Some((tab.id(), CCursorRange::one(cursor)));
            self.insert_text(tab, text);
            ui.ctx().request_repaint();
        }
        follow
    }
}

/// Troca a barra do menu "/" e o filtro pelo bloco escolhido, com o cursor onde se escreve. É um
/// passo só no desfazer: o Ctrl+Z devolve a barra e o filtro como estavam.
fn apply_slash_item(
    ctx: &egui::Context,
    tab: &mut Tab,
    id: egui::Id,
    query: &rustidian::editor::SlashQuery,
    item: rustidian::editor::SlashItem,
) {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    let before_cursor = state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(query.range.end)));
    let before = tab.document.text.clone();
    let Some(caret) = rustidian::editor::apply_slash(&mut tab.document.text, query, item) else {
        return;
    };
    let mut undoer = state.undoer();
    undoer.add_undo(&(before_cursor, before));
    let cursor = CCursorRange::one(CCursor::new(caret));
    state.cursor.set_char_range(Some(cursor));
    undoer.add_undo(&(cursor, tab.document.text.clone()));
    state.set_undoer(undoer);
    state.store(ctx, id);
    tab.edited();
    ctx.memory_mut(|memory| memory.request_focus(id));
    ctx.request_repaint();
}

fn set_cursor(ctx: &egui::Context, id: egui::Id, caret: usize) {
    set_cursor_range(ctx, id, CCursorRange::one(CCursor::new(caret)));
}

fn set_cursor_range(ctx: &egui::Context, id: egui::Id, range: CCursorRange) {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(range));
    state.store(ctx, id);
}

fn retain_visible_images(
    images: &mut Vec<LiveImage>,
    sections: &rustidian::folding::Sections,
    collapsed: &HashSet<String>,
) {
    if collapsed.is_empty() {
        return;
    }
    images.retain(|image| {
        !sections.0.iter().any(|section| {
            collapsed.contains(&section.key) && section.body.contains(&image.range.start)
        })
    });
}

/// A posição em caracteres de um byte do texto, contada a partir do último pedido: pedidos em
/// ordem percorrem o texto uma vez só, em vez de recontar do começo a cada um.
struct CharCounter<'a> {
    text: &'a str,
    byte: usize,
    characters: usize,
    #[cfg(test)]
    scanned: usize,
}

impl<'a> CharCounter<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            byte: 0,
            characters: 0,
            #[cfg(test)]
            scanned: 0,
        }
    }

    /// `text[..byte].chars().count()`.
    fn at(&mut self, byte: usize) -> usize {
        #[cfg(test)]
        {
            self.scanned += byte.abs_diff(self.byte);
        }
        if byte >= self.byte {
            self.characters += self.text[self.byte..byte].chars().count();
        } else {
            self.characters -= self.text[byte..self.byte].chars().count();
        }
        self.byte = byte;
        self.characters
    }
}

/// Live: ao que as dobras escondem (`hidden`, em caracteres) somam-se o corpo dos callouts
/// fechados, as linhas só de etiquetas HTML e o miolo dos blocos desenhados; as imagens que
/// ficariam dentro de um trecho escondido saem da lista.
fn live_hidden(
    text: &str,
    parsed: &Markdown,
    callout_folds: &HashMap<String, bool>,
    active_line: Option<&Range<usize>>,
    images: &mut Vec<LiveImage>,
    mut hidden: Vec<Range<usize>>,
) -> Vec<Range<usize>> {
    let mut characters = CharCounter::new(text);
    for (callout, key) in parsed.callouts.iter().zip(callout_keys(parsed)) {
        if callout_folds
            .get(&key)
            .copied()
            .unwrap_or(callout.folded.unwrap_or(false))
            && !callout.body.is_empty()
        {
            let start = characters.at(callout.body.start);
            hidden.push(start..characters.at(callout.body.end));
        }
    }
    // A line of only wrapper tags (`<div align="center">`) takes no room unless edited.
    for line in &parsed.html_tag_lines {
        if !active_line.is_some_and(|active| active.start < line.end && active.end >= line.start) {
            let start = characters.at(line.start);
            hidden.push(start..characters.at(line.end));
        }
    }
    for image in images.iter() {
        if let Some(block) = &image.block {
            let start = characters.at((image.range.end + 1).min(block.end));
            hidden.push(start..characters.at(block.end));
        }
    }
    hidden.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in hidden {
        if let Some(previous) = merged
            .last_mut()
            .filter(|previous| previous.end >= range.start)
        {
            previous.end = previous.end.max(range.end);
        } else {
            merged.push(range);
        }
    }
    // Os trechos juntados não se tocam: só o primeiro que acaba depois pode conter a imagem.
    images.retain(|image| {
        let character = characters.at(image.range.start);
        let next = merged.partition_point(|range| range.end <= character);
        !merged
            .get(next)
            .is_some_and(|range| range.contains(&character))
    });
    merged
}

fn callout_keys(parsed: &Markdown) -> Vec<String> {
    let mut occurrences = HashMap::new();
    parsed
        .callouts
        .iter()
        .map(|callout| {
            let identity = format!("{}\u{1f}{}", callout.identifier, callout.title);
            let count = occurrences.entry(identity.clone()).or_insert(0);
            let key = format!("{identity}\u{1f}{count}");
            *count += 1;
            key
        })
        .collect()
}

fn reveal_callouts(
    source: &str,
    parsed: &Markdown,
    character: usize,
    folded: &mut HashMap<String, bool>,
) -> bool {
    let mut changed = false;
    for (callout, key) in parsed.callouts.iter().zip(callout_keys(parsed)) {
        let start = source[..callout.body.start].chars().count();
        let end = start + source[callout.body.clone()].chars().count();
        if ((start..end).contains(&character)
            || start < end && character == end && end == source.chars().count())
            && folded
                .get(&key)
                .copied()
                .unwrap_or(callout.folded.unwrap_or(false))
        {
            folded.insert(key, false);
            changed = true;
        }
    }
    changed
}

enum CalloutAction {
    Follow(String),
    Kind(usize, rustidian::callouts::Kind),
}

#[allow(clippy::too_many_arguments)]
fn paint_callouts(
    ui: &mut egui::Ui,
    positioned: &PositionedText<'_>,
    source: &str,
    parsed: &Markdown,
    drawn: &[Range<usize>],
    active_line: Option<&Range<usize>>,
    folded: &mut HashMap<String, bool>,
    background: egui::layers::ShapeIdx,
) -> Option<CalloutAction> {
    let output = positioned.output;
    let mut shapes = Vec::new();
    let mut action = None;
    for (ordinal, (callout, key)) in parsed.callouts.iter().zip(callout_keys(parsed)).enumerate() {
        let start = source[..callout.header.start].chars().count();
        let first = positioned.at(start).translate(output.galley_pos.to_vec2());
        if first.height() <= 0.0 || rustidian::blocks::covers(drawn, callout.header.start) {
            continue;
        }
        let last_byte = callout.range.start
            + source[callout.range.clone()]
                .trim_end_matches(['\r', '\n'])
                .len();
        let end = source[..last_byte].chars().count();
        let last = positioned.at(end).translate(output.galley_pos.to_vec2());
        let depth = parsed
            .callouts
            .iter()
            .filter(|parent| {
                parent.range.start < callout.range.start
                    && parent.range.contains(&callout.range.start)
            })
            .count();
        let rect = egui::Rect::from_min_max(
            egui::pos2(
                output.response.rect.left() + depth as f32 * 24.0,
                first.top(),
            ),
            egui::pos2(
                output.response.rect.right(),
                last.bottom().max(first.bottom()),
            ),
        );
        if !rect.intersects(ui.clip_rect()) {
            continue;
        }
        shapes.push(egui::Shape::rect_filled(
            rect,
            7,
            crate::callout_ui::background(ui, callout.kind),
        ));
        let collapsed = folded
            .get(&key)
            .copied()
            .unwrap_or(callout.folded.unwrap_or(false));
        if !collapsed && !callout.body.is_empty() {
            let body = positioned
                .at(source[..callout.body.start].chars().count())
                .translate(output.galley_pos.to_vec2());
            crate::ui_probe::record(
                ui.ctx(),
                format!("callout-body:{ordinal}"),
                egui::Rect::from_min_max(egui::pos2(rect.left(), body.top()), rect.max),
            );
        }
        let active = active_line.is_some_and(|line| {
            line.start < callout.header.end && line.end >= callout.header.start
        });
        if active {
            continue;
        }
        let header_rect = egui::Rect::from_min_max(
            rect.min + egui::vec2(24.0, 12.0),
            egui::pos2(rect.right() - 12.0, first.bottom() - 12.0),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt(("live-callout", ordinal))
                .max_rect(header_rect),
            |ui| {
                let (header, link) = crate::callout_ui::header(ui, callout, ordinal, collapsed);
                if let Some(link) = link {
                    action = Some(CalloutAction::Follow(link));
                } else if header.clicked() && callout.folded.is_some() {
                    folded.insert(key, !collapsed);
                    set_cursor(ui.ctx(), output.response.id, start);
                    ui.memory_mut(|memory| memory.surrender_focus(output.response.id));
                    ui.ctx().request_repaint();
                }
                if header.double_clicked() {
                    set_cursor(
                        ui.ctx(),
                        output.response.id,
                        source[..callout.marker.end].chars().count(),
                    );
                    ui.memory_mut(|memory| memory.request_focus(output.response.id));
                    ui.ctx().request_repaint();
                }
                if header.secondary_clicked() {
                    ui.memory_mut(|memory| memory.surrender_focus(output.response.id));
                }
                header.context_menu(|ui| {
                    crate::theme::menu_style(ui);
                    for kind in rustidian::callouts::Kind::ALL {
                        let response = ui.selectable_label(kind == callout.kind, kind.identifier());
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("callout-type:{}", kind.identifier()),
                            response.rect,
                        );
                        if response.clicked() {
                            action = Some(CalloutAction::Kind(ordinal, kind));
                            ui.close();
                        }
                    }
                });
            },
        );
    }
    ui.painter().set(background, egui::Shape::Vec(shapes));
    action
}

fn reserve_table_rows(galley: &mut Arc<egui::Galley>, tables: &[crate::table_ui::Placement]) {
    let reserved: Vec<_> = tables
        .iter()
        .map(|table| (table.characters.clone(), table.height() + 2.0))
        .collect();
    reserve_rows(galley, &reserved);
}

/// Dá à primeira linha de cada faixa de caracteres a altura pedida e tira as outras: ali vai um
/// widget (tabela, colunas, cartões de link).
fn reserve_rows(galley: &mut Arc<egui::Galley>, tables: &[(Range<usize>, f32)]) {
    if tables.is_empty() {
        return;
    }
    let galley = Arc::make_mut(galley);
    let heights: Vec<_> = galley
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            galley
                .rows
                .get(index + 1)
                .map_or(galley.rect.max.y, |next| next.pos.y)
                - row.pos.y
        })
        .collect();
    let mut character = 0;
    let mut offset = 0.0;
    let mut table_index = 0;
    let mut bounds = egui::Rect::NOTHING;
    for (index, row) in galley.rows.iter_mut().enumerate() {
        while tables
            .get(table_index)
            .is_some_and(|(characters, _)| characters.end <= character)
        {
            table_index += 1;
        }
        let length = row.char_count_including_newline().0;
        row.pos.y += offset;
        if let Some((characters, reserved)) = tables
            .get(table_index)
            .filter(|(characters, _)| characters.contains(&character))
        {
            let height = if character == characters.start {
                *reserved
            } else {
                0.0
            };
            let mut data = row.row.clone_without_visuals();
            data.size.y = height;
            row.row = Arc::new(data);
            offset += height - heights[index];
        } else {
            bounds |= row.visuals.mesh_bounds.translate(row.pos.to_vec2());
        }
        character += length;
    }
    galley.rect.max.y += offset;
    galley.mesh_bounds = bounds;
}

fn collapse_rows(galley: &mut Arc<egui::Galley>, hidden: &[Range<usize>]) {
    if hidden.is_empty() {
        return;
    }
    let galley = Arc::make_mut(galley);
    let heights: Vec<_> = galley
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            galley
                .rows
                .get(index + 1)
                .map_or(galley.rect.max.y, |next| next.pos.y)
                - row.pos.y
        })
        .collect();
    let mut character = 0;
    let mut removed = 0.0;
    let mut hidden_index = 0;
    let total = galley.job.text.chars().count();
    let mut bounds = egui::Rect::NOTHING;
    for (index, row) in galley.rows.iter_mut().enumerate() {
        let length = row.char_count_including_newline().0;
        row.pos.y -= removed;
        while hidden
            .get(hidden_index)
            .is_some_and(|range| range.end <= character && character != total)
        {
            hidden_index += 1;
        }
        if hidden.get(hidden_index).is_some_and(|range| {
            range.contains(&character) || character == range.end && character == total
        }) {
            removed += heights[index];
            let mut data = row.row.clone_without_visuals();
            data.size.y = 0.0;
            row.row = Arc::new(data);
        } else {
            bounds |= row.visuals.mesh_bounds.translate(row.pos.to_vec2());
        }
        character += length;
    }
    galley.rect.max.y -= removed;
    galley.mesh_bounds = bounds;
}

/// Rows inside `align="center"` HTML sit in the middle of the page, as GitHub shows them.
fn center_rows(galley: &mut Arc<egui::Galley>, text: &str, centered: &[Range<usize>]) {
    let width = galley.job.wrap.max_width;
    if centered.is_empty() || !width.is_finite() {
        return;
    }
    let ranges: Vec<_> = centered
        .iter()
        .map(|range| {
            text[..range.start].chars().count()..text[..range.end.min(text.len())].chars().count()
        })
        .collect();
    let galley = Arc::make_mut(galley);
    let mut character = 0;
    let mut bounds = egui::Rect::NOTHING;
    let mut right = galley.rect.max.x;
    for row in &mut galley.rows {
        let length = row.char_count_including_newline().0;
        if ranges.iter().any(|range| range.contains(&character)) {
            row.pos.x += ((width - row.row.size.x) / 2.0).max(0.0);
            right = right.max(row.pos.x + row.row.size.x);
        }
        if row.row.size.y > 0.0 {
            bounds |= row.visuals.mesh_bounds.translate(row.pos.to_vec2());
        }
        character += length;
    }
    galley.rect.max.x = right;
    galley.mesh_bounds = bounds;
}

fn paint_heading_folds(
    ui: &mut egui::Ui,
    positioned: &PositionedText<'_>,
    sections: &rustidian::folding::Sections,
    collapsed: &mut HashSet<String>,
) {
    let output = positioned.output;
    for (index, section) in sections.0.iter().enumerate() {
        let heading = positioned
            .at(section.heading_chars.start)
            .translate(output.galley_pos.to_vec2());
        if heading.height() <= 0.0 {
            continue;
        }
        let row = egui::Rect::from_min_max(
            egui::pos2(output.response.rect.left(), heading.top()),
            egui::pos2(output.response.rect.right(), heading.bottom()),
        );
        if !row.intersects(ui.clip_rect()) {
            continue;
        }
        crate::ui_probe::record(ui.ctx(), format!("edit-heading:{index}"), row);
        if section.body_chars.is_empty() {
            continue;
        }
        let folded = collapsed.contains(&section.key);
        let body = positioned
            .at(section.body_chars.start)
            .translate(output.galley_pos.to_vec2());
        if !folded && body.height() > 0.0 {
            crate::ui_probe::record(
                ui.ctx(),
                format!("edit-body:{index}"),
                body.expand2(egui::vec2(8.0, 0.0)),
            );
        }
        let rect = egui::Rect::from_center_size(
            egui::pos2(row.left() - 16.0, row.center().y),
            egui::vec2(16.0, 18.0),
        );
        let toggle = ui.interact(
            rect,
            output.response.id.with(("heading-fold", &section.key)),
            egui::Sense::click(),
        );
        crate::ui_probe::record(ui.ctx(), format!("edit-fold:{index}"), rect);
        if toggle.clicked() || crate::block_drag_ui::take_fold_click(ui.ctx(), rect) {
            output.response.request_focus();
            if folded {
                collapsed.remove(&section.key);
            } else {
                collapsed.insert(section.key.clone());
                if let Some(mut state) = TextEditState::load(ui.ctx(), output.response.id)
                    && state.cursor.char_range().is_some_and(|cursor| {
                        section.body_chars.contains(&cursor.primary.index.0)
                            || cursor.primary.index.0 == section.body_chars.end
                                && section.body_chars.end == output.galley.end().index.0
                    })
                {
                    state
                        .cursor
                        .set_char_range(Some(CCursorRange::one(CCursor::new(
                            section.heading_chars.end.saturating_sub(1),
                        ))));
                    state.store(ui.ctx(), output.response.id);
                }
            }
            ui.ctx().request_repaint();
        }
        if (folded
            || row.contains(ui.input(|input| input.pointer.hover_pos().unwrap_or_default()))
            || toggle.hovered()
            || toggle.has_focus())
            && !crate::block_drag_ui::covers_fold(ui.ctx(), rect)
        {
            crate::theme::disclosure(ui, if folded { 0.0 } else { 1.0 }, &toggle);
        }
        toggle.on_hover_text(if folded {
            "Expandir seção"
        } else {
            "Recolher seção"
        });
    }
}

/// The fold triangle of each list item that has lines under it, in the same place and style as a
/// heading's: left of the marker, shown on hover and always while folded. The state is the
/// sections' `collapsed` set (keys `li:...`); folding only hides rows, the text is untouched.
fn paint_list_folds(
    ui: &mut egui::Ui,
    positioned: &PositionedText<'_>,
    sections: &rustidian::folding::Sections,
    collapsed: &mut HashSet<String>,
) {
    let folds = &sections.1;
    let output = positioned.output;
    let rows = &output.galley.rows;
    if folds.is_empty() || rows.is_empty() {
        return;
    }
    let origin = output.galley_pos.to_vec2();
    let clip = ui.clip_rect();
    // A long list has thousands of items: only the rows that reach the screen get a look.
    let first_row = rows.partition_point(|row| row.max_y() + origin.y < clip.top());
    let end_row = rows.partition_point(|row| row.min_y() + origin.y <= clip.bottom());
    if first_row >= end_row {
        return;
    }
    let first_char = match first_row {
        0 => 0,
        row => positioned.row_ends[row - 1] + usize::from(rows[row - 1].ends_with_newline),
    };
    let last_char = positioned.row_ends[end_row - 1];
    let pointer = ui.input(|input| input.pointer.hover_pos().unwrap_or_default());
    let from = folds.partition_point(|fold| fold.marker_chars < first_char);
    for (index, fold) in folds.iter().enumerate().skip(from) {
        if fold.marker_chars > last_char {
            break;
        }
        let marker = positioned.at(fold.marker_chars).translate(origin);
        if marker.height() <= 0.0 {
            continue;
        }
        let row = egui::Rect::from_min_max(
            egui::pos2(output.response.rect.left(), marker.top()),
            egui::pos2(output.response.rect.right(), marker.bottom()),
        );
        if !row.intersects(clip) {
            continue;
        }
        let folded = collapsed.contains(&fold.key);
        let rect = egui::Rect::from_center_size(
            egui::pos2(marker.min.x - 16.0, row.center().y),
            egui::vec2(16.0, 18.0),
        );
        let toggle = ui.interact(
            rect,
            output.response.id.with(("list-fold", &fold.key)),
            egui::Sense::click(),
        );
        crate::ui_probe::record(ui.ctx(), format!("edit-listfold:{index}"), rect);
        if toggle.clicked() || crate::block_drag_ui::take_fold_click(ui.ctx(), rect) {
            output.response.request_focus();
            if folded {
                collapsed.remove(&fold.key);
            } else {
                collapsed.insert(fold.key.clone());
                if let Some(mut state) = TextEditState::load(ui.ctx(), output.response.id)
                    && state.cursor.char_range().is_some_and(|cursor| {
                        fold.body_chars.contains(&cursor.primary.index.0)
                            || cursor.primary.index.0 == fold.body_chars.end && fold.at_eof
                    })
                {
                    state
                        .cursor
                        .set_char_range(Some(CCursorRange::one(CCursor::new(fold.line_end_chars))));
                    state.store(ui.ctx(), output.response.id);
                }
            }
            ui.ctx().request_repaint();
        }
        if (folded || row.contains(pointer) || toggle.hovered() || toggle.has_focus())
            && !crate::block_drag_ui::covers_fold(ui.ctx(), rect)
        {
            crate::theme::disclosure(ui, if folded { 0.0 } else { 1.0 }, &toggle);
        }
        toggle.on_hover_text(if folded {
            "Expandir item da lista"
        } else {
            "Recolher item da lista"
        });
    }
}

fn space_rows(
    galley: &mut Arc<egui::Galley>,
    source: &str,
    parsed: &Markdown,
    live: bool,
    images: &[LiveImage],
    active_line: Option<&Range<usize>>,
) {
    let galley = Arc::make_mut(galley);
    let mut character = 0;
    let mut byte = 0;
    let mut offset = 0.0;
    let mut line_start = true;
    let mut list_line = false;
    let mut scalars = source.chars();
    let active_images: Vec<_> = images
        .iter()
        .filter(|image| {
            active_line
                .is_some_and(|line| line.start < image.range.end && line.end >= image.range.start)
        })
        .map(|image| {
            (
                source[..image.range.end].chars().count() - 1,
                image.size.y + 16.0,
            )
        })
        .collect();
    for row in &mut galley.rows {
        if live && line_start && parsed.heading_starts.binary_search(&byte).is_ok() {
            offset += 16.0;
        }
        if line_start {
            list_line = parsed.item_starts.binary_search(&byte).is_ok();
            if list_line {
                offset += 1.35;
            }
        }
        row.pos.y += offset;
        let length = row.char_count_excluding_newline().0;
        let row_end = character + length;
        let extra = active_images
            .iter()
            .filter_map(|&(closing, height)| {
                (closing >= character && closing < row_end).then_some(height)
            })
            .fold(0.0, f32::max);
        if extra > 0.0 {
            Arc::make_mut(&mut row.row).size.y += extra;
            offset += extra;
        }
        line_start = row.ends_with_newline;
        character = row_end + usize::from(row.ends_with_newline);
        byte += scalars
            .by_ref()
            .take(length + usize::from(row.ends_with_newline))
            .map(char::len_utf8)
            .sum::<usize>();
        if list_line && (line_start || byte == source.len()) {
            offset += 1.35;
        }
    }
    galley.rect.max.y += offset;
    galley.mesh_bounds.max.y += offset;
}

fn paint_code_blocks<'a>(
    ui: &egui::Ui,
    positioned: &PositionedText<'_>,
    source: &str,
    blocks: impl Iterator<Item = (usize, &'a rustidian::editor::CodeBlock)>,
    live: bool,
    active_line: Option<&Range<usize>>,
    background: egui::layers::ShapeIdx,
) {
    let output = positioned.output;
    let mut shapes = Vec::new();
    let mut previous_byte = 0;
    let mut character = 0;
    for (ordinal, block) in blocks {
        character += source[previous_byte..block.range.start].chars().count();
        let start = character;
        let end_byte = block.range.end
            - (source[block.range.clone()].len()
                - source[block.range.clone()]
                    .trim_end_matches(['\r', '\n'])
                    .len());
        character += source[block.range.start..end_byte].chars().count();
        let end = character;
        previous_byte = end_byte;
        let first = positioned.at(start);
        let last = positioned.at(end);
        if first.height() <= 0.0 && last.height() <= 0.0 {
            continue;
        }
        let rect = egui::Rect::from_min_max(
            egui::pos2(
                output.response.rect.left(),
                output.galley_pos.y + first.top(),
            ),
            egui::pos2(
                output.response.rect.right(),
                output.galley_pos.y + last.bottom(),
            ),
        );
        if !rect.intersects(ui.clip_rect()) {
            continue;
        }
        shapes.push(egui::Shape::rect_filled(
            rect,
            6,
            ui.visuals().code_bg_color,
        ));
        crate::ui_probe::record(ui.ctx(), format!("code-block:{ordinal}"), rect);
        let active = !live
            || active_line
                .is_some_and(|line| line.start < block.range.end && line.end >= block.range.start);
        if active {
            crate::ui_probe::record(ui.ctx(), format!("code-source:{ordinal}"), rect);
        }
        if let Some(code) = block.content(source) {
            crate::code_ui::copy(
                ui,
                output.response.id.with(block.range.start),
                rect,
                code,
                ordinal,
                false,
            );
        }
        if !ui.rect_contains_pointer(rect)
            && !active
            && let Some(language) = block.language.split_whitespace().next()
        {
            ui.painter().text(
                rect.right_top() + egui::vec2(-12.0, 6.0),
                egui::Align2::RIGHT_TOP,
                language,
                FontId::proportional(12.0),
                ui.visuals().weak_text_color(),
            );
        }
    }
    ui.painter().set(background, egui::Shape::Vec(shapes));
}

fn paint_markers(
    ui: &egui::Ui,
    positioned: &PositionedText<'_>,
    source: &str,
    parsed: &Markdown,
    drawn: &[Range<usize>],
    live: bool,
    active_line: Option<&Range<usize>>,
) {
    let output = positioned.output;
    let mut previous_byte = 0;
    let mut character = 0;
    let mut character_at = |byte| {
        if byte < previous_byte {
            previous_byte = 0;
            character = 0;
        }
        character += source[previous_byte..byte].chars().count();
        previous_byte = byte;
        character
    };
    let origin = output.galley_pos.to_vec2();
    // A note has thousands of markers: only a probe looks at the ones off the screen.
    let probing = crate::ui_probe::enabled();
    if probing {
        for (ordinal, range) in parsed.setext_markers.iter().enumerate() {
            let start = positioned.at(character_at(range.start)).translate(origin);
            let end = positioned.at(character_at(range.end)).translate(origin);
            crate::ui_probe::record(
                ui.ctx(),
                format!("setext:{ordinal}"),
                egui::Rect::from_min_max(start.min, egui::pos2(end.left(), end.bottom())),
            );
        }
    }
    let clip = ui.clip_rect();
    if !live {
        return;
    }
    for (ordinal, quote) in parsed.quotes.iter().enumerate() {
        if rustidian::blocks::covers(drawn, quote.range.start)
            || parsed
                .callouts
                .iter()
                .any(|callout| callout.range.contains(&quote.range.end))
        {
            continue;
        }
        let first = character_at(quote.range.start);
        let end_byte = source[quote.range.end..]
            .find('\n')
            .map_or(source.len(), |end| quote.range.end + end);
        let last = character_at(end_byte);
        // The rows alone tell whether it is on screen; where the text ends in them needs no look.
        let bottom = positioned.bottom(last) + origin.y;
        if !probing && bottom < clip.top() {
            continue;
        }
        let start = positioned.at(first).translate(origin);
        if !probing && start.top() > clip.bottom() {
            continue;
        }
        let active = active_line
            .is_some_and(|line| line.start <= quote.range.start && line.end >= quote.range.end);
        let left = start.left() - 17.0 * quote.depth as f32;
        let rect = egui::Rect::from_min_max(
            egui::pos2(left, start.top()),
            egui::pos2(output.response.rect.right(), bottom),
        );
        for depth in 0..quote.depth {
            ui.painter().rect_filled(
                egui::Rect::from_min_max(
                    rect.min + egui::vec2(17.0 * depth as f32, 0.0),
                    egui::pos2(left + 17.0 * depth as f32 + 2.0, rect.bottom()),
                ),
                0.0,
                crate::theme::interactive(ui),
            );
        }
        crate::ui_probe::record(ui.ctx(), format!("quote:{ordinal}"), rect);
        if active {
            crate::ui_probe::record(ui.ctx(), format!("quote-source:{ordinal}"), rect);
        }
    }
}

/// R17: os cursores além do principal. A seleção entra no espaço reservado antes do texto (fica
/// por baixo das letras, como a do egui); o traço do cursor vai por cima. Sem piscar.
#[allow(clippy::too_many_arguments)]
fn paint_extra_cursors(
    ui: &egui::Ui,
    positioned: &PositionedText<'_>,
    extras: &[rustidian::multicursor::Sel],
    images: &[LiveImage],
    source: &str,
    shape: egui::layers::ShapeIdx,
    color: Color32,
    cursor_style: &egui::style::TextCursorStyle,
) {
    if extras.is_empty() {
        return;
    }
    let output = positioned.output;
    let mut selected = Vec::new();
    let painter = ui
        .painter()
        .with_clip_rect(output.text_clip_rect.intersect(ui.clip_rect()));
    for sel in extras {
        if !sel.is_empty() {
            let range = CCursorRange::two(CCursor::new(sel.anchor), CCursor::new(sel.head));
            selected.extend(
                selection_rects(output, range, images, source)
                    .into_iter()
                    .map(|rect| egui::Shape::rect_filled(rect, 0.0, color)),
            );
        }
        let caret = positioned
            .at(sel.head)
            .translate(output.galley_pos.to_vec2());
        painter.line_segment([caret.left_top(), caret.left_bottom()], cursor_style.stroke);
    }
    ui.painter().set(shape, egui::Shape::Vec(selected));
}

fn paint_image_selection(
    ui: &egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    images: &[LiveImage],
    source: &str,
    shape: egui::layers::ShapeIdx,
    color: Color32,
) {
    let Some(range) = output.cursor_range else {
        return;
    };
    let shapes = selection_rects(output, range, images, source)
        .into_iter()
        .map(|rect| egui::Shape::rect_filled(rect, 0.0, color))
        .collect();
    ui.painter().set(shape, egui::Shape::Vec(shapes));
}

/// The painted rectangles of `range`, row by row, in screen coordinates.
fn selection_rects(
    output: &egui::text_edit::TextEditOutput,
    range: CCursorRange,
    images: &[LiveImage],
    source: &str,
) -> Vec<egui::Rect> {
    let [start, end] = range.sorted_cursors();
    let mut character = 0;
    let mut selected = Vec::new();
    let image_starts = image_starts(images, source);
    for row in &output.galley.rows {
        let length = row.char_count_excluding_newline().0;
        let row_end = character + length;
        if start.index.0 <= row_end && end.index.0 > character {
            let from = start.index.0.saturating_sub(character).min(length);
            let to = end.index.0.saturating_sub(character).min(length);
            let image_row = starts_between(&image_starts, character, row_end);
            let height = if image_row { 29.16 } else { row.height() };
            let mut rects = row.selection_rects(from..to);
            if end.index.0 > row_end {
                rects.push(egui::Rect::from_min_size(
                    egui::pos2(row.size.x, 0.0),
                    egui::vec2(4.0, height),
                ));
            }
            for mut rect in rects {
                rect.max.y = height;
                selected.push(
                    rect.translate(output.galley_pos.to_vec2() + row.pos.to_vec2())
                        .intersect(output.text_clip_rect),
                );
            }
        }
        character = row_end + usize::from(row.ends_with_newline);
    }
    selected
}

/// Onde cada imagem começa, em caracteres e em ordem: contado uma vez, não a cada linha.
fn image_starts(images: &[LiveImage], source: &str) -> Vec<usize> {
    let mut characters = CharCounter::new(source);
    let mut starts: Vec<usize> = images
        .iter()
        .map(|image| characters.at(image.range.start))
        .collect();
    starts.sort_unstable();
    starts
}

/// Se algum dos começos (em ordem) cai de `first` a `last`, contando as duas pontas.
fn starts_between(starts: &[usize], first: usize, last: usize) -> bool {
    starts
        .get(starts.partition_point(|&start| start < first))
        .is_some_and(|&start| start <= last)
}

/// The line holding the end of the change from `before` to `after`.
fn edited_line(before: &str, after: &str, previous: &Range<usize>) -> Range<usize> {
    let mut prefix = before
        .bytes()
        .zip(after.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !after.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let suffix = before[prefix..]
        .bytes()
        .rev()
        .zip(after[prefix..].bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut end = after.len() - suffix;
    while !after.is_char_boundary(end) {
        end += 1;
    }
    if before.len() == after.len() && prefix == after.len() {
        return previous.clone();
    }
    // An insertion that repeats what precedes it (Enter at the end of a line
    // adds a newline before the existing one) happened at the earlier place.
    if prefix + suffix == before.len() {
        while prefix > 0
            && end > prefix
            && after.as_bytes()[prefix - 1] == after.as_bytes()[end - 1]
            && after.is_char_boundary(prefix - 1)
            && after.is_char_boundary(end - 1)
        {
            prefix -= 1;
            end -= 1;
        }
    }
    let start = after[..end].rfind('\n').map_or(0, |i| i + 1);
    let end = after[end..].find('\n').map_or(after.len(), |i| end + i);
    start..end
}

/// Quote padding belongs to every visual row, including rows introduced by HTML breaks.
fn quote_indents(text: &str, parsed: &Markdown, job: &LayoutJob) -> Vec<f32> {
    if parsed.quotes.is_empty() {
        return Vec::new();
    }
    let lines: Vec<_> = parsed
        .quotes
        .iter()
        .map(|quote| {
            let start = text[..quote.range.start].rfind('\n').map_or(0, |i| i + 1);
            let end = text[quote.range.end..]
                .find('\n')
                .map_or(text.len(), |i| quote.range.end + i + 1);
            let callouts = parsed
                .callouts
                .iter()
                .filter(|callout| callout.range.contains(&quote.range.start))
                .count();
            (
                start..end,
                17.0 * quote.depth as f32 + 7.0 * callouts as f32,
            )
        })
        .collect();
    let mut current = 0;
    let mut first = true;
    let mut indents = Vec::new();
    for ((byte, _), display) in text.char_indices().zip(job.text.chars()) {
        while current < lines.len() && lines[current].0.end <= byte {
            current += 1;
        }
        if first {
            indents.push(
                lines
                    .get(current)
                    .filter(|(range, _)| range.contains(&byte))
                    .map_or(0.0, |(_, indent)| *indent),
            );
        }
        first = display == '\n';
    }
    indents
}

/// Onde começa o texto de cada tarefa, depois do `- [ ] ` e dos espaços (a tarefa vazia não conta).
fn task_text_starts(text: &str, parsed: &Markdown) -> Vec<usize> {
    parsed
        .tasks
        .iter()
        .filter_map(|task| {
            let after = &text[task.prefix.end..];
            let blanks = after.len() - after.trim_start_matches([' ', '\t']).len();
            let start = task.prefix.end + blanks;
            (!text[start..].is_empty() && !text[start..].starts_with(['\n', '\r'])).then_some(start)
        })
        .collect()
}

fn layout(
    ui: &egui::Ui,
    text: &str,
    parsed: &Markdown,
    width: f32,
    decorations: Decorations<'_>,
) -> LayoutJob {
    let Decorations {
        live,
        active_line,
        matched,
        images,
    } = decorations;
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let font_scale = crate::theme::document_size(ui, 1.0);
    let colors = crate::syntax::highlights(ui, text, parsed);
    let callout_heights: Vec<_> = if live {
        parsed
            .callouts
            .iter()
            .map(|callout| {
                let title = crate::preview::TableCell::new(&callout.title);
                let depth = parsed
                    .callouts
                    .iter()
                    .filter(|parent| {
                        parent.range.start < callout.range.start
                            && parent.range.contains(&callout.range.start)
                    })
                    .count();
                let header_width = width - 24.0 * depth as f32 - 36.0;
                let height = title
                    .layout(ui, true, crate::callout_ui::title_width(header_width))
                    .size()
                    .y
                    + 24.0;
                (callout.header.clone(), height)
            })
            .collect()
    } else {
        Vec::new()
    };
    let bold = crate::theme::fonts::text("bold");
    let semibold = crate::theme::fonts::text("semibold");
    let italic = crate::theme::fonts::text("italic");
    let regular = crate::theme::fonts::text("regular");
    let mut character = 0;
    // Where each task's text begins, in text order.
    let mut task_texts = task_text_starts(text, parsed).into_iter().peekable();
    // Spans and code blocks are both in text order: walk the blocks once.
    let mut code_index = 0;
    for span in &parsed.spans {
        // Split at line boundaries so a multiline emphasis doesn't reveal all its markers.
        let mut start = span.range.start;
        for section in text[span.range.clone()].split_inclusive('\n') {
            let end = start + section.len();
            let style = span.style;
            let active = active_line.is_some_and(|line| start <= line.end && end > line.start);
            while parsed
                .code_blocks
                .get(code_index)
                .is_some_and(|block| block.range.end <= start)
            {
                code_index += 1;
            }
            let code_block = parsed
                .code_blocks
                .get(code_index)
                .filter(|block| block.range.contains(&start));
            let code_active = code_block.is_some_and(|block| {
                active_line.is_some_and(|line| {
                    line.start < block.range.end && line.end >= block.range.start
                })
            });
            let image = images.iter().find(|image| {
                let content_end = if image.math.is_some() && image.block.is_some() {
                    start + section.trim_end_matches(['\r', '\n']).len()
                } else {
                    end
                };
                start >= image.range.start && content_end <= image.range.end
            });
            let hidden = live
                && (style.html_break
                    || style.task_marker
                    || style.property
                    || style.hidden && !active && !style.image
                    || style.quote_marker && !active
                    || style.fence && !code_active
                    || style.callout_header && !active
                    || image.is_some() && !active);
            let size = if live && style.task_marker {
                12.0
            } else if hidden {
                0.01
            } else if style.heading > 0 {
                crate::theme::prose_size(ui, style.heading) / font_scale
            } else if style.block_code {
                crate::code_ui::FONT_SIZE
            } else if style.code {
                16.0
            } else {
                18.0
            };
            let size = size * font_scale;
            let family = if style.code || style.math {
                FontFamily::Monospace
            } else if style.heading == 1 || style.html.bold == Some(true) {
                bold.clone()
            } else if style.html.bold.unwrap_or(style.strong) {
                semibold.clone()
            } else if style.html.italic.unwrap_or(style.italic) {
                italic.clone()
            } else {
                regular.clone()
            };
            let color = if hidden {
                Color32::TRANSPARENT
            } else if style.marker {
                crate::theme::marker(ui)
            } else if let Some([red, green, blue, alpha]) = style.html.color {
                Color32::from_rgba_unmultiplied(red, green, blue, alpha)
            } else if style.link {
                crate::theme::accent(ui)
            } else if style.heading > 0 {
                crate::theme::heading(ui, style.heading)
            } else if style.block_code || (live && style.task_checked) {
                ui.visuals().weak_text_color()
            } else {
                ui.visuals().text_color()
            };
            let count = if matched.is_some() {
                section.chars().count()
            } else {
                0
            };
            let highlighted = matched
                .is_some_and(|range| character < range.end && character + count > range.start);
            let break_display;
            let display = if live && style.html_break {
                break_display = section.replace('<', "\n");
                break_display.as_str()
            } else if live && style.bullet && !active && !style.task_marker {
                "•"
            } else {
                section
            };
            let quote_indent = if live && style.quote_marker {
                parsed
                    .quotes
                    .binary_search_by_key(&start, |quote| quote.range.start)
                    .map_or(0.0, |index| {
                        let callout_depth = parsed
                            .callouts
                            .iter()
                            .filter(|callout| {
                                callout.range.contains(&start) || callout.range.contains(&end)
                            })
                            .count();
                        17.0 * parsed.quotes[index].depth as f32 + 7.0 * callout_depth as f32
                    })
            } else {
                0.0
            };
            let list_indent = if live && (style.bullet || style.list_number) {
                13.5
            } else {
                0.0
            };
            let code_indent =
                if code_block.is_some() && (start == 0 || text[..start].ends_with('\n')) {
                    crate::code_ui::HORIZONTAL_INSET
                } else {
                    0.0
                };
            let leading = code_indent
                + quote_indent
                + list_indent
                + image
                    .filter(|image| !active && start == image.range.start)
                    .map_or(0.0, |image| image.size.x);
            let format = egui::TextFormat {
                font_id: FontId::new(size, family),
                color,
                line_height: Some(if live && style.html_break {
                    0.01
                } else if live && style.callout_header && !active {
                    callout_heights
                        .iter()
                        .find(|(range, _)| range.contains(&start))
                        .map_or_else(|| 29.16 * font_scale, |(_, height)| *height)
                } else if live && style.property {
                    0.01
                } else if let Some(image) = image.filter(|_| !active) {
                    if image.math.is_some() && image.block.is_none() {
                        image.size.y.max(29.16 * font_scale)
                    } else {
                        image.size.y + 16.0
                    }
                } else if style.block_code {
                    crate::code_ui::LINE_HEIGHT * font_scale
                } else if section == "\n" {
                    29.16 * font_scale
                } else if style.heading > 0 {
                    size.max(24.0 * font_scale) * 1.2
                } else {
                    29.16 * font_scale
                }),
                valign: if image.is_some() && active {
                    egui::Align::Min
                } else {
                    egui::Align::Center
                },
                italics: style.html.italic.unwrap_or(style.italic),
                extra_letter_spacing: if style.heading > 0 {
                    -0.025 * size
                } else {
                    0.0
                },
                strikethrough: if style.html.strike.unwrap_or(style.strike)
                    || (live && style.task_checked && !style.marker && !hidden)
                {
                    Stroke::new(1.0, color)
                } else {
                    Stroke::NONE
                },
                underline: if live
                    && style.html.underline.unwrap_or(style.link)
                    && !style.marker
                    && !hidden
                {
                    Stroke::new(1.0, color)
                } else {
                    Stroke::NONE
                },
                background: if let Some([red, green, blue, alpha]) = style
                    .native_highlight
                    .map(|color| color.rgba(ui.visuals().dark_mode))
                    .or(style.highlight)
                    .filter(|_| live && !hidden)
                {
                    Color32::from_rgba_unmultiplied(red, green, blue, alpha)
                } else if highlighted {
                    Color32::from_rgba_unmultiplied(170, 135, 20, 95)
                } else if style.code && !style.block_code {
                    ui.visuals().code_bg_color
                } else {
                    Color32::TRANSPARENT
                },
                ..Default::default()
            };
            // A long task wraps under its text, not under its checkbox: the text after the
            // hidden `- [ ] ` is where the rows after the first line up.
            while task_texts.next_if(|anchor| *anchor < start).is_some() {}
            if live && let Some(anchor) = task_texts.next_if(|anchor| *anchor < end) {
                job.hang_anchors.push(job.text.len() + anchor - start);
            }
            if code_block.is_some() && style.block_code && !style.fence && !hidden {
                crate::code_ui::append_colored(&mut job, display, start, leading, format, &colors);
            } else {
                job.append(display, leading, format);
            }
            character += count;
            start = end;
        }
    }
    job
}

#[cfg(test)]
mod tests {
    #[test]
    fn replace_all_rebuilds_ten_thousand_matches_in_one_pass() {
        let text = "é Casa, ".repeat(10_000);
        let matches = rustidian::editor::find_matches(&text, "casa");
        assert_eq!(matches.len(), 10_000);
        let started = std::time::Instant::now();
        let replaced = super::replace_every(&text, &matches, "apartamento");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "uma passada só: {:?}",
            started.elapsed()
        );
        assert_eq!(replaced, "é apartamento, ".repeat(10_000));
        assert_eq!(super::replace_every("abc", &[], "x"), "abc");
    }

    #[test]
    fn heading_menu_toggles_the_lines_of_the_selection() {
        // (text, selection, level) -> (text, selection), selections in characters.
        for (text, selection, level, expected, expected_selection) in [
            ("Title", 2..2, 1, "# Title", 4..4),
            ("# Title", 3..3, 1, "Title", 1..1),
            ("## Title", 5..5, 1, "# Title", 4..4),
            ("a\n\nb", 0..4, 2, "## a\n\n## b", 3..10),
            ("سلام", 4..4, 3, "### سلام", 8..8),
            ("# a\n# b", 0..7, 1, "a\nb", 0..3),
            ("# a\nb", 0..5, 1, "# a\n# b", 2..7),
            ("intro\nTitle\nend", 8..8, 2, "intro\n## Title\nend", 11..11),
            ("", 0..0, 1, "# ", 2..2),
        ] {
            let mut edited = text.to_owned();
            let selection = super::toggle_heading(&mut edited, selection, level);
            assert_eq!(
                (edited.as_str(), selection),
                (expected, expected_selection),
                "{text:?}"
            );
        }
    }

    #[test]
    fn edited_line_is_the_line_where_the_change_ends() {
        let before = "one\ntwo\nthree";
        let previous = 4..7;
        assert_eq!(
            super::edited_line(before, "one\ntwo!\nthree", &previous),
            4..8
        );
        assert_eq!(
            super::edited_line(before, "one\ntw\nthree", &previous),
            4..6
        );
        assert_eq!(
            super::edited_line(before, "one\ntwo\n\nthree", &previous),
            8..8
        );
        assert_eq!(
            super::edited_line(before, "one\ntwoo\nthree", &previous),
            4..8
        );
        assert_eq!(super::edited_line(before, "one\nthree", &previous), 4..9);
        assert_eq!(
            super::edited_line(before, "one\ntwo\nthree πx", &previous),
            8..17
        );
        assert_eq!(
            super::edited_line(before, "πne\ntwo\nthree", &previous),
            0..4
        );
        assert_eq!(super::edited_line(before, before, &previous), previous);
    }

    /// A done task's strike crosses the letters even when the line is taller than the font
    /// (the vendored egui used to draw it at the middle of the line box, near the baseline).
    #[test]
    fn o_tachado_passa_no_meio_das_letras_numa_linha_alta() {
        use egui::text::{LayoutJob, TextFormat};
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let red = Color32::from_rgb(255, 0, 0);
        let mut job = LayoutJob::default();
        job.append(
            "Escolher as cores",
            0.0,
            TextFormat {
                font_id: FontId::new(18.0, FontFamily::Proportional),
                color: Color32::BLACK,
                strikethrough: Stroke::new(1.0, red),
                line_height: Some(32.0),
                ..Default::default()
            },
        );
        let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
        let row = &galley.rows[0];
        let glyph = &row.glyphs[0];
        let strike: Vec<f32> = row
            .visuals
            .mesh
            .vertices
            .iter()
            .filter(|vertex| vertex.color == red)
            .map(|vertex| vertex.pos.y)
            .collect();
        assert!(!strike.is_empty(), "o risco foi desenhado");
        let middle = strike.iter().sum::<f32>() / strike.len() as f32;
        let baseline = glyph.pos.y;
        let x_top = baseline - 0.5 * glyph.font_height;
        assert!(
            middle < baseline - 3.0 && middle > x_top,
            "risco em {middle}, base em {baseline}: deve cruzar o corpo das letras"
        );
    }

    /// The paragraph-reusing layout must equal egui's own layout of the same
    /// job after any edit, and must reuse every unchanged paragraph.
    #[test]
    fn incremental_layout_matches_full_layout_across_random_edits() {
        use egui::text::{LayoutJob, TextFormat};
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let formats = [
            TextFormat {
                font_id: FontId::new(14.0, FontFamily::Proportional),
                ..Default::default()
            },
            TextFormat {
                font_id: FontId::new(12.0, FontFamily::Monospace),
                color: Color32::RED,
                ..Default::default()
            },
            TextFormat {
                font_id: FontId::new(18.0, FontFamily::Name("bold".into())),
                italics: true,
                underline: Stroke::new(1.0, Color32::GREEN),
                line_height: Some(30.0),
                ..Default::default()
            },
        ];
        let job_of = |pieces: &[(String, TextFormat)], width: f32| {
            let mut job = LayoutJob {
                first_row_min_height: 20.0,
                ..Default::default()
            };
            job.wrap.max_width = width;
            for (text, format) in pieces {
                job.append(text, 0.0, format.clone());
            }
            job
        };
        let alphabet: Vec<char> = "ab c\nd\nπ e".chars().collect();
        let mut rng = fastrand::Rng::with_seed(20261027);
        let mut pieces: Vec<(String, TextFormat)> = (0..12)
            .map(|i| {
                (
                    format!("piece {i} with some words\n"),
                    formats[i % formats.len()].clone(),
                )
            })
            .collect();
        let mut previous: Option<egui::text::ParagraphLayout> = None;
        for round in 0..60 {
            for _ in 0..rng.usize(1..4) {
                let index = rng.usize(..pieces.len());
                match rng.usize(..3) {
                    0 => {
                        let text = &mut pieces[index].0;
                        let offsets: Vec<_> = text.char_indices().map(|(i, _)| i).collect();
                        let at = offsets
                            .get(rng.usize(..offsets.len() + 1))
                            .copied()
                            .unwrap_or(text.len());
                        text.insert(at, alphabet[rng.usize(..alphabet.len())]);
                    }
                    1 => {
                        let text = &mut pieces[index].0;
                        let count = text.chars().count();
                        if let Some((at, c)) = text.char_indices().nth(rng.usize(..count.max(1))) {
                            text.replace_range(at..at + c.len_utf8(), "");
                        }
                    }
                    _ => pieces[index].1 = formats[rng.usize(..formats.len())].clone(),
                }
            }
            let width = if round % 2 == 0 { 120.0 } else { f32::INFINITY };
            let job = job_of(&pieces, width);
            let full = ctx.fonts_mut(|fonts| fonts.layout_job(job.clone()));
            let (incremental, layout) =
                ctx.fonts_mut(|fonts| fonts.layout_job_incremental(job, previous.as_ref()));
            assert_eq!(
                format!("{incremental:#?}"),
                format!("{full:#?}"),
                "round {round}"
            );
            previous = Some(layout);
        }
        // One edited single-line piece lays out one paragraph; the rest keep their galleys.
        let pieces: Vec<(String, TextFormat)> = (0..12)
            .map(|i| (format!("piece {i}\n"), formats[i % formats.len()].clone()))
            .collect();
        let (_, first) =
            ctx.fonts_mut(|fonts| fonts.layout_job_incremental(job_of(&pieces, 120.0), None));
        let mut edited = pieces.clone();
        edited[5].0.insert(7, 'x');
        let (_, second) = ctx
            .fonts_mut(|fonts| fonts.layout_job_incremental(job_of(&edited, 120.0), Some(&first)));
        for (index, (old, new)) in first.galleys().iter().zip(second.galleys()).enumerate() {
            assert_eq!(Arc::ptr_eq(old, new), index != 5, "paragraph {index}");
        }
        edited[8].1 = formats[0].clone();
        let (_, third) = ctx
            .fonts_mut(|fonts| fonts.layout_job_incremental(job_of(&edited, 120.0), Some(&second)));
        for (index, (old, new)) in second.galleys().iter().zip(third.galleys()).enumerate() {
            assert_eq!(Arc::ptr_eq(old, new), index != 8, "paragraph {index}");
        }
    }

    /// The vendored epaint keeps harfrust shape plans per face. A plan cached for one script
    /// or direction must not reach a run with another: a text has to lay out the same after
    /// other scripts filled the cache. A debug build also compares every shaped run with an
    /// uncached shaping.
    #[test]
    fn cached_shape_plans_follow_the_script_of_each_run() {
        use eframe::egui::{self, Color32, FontId, text::LayoutJob};
        let new_ctx = || {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            ctx.run_ui(egui::RawInput::default(), |_| {})
                .drop_without_applying_deltas();
            ctx
        };
        let glyphs = |ctx: &egui::Context, text: &str, size: f32| {
            let job = LayoutJob::simple(
                text.to_owned(),
                FontId::proportional(size),
                Color32::WHITE,
                f32::INFINITY,
            );
            let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
            galley
                .rows
                .iter()
                .flat_map(|row| row.glyphs.iter())
                .map(|glyph| {
                    (
                        glyph.chr,
                        glyph.pos.x.to_bits(),
                        glyph.advance_width.to_bits(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let texts = [
            "office -> 1/2 AVATAR",
            "Ελληνικά σοφίας",
            "Привет, мир",
            "abc שלום abc",
            "office -> 1/2 AVATAR",
        ];
        let warmed = new_ctx();
        for text in texts {
            // Another size, so the second pass shapes again instead of reusing a galley.
            let _ = glyphs(&warmed, text, 11.0);
        }
        for text in texts {
            let fresh = glyphs(&new_ctx(), text, 14.0);
            assert!(!fresh.is_empty());
            assert_eq!(glyphs(&warmed, text, 14.0), fresh, "{text}");
        }
    }

    #[test]
    fn the_image_list_follows_the_text_it_was_read_from() {
        use super::{Editor, Find};
        use eframe::egui;
        use rustidian::{search::FileMatcher, tab::Tab};
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx, true);
        let mut document = rustidian::vault::Document::new("Note.md".into());
        document.text = "![[a.png]]\n".into();
        let mut tab = Tab::new(document);
        let mut editor = Editor::default();
        let mut find = Find::default();
        let mut files = FileMatcher::from_notes(&[]);
        let mut frame = |editor: &mut Editor, tab: &mut Tab| {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                let id = egui::Id::unique("embeds");
                editor.show(ui, tab, id, &mut find, &mut files, None, &[]);
            })
            .drop_without_applying_deltas();
        };
        frame(&mut editor, &mut tab);
        assert_eq!(editor.embeds.len(), 1);
        tab.document.text = "plain\n".into();
        frame(&mut editor, &mut tab);
        assert!(editor.embeds.is_empty());
    }

    #[test]
    fn external_document_edit_replaces_a_real_widget_redo_branch() {
        use rustidian::vault::Document;
        let ctx = egui::Context::default();
        let root = std::path::Path::new("/disposable-agent-history");
        let id = egui::Id::unique("agent-history-widget");
        let mut document = Document::new("Note.md".into());
        document.text = "Original note".into();
        document_history(&ctx, root, &document.path).store(&ctx, id);
        let frame = |document: &mut Document, time, events: Vec<egui::Event>| {
            ctx.memory_mut(|memory| memory.request_focus(id));
            let events = std::iter::once(egui::Event::ModifiersChanged(
                egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
            ))
            .chain(events)
            .collect();
            ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.add(
                        TextEdit::multiline(&mut document.text)
                            .id(id)
                            .desired_width(400.0),
                    );
                },
            )
            .drop_without_applying_deltas();
        };
        let key = |key| egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
        };
        frame(&mut document, 0.0, vec![]);
        frame(
            &mut document,
            0.1,
            vec![egui::Event::Paste("Prior edit ".into())],
        );
        assert_ne!(document.text, "Original note");
        frame(&mut document, 0.2, vec![key(Key::Z)]);
        assert_eq!(document.text, "Original note");
        let before = document.clone();
        document.text = "Agent replacement".into();
        record_document_edit(&ctx, root, &before, &document);
        frame(&mut document, 0.3, vec![key(Key::Y)]);
        assert_eq!(
            document.text, "Agent replacement",
            "Applying an external edit must discard the old Redo branch"
        );
        frame(&mut document, 0.4, vec![key(Key::Z)]);
        assert_eq!(document.text, "Original note");
        frame(&mut document, 0.5, vec![key(Key::Y)]);
        assert_eq!(document.text, "Agent replacement");
        frame(&mut document, 0.6, vec![key(Key::Y)]);
        assert_eq!(
            document.text, "Agent replacement",
            "Extra Redo must never resurrect the earlier discarded edit"
        );
    }

    #[test]
    fn inactive_display_math_hides_opening_delimiters_and_retains_source_positions() {
        let source = "Before\n\n$$\nx^2\n$$\n\nAfter";
        let parsed = Markdown::parse(source);
        let image = LiveImage {
            range: 8..10,
            block: Some(8..17),
            uri: "bytes://math-layout-test.svg".into(),
            size: egui::vec2(80.0, 40.0),
            math: Some(0),
            note: None,
            diagram: None,
        };
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let job = layout(
                ui,
                source,
                &parsed,
                920.0,
                Decorations {
                    live: true,
                    active_line: None,
                    matched: None,
                    images: std::slice::from_ref(&image),
                },
            );
            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
            assert_eq!(galley.text(), source);
            assert_eq!(galley.end().index.0, source.chars().count());
            let opening = galley.layout_from_cursor(CCursor::new(8));
            assert!(
                galley.rows[opening.row].visuals.mesh.is_empty(),
                "Inactive display math must not paint its opening dollars under the formula"
            );
            assert!(galley.rows[opening.row].height() >= 40.0);
            let after = galley.layout_from_cursor(CCursor::new(19));
            assert!(
                !galley.rows[after.row].visuals.mesh.is_empty(),
                "Hiding formula source must preserve the following prose"
            );
        })
        .drop_without_applying_deltas();
    }

    fn pressed(key: Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn pre_editor_actions_take_only_preceding_plain_text_and_defer_unsafe_sequences() {
        let mut events = vec![
            pressed(Key::A),
            egui::Event::Text("π یادداشت".into()),
            pressed(Key::Enter),
            egui::Event::Text("after".into()),
            pressed(Key::Enter),
        ];
        assert_eq!(
            text_before_action(&mut events).as_deref(),
            Some("π یادداشت")
        );
        assert_eq!(
            events,
            vec![
                pressed(Key::A),
                pressed(Key::Enter),
                egui::Event::Text("after".into()),
                pressed(Key::Enter)
            ]
        );
        for event in [
            pressed(Key::ArrowLeft),
            pressed(Key::Backspace),
            egui::Event::Paste("paste".into()),
        ] {
            let mut events = vec![egui::Event::Text("before".into()), event, pressed(Key::Tab)];
            let original = events.clone();
            assert!(text_before_action(&mut events).is_none());
            assert_eq!(events, original);
        }
        let mut ordinary = vec![egui::Event::Text("ordinary typing".into())];
        let original = ordinary.clone();
        assert_eq!(text_before_action(&mut ordinary), Some(String::new()));
        assert_eq!(ordinary, original);
    }

    #[test]
    fn modifier_transitions_alone_do_not_defer_link_following() {
        let mut action = pressed(Key::Enter);
        if let egui::Event::Key { modifiers, .. } = &mut action {
            *modifiers = egui::Modifiers::COMMAND;
        }
        let mut events = vec![
            pressed(Key::ControlLeft),
            egui::Event::ModifiersChanged(egui::Modifiers::COMMAND),
            action,
        ];
        let original = events.clone();
        assert_eq!(text_before_action(&mut events), Some(String::new()));
        assert_eq!(events, original);
    }

    #[test]
    fn shifted_completion_text_keeps_modifier_events_without_deferring_tab() {
        let shift = egui::Event::ModifiersChanged(egui::Modifiers::SHIFT);
        let release = egui::Event::ModifiersChanged(egui::Modifiers::NONE);
        let mut events = vec![
            shift.clone(),
            egui::Event::Text("[[Viewer".into()),
            release.clone(),
            pressed(Key::Tab),
        ];
        assert_eq!(text_before_action(&mut events).as_deref(), Some("[[Viewer"));
        assert_eq!(events, vec![shift, release, pressed(Key::Tab)]);
        for modifiers in [
            egui::Modifiers::CTRL,
            egui::Modifiers::ALT,
            egui::Modifiers::COMMAND,
        ] {
            let mut events = vec![
                egui::Event::ModifiersChanged(modifiers),
                egui::Event::Text("before".into()),
                pressed(Key::Tab),
            ];
            assert_eq!(text_before_action(&mut events).as_deref(), Some("before"));
            assert_eq!(
                events,
                vec![egui::Event::ModifiersChanged(modifiers), pressed(Key::Tab)]
            );
            let mut shortcut = pressed(Key::A);
            if let egui::Event::Key {
                modifiers: state, ..
            } = &mut shortcut
            {
                *state = modifiers;
            }
            let mut events = vec![
                shortcut,
                egui::Event::Text("before".into()),
                pressed(Key::Tab),
            ];
            let original = events.clone();
            assert_eq!(text_before_action(&mut events), None);
            assert_eq!(events, original);
        }
    }

    #[test]
    fn completion_consumes_only_the_first_action_in_event_order() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![pressed(Key::Enter), pressed(Key::Tab), pressed(Key::Enter)],
                ..Default::default()
            },
            |ui| {
                assert!(!consume_action(ui, egui::Modifiers::NONE, &[Key::Tab]));
                assert!(consume_action(
                    ui,
                    egui::Modifiers::NONE,
                    &[Key::Tab, Key::Enter]
                ));
                assert_eq!(
                    ui.input(|input| input
                        .events
                        .iter()
                        .filter_map(|event| {
                            if let egui::Event::Key {
                                key, pressed: true, ..
                            } = event
                            {
                                Some(*key)
                            } else {
                                None
                            }
                        })
                        .collect::<Vec<_>>()),
                    vec![Key::Tab, Key::Enter]
                );
                assert!(!consume_action(ui, egui::Modifiers::COMMAND, &[Key::Tab]));
                ui.input_mut(|input| {
                    let mut shifted = pressed(Key::Enter);
                    if let egui::Event::Key { modifiers, .. } = &mut shifted {
                        *modifiers = egui::Modifiers::SHIFT;
                    }
                    input.events = vec![shifted];
                });
                assert!(!consume_action(ui, egui::Modifiers::NONE, &[Key::Enter]));
            },
        );
        output.textures_delta.clear();
    }

    #[test]
    fn folded_rows_keep_logical_text_but_hit_testing_and_arrows_skip_the_hidden_body() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let source = "## Parent π\n\nHIDDEN\n\n## Sibling\nVISIBLE";
        let sections = rustidian::folding::Sections::new(source, &Markdown::parse(source));
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut galley = ui.fonts_mut(|fonts| {
                fonts.layout_no_wrap(source.into(), FontId::proportional(18.0), Color32::WHITE)
            });
            let plain = galley.clone();
            let start = sections.0[1].heading_chars.start;
            let end = sections.0[0].heading_chars.end - 1;
            collapse_rows(&mut galley, &[sections.0[0].body_chars.clone()]);
            assert_eq!(galley.text(), source);
            assert_eq!(galley.end().index.0, source.chars().count());
            assert!(galley.size().y < plain.size().y);
            let hidden: Vec<_> = galley
                .rows
                .iter()
                .filter(|row| row.height() == 0.0)
                .collect();
            assert!(!hidden.is_empty());
            assert!(hidden.iter().all(|row| row.visuals.mesh.is_empty()));
            for (folded, original) in galley.rows.iter().zip(&plain.rows) {
                assert_eq!(folded.glyphs, original.glyphs);
                if folded.height() > 0.0 {
                    assert_eq!(folded.visuals, original.visuals);
                }
            }
            assert!(plain.rows.iter().any(|row| !row.visuals.mesh.is_empty()));
            assert_eq!(
                galley
                    .cursor_right_one_character(&CCursor::new(end))
                    .index
                    .0,
                start
            );
            assert_eq!(
                galley
                    .cursor_left_one_character(&CCursor::new(start))
                    .index
                    .0,
                end
            );
            assert_eq!(
                galley.cursor_down_one_row(&CCursor::new(0), None).0.index.0,
                start
            );
            assert_eq!(
                galley
                    .cursor_up_one_row(&CCursor::new(start), None)
                    .0
                    .index
                    .0,
                0
            );
            let point = galley.pos_from_cursor(CCursor::new(start)).center();
            assert_eq!(galley.cursor_from_pos(point.to_vec2()).index.0, start);
            assert_eq!(
                plain.cursor_right_one_character(&CCursor::new(end)).index.0,
                end + 1
            );
        });
        output.textures_delta.clear();
    }

    #[test]
    fn live_table_space_retains_logical_text_and_only_removes_its_own_visuals() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let source = "Before π\n\n| A | B |\n| --- | --- |\n| α | β |\n\nAfter سلام\n";
        let parsed = Markdown::parse(source);
        let table = &parsed.tables[0];
        let start = source[..table.range.start].chars().count();
        let end = source[..table.range.end].chars().count();
        let placement = crate::table_ui::Placement {
            ordinal: 0,
            bytes: table.range.clone(),
            characters: start..end,
            widths: vec![80.0, 80.0],
            heights: vec![32.4, 32.4],
            available: 920.0,
        };
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut galley = ui.fonts_mut(|fonts| {
                fonts.layout_no_wrap(source.into(), FontId::proportional(18.0), Color32::WHITE)
            });
            let original = galley.clone();
            reserve_table_rows(&mut galley, std::slice::from_ref(&placement));
            assert_eq!(galley.text(), source);
            assert_eq!(galley.end().index.0, source.chars().count());
            let mut character = 0;
            let mut reserved = 0.0;
            let mut table_rows = 0;
            for (row, plain) in galley.rows.iter().zip(&original.rows) {
                assert_eq!(row.glyphs, plain.glyphs);
                if placement.characters.contains(&character) {
                    assert!(row.visuals.mesh.is_empty());
                    assert!(!plain.visuals.mesh.is_empty());
                    reserved += row.height();
                    table_rows += 1;
                } else {
                    assert_eq!(row.visuals, plain.visuals);
                }
                character += row.char_count_including_newline().0;
            }
            assert_eq!(table_rows, 3);
            assert!((reserved - placement.height() - 2.0).abs() < 0.01);
            let after = galley.pos_from_cursor(CCursor::new(end));
            let before = galley.pos_from_cursor(CCursor::new(start));
            assert!((after.top() - before.top() - reserved).abs() < 0.01);
            assert!(original.rows.iter().all(|row| row.height() > 0.0));
        });
        output.textures_delta.clear();
    }

    use super::*;

    #[test]
    fn syntax_layout_preserves_original_bytes_and_indents_each_code_line_once() {
        let source = include_str!("../tests/fixtures/syntax.md");
        let parsed = Markdown::parse(source);
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx, true);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            crate::theme::document_style(ui, crate::theme::DEFAULT_DOCUMENT_FONT_SIZE);
            for live in [false, true] {
                let job = layout(
                    ui,
                    source,
                    &parsed,
                    920.0,
                    Decorations {
                        live,
                        active_line: None,
                        matched: None,
                        images: &[],
                    },
                );
                assert_eq!(job.text, source);
                for (needle, expected) in [
                    ("fn main", Color32::from_rgb(250, 153, 205)),
                    ("**literal**", Color32::from_rgb(68, 207, 110)),
                    ("42", Color32::from_rgb(168, 130, 255)),
                    ("// A comment", crate::theme::DARK_FAINT),
                ] {
                    let byte = source.find(needle).unwrap();
                    let section = job
                        .sections
                        .iter()
                        .find(|section| section.byte_range.contains(&byte.into()))
                        .unwrap();
                    assert_eq!(section.format.color, expected, "{needle}");
                    assert_eq!(section.format.font_id.size, 15.75);
                }
                let first = source.find("fn main").unwrap();
                let end = first + source[first..].find('\n').unwrap();
                let leading: f32 = job
                    .sections
                    .iter()
                    .filter(|section| {
                        section.byte_range.start.0 >= first && section.byte_range.start.0 <= end
                    })
                    .map(|section| section.leading_space)
                    .sum();
                assert_eq!(leading, 16.0);
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn markdown_layout_keeps_wrapped_quote_rows_inside_their_inset() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let source = "> Alpha Bravo Charlie Delta Echo Foxtrot Golf Hotel India Juliet Kilo Lima Mike November\n\nOutside.\n";
        let parsed = Markdown::parse(source);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            for width in [180.0, 320.0, 900.0] {
                let job = layout(
                    ui,
                    source,
                    &parsed,
                    width,
                    Decorations {
                        live: true,
                        active_line: None,
                        matched: None,
                        images: &[],
                    },
                );
                let indents = quote_indents(source, &parsed, &job);
                let (galley, previous) = ui.fonts_mut(|fonts| {
                    fonts.layout_job_incremental_indented(job.clone(), None, &indents)
                });
                let (reused, _) = ui.fonts_mut(|fonts| {
                    fonts.layout_job_incremental_indented(job, Some(&previous), &indents)
                });
                let mut character = 0;
                let quote_end = source.find('\n').unwrap();
                let mut visible_rows = 0;
                for (row, reused_row) in galley.rows.iter().zip(&reused.rows) {
                    assert!(
                        Arc::ptr_eq(&row.row, &reused_row.row),
                        "Unchanged paragraphs must still reuse layout"
                    );
                    if character < quote_end
                        && row.glyphs.iter().any(|glyph| glyph.chr.is_alphabetic())
                    {
                        visible_rows += 1;
                        assert!(
                            row.rect().left() >= 16.5,
                            "width={width}: wrapped row crossed the quote rule: {:?}",
                            row.rect()
                        );
                        assert!(
                            row.rect().right() <= width + 1.0,
                            "The inset must also reserve space at the right edge"
                        );
                    }
                    character += row.char_count_including_newline().0;
                }
                if width < 900.0 {
                    assert!(visible_rows > 1);
                }
                let mut deeper = indents.clone();
                deeper[0] += 17.0;
                let job = layout(
                    ui,
                    source,
                    &parsed,
                    width,
                    Decorations {
                        live: true,
                        active_line: None,
                        matched: None,
                        images: &[],
                    },
                );
                let (changed, _) = ui.fonts_mut(|fonts| {
                    fonts.layout_job_incremental_indented(job, Some(&previous), &deeper)
                });
                assert!(
                    !Arc::ptr_eq(&galley.rows[0].row, &changed.rows[0].row),
                    "A changed inset must invalidate that paragraph"
                );
                assert!(
                    Arc::ptr_eq(
                        &galley.rows.last().unwrap().row,
                        &changed.rows.last().unwrap().row
                    ),
                    "Unchanged outside text must still reuse layout"
                );
            }
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn markdown_layout_html_breaks_preserve_character_indices_and_source_mode() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            for tag in ["<br>", "<br/>", "<br />", "</br>", "<BR>"] {
                let source = format!("Before{tag}After");
                let parsed = Markdown::parse(&source);
                for live in [false, true] {
                    let job = layout(
                        ui,
                        &source,
                        &parsed,
                        500.0,
                        Decorations {
                            live,
                            active_line: None,
                            matched: None,
                            images: &[],
                        },
                    );
                    assert_eq!(job.text.chars().count(), source.chars().count());
                    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                    let before = galley.pos_from_cursor(CCursor::new(1));
                    let after = galley.pos_from_cursor(CCursor::new(6 + tag.len()));
                    if live {
                        assert!(
                            after.top() >= before.bottom() - 0.1,
                            "{tag} must create a line break"
                        );
                    } else {
                        assert_eq!(before.top(), after.top());
                        assert_eq!(galley.job.text, source);
                    }
                }
            }
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn an_inline_image_keeps_its_reserved_width_when_the_row_wraps_before_it() {
        // Live preview reserves an inline formula's width as the leading space
        // of its hidden source. A soft wrap just before it must keep that space.
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let format = egui::TextFormat::simple(FontId::proportional(18.0), Color32::WHITE);
            let mut wrapped = 0;
            for width in (120..400).map(|width| width as f32) {
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = width;
                job.append("and the weights sum to ", 0.0, format.clone());
                job.append("$1$", 24.0, format.clone());
                job.append(":", 0.0, format.clone());
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                let mut start = 0;
                for row in &galley.rows {
                    let count = row.char_count_excluding_newline().0;
                    if start == 23 && count > 0 {
                        wrapped += 1;
                        assert!(
                            (row.pos.x + row.glyphs[0].pos.x - 24.0).abs() < 0.5,
                            "width={width}: the formula's space must open its row, row={:?}",
                            row.rect()
                        );
                    }
                    start += count;
                }
            }
            assert!(wrapped > 0, "Some width must wrap just before the formula");
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn indexed_decorations_match_egui_at_unicode_and_wrapped_row_boundaries() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        for source in [
            "",
            "é 👋 你好\n\nlast\n",
            "A long wrapped paragraph with many words and é 👋 characters.\nAnother long wrapped paragraph with many words.",
        ] {
            let mut text = source.to_owned();
            let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
                let output = TextEdit::multiline(&mut text)
                    .desired_width(80.0)
                    .font(FontId::proportional(18.0))
                    .show(ui);
                let positioned = PositionedText::new(&output);
                for character in 0..=source.chars().count() {
                    assert_eq!(
                        positioned.at(character),
                        output.galley.pos_from_cursor(CCursor::new(character)),
                        "character {character} in {source:?}",
                    );
                }
                assert_eq!(
                    positioned.at(source.chars().count() + 10),
                    output.galley.pos_from_cursor(output.galley.end())
                );
                if source.len() > 70 {
                    assert!(output.galley.rows.len() > 3, "Exercise soft wrapping");
                }
            });
            frame.textures_delta.clear();
            assert_eq!(text, source);
        }
    }

    #[test]
    fn a_find_selection_stops_waiting_for_an_editor_without_focus() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut document = rustidian::vault::Document::new("Note.md".into());
        document.text = "alpha beta".into();
        let mut tab = Tab::new(document);
        // The bar closed on "beta" while focus went elsewhere.
        let mut find = Find {
            restore: Some(6..10),
            ..Default::default()
        };
        let mut editor = Editor::default();
        let mut files = FileMatcher::new(Vec::new());
        let id = egui::Id::unique("note-editor");
        let mut waiting = Vec::new();
        for frame in 0..8 {
            ctx.run_ui(
                egui::RawInput {
                    time: Some(f64::from(frame) * 0.1),
                    ..Default::default()
                },
                |ui| {
                    editor.show(ui, &mut tab, id, &mut find, &mut files, None, &[]);
                },
            )
            .drop_without_applying_deltas();
            waiting.push(find.restore.is_some());
        }
        assert!(
            waiting[0],
            "The selection waits a moment for the editor's focus"
        );
        assert!(!waiting[7], "The wait for the editor's focus must end");
    }
}

/// B11, B13, B14 e as sobras da F2: as versões novas contra as antigas, guardadas aqui como
/// oráculo, e a contagem do trabalho repetido.
#[cfg(test)]
mod optimisation_tests {
    use super::*;

    const TEXTS: [&str; 6] = [
        "",
        "texto sem nada",
        "ação 🎉 你好\r\n\r\nfim",
        "\u{feff}---\ntitulo: é\n---\n> [!note]- Fechado\n> corpo ç\n\n> [!tip]+ Aberto\n> corpo\n",
        "<div align=\"center\">\né\n</div>\n\n```mermaid\ngraph TD\n```\nfim 🎉\n",
        "> [!warning]- 🎉\r\n> um\r\n> dois\r\n\r\n<p>\r\n$$\r\nx\r\n$$\r\n<details>\r\n",
    ];

    #[test]
    fn the_character_counter_matches_counting_from_the_start() {
        for text in TEXTS {
            let bytes: Vec<usize> = (0..=text.len())
                .filter(|&byte| text.is_char_boundary(byte))
                .collect();
            let mut counter = CharCounter::new(text);
            // Para a frente, para trás e aos saltos.
            let jumps = bytes.iter().step_by(3).chain(bytes.iter().rev().step_by(2));
            for &byte in bytes.iter().chain(jumps) {
                assert_eq!(
                    counter.at(byte),
                    text[..byte].chars().count(),
                    "{byte} {text:?}"
                );
            }
            let mut counter = CharCounter::new(text);
            for &byte in &bytes {
                counter.at(byte);
            }
            assert!(counter.scanned <= text.len(), "Em ordem, uma passada só");
        }
    }

    fn hidden_before(
        text: &str,
        parsed: &Markdown,
        callout_folds: &HashMap<String, bool>,
        active_line: Option<&Range<usize>>,
        images: &mut Vec<LiveImage>,
        mut hidden: Vec<Range<usize>>,
    ) -> Vec<Range<usize>> {
        for (callout, key) in parsed.callouts.iter().zip(callout_keys(parsed)) {
            if callout_folds
                .get(&key)
                .copied()
                .unwrap_or(callout.folded.unwrap_or(false))
                && !callout.body.is_empty()
            {
                let start = text[..callout.body.start].chars().count();
                hidden.push(start..start + text[callout.body.clone()].chars().count());
            }
        }
        for line in &parsed.html_tag_lines {
            if !active_line
                .is_some_and(|active| active.start < line.end && active.end >= line.start)
            {
                hidden.push(text[..line.start].chars().count()..text[..line.end].chars().count());
            }
        }
        for image in images.iter() {
            if let Some(block) = &image.block {
                let start = (image.range.end + 1).min(block.end);
                hidden.push(text[..start].chars().count()..text[..block.end].chars().count());
            }
        }
        hidden.sort_by_key(|range| range.start);
        let mut merged: Vec<Range<usize>> = Vec::new();
        for range in hidden {
            if let Some(previous) = merged
                .last_mut()
                .filter(|previous| previous.end >= range.start)
            {
                previous.end = previous.end.max(range.end);
            } else {
                merged.push(range);
            }
        }
        images.retain(|image| {
            let character = text[..image.range.start].chars().count();
            !merged.iter().any(|range| range.contains(&character))
        });
        merged
    }

    fn image(range: Range<usize>, block: Option<Range<usize>>) -> LiveImage {
        LiveImage {
            range,
            block,
            uri: String::new(),
            size: egui::Vec2::ZERO,
            math: None,
            note: None,
            diagram: None,
        }
    }

    /// Uma imagem no começo de cada linha, e a cada três um bloco que esconde a linha seguinte.
    fn images_of(text: &str) -> Vec<LiveImage> {
        let mut start = 0;
        let lines: Vec<Range<usize>> = text
            .split_inclusive('\n')
            .map(|line| {
                start += line.len();
                start - line.len()..start
            })
            .collect();
        lines
            .iter()
            .enumerate()
            .map(|(number, line)| {
                let first = line.start..line.start + text[line.clone()].trim_end().len();
                let block = (number % 3 == 1)
                    .then(|| line.start..lines.get(number + 1).map_or(line.end, |next| next.end));
                image(first, block)
            })
            .collect()
    }

    #[test]
    fn hidden_ranges_and_images_match_the_counting_from_the_start() {
        for text in TEXTS {
            let parsed = Markdown::parse(text);
            let folded: HashMap<String, bool> = callout_keys(&parsed)
                .into_iter()
                .map(|key| (key, true))
                .collect();
            let length = text.chars().count();
            let folds = [
                Vec::new(),
                std::iter::once(0..length.min(3)).collect(),
                vec![length / 2..length, length..length, 1..1],
            ];
            for callout_folds in [HashMap::new(), folded] {
                for active_line in [None, Some(0..text.find('\n').unwrap_or(text.len()))] {
                    for hidden in &folds {
                        let mut before = images_of(text);
                        let mut after = before.clone();
                        let old = hidden_before(
                            text,
                            &parsed,
                            &callout_folds,
                            active_line.as_ref(),
                            &mut before,
                            hidden.clone(),
                        );
                        let new = live_hidden(
                            text,
                            &parsed,
                            &callout_folds,
                            active_line.as_ref(),
                            &mut after,
                            hidden.clone(),
                        );
                        assert_eq!(new, old, "{text:?}");
                        assert!(before == after, "{text:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_rows_with_images_match_the_search_through_every_image() {
        for text in TEXTS {
            let mut images = images_of(text);
            images.reverse();
            let starts = image_starts(&images, text);
            let length = text.chars().count();
            for first in 0..=length + 1 {
                for last in first..=length + 2 {
                    let old = images.iter().any(|image| {
                        let start = text[..image.range.start].chars().count();
                        start >= first && start <= last
                    });
                    assert_eq!(
                        starts_between(&starts, first, last),
                        old,
                        "{first}..={last} {text:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_same_search_runs_once_and_an_edit_or_a_new_query_runs_it_again() {
        let mut find = Find {
            query: "a".into(),
            ..Default::default()
        };
        for text in ["", "banana", "Ação 🎉\r\nA", "\u{feff}---\na: a\n---\naaa"] {
            assert_eq!(&*find.matches(text), find_matches(text, "a"), "{text:?}");
        }
        let searches = find.found.searches;
        let mut text = String::from("casa e Casa");
        for _ in 0..4 {
            find.matches(&text);
        }
        assert_eq!(find.found.searches, searches + 1);
        text.push('a');
        assert_eq!(&*find.matches(&text), find_matches(&text, "a"));
        find.query = "casa".into();
        assert_eq!(&*find.matches(&text), find_matches(&text, "casa"));
        find.query.clear();
        assert!(find.matches(&text).is_empty());
        assert_eq!(find.found.searches, searches + 4);
    }

    #[test]
    fn two_equal_editor_frames_with_the_find_bar_search_once() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut document = rustidian::vault::Document::new("Note.md".into());
        document.text = "casa amarela, casa azul".into();
        let mut tab = Tab::new(document);
        let mut find = Find {
            open: true,
            query: "casa".into(),
            ..Default::default()
        };
        let mut editor = Editor::default();
        let mut files = FileMatcher::new(Vec::new());
        let id = egui::Id::unique("find-once");
        let mut frame = |tab: &mut Tab, find: &mut Find| {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                find_bar(ui, find, tab, id);
                editor.show(ui, tab, id, find, &mut files, None, &[]);
            })
            .drop_without_applying_deltas();
        };
        frame(&mut tab, &mut find);
        frame(&mut tab, &mut find);
        assert_eq!(find.found.searches, 1);
        tab.document.text.push_str(" casa");
        frame(&mut tab, &mut find);
        assert_eq!(find.found.searches, 2);
        assert_eq!(find.matches(&tab.document.text).len(), 3);
    }

    /// Um cursor posto entre o `\r` e o `\n` e uma tecla: devolve o texto depois dela.
    fn press_between_crlf(event: egui::Event) -> String {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut document = rustidian::vault::Document::new("Note.md".into());
        document.text = "ab\r\ncd\r\n".into();
        let mut tab = Tab::new(document);
        let mut find = Find::default();
        let mut editor = Editor::default();
        let mut files = FileMatcher::new(Vec::new());
        let id = egui::Id::unique("between-crlf");
        let mut frame = |tab: &mut Tab, events: Vec<egui::Event>| {
            ctx.memory_mut(|memory| memory.request_focus(id));
            ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    editor.show(ui, tab, id, &mut find, &mut files, None, &[]);
                },
            )
            .drop_without_applying_deltas();
        };
        frame(&mut tab, Vec::new());
        frame(&mut tab, Vec::new());
        let mut state = TextEditState::load(&ctx, id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(3))));
        state.store(&ctx, id);
        frame(&mut tab, vec![event]);
        tab.document.text
    }

    fn pressed(key: Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn a_cursor_already_between_cr_and_lf_never_splits_the_line_break() {
        assert_eq!(press_between_crlf(pressed(Key::Backspace)), "a\r\ncd\r\n");
        assert_eq!(press_between_crlf(pressed(Key::Delete)), "abcd\r\n");
        assert_eq!(
            press_between_crlf(egui::Event::Text("é".into())),
            "abé\r\ncd\r\n"
        );
    }
}
