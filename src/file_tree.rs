use crate::explorer_selection as selection;
use crate::theme;
use eframe::egui::{self, Color32, FontId, RichText, Stroke};
use rustidian::vault::Vault;
use std::{
    borrow::Cow,
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
};

pub enum FileAction {
    NewNote(PathBuf),
    NewCanvas(PathBuf),
    NewDrawing(PathBuf),
    NewFolder(PathBuf),
    Open(PathBuf),
    OpenInNewTab(PathBuf),
    /// Abre na outra metade da tela dividida (divide, se ainda não está).
    OpenInOtherPane(PathBuf),
    Copy(PathBuf),
    Move(PathBuf),
    MoveMany(Vec<PathBuf>),
    TrashMany(Vec<PathBuf>),
    MoveManyInto {
        sources: Vec<PathBuf>,
        folder: PathBuf,
    },
    CopyPath(PathBuf),
    Reveal(PathBuf),
    Rename(PathBuf),
    Trash(PathBuf),
    Bookmark(PathBuf),
    /// A dragged note, attachment or folder let go over a folder ("" is the vault root).
    MoveInto {
        source: PathBuf,
        folder: PathBuf,
    },
    /// Copiar ou recortar para a área interna do explorador.
    Clip {
        paths: Vec<PathBuf>,
        cut: bool,
    },
    /// Colar numa pasta ("" é a raiz); `None` (Ctrl+V) tira o destino da seleção.
    Paste(Option<PathBuf>),
}

/// Os arquivos e pastas copiados ou recortados no explorador. Vale só no cofre de `root`.
#[derive(Clone)]
pub struct Clipboard {
    pub root: PathBuf,
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

fn clipboard_id() -> egui::Id {
    egui::Id::unique("explorer-clipboard")
}

pub fn clipboard(ctx: &egui::Context) -> Option<Clipboard> {
    ctx.data(|data| data.get_temp::<Clipboard>(clipboard_id()))
}

pub fn set_clipboard(ctx: &egui::Context, clipboard: Clipboard) {
    ctx.data_mut(|data| data.insert_temp(clipboard_id(), clipboard));
}

pub fn clear_clipboard(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<Clipboard>(clipboard_id()));
}

/// O que foi copiado segue a nota ou a pasta renomeada ou movida.
pub fn relocate_clipboard(ctx: &egui::Context, source: &Path, destination: &Path) {
    let Some(mut held) = clipboard(ctx) else {
        return;
    };
    for path in &mut held.paths {
        *path = rustidian::paths::moved_path(path, source, destination, true);
    }
    set_clipboard(ctx, held);
}

fn row_focus_id() -> egui::Id {
    note_list_id().with("row-focus")
}

/// Marca que uma linha da árvore tem o foco neste quadro (clique em pasta, Ctrl+clique).
fn note_row_focus(ui: &egui::Ui, response: &egui::Response) {
    if response.has_focus() {
        let pass = ui.ctx().cumulative_pass_nr();
        ui.ctx()
            .data_mut(|data| data.insert_temp(row_focus_id(), pass));
    }
}

/// Ctrl+C, Ctrl+X e Ctrl+V do explorador, que o sistema entrega como `Copy`, `Cut` e `Paste`.
/// Só com o foco no explorador e o último clique dentro de `pane`: quem clicou na Leitura ou no
/// quadro (que não tomam o foco) não perde o seu Ctrl+C.
pub fn clipboard_keys(ui: &egui::Ui, pane: egui::Rect, list_focused: bool) -> Option<FileAction> {
    let ctx = ui.ctx();
    let inside_id = note_list_id().with("pressed-inside");
    // Um clique num menu aberto não diz onde a pessoa está trabalhando.
    let popup = egui::Popup::is_any_open(ctx);
    let pressed = ui.input(|input| {
        input
            .pointer
            .any_pressed()
            .then(|| input.pointer.interact_pos())
            .flatten()
    });
    if let Some(position) = pressed.filter(|_| !popup) {
        ctx.data_mut(|data| data.insert_temp(inside_id, pane.contains(position)));
    }
    let inside = ctx
        .data(|data| data.get_temp::<bool>(inside_id))
        .unwrap_or(true);
    let pass = ctx.cumulative_pass_nr();
    let row_focused = ctx.data(|data| data.get_temp::<u64>(row_focus_id())) == Some(pass);
    if popup || !inside || !(list_focused || row_focused) || ctx.text_edit_focused() {
        return None;
    }
    // Texto marcado num rótulo (a Leitura) continua sendo o que o Ctrl+C copia.
    let text_selected = ctx
        .plugin_opt::<egui::text_selection::LabelSelectionState>()
        .is_some_and(|plugin| plugin.lock().has_selection());
    let selected = selection::roots(ctx);
    let held = clipboard(ctx).is_some();
    let mut found = None;
    ui.input_mut(|input| {
        input.events.retain(|event| {
            let action = match event {
                egui::Event::Copy | egui::Event::Cut if !text_selected && !selected.is_empty() => {
                    Some(FileAction::Clip {
                        paths: selected.clone(),
                        cut: matches!(event, egui::Event::Cut),
                    })
                }
                egui::Event::Paste(_) if held => Some(FileAction::Paste(None)),
                _ => None,
            };
            if found.is_none() && action.is_some() {
                found = action;
                false
            } else {
                true
            }
        });
    });
    found
}

/// Recortar e Copiar de `paths`, e Colar em `folder`.
fn clipboard_menu(
    ui: &mut egui::Ui,
    paths: &[PathBuf],
    folder: &Path,
    action: &mut Option<FileAction>,
) {
    for (label, cut) in [("Cut", true), ("Copy", false)] {
        if theme::menu_item(ui, theme::Icon::Copy, label).clicked() {
            *action = Some(FileAction::Clip {
                paths: paths.to_vec(),
                cut,
            });
            ui.close();
        }
    }
    paste_menu(ui, folder, action);
}

pub(crate) fn paste_menu(ui: &mut egui::Ui, folder: &Path, action: &mut Option<FileAction>) {
    let held = clipboard(ui.ctx()).is_some();
    let paste = ui
        .add_enabled_ui(held, |ui| theme::menu_item(ui, theme::Icon::Files, "Paste"))
        .inner;
    if paste.clicked() {
        *action = Some(FileAction::Paste(Some(folder.to_owned())));
        ui.close();
    }
}

/// Só nomes comuns: nem caminho absoluto, nem `..`.
fn is_plain(path: &Path) -> bool {
    path.components()
        .all(|part| matches!(part, Component::Normal(_)))
}

