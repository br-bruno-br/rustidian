use eframe::egui::{
    self, Key, TextEdit,
    text::{CCursor, CCursorRange},
    widgets::text_edit::TextEditState,
};
use rustidian::{
    tab::Tab,
    tables::{Action, CellDraft, Table},
};
use std::{collections::HashMap, ops::Range};

type CellKey = (usize, usize, usize);
const EDGE_SIZE: f32 = 14.0;

struct Cell {
    text: String,
    /// O Markdown de que `presentation` foi feita: igual, ela serve de novo.
    markdown: String,
    presentation: crate::preview::TableCell,
}

#[cfg(test)]
thread_local! {
    /// Quantas células este fio analisou (teste de custo).
    static PRESENTATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A célula pronta para a Leitura: a que sobrou das tabelas anteriores com o mesmo Markdown, ou
/// uma nova.
fn presentation(
    kept: &mut HashMap<String, Vec<crate::preview::TableCell>>,
    markdown: &str,
) -> crate::preview::TableCell {
    kept.get_mut(markdown)
        .and_then(Vec::pop)
        .unwrap_or_else(|| {
            #[cfg(test)]
            PRESENTATIONS.set(PRESENTATIONS.get() + 1);
            crate::preview::TableCell::new(markdown)
        })
}

struct TableView {
    model: Table,
    cells: Vec<Vec<Cell>>,
    /// Drawn as a table (not as source) the last time; held while the mouse button is down.
    rendered: Option<bool>,
}

struct Draft {
    key: CellKey,
    cell: CellDraft,
}

/// A rectangular cell range, chosen by dragging, Shift+click or a row/column handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Selection {
    table: usize,
    anchor: (usize, usize),
    head: (usize, usize),
}

impl Selection {
    fn ranges(&self, rows: usize, columns: usize) -> (Range<usize>, Range<usize>) {
        let span =
            |a: usize, b: usize, limit: usize| a.min(b).min(limit)..(a.max(b) + 1).min(limit);
        (
            span(self.anchor.0, self.head.0, rows),
            span(self.anchor.1, self.head.1, columns),
        )
    }
}

fn cell_under(
    outer: egui::Rect,
    widths: &[f32],
    heights: &[f32],
    pos: egui::Pos2,
) -> (usize, usize) {
    let locate = |sizes: &[f32], offset: f32| {
        let mut edge = 0.0;
        sizes
            .iter()
            .position(|size| {
                edge += size;
                offset < edge
            })
            .unwrap_or(sizes.len().saturating_sub(1))
    };
    (
        locate(heights, pos.y - outer.top()),
        locate(widths, pos.x - outer.left()),
    )
}

/// A small handle on a row's left edge or a column's top edge; clicking it selects the line.
fn grip(
    ui: &mut egui::Ui,
    id: egui::Id,
    rect: egui::Rect,
    visible: bool,
    selected: bool,
    probe: String,
) -> Option<egui::Response> {
    let rect = rect.intersect(ui.clip_rect());
    if !rect.is_positive() {
        return None;
    }
    let response = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if visible || selected || response.hovered() {
        let color = if selected || response.hovered() {
            crate::theme::accent(ui)
        } else {
            ui.visuals().weak_text_color()
        };
        ui.painter().rect_filled(rect.shrink(1.0), 3, color);
        crate::ui_probe::record(ui.ctx(), probe, rect);
    }
    Some(response)
}

/// U27B G1: "Selecionar tabela inteira", nos menus da célula e das alças.
fn select_whole_button(ui: &mut egui::Ui) -> bool {
    let label = "Select whole table";
    let response = ui.button(rustidian::i18n::t(label));
    crate::ui_probe::record(ui.ctx(), format!("table-action:{label}"), response.rect);
    response.clicked()
}

