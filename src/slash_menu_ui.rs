//! Item 15: o menu "/" de blocos. Ao digitar `/` no começo de uma linha vazia (ou só de recuo)
//! abre, logo abaixo da barra, a lista de blocos (títulos, listas, tarefa, citação, código,
//! tabela, linha divisória e callout). O que se digita depois da barra filtra a lista, sem
//! diferenciar maiúsculas nem acentos.
//!
//! Este módulo guarda o estado (qual item está escolhido, se o Esc fechou) e desenha o popup; as
//! teclas (↑ ↓ Enter Tab Esc) e a edição do texto ficam no editor (`editor_ui`), pelo mesmo
//! caminho do autocompletar do `[[`. O que a barra vira é `rustidian::editor::apply_slash`: tudo
//! que ela escreve é Markdown que o Obsidian já entende.

use crate::theme;
use eframe::egui::{self, Align2, FontId, Id, Order, Pos2, Rect, RichText, Sense, pos2, vec2};
use rustidian::editor::{SlashItem, SlashQuery, slash_items, slash_query};
use std::path::Path;

/// Largura do popup e altura de cada linha.
const WIDTH: f32 = 260.0;
const ROW: f32 = 30.0;
/// Folga entre a linha do cursor e o popup.
const GAP: f32 = 4.0;

/// O menu como está agora: a barra no texto e os itens que o filtro deixou.
pub struct Open {
    pub query: SlashQuery,
    pub items: Vec<SlashItem>,
}

#[derive(Default)]
pub struct SlashMenu {
    /// A barra a que o estado se refere (nota e posição). Esc fecha o menu desta barra até ela sair.
    key: String,
    /// O filtro do quadro anterior: ao mudar, a escolha volta ao primeiro item.
    filter: String,
    selected: usize,
    dismissed: bool,
    /// A escolha mudou (setas ou filtro): o próximo desenho rola até o item escolhido.
    scroll_to_selected: bool,
}

impl SlashMenu {
    /// Casa o estado com o texto e o cursor (em caracteres). `None` se não há menu: sem barra no
    /// começo da linha, o Esc fechou, ou o filtro não deixou nenhum item.
    pub fn sync(&mut self, path: &Path, text: &str, cursor: usize) -> Option<Open> {
        let Some(query) = slash_query(text, cursor) else {
            self.key.clear();
            self.filter.clear();
            self.selected = 0;
            self.dismissed = false;
            return None;
        };
        let key = format!("{}:{}", path.display(), query.range.start);
        if self.key != key {
            self.key = key;
            self.filter.clear();
            self.selected = 0;
            self.dismissed = false;
        }
        if self.filter != query.filter {
            self.filter.clone_from(&query.filter);
            self.selected = 0;
            self.scroll_to_selected = true;
        }
        if self.dismissed {
            return None;
        }
        let items = slash_items(&query.filter);
        if items.is_empty() {
            return None;
        }
        self.selected = self.selected.min(items.len() - 1);
        Some(Open { query, items })
    }

    /// Esc: fecha o menu e deixa a barra no texto.
    pub fn dismiss(&mut self) {
        self.dismissed = true;
    }

    /// ↓ ou ↑: o item da vez, sem dar a volta.
    pub fn step(&mut self, down: bool, open: &Open) {
        self.selected = if down {
            (self.selected + 1).min(open.items.len() - 1)
        } else {
            self.selected.saturating_sub(1)
        };
        self.scroll_to_selected = true;
    }

    /// O item que o Enter aplica.
    pub fn selected(&self, open: &Open) -> SlashItem {
        open.items[self.selected.min(open.items.len() - 1)]
    }

    /// Desenha o popup junto de `anchor` (o retângulo da linha do cursor, na tela) e devolve o item
    /// em que se clicou e o retângulo do popup (o editor o guarda para o clique não derrubar o
    /// menu). O popup fica sempre dentro da área visível do editor e nunca cobre a linha do
    /// cursor: ver `place`.
    pub fn show(
        &mut self,
        ui: &egui::Ui,
        id: Id,
        open: &Open,
        anchor: Rect,
    ) -> (Option<SlashItem>, Rect) {
        let area = ui.clip_rect().intersect(ui.ctx().content_rect());
        let placement = place(area, anchor, open.items.len());
        probe(ui, "slash-area", area);
        probe(ui, "slash-anchor", anchor);
        let mut chosen = None;
        let popup = egui::Area::new(id.with("slash-menu"))
            .order(Order::Foreground)
            .pivot(if placement.below {
                Align2::LEFT_TOP
            } else {
                Align2::LEFT_BOTTOM
            })
            .fixed_pos(placement.position)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(WIDTH);
                    // Linhas coladas: a altura da lista é `items * ROW`.
                    ui.spacing_mut().item_spacing.y = 0.0;
                    egui::ScrollArea::vertical()
                        .max_height(placement.list_height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (index, item) in open.items.iter().enumerate() {
                                let response = row(ui, *item, index == self.selected);
                                probe(ui, &format!("slash-menu:{}", key(*item)), response.rect);
                                if index == self.selected && self.scroll_to_selected {
                                    // O item escolhido com as setas não sai da parte visível.
                                    response.scroll_to_me(None);
                                }
                                if response.clicked() {
                                    chosen = Some(*item);
                                }
                            }
                        });
                    ui.add_space(theme::space::XS);
                    ui.label(
                        RichText::new("Enter: aplicar · Esc: fechar")
                            .size(11.0)
                            .weak(),
                    );
                });
            });
        self.scroll_to_selected = false;
        probe(ui, "slash-menu", popup.response.rect);
        (chosen, popup.response.rect)
    }
}

