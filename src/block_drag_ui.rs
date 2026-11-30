//! Item 19: arrastar blocos com o mouse, como no Notion. Ao passar o mouse sobre um bloco
//! (parágrafo, item de lista com os subitens, título, citação, código, tabela) aparece, na margem
//! à esquerda dele, uma alça "⋮⋮". Segurá-la e arrastar mostra uma linha-guia entre blocos; soltar
//! move o texto do bloco para lá (`rustidian::editor::move_block`), Esc ou soltar fora do editor
//! cancela. Perto da borda de cima ou de baixo a nota rola sozinha.
//!
//! Este módulo guarda o estado e desenha; quem muda o texto (e o desfazer) é o editor, que recebe
//! o `Move` do `Outcome`. A alça (10 por 16) nunca chega a menos de 8 pontos do texto: com a
//! margem larga cai à esquerda da seta de dobra; na de 24 pontos ocupa o lugar da seta, que some
//! enquanto a alça está lá (o clique ali ainda dobra: a alça só reage ao arrastar).
//!
//! Achar os blocos percorre o texto, então só se faz quando o mouse se mexe sobre a nota (e a
//! cada quadro do arrasto); com o mouse parado o resultado vale pela versão do texto.

use crate::theme;
use eframe::egui::{self, CursorIcon, Id, Key, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use rustidian::editor::{DragBlock, DragKind, drag_blocks, drag_slots, move_block};
use std::ops::Range;

/// O tamanho da alça: 10 de largura e 16 de altura (os seis pontos ocupam 8 por 12).
const HANDLE_HEIGHT: f32 = 16.0;
const HANDLE_WIDTH: f32 = 10.0;
/// O vão mínimo entre a alça e o texto.
const TEXT_GAP: f32 = 8.0;
/// Quanto à esquerda do texto vale como "ainda sobre o bloco" (a alça fica dentro disto).
const ZONE: f32 = 56.0;
/// Distância da borda em que a rolagem automática começa, e o passo máximo por quadro.
const EDGE: f32 = 44.0;
const SCROLL_STEP: f32 = 18.0;

/// Os blocos da nota na versão `version` do texto, com as faixas também em caracteres (é neles
/// que o layout do editor se acha).
struct Cache {
    tab: u64,
    version: u64,
    len: usize,
    blocks: Vec<DragBlock>,
    chars: Vec<Range<usize>>,
    /// Onde termina o último bloco, em caracteres.
    end_char: usize,
    /// Bytes de recuo de cada bloco (para a guia começar no marcador do item).
    indent_chars: Vec<usize>,
}

impl Cache {
    fn build(tab: u64, version: u64, text: &str) -> Self {
        let blocks = drag_blocks(text);
        let mut points: Vec<usize> = blocks
            .iter()
            .flat_map(|block| [block.range.start, block.range.end])
            .collect();
        points.sort_unstable();
        points.dedup();
        let mut table = Vec::with_capacity(points.len());
        let (mut byte, mut chars) = (0, 0);
        for point in points {
            chars += text[byte..point].chars().count();
            byte = point;
            table.push((point, chars));
        }
        let char_of = |byte: usize| {
            table
                .binary_search_by_key(&byte, |entry| entry.0)
                .map_or(0, |at| table[at].1)
        };
        let chars: Vec<Range<usize>> = blocks
            .iter()
            .map(|block| char_of(block.range.start)..char_of(block.range.end))
            .collect();
        let end_char = chars.iter().map(|range| range.end).max().unwrap_or(0);
        let indent_chars = blocks
            .iter()
            .map(|block| {
                text[block.range.start..]
                    .chars()
                    .take_while(|c| matches!(c, ' ' | '\t'))
                    .count()
            })
            .collect();
        Self {
            tab,
            version,
            len: text.len(),
            blocks,
            chars,
            end_char,
            indent_chars,
        }
    }

    /// O bloco mais fundo que contém o caractere `at`.
    fn block_at(&self, at: usize) -> Option<usize> {
        let after = self.chars.partition_point(|range| range.start <= at);
        for index in (0..after).rev() {
            if self.chars[index].end > at {
                return Some(index);
            }
            // Um bloco do nível de cima que não contém `at` encerra a busca: os anteriores
            // terminam antes dele.
            if !self.blocks[index].nested {
                break;
            }
        }
        None
    }
}

struct Active {
    from: usize,
    slot: Option<usize>,
}

/// O que o editor deve fazer: mover o bloco `from` para antes do bloco `slot`.
#[derive(Clone, Copy, Debug)]
pub struct Move {
    pub from: usize,
    pub slot: usize,
}

#[derive(Default)]
pub struct Outcome {
    pub drop: Option<Move>,
    /// O arrasto começou: o editor deve ficar com o foco (a alça fica fora do texto).
    pub refocus: bool,
}

/// O que o editor mostra ao módulo a cada quadro.
pub struct Input<'a> {
    pub tab: u64,
    pub text: &'a str,
    /// Muda quando o texto muda.
    pub version: u64,
    /// Só a nota em pré-visualização ao vivo, sem menu aberto.
    pub allowed: bool,
    /// O retângulo do texto na tela.
    pub area: Rect,
    /// A linha (na tela) do caractere: altura zero se a linha está dobrada.
    pub char_rect: &'a dyn Fn(usize) -> Rect,
    /// O caractere sob o ponto da tela.
    pub char_at: &'a dyn Fn(Pos2) -> usize,
    /// A seta de dobra do bloco que começa no caractere `.0`, com o marcador até o `.1`.
    pub fold_rect: &'a dyn Fn(usize, usize) -> Option<Rect>,
}

