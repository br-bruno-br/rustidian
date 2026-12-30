//! UX v1: a barra de formatação que flutua acima do texto selecionado, como a do Notion.
//!
//! A barra só desenha e devolve o que o dono pediu (`Action`); quem aplica é o editor, pelo mesmo
//! caminho das edições do menu da nota (desfazer, seleção nova, `tab.edited()`). Tudo o que ela
//! escreve é Markdown que o Obsidian já entende.
//!
//! O foco é o ponto delicado: clicar na barra tira o foco do editor no quadro do clique (o egui
//! larga o foco de quem não está sob o ponteiro). Por isso a barra não exige "editor com foco":
//! ela continua visível se estava na tela no quadro anterior e o ponteiro está sobre ela ou sobre
//! um popup dela. A ação usa a seleção que o editor guardou, e o clique devolve o foco ao editor.

use crate::theme;
use eframe::egui::{
    self, Align2, Color32, FontId, Id, Key, Order, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2, pos2, vec2,
};
use rustidian::{
    editor::{BlockKind, block_kind_at, is_wrapped},
    highlight::NativeColor,
};
use std::ops::Range;

/// Altura da barra e dos botões dentro dela.
const HEIGHT: f32 = 32.0;
const BUTTON: f32 = 28.0;
/// Folga entre a barra e o texto selecionado.
const GAP: f32 = 6.0;
/// Largura dos popups (Transformar em, Cor, Mais).
const POPUP_WIDTH: f32 = 216.0;

/// O que a barra pediu ao editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Wrap(&'static str, &'static str),
    Underline,
    Block(BlockKind),
    ExternalLink,
    ClearFormatting,
    Color(NativeColor),
    Copy,
    Cut,
    SearchSelection,
    History,
    Comment,
    ResolveComment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Popup {
    TurnInto,
    Color,
    More,
}

/// O que `FormatBar::show` devolve ao editor.
#[derive(Default)]
pub struct Outcome {
    pub action: Option<Action>,
    /// O clique caiu na barra ou num popup dela: o editor volta a ter o foco.
    pub refocus: bool,
}

/// O que o editor sabe sobre a seleção neste quadro.
pub struct Input<'a> {
    pub tab: u64,
    pub text: &'a str,
    /// Muda quando o texto muda (guarda o cálculo do estado dos botões).
    pub version: u64,
    pub focused: bool,
    /// Falso com vários cursores, texto puro, menu ou popup de link aberto, janela modal...
    pub allowed: bool,
    /// A seleção do `TextEdit` neste quadro (só com foco), em caracteres, já ordenada.
    pub cursor: Option<Range<usize>>,
    /// A última seleção que o editor guardou para esta nota.
    pub stored: Option<Range<usize>>,
}

/// O estado dos botões para a seleção atual, guardado enquanto o texto e a seleção não mudam.
struct Cache {
    key: (u64, u64, usize, Range<usize>),
    kind: BlockKind,
    wrapped: [bool; 8],
    /// A seleção está num trecho comentado.
    at_comment: bool,
}

/// Os pares de marcas, na ordem de `Cache::wrapped`.
const PAIRS: [(&str, &str); 8] = [
    ("[[", "]]"),
    ("**", "**"),
    ("*", "*"),
    ("~~", "~~"),
    ("`", "`"),
    ("$", "$"),
    ("==", "=="),
    ("<u>", "</u>"),
];

#[derive(Default)]
pub struct FormatBar {
    /// A nota a que o estado pertence (dois painéis chamam o editor no mesmo quadro).
    owner: Option<u64>,
    /// O número do quadro em que a barra foi desenhada pela última vez.
    drawn: Option<u64>,
    /// O quadro em que um clique já foi tratado: um quadro pode rodar em mais de uma passada (a
    /// primeira vez que um popup aparece mede o tamanho e repete o quadro), e o mesmo clique
    /// abriria e fecharia o popup, ou aplicaria a ação duas vezes.
    handled: Option<u64>,
    /// A seleção a devolver ao editor depois de um clique na barra: sem foco, o `TextEdit` encolhe a
    /// seleção para o cursor, e ela só volta se o editor a repuser quando recuperar o foco.
    restore: Option<(u64, u64, Range<usize>)>,
    bar: Option<Rect>,
    popup: Option<Popup>,
    popup_rect: Option<Rect>,
    size: Option<Vec2>,
    last_color: Option<NativeColor>,
    cache: Option<Cache>,
}