/// Um arquivo ou pasta do cofre em `root` que ainda existe.
pub fn exists_in_vault(root: &Path, path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && is_plain(path)
        && std::fs::symlink_metadata(root.join(path)).is_ok()
}

/// Onde o Ctrl+V cola: a pasta selecionada sozinha, ou a pasta do primeiro arquivo
/// selecionado; sem seleção, a raiz.
pub fn paste_target(folders: &[PathBuf], selected: &[PathBuf]) -> PathBuf {
    let mut visible = selected.iter().filter(|path| is_plain(path));
    let Some(first) = visible.next() else {
        return PathBuf::new();
    };
    if visible.next().is_none() && folders.contains(first) {
        first.clone()
    } else {
        first.parent().map(Path::to_owned).unwrap_or_default()
    }
}

/// O nome da tentativa `counter`: o original, depois "nome 1.ext", "nome 2.ext"…
fn numbered(source: &Path, directory: bool, counter: u32) -> PathBuf {
    let name = source.file_name().unwrap_or_default();
    if counter == 0 {
        return PathBuf::from(name);
    }
    match (source.file_stem(), source.extension()) {
        // O ponto no nome de uma pasta faz parte do nome, não é extensão.
        (Some(stem), Some(extension)) if !directory => PathBuf::from(format!(
            "{} {counter}.{}",
            stem.to_string_lossy(),
            extension.to_string_lossy()
        )),
        _ => PathBuf::from(format!("{} {counter}", name.to_string_lossy())),
    }
}

fn is_link(path: &Path) -> std::io::Result<bool> {
    Ok(std::fs::symlink_metadata(path)?.file_type().is_symlink())
}

fn link_refused() -> std::io::Error {
    std::io::Error::other(rustidian::i18n::t(
        "Links are not copied; nothing was pasted",
    ))
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_symlink() {
            return Err(link_refused());
        }
        if kind.is_dir() {
            std::fs::create_dir(&target)?;
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Copia o arquivo ou a pasta `source` para dentro de `folder` (caminhos relativos a `root`) sem
/// nunca sobrescrever. A cópia é montada num nome escondido e só então publicada: uma falha no
/// meio não deixa nada pela metade. Devolve o caminho relativo da cópia.
pub fn copy_into(root: &Path, source: &Path, folder: &Path) -> Result<PathBuf, String> {
    let ignored = rustidian::vault::is_ignored_path;
    if source.as_os_str().is_empty()
        || !is_plain(source)
        || !is_plain(folder)
        || ignored(source)
        || ignored(folder)
    {
        return Err(
            rustidian::i18n::t("Choose visible files or folders inside this vault").to_owned(),
        );
    }
    if folder.starts_with(source) {
        return Err(rustidian::i18n::t("A folder cannot be pasted into itself").to_owned());
    }
    publish_copy(root, source, folder)
        .map_err(|error| format!("{}: {error}", rustidian::i18n::t("The copy failed")))
}

fn publish_copy(root: &Path, source: &Path, folder: &Path) -> std::io::Result<PathBuf> {
    for path in [source, folder] {
        let mut walk = root.to_owned();
        for part in path.components() {
            walk.push(part);
            if is_link(&walk)? {
                return Err(link_refused());
            }
        }
    }
    let from = root.join(source);
    let into = root.join(folder);
    let metadata = std::fs::symlink_metadata(&from)?;
    let mut builder = tempfile::Builder::new();
    // Um nome que a sync reconhece e nunca publica (ver `nota_sync::caminhos`).
    builder.prefix(".rustidian-copy-").suffix(".tmp");
    if metadata.is_dir() {
        let staging = builder.tempdir_in(&into)?;
        copy_tree(&from, staging.path())?;
        let _gate = rustidian::sync::gate::global().hold();
        for counter in 0..u32::MAX {
            let relative = folder.join(numbered(source, true, counter));
            let target = root.join(&relative);
            if std::fs::symlink_metadata(&target).is_ok() {
                continue;
            }
            match std::fs::rename(staging.path(), &target) {
                Ok(()) => {
                    let _ = staging.keep();
                    return Ok(relative);
                }
                // Outro programa ficou com o nome entre a conferência e a troca.
                Err(_) if std::fs::symlink_metadata(&target).is_ok() => {}
                Err(error) => return Err(error),
            }
        }
    } else {
        let mut staged = builder.tempfile_in(&into)?;
        std::io::copy(&mut std::fs::File::open(&from)?, staged.as_file_mut())?;
        staged.as_file().set_permissions(metadata.permissions())?;
        let _gate = rustidian::sync::gate::global().hold();
        for counter in 0..u32::MAX {
            let relative = folder.join(numbered(source, false, counter));
            let target = root.join(&relative);
            if std::fs::symlink_metadata(&target).is_ok() {
                continue;
            }
            match staged.persist_noclobber(&target) {
                Ok(_) => return Ok(relative),
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                    staged = error.file;
                }
                Err(error) => return Err(error.error),
            }
        }
    }
    Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists))
}

pub(crate) fn copy_menu(ui: &mut egui::Ui, path: &Path, action: &mut Option<FileAction>) {
    let copy = theme::menu_item(ui, theme::Icon::Copy, "Make a copy");
    crate::ui_probe::record(ui.ctx(), format!("copy:{}", path.display()), copy.rect);
    if copy.clicked() {
        *action = Some(FileAction::Copy(path.to_owned()));
        ui.close();
    }
}

pub(crate) fn reveal_menu(ui: &mut egui::Ui, path: &Path, action: &mut Option<FileAction>) {
    let reveal = theme::menu_item(ui, theme::Icon::Files, "Reveal in system file manager");
    crate::ui_probe::record(ui.ctx(), format!("reveal:{}", path.display()), reveal.rect);
    if reveal.clicked() {
        *action = Some(FileAction::Reveal(path.to_owned()));
        ui.close();
    }
}