#[derive(Default)]
pub struct Tables {
    owner: Option<egui::Id>,
    tab: Option<u64>,
    views: Vec<TableView>,
    focus: Option<CellKey>,
    error: Option<String>,
    draft: Option<Draft>,
    deferred: Vec<egui::Event>,
    raw_deferred: Vec<egui::Event>,
    exit: Option<usize>,
    selection: Option<Selection>,
    drag: Option<CellKey>,
    /// A seleção de texto que a célula tinha quando o menu de contexto abriu. O menu usa esta
    /// (e não a ao vivo) enquanto está aberto: um menu cujas linhas somem e aparecem durante o
    /// clique desloca os itens debaixo do mouse.
    frozen: Option<(CellKey, Range<usize>)>,
    /// A seleção que a célula retoma quando recebe o foco de volta depois de formatar (no lugar
    /// do "selecionar tudo" da navegação): o trecho já formatado.
    reselect: Option<(CellKey, Range<usize>)>,
    /// U27B G1: a tabela pedida no menu, em caracteres da nota, até o editor poder recebê-la.
    select_all: Option<Range<usize>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TableAction {
    Previous,
    Next,
    Down,
    Follow,
    /// Shift+Enter: a line break inside the cell, written as `<br>` in the file.
    Break,
    /// Arrow Up on the first visual line of the cell: the cell above (or out of the table).
    LineUp,
    /// Arrow Down on the last visual line of the cell: the cell below (or out of the table).
    LineDown,
}

/// Arrow Up/Down without modifiers, when the cell has nowhere left to go inside itself
/// (`can_up`/`can_down`). The arrow is taken out of the frame; whatever came after it waits for
/// the next one. Anything typed before it may have moved the caret, so then the arrow waits too.
fn take_vertical(
    events: &mut Vec<egui::Event>,
    deferred: &mut Vec<egui::Event>,
    can_up: bool,
    can_down: bool,
) -> Option<TableAction> {
    let (index, key, modifiers) = events.iter().enumerate().find_map(|(index, event)| {
        if let egui::Event::Key {
            key: key @ (Key::ArrowUp | Key::ArrowDown),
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
    if !modifiers.matches_exact(egui::Modifiers::NONE) {
        return None;
    }
    let moved_before = events[..index].iter().any(|event| {
        matches!(
            event,
            egui::Event::Key { pressed: true, .. }
                | egui::Event::Text(_)
                | egui::Event::Paste(_)
                | egui::Event::Cut
                | egui::Event::Ime(_)
        )
    });
    if moved_before {
        defer_from(events, deferred, index);
        return None;
    }
    let action = match key {
        Key::ArrowUp if can_up => TableAction::LineUp,
        Key::ArrowDown if can_down => TableAction::LineDown,
        _ => return None,
    };
    events.remove(index);
    defer_from(events, deferred, index);
    Some(action)
}

/// Whether the caret has no further visual line above (`.0`) and below (`.1`) it in the cell.
/// A selection always has room to leave. Rows of zero height do not count, as in `egui`.
fn vertical_room(galley: &egui::Galley, cursor: CCursorRange) -> (bool, bool) {
    if !cursor.is_empty() {
        return (true, true);
    }
    let row = galley.layout_from_cursor(cursor.primary).row;
    let sized = |index: usize| galley.rows[index].height() > 0.0;
    (
        !(0..row).any(sized),
        !(row + 1..galley.rows.len()).any(sized),
    )
}

fn take_action(
    events: &mut Vec<egui::Event>,
    deferred: &mut Vec<egui::Event>,
) -> Option<TableAction> {
    let (index, key, modifiers) = events.iter().enumerate().find_map(|(index, event)| {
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
    let action = if modifiers.matches_exact(egui::Modifiers::NONE) {
        if key == Key::Tab {
            TableAction::Next
        } else {
            TableAction::Down
        }
    } else if key == Key::Tab && modifiers.matches_exact(egui::Modifiers::SHIFT) {
        TableAction::Previous
    } else if key == Key::Enter && modifiers.matches_exact(egui::Modifiers::SHIFT) {
        TableAction::Break
    } else if key == Key::Enter && modifiers.matches_exact(egui::Modifiers::COMMAND) {
        TableAction::Follow
    } else {
        return None;
    };
    if action == TableAction::Follow {
        events.remove(index);
    } else {
        events.remove(index);
        defer_from(events, deferred, index);
    }
    Some(action)
}

/// Takes the first paste of a spreadsheet range out of `events`; the cells to fill.
fn take_cell_paste(events: &mut Vec<egui::Event>) -> Option<Vec<Vec<String>>> {
    let (index, cells) = events
        .iter()
        .enumerate()
        .find_map(|(index, event)| match event {
            egui::Event::Paste(text) => {
                rustidian::tables::paste_cells(text).map(|cells| (index, cells))
            }
            _ => None,
        })?;
    events.remove(index);
    Some(cells)
}

fn defer_from(events: &mut Vec<egui::Event>, deferred: &mut Vec<egui::Event>, index: usize) {
    for event in events.split_off(index) {
        if matches!(
            event,
            egui::Event::Key { .. }
                | egui::Event::Text(_)
                | egui::Event::ModifiersChanged(_)
                | egui::Event::Paste(_)
                | egui::Event::Copy
                | egui::Event::Cut
                | egui::Event::Ime(_)
        ) {
            deferred.push(event);
        } else {
            events.push(event);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub ordinal: usize,
    pub bytes: Range<usize>,
    pub characters: Range<usize>,
    pub widths: Vec<f32>,
    pub heights: Vec<f32>,
    pub available: f32,
}

impl Placement {
    pub fn height(&self) -> f32 {
        self.heights.iter().sum::<f32>() + 1.0 + EDGE_SIZE
    }
}

fn edge_button(
    ui: &mut egui::Ui,
    id: egui::Id,
    table: usize,
    rect: egui::Rect,
    column: bool,
) -> bool {
    let rect = rect.intersect(ui.clip_rect());
    if !rect.is_positive() {
        return false;
    }
    // Leave the existing last-column resize target independent of insertion.
    let mut hit = rect;
    if column {
        hit.min.x += 4.0;
    }
    if !hit.is_positive() {
        return false;
    }
    let response = ui
        .interact(hit, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if column {
            "Adicionar coluna"
        } else {
            "Adicionar linha"
        });
    if response.hovered() || response.has_focus() || response.is_pointer_button_down_on() {
        ui.painter().rect(
            rect,
            0,
            ui.visuals().window_fill,
            ui.visuals().widgets.noninteractive.bg_stroke,
            egui::StrokeKind::Inside,
        );
        crate::theme::icon_image(crate::theme::Icon::NewTab, ui.visuals().weak_text_color())
            .fit_to_exact_size(egui::Vec2::splat(10.0))
            .paint_at(
                ui,
                egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(10.0)),
            );
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                0,
                egui::Stroke::new(1.0, crate::theme::accent(ui)),
                egui::StrokeKind::Inside,
            );
        }
        crate::ui_probe::record(
            ui.ctx(),
            format!(
                "edit-table-add-{}:{table}",
                if column { "column" } else { "row" }
            ),
            rect,
        );
    }
    response.clicked()
        || response.has_focus()
            && ui.input_mut(|input| {
                input.consume_key(egui::Modifiers::NONE, Key::Enter)
                    || input.consume_key(egui::Modifiers::NONE, Key::Space)
            })
}

fn cell_id(id: egui::Id, key: CellKey) -> egui::Id {
    id.with(("table-cell", key))
}

impl Tables {
    pub fn raw_input(
        &mut self,
        ctx: &egui::Context,
        raw: &mut egui::RawInput,
        live_tab: Option<u64>,
    ) {
        if raw.viewport_id != egui::ViewportId::ROOT || raw.viewport().visible() == Some(false) {
            return;
        }
        if live_tab.is_none() || live_tab != self.tab {
            self.raw_deferred.clear();
            return;
        }
        let Some(owner) = self.owner else {
            return;
        };
        self.raw_deferred.append(&mut raw.events);
        raw.events = std::mem::take(&mut self.raw_deferred);
        let edges: Vec<_> = (0..self.views.len())
            .flat_map(|table| [false, true].map(|column| owner.with(("table-add", table, column))))
            .filter_map(|id| ctx.read_response(id))
            .filter(|response| {
                response.enabled()
                    && ctx.memory(|memory| memory.allows_interaction(response.layer_id))
            })
            .collect();
        let mut mutation = false;
        let mut split = None;
        for (index, event) in raw.events.iter().enumerate() {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } if edges.iter().any(|response| {
                    let local = ctx
                        .layer_transform_from_global(response.layer_id)
                        .map_or(*pos, |transform| transform * *pos);
                    response.interact_rect.contains(local)
                        && ctx.layer_id_at(*pos) == Some(response.layer_id)
                }) =>
                {
                    // Text before a click belongs to the old cell. Text after its
                    // release belongs to the new cell, which exists next frame.
                    if *pressed && mutation {
                        split = Some(index);
                        break;
                    }
                    if !pressed {
                        split = Some(index + 1);
                        break;
                    }
                }
                egui::Event::Key {
                    key: key @ (Key::Enter | Key::Space),
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.matches_exact(egui::Modifiers::NONE)
                    && edges.iter().any(|response| response.has_focus()) =>
                {
                    // Winit pairs a printable Space key with Text(" "). Keep
                    // that activation text with the button, not the new cell.
                    let end = index + 1;
                    let space_text = *key == Key::Space
                        && matches!(raw.events.get(end), Some(egui::Event::Text(text)) if text == " ");
                    split = Some(end + usize::from(space_text));
                    break;
                }
                egui::Event::Text(_)
                | egui::Event::Paste(_)
                | egui::Event::Cut
                | egui::Event::Ime(egui::ImeEvent::Commit(_))
                | egui::Event::Key {
                    key: Key::Backspace | Key::Delete | Key::Enter | Key::Tab,
                    pressed: true,
                    ..
                } => mutation = true,
                _ => {}
            }
        }
        if let Some(index) = split.filter(|index| *index < raw.events.len()) {
            self.raw_deferred = raw.events.split_off(index);
            ctx.request_repaint();
        }
    }

    pub fn prepare(
        &mut self,
        ui: &egui::Ui,
        document: (&std::path::Path, &str),
        models: &[Table],
        active_line: Option<&Range<usize>>,
        caret: Option<usize>,
        hidden: &[Range<usize>],
    ) -> Vec<Placement> {
        let (from, source) = document;
        if self.views.len() != models.len()
            || self.views.iter().zip(models).any(|(view, model)| {
                view.model.range != model.range || !view.model.is_current(source)
            })
        {
            // Uma edição, ou texto novo antes das tabelas, muda as faixas: as células cujo
            // Markdown não mudou não são analisadas de novo.
            let mut kept: HashMap<String, Vec<crate::preview::TableCell>> = HashMap::new();
            for cell in std::mem::take(&mut self.views)
                .into_iter()
                .flat_map(|view| view.cells.into_iter().flatten())
            {
                kept.entry(cell.markdown)
                    .or_default()
                    .push(cell.presentation);
            }
            self.views = models
                .iter()
                .enumerate()
                .map(|(table, model)| TableView {
                    rendered: None,
                    model: model.clone(),
                    cells: model
                        .rows
                        .iter()
                        .enumerate()
                        .map(|(row, _)| {
                            (0..model.alignments.len())
                                .map(|column| {
                                    // The reader shows `<br>` as a line break, so the row grows.
                                    let markdown = model.cell_markdown(source, row, column);
                                    let text = self
                                        .draft
                                        .as_ref()
                                        .filter(|draft| {
                                            draft.key == (table, row, column)
                                                && draft.cell.is_current(source)
                                        })
                                        .map_or_else(
                                            || model.cell_text(source, row, column),
                                            |draft| draft.cell.text.clone(),
                                        );
                                    Cell {
                                        text,
                                        presentation: presentation(&mut kept, &markdown),
                                        markdown,
                                    }
                                })
                                .collect()
                        })
                        .collect(),
                })
                .collect();
        }
        // Tables come in text order: one forward walk gives every start in characters.
        let mut counted = (0, 0);
        let starts: Vec<usize> = self
            .views
            .iter()
            .map(|view| {
                let byte = view.model.range.start;
                if byte < counted.0 {
                    counted = (0, 0);
                }
                counted = (byte, counted.1 + source[counted.0..byte].chars().count());
                counted.1
            })
            .collect();
        // While the button is down no table changes between source and drawn: a selection being
        // dragged across it would otherwise move the text under the pointer.
        let held = ui.input(|input| input.pointer.primary_down());
        self.views
            .iter_mut()
            .enumerate()
            .filter_map(|(ordinal, view)| {
                let touched = active_line.is_some_and(|line| {
                    line.start < view.model.range.end && line.end >= view.model.range.start
                });
                let inside = caret.filter(|byte| view.model.range.contains(byte));
                // A caret entering the table edits its cell in place, as in Obsidian;
                // only a selection that reaches into the table shows the Markdown source.
                let rendered = view
                    .rendered
                    .filter(|_| held)
                    .unwrap_or(!touched || inside.is_some());
                view.rendered = Some(rendered);
                if !rendered {
                    return None;
                }
                if touched && let Some(byte) = inside {
                    // Right before a table that opens the note the caret is not in it yet: there
                    // is no line above to stand on. Elsewhere that position is how the arrows
                    // enter the table from the line above.
                    let before = byte == view.model.range.start
                        && (byte == 0
                            || rustidian::metadata::frontmatter(source)
                                .ok()
                                .flatten()
                                .is_some_and(|properties| properties.range.end == byte));
                    if !before {
                        let (row, column) = view.model.cell_at(byte);
                        self.focus.get_or_insert((ordinal, row, column));
                    }
                }
                let start = starts[ordinal];
                if hidden.iter().any(|range| range.contains(&start)) {
                    return None;
                }
                let mut widths = vec![80.0_f32; view.model.alignments.len()];
                for (row, cells) in view.cells.iter().enumerate() {
                    for (column, cell) in cells.iter().enumerate() {
                        widths[column] = widths[column].max(
                            (cell
                                .presentation
                                .layout(ui, row == 0, f32::INFINITY)
                                .size()
                                .x
                                + 17.0)
                                .min(320.0),
                        );
                    }
                }
                let widths = crate::table_layout::widths(
                    ui.ctx(),
                    from,
                    ordinal,
                    &widths,
                    (ui.available_width() - EDGE_SIZE).max(1.0),
                );
                let heights = view
                    .cells
                    .iter()
                    .enumerate()
                    .map(|(row, cells)| {
                        cells
                            .iter()
                            .enumerate()
                            .map(|(column, cell)| {
                                cell.presentation
                                    .layout(ui, row == 0, widths[column] - 17.0)
                                    .size()
                                    .y
                                    + 9.0
                            })
                            .fold(32.4_f32, f32::max)
                    })
                    .collect();
                Some(Placement {
                    ordinal,
                    bytes: view.model.range.clone(),
                    characters: start..start + source[view.model.range.clone()].chars().count(),
                    widths,
                    heights,
                    available: (ui.available_width() - EDGE_SIZE).max(1.0),
                })
            })
            .collect()
    }

    pub fn begin(&mut self, ui: &egui::Ui, tab: &mut Tab, id: egui::Id, live: bool) {
        if self.owner != Some(id) {
            *self = Self {
                owner: Some(id),
                ..Default::default()
            };
        }
        self.tab = Some(tab.id());
        if !live {
            self.focus = None;
            self.selection = None;
            self.deferred.clear();
            self.draft = None;
            self.select_all = None;
            return;
        }
        // O foco sai da célula para o editor da nota, que passa a mostrar a tabela em Markdown.
        if let Some(range) = &self.select_all {
            ui.memory_mut(|memory| memory.request_focus(id));
            if ui.memory(|memory| memory.owns_ime_events(id)) {
                let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
                state.cursor.set_char_range(Some(CCursorRange::two(
                    CCursor::new(range.start),
                    CCursor::new(range.end),
                )));
                state.store(ui.ctx(), id);
                self.select_all = None;
            }
            ui.ctx().request_repaint();
        }
        if let Some(key) = self.focus {
            ui.memory_mut(|memory| memory.request_focus(cell_id(id, key)));
        }
        if !self.deferred.is_empty() {
            ui.input_mut(|input| {
                self.deferred.append(&mut input.events);
                input.events = std::mem::take(&mut self.deferred);
            });
        }
        let focused_cell = self.focus.or_else(|| self.focused_cell(ui.ctx(), id));
        let focused = focused_cell.is_some();
        if !focused
            || !ui.is_enabled()
            || !ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
        {
            return;
        }
        feed_history(ui.ctx(), id, &tab.document.text);
        let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        while crate::table_layout::history(
            ui.ctx(),
            &tab.document.path,
            &tab.document.text,
            &mut state,
            true,
        ) {}
        state.clone().store(ui.ctx(), id);
        let request = ui.input_mut(|input| {
            let mut mutation = false;
            for (index, event) in input.events.iter().enumerate() {
                match event {
                    egui::Event::Text(_)
                    | egui::Event::Paste(_)
                    | egui::Event::Cut
                    | egui::Event::Ime(egui::ImeEvent::Commit(_)) => mutation = true,
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        let redo = *key == Key::Y
                            && modifiers.matches_logically(egui::Modifiers::COMMAND)
                            || *key == Key::Z
                                && modifiers.matches_logically(
                                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                                );
                        let undo =
                            *key == Key::Z && modifiers.matches_logically(egui::Modifiers::COMMAND);
                        if undo || redo {
                            if mutation {
                                defer_from(&mut input.events, &mut self.deferred, index);
                                return None;
                            }
                            input.events.remove(index);
                            defer_from(&mut input.events, &mut self.deferred, index);
                            return Some(redo);
                        }
                        if matches!(key, Key::Backspace | Key::Delete | Key::Enter | Key::Tab) {
                            mutation = true;
                        }
                    }
                    _ => {}
                }
            }
            None
        });
        if !self.deferred.is_empty() {
            ui.ctx().request_repaint();
        }
        let Some(redo) = request else {
            return;
        };
        let cursor = state.cursor.char_range().unwrap_or_default();
        let mut history = state.undoer();
        let mut current = (cursor, tab.document.text.clone());
        let restored = loop {
            let next = if redo {
                history.redo(&current)
            } else {
                history.undo(&current)
            }
            .cloned();
            match next {
                Some(next) if next.1 == tab.document.text => current = next,
                next => break next,
            }
        };
        if let Some((cursor, text)) = restored {
            self.draft = None;
            tab.document.text = text;
            state.cursor.set_char_range(Some(cursor));
            if let Some((table, row, column)) = focused_cell {
                let models = rustidian::editor::Markdown::parse(&tab.document.text).tables;
                if let Some(model) = models.get(table) {
                    if row >= model.rows.len() || column >= model.alignments.len() {
                        let destination = (
                            table,
                            row.min(model.rows.len() - 1),
                            column.min(model.alignments.len() - 1),
                        );
                        self.focus = Some(destination);
                        ui.memory_mut(|memory| memory.request_focus(cell_id(id, destination)));
                    }
                } else {
                    self.focus = None;
                    ui.memory_mut(|memory| memory.request_focus(id));
                }
            }
            tab.edited();
            ui.ctx().request_repaint();
        }
        state.set_undoer(history);
        state.store(ui.ctx(), id);
    }

    pub fn has_focus(&self, ctx: &egui::Context, id: egui::Id) -> bool {
        self.focused_cell(ctx, id).is_some()
    }

    fn focused_cell(&self, ctx: &egui::Context, id: egui::Id) -> Option<CellKey> {
        self.views.iter().enumerate().find_map(|(table, view)| {
            view.cells.iter().enumerate().find_map(|(row, cells)| {
                (0..cells.len()).find_map(|column| {
                    let key = (table, row, column);
                    ctx.memory(|memory| memory.has_focus(cell_id(id, key)))
                        .then_some(key)
                })
            })
        })
    }

    pub fn take_exit(&mut self) -> Option<usize> {
        self.exit.take()
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        tab: &mut Tab,
        id: egui::Id,
        placements: &[Placement],
        origins: &[egui::Pos2],
    ) -> Option<String> {
        let mut follow = None;
        let mut edit = None;
        let mut insertion = None;
        let mut separate_edit = false;
        let mut navigation = None;
        let mut menu_focus = None;
        let mut exit = None;
        let pending_focus = self.focus.take();
        let previous = self.focused_cell(ui.ctx(), id).or(pending_focus);
        if previous.is_some() {
            self.selection_keys(ui, tab);
        }
        let mut clear_selection = false;
        let mut select_table = None;
        let mut table_areas = Vec::new();
        for (placement, origin) in placements.iter().zip(origins) {
            let table = placement.ordinal;
            let view = &mut self.views[table];
            let rect = egui::Rect::from_min_size(
                *origin,
                egui::vec2(
                    placement.widths.iter().sum::<f32>() + 1.0,
                    placement.height() - EDGE_SIZE,
                ),
            );
            let available = egui::Rect::from_min_size(
                *origin,
                egui::vec2(ui.available_width(), placement.height() + 2.0),
            );
            ui.expand_to_include_rect(available);
            ui.scope_builder(egui::UiBuilder::new().max_rect(available), |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt(id.with(("edit-table-scroll", table)))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let (allocation, _) = ui.allocate_exact_size(
                            rect.size() + egui::Vec2::splat(EDGE_SIZE),
                            egui::Sense::hover(),
                        );
                        let outer = egui::Rect::from_min_size(allocation.min, rect.size());
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("edit-table:{table}"),
                            outer.intersect(ui.clip_rect()),
                        );
                        let border = ui.visuals().widgets.noninteractive.bg_stroke;
                        ui.painter().rect_filled(outer, 0, ui.visuals().window_fill);
                        let row_count = view.cells.len();
                        let mut y = outer.top() + 0.5;
                        for (row, cells) in view.cells.iter_mut().enumerate() {
                            let mut x = outer.left() + 0.5;
                            for (column, cell) in cells.iter_mut().enumerate() {
                                let key = (table, row, column);
                                let field_id = cell_id(id, key);
                                let cell_rect = egui::Rect::from_min_size(
                                    egui::pos2(x, y),
                                    egui::vec2(placement.widths[column], placement.heights[row]),
                                );
                                x += placement.widths[column];
                                if !cell_rect.intersects(ui.clip_rect())
                                    && pending_focus != Some(key)
                                {
                                    continue;
                                }
                                ui.painter().rect_stroke(
                                    cell_rect,
                                    0,
                                    border,
                                    egui::StrokeKind::Middle,
                                );
                                let inner = cell_rect.shrink2(egui::vec2(8.0, 4.0));
                                if pending_focus == Some(key) {
                                    ui.memory_mut(|m| m.request_focus(field_id));
                                    let mut state =
                                        TextEditState::load(ui.ctx(), field_id).unwrap_or_default();
                                    let length = cell.text.chars().count();
                                    let (start, end) = match self
                                        .reselect
                                        .take()
                                        .filter(|(reselect, _)| *reselect == key)
                                    {
                                        Some((_, range)) => {
                                            (range.start.min(length), range.end.min(length))
                                        }
                                        None => (0, length),
                                    };
                                    state.cursor.set_char_range(Some(CCursorRange::two(
                                        CCursor::new(start),
                                        CCursor::new(end),
                                    )));
                                    state.store(ui.ctx(), field_id);
                                    ui.scroll_to_rect(cell_rect, None);
                                }
                                let focused = ui.memory(|m| m.has_focus(field_id));
                                if focused
                                    && ui.input_mut(|input| {
                                        input.consume_key(egui::Modifiers::NONE, Key::Escape)
                                    })
                                {
                                    exit = Some(placement.characters.end);
                                }
                                let action = if focused {
                                    ui.input_mut(|input| {
                                        take_action(&mut input.events, &mut self.deferred)
                                    })
                                } else {
                                    None
                                };
                                let action = if action.is_none()
                                    && focused
                                    && ui.input(|input| {
                                        input.events.iter().any(|event| {
                                            matches!(
                                                event,
                                                egui::Event::Key {
                                                    key: Key::ArrowUp | Key::ArrowDown,
                                                    pressed: true,
                                                    ..
                                                }
                                            )
                                        })
                                    }) {
                                    let length = cell.text.chars().count();
                                    let cursor = TextEditState::load(ui.ctx(), field_id)
                                        .and_then(|state| state.cursor.char_range())
                                        .unwrap_or_else(|| CCursorRange::one(CCursor::new(length)));
                                    let galley = ui.fonts_mut(|fonts| {
                                        fonts.layout_no_wrap(
                                            cell.text.clone(),
                                            egui::FontId::new(
                                                crate::theme::document_size(ui, 18.0),
                                                crate::theme::fonts::text("regular"),
                                            ),
                                            ui.visuals().text_color(),
                                        )
                                    });
                                    let (can_up, can_down) = vertical_room(&galley, cursor);
                                    let taken = ui.input_mut(|input| {
                                        take_vertical(
                                            &mut input.events,
                                            &mut self.deferred,
                                            can_up,
                                            can_down,
                                        )
                                    });
                                    if !self.deferred.is_empty() {
                                        ui.ctx().request_repaint();
                                    }
                                    taken
                                } else {
                                    action
                                };
                                // A range copied from a spreadsheet fills cells from this one on,
                                // instead of landing as text inside it.
                                if focused
                                    && let Some(cells) =
                                        ui.input_mut(|input| take_cell_paste(&mut input.events))
                                {
                                    insertion = Some((table, Action::Fill { row, column, cells }));
                                    menu_focus = Some((table, row, column));
                                }
                                let nav = match action {
                                    Some(TableAction::Previous) => Some(-1),
                                    Some(TableAction::Next) => Some(1),
                                    Some(TableAction::Down) => Some(2),
                                    Some(TableAction::LineUp) => Some(-2),
                                    Some(TableAction::LineDown) => Some(3),
                                    _ => None,
                                };
                                let discrete = focused
                                    && ui.input(|input| {
                                        input.events.iter().any(|event| {
                                            matches!(
                                                event,
                                                egui::Event::Paste(_) | egui::Event::Cut
                                            )
                                        })
                                    });
                                let replacing = focused
                                    && TextEditState::load(ui.ctx(), field_id)
                                        .and_then(|state| state.cursor.char_range())
                                        .is_some_and(|cursor| !cursor.is_empty())
                                    && ui.input(|input| {
                                        input
                                            .events
                                            .iter()
                                            .any(|event| matches!(event, egui::Event::Text(_)))
                                    });
                                // A line break is a step of its own in the undo history.
                                let breaking = action == Some(TableAction::Break);
                                if discrete || replacing || breaking {
                                    checkpoint(ui.ctx(), id, &tab.document.text);
                                }
                                let rendered =
                                    cell.presentation.layout(ui, row == 0, inner.width());
                                let mut layouter =
                                    |ui: &egui::Ui, buffer: &dyn egui::TextBuffer, _width: f32| {
                                        if focused {
                                            ui.fonts_mut(|fonts| {
                                                fonts.layout_no_wrap(
                                                    buffer.as_str().into(),
                                                    egui::FontId::new(
                                                        crate::theme::document_size(ui, 18.0),
                                                        crate::theme::fonts::text("regular"),
                                                    ),
                                                    ui.visuals().text_color(),
                                                )
                                            })
                                        } else {
                                            rendered.clone()
                                        }
                                    };
                                let alignment = match view.model.alignments[column] {
                                    pulldown_cmark::Alignment::Center => egui::Align2::CENTER_TOP,
                                    pulldown_cmark::Alignment::Right => egui::Align2::RIGHT_TOP,
                                    _ => egui::Align2::LEFT_TOP,
                                };
                                // The right button must not drop the selection of the cell that
                                // has focus (egui collapses it on any press): remember it here,
                                // and put it back below when the press landed inside it.
                                let kept = (focused
                                    && ui.input(|input| {
                                        input.pointer.button_pressed(egui::PointerButton::Secondary)
                                    }))
                                .then(|| text_selection(ui.ctx(), field_id))
                                .flatten();
                                let response = ui.put(
                                    inner,
                                    TextEdit::singleline(&mut cell.text)
                                        .id(field_id)
                                        .auto_pair(true)
                                        .font(egui::FontId::new(
                                            crate::theme::document_size(ui, 18.0),
                                            crate::theme::fonts::text("regular"),
                                        ))
                                        .frame(egui::Frame::NONE)
                                        .margin(0)
                                        .desired_width(inner.width())
                                        .align(alignment)
                                        .event_filter(egui::EventFilter {
                                            horizontal_arrows: true,
                                            vertical_arrows: true,
                                            tab: true,
                                            escape: true,
                                        })
                                        .layouter(&mut layouter),
                                );
                                if let Some(kept) = kept
                                    && response.contains_pointer()
                                {
                                    let mut state =
                                        TextEditState::load(ui.ctx(), field_id).unwrap_or_default();
                                    let at = state
                                        .cursor
                                        .char_range()
                                        .map_or(usize::MAX, |range| range.primary.index.0);
                                    // A press outside the selection moves the caret, as always.
                                    let sorted = kept.as_sorted_char_range();
                                    if (sorted.start.0..=sorted.end.0).contains(&at) {
                                        state.cursor.set_char_range(Some(kept));
                                        state.store(ui.ctx(), field_id);
                                    }
                                }
                                if !focused {
                                    let mut math_ui =
                                        ui.new_child(egui::UiBuilder::new().max_rect(inner));
                                    math_ui.set_clip_rect(inner.intersect(ui.clip_rect()));
                                    cell.presentation.paint(
                                        &math_ui,
                                        &rendered,
                                        alignment
                                            .align_size_within_rect(rendered.size(), inner)
                                            .min,
                                    );
                                }
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    format!("edit-table-cell:{table}:{row}:{column}"),
                                    cell_rect.intersect(ui.clip_rect()),
                                );
                                if focused {
                                    ui.painter().rect_stroke(
                                        cell_rect,
                                        0,
                                        egui::Stroke::new(1.0, crate::theme::accent(ui)),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                if response.changed() {
                                    separate_edit = discrete;
                                    edit = Some((
                                        table,
                                        Action::Cell {
                                            row,
                                            column,
                                            text: cell.text.clone(),
                                        },
                                    ));
                                }
                                if breaking {
                                    // The events typed before the key already reached the text:
                                    // the break goes where the caret is now, over any selection.
                                    let mut state =
                                        TextEditState::load(ui.ctx(), field_id).unwrap_or_default();
                                    let length = cell.text.chars().count();
                                    let (start, end) = state.cursor.char_range().map_or(
                                        (length, length),
                                        |range| {
                                            let (a, b) =
                                                (range.primary.index.0, range.secondary.index.0);
                                            (a.min(b).min(length), a.max(b).min(length))
                                        },
                                    );
                                    let byte = |index: usize| {
                                        cell.text
                                            .char_indices()
                                            .nth(index)
                                            .map_or(cell.text.len(), |(byte, _)| byte)
                                    };
                                    let range = byte(start)..byte(end);
                                    cell.text.replace_range(range, "\n");
                                    state.cursor.set_char_range(Some(CCursorRange::one(
                                        CCursor::new(start + 1),
                                    )));
                                    state.store(ui.ctx(), field_id);
                                    separate_edit = true;
                                    edit = Some((
                                        table,
                                        Action::Cell {
                                            row,
                                            column,
                                            text: cell.text.clone(),
                                        },
                                    ));
                                }
                                if action == Some(TableAction::Follow)
                                    || response.clicked()
                                        && ui.input(|input| input.modifiers.command)
                                {
                                    let caret = TextEditState::load(ui.ctx(), field_id)
                                        .and_then(|state| state.cursor.char_range())
                                        .map_or(0, |range| range.primary.index.0);
                                    follow = rustidian::editor::link_at(&cell.text, caret);
                                }
                                if let Some(direction) = nav {
                                    navigation = Some((key, direction));
                                }
                                let (shift, pressed, moved_from) = ui.input(|input| {
                                    let pointer = &input.pointer;
                                    (
                                        input.modifiers.shift,
                                        pointer.primary_pressed(),
                                        // Set when the press and a move came in the same frame.
                                        pointer
                                            .press_origin()
                                            .filter(|at| Some(*at) != pointer.interact_pos()),
                                    )
                                });
                                // The range starts in the cell the button went down on, which
                                // after a fast drag is no longer the one under the pointer.
                                let pressed_here = moved_from.map_or_else(
                                    || response.contains_pointer(),
                                    |at| {
                                        let at = ui
                                            .ctx()
                                            .layer_transform_from_global(response.layer_id)
                                            .map_or(at, |from_global| from_global * at);
                                        response.interact_rect.contains(at)
                                    },
                                );
                                if pressed && pressed_here {
                                    let anchor = self
                                        .selection
                                        .filter(|selection| selection.table == table)
                                        .map(|selection| selection.anchor)
                                        .or(previous
                                            .filter(|cell| cell.0 == table)
                                            .map(|cell| (cell.1, cell.2)));
                                    match anchor.filter(|_| shift) {
                                        Some(anchor) => {
                                            self.selection = Some(Selection {
                                                table,
                                                anchor,
                                                head: (row, column),
                                            })
                                        }
                                        None => {
                                            self.selection = None;
                                            self.drag = Some(key);
                                        }
                                    }
                                }
                                let selected = self.selection.filter(|selection| {
                                    let (rows, columns) =
                                        selection.ranges(row_count, view.model.alignments.len());
                                    selection.table == table
                                        && rows.contains(&row)
                                        && columns.contains(&column)
                                });
                                // The menu works on the selection the cell had when it opened
                                // (frozen): items that appear and vanish during the click would
                                // move what is under the mouse. A block of cells keeps the old menu.
                                if response.secondary_clicked() {
                                    self.frozen = (focused && selected.is_none())
                                        .then(|| text_selection(ui.ctx(), field_id))
                                        .flatten()
                                        .map(|range| {
                                            let range = range.as_sorted_char_range();
                                            (key, range.start.0..range.end.0)
                                        });
                                }
                                let frozen = self
                                    .frozen
                                    .clone()
                                    .filter(|(frozen, _)| *frozen == key && selected.is_none())
                                    .map(|(_, range)| range);
                                response.context_menu(|ui| {
                                    crate::theme::menu_style(ui);
                                    if let Some(range) = frozen {
                                        // The note menu's formatting and the highlight colours,
                                        // applied to the selected part of the cell only.
                                        let mut formatted: Option<(String, Range<usize>)> = None;
                                        for (label, _, opening, closing) in
                                            crate::editor_ui::FORMATS
                                        {
                                            let response = ui.button(rustidian::i18n::t(label));
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("table-format:{label}"),
                                                response.rect,
                                            );
                                            if response.clicked() {
                                                let mut text = cell.text.clone();
                                                let next = rustidian::editor::wrap(
                                                    &mut text,
                                                    range.clone(),
                                                    opening,
                                                    closing,
                                                );
                                                formatted = Some((text, next));
                                            }
                                        }
                                        ui.horizontal(|ui| {
                                            for color in rustidian::highlight::NativeColor::ALL {
                                                if crate::format_bar_ui::swatch_button(ui, color)
                                                    .clicked()
                                                {
                                                    let mut text = cell.text.clone();
                                                    let next = rustidian::highlight::toggle_native(
                                                        &mut text,
                                                        range.clone(),
                                                        color,
                                                    );
                                                    formatted = Some((text, next));
                                                }
                                            }
                                        });
                                        ui.separator();
                                        if let Some((text, next)) = formatted {
                                            // The change is a step of its own: a point before it
                                            // (here) and one after (`separate_edit`), so one
                                            // Ctrl+Z undoes all of it and typing does not merge.
                                            checkpoint(ui.ctx(), id, &tab.document.text);
                                            cell.text = text.clone();
                                            self.reselect = Some((key, next));
                                            separate_edit = true;
                                            edit =
                                                Some((table, Action::Cell { row, column, text }));
                                            menu_focus = Some(key);
                                            ui.close();
                                        }
                                    }
                                    let columns = view.model.alignments.len();
                                    let count = view.model.rows.len();
                                    if let Some(selection) = selected {
                                        let (rows, chosen) = selection.ranges(count, columns);
                                        if ui.button("Copiar seleção").clicked() {
                                            ui.ctx().copy_text(view.model.copy(
                                                &tab.document.text,
                                                rows.clone(),
                                                chosen.clone(),
                                            ));
                                            ui.close();
                                        }
                                        if ui.button("Limpar seleção").clicked() {
                                            edit = Some((
                                                table,
                                                Action::Clear {
                                                    rows,
                                                    columns: chosen,
                                                },
                                            ));
                                            menu_focus = Some(key);
                                            ui.close();
                                        }
                                        ui.separator();
                                    }
                                    if select_whole_button(ui) {
                                        select_table = Some(table);
                                        ui.close();
                                    }
                                    ui.separator();
                                    let mut action =
                                        |ui: &mut egui::Ui,
                                         label: &str,
                                         enabled: bool,
                                         value: Action| {
                                            let response = ui.add_enabled(
                                                enabled,
                                                egui::Button::new(rustidian::i18n::t(label)),
                                            );
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("table-action:{label}"),
                                                response.rect,
                                            );
                                            if response.clicked() {
                                                edit = Some((table, value));
                                                menu_focus = Some(key);
                                                ui.close();
                                            }
                                        };
                                    action(ui, "Insert row above", row > 0, Action::InsertRow(row));
                                    action(
                                        ui,
                                        "Insert row below",
                                        true,
                                        Action::InsertRow(row + 1),
                                    );
                                    action(ui, "Delete row", row > 0, Action::RemoveRow(row));
                                    action(
                                        ui,
                                        "Move row up",
                                        row > 1,
                                        Action::MoveRow {
                                            from: row,
                                            to: row.saturating_sub(1),
                                        },
                                    );
                                    action(
                                        ui,
                                        "Move row down",
                                        row > 0 && row + 1 < count,
                                        Action::MoveRow {
                                            from: row,
                                            to: row + 1,
                                        },
                                    );
                                    ui.separator();
                                    action(
                                        ui,
                                        "Insert column left",
                                        true,
                                        Action::InsertColumn(column),
                                    );
                                    action(
                                        ui,
                                        "Insert column right",
                                        true,
                                        Action::InsertColumn(column + 1),
                                    );
                                    action(
                                        ui,
                                        "Delete column",
                                        columns > 1,
                                        Action::RemoveColumn(column),
                                    );
                                    action(
                                        ui,
                                        "Move column left",
                                        column > 0,
                                        Action::MoveColumn {
                                            from: column,
                                            to: column.saturating_sub(1),
                                        },
                                    );
                                    action(
                                        ui,
                                        "Move column right",
                                        column + 1 < columns,
                                        Action::MoveColumn {
                                            from: column,
                                            to: column + 1,
                                        },
                                    );
                                    ui.separator();
                                    action(
                                        ui,
                                        "Align left",
                                        true,
                                        Action::Align {
                                            column,
                                            alignment: pulldown_cmark::Alignment::Left,
                                        },
                                    );
                                    action(
                                        ui,
                                        "Align center",
                                        true,
                                        Action::Align {
                                            column,
                                            alignment: pulldown_cmark::Alignment::Center,
                                        },
                                    );
                                    action(
                                        ui,
                                        "Align right",
                                        true,
                                        Action::Align {
                                            column,
                                            alignment: pulldown_cmark::Alignment::Right,
                                        },
                                    );
                                    action(
                                        ui,
                                        "Sort ascending",
                                        true,
                                        Action::Sort {
                                            column,
                                            descending: false,
                                        },
                                    );
                                    action(
                                        ui,
                                        "Sort descending",
                                        true,
                                        Action::Sort {
                                            column,
                                            descending: true,
                                        },
                                    );
                                });
                            }
                            y += placement.heights[row];
                        }
                        let (rows, columns) = (view.cells.len(), view.model.alignments.len());
                        table_areas.push(outer.expand(8.0).intersect(ui.clip_rect()));
                        if let Some(origin) = self.drag.filter(|cell| cell.0 == table) {
                            let (down, pointer) = ui.input(|input| {
                                (input.pointer.primary_down(), input.pointer.interact_pos())
                            });
                            if !down {
                                self.drag = None;
                            } else if let Some(pointer) = pointer {
                                let head = cell_under(
                                    outer,
                                    &placement.widths,
                                    &placement.heights,
                                    pointer,
                                );
                                if head != (origin.1, origin.2) || self.selection.is_some() {
                                    self.selection = Some(Selection {
                                        table,
                                        anchor: (origin.1, origin.2),
                                        head,
                                    });
                                    ui.ctx().request_repaint();
                                }
                            }
                        }
                        let chosen = self.selection.filter(|selection| selection.table == table);
                        let ranges = chosen.map(|selection| selection.ranges(rows, columns));
                        if let Some((selected_rows, selected_columns)) = ranges.clone()
                            && !selected_rows.is_empty()
                            && !selected_columns.is_empty()
                        {
                            let left = outer.left()
                                + 0.5
                                + placement.widths[..selected_columns.start]
                                    .iter()
                                    .sum::<f32>();
                            let top = outer.top()
                                + 0.5
                                + placement.heights[..selected_rows.start].iter().sum::<f32>();
                            let area = egui::Rect::from_min_size(
                                egui::pos2(left, top),
                                egui::vec2(
                                    placement.widths[selected_columns].iter().sum(),
                                    placement.heights[selected_rows].iter().sum(),
                                ),
                            );
                            let accent = crate::theme::accent(ui);
                            ui.painter()
                                .rect_filled(area, 0, accent.gamma_multiply(0.15));
                            ui.painter().rect_stroke(
                                area,
                                0,
                                egui::Stroke::new(2.0, accent),
                                egui::StrokeKind::Inside,
                            );
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("edit-table-selection:{table}"),
                                area.intersect(ui.clip_rect()),
                            );
                        }
                        let hovered = ui
                            .input(|input| input.pointer.hover_pos())
                            .filter(|pointer| outer.expand(6.0).contains(*pointer))
                            .map(|pointer| {
                                cell_under(outer, &placement.widths, &placement.heights, pointer)
                            });
                        let mut picked: Option<(bool, usize, bool, egui::Response)> = None;
                        let mut edge = outer.left();
                        for column in 0..columns {
                            let width = placement.widths[column];
                            let rect = egui::Rect::from_center_size(
                                egui::pos2(edge + width / 2.0, outer.top() + 4.0),
                                egui::vec2(28.0, 7.0),
                            );
                            edge += width;
                            let whole = ranges
                                .as_ref()
                                .is_some_and(|(r, c)| r.len() == rows && c.contains(&column));
                            if let Some(response) = grip(
                                ui,
                                id.with(("table-column-grip", table, column)),
                                rect,
                                hovered.is_some_and(|cell| cell.1 == column),
                                whole,
                                format!("edit-table-column-grip:{table}:{column}"),
                            ) {
                                let response = response.on_hover_text("Selecionar coluna");
                                if response.clicked() || response.secondary_clicked() && !whole {
                                    picked = Some((true, column, true, response));
                                } else if response.context_menu_opened()
                                    || response.secondary_clicked()
                                {
                                    picked = picked.or(Some((true, column, false, response)));
                                }
                            }
                        }
                        let mut edge = outer.top();
                        for row in 0..rows {
                            let height = placement.heights[row];
                            let rect = egui::Rect::from_center_size(
                                egui::pos2(outer.left() + 4.0, edge + height / 2.0),
                                egui::vec2(7.0, 22.0),
                            );
                            edge += height;
                            let whole = ranges
                                .as_ref()
                                .is_some_and(|(r, c)| c.len() == columns && r.contains(&row));
                            if let Some(response) = grip(
                                ui,
                                id.with(("table-row-grip", table, row)),
                                rect,
                                hovered.is_some_and(|cell| cell.0 == row),
                                whole,
                                format!("edit-table-row-grip:{table}:{row}"),
                            ) {
                                let response = response.on_hover_text("Selecionar linha");
                                if response.clicked() || response.secondary_clicked() && !whole {
                                    picked = Some((false, row, true, response));
                                } else if response.context_menu_opened()
                                    || response.secondary_clicked()
                                {
                                    picked = picked.or(Some((false, row, false, response)));
                                }
                            }
                        }
                        if let Some((column_grip, line, select, response)) = picked {
                            if select {
                                let shift = ui.input(|input| input.modifiers.shift);
                                let anchor = chosen
                                    .filter(|_| shift)
                                    .map(|selection| selection.anchor)
                                    .unwrap_or(if column_grip { (0, line) } else { (line, 0) });
                                self.selection = Some(Selection {
                                    table,
                                    anchor: if column_grip {
                                        (0, anchor.1)
                                    } else {
                                        (anchor.0, 0)
                                    },
                                    head: if column_grip {
                                        (rows - 1, line)
                                    } else {
                                        (line, columns - 1)
                                    },
                                });
                                self.drag = None;
                                menu_focus = Some(if column_grip {
                                    (table, 0, line)
                                } else {
                                    (table, line, 0)
                                });
                            }
                            let current =
                                self.selection.filter(|selection| selection.table == table);
                            response.context_menu(|ui| {
                                crate::theme::menu_style(ui);
                                let Some(selection) = current else {
                                    return;
                                };
                                let (chosen_rows, chosen_columns) = selection.ranges(rows, columns);
                                let mut pick =
                                    |ui: &mut egui::Ui,
                                     label: &str,
                                     enabled: bool,
                                     value: Option<Action>| {
                                        let response = ui.add_enabled(
                                            enabled,
                                            egui::Button::new(rustidian::i18n::t(label)),
                                        );
                                        crate::ui_probe::record(
                                            ui.ctx(),
                                            format!("table-action:{label}"),
                                            response.rect,
                                        );
                                        if response.clicked() {
                                            match value {
                                                Some(value) => {
                                                    let keep =
                                                        matches!(value, Action::Clear { .. });
                                                    edit = Some((table, value));
                                                    clear_selection |= !keep;
                                                }
                                                None => ui.ctx().copy_text(view.model.copy(
                                                    &tab.document.text,
                                                    chosen_rows.clone(),
                                                    chosen_columns.clone(),
                                                )),
                                            }
                                            menu_focus = Some((
                                                table,
                                                chosen_rows.start,
                                                chosen_columns.start,
                                            ));
                                            ui.close();
                                        }
                                    };
                                pick(ui, "Copy", true, None);
                                pick(
                                    ui,
                                    "Clear contents",
                                    true,
                                    Some(Action::Clear {
                                        rows: chosen_rows.clone(),
                                        columns: chosen_columns.clone(),
                                    }),
                                );
                                ui.separator();
                                if column_grip {
                                    pick(
                                        ui,
                                        "Insert column left",
                                        true,
                                        Some(Action::InsertColumn(chosen_columns.start)),
                                    );
                                    pick(
                                        ui,
                                        "Insert column right",
                                        true,
                                        Some(Action::InsertColumn(chosen_columns.end)),
                                    );
                                    pick(
                                        ui,
                                        if chosen_columns.len() > 1 {
                                            "Delete columns"
                                        } else {
                                            "Delete column"
                                        },
                                        chosen_columns.len() < columns,
                                        Some(Action::RemoveColumns(chosen_columns.clone())),
                                    );
                                    ui.separator();
                                    for (label, alignment) in [
                                        ("Align left", pulldown_cmark::Alignment::Left),
                                        ("Align center", pulldown_cmark::Alignment::Center),
                                        ("Align right", pulldown_cmark::Alignment::Right),
                                    ] {
                                        pick(
                                            ui,
                                            label,
                                            chosen_columns.len() == 1,
                                            Some(Action::Align {
                                                column: chosen_columns.start,
                                                alignment,
                                            }),
                                        );
                                    }
                                    pick(
                                        ui,
                                        "Sort ascending",
                                        chosen_columns.len() == 1,
                                        Some(Action::Sort {
                                            column: chosen_columns.start,
                                            descending: false,
                                        }),
                                    );
                                    pick(
                                        ui,
                                        "Sort descending",
                                        chosen_columns.len() == 1,
                                        Some(Action::Sort {
                                            column: chosen_columns.start,
                                            descending: true,
                                        }),
                                    );
                                } else {
                                    pick(
                                        ui,
                                        "Insert row above",
                                        chosen_rows.start > 0,
                                        Some(Action::InsertRow(chosen_rows.start)),
                                    );
                                    pick(
                                        ui,
                                        "Insert row below",
                                        true,
                                        Some(Action::InsertRow(chosen_rows.end)),
                                    );
                                    pick(
                                        ui,
                                        if chosen_rows.len() > 1 {
                                            "Delete rows"
                                        } else {
                                            "Delete row"
                                        },
                                        chosen_rows.start > 0,
                                        Some(Action::RemoveRows(chosen_rows.clone())),
                                    );
                                }
                                ui.separator();
                                if select_whole_button(ui) {
                                    select_table = Some(table);
                                    ui.close();
                                }
                            });
                        }
                        crate::table_layout::handles(
                            ui,
                            &tab.document.path,
                            table,
                            outer,
                            &placement.widths,
                            placement.available,
                        );
                        for column in [false, true] {
                            let edge = if column {
                                egui::Rect::from_min_size(
                                    outer.right_top(),
                                    egui::vec2(EDGE_SIZE, outer.height()),
                                )
                            } else {
                                egui::Rect::from_min_size(
                                    outer.left_bottom(),
                                    egui::vec2(outer.width(), EDGE_SIZE),
                                )
                            };
                            let edge_id = id.with(("table-add", table, column));
                            if edge_button(ui, edge_id, table, edge, column) {
                                let rows = view.model.rows.len();
                                let columns = view.model.alignments.len();
                                insertion = Some((
                                    table,
                                    if column {
                                        Action::InsertColumn(columns)
                                    } else {
                                        Action::InsertRow(rows)
                                    },
                                ));
                                menu_focus = Some(if column {
                                    (table, 0, columns)
                                } else {
                                    (table, rows, 0)
                                });
                            }
                        }
                    });
            });
        }
        // A press outside every table ends the range; handles and menus keep it.
        let outside = ui.input(|input| {
            input.pointer.any_pressed()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|pointer| !table_areas.iter().any(|area| area.contains(pointer)))
        });
        if clear_selection || outside && !egui::Popup::is_any_open(ui.ctx()) {
            self.selection = None;
        }
        if let Some((table, action)) = edit {
            self.apply(ui, tab, id, table, action);
            if separate_edit {
                checkpoint(ui.ctx(), id, &tab.document.text);
            }
        }
        if let Some((table, action)) = insertion {
            // A queued cell edit must reach the document before its structure
            // changes; refresh offsets rather than discarding that input.
            if let Some(model) = rustidian::editor::Markdown::parse(&tab.document.text)
                .tables
                .get(table)
            {
                self.views[table].model = model.clone();
                self.apply(ui, tab, id, table, action);
            }
        }
        if let Some((table, row, column)) = menu_focus
            && let Some(model) = rustidian::editor::Markdown::parse(&tab.document.text)
                .tables
                .get(table)
        {
            self.focus = Some((
                table,
                row.min(model.rows.len() - 1),
                column.min(model.alignments.len() - 1),
            ));
        }
        if let Some(table) = select_table
            && let Some(model) = rustidian::editor::Markdown::parse(&tab.document.text)
                .tables
                .get(table)
        {
            let text = &tab.document.text;
            let source = text[model.range.clone()].trim_end_matches(['\r', '\n']);
            let start = text[..model.range.start].chars().count();
            self.select_all = Some(start..start + source.chars().count());
            self.focus = None;
            self.selection = None;
            self.drag = None;
            ui.ctx().request_repaint();
        }
        if let Some(((table, row, column), direction)) = navigation {
            let columns = self.views[table].model.alignments.len();
            let rows = self.views[table].model.rows.len();
            let destination = match direction {
                -2 if row > 0 => Some((table, row - 1, column)),
                3 if row + 1 < rows => Some((table, row + 1, column)),
                -1 if column > 0 => Some((table, row, column - 1)),
                -1 if row > 0 => Some((table, row - 1, columns - 1)),
                1 if column + 1 < columns => Some((table, row, column + 1)),
                1 | 2 if row + 1 < rows => {
                    Some((table, row + 1, if direction == 2 { column } else { 0 }))
                }
                1 | 2 => {
                    // A changed cell invalidates the original offsets; parse once before the insertion.
                    let models = rustidian::editor::Markdown::parse(&tab.document.text).tables;
                    if let Some(model) = models.get(table) {
                        self.views[table].model = model.clone();
                    }
                    self.apply(ui, tab, id, table, Action::InsertRow(rows));
                    Some((table, rows, if direction == 2 { column } else { 0 }))
                }
                -2 if placements.iter().any(|placement| {
                    placement.ordinal == table && placement.characters.start == 0
                }) =>
                {
                    // A table at the very start has no line before it: the arrow does nothing and
                    // the caret stays in the cell.
                    None
                }
                3 if placements.iter().any(|placement| {
                    placement.ordinal == table
                        && placement.characters.end >= tab.document.text.chars().count()
                        && !tab.document.text.ends_with('\n')
                }) =>
                {
                    // The table ends the text without a line break: the end of the text is
                    // inside its last row, so there is nowhere to go (it would reopen the cell).
                    None
                }
                3 => {
                    // Past the last row: out of the table, never a new row (unlike Enter).
                    exit = placements
                        .iter()
                        .find(|placement| placement.ordinal == table)
                        .map(|placement| placement.characters.end);
                    None
                }
                _ => {
                    exit = Some(
                        placements
                            .iter()
                            .find(|placement| placement.ordinal == table)
                            .map_or(0, |placement| placement.characters.start.saturating_sub(1)),
                    );
                    None
                }
            };
            // Arrow keys only move the caret: not an edit, so no undo point.
            if !matches!(direction, -2 | 3) {
                checkpoint(ui.ctx(), id, &tab.document.text);
            }
            self.focus = destination;
            ui.ctx().request_repaint();
        }
        if let Some(character) = exit {
            self.exit = Some(character);
            self.focus = None;
            ui.ctx().request_repaint();
        }
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        follow
    }

    /// While a cell range is selected, copy, cut, Delete/Backspace and Escape act on the range.
    fn selection_keys(&mut self, ui: &egui::Ui, tab: &mut Tab) {
        let Some(selection) = self.selection else {
            return;
        };
        let Some(view) = self.views.get(selection.table) else {
            self.selection = None;
            return;
        };
        let (rows, columns) = selection.ranges(view.cells.len(), view.model.alignments.len());
        let (mut copy, mut clear, mut cancel) = (false, false, false);
        let mut delete_key = false;
        ui.input_mut(|input| {
            input.events.retain(|event| match event {
                egui::Event::Copy => {
                    copy = true;
                    false
                }
                egui::Event::Cut => {
                    (copy, clear) = (true, true);
                    false
                }
                egui::Event::Key {
                    key: Key::Backspace | Key::Delete,
                    pressed: true,
                    ..
                } => {
                    (clear, delete_key) = (true, true);
                    false
                }
                egui::Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                } => {
                    cancel = true;
                    false
                }
                egui::Event::Text(_) | egui::Event::Paste(_) => {
                    cancel = true;
                    true
                }
                _ => true,
            })
        });
        if copy {
            ui.ctx().copy_text(
                view.model
                    .copy(&tab.document.text, rows.clone(), columns.clone()),
            );
        }
        if clear
            && let Some(model) = rustidian::editor::Markdown::parse(&tab.document.text)
                .tables
                .get(selection.table)
        {
            self.views[selection.table].model = model.clone();
            self.draft = None;
            let id = self.owner.unwrap_or(egui::Id::NULL);
            // Delete or Backspace over whole body rows removes the rows, as Delete rows in
            // the menu does; the header row and partial ranges only lose their contents.
            let whole_rows = delete_key
                && rows.start > 0
                && columns.len() == self.views[selection.table].model.alignments.len();
            let action = if whole_rows {
                self.selection = None;
                Action::RemoveRows(rows)
            } else {
                Action::Clear { rows, columns }
            };
            self.apply(ui, tab, id, selection.table, action);
        }
        if cancel {
            self.selection = None;
        }
    }

    fn apply(&mut self, ui: &egui::Ui, tab: &mut Tab, id: egui::Id, table: usize, action: Action) {
        let structural = !matches!(action, Action::Cell { .. });
        if structural {
            checkpoint(ui.ctx(), id, &tab.document.text);
        }
        let before = tab.document.text.clone();
        let mut next_draft = None;
        let result = if let Action::Cell { row, column, text } = action {
            let key = (table, row, column);
            let tracked = self
                .draft
                .as_ref()
                .filter(|draft| draft.key == key)
                .map(|draft| &draft.cell);
            self.views[table]
                .model
                .edit_cell_lines(&mut tab.document.text, row, column, text, tracked)
                .map(|cell| {
                    next_draft = Some(Draft { key, cell });
                })
        } else {
            self.views[table]
                .model
                .apply(&mut tab.document.text, action)
        };
        match result {
            Ok(()) => {
                self.draft = next_draft;
                self.error = None;
                if before != tab.document.text {
                    tab.edited();
                    if structural {
                        checkpoint(ui.ctx(), id, &tab.document.text);
                    } else {
                        feed_history(ui.ctx(), id, &tab.document.text);
                    }
                    ui.ctx().request_repaint();
                }
            }
            Err(error) => self.error = Some(error.into()),
        }
    }
}