impl FormatBar {
    fn forget(&mut self) {
        self.drawn = None;
        self.bar = None;
        self.popup = None;
        self.popup_rect = None;
    }

    /// A seleção que o editor deve repor agora (o clique na barra a encolheu); vale por poucos
    /// quadros e só para a nota que a guardou.
    pub fn take_restore(&mut self, ctx: &egui::Context, tab: u64) -> Option<Range<usize>> {
        let frame = ctx.cumulative_frame_nr();
        match self.restore.take() {
            Some((owner, at, range)) if owner == tab && frame.saturating_sub(at) <= 30 => {
                Some(range)
            }
            _ => None,
        }
    }

    fn covers(&self, point: Pos2) -> bool {
        [self.bar, self.popup_rect]
            .into_iter()
            .flatten()
            .any(|rect| rect.contains(point))
    }

    fn state(&mut self, input: &Input<'_>, selection: &Range<usize>) -> (BlockKind, [bool; 8]) {
        let key = (
            input.tab,
            input.version,
            input.text.len(),
            selection.clone(),
        );
        if self.cache.as_ref().is_none_or(|cache| cache.key != key) {
            let mut wrapped = [false; 8];
            for (flag, (opening, closing)) in wrapped.iter_mut().zip(PAIRS) {
                *flag = is_wrapped(input.text, selection.clone(), opening, closing);
            }
            self.cache =
                Some(Cache {
                    key,
                    kind: block_kind_at(input.text, selection.start),
                    wrapped,
                    at_comment: input.text.char_indices().nth(selection.start).is_some_and(
                        |(at, _)| rustidian::blocks::note_at(input.text, at).is_some(),
                    ),
                });
        }
        let cache = self.cache.as_ref().expect("guardado acima");
        (cache.kind, cache.wrapped)
    }

    /// Desenha a barra (e o popup aberto) se a seleção pede. `rects` devolve os retângulos da
    /// seleção na tela; só é chamado quando há seleção, então sem seleção a barra não custa nada.
    pub fn show(
        &mut self,
        ui: &Ui,
        input: Input<'_>,
        rects: impl FnOnce(&Range<usize>) -> Vec<Rect>,
    ) -> Outcome {
        let ctx = ui.ctx();
        let frame = ctx.cumulative_frame_nr();
        if self.owner != Some(input.tab) {
            if !input.focused {
                return Outcome::default();
            }
            self.forget();
            self.owner = Some(input.tab);
        }
        let (pointer, down) =
            ui.input(|input| (input.pointer.latest_pos(), input.pointer.primary_down()));
        let recent = self
            .drawn
            .is_some_and(|last| frame.saturating_sub(last) <= 1);
        let over = recent && pointer.is_some_and(|point| self.covers(point));
        // Arrastar a seleção esconde a barra; o botão do mouse na barra, não.
        let selection = if !input.allowed || (down && !over) {
            None
        } else if input.focused {
            input.cursor.clone()
        } else if over || (recent && self.popup.is_some()) {
            input.stored.clone()
        } else {
            None
        };
        let Some(selection) = selection.filter(|range| range.start < range.end) else {
            self.forget();
            return Outcome::default();
        };
        let area = ui.clip_rect().intersect(ctx.content_rect());
        let visible: Vec<Rect> = rects(&selection)
            .into_iter()
            .filter(|rect| rect.width() > 0.0 && rect.height() > 0.0 && rect.intersects(area))
            .collect();
        #[cfg(test)]
        {
            test_record(ctx, "area".into(), area);
            for (index, rect) in visible.iter().enumerate() {
                test_record(ctx, format!("selection:{index}"), *rect);
            }
        }
        if visible.is_empty() {
            self.forget();
            return Outcome::default();
        }
        if self.popup.is_some()
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.popup = None;
        }
        let (kind, wrapped) = self.state(&input, &selection);
        let at_comment = self.cache.as_ref().is_some_and(|cache| cache.at_comment);
        let size = self.size.unwrap_or(vec2(570.0, HEIGHT));
        let position = place(&visible, area, size);

