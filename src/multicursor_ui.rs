//! R17: vários cursores na tela.
//!
//! A lógica (seleções, inserir, apagar, mover, Ctrl+D, cursor acima/abaixo) está em
//! `rustidian::multicursor` e não sabe de egui. Aqui ficam só os eventos e o estado do editor:
//!
//! - **Alt+clique** acrescenta um cursor (de novo no mesmo ponto, tira). Ctrl+clique e
//!   Ctrl+Alt+clique seguem abrindo links.
//! - **Ctrl+D** e **Ctrl+Alt+↑/↓** funcionam mesmo com um cursor só e criam os outros.
//! - Com 2 ou mais cursores, os eventos de teclado do editor passam por aqui ANTES do `TextEdit`
//!   e são tirados da fila: o texto da aba é trocado inteiro, o `TextEditState` fica com o cursor
//!   principal (o do `TextEdit`) e os outros ficam em `Active::extras`, pintados por cima pelo
//!   editor. Esc, clique simples, ou uma tecla que este módulo não entende (Ctrl+Z, Ctrl+A,
//!   Ctrl+B, PageUp...) voltam a um cursor só e o evento segue para o `TextEdit`.
//! - Uma edição múltipla é um passo só de desfazer; digitar seguido junta num grupo, como no
//!   cursor único.
//! - Com 2 ou mais cursores o autocompletar de `[[link]]` fica desligado e o `TextEdit` não
//!   fecha pares (`(` não vira `()`). IME: só o texto final (`Commit`) entra, em todos os
//!   cursores; a pré-edição (`Preedit`) não aparece enquanto há vários cursores.

use eframe::egui::{
    self, Key,
    text::{CCursor, CCursorRange},
    widgets::text_edit::TextEditState,
};
use rustidian::{
    multicursor::{self as mc, Motion, Sel, Selections},
    tab::Tab,
};

/// O estado de vários cursores do editor (um só, da aba que tem o foco).
#[derive(Default)]
pub struct MultiCursor {
    active: Option<Active>,
    click: Option<Click>,
}

/// Os cursores além do principal. `text` é o texto da aba logo depois da última edição daqui: se
/// ele mudar por outro caminho (sync, desfazer, substituir), as posições não valem mais.
struct Active {
    widget: egui::Id,
    tab: u64,
    extras: Vec<Sel>,
    text: String,
}

/// Um Alt+clique deste quadro: o conjunto de antes do clique, que o `TextEdit` vai desmanchar.
struct Click {
    pos: egui::Pos2,
    before: Selections,
}

/// O que um evento faz com vários cursores.
enum Act {
    Type(String),
    Paste(String),
    Enter,
    Tab,
    Backspace(bool),
    Delete(bool),
    Move(Motion, bool),
    NextOccurrence,
    AddCursor {
        up: bool,
    },
    Collapse,
    Copy,
    Cut,
    /// Tira o evento da fila sem fazer nada.
    Ignore,
    /// Volta a um cursor só e deixa o evento (e os seguintes) para o `TextEdit`.
    Drop,
    /// Não é com este módulo.
    Pass,
}

fn is_alt_add(modifiers: &egui::Modifiers) -> bool {
    modifiers.alt && !modifiers.command && !modifiers.ctrl && !modifiers.shift
}

fn classify(event: &egui::Event, multi: bool) -> Act {
    match event {
        egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => {
            let command = modifiers.command;
            let alt = modifiers.alt;
            let shift = modifiers.shift;
            let by_word = command || alt;
            match key {
                Key::D if command && !alt && !shift => Act::NextOccurrence,
                Key::ArrowUp | Key::ArrowDown if command && alt && !shift => Act::AddCursor {
                    up: *key == Key::ArrowUp,
                },
                _ if !multi => Act::Pass,
                Key::Escape if modifiers.is_none() => Act::Collapse,
                Key::Enter if !command && !alt => Act::Enter,
                Key::Tab if !command && !alt => {
                    if shift {
                        Act::Ignore
                    } else {
                        Act::Tab
                    }
                }
                Key::Backspace if !modifiers.mac_cmd => Act::Backspace(by_word),
                Key::Delete if !modifiers.mac_cmd && !shift => Act::Delete(by_word),
                Key::ArrowLeft | Key::ArrowRight => {
                    let left = *key == Key::ArrowLeft;
                    let motion = if modifiers.mac_cmd {
                        if left {
                            Motion::LineStart
                        } else {
                            Motion::LineEnd
                        }
                    } else if by_word {
                        if left {
                            Motion::WordLeft
                        } else {
                            Motion::WordRight
                        }
                    } else if left {
                        Motion::Left
                    } else {
                        Motion::Right
                    };
                    Act::Move(motion, shift)
                }
                Key::ArrowUp | Key::ArrowDown if !by_word && !modifiers.mac_cmd => Act::Move(
                    if *key == Key::ArrowUp {
                        Motion::Up
                    } else {
                        Motion::Down
                    },
                    shift,
                ),
                Key::Home | Key::End if !command && !modifiers.mac_cmd => Act::Move(
                    if *key == Key::Home {
                        Motion::LineStart
                    } else {
                        Motion::LineEnd
                    },
                    shift,
                ),
                // Atalhos de letra que só valem para um cursor (desfazer, selecionar tudo, negrito...).
                Key::A | Key::Z | Key::Y | Key::B | Key::I | Key::H | Key::K | Key::U
                    if command || modifiers.mac_cmd =>
                {
                    Act::Drop
                }
                // O que sobrou das teclas de edição e de movimento: só vale para um cursor.
                Key::PageUp
                | Key::PageDown
                | Key::Insert
                | Key::Home
                | Key::End
                | Key::Delete
                | Key::Backspace
                | Key::ArrowUp
                | Key::ArrowDown
                | Key::Escape
                | Key::Enter
                | Key::Tab => Act::Drop,
                _ => Act::Pass,
            }
        }
        _ if !multi => Act::Pass,
        egui::Event::Text(text) | egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
            if text.is_empty() || text == "\n" || text == "\r" {
                Act::Ignore
            } else {
                Act::Type(text.clone())
            }
        }
        egui::Event::Ime(egui::ImeEvent::Preedit { .. }) => Act::Ignore,
        egui::Event::Paste(text) => {
            if text.is_empty() {
                Act::Ignore
            } else {
                Act::Paste(text.clone())
            }
        }
        egui::Event::Copy => Act::Copy,
        egui::Event::Cut => Act::Cut,
        _ => Act::Pass,
    }
}