/// The part of a cell's text that is selected (non-empty), as the cell's editor state has it.
fn text_selection(ctx: &egui::Context, field: egui::Id) -> Option<CCursorRange> {
    TextEditState::load(ctx, field)
        .and_then(|state| state.cursor.char_range())
        .filter(|range| !range.is_empty())
}

fn feed_history(ctx: &egui::Context, id: egui::Id, text: &str) {
    let state = TextEditState::load(ctx, id).unwrap_or_default();
    state.feed_undo_state(ctx.input(|input| input.time), text);
    state.store(ctx, id);
}

pub(crate) fn checkpoint(ctx: &egui::Context, id: egui::Id, text: &str) {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    let cursor = state.cursor.char_range().unwrap_or_default();
    let mut undoer = state.undoer();
    undoer.add_undo(&(cursor, text.to_owned()));
    state.set_undoer(undoer);
    state.store(ctx, id);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn table_navigation_preserves_the_text_after_each_action_for_its_destination() {
        let mut events = vec![
            egui::Event::Text("first".into()),
            key(Key::Tab, egui::Modifiers::NONE),
            egui::Event::Text("second".into()),
            key(Key::Enter, egui::Modifiers::NONE),
            egui::Event::Text("third".into()),
            key(Key::S, egui::Modifiers::COMMAND),
        ];
        let mut deferred = Vec::new();
        assert_eq!(
            take_action(&mut events, &mut deferred),
            Some(TableAction::Next)
        );
        assert_eq!(events, vec![egui::Event::Text("first".into())]);
        assert_eq!(deferred.len(), 4);
        events = std::mem::take(&mut deferred);
        assert_eq!(
            take_action(&mut events, &mut deferred),
            Some(TableAction::Down)
        );
        assert_eq!(events, vec![egui::Event::Text("second".into())]);
        assert_eq!(
            deferred,
            vec![
                egui::Event::Text("third".into()),
                key(Key::S, egui::Modifiers::COMMAND)
            ]
        );
    }

    #[test]
    fn table_actions_use_exact_modifiers_and_never_skip_an_earlier_action() {
        for (key_value, modifiers, expected) in [
            (
                Key::Tab,
                egui::Modifiers::SHIFT,
                Some(TableAction::Previous),
            ),
            (
                Key::Enter,
                egui::Modifiers::COMMAND,
                Some(TableAction::Follow),
            ),
            (Key::Tab, egui::Modifiers::ALT, None),
            (Key::Enter, egui::Modifiers::SHIFT, Some(TableAction::Break)),
            (Key::Enter, egui::Modifiers::ALT, None),
            (
                Key::Enter,
                egui::Modifiers::SHIFT | egui::Modifiers::ALT,
                None,
            ),
            (
                Key::Enter,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                None,
            ),
        ] {
            let mut events = vec![
                key(key_value, modifiers),
                key(Key::Tab, egui::Modifiers::NONE),
            ];
            let original = events.clone();
            let mut deferred = Vec::new();
            assert_eq!(take_action(&mut events, &mut deferred), expected);
            if expected.is_none() {
                assert_eq!(events, original);
                assert!(deferred.is_empty());
            }
            if expected == Some(TableAction::Break) {
                // The key is taken; whatever came after it waits for the next frame.
                assert!(events.is_empty());
                assert_eq!(deferred, vec![key(Key::Tab, egui::Modifiers::NONE)]);
            }
            if expected == Some(TableAction::Follow) {
                assert_eq!(events, vec![key(Key::Tab, egui::Modifiers::NONE)]);
                assert!(deferred.is_empty());
            }
        }
    }
    #[test]
    fn vertical_arrows_navigate_only_when_the_direction_has_nowhere_left_to_go_in_the_cell() {
        for (up, down) in [(false, false), (true, false), (false, true), (true, true)] {
            for (key_value, expected, allowed) in [
                (Key::ArrowUp, TableAction::LineUp, up),
                (Key::ArrowDown, TableAction::LineDown, down),
            ] {
                let mut events = vec![key(key_value, egui::Modifiers::NONE)];
                let mut deferred = Vec::new();
                let action = take_vertical(&mut events, &mut deferred, up, down);
                if allowed {
                    assert_eq!(action, Some(expected), "{key_value:?} com {up}/{down}");
                    assert!(events.is_empty() && deferred.is_empty());
                } else {
                    assert_eq!(action, None, "{key_value:?} com {up}/{down}");
                    assert_eq!(events, vec![key(key_value, egui::Modifiers::NONE)]);
                }
            }
        }
    }

    #[test]
    fn vertical_arrows_ignore_modifiers_and_defer_what_came_after_them() {
        for modifiers in [
            egui::Modifiers::SHIFT,
            egui::Modifiers::ALT,
            egui::Modifiers::COMMAND,
        ] {
            let mut events = vec![key(Key::ArrowDown, modifiers)];
            let mut deferred = Vec::new();
            assert_eq!(take_vertical(&mut events, &mut deferred, true, true), None);
            assert_eq!(events.len(), 1);
        }
        let mut events = vec![
            key(Key::ArrowDown, egui::Modifiers::NONE),
            egui::Event::Text("x".into()),
        ];
        let mut deferred = Vec::new();
        assert_eq!(
            take_vertical(&mut events, &mut deferred, true, true),
            Some(TableAction::LineDown)
        );
        assert!(events.is_empty());
        assert_eq!(deferred, vec![egui::Event::Text("x".into())]);
        // Text typed before the arrow may have moved the caret: the arrow waits a frame.
        let mut events = vec![
            egui::Event::Text("x".into()),
            key(Key::ArrowDown, egui::Modifiers::NONE),
        ];
        let mut deferred = Vec::new();
        assert_eq!(take_vertical(&mut events, &mut deferred, true, true), None);
        assert_eq!(events, vec![egui::Event::Text("x".into())]);
        assert_eq!(deferred, vec![key(Key::ArrowDown, egui::Modifiers::NONE)]);
    }
}

