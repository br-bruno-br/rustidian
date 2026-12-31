//! O quadro de um diagrama: altura limitada, arrastar com a mãozinha, zoom e tela cheia. O mesmo
//! na Leitura, na edição ao vivo e na tela cheia.
use crate::{diagrams, theme, ui_probe};
use eframe::egui::{self, Pos2, Rect, Vec2};
use rustidian::i18n::t;

/// A maior altura do quadro dentro da nota.
const MAX_HEIGHT: f32 = 440.0;
/// A menor, para os botões não cobrirem um diagrama baixinho.
const MIN_HEIGHT: f32 = 110.0;
const PADDING: f32 = 14.0;
/// Um diagrama grande não abre menor que isto: a letra ficaria ilegível. O resto se vê arrastando.
const MIN_START: f32 = 0.6;
const MIN_SCALE: f32 = 0.05;
const MAX_SCALE: f32 = 8.0;
/// O maior lado da textura, em pixels.
const MAX_SIDE: f32 = 4096.0;

#[derive(Clone, PartialEq)]
pub struct Diagram {
    pub uri: String,
    pub natural: Vec2,
    pub source: String,
}

/// Onde o diagrama está no quadro: a escala e o deslocamento do centro dele.
#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    scale: f32,
    pan: Vec2,
}

fn fit(natural: Vec2, frame: Vec2) -> f32 {
    let room = (frame - Vec2::splat(2.0 * PADDING)).max(Vec2::splat(1.0));
    (room.x / natural.x.max(1.0))
        .min(room.y / natural.y.max(1.0))
        .min(1.0)
}

/// Para que lado do diagrama fica o começo dele: -1 é esquerda ou topo, 1 é direita ou base.
fn beginning(source: &str) -> Vec2 {
    let direction = source
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("flowchart") || line.starts_with("graph"))
        .and_then(|line| {
            line.split([' ', ';'])
                .filter(|word| !word.is_empty())
                .nth(1)
        });
    match direction {
        Some("LR") => egui::vec2(-1.0, 0.0),
        Some("RL") => egui::vec2(1.0, 0.0),
        Some("BT") => egui::vec2(0.0, 1.0),
        _ => egui::vec2(0.0, -1.0),
    }
}

impl View {
    /// Como o diagrama abre: inteiro se couber legível; senão, pelo começo dele.
    fn start(diagram: &Diagram, frame: Vec2) -> Self {
        let scale = fit(diagram.natural, frame).max(MIN_START);
        let over = diagram.natural * scale + Vec2::splat(2.0 * PADDING) - frame;
        let pan = -beginning(&diagram.source) * over.max(Vec2::ZERO) * 0.5;
        Self { scale, pan }
    }

    fn whole(diagram: &Diagram, frame: Vec2) -> Self {
        Self {
            scale: fit(diagram.natural, frame).max(MIN_SCALE),
            pan: Vec2::ZERO,
        }
    }

    /// Muda a escala sem tirar do lugar o ponto `pivot`, contado do centro do quadro.
    fn zoom(&mut self, factor: f32, pivot: Vec2) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let next = (self.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
        self.pan = pivot - (pivot - self.pan) * (next / self.scale);
        self.scale = next;
    }

    /// Um pedaço do diagrama fica sempre à vista.
    fn keep_visible(&mut self, natural: Vec2, frame: Vec2) {
        let limit = ((natural * self.scale + frame) * 0.5 - Vec2::splat(48.0)).max(Vec2::ZERO);
        self.pan = self.pan.clamp(-limit, limit);
    }
}

/// O tamanho do quadro dentro da nota.
pub fn frame_size(diagram: &Diagram, width: f32) -> Vec2 {
    let width = width.max(1.0);
    let scale = fit(diagram.natural, egui::vec2(width, f32::INFINITY)).max(MIN_START);
    let height = diagram.natural.y * scale + 2.0 * PADDING;
    egui::vec2(width, height.clamp(MIN_HEIGHT, MAX_HEIGHT))
}