#[derive(Default)]
pub struct BlockDrag {
    cache: Option<Cache>,
    hover: Option<usize>,
    active: Option<Active>,
    /// Onde a alça ficou no último quadro: o mouse a caminho dela não a faz sumir.
    handle: Option<Rect>,
}

impl BlockDrag {
    /// Aplica o `Move` ao texto e devolve onde o bloco ficou (bytes). Os blocos têm de ser os do
    /// mesmo texto; se ele mudou, não faz nada.
    pub fn apply(&mut self, text: &mut String, drop: Move) -> Option<Range<usize>> {
        let cache = self.cache.take().filter(|cache| cache.len == text.len())?;
        move_block(text, &cache.blocks, drop.from, drop.slot)
    }

    fn reset(&mut self) {
        self.hover = None;
        self.handle = None;
        self.active = None;
    }

    pub fn show(&mut self, ui: &mut Ui, input: &Input<'_>) -> Outcome {
        let mut outcome = Outcome::default();
        ui.ctx()
            .data_mut(|data| data.insert_temp::<Option<Rect>>(cover_id(), None));
        let alt = ui.input(|state| state.modifiers.alt);
        if !input.allowed || (alt && self.active.is_none()) {
            self.reset();
            return outcome;
        }
        let (pointer, down, origin, moving) = ui.input(|state| {
            (
                state.pointer.hover_pos(),
                state.pointer.primary_down(),
                state.pointer.press_origin(),
                state.pointer.delta() != egui::Vec2::ZERO,
            )
        });
        let area = input.area;
        let clip = ui.clip_rect();
        let zone = Rect::from_min_max(
            pos2(area.left() - ZONE, area.top()),
            pos2(area.right(), area.bottom()),
        );
        let in_zone = pointer.is_some_and(|point| {
            zone.contains(point) && ui.ctx().layer_id_at(point) == Some(ui.layer_id())
        });
        let fresh = |cache: &Option<Cache>| {
            cache
                .as_ref()
                .is_some_and(|cache| cache.tab == input.tab && cache.version == input.version)
        };
        if !fresh(&self.cache) {
            // O texto mudou sob um arrasto: cancela. Fora dele só se refaz com o mouse andando
            // sobre a nota, para digitar numa nota grande não pagar a busca a cada tecla.
            self.active = None;
            self.hover = None;
            if moving && in_zone && !down {
                self.cache = Some(Cache::build(input.tab, input.version, input.text));
            }
        }
        if !fresh(&self.cache) {
            self.handle = None;
            return outcome;
        }
        let over_handle = self.handle.is_some_and(|rect| {
            pointer.is_some_and(|point| rect.contains(point))
                || down && origin.is_some_and(|point| rect.contains(point))
        });
        if self.active.is_none() && !over_handle {
            self.hover = if down || !in_zone {
                None
            } else {
                pointer.and_then(|point| {
                    let cache = self.cache.as_ref()?;
                    let text_point = pos2(point.x.max(area.left() + 1.0), point.y);
                    cache.block_at((input.char_at)(text_point))
                })
            };
        }
        let Some(cache) = self.cache.as_ref() else {
            return outcome;
        };
        let target = self
            .active
            .as_ref()
            .map(|active| active.from)
            .or(self.hover)
            .filter(|&index| index < cache.blocks.len());
        self.handle = None;
        if let Some(index) = target {
            let first = (input.char_rect)(cache.chars[index].start);
            if first.height() > 0.0 {
                let start = cache.chars[index].start;
                let avoid = (input.fold_rect)(start, start + cache.indent_chars[index]);
                let rect = handle_rect(area, clip, first.center().y, avoid);
                if avoid.is_some_and(|fold| rect.intersects(fold)) {
                    ui.ctx()
                        .data_mut(|data| data.insert_temp::<Option<Rect>>(cover_id(), Some(rect)));
                }
                self.handle = Some(rect);
            }
        }
        if let Some(rect) = self.handle {
            let id = Id::unique(("block-handle", input.tab));
            let response = ui.interact(rect, id, Sense::click_and_drag());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    rustidian::i18n::t("Drag block"),
                )
            });
            crate::ui_probe::record(ui.ctx(), "block-handle", rect);
            if response.clicked() && self.active.is_none() {
                let frame = ui.ctx().cumulative_frame_nr();
                ui.ctx().data_mut(|data| {
                    data.insert_temp::<Option<(u64, Rect)>>(click_id(), Some((frame, rect)));
                });
                ui.ctx().request_repaint();
            }
            if response.drag_started()
                && self.active.is_none()
                && let Some(from) = target
            {
                self.active = Some(Active { from, slot: None });
                outcome.refocus = true;
            }
            let hot = response.hovered() || self.active.is_some();
            if hot {
                ui.ctx().set_cursor_icon(if self.active.is_some() {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::Grab
                });
            }
            paint_handle(ui, rect, hot);
        }
        if self.active.is_some() {
            self.drag_frame(ui, input, pointer, clip, &mut outcome);
        }
        outcome
    }

    /// Um quadro do arrasto: a guia e o bloco destacado, a rolagem e o fim (soltar ou Esc).
    fn drag_frame(
        &mut self,
        ui: &mut Ui,
        input: &Input<'_>,
        pointer: Option<Pos2>,
        viewport: Rect,
        outcome: &mut Outcome,
    ) {
        let (Some(cache), Some(active)) = (self.cache.as_ref(), self.active.as_mut()) else {
            return;
        };
        let cancelled = ui.input_mut(|state| state.consume_key(egui::Modifiers::NONE, Key::Escape));
        let released = ui.input(|state| !state.pointer.primary_down());
        let inside = pointer.filter(|point| viewport.contains(*point));
        active.slot = inside.and_then(|point| nearest_slot(cache, input, active.from, point));

        let painter = ui.painter();
        let area = input.area;
        // O bloco que se arrasta, destacado.
        let source = &cache.chars[active.from];
        let top = (input.char_rect)(source.start);
        let bottom = (input.char_rect)(source.end.saturating_sub(1).max(source.start));
        if top.height() > 0.0 {
            let rect = Rect::from_min_max(
                pos2(area.left(), top.top()),
                pos2(area.right() + 6.0, bottom.bottom().max(top.bottom())),
            );
            painter.rect_filled(
                rect,
                4.0,
                ui.visuals().selection.bg_fill.gamma_multiply(0.5),
            );
        }
        // A linha-guia onde o bloco vai cair.
        if let Some(slot) = active.slot
            && let Some(y) = slot_y(cache, input, slot)
        {
            let mut left = area.left();
            if slot < cache.blocks.len() && cache.blocks[slot].kind == DragKind::ListItem {
                let marker = (input.char_rect)(cache.chars[slot].start + cache.indent_chars[slot]);
                left = left.max(marker.left());
            }
            let color = theme::interactive(ui);
            painter.line_segment(
                [pos2(left, y), pos2(area.right(), y)],
                Stroke::new(2.0, color),
            );
            painter.circle_filled(pos2(left, y), 3.5, color);
        }
        // Perto da borda de cima ou de baixo a nota rola.
        if let Some(point) = pointer {
            let near_top = viewport.top() + EDGE - point.y;
            let near_bottom = point.y - (viewport.bottom() - EDGE);
            if near_top > 0.0 {
                ui.scroll_with_delta(vec2(0.0, SCROLL_STEP * (near_top / EDGE).min(1.0)));
            } else if near_bottom > 0.0 {
                ui.scroll_with_delta(vec2(0.0, -SCROLL_STEP * (near_bottom / EDGE).min(1.0)));
            }
        }
        if cancelled {
            self.active = None;
        } else if released {
            if let Some(slot) = active.slot {
                outcome.drop = Some(Move {
                    from: active.from,
                    slot,
                });
            }
            self.active = None;
            self.hover = None;
        }
        ui.ctx().request_repaint();
    }
}