        let mut action = None;
        let mut toggle = None;
        let mut anchors: Vec<(Popup, Rect)> = Vec::new();
        let mut measured = None;
        let last_color = self.last_color.unwrap_or(NativeColor::Yellow);
        let bar_frame = egui::Frame::popup(&ctx.global_style())
            .inner_margin(theme::space::margin(4.0, 2.0))
            .corner_radius(8);
        let inner = egui::Area::new(Id::unique("format-bar"))
            .order(Order::Foreground)
            .fixed_pos(position)
            .show(ctx, |ui| {
                let shown = bar_frame.show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                    ui.spacing_mut().interact_size.y = BUTTON;
                    ui.horizontal(|ui| {
                        self.controls(
                            ui,
                            kind,
                            wrapped,
                            last_color,
                            &mut action,
                            &mut toggle,
                            &mut anchors,
                        );
                    });
                });
                if !ui.is_sizing_pass() {
                    measured = Some(shown.response.rect.size());
                    probe(ui.ctx(), "format-bar".into(), shown.response.rect);
                }
            });
        if let Some(size) = measured {
            if self
                .size
                .is_none_or(|old| (old - size).abs().max_elem() > 0.5)
            {
                self.size = Some(size);
                ctx.request_repaint();
            }
            self.bar = Some(inner.response.rect);
        }
        self.drawn = Some(frame);
        let repeated = self.handled == Some(frame);
        if let Some(clicked) = toggle.filter(|_| !repeated) {
            self.handled = Some(frame);
            self.popup = if self.popup == Some(clicked) {
                None
            } else {
                Some(clicked)
            };
        }
        self.popup_rect = None;
        if let Some(popup) = self.popup
            && let Some(&(_, anchor)) = anchors.iter().find(|(owner, _)| *owner == popup)
        {
            if let Some(chosen) = self.popup_area(ctx, popup, anchor, kind, at_comment) {
                action = Some(chosen);
            }
        } else {
            self.popup = None;
        }
        if repeated {
            action = None;
        } else if action.is_some() {
            self.handled = Some(frame);
        }
        if let Some(Action::Color(color)) = action {
            self.last_color = Some(color);
        }
        if action.is_some() {
            self.popup = None;
        }
        let released = ui.input(|input| input.pointer.primary_released());
        let inside = pointer.is_some_and(|point| self.covers(point));
        if released && (action.is_none() && inside) {
            self.restore = Some((input.tab, frame, selection.clone()));
        }
        Outcome {
            refocus: released && (action.is_some() || inside),
            action,
        }
    }

    /// Os controles, da esquerda para a direita, separados por divisores finos.
    #[allow(clippy::too_many_arguments)]
    fn controls(
        &self,
        ui: &mut Ui,
        kind: BlockKind,
        wrapped: [bool; 8],
        last_color: NativeColor,
        action: &mut Option<Action>,
        toggle: &mut Option<Popup>,
        anchors: &mut Vec<(Popup, Rect)>,
    ) {
        let t = rustidian::i18n::t;
        let shown = block_label(kind);
        // O rótulo do botão é o tipo atual; o nome acessível leva os dois.
        let turn = control(
            ui,
            "turn-into",
            &format!("{}: {}", t("Turn into"), shown),
            self.popup == Some(Popup::TurnInto),
            112.0,
            |ui, rect, color| {
                ui.painter().text(
                    pos2(rect.left() + 10.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    &shown,
                    FontId::proportional(13.5),
                    color,
                );
                chevron(ui, pos2(rect.right() - 11.0, rect.center().y), color);
            },
        );
        if turn.clicked() {
            *toggle = Some(Popup::TurnInto);
        }
        anchors.push((Popup::TurnInto, turn.rect));
        divider(ui);

        let wikilink = control(
            ui,
            "wikilink",
            t("Internal link"),
            wrapped[0],
            34.0,
            |ui, rect, color| {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "[[ ]]",
                    FontId::monospace(11.5),
                    color,
                );
            },
        );
        if wikilink.clicked() {
            *action = Some(Action::Wrap("[[", "]]"));
        }
        let external = control(
            ui,
            "external-link",
            t("External link"),
            false,
            BUTTON,
            |ui, rect, color| {
                theme::icon_image(theme::Icon::OpenLink, color)
                    .paint_at(ui, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)));
            },
        );
        if external.clicked() {
            *action = Some(Action::ExternalLink);
        }
        divider(ui);

        let bold = control(
            ui,
            "bold",
            &format!("{} · Ctrl+B", t("Bold")),
            wrapped[1],
            BUTTON,
            |ui, rect, color| {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "B",
                    FontId::new(15.0, theme::fonts::text("bold")),
                    color,
                );
            },
        );
        if bold.clicked() {
            *action = Some(Action::Wrap("**", "**"));
        }
        let italic = control(
            ui,
            "italic",
            &format!("{} · Ctrl+I", t("Italic")),
            wrapped[2],
            BUTTON,
            |ui, rect, color| {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "I",
                    FontId::new(15.0, theme::fonts::text("italic")),
                    color,
                );
            },
        );
        if italic.clicked() {
            *action = Some(Action::Wrap("*", "*"));
        }
        let underline = control(
            ui,
            "underline",
            t("Underline"),
            wrapped[7],
            BUTTON,
            |ui, rect, color| {
                let glyph = ui.painter().text(
                    rect.center() - vec2(0.0, 1.0),
                    Align2::CENTER_CENTER,
                    "U",
                    FontId::proportional(14.0),
                    color,
                );
                let y = glyph.bottom();
                ui.painter().line_segment(
                    [pos2(glyph.left(), y), pos2(glyph.right(), y)],
                    Stroke::new(1.2, color),
                );
            },
        );
        if underline.clicked() {
            *action = Some(Action::Underline);
        }
        let strike = control(
            ui,
            "strikethrough",
            t("Strikethrough"),
            wrapped[3],
            BUTTON,
            |ui, rect, color| {
                let glyph = ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "S",
                    FontId::proportional(14.5),
                    color,
                );
                let y = glyph.center().y;
                ui.painter().line_segment(
                    [pos2(glyph.left() - 1.5, y), pos2(glyph.right() + 1.5, y)],
                    Stroke::new(1.2, color),
                );
            },
        );
        if strike.clicked() {
            *action = Some(Action::Wrap("~~", "~~"));
        }
        let code = control(
            ui,
            "code",
            t("Code"),
            wrapped[4],
            BUTTON,
            |ui, rect, color| {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "<>",
                    FontId::monospace(12.5),
                    color,
                );
            },
        );
        if code.clicked() {
            *action = Some(Action::Wrap("`", "`"));
        }
        let math = control(
            ui,
            "math",
            t("Equation"),
            wrapped[5],
            BUTTON,
            |ui, rect, color| {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "$",
                    FontId::proportional(15.0),
                    color,
                );
            },
        );
        if math.clicked() {
            *action = Some(Action::Wrap("$", "$"));
        }
        let highlight = control(
            ui,
            "highlight",
            &format!("{} · Ctrl+Shift+H", t("Highlight")),
            wrapped[6],
            BUTTON,
            |ui, rect, color| {
                let tint = Rect::from_center_size(rect.center(), vec2(17.0, 17.0));
                ui.painter()
                    .rect_filled(tint, 3, swatch_fill(NativeColor::Yellow, ui, 110));
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "A",
                    FontId::proportional(13.5),
                    color,
                );
            },
        );
        if highlight.clicked() {
            *action = Some(Action::Wrap("==", "=="));
        }
        let comment = control(
            ui,
            "comment",
            t("Comment"),
            false,
            BUTTON,
            |ui, rect, color| {
                // Um balão de fala.
                let body = Rect::from_center_size(rect.center() - vec2(0.0, 1.5), vec2(15.0, 11.0));
                let stroke = Stroke::new(1.3, color);
                ui.painter()
                    .rect_stroke(body, 3, stroke, StrokeKind::Middle);
                let tail = pos2(body.left() + 4.0, body.bottom());
                ui.painter().line(
                    vec![tail, tail + vec2(0.0, 4.0), tail + vec2(4.5, 0.0)],
                    stroke,
                );
            },
        );
        if comment.clicked() {
            *action = Some(Action::Comment);
        }
        divider(ui);

        let paint_color = control(
            ui,
            "color",
            t("Color"),
            self.popup == Some(Popup::Color),
            46.0,
            |ui, rect, color| {
                paint_swatch(ui, last_color, pos2(rect.left() + 17.0, rect.center().y));
                chevron(ui, pos2(rect.right() - 11.0, rect.center().y), color);
            },
        );
        if paint_color.clicked() {
            *toggle = Some(Popup::Color);
        }
        anchors.push((Popup::Color, paint_color.rect));
        divider(ui);

        let clear = control(
            ui,
            "clear",
            t("Clear formatting"),
            false,
            BUTTON,
            |ui, rect, color| {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "Tx",
                    FontId::proportional(13.5),
                    color,
                );
            },
        );
        if clear.clicked() {
            *action = Some(Action::ClearFormatting);
        }
        let more = control(
            ui,
            "more",
            t("More"),
            self.popup == Some(Popup::More),
            BUTTON,
            |ui, rect, color| {
                theme::icon_image(theme::Icon::More, color)
                    .paint_at(ui, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)));
            },
        );
        if more.clicked() {
            *toggle = Some(Popup::More);
        }
        anchors.push((Popup::More, more.rect));
    }

    /// O popup aberto, embaixo do botão (em cima se não couber). Devolve o item escolhido.
    fn popup_area(
        &mut self,
        ctx: &egui::Context,
        popup: Popup,
        anchor: Rect,
        current: BlockKind,
        at_comment: bool,
    ) -> Option<Action> {
        let rows = match popup {
            Popup::TurnInto => BLOCKS.len(),
            Popup::Color => NativeColor::ALL.len(),
            Popup::More => 4 + usize::from(at_comment),
        };
        let estimate = rows as f32 * BUTTON + 24.0;
        let screen = ctx.content_rect();
        let flip = anchor.bottom() + 4.0 + estimate > screen.bottom();
        let x = anchor
            .left()
            .min(screen.right() - POPUP_WIDTH - 12.0)
            .max(screen.left());
        let (position, pivot) = if flip {
            (pos2(x, anchor.top() - 4.0), Align2::LEFT_BOTTOM)
        } else {
            (pos2(x, anchor.bottom() + 4.0), Align2::LEFT_TOP)
        };
        let id = Id::unique("format-bar-popup");
        let frame = egui::Frame::popup(&ctx.global_style())
            .inner_margin(theme::space::margin(4.0, 4.0))
            .corner_radius(8);
        let mut chosen = None;
        let inner = egui::Area::new(id)
            .order(Order::Foreground)
            .fixed_pos(position)
            .pivot(pivot)
            .show(ctx, |ui| {
                frame.show(ui, |ui| {
                    ui.set_width(POPUP_WIDTH);
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let t = rustidian::i18n::t;
                    match popup {
                        Popup::TurnInto => {
                            for (kind, key, label) in BLOCKS {
                                let shortcut = if kind == BlockKind::Task {
                                    "Ctrl+L"
                                } else {
                                    ""
                                };
                                let on = kind == current;
                                if row(ui, format!("turn-into:{key}"), t(label), shortcut, on, None)
                                    .clicked()
                                {
                                    chosen = Some(Action::Block(kind));
                                }
                            }
                        }
                        Popup::Color => {
                            for color in NativeColor::ALL {
                                if row(
                                    ui,
                                    format!("color:{}", color_key(color)),
                                    t(color_name(color)),
                                    "",
                                    false,
                                    Some(color),
                                )
                                .clicked()
                                {
                                    chosen = Some(Action::Color(color));
                                }
                            }
                        }
                        Popup::More => {
                            if at_comment
                                && row(
                                    ui,
                                    "more:resolve-comment".into(),
                                    t("Resolve comment"),
                                    "",
                                    false,
                                    None,
                                )
                                .clicked()
                            {
                                chosen = Some(Action::ResolveComment);
                            }
                            if row(ui, "more:copy".into(), t("Copy"), "Ctrl+C", false, None)
                                .clicked()
                            {
                                chosen = Some(Action::Copy);
                            }
                            if row(ui, "more:cut".into(), t("Cut"), "Ctrl+X", false, None).clicked()
                            {
                                chosen = Some(Action::Cut);
                            }
                            ui.add_space(theme::space::XS);
                            let y = ui.cursor().top();
                            ui.painter().hline(
                                ui.max_rect().x_range(),
                                y,
                                ui.visuals().widgets.noninteractive.bg_stroke,
                            );
                            ui.add_space(theme::space::XS + 1.0);
                            if row(
                                ui,
                                "more:search".into(),
                                t("Search for selection"),
                                "",
                                false,
                                None,
                            )
                            .clicked()
                            {
                                chosen = Some(Action::SearchSelection);
                            }
                            if row(
                                ui,
                                "more:history".into(),
                                t("Versões deste trecho"),
                                "",
                                false,
                                None,
                            )
                            .clicked()
                            {
                                chosen = Some(Action::History);
                            }
                        }
                    }
                });
            });
        ctx.move_to_top(inner.response.layer_id);
        self.popup_rect = Some(inner.response.rect);
        chosen
    }
}