/// B17: as tabelas refeitas aproveitam células; o resultado é o de fazer tudo de novo.
#[cfg(test)]
mod reuse_tests {
    use super::*;

    fn prepare(ctx: &egui::Context, tables: &mut Tables, source: &str) {
        let models = rustidian::editor::Markdown::parse(source).tables;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let from = std::path::Path::new("nota.md");
            let placements = tables.prepare(ui, (from, source), &models, None, None, &[]);
            assert_eq!(placements.len(), models.len());
            for placement in placements {
                let range = placement.bytes.clone();
                assert_eq!(
                    placement.characters,
                    source[..range.start].chars().count()..source[..range.end].chars().count()
                );
            }
            // Cada célula é o que seria se feita agora.
            assert_eq!(tables.views.len(), models.len());
            for (view, model) in tables.views.iter().zip(&models) {
                assert_eq!(view.cells.len(), model.rows.len());
                for (row, cells) in view.cells.iter().enumerate() {
                    assert_eq!(cells.len(), model.alignments.len());
                    for (column, cell) in cells.iter().enumerate() {
                        let markdown = model.cell_markdown(source, row, column);
                        assert_eq!(cell.text, model.cell_text(source, row, column));
                        assert_eq!(cell.markdown, markdown);
                        let fresh = crate::preview::TableCell::new(&markdown);
                        assert_eq!(
                            cell.presentation.layout(ui, row == 0, 200.0).job,
                            fresh.layout(ui, row == 0, 200.0).job,
                            "{markdown:?}"
                        );
                    }
                }
            }
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn a_shifted_or_edited_table_only_reads_the_cells_that_changed() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let table = "| ação | 🎉 |\n|---|---|\n| um<br>dois | **três** \\| x |\n| [[nota]] | um<br>dois |\n";
        let mut tables = Tables::default();
        let before = PRESENTATIONS.get();
        prepare(&ctx, &mut tables, table);
        let cells = PRESENTATIONS.get() - before;
        assert_eq!(cells, 6);

        // Dois quadros iguais não refazem nada; texto antes só desloca.
        for source in [
            table.to_owned(),
            format!("# Título é\n\n{table}"),
            format!("\u{feff}---\na: 1\n---\n🎉\n{table}\nfim"),
            table.replace('\n', "\r\n"),
        ] {
            prepare(&ctx, &mut tables, &source);
            assert_eq!(PRESENTATIONS.get(), before + cells, "{source:?}");
        }
        // Uma célula editada: só ela é lida.
        prepare(&ctx, &mut tables, &table.replace("**três**", "*quatro*"));
        assert_eq!(PRESENTATIONS.get(), before + cells + 1);
        // Linhas trocadas, coluna e tabela novas: o resultado continua igual ao refeito do zero.
        for source in [
            "| a | b |\n|:--|--:|\n| [[nota]] | um<br>dois |\n| um<br>dois | **três** \\| x |\n",
            "| a |\n|---|\n\ntexto\n\n| a | a |\n|---|---|\n| a | |\n",
            "",
            table,
        ] {
            prepare(&ctx, &mut tables, source);
        }
    }
}
