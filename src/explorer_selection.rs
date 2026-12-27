use eframe::egui::{self, Key, Modifiers};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Clone, Default)]
struct Selection {
    paths: BTreeSet<PathBuf>,
    anchor: Option<PathBuf>,
    active: Option<PathBuf>,
    order: Vec<PathBuf>,
    /// The rows drawn so far in this frame are `seen[..count]`. The rest are paths of an
    /// earlier frame whose buffers the next rows are written into: the explorer records every
    /// file of an open folder at every frame, and a new path for each was most of its cost.
    seen: Vec<PathBuf>,
    count: usize,
    focus: Option<egui::Id>,
}

impl Selection {
    fn push<'a>(&mut self, paths: impl IntoIterator<Item = &'a Path>) {
        for path in paths {
            match self.seen.get_mut(self.count) {
                Some(slot) => path.as_os_str().clone_into(slot.as_mut_os_string()),
                None => self.seen.push(path.to_owned()),
            }
            self.count += 1;
        }
    }

    /// The rows of this frame become the order Shift+click reads; its buffers are reused.
    fn end_frame(&mut self) {
        self.seen.truncate(self.count);
        std::mem::swap(&mut self.order, &mut self.seen);
        self.count = 0;
    }
}

fn id() -> egui::Id {
    egui::Id::unique("explorer-selection")
}
fn update<T>(ctx: &egui::Context, change: impl FnOnce(&mut Selection) -> T) -> T {
    ctx.data_mut(|data| change(data.get_temp_mut_or_default(id())))
}

pub fn begin(ctx: &egui::Context, active: Option<&Path>) {
    let active = active.filter(|path| !path.as_os_str().is_empty());
    update(ctx, |state| {
        if state.active.as_deref() != active {
            state.paths.clear();
            state.paths.extend(active.map(Path::to_owned));
            state.anchor = active.map(Path::to_owned);
            state.active = active.map(Path::to_owned);
        }
        state.count = 0;
    });
}

pub fn record<'a>(ctx: &egui::Context, paths: impl IntoIterator<Item = &'a Path>) -> usize {
    update(ctx, |state| {
        state.push(paths);
        state.count
    })
}

pub fn truncate(ctx: &egui::Context, count: usize) {
    update(ctx, |state| state.count = state.count.min(count));
}

pub fn contains(ctx: &egui::Context, path: &Path) -> bool {
    update(ctx, |state| state.paths.contains(path))
}

pub fn prepare_drag(ctx: &egui::Context, path: &Path) -> Vec<PathBuf> {
    update(ctx, |state| {
        if !state.paths.contains(path) {
            state.paths.clear();
            state.paths.insert(path.to_owned());
            state.anchor = Some(path.to_owned());
        }
    });
    roots(ctx)
}

pub fn moved(ctx: &egui::Context, source: &Path, destination: &Path) {
    let relocate = |path: &Path| rustidian::paths::moved_path(path, source, destination, true);
    update(ctx, |state| {
        state.paths = std::mem::take(&mut state.paths)
            .into_iter()
            .map(|path| relocate(&path))
            .collect();
        state.anchor = state.anchor.as_deref().map(relocate);
        state.active = state.active.as_deref().map(relocate);
        state.order.clear();
        state.count = 0;
    });
}

pub fn roots(ctx: &egui::Context) -> Vec<PathBuf> {
    update(ctx, |state| {
        state
            .paths
            .iter()
            .filter(|path| {
                !state
                    .paths
                    .iter()
                    .any(|parent| parent != *path && path.starts_with(parent))
            })
            .cloned()
            .collect()
    })
}