const BLOCKS: [(BlockKind, &str, &str); 10] = [
    (BlockKind::Paragraph, "paragraph", "Text"),
    (BlockKind::Heading(1), "heading-1", "Heading 1"),
    (BlockKind::Heading(2), "heading-2", "Heading 2"),
    (BlockKind::Heading(3), "heading-3", "Heading 3"),
    (BlockKind::Heading(4), "heading-4", "Heading 4"),
    (BlockKind::Bullet, "bullet", "Bulleted list"),
    (BlockKind::Numbered, "numbered", "Numbered list"),
    (BlockKind::Task, "task", "To-do list"),
    (BlockKind::Quote, "quote", "Quote"),
    (BlockKind::CodeBlock, "code-block", "Code block"),
];

/// O rótulo curto do tipo de bloco, já em português, para o botão Transformar em.
fn block_label(kind: BlockKind) -> String {
    let t = rustidian::i18n::t;
    match kind {
        BlockKind::Paragraph => t("Text").into(),
        BlockKind::Heading(1) => t("Heading 1").into(),
        BlockKind::Heading(2) => t("Heading 2").into(),
        BlockKind::Heading(3) => t("Heading 3").into(),
        BlockKind::Heading(4) => t("Heading 4").into(),
        BlockKind::Heading(level) => format!("Título {level}"),
        BlockKind::Bullet => t("Bullets").into(),
        BlockKind::Numbered => t("Numbered").into(),
        BlockKind::Task => t("To-dos").into(),
        BlockKind::Quote => t("Quote").into(),
        BlockKind::CodeBlock => t("Code").into(),
    }
}