/// Onde o popup fica.
#[derive(Debug, PartialEq)]
struct Placement {
    /// Abre para baixo da linha do cursor (o canto de cima do popup em `position`); senão, para
    /// cima (o canto de baixo do popup em `position`).
    below: bool,
    position: Pos2,
    /// Altura máxima da lista: se os itens não cabem, ela rola.
    list_height: f32,
}

/// Margem do quadro e linha de dica, com folga: o que o popup gasta além da lista.
const CHROME: f32 = 44.0;

/// A regra: para baixo se a lista inteira cabe abaixo da linha do cursor; senão, para o lado com
/// mais espaço (dentro de `area`, a parte visível do editor). Em qualquer caso a altura fica
/// limitada ao espaço desse lado, e a lista rola.
fn place(area: Rect, anchor: Rect, items: usize) -> Placement {
    let natural = items as f32 * ROW;
    let space_below = area.bottom() - (anchor.bottom() + GAP);
    let space_above = anchor.top() - GAP - area.top();
    let below = natural + CHROME <= space_below || space_below >= space_above;
    let space = if below { space_below } else { space_above };
    let x = anchor
        .left()
        .min(area.right() - WIDTH - 8.0)
        .max(area.left());
    Placement {
        below,
        position: if below {
            pos2(x, anchor.bottom() + GAP)
        } else {
            pos2(x, anchor.top() - GAP)
        },
        list_height: natural.min((space - CHROME).max(ROW)),
    }
}

/// O nome do item nos testes de tela (`heading-1`, `bulleted-list`, `table`...).
fn key(item: SlashItem) -> String {
    item.english().to_lowercase().replace(' ', "-")
}

/// Uma linha do menu: o nome à esquerda e a marca Markdown em letra miúda à direita.
fn row(ui: &mut egui::Ui, item: SlashItem, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let label = item.label();
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            ui.is_enabled(),
            selected,
            label.to_owned(),
        )
    });
    if ui.is_rect_visible(rect) {
        let accent = theme::accent(ui);
        if selected {
            ui.painter()
                .rect_filled(rect, 4, accent.gamma_multiply(0.22));
        } else if response.hovered() || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 4, theme::hover_fill(ui));
        }
        ui.painter().text(
            pos2(rect.left() + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.0),
            if selected {
                accent
            } else {
                ui.visuals().text_color()
            },
        );
        ui.painter().text(
            pos2(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            item.hint(),
            FontId::monospace(11.5),
            ui.visuals().weak_text_color(),
        );
    }
    response
}

fn probe(ui: &egui::Ui, name: &str, rect: Rect) {
    if ui.is_sizing_pass() {
        return;
    }
    crate::ui_probe::record(ui.ctx(), name, rect);
    #[cfg(test)]
    test_record(ui.ctx(), name.to_owned(), rect);
}

#[cfg(test)]
type Registry = std::collections::HashMap<String, (u64, Rect)>;

#[cfg(test)]
fn registry_id() -> Id {
    Id::unique("slash-menu-test-registry")
}

#[cfg(test)]
fn test_record(ctx: &egui::Context, name: String, rect: Rect) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Registry>(registry_id())
            .insert(name, (frame, rect));
    });
}

/// Os retângulos registrados no último quadro (só os testes de tela olham).
#[cfg(test)]
pub fn test_rects(ctx: &egui::Context) -> std::collections::HashMap<String, Rect> {
    // O contador de quadros sobe ao fim de cada quadro: o último quadro desenhado é o anterior.
    let frame = ctx.cumulative_frame_nr().saturating_sub(1);
    ctx.data(|data| {
        data.get_temp::<Registry>(registry_id())
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, (at, _))| *at == frame)
            .map(|(name, (_, rect))| (name, rect))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_max(pos2(350.0, 110.0), pos2(1270.0, 770.0))
    }

    fn line(y: f32) -> Rect {
        Rect::from_min_size(pos2(380.0, y), vec2(8.0, 24.0))
    }

    #[test]
    fn abre_para_baixo_se_a_lista_inteira_cabe() {
        let placed = place(area(), line(200.0), 11);
        assert!(placed.below);
        assert_eq!(placed.position, pos2(380.0, 228.0));
        assert_eq!(placed.list_height, 11.0 * ROW);
    }

    #[test]
    fn sem_espaco_embaixo_abre_para_cima_se_ha_mais_espaco() {
        let placed = place(area(), line(700.0), 11);
        assert!(!placed.below);
        assert_eq!(placed.position, pos2(380.0, 696.0));
        assert_eq!(placed.list_height, 11.0 * ROW);
    }

    #[test]
    fn sem_espaco_dos_dois_lados_a_altura_e_limitada_e_a_lista_rola() {
        // Área de 250 px: o lado maior (acima, 118 px) limita a lista.
        let small = Rect::from_min_max(pos2(350.0, 110.0), pos2(1270.0, 360.0));
        let placed = place(small, line(230.0), 11);
        assert!(!placed.below);
        assert!(placed.list_height < 11.0 * ROW);
        assert!(placed.list_height + CHROME <= 230.0 - GAP - small.top() + ROW);
        // Perto do topo, o lado maior é o de baixo.
        let placed = place(small, line(112.0), 11);
        assert!(placed.below);
        assert!(placed.list_height + CHROME <= small.bottom() - (112.0 + 24.0 + GAP) + 0.1);
    }

    #[test]
    fn o_popup_nao_passa_da_borda_direita() {
        let placed = place(
            area(),
            Rect::from_min_size(pos2(1200.0, 200.0), vec2(8.0, 24.0)),
            3,
        );
        assert!(placed.position.x + WIDTH <= area().right());
    }
}