fn range_of(sel: Sel) -> CCursorRange {
    CCursorRange::two(CCursor::new(sel.anchor), CCursor::new(sel.head))
}

/// O texto e o conjunto enquanto os eventos de um quadro são aplicados em ordem.
struct Work {
    text: String,
    set: Selections,
    /// O começo do texto que não pode mudar (as propriedades), em bytes.
    header: String,
    edited: bool,
    /// Alguma edição não foi digitação: pede um passo de desfazer próprio.
    hard: bool,
}

impl Work {
    fn apply(&mut self, result: mc::Applied, typed: bool) {
        if result.text == self.text {
            self.set = result.selections;
            return;
        }
        if !result.text.starts_with(&self.header) {
            return;
        }
        if !typed || self.set.items().iter().any(|sel| !sel.is_empty()) {
            self.hard = true;
        }
        self.text = result.text;
        self.set = result.selections;
        self.edited = true;
    }
}

impl MultiCursor {
    /// Dois ou mais cursores neste editor.
    pub fn is_active(&self, id: egui::Id) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| active.widget == id)
    }

    /// Quantos cursores há (o principal mais os extras).
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.active
            .as_ref()
            .map_or(1, |active| active.extras.len() + 1)
    }

    /// Quantos cursores a aba `tab` tem agora: 1 quando não há vários (a barra de status só
    /// conta de 2 para cima).
    pub fn cursors_in(&self, tab: u64) -> usize {
        self.active
            .as_ref()
            .filter(|active| active.tab == tab)
            .map_or(1, |active| active.extras.len() + 1)
    }
    /// Os cursores além do principal, para o editor pintar.
    pub fn extras(&self, id: egui::Id) -> &[Sel] {
        self.active
            .as_ref()
            .filter(|active| active.widget == id)
            .map_or(&[], |active| &active.extras)
    }

    /// Antes do `TextEdit`: aplica o teclado a todos os cursores (e a Ctrl+D e Ctrl+Alt+↑/↓ a
    /// um só), e vê se o quadro traz um Alt+clique. `header_end` é o fim, em bytes, das
    /// propriedades do topo, que não se editam.
    pub fn before_show(&mut self, ui: &egui::Ui, tab: &mut Tab, id: egui::Id, header_end: usize) {
        self.click = None;
        if !ui.memory(|memory| memory.has_focus(id)) {
            return;
        }
        if self.active.as_ref().is_some_and(|active| {
            active.widget != id || active.tab != tab.id() || active.text != tab.document.text
        }) {
            self.active = None;
        }
        // Um clique simples volta a um cursor só; o Alt+clique é tratado depois do TextEdit.
        let (plain_press, alt_press) = ui.input(|input| {
            let mut plain = false;
            let mut alt = None;
            for event in &input.events {
                if let egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers,
                } = event
                {
                    if is_alt_add(modifiers) {
                        alt = Some(*pos);
                    } else {
                        plain = true;
                    }
                }
            }
            (plain, alt)
        });
        if plain_press {
            self.active = None;
        }
        let multi = self.active.is_some();
        let keys = ui.input(|input| {
            input
                .events
                .iter()
                .any(|event| !matches!(classify(event, multi), Act::Pass))
        });
        if !keys && alt_press.is_none() {
            return;
        }
        let ctx = ui.ctx();
        let mut state = TextEditState::load(ctx, id).unwrap_or_default();
        let Some(range) = state.cursor.char_range() else {
            return;
        };
        let primary = Sel::new(range.secondary.index.0, range.primary.index.0);
        let original = tab.document.text.clone();
        let len = original.chars().count();
        let extras = self
            .active
            .as_ref()
            .map(|active| active.extras.clone())
            .unwrap_or_default();
        let initial = Selections::from_parts(primary, &extras, len);
        let mut work = Work {
            text: original.clone(),
            set: initial.clone(),
            header: original[..header_end.min(original.len())].to_owned(),
            edited: false,
            hard: false,
        };
        if keys {
            let events = ui.input_mut(|input| std::mem::take(&mut input.events));
            let mut rest = Vec::with_capacity(events.len());
            let mut stopped = false;
            for event in events {
                if stopped {
                    rest.push(event);
                    continue;
                }
                match classify(&event, work.set.is_multi()) {
                    Act::Pass => rest.push(event),
                    Act::Drop => {
                        work.set = work.set.collapse_to_primary();
                        stopped = true;
                        rest.push(event);
                    }
                    Act::Ignore => {}
                    Act::Type(typed) => {
                        let result = mc::insert(&work.text, &work.set, &typed);
                        work.apply(result, true);
                    }
                    Act::Paste(pasted) => {
                        let result = mc::paste(&work.text, &work.set, &pasted);
                        work.apply(result, false);
                    }
                    Act::Enter => {
                        let result = mc::enter(&work.text, &work.set);
                        work.apply(result, false);
                    }
                    Act::Tab => {
                        let result = mc::insert(&work.text, &work.set, "\t");
                        work.apply(result, false);
                    }
                    Act::Backspace(by_word) => {
                        let result = mc::backspace(&work.text, &work.set, by_word);
                        work.apply(result, true);
                    }
                    Act::Delete(by_word) => {
                        let result = mc::delete_forward(&work.text, &work.set, by_word);
                        work.apply(result, true);
                    }
                    Act::Move(motion, extend) => {
                        work.set = mc::move_selections(&work.text, &work.set, motion, extend);
                    }
                    Act::NextOccurrence => {
                        work.set = mc::select_next_occurrence(&work.text, &work.set);
                    }
                    Act::AddCursor { up } => {
                        work.set = mc::add_cursor_vertical(&work.text, &work.set, up);
                    }
                    Act::Collapse => work.set = work.set.collapse_to_primary(),
                    Act::Copy => {
                        if let Some(copied) = mc::selected_text(&work.text, &work.set) {
                            ctx.copy_text(copied);
                        }
                    }
                    Act::Cut => {
                        if let Some(copied) = mc::selected_text(&work.text, &work.set) {
                            ctx.copy_text(copied);
                            let result = mc::insert(&work.text, &work.set, "");
                            work.apply(result, false);
                        }
                    }
                }
            }
            ui.input_mut(|input| input.events = rest);
            if work.edited {
                let before = (range, original);
                let after_range = range_of(work.set.primary());
                let time = ui.input(|input| input.time);
                let mut undoer = state.undoer();
                if work.hard {
                    undoer.add_undo(&before);
                    undoer.add_undo(&(after_range, work.text.clone()));
                } else {
                    undoer.feed_state(time, &before);
                    undoer.feed_state(time, &(after_range, work.text.clone()));
                }
                state.set_undoer(undoer);
                tab.document.text.clone_from(&work.text);
                tab.edited();
            }
            if work.edited || work.set != initial {
                state
                    .cursor
                    .set_char_range(Some(range_of(work.set.primary())));
                state.store(ctx, id);
                ctx.request_repaint();
            }
            self.active = work.set.is_multi().then(|| Active {
                widget: id,
                tab: tab.id(),
                extras: work.set.extras(),
                text: tab.document.text.clone(),
            });
        }
        if let Some(pos) = alt_press {
            self.click = Some(Click {
                pos,
                before: work.set,
            });
        }
    }

    /// Depois do `TextEdit`: o Alt+clique acrescenta (ou tira) um cursor no ponto clicado. O
    /// `TextEdit` já levou o cursor dele para lá; aqui o conjunto de antes volta, com o novo.
    pub fn after_show(
        &mut self,
        ui: &egui::Ui,
        output: &egui::text_edit::TextEditOutput,
        tab: &Tab,
        id: egui::Id,
        first_char: usize,
    ) {
        #[cfg(test)]
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::unique("multicursor-probe"),
                (output.galley.clone(), output.galley_pos),
            );
        });
        let Some(click) = self.click.take() else {
            return;
        };
        if !output.response.rect.contains(click.pos)
            || ui.ctx().layer_id_at(click.pos) != Some(ui.layer_id())
        {
            return;
        }
        let len = tab.document.text.chars().count();
        let at = output
            .galley
            .cursor_from_pos(click.pos - output.galley_pos)
            .index
            .0
            .clamp(first_char.min(len), len);
        let set = click.before.toggle_cursor(at, len);
        let ctx = ui.ctx();
        let mut state = TextEditState::load(ctx, id).unwrap_or_default();
        state.cursor.set_char_range(Some(range_of(set.primary())));
        state.store(ctx, id);
        self.active = set.is_multi().then(|| Active {
            widget: id,
            tab: tab.id(),
            extras: set.extras(),
            text: tab.document.text.clone(),
        });
        ctx.request_repaint();
    }
}
