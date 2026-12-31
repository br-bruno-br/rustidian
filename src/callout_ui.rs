use eframe::egui;
use rustidian::callouts::{Callout, Kind};

const TITLE_GAP: f32 = 4.0;

/// Header width excludes the panel's left and right padding.
pub fn title_width(header_width: f32) -> f32 {
    (header_width - 18.0 - TITLE_GAP - 24.0).max(1.0)
}

pub fn color(ui: &egui::Ui, kind: Kind) -> egui::Color32 {
    // Installed Obsidian, Masih's appearance/snippets; measured 21 October 2026.
    let dark = ui.visuals().dark_mode;
    let (r, g, b) = match (kind, dark) {
        (Kind::Note | Kind::Info | Kind::Todo, true) => (2, 122, 255),
        (Kind::Note | Kind::Info | Kind::Todo, false) => (8, 109, 221),
        (Kind::Abstract | Kind::Tip, true) => (83, 223, 221),
        (Kind::Abstract | Kind::Tip, false) => (0, 191, 188),
        (Kind::Success, true) => (68, 207, 110),
        (Kind::Success, false) => (8, 185, 78),
        (Kind::Question | Kind::Warning, true) => (233, 151, 63),
        (Kind::Question | Kind::Warning, false) => (236, 117, 0),
        (Kind::Failure | Kind::Danger | Kind::Bug, true) => (251, 70, 76),
        (Kind::Failure | Kind::Danger | Kind::Bug, false) => (233, 49, 71),
        (Kind::Example, true) => (168, 130, 255),
        (Kind::Example, false) => (120, 82, 238),
        (Kind::Quote, _) => (158, 158, 158),
    };
    egui::Color32::from_rgb(r, g, b)
}

pub fn background(ui: &egui::Ui, kind: Kind) -> egui::Color32 {
    let color = color(ui, kind);
    egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26)
}

pub fn header(
    ui: &mut egui::Ui,
    model: &Callout,
    ordinal: usize,
    folded: bool,
) -> (egui::Response, Option<String>) {
    styled_header(ui, model, ordinal, folded, true)
}

/// O cabeçalho; sem `icon` (numa coluna) é só o título, na cor do texto.
pub fn styled_header(
    ui: &mut egui::Ui,
    model: &Callout,
    ordinal: usize,
    folded: bool,
    show_icon: bool,
) -> (egui::Response, Option<String>) {
    use crate::theme::Icon;
    let icon = match model.kind {
        Kind::Note => Icon::CalloutNote,
        Kind::Abstract => Icon::CalloutAbstract,
        Kind::Info => Icon::CalloutInfo,
        Kind::Todo => Icon::CalloutTodo,
        Kind::Tip => Icon::CalloutTip,
        Kind::Success => Icon::CalloutSuccess,
        Kind::Question => Icon::CalloutQuestion,
        Kind::Warning => Icon::CalloutWarning,
        Kind::Failure => Icon::CalloutFailure,
        Kind::Danger => Icon::CalloutDanger,
        Kind::Bug => Icon::CalloutBug,
        Kind::Example => Icon::CalloutExample,
        Kind::Quote => Icon::CalloutQuote,
    };
    let ink = if show_icon {
        color(ui, model.kind)
    } else {
        ui.visuals().strong_text_color()
    };
    let title = crate::preview::TableCell::new(&model.title);
    let mut hovered_link = None;
    let response = ui
        .horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = TITLE_GAP;
            let width = if show_icon {
                let width = title_width(ui.available_width());
                ui.add(crate::theme::icon_image(icon, ink));
                width
            } else {
                (ui.available_width() - TITLE_GAP - 16.0).max(1.0)
            };
            let galley = title.layout_color(ui, true, width, Some(ink));
            let response = ui.add(egui::Label::new(galley.clone()).sense(egui::Sense::hover()));
            title.paint(ui, &galley, response.rect.min);
            if let Some(pointer) = ui
                .ctx()
                .pointer_hover_pos()
                .filter(|pointer| response.rect.contains(*pointer))
            {
                let character = galley.cursor_from_pos(pointer - response.rect.min).index.0;
                if let Some(destination) = title.link_at(character) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    let (_, links) = crate::preview::prepare(&model.title);
                    hovered_link = Some(
                        links
                            .iter()
                            .find(|(id, _)| id == destination)
                            .map_or(destination, |(_, target)| target)
                            .to_owned(),
                    );
                }
            }
            if model.folded.is_some() {
                let (_, toggle) =
                    ui.allocate_exact_size(egui::vec2(16.0, 23.4), egui::Sense::hover());
                crate::theme::disclosure(ui, if folded { 0.0 } else { 1.0 }, &toggle);
            }
        })
        .response;
    let response = ui.interact(
        response.rect,
        ui.scope_id().with("header"),
        egui::Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &model.title));
    crate::ui_probe::record(ui.ctx(), format!("callout:{ordinal}"), response.rect);
    let link = crate::theme::link_clicked(&response)
        .then_some(hovered_link)
        .flatten();
    (response, link)
}