/// Onde a alça fica: à esquerda da seta de dobra do bloco, se a margem comporta; senão no vão
/// de 8 pontos antes do texto, e então ela cobre a seta (que some enquanto a alça está lá: ver
/// `covers_fold`). O dois nunca ficam a menos de `TEXT_GAP` do texto.
fn handle_rect(area: Rect, clip: Rect, y: f32, fold: Option<Rect>) -> Rect {
    let size = vec2(HANDLE_WIDTH, HANDLE_HEIGHT);
    let min_left = clip.left() + 2.0;
    let at =
        |right: f32| Rect::from_min_size(pos2(right - HANDLE_WIDTH, y - HANDLE_HEIGHT / 2.0), size);
    if let Some(fold) = fold {
        let beside = at(fold.left() - 2.0);
        if beside.left() >= min_left {
            return beside;
        }
    }
    let rect = at(area.left() - TEXT_GAP);
    if rect.left() >= min_left {
        rect
    } else {
        Rect::from_min_size(pos2(min_left, rect.top()), size)
    }
}

/// Guarda se a alça tomou o lugar da seta de dobra neste quadro (ou `None`).
fn cover_id() -> Id {
    Id::unique("block-handle-cover")
}

fn click_id() -> Id {
    Id::unique("block-handle-click")
}