pub(crate) fn creation_menu(ui: &mut egui::Ui, folder: &Path, action: &mut Option<FileAction>) {
    let note = ui.button("Nova nota");
    crate::ui_probe::record(
        ui.ctx(),
        format!("folder-new-note:{}", folder.display()),
        note.rect,
    );
    if note.clicked() {
        *action = Some(FileAction::NewNote(folder.to_path_buf()));
        ui.close();
    }
    let canvas = ui.button("Novo quadro");
    crate::ui_probe::record(
        ui.ctx(),
        format!("folder-new-canvas:{}", folder.display()),
        canvas.rect,
    );
    if canvas.clicked() {
        *action = Some(FileAction::NewCanvas(folder.to_path_buf()));
        ui.close();
    }
    let drawing = ui.button(rustidian::i18n::t("New drawing"));
    crate::ui_probe::record(
        ui.ctx(),
        format!("folder-new-drawing:{}", folder.display()),
        drawing.rect,
    );
    if drawing.clicked() {
        *action = Some(FileAction::NewDrawing(folder.to_path_buf()));
        ui.close();
    }
    let child = ui.button("Nova pasta");
    crate::ui_probe::record(
        ui.ctx(),
        format!("folder-new-folder:{}", folder.display()),
        child.rect,
    );
    if child.clicked() {
        *action = Some(FileAction::NewFolder(folder.to_path_buf()));
        ui.close();
    }
}

// One focus owner survives virtualization and note replacement in every sidebar list.
pub fn note_list_id() -> egui::Id {
    egui::Id::unique("sidebar-note-navigation")
}

/// A request to scroll the note lists to a note: the active note changed, or the
/// user moved through a list with the keyboard. It lapses after a second and the
/// user's own scrolling cancels it, so it never pulls the tree back later.
#[derive(Clone)]
struct Reveal {
    path: PathBuf,
    until: f64,
}

fn reveal_id() -> egui::Id {
    note_list_id().with("reveal")
}

pub fn reveal(ctx: &egui::Context, path: &Path) {
    let until = ctx.input(|input| input.time) + 1.0;
    ctx.data_mut(|data| {
        data.insert_temp(
            reveal_id(),
            Reveal {
                path: path.to_owned(),
                until,
            },
        )
    });
}

pub fn cancel_reveal(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<Reveal>(reveal_id()));
}

pub fn pending_reveal(ctx: &egui::Context) -> Option<PathBuf> {
    let reveal = ctx.data(|data| data.get_temp::<Reveal>(reveal_id()))?;
    if ctx.input(|input| input.time) > reveal.until {
        cancel_reveal(ctx);
        return None;
    }
    Some(reveal.path)
}

pub fn reveal_note_row(ui: &egui::Ui, path: &Path, rect: egui::Rect) {
    if pending_reveal(ui.ctx()).as_deref() != Some(path) {
        return;
    }
    if rect.top() >= ui.clip_rect().top() && rect.bottom() <= ui.clip_rect().bottom() {
        cancel_reveal(ui.ctx());
    } else {
        ui.scroll_to_rect(rect, Some(egui::Align::Center));
        ui.ctx().request_repaint();
    }
}

pub fn note_list_key(ui: &egui::Ui) -> Option<egui::Key> {
    let id = note_list_id();
    if !ui.memory(|memory| memory.has_focus(id)) || egui::Popup::is_any_open(ui.ctx()) {
        return None;
    }
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            id,
            egui::EventFilter {
                vertical_arrows: true,
                ..Default::default()
            },
        )
    });
    crate::ui_probe::record(ui.ctx(), "sidebar-list-focused", ui.max_rect());
    [
        egui::Key::ArrowUp,
        egui::Key::ArrowDown,
        egui::Key::Home,
        egui::Key::End,
        egui::Key::Enter,
    ]
    .into_iter()
    .find(|key| ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, *key)))
}

/// The explorer row being dragged, carried by egui's drag-and-drop payload.
struct Dragged {
    paths: Vec<PathBuf>,
    path: PathBuf,
    title: String,
}

/// The folder a drag rests on and since when; a collapsed one opens after a pause.
#[derive(Clone)]
struct DropHover {
    folder: PathBuf,
    since: f64,
}

/// What an explorer drag carried when the pointer was let go, kept for a few passes so a
/// drop target drawn after the explorer (or before it, one pass later) can take it.
#[derive(Clone)]
struct ReleasedDrag {
    paths: Vec<PathBuf>,
    position: egui::Pos2,
    pass: u64,
}

fn released_drag_id() -> egui::Id {
    egui::Id::unique("explorer-released-drag")
}

/// The files being dragged out of the explorer right now (the canvas shows where they fall).
pub fn dragged_paths(ctx: &egui::Context) -> Option<Vec<PathBuf>> {
    egui::DragAndDrop::payload::<Dragged>(ctx).map(|dragged| dragged.paths.clone())
}

/// The files of an explorer drag released in the last few passes, and where. `None` once
/// taken or too old.
pub fn released_drag(ctx: &egui::Context) -> Option<(Vec<PathBuf>, egui::Pos2)> {
    let released = ctx.data(|data| data.get_temp::<ReleasedDrag>(released_drag_id()))?;
    if ctx.cumulative_pass_nr().saturating_sub(released.pass) > 3 {
        ctx.data_mut(|data| data.remove::<ReleasedDrag>(released_drag_id()));
        return None;
    }
    Some((released.paths, released.position))
}

/// A drop target took the files: nobody else may take them again.
pub fn clear_released_drag(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<ReleasedDrag>(released_drag_id()));
}

/// How long a drag rests on a collapsed folder before it opens (Obsidian: 750 ms).
const EXPAND_AFTER: f64 = 0.75;

fn drop_hover_id() -> egui::Id {
    note_list_id().with("drop-hover")
}

/// A row starts dragging once the pressed pointer moves a few pixels.
fn start_drag(response: &egui::Response, path: &Path, title: &str) {
    if response
        .interact(egui::Sense::drag())
        .drag_started_by(egui::PointerButton::Primary)
    {
        let paths = selection::prepare_drag(&response.ctx, path);
        let title = if paths.len() > 1 {
            format!("{} itens", paths.len())
        } else {
            title.to_owned()
        };
        egui::DragAndDrop::set_payload(
            &response.ctx,
            Dragged {
                paths,
                path: path.to_owned(),
                title,
            },
        );
    }
}

/// The drop target's highlight: the row frame in the selection colour, behind its rows.
fn paint_drop_target(ui: &egui::Ui, slot: egui::layers::ShapeIdx, rect: egui::Rect, folder: &Path) {
    let mut frame = rect.shrink2(egui::vec2(0.0, 1.0));
    frame.max.x -= 6.0;
    ui.painter().set(
        slot,
        egui::Shape::rect_filled(frame, 7, theme::interactive(ui).gamma_multiply(0.16)),
    );
    let name = if folder.as_os_str().is_empty() {
        "/".to_owned()
    } else {
        folder.display().to_string()
    };
    crate::ui_probe::record(ui.ctx(), format!("drop-target:{name}"), frame);
}