/// A largura pedida ao desenho do SVG: em degraus, para o zoom não redesenhar a cada passo.
fn raster_width(natural: Vec2, scale: f32, pixels_per_point: f32) -> u32 {
    let wanted = (natural.x * scale * pixels_per_point).max(64.0);
    let step = 2.0_f32.powf((wanted.log2() * 2.0).ceil() * 0.5);
    let most = MAX_SIDE * (natural.x / natural.y.max(1.0)).min(1.0);
    step.min(most).max(1.0).ceil() as u32
}

/// Pinta o quadro em `rect`; a resposta é a do quadro (sem os botões).
pub fn show(ui: &mut egui::Ui, rect: Rect, id: egui::Id, diagram: &Diagram) -> egui::Response {
    canvas(ui, rect, id, diagram, false)
}

fn canvas(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    diagram: &Diagram,
    full: bool,
) -> egui::Response {
    // Guardada só depois que o leitor mexe; até lá o diagrama acompanha o tamanho do quadro.
    let key = id.with(("diagram-view", &diagram.source));
    let saved = ui.data(|data| data.get_temp::<View>(key));
    let mut view = saved.unwrap_or_else(|| View::start(diagram, rect.size()));
    // O quadro pode ter encolhido desde que o leitor mexeu.
    view.keep_visible(diagram.natural, rect.size());
    let before = view;
    let response = ui.interact(rect, id, egui::Sense::click_and_drag());
    let over = ui.rect_contains_pointer(rect);
    if response.dragged_by(egui::PointerButton::Primary) {
        view.pan += response.drag_delta();
        ui.set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if response.hovered() {
        ui.set_cursor_icon(egui::CursorIcon::Grab);
    }
    if over {
        // Na nota a roda continua rolando a página; Ctrl+roda e a pinça dão zoom no diagrama.
        let (pinch, wheel, pointer) = ui.input(|input| {
            (
                input.zoom_delta(),
                input.smooth_scroll_delta().y,
                input.pointer.hover_pos(),
            )
        });
        let factor = pinch * if full { (wheel * 0.003).exp() } else { 1.0 };
        if (factor - 1.0).abs() > 1e-4 {
            view.zoom(factor, pointer.unwrap_or(rect.center()) - rect.center());
        }
    }
    let mut fit_all = false;
    if full {
        let (more, less, all) = ui.input(|input| {
            (
                input.key_pressed(egui::Key::Plus) || input.key_pressed(egui::Key::Equals),
                input.key_pressed(egui::Key::Minus),
                input.key_pressed(egui::Key::Num0),
            )
        });
        if more {
            view.zoom(1.25, Vec2::ZERO);
        }
        if less {
            view.zoom(0.8, Vec2::ZERO);
        }
        fit_all = all;
    }

    let visuals = ui.visuals();
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if full {
        painter.rect_filled(rect, 0.0, visuals.panel_fill);
    } else {
        painter.rect(
            rect,
            8.0,
            visuals.faint_bg_color,
            visuals.widgets.noninteractive.bg_stroke,
            egui::StrokeKind::Inside,
        );
    }
    let width = raster_width(diagram.natural, view.scale, ui.ctx().pixels_per_point());
    match texture(ui, key.with("drawn"), &diagram.uri, width) {
        Ok(Some(texture)) => {
            painter.image(
                texture,
                Rect::from_center_size(rect.center() + view.pan, diagram.natural * view.scale),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        other => {
            let (text, color) = match other {
                Err(error) => (format!("Mermaid: {error}"), visuals.error_fg_color),
                Ok(_) => (
                    t("Rendering the diagram…").to_owned(),
                    visuals.weak_text_color(),
                ),
            };
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(13.0),
                color,
            );
        }
    }

    let mut open = false;
    let mut close = false;
    ui.scope_builder(
        egui::UiBuilder::new()
            .id_salt((id, "diagram-tools"))
            .max_rect(Rect::from_min_size(
                rect.min + Vec2::splat(6.0),
                egui::vec2(rect.width() - 12.0, theme::space::CONTROL),
            ))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            if !over && !full {
                ui.set_opacity(0.45);
            }
            ui.spacing_mut().item_spacing.x = theme::space::XS;
            if full {
                close = theme::icon_button(ui, theme::Icon::Close, "Close full screen").clicked();
            } else {
                open = theme::icon_button(ui, theme::Icon::Maximize, "Full screen").clicked();
            }
            if theme::glyph_button(ui, "+", "Zoom in").clicked() {
                view.zoom(1.25, Vec2::ZERO);
            }
            let percent = egui::Button::new(
                egui::RichText::new(format!("{:.0}%", view.scale * 100.0)).size(12.0),
            )
            .frame(false)
            .min_size(egui::vec2(42.0, theme::space::CONTROL));
            fit_all |= ui
                .add(percent)
                .on_hover_text(t("Show the whole diagram"))
                .clicked();
            if theme::glyph_button(ui, "−", "Zoom out").clicked() {
                view.zoom(0.8, Vec2::ZERO);
            }
        },
    );
    if full {
        let visuals = ui.visuals();
        let hint = ui.painter().layout_no_wrap(
            t("Drag to move · mouse wheel to zoom · Esc to close").to_owned(),
            egui::FontId::proportional(12.0),
            visuals.weak_text_color(),
        );
        let place = egui::Align2::CENTER_BOTTOM
            .anchor_size(rect.center_bottom() - egui::vec2(0.0, 16.0), hint.size());
        // Com fundo próprio: o desenho pode passar por baixo.
        ui.painter().rect_filled(
            place.expand2(egui::vec2(12.0, 6.0)),
            8.0,
            visuals.window_fill,
        );
        ui.painter()
            .galley(place.min, hint, visuals.weak_text_color());
    }
    if fit_all {
        view = View::whole(diagram, rect.size());
    }
    if view != before {
        view.keep_visible(diagram.natural, rect.size());
        ui.data_mut(|data| data.insert_temp(key, view));
        ui.ctx().request_repaint();
    }
    if open {
        open_full(ui.ctx(), &diagram.source);
    }
    if close {
        close_full(ui.ctx());
    }
    ui_probe::metric(ui.ctx(), "diagram-zoom", view.scale);
    response
}

/// A textura na largura pedida. Ela é desenhada fora da tela; até ficar pronta vale a última, só
/// menos nítida, em vez de um quadro vazio a cada passo do zoom.
fn texture(
    ui: &egui::Ui,
    last: egui::Id,
    uri: &str,
    width: u32,
) -> Result<Option<egui::TextureId>, String> {
    let load = |width: u32| {
        ui.ctx()
            .try_load_texture(
                uri,
                egui::TextureOptions::LINEAR,
                egui::load::SizeHint::Width(width),
            )
            .map(|poll| match poll {
                egui::load::TexturePoll::Ready { texture } => Some(texture.id),
                egui::load::TexturePoll::Pending { .. } => None,
            })
            .map_err(|error| error.to_string())
    };
    let previous = ui.data(|data| data.get_temp::<u32>(last));
    // A anterior primeiro: usada em todo quadro, ela não é descartada antes da hora.
    let shown = match previous.filter(|&previous| previous != width) {
        Some(previous) => load(previous)?,
        None => None,
    };
    if let Some(texture) = load(width)? {
        ui.data_mut(|data| data.insert_temp(last, width));
        return Ok(Some(texture));
    }
    Ok(shown)
}

fn full_id() -> egui::Id {
    egui::Id::unique("diagram-full-screen")
}

fn open_full(ctx: &egui::Context, source: &str) {
    ctx.data_mut(|data| data.insert_temp(full_id(), source.to_owned()));
    // O teclado sai do editor: + e − são do diagrama.
    ctx.memory_mut(|memory| {
        if let Some(focused) = memory.focused() {
            memory.surrender_focus(focused);
        }
    });
    ctx.request_repaint();
}

fn close_full(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<String>(full_id()));
    ctx.request_repaint();
}