/// O cartão de um comentário preso a um trecho. Devolve `true` no clique em "Resolver".
pub fn comment_card(
    ui: &mut egui::Ui,
    number: usize,
    note: &rustidian::blocks::Note,
    today: &str,
    probe: &str,
) -> bool {
    let mut resolve = false;
    let ink = COMMENT;
    let frame = egui::Frame::NONE
        .fill(ui.visuals().code_bg_color)
        .corner_radius(7)
        .inner_margin(egui::Margin {
            left: 14,
            right: 10,
            top: 8,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing =
                egui::vec2(crate::theme::space::S, crate::theme::space::XS);
            let size = crate::theme::document_size(ui, 14.0);
            let author = if note.author.is_empty() {
                today.to_owned()
            } else {
                format!("{} · {today}", note.author)
            };
            ui.horizontal(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
                paint_badge(ui, rect.center(), size / 2.0, number);
                ui.add(egui::Label::new(egui::RichText::new(author).size(size).weak()).truncate());
            });
            if !note.text.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(&note.text).size(size)).wrap());
            }
            let link = ui.add(
                egui::Label::new(
                    egui::RichText::new(rustidian::i18n::t("Resolve"))
                        .size(size)
                        .color(crate::theme::accent(ui)),
                )
                .sense(egui::Sense::click()),
            );
            crate::ui_probe::record(ui.ctx(), format!("{probe}:resolve"), link.rect);
            resolve = link
                .clone()
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
                && !again(ui, link.rect);
        });
    let rect = frame.response.rect;
    ui.painter().rect_filled(
        egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())),
        1.0,
        ink,
    );
    crate::ui_probe::record(ui.ctx(), probe.to_owned(), rect);
    resolve
}

/// Ao resolver, o cartão de baixo sobe para o lugar do que saiu: um segundo clique no mesmo
/// lugar, logo em seguida, não vale para ele.
fn again(ui: &egui::Ui, rect: egui::Rect) -> bool {
    let id = egui::Id::unique("comment-resolved");
    let (now, at) = ui.input(|input| (input.time, input.pointer.interact_pos()));
    let last = ui.data(|data| data.get_temp::<(f64, egui::Pos2)>(id));
    if last.is_some_and(|(then, there)| now - then < 1.0 && rect.expand(4.0).contains(there)) {
        return true;
    }
    let at = at.unwrap_or_else(|| rect.center());
    ui.data_mut(|data| data.insert_temp(id, (now, at)));
    false
}

/// A cor do comentário: o trecho sublinhado, o número e a barra do cartão.
pub const COMMENT: egui::Color32 = egui::Color32::from_rgb(233, 138, 51);

/// O número redondo do comentário.
pub fn paint_badge(ui: &egui::Ui, center: egui::Pos2, radius: f32, number: usize) {
    ui.painter().circle_filled(center, radius, COMMENT);
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        number,
        egui::FontId::new(radius * 1.35, crate::theme::fonts::text("semibold")),
        egui::Color32::from_rgb(33, 24, 12),
    );
}