/// The dragged row follows the pointer in its selected look, framed like a popup.
fn paint_ghost(ui: &egui::Ui, dragged: &Dragged, pointer: egui::Pos2) {
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        drop_hover_id().with("ghost"),
    ));
    let width = painter
        .layout_no_wrap(
            dragged.title.clone(),
            FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
            ui.visuals().text_color(),
        )
        .size()
        .x;
    let rect = egui::Rect::from_min_size(
        pointer + egui::vec2(12.0, 12.0),
        egui::vec2((width + 20.0).min(300.0), 29.0),
    );
    let visuals = ui.visuals();
    painter.add(visuals.popup_shadow.as_shape(rect, 7));
    painter.rect_filled(rect, 7, visuals.window_fill());
    paint_row(ui, &painter, rect, &dragged.title, true, false, 0.0);
    painter.rect_stroke(rect, 7, visuals.window_stroke(), egui::StrokeKind::Inside);
    crate::ui_probe::record(ui.ctx(), format!("drag:{}", dragged.path.display()), rect);
}

/// While a row is dragged, a pointer near the tree's top or bottom edge scrolls it.
pub fn drag_scroll(ui: &egui::Ui) {
    if !egui::DragAndDrop::has_payload_of_type::<Dragged>(ui.ctx()) {
        return;
    }
    let clip = ui.clip_rect();
    let Some(pointer) = ui
        .input(|input| input.pointer.latest_pos())
        .filter(|pointer| (clip.left()..=clip.right()).contains(&pointer.x))
    else {
        return;
    };
    let direction = if (clip.top()..clip.top() + 20.0).contains(&pointer.y) {
        1.0
    } else if (clip.bottom() - 20.0..=clip.bottom()).contains(&pointer.y) {
        -1.0
    } else {
        return;
    };
    ui.scroll_with_delta(egui::vec2(0.0, direction * 8.0));
    ui.ctx().request_repaint();
}

/// Ends each frame of an explorer drag. The deepest folder under the pointer takes the
/// drop, else the vault root anywhere over `list`; a folder never takes itself or its
/// own subfolders. The root's highlight goes into `root_slot`, the dragged row follows
/// the pointer, and a release returns the move. Escape (egui's drag and drop) or a
/// release anywhere else cancels, as does a release over the item's own folder.
pub fn finish_drag(
    ui: &egui::Ui,
    folder: Option<PathBuf>,
    list: egui::Rect,
    root_slot: egui::layers::ShapeIdx,
) -> Option<FileAction> {
    let ctx = ui.ctx();
    let Some(dragged) = egui::DragAndDrop::payload::<Dragged>(ctx) else {
        ctx.data_mut(|data| data.remove::<DropHover>(drop_hover_id()));
        return None;
    };
    let target = folder
        .or_else(|| ui.rect_contains_pointer(list).then(PathBuf::new))
        .filter(|folder| !dragged.paths.iter().any(|path| folder.starts_with(path)));
    let now = ctx.input(|input| input.time);
    match &target {
        Some(folder) => {
            let since = ctx.data_mut(|data| {
                let hover = data.get_temp_mut_or_insert_with(drop_hover_id(), || DropHover {
                    folder: folder.clone(),
                    since: now,
                });
                if hover.folder != *folder {
                    *hover = DropHover {
                        folder: folder.clone(),
                        since: now,
                    };
                }
                hover.since
            });
            if folder.as_os_str().is_empty() {
                paint_drop_target(ui, root_slot, list, folder);
            } else if now - since < EXPAND_AFTER {
                ctx.request_repaint_after_secs((EXPAND_AFTER - (now - since)) as f32);
            }
        }
        None => ctx.data_mut(|data| data.remove::<DropHover>(drop_hover_id())),
    }
    if let Some(pointer) = ctx.input(|input| input.pointer.latest_pos()) {
        paint_ghost(ui, &dragged, pointer);
    }
    if !ctx.input(|input| input.pointer.any_released()) {
        return None;
    }
    // Soltar fora do explorador não move nada, mas outra área (o quadro, H1) pode querer o que
    // foi arrastado: guarda os arquivos e o ponto por alguns quadros.
    if let Some(position) = ctx.input(|input| input.pointer.latest_pos()) {
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|data| {
            data.insert_temp(
                released_drag_id(),
                ReleasedDrag {
                    paths: dragged.paths.clone(),
                    position,
                    pass,
                },
            );
        });
        ctx.request_repaint();
    }
    egui::DragAndDrop::clear_payload(ctx);
    ctx.data_mut(|data| data.remove::<DropHover>(drop_hover_id()));
    let folder = target?;
    if dragged
        .paths
        .iter()
        .all(|path| path.parent() == Some(folder.as_path()))
    {
        return None;
    }
    if dragged.paths.len() > 1 {
        Some(FileAction::MoveManyInto {
            sources: dragged.paths.clone(),
            folder,
        })
    } else {
        Some(FileAction::MoveInto {
            source: dragged.path.clone(),
            folder,
        })
    }
}

#[derive(Default)]
pub struct Tree {
    folders: BTreeMap<String, Tree>,
    files: Vec<PathBuf>,
    /// Na raiz, o resumo dos caminhos de onde a árvore foi montada (ver `is_current`).
    key: u64,
}

pub fn file_row(ui: &mut egui::Ui, path: &Path, title: &str, selected: bool) -> egui::Response {
    indented_row(ui, path, title, selected, 0.0)
}

/// How far a board's row is pushed in under its note.
const CHILD_INDENT: f32 = 18.0;

/// True when `path` is the board `X.canvas` and `previous` is its note `X.md`: the explorer shows
/// the board as an indented item right under the note instead of a loose row.
fn is_paired_board(path: &Path, previous: Option<&Path>) -> bool {
    rustidian::canvas::is_canvas(path)
        && previous.is_some_and(|note| note == rustidian::board_note::note_of(path))
}

fn indented_row(
    ui: &mut egui::Ui,
    path: &Path,
    title: &str,
    selected: bool,
    indent: f32,
) -> egui::Response {
    let (_, outer) = ui.allocate_space(egui::vec2(ui.available_width(), 31.0));
    let mut rect = outer.shrink2(egui::vec2(0.0, 1.0));
    rect.max.x -= 6.0;
    let response = ui.interact(rect, ui.make_persistent_id(path), egui::Sense::click());
    paint_row(
        ui,
        ui.painter(),
        rect,
        title,
        selected,
        response.hovered(),
        indent,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), title));
    response
}