/// Há um diagrama em tela cheia? O resto do app espera, como com um diálogo aberto.
pub fn is_full(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<String>(full_id()).is_some())
}

/// O Esc é da tela cheia antes de ser de qualquer coisa atrás dela (a busca da nota, por exemplo):
/// chamado no começo do quadro.
pub fn escape(ctx: &egui::Context) {
    if is_full(ctx)
        && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        close_full(ctx);
    }
}

/// O diagrama em tela cheia, por cima da janela toda.
pub fn show_full(ctx: &egui::Context) {
    let Some(source) = ctx.data(|data| data.get_temp::<String>(full_id())) else {
        return;
    };
    let screen = ctx.content_rect();
    let modal = egui::Modal::new(full_id())
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::hover());
            match diagrams::image(ui, &source) {
                Ok(Some(diagram)) => {
                    canvas(ui, rect, full_id().with("canvas"), &diagram, true);
                    true
                }
                Ok(None) => true,
                Err(_) => false,
            }
        });
    if modal.should_close() || !modal.inner {
        close_full(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diagram(width: f32, height: f32, source: &str) -> Diagram {
        Diagram {
            uri: String::new(),
            natural: egui::vec2(width, height),
            source: source.to_owned(),
        }
    }

    #[test]
    fn quadro_tem_altura_limitada_e_o_diagrama_pequeno_aparece_inteiro() {
        let small = diagram(300.0, 200.0, "flowchart TD");
        assert_eq!(frame_size(&small, 700.0), egui::vec2(700.0, 228.0));
        let view = View::start(&small, egui::vec2(700.0, 228.0));
        assert_eq!((view.scale, view.pan), (1.0, Vec2::ZERO));
        let tall = diagram(600.0, 3000.0, "flowchart TD");
        assert_eq!(frame_size(&tall, 700.0).y, MAX_HEIGHT);
        assert_eq!(frame_size(&diagram(80.0, 20.0, ""), 700.0).y, MIN_HEIGHT);
    }

    #[test]
    fn diagrama_grande_abre_legivel_pelo_comeco() {
        let frame = egui::vec2(700.0, MAX_HEIGHT);
        let down = View::start(&diagram(600.0, 3000.0, "graph TD\n A-->B"), frame);
        assert_eq!(down.scale, MIN_START);
        // O topo do diagrama fica a uma margem do topo do quadro.
        let top = down.pan.y - 3000.0 * down.scale * 0.5;
        assert!((top + frame.y * 0.5 - PADDING).abs() < 0.01);
        let right = View::start(
            &diagram(3000.0, 300.0, "%% nota\nflowchart LR\n A-->B"),
            frame,
        );
        let left = right.pan.x - 3000.0 * right.scale * 0.5;
        assert!((left + frame.x * 0.5 - PADDING).abs() < 0.01);
        let whole = View::whole(&diagram(600.0, 3000.0, ""), frame);
        assert!(3000.0 * whole.scale <= frame.y);
    }

    #[test]
    fn zoom_segura_o_ponto_do_ponteiro_e_o_arrasto_nao_perde_o_diagrama() {
        let mut view = View {
            scale: 1.0,
            pan: egui::vec2(10.0, -20.0),
        };
        let pivot = egui::vec2(120.0, 60.0);
        let world = (pivot - view.pan) / view.scale;
        view.zoom(1.7, pivot);
        assert!((view.pan + world * view.scale - pivot).length() < 0.01);
        view.zoom(f32::NAN, pivot);
        view.zoom(1e9, pivot);
        assert_eq!(view.scale, MAX_SCALE);
        view.pan = egui::vec2(1e6, -1e6);
        let (natural, frame) = (egui::vec2(100.0, 100.0), egui::vec2(700.0, 440.0));
        view.keep_visible(natural, frame);
        let shown = Rect::from_center_size(view.pan.to_pos2(), natural * view.scale);
        assert!(shown.intersects(Rect::from_center_size(Pos2::ZERO, frame)));
    }

    #[test]
    fn textura_anda_em_degraus_e_nao_passa_do_limite() {
        let natural = egui::vec2(800.0, 400.0);
        assert!(raster_width(natural, 1.0, 1.0) >= 800);
        assert_eq!(
            raster_width(natural, 1.0, 1.0),
            raster_width(natural, 1.02, 1.0)
        );
        assert!(raster_width(natural, 8.0, 2.0) as f32 <= MAX_SIDE);
        let tall = egui::vec2(100.0, 5000.0);
        assert!(raster_width(tall, 8.0, 2.0) as f32 * 50.0 <= MAX_SIDE + 50.0);
    }
}