fn color_key(color: NativeColor) -> &'static str {
    match color {
        NativeColor::Blue => "blue",
        NativeColor::Green => "green",
        NativeColor::Orange => "orange",
        NativeColor::Purple => "purple",
        NativeColor::Red => "red",
        NativeColor::Yellow => "yellow",
    }
}

fn color_name(color: NativeColor) -> &'static str {
    match color {
        NativeColor::Blue => "Blue",
        NativeColor::Green => "Green",
        NativeColor::Orange => "Orange",
        NativeColor::Purple => "Purple",
        NativeColor::Red => "Red",
        NativeColor::Yellow => "Yellow",
    }
}

/// Onde a barra fica: acima da primeira linha da seleção, começando no x do início dela; sem
/// espaço acima dentro de `area`, abaixo da última linha (no x do começo dela). Nunca passa da
/// borda direita nem da esquerda de `area`, e nunca cobre um dos retângulos da seleção, salvo se
/// a janela for pequena demais para os dois lados.
fn place(selection: &[Rect], area: Rect, size: Vec2) -> Pos2 {
    let top = selection
        .iter()
        .map(|rect| rect.top())
        .fold(f32::INFINITY, f32::min);
    let bottom = selection
        .iter()
        .map(|rect| rect.bottom())
        .fold(f32::NEG_INFINITY, f32::max);
    let left_of = |edge: f32, pick: fn(&Rect) -> f32| {
        selection
            .iter()
            .filter(|rect| (pick(rect) - edge).abs() < 0.5)
            .map(|rect| rect.left())
            .fold(f32::INFINITY, f32::min)
    };
    let above = top - GAP - size.y;
    let (x, y) = if above >= area.top() {
        (left_of(top, Rect::top), above)
    } else {
        let below = bottom + GAP;
        let y = if below + size.y <= area.bottom() {
            below
        } else {
            (area.bottom() - size.y).max(area.top())
        };
        (left_of(bottom, Rect::bottom), y)
    };
    let x = x.min(area.right() - size.x).max(area.left());
    pos2(x, y)
}