/// U27B G1: o pedaço do fim que o corte não perde: a extensão e o número que a precede.
fn fim_que_fica(chars: &[char]) -> usize {
    let extensao = chars
        .iter()
        .rposition(|c| *c == '.')
        .filter(|ponto| {
            let resto = &chars[ponto + 1..];
            *ponto > 0
                && (1..=6).contains(&resto.len())
                && resto.iter().all(|c| c.is_alphanumeric())
        })
        .unwrap_or(chars.len());
    let mut inicio = extensao;
    while inicio > 0 && (chars[inicio - 1].is_ascii_digit() || "-_.() ".contains(chars[inicio - 1]))
    {
        inicio -= 1;
    }
    // Só conta como número se há dígito; os separadores soltos no começo não entram.
    let numero = chars[inicio..extensao]
        .iter()
        .position(|c| c.is_ascii_digit() || *c == '(')
        .map_or(extensao, |i| inicio + i);
    chars.len() - numero
}

/// Se `chars[i]` faz parte do caractere anterior: acento combinante (nomes em NFD), seletor de
/// variação, ou a emenda de um emoji composto (o U+200D e o que vem depois dele).
fn gruda_no_anterior(chars: &[char], i: usize) -> bool {
    i > 0
        && i < chars.len()
        && (matches!(
            chars[i],
            '\u{300}'..='\u{36f}'
                | '\u{1ab0}'..='\u{1aff}'
                | '\u{1dc0}'..='\u{1dff}'
                | '\u{20d0}'..='\u{20ff}'
                | '\u{fe20}'..='\u{fe2f}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{200d}'
        ) || chars[i - 1] == '\u{200d}')
}

/// U27B G1: o nome com no máximo `max` caracteres: começo + "…" + fim. Nunca corta entre uma
/// letra e o que gruda nela; nesse caso o resultado pode ficar menor que `max`.
pub fn cortar_no_meio(nome: &str, max: usize) -> Cow<'_, str> {
    let chars: Vec<char> = nome.chars().collect();
    if chars.len() <= max {
        return Cow::Borrowed(nome);
    }
    if max <= 1 {
        return Cow::Borrowed("…");
    }
    let ficam = max - 1;
    // O começo guarda ao menos um caractere quando há lugar para os dois lados.
    let fim = (ficam * 2 / 5)
        .max(1)
        .max(fim_que_fica(&chars))
        .min(ficam.saturating_sub(1).max(1));
    // O fim recua até o começo do caractere; se não couber, avança.
    let mut inicio = chars.len() - fim;
    while gruda_no_anterior(&chars, inicio) {
        inicio -= 1;
    }
    if chars.len() - inicio > fim && chars.len() - inicio >= ficam {
        inicio = chars.len() - fim;
        while gruda_no_anterior(&chars, inicio) {
            inicio += 1;
        }
    }
    let mut comeco = ficam - (chars.len() - inicio);
    while gruda_no_anterior(&chars, comeco) {
        comeco -= 1;
    }
    let mut curto: String = chars[..comeco].iter().collect();
    curto.push('…');
    curto.extend(&chars[inicio..]);
    Cow::Owned(curto)
}

/// O corte no meio com o maior número de caracteres que ainda `cabe` na linha.
fn caber_no_meio(nome: &str, cabe: impl Fn(&str) -> bool) -> Cow<'_, str> {
    if cabe(nome) {
        return Cow::Borrowed(nome);
    }
    let (mut menor, mut maior) = (1, nome.chars().count().saturating_sub(1).max(1));
    while menor < maior {
        let meio = menor + (maior - menor).div_ceil(2);
        if cabe(&cortar_no_meio(nome, meio)) {
            menor = meio;
        } else {
            maior = meio - 1;
        }
    }
    cortar_no_meio(nome, menor)
}