/// Return true when this click changes a selection without opening the note.
pub fn row(ui: &egui::Ui, response: &egui::Response, path: &Path) -> bool {
    let modifiers = ui.input(|input| input.modifiers);
    let clicked = response.clicked();
    let secondary = response.secondary_clicked();
    if clicked {
        response.request_focus();
    }
    let selected = update(ui.ctx(), |state| {
        if secondary {
            if !state.paths.contains(path) {
                state.paths.clear();
                state.paths.insert(path.to_owned());
                state.anchor = Some(path.to_owned());
            }
        } else if clicked {
            state.focus = Some(response.id);
            if modifiers.shift {
                let anchor = state.anchor.as_deref().unwrap_or(path);
                if let (Some(a), Some(b)) = (
                    state.order.iter().position(|p| p == anchor),
                    state.order.iter().position(|p| p == path),
                ) {
                    if !modifiers.command {
                        state.paths.clear();
                    }
                    state
                        .paths
                        .extend(state.order[a.min(b)..=a.max(b)].iter().cloned());
                } else {
                    state.paths.insert(path.to_owned());
                }
            } else if modifiers.command {
                if !state.paths.remove(path) {
                    state.paths.insert(path.to_owned());
                }
                state.anchor = Some(path.to_owned());
            } else {
                state.paths.clear();
                state.paths.insert(path.to_owned());
                state.anchor = Some(path.to_owned());
            }
        }
        state.paths.contains(path)
    });
    if selected {
        crate::ui_probe::record(
            ui.ctx(),
            format!("explorer-selected-path:{}", path.display()),
            response.rect,
        );
    }
    clicked && (modifiers.command || modifiers.shift)
}

pub fn menu(ui: &mut egui::Ui, action: &mut Option<crate::file_tree::FileAction>) -> bool {
    use crate::file_tree::FileAction;
    let count = update(ui.ctx(), |state| state.paths.len());
    if count < 2 {
        return false;
    }
    ui.label(format!("{count} selecionados"));
    let move_items = ui.button("Mover itens selecionados…");
    crate::ui_probe::record(ui.ctx(), "explorer-move-selected", move_items.rect);
    if move_items.clicked() {
        *action = Some(FileAction::MoveMany(roots(ui.ctx())));
        ui.close();
    }
    let trash = ui.button("Excluir itens selecionados…");
    crate::ui_probe::record(ui.ctx(), "explorer-trash-selected", trash.rect);
    if trash.clicked() {
        *action = Some(FileAction::TrashMany(roots(ui.ctx())));
        ui.close();
    }
    true
}

pub fn finish(ui: &egui::Ui) -> Option<crate::file_tree::FileAction> {
    let focus = update(ui.ctx(), |state| state.focus);
    let focused = focus.is_some_and(|id| ui.memory(|memory| memory.has_focus(id)));
    let all = focused && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::A));
    let trash = focused && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Delete));
    let count = update(ui.ctx(), |state| {
        state.end_frame();
        if all {
            state.paths = state.order.iter().cloned().collect();
        }
        state.paths.len()
    });
    crate::ui_probe::record(
        ui.ctx(),
        format!("explorer-selected:{count}"),
        ui.min_rect(),
    );
    (trash && count > 0).then(|| crate::file_tree::FileAction::TrashMany(roots(ui.ctx())))
}

pub fn select(ctx: &egui::Context, path: &Path) {
    update(ctx, |state| {
        state.paths.clear();
        state.paths.insert(path.to_owned());
        state.anchor = Some(path.to_owned());
        state.focus = None;
        state.order.clear();
        state.count = 0;
    });
}

pub fn reset(ctx: &egui::Context) {
    update(ctx, |state| *state = Selection::default());
}

#[cfg(test)]
mod tests {
    use super::Selection;
    use std::path::Path;

    #[test]
    fn a_frame_keeps_only_its_own_rows_while_reusing_buffers() {
        let mut state = Selection::default();
        let order = |state: &Selection| {
            state
                .order
                .iter()
                .map(|path| path.to_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let frames: [&[&str]; 5] = [
            &["a long name/first.md", "b.md", "c.md"],
            &["d.md"],
            &[],
            &[
                "e.md",
                "f/a much longer name than before.md",
                "g.md",
                "h.md",
            ],
            &["i.md", "j.md"],
        ];
        for rows in frames {
            state.push(rows.iter().map(Path::new));
            state.end_frame();
            assert_eq!(order(&state), rows);
        }
        // A collapsed folder takes its rows back.
        state.push(["k.md", "l.md", "m.md"].map(Path::new));
        state.count = 1;
        state.push([Path::new("n.md")]);
        state.end_frame();
        assert_eq!(order(&state), ["k.md", "n.md"]);
    }
}