/// Um botão quadrado (ou da largura dada) da barra. `paint` desenha o conteúdo na cor certa.
fn control(
    ui: &mut Ui,
    key: &str,
    tip: &str,
    on: bool,
    width: f32,
    paint: impl FnOnce(&Ui, Rect, Color32),
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, BUTTON), Sense::click());
    if !ui.is_sizing_pass() {
        probe(ui.ctx(), format!("format-bar:{key}"), rect);
    }
    let label = tip.to_owned();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, label.clone())
    });
    if ui.is_rect_visible(rect) {
        let accent = theme::accent(ui);
        if on {
            ui.painter()
                .rect_filled(rect, 4, accent.gamma_multiply(0.22));
        } else if response.hovered() || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 4, theme::hover_fill(ui));
        }
        let color = if on {
            accent
        } else {
            ui.visuals().text_color()
        };
        paint(ui, rect, color);
    }
    response.on_hover_text(tip)
}

/// Uma linha de popup: amostra de cor opcional, texto e dica de atalho à direita.
fn row(
    ui: &mut Ui,
    key: String,
    label: &str,
    hint: &str,
    on: bool,
    color: Option<NativeColor>,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), BUTTON), Sense::click());
    if !ui.is_sizing_pass() {
        probe(ui.ctx(), format!("format-bar:{key}"), rect);
    }
    let name = label.to_owned();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, name.clone())
    });
    if ui.is_rect_visible(rect) {
        let accent = theme::accent(ui);
        if on {
            ui.painter()
                .rect_filled(rect, 4, accent.gamma_multiply(0.22));
        } else if response.hovered() || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 4, theme::hover_fill(ui));
        }
        let text = ui.visuals().text_color();
        let mut x = rect.left() + 10.0;
        if let Some(color) = color {
            paint_swatch(ui, color, pos2(rect.left() + 20.0, rect.center().y));
            x = rect.left() + 38.0;
        }
        ui.painter().text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.5),
            if on { accent } else { text },
        );
        if !hint.is_empty() {
            ui.painter().text(
                pos2(rect.right() - 10.0, rect.center().y),
                Align2::RIGHT_CENTER,
                hint,
                FontId::proportional(11.5),
                ui.visuals().weak_text_color(),
            );
        }
    }
    response
}