/// An explorer row's frame and title; the dragged row's ghost reuses it.
fn paint_row(
    ui: &egui::Ui,
    painter: &egui::Painter,
    rect: egui::Rect,
    title: &str,
    selected: bool,
    hovered: bool,
    indent: f32,
) {
    if selected || hovered {
        let fill = if hovered {
            theme::hover_fill(ui)
        } else if selected {
            theme::interactive(ui).gamma_multiply(0.16)
        } else {
            theme::hover_fill(ui)
        };
        painter.rect_filled(rect, 7, fill);
    }
    let color = if selected || hovered {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let available = (rect.width() - 18.0 - indent).max(1.0);
    let font = if selected {
        FontId::new(13.0, egui::FontFamily::Name("semibold".into()))
    } else {
        FontId::proportional(13.0)
    };
    let shown = caber_no_meio(title, |text| {
        painter
            .layout_no_wrap(text.to_owned(), font.clone(), color)
            .size()
            .x
            <= available
    });
    let title_text = RichText::new(shown.as_ref()).size(13.0).color(color);
    let text = egui::WidgetText::from(if selected {
        title_text.font(font.clone())
    } else {
        title_text
    });
    let galley = text.into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        available,
        FontId::proportional(13.0),
    );
    let position = egui::pos2(
        rect.left() + 9.0 + indent,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(position, galley, color);
    if selected {
        painter.line_segment(
            [
                rect.left_top() + egui::vec2(1.5, 3.0),
                rect.left_bottom() + egui::vec2(1.5, -3.0),
            ],
            Stroke::new(3.0, theme::interactive(ui)),
        );
    }
}

impl Tree {
    /// Tudo o que a árvore lê do cofre.
    fn listing_key(vault: &Vault) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        vault.folders.hash(&mut hash);
        vault.notes.len().hash(&mut hash);
        for note in &vault.notes {
            note.path.hash(&mut hash);
        }
        vault.attachments.hash(&mut hash);
        hash.finish()
    }

    /// A árvore montada ainda é a deste cofre.
    pub fn is_current(&self, vault: &Vault) -> bool {
        self.key == Self::listing_key(vault)
    }

    pub fn from_vault(vault: &Vault) -> Self {
        let mut tree = Self {
            key: Self::listing_key(vault),
            ..Self::default()
        };
        for folder in &vault.folders {
            let mut branch = &mut tree;
            for part in folder.components() {
                branch = branch
                    .folders
                    .entry(part.as_os_str().to_string_lossy().into_owned())
                    .or_default();
            }
        }
        for path in vault
            .notes
            .iter()
            .map(|note| &note.path)
            .chain(vault.attachments.iter())
        {
            let mut branch = &mut tree;
            if let Some(parent) = path.parent() {
                for part in parent.components() {
                    branch = branch
                        .folders
                        .entry(part.as_os_str().to_string_lossy().into_owned())
                        .or_default();
                }
            }
            branch.files.push(path.clone());
        }
        tree.pair_boards();
        tree
    }

    /// Puts each board `X.canvas` right after its note `X.md` (same folder), where the explorer
    /// draws it indented under the note. A board without a note keeps its place.
    fn pair_boards(&mut self) {
        let files = std::mem::take(&mut self.files);
        let (boards, mut rest): (Vec<PathBuf>, Vec<PathBuf>) =
            files.iter().cloned().partition(|path| {
                rustidian::canvas::is_canvas(path)
                    && files.contains(&rustidian::board_note::note_of(path))
            });
        for board in boards {
            let note = rustidian::board_note::note_of(&board);
            if let Some(index) = rest.iter().position(|path| *path == note) {
                rest.insert(index + 1, board);
            }
        }
        self.files = rest;
        for folder in self.folders.values_mut() {
            folder.pair_boards();
        }
    }

    /// The files in the order the explorer draws them. Reversed, a note still comes before its
    /// board: the pairs flip, not the rows inside a pair.
    fn ordered(&self, reverse: bool) -> Vec<&PathBuf> {
        if !reverse {
            return self.files.iter().collect();
        }
        // This runs at every frame, so the groups are cut from the list instead of collected.
        let mut ordered = Vec::with_capacity(self.files.len());
        let mut end = self.files.len();
        while end > 0 {
            let mut start = end - 1;
            while start > 0 && is_paired_board(&self.files[start], Some(&self.files[start - 1])) {
                start -= 1;
            }
            ordered.extend(&self.files[start..end]);
            end = start;
        }
        ordered
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &self,
        ui: &mut egui::Ui,
        prefix: &str,
        active: Option<&Path>,
        reverse: bool,
        collapse_epoch: u64,
        reveal_folder: Option<&Path>,
        visible_files: &mut Option<Vec<PathBuf>>,
        drop_folder: &mut Option<PathBuf>,
    ) -> (Option<FileAction>, bool) {
        let root = prefix.is_empty();
        if root {
            selection::begin(ui.ctx(), active);
        }
        let mut open = None;
        let mut revealed = false;
        // During a drag the deepest folder under the pointer is the drop target, and the
        // one the drag rested on last frame keeps its name lit and opens after a pause.
        let dragging = egui::DragAndDrop::payload::<Dragged>(ui.ctx());
        let resting = dragging.as_ref().and_then(|_| {
            ui.ctx()
                .data(|data| data.get_temp::<DropHover>(drop_hover_id()))
        });
        let now = ui.input(|input| input.time);
        let folders: Box<dyn Iterator<Item = (&String, &Tree)>> = if reverse {
            Box::new(self.folders.iter().rev())
        } else {
            Box::new(self.folders.iter())
        };
        for (name, folder) in folders {
            let id = format!("{prefix}/{name}");
            let entry = Path::new(id.trim_start_matches('/'));
            let persistent = ui.make_persistent_id(&id);
            let selection_len = selection::record(ui.ctx(), [entry]);
            let (selection_changed, collapse) = ui.ctx().data_mut(|data| {
                let key = persistent.with("collapse");
                let collapse = data
                    .get_temp::<u64>(key)
                    .is_some_and(|previous| previous != collapse_epoch);
                data.insert_temp(key, collapse_epoch);
                let previous =
                    data.get_temp_mut_or_default::<Option<PathBuf>>(persistent.with("active"));
                let changed = previous.as_deref() != active;
                *previous = active.map(Path::to_owned);
                (changed, collapse)
            });
            let resting_since = resting
                .as_ref()
                .filter(|resting| resting.folder.as_path() == entry)
                .map(|resting| resting.since);
            let reveal =
                if reveal_folder.is_some_and(|path| path.starts_with(id.trim_start_matches('/'))) {
                    Some(true)
                } else if collapse {
                    Some(false)
                } else if resting_since.is_some_and(|since| now - since >= EXPAND_AFTER) {
                    Some(true)
                } else {
                    (selection_changed
                        && active.is_some_and(|path| path.starts_with(id.trim_start_matches('/'))))
                    .then_some(true)
                };
            let framed = ui.visuals().collapsing_header_frame;
            let idle_fill = ui.visuals().widgets.inactive.bg_fill;
            let idle_stroke = ui.visuals().widgets.inactive.bg_stroke;
            let pressed_stroke = ui.visuals().widgets.active.bg_stroke;
            ui.visuals_mut().collapsing_header_frame = true;
            ui.visuals_mut().widgets.inactive.bg_fill = if selection::contains(ui.ctx(), entry) {
                ui.visuals().selection.bg_fill
            } else {
                Color32::TRANSPARENT
            };
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
            if dragging.is_some() {
                // The dragged folder looks pressed, without the keyboard-focus outline.
                ui.visuals_mut().widgets.active.bg_stroke = Stroke::NONE;
            }
            let hovered = ui.is_enabled()
                && (resting_since.is_some()
                    || ui.rect_contains_pointer(egui::Rect::from_min_size(
                        ui.cursor().min,
                        egui::vec2(ui.available_width(), 31.0),
                    )));
            let first_child = visible_files.as_ref().map_or(0, Vec::len);
            let highlight = dragging
                .is_some()
                .then(|| ui.painter().add(egui::Shape::Noop));
            let was_open = reveal.unwrap_or_else(|| {
                egui::collapsing_header::CollapsingState::load(ui.ctx(), persistent)
                    .is_some_and(|state| state.is_open())
            });
            let header = egui::CollapsingHeader::new(
                RichText::new(name)
                    .size(13.0)
                    .line_height(Some(16.9))
                    .color(if hovered {
                        ui.visuals().text_color()
                    } else {
                        ui.visuals().weak_text_color()
                    }),
            )
            .id_salt(&id)
            .open(reveal)
            .icon(theme::disclosure)
            .default_open(false)
            .show(ui, |ui| {
                let (action, visible) = folder.show(
                    ui,
                    &id,
                    active,
                    reverse,
                    collapse_epoch,
                    reveal_folder,
                    visible_files,
                    drop_folder,
                );
                if action.is_some() {
                    open = action;
                }
                revealed |= visible;
            });
            if selection::row(ui, &header.header_response, entry)
                && let Some(mut state) =
                    egui::collapsing_header::CollapsingState::load(ui.ctx(), persistent)
            {
                state.set_open(was_open);
                state.store(ui.ctx());
                ui.ctx().request_repaint();
            }
            start_drag(&header.header_response, entry, name);
            note_row_focus(ui, &header.header_response);
            if let (Some(source), Some(slot)) = (&dragging, highlight) {
                let block = header
                    .body_response
                    .as_ref()
                    .map_or(header.header_response.rect, |body| {
                        header.header_response.rect.union(body.rect)
                    });
                if drop_folder.is_none() && ui.rect_contains_pointer(block) {
                    *drop_folder = Some(entry.to_owned());
                    if !entry.starts_with(&source.path) {
                        paint_drop_target(ui, slot, block, entry);
                    }
                }
            }
            if egui::collapsing_header::CollapsingState::load(ui.ctx(), persistent)
                .is_some_and(|state| !state.is_open())
                && let Some(paths) = visible_files.as_mut()
            {
                paths.truncate(first_child);
            }
            if egui::collapsing_header::CollapsingState::load(ui.ctx(), persistent)
                .is_some_and(|state| !state.is_open())
            {
                selection::truncate(ui.ctx(), selection_len);
            }
            ui.visuals_mut().collapsing_header_frame = framed;
            ui.visuals_mut().widgets.inactive.bg_fill = idle_fill;
            ui.visuals_mut().widgets.inactive.bg_stroke = idle_stroke;
            ui.visuals_mut().widgets.active.bg_stroke = pressed_stroke;
            header.header_response.context_menu(|ui| {
                theme::menu_style(ui);
                let path = PathBuf::from(id.trim_start_matches('/'));
                if selection::menu(ui, &mut open) {
                    clipboard_menu(ui, &selection::roots(ui.ctx()), &path, &mut open);
                    return;
                }
                creation_menu(ui, &path, &mut open);
                copy_menu(ui, &path, &mut open);
                clipboard_menu(ui, std::slice::from_ref(&path), &path, &mut open);
                reveal_menu(ui, &path, &mut open);
                ui.separator();
                let response = ui.button("Renomear ou mover…");
                crate::ui_probe::record(
                    ui.ctx(),
                    format!("folder-rename:{}", path.display()),
                    response.rect,
                );
                if response.clicked() {
                    open = Some(FileAction::Rename(path.clone()));
                    ui.close();
                }
                let (delete, activated) = theme::delete_menu_item(ui, "Delete");
                crate::ui_probe::record(
                    ui.ctx(),
                    format!("folder-delete:{}", path.display()),
                    delete.rect,
                );
                if activated {
                    open = Some(FileAction::Trash(path));
                    ui.close();
                }
            });
            if reveal_folder == Some(Path::new(id.trim_start_matches('/'))) {
                let rect = header.header_response.rect;
                if rect.top() >= ui.clip_rect().top() && rect.bottom() <= ui.clip_rect().bottom() {
                    revealed = true;
                } else {
                    ui.scroll_to_rect(rect, Some(egui::Align::Center));
                    ui.ctx().request_repaint();
                }
            }
            crate::ui_probe::record(
                ui.ctx(),
                format!("folder:{}", id.trim_start_matches('/')),
                header.header_response.rect,
            );
        }
        let files = self.ordered(reverse);
        selection::record(ui.ctx(), files.iter().map(|path| path.as_path()));
        let row_height = 31.0 + ui.spacing().item_spacing.y;
        let top = ui.cursor().top();
        let first = (((ui.clip_rect().top() - top) / row_height).floor().max(0.0) as usize)
            .min(files.len())
            .saturating_sub(1);
        let last = ((((ui.clip_rect().bottom() - top) / row_height)
            .ceil()
            .max(0.0) as usize)
            .saturating_add(1))
        .clamp(first, files.len());
        if let Some(paths) = visible_files.as_mut() {
            paths.extend(files.iter().map(|path| (*path).clone()));
        }
        if let Some(target) = pending_reveal(ui.ctx())
            && let Some(slot) = files.iter().position(|path| **path == target)
        {
            reveal_note_row(
                ui,
                &target,
                egui::Rect::from_min_size(
                    egui::pos2(ui.cursor().left(), top + slot as f32 * row_height),
                    egui::vec2(ui.available_width(), 31.0),
                ),
            );
        }
        ui.add_space(first as f32 * row_height);
        for slot in first..last {
            let path = files[slot];
            let paired = is_paired_board(path, slot.checked_sub(1).map(|i| files[i].as_path()));
            // A board under its note is "Quadro", pushed in; the note above names it.
            let title = if paired {
                "Quadro".to_owned()
            } else {
                rustidian::vault::file_title(path)
            };
            let selected = selection::contains(ui.ctx(), path);
            let indent = if paired { CHILD_INDENT } else { 0.0 };
            let response = indented_row(ui, path, &title, selected, indent);
            let selection_click = selection::row(ui, &response, path);
            let drag_title = rustidian::vault::file_title(path);
            start_drag(&response, path, &drag_title);
            note_row_focus(ui, &response);
            crate::ui_probe::record(ui.ctx(), format!("file:{}", path.display()), response.rect);
            let response = response.on_hover_text(path.display().to_string());
            response.context_menu(|ui| {
                theme::menu_style(ui);
                let folder = path.parent().unwrap_or_else(|| Path::new(""));
                if selection::menu(ui, &mut open) {
                    clipboard_menu(ui, &selection::roots(ui.ctx()), folder, &mut open);
                    return;
                }
                if theme::menu_item(ui, theme::Icon::NewTab, "Open in new tab").clicked() {
                    open = Some(FileAction::OpenInNewTab(path.clone()));
                    ui.close();
                }
                if theme::menu_item(ui, theme::Icon::Split, "Abrir no outro painel").clicked() {
                    open = Some(FileAction::OpenInOtherPane(path.clone()));
                    ui.close();
                }
                ui.separator();
                copy_menu(ui, path, &mut open);
                if theme::menu_item(ui, theme::Icon::Files, "Move file to...").clicked() {
                    open = Some(FileAction::Move(path.clone()));
                    ui.close();
                }
                clipboard_menu(ui, std::slice::from_ref(path), folder, &mut open);
                let bookmark = theme::menu_item(ui, theme::Icon::Bookmark, "Bookmark…");
                crate::ui_probe::record(
                    ui.ctx(),
                    format!("file-bookmark:{}", path.display()),
                    bookmark.rect,
                );
                if bookmark.clicked() {
                    open = Some(FileAction::Bookmark(path.clone()));
                    ui.close();
                }
                reveal_menu(ui, path, &mut open);
                if theme::menu_item(ui, theme::Icon::Copy, "Copy path").clicked() {
                    open = Some(FileAction::CopyPath(path.clone()));
                    ui.close();
                }
                ui.separator();
                if theme::menu_item(ui, theme::Icon::Edit, "Rename…").clicked() {
                    open = Some(FileAction::Rename(path.clone()));
                    ui.close();
                }
                if theme::delete_menu_item(ui, "Delete").1 {
                    open = Some(FileAction::Trash(path.clone()));
                    ui.close();
                }
            });
            if response.clicked() && !selection_click {
                open = Some(FileAction::Open(path.clone()));
            }
        }
        ui.add_space((files.len() - last) as f32 * row_height);
        if root && let Some(action) = selection::finish(ui) {
            open = Some(action);
        }
        (open, revealed)
    }
}