/// Um clique (sem arrastar) na alça que cobre a seta de dobra vale como clique na seta: devolve
/// se houve um sobre `rect`, uma vez só.
pub fn take_fold_click(ctx: &egui::Context, rect: Rect) -> bool {
    let now = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        let click = data.get_temp::<Option<(u64, Rect)>>(click_id()).flatten();
        let hit = click.is_some_and(|(frame, handle)| {
            now.saturating_sub(frame) <= 1 && handle.intersects(rect)
        });
        if hit {
            data.insert_temp::<Option<(u64, Rect)>>(click_id(), None);
        }
        hit
    })
}

/// A seta de dobra que cai em `rect` fica escondida enquanto a alça do bloco está em cima dela:
/// os dois dividem os 24 pontos da margem e só a alça se vê. Quem desenha as setas pergunta.
pub fn covers_fold(ctx: &egui::Context, rect: Rect) -> bool {
    ctx.data(|data| data.get_temp::<Option<Rect>>(cover_id()))
        .flatten()
        .is_some_and(|handle| handle.intersects(rect))
}

/// Os seis pontos de "⋮⋮", desenhados como formas (a fonte do app não tem o símbolo).
fn paint_handle(ui: &Ui, rect: Rect, hot: bool) {
    let color = if hot {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    ui.painter().rect_filled(
        rect,
        3.0,
        if hot {
            ui.visuals().widgets.hovered.weak_bg_fill
        } else {
            ui.visuals().faint_bg_color
        },
    );
    let center = rect.center();
    for column in [-2.2, 2.2] {
        for row in [-4.5, 0.0, 4.5] {
            ui.painter()
                .circle_filled(pos2(center.x + column, center.y + row), 1.4, color);
        }
    }
}

/// A altura da guia do destino `slot` (antes do bloco `slot`; `len` é o fim): logo acima do
/// bloco, ou logo abaixo do último. `None` se a linha está dobrada.
fn slot_y(cache: &Cache, input: &Input<'_>, slot: usize) -> Option<f32> {
    if slot < cache.blocks.len() {
        let row = (input.char_rect)(cache.chars[slot].start);
        (row.height() > 0.0).then(|| row.top() - 3.0)
    } else {
        let row = (input.char_rect)(cache.end_char.saturating_sub(1));
        Some(row.bottom() + 3.0)
    }
}

/// O destino válido mais perto do ponto: dos dois que o cercam, o de guia mais próxima.
fn nearest_slot(cache: &Cache, input: &Input<'_>, from: usize, point: Pos2) -> Option<usize> {
    let slots = drag_slots(&cache.blocks, from);
    let text_point = pos2(
        point.x.clamp(input.area.left() + 1.0, input.area.right()),
        point.y,
    );
    let at = (input.char_at)(text_point);
    let after = cache.chars.partition_point(|range| range.start <= at);
    let split = slots.partition_point(|&slot| slot < after);
    [split.checked_sub(1), Some(split)]
        .into_iter()
        .flatten()
        .filter_map(|position| slots.get(position).copied())
        .filter_map(|slot| slot_y(cache, input, slot).map(|y| (slot, (y - point.y).abs())))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(slot, _)| slot)
}