/// A cor da amostra: a cor do destaque no tema atual, mais firme que o destaque no texto para
/// aparecer num quadrado pequeno.
fn swatch_fill(color: NativeColor, ui: &Ui, alpha: u8) -> Color32 {
    let [r, g, b, _] = color.rgba(ui.visuals().dark_mode);
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

fn paint_swatch(ui: &Ui, color: NativeColor, center: Pos2) {
    let rect = Rect::from_center_size(center, vec2(16.0, 16.0));
    ui.painter()
        .rect_filled(rect, 4, swatch_fill(color, ui, 150));
    ui.painter().rect_stroke(
        rect,
        4,
        Stroke::new(1.0, swatch_fill(color, ui, 255)),
        StrokeKind::Inside,
    );
}

/// Uma amostra de cor clicável (a fileira de cores do menu da célula de tabela): a mesma amostra
/// da barra, com o nome da cor, traduzido, para o leitor de tela e para a dica.
pub(crate) fn swatch_button(ui: &mut Ui, color: NativeColor) -> egui::Response {
    let name = rustidian::i18n::t(color_name(color));
    let (rect, response) = ui.allocate_exact_size(vec2(BUTTON, BUTTON), Sense::click());
    probe(ui.ctx(), format!("table-color:{}", color_key(color)), rect);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    if ui.is_rect_visible(rect) {
        if response.hovered() || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 4, theme::hover_fill(ui));
        }
        paint_swatch(ui, color, rect.center());
    }
    response.on_hover_text(name)
}

/// O divisor fino entre os grupos de botões.
fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, BUTTON), Sense::hover());
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().vline(
        rect.center().x,
        rect.center().y - 8.0..=rect.center().y + 8.0,
        stroke,
    );
}

/// A setinha de "abre um menu" (o glifo ▾ não existe em todas as fontes).
fn chevron(ui: &Ui, center: Pos2, color: Color32) {
    let at = |dx: f32, dy: f32| center + vec2(dx, dy);
    ui.painter().add(Shape::line(
        vec![at(-3.5, -1.5), at(0.0, 2.0), at(3.5, -1.5)],
        Stroke::new(1.3, color),
    ));
}

/// Registra o retângulo para a sonda da tela (`RUSTIDIAN_UI_PROBE`) e, nos testes, no registro
/// que os testes de tela leem (a sonda é um arquivo por processo e não serve aos testes).
fn probe(ctx: &egui::Context, name: String, rect: Rect) {
    #[cfg(test)]
    test_record(ctx, name.clone(), rect);
    crate::ui_probe::record(ctx, name, rect);
}

#[cfg(test)]
type Registry = std::collections::HashMap<String, (u64, Rect)>;

#[cfg(test)]
fn registry_id() -> Id {
    Id::unique("format-bar-test-registry")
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