#[cfg(test)]
mod tests {
    use super::{caber_no_meio, copy_into, cortar_no_meio, paste_target};
    use eframe::egui;
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    #[test]
    fn colar_copia_numera_em_vez_de_sobrescrever() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path();
        fs::create_dir(root.join("Destino")).unwrap();
        fs::write(root.join("Plano.md"), "novo").unwrap();
        fs::write(root.join("Destino/Plano.md"), "antigo").unwrap();
        let source = Path::new("Plano.md");
        for (folder, expected) in [
            ("Destino", "Destino/Plano 1.md"),
            ("Destino", "Destino/Plano 2.md"),
            ("", "Plano 1.md"),
        ] {
            let copy = copy_into(root, source, Path::new(folder)).unwrap();
            assert_eq!(copy, Path::new(expected));
            assert_eq!(fs::read_to_string(root.join(copy)).unwrap(), "novo");
        }
        assert_eq!(
            fs::read_to_string(root.join("Destino/Plano.md")).unwrap(),
            "antigo"
        );
        // Nada do nome escondido sobra.
        assert_eq!(fs::read_dir(root.join("Destino")).unwrap().count(), 3);
    }

    #[test]
    fn colar_pasta_copia_tudo_e_recusa_dentro_dela_mesma() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path();
        fs::create_dir_all(root.join("v1.0/Sub")).unwrap();
        fs::write(root.join("v1.0/Sub/Nota.md"), "conteúdo").unwrap();
        let source = Path::new("v1.0");
        for inside in ["v1.0", "v1.0/Sub"] {
            let error = copy_into(root, source, Path::new(inside)).unwrap_err();
            assert!(error.contains("dentro dela mesma"), "{error}");
        }
        assert_eq!(fs::read_dir(root.join("v1.0")).unwrap().count(), 1);
        // O ponto do nome da pasta não é extensão.
        let copy = copy_into(root, source, Path::new("")).unwrap();
        assert_eq!(copy, Path::new("v1.0 1"));
        assert_eq!(
            fs::read_to_string(root.join("v1.0 1/Sub/Nota.md")).unwrap(),
            "conteúdo"
        );
        assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    }

    #[test]
    fn colar_recusa_caminho_fora_do_cofre() {
        let base = tempfile::tempdir().unwrap();
        fs::write(base.path().join("Nota.md"), "x").unwrap();
        let note = Path::new("Nota.md");
        assert!(copy_into(base.path(), note, Path::new("..")).is_err());
        assert!(copy_into(base.path(), Path::new("../Nota.md"), Path::new("")).is_err());
        assert!(copy_into(base.path(), note, base.path()).is_err());
    }

    #[test]
    fn a_ordem_invertida_mantem_o_quadro_logo_depois_da_nota() {
        let tree = super::Tree {
            files: ["a.md", "a.canvas", "b.md", "c.canvas", "d.md", "d.canvas"]
                .map(PathBuf::from)
                .to_vec(),
            ..Default::default()
        };
        let names = |reverse| {
            tree.ordered(reverse)
                .into_iter()
                .map(|path| path.to_str().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(false),
            ["a.md", "a.canvas", "b.md", "c.canvas", "d.md", "d.canvas"]
        );
        assert_eq!(
            names(true),
            ["d.md", "d.canvas", "c.canvas", "b.md", "a.md", "a.canvas"]
        );
    }

    #[test]
    fn o_destino_do_ctrl_v_vem_da_selecao() {
        let folders = [PathBuf::from("A"), PathBuf::from("A/B")];
        let target = |selected: &[&str]| {
            paste_target(
                &folders,
                &selected.iter().map(PathBuf::from).collect::<Vec<_>>(),
            )
        };
        assert_eq!(target(&[]), Path::new(""));
        assert_eq!(target(&["A/B"]), Path::new("A/B"));
        assert_eq!(target(&["A/B/Nota.md"]), Path::new("A/B"));
        assert_eq!(target(&["Nota.md"]), Path::new(""));
        assert_eq!(target(&["A/B", "A/Nota.md"]), Path::new("A"));
    }

    #[test]
    fn a_reveal_lapses_after_a_second_and_cancelling_drops_it() {
        let ctx = egui::Context::default();
        let at = |time: f64| {
            ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |_| {},
            )
            .drop_without_applying_deltas();
        };
        let note = Path::new("Folder/Note.md");
        at(1.0);
        super::reveal(&ctx, note);
        at(1.9);
        assert_eq!(super::pending_reveal(&ctx).as_deref(), Some(note));
        at(2.1);
        assert_eq!(super::pending_reveal(&ctx), None);
        super::reveal(&ctx, note);
        super::cancel_reveal(&ctx);
        assert_eq!(super::pending_reveal(&ctx), None);
    }

    #[test]
    fn nome_longo_e_cortado_no_meio_sem_perder_o_final() {
        assert_eq!(cortar_no_meio("curto", 10), "curto");
        let curto = cortar_no_meio("Reunião de planejamento da área 2026-12-27.png", 24);
        assert_eq!(curto.chars().count(), 24);
        assert!(curto.starts_with("Reunião"), "{curto}");
        assert!(curto.ends_with("…2026-12-27.png"), "{curto}");
        let acentos = cortar_no_meio("ááááááááááéééééééééé", 7);
        assert_eq!(acentos, "áááá…éé");
        assert_eq!(cortar_no_meio("abcdef", 1), "…");
        assert_eq!(cortar_no_meio("abcdef", 2), "…f");
        assert_eq!(cortar_no_meio("abcdef", 3), "a…f");
        let cabe = caber_no_meio("Relatório trimestral de vendas 12", |s| {
            s.chars().count() <= 15
        });
        assert_eq!(cabe.chars().count(), 15);
        assert!(cabe.ends_with("12"), "{cabe}");
    }
}
