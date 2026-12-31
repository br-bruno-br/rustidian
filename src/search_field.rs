//! O campo de busca do painel lateral: parece um campo mesmo parado, tem a lupa e o X de limpar, e
//! lembra as pesquisas feitas.

use crate::theme::{self, Icon, space};
use eframe::egui::{self, RichText, Stroke, TextEdit};
use rustidian::i18n::t;

/// Quantas pesquisas o histórico guarda.
pub const HISTORY_LIMIT: usize = 10;

/// Espaço de cada lado do texto: a lupa à esquerda, o X à direita.
const SIDE: f32 = 28.0;

/// A moldura de um campo que se vê sem o mouse em cima: fundo leve, borda, e a borda na cor de
/// destaque com o foco. `left` e `right` são o espaço até o texto.
fn frame(ui: &egui::Ui, id: egui::Id, left: f32, right: f32) -> egui::Frame {
    let visuals = ui.visuals();
    let stroke = if ui.memory(|memory| memory.has_focus(id)) {
        visuals.selection.stroke
    } else {
        visuals.widgets.noninteractive.bg_stroke
    };
    egui::Frame::NONE
        .fill(theme::hover_fill(ui))
        .stroke(Stroke::new(1.0, stroke.color))
        .corner_radius(6)
        .inner_margin(egui::Margin {
            left: left as i8,
            right: right as i8,
            top: space::XS as i8,
            bottom: space::XS as i8,
        })
}

/// Um campo comum do painel lateral, com a mesma moldura.
pub fn plain(
    ui: &mut egui::Ui,
    id: egui::Id,
    text: &mut String,
    hint: &'static str,
) -> egui::Response {
    let frame = frame(ui, id, space::S, space::S);
    ui.add(
        theme::text_field(TextEdit::singleline(text))
            .id(id)
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .frame(frame),
    )
}

/// O campo de busca. O X limpa o texto e deixa o cursor no campo; o que estava escrito vai para o
/// histórico.
pub fn show(
    ui: &mut egui::Ui,
    text: &mut String,
    history: &mut Vec<String>,
    hint: &'static str,
) -> egui::Response {
    let id = egui::Id::unique("sidebar-search");
    let frame = frame(ui, id, SIDE, SIDE);
    let mut field = ui.add(
        theme::text_field(TextEdit::singleline(text))
            .id(id)
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .frame(frame),
    );
    let slot = |x: f32| {
        egui::Rect::from_center_size(
            egui::pos2(x, field.rect.center().y),
            egui::Vec2::splat(14.0),
        )
    };
    let (left, right) = (
        slot(field.rect.left() + SIDE / 2.0),
        slot(field.rect.right() - SIDE / 2.0),
    );
    theme::icon_image(Icon::Search, ui.visuals().weak_text_color()).paint_at(ui, left);
    if field.lost_focus() {
        remember(history, text);
    }
    if !text.is_empty() && close(ui, id.with("clear"), right, t("Clear search")) {
        remember(history, text);
        text.clear();
        field.request_focus();
        field.mark_changed();
    }
    field
}

/// Um X pequeno em `icon`; clica-se num quadrado maior que ele.
fn close(ui: &egui::Ui, id: egui::Id, icon: egui::Rect, label: &str) -> bool {
    let area = icon.expand(5.0);
    let response = ui
        .interact(area, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::Default);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let color = if response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(area, 4, ui.visuals().widgets.active.weak_bg_fill);
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    theme::icon_image(Icon::Close, color).paint_at(ui, icon);
    let clicked = response.clicked();
    response.on_hover_text(label);
    clicked
}

/// Põe a pesquisa no topo do histórico, sem repetir (maiúsculas não contam). Uma letra só não
/// entra.
pub fn remember(history: &mut Vec<String>, text: &str) {
    let text = text.trim();
    if text.chars().count() < 2 {
        return;
    }
    let key = text.to_lowercase();
    history.retain(|item| item.to_lowercase() != key);
    history.insert(0, text.to_owned());
    history.truncate(HISTORY_LIMIT);
}

/// O histórico lido do arquivo de estado, com as mesmas regras de quem entra nele.
pub fn restore(saved: &[String]) -> Vec<String> {
    let mut history = Vec::new();
    for item in saved.iter().rev() {
        remember(&mut history, item);
    }
    history
}

/// As pesquisas recentes, para quando o campo está vazio. Devolve a escolhida.
pub fn recent(ui: &mut egui::Ui, history: &mut Vec<String>) -> Option<String> {
    let mut chosen = None;
    let mut removed = None;
    let mut clear = false;
    ui.horizontal(|ui| {
        ui.add_space(space::S);
        ui.label(RichText::new(t("Recent searches")).small().weak());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            clear = ui
                .add(egui::Button::new(RichText::new(t("Clear history")).small()).frame(false))
                .clicked();
        });
    });
    for (index, item) in history.iter().enumerate() {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), space::ROW),
            egui::Sense::hover(),
        );
        let id = ui.scope_id().with(("recent-search", index));
        let row = ui.interact(rect, id, egui::Sense::click());
        row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), item));
        if row.contains_pointer() || row.has_focus() {
            ui.painter().rect_filled(rect, 4, theme::hover_fill(ui));
        }
        let slot = |x: f32| {
            egui::Rect::from_center_size(egui::pos2(x, rect.center().y), egui::Vec2::splat(14.0))
        };
        let weak = ui.visuals().weak_text_color();
        theme::icon_image(Icon::Recovery, weak).paint_at(ui, slot(rect.left() + SIDE / 2.0));
        let galley = egui::WidgetText::from(RichText::new(item).size(14.0)).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            rect.width() - 2.0 * SIDE,
            egui::TextStyle::Body,
        );
        let at = egui::pos2(rect.left() + SIDE, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, ui.visuals().text_color());
        let label = t("Remove “{}” from the history").replace("{}", item);
        if close(
            ui,
            id.with("remove"),
            slot(rect.right() - SIDE / 2.0),
            &label,
        ) {
            removed = Some(index);
        } else if row.clicked() {
            chosen = Some(item.clone());
        }
    }
    if let Some(index) = removed {
        history.remove(index);
    }
    if clear {
        history.clear();
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_historico_nao_repete_e_tem_limite() {
        let mut history = Vec::new();
        for text in ["", " a ", "projeto", "tag:casa", " Projeto "] {
            remember(&mut history, text);
        }
        assert_eq!(history, ["Projeto", "tag:casa"]);
        for index in 0..20 {
            remember(&mut history, &format!("busca {index}"));
        }
        assert_eq!(history.len(), HISTORY_LIMIT);
        assert_eq!(history[0], "busca 19");
        assert_eq!(restore(&history), history, "volta na mesma ordem");
    }
}
