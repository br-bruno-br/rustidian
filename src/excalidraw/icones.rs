//! Os botões com desenho da barra e do painel do Excalidraw. O nome de cada um vai como dica e
//! como rótulo de acessibilidade, então a barra cabe numa linha sem perder o texto.

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Icone {
    Selecao,
    Laco,
    Retangulo,
    Elipse,
    Losango,
    Linha,
    Seta,
    Texto,
    Lapis,
    Imagem,
    Biblioteca,
    Ajustar,
    Markdown,
    Exportar,
    Minimapa,
    /// Preenchimento: riscado, cruzado, cheio.
    Riscado,
    Cruzado,
    Cheio,
    /// Espessura do traço, em pontos.
    Espessura(u8),
    Continuo,
    Tracejado,
    Pontilhado,
    /// Tamanho da letra, como P, M, G, GG.
    Letra(&'static str),
    /// Ponta de uma seta: `no_inicio` diz o lado.
    Ponta {
        qual: Option<&'static str>,
        no_inicio: bool,
    },
    Canto {
        redondo: bool,
    },
    Recolher,
    Mostrar,
}

/// Um botão quadrado com o desenho de `icone`. `marcado` o mostra escolhido.
pub(super) fn botao(
    ui: &mut egui::Ui,
    icone: Icone,
    nome: &str,
    marcado: bool,
    ligado: bool,
) -> Response {
    let (rect, resposta) = ui.allocate_exact_size(Vec2::new(26.0, 24.0), Sense::click());
    resposta.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ligado, marcado, nome));
    if ui.is_rect_visible(rect) {
        let visual = ui.visuals();
        let estilo = visual.widgets.style(&resposta);
        if marcado {
            ui.painter()
                .rect_filled(rect, 4.0, visual.selection.bg_fill);
        } else if ligado && (resposta.hovered() || resposta.has_focus()) {
            ui.painter().rect_filled(rect, 4.0, estilo.weak_bg_fill);
        }
        let cor = if !ligado {
            visual.weak_text_color().gamma_multiply(0.5)
        } else if marcado {
            visual.selection.stroke.color
        } else {
            visual.text_color()
        };
        pintar(ui.painter(), rect.shrink2(Vec2::new(5.0, 4.0)), icone, cor);
    }
    resposta.on_hover_text(nome)
}

fn pintar(pintor: &egui::Painter, r: Rect, icone: Icone, cor: Color32) {
    let traco = Stroke::new(1.4, cor);
    let em = |x: f32, y: f32| Pos2::new(r.left() + x * r.width(), r.top() + y * r.height());
    let linha = |pontos: &[(f32, f32)], traco: Stroke| {
        pintor.add(Shape::line(
            pontos.iter().map(|&(x, y)| em(x, y)).collect(),
            traco,
        ));
    };
    let fechada = |pontos: &[(f32, f32)]| {
        pintor.add(Shape::closed_line(
            pontos.iter().map(|&(x, y)| em(x, y)).collect(),
            traco,
        ));
    };
    let escrito = |texto: &str, tamanho: f32| {
        pintor.text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            texto,
            FontId::proportional(tamanho),
            cor,
        );
    };
    let caixa = [(0.0, 0.1), (1.0, 0.1), (1.0, 0.9), (0.0, 0.9)];
    match icone {
        Icone::Selecao => fechada(&[
            (0.2, 0.0),
            (0.85, 0.6),
            (0.52, 0.64),
            (0.7, 1.0),
            (0.55, 1.05),
            (0.38, 0.7),
            (0.2, 0.9),
        ]),
        Icone::Laco => {
            let volta: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let a = i as f32 / 20.0 * std::f32::consts::TAU;
                    em(0.5 + 0.5 * a.cos(), 0.38 + 0.36 * a.sin())
                })
                .collect();
            pintor.extend(Shape::dashed_line(&volta, traco, 3.0, 2.0));
            linha(&[(0.3, 0.7), (0.35, 0.9), (0.2, 1.0)], traco);
        }
        Icone::Retangulo => fechada(&caixa),
        Icone::Elipse => {
            let pontos = (0..32)
                .map(|i| {
                    let a = i as f32 / 32.0 * std::f32::consts::TAU;
                    em(0.5 + 0.5 * a.cos(), 0.5 + 0.45 * a.sin())
                })
                .collect();
            pintor.add(Shape::closed_line(pontos, traco));
        }
        Icone::Losango => fechada(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
        Icone::Linha => linha(&[(0.0, 0.9), (1.0, 0.1)], traco),
        Icone::Seta => {
            linha(&[(0.0, 0.9), (1.0, 0.1)], traco);
            linha(&[(0.55, 0.1), (1.0, 0.1), (0.95, 0.6)], traco);
        }
        Icone::Texto => escrito("T", 15.0),
        Icone::Lapis => {
            fechada(&[
                (0.0, 1.0),
                (0.1, 0.7),
                (0.75, 0.0),
                (1.0, 0.25),
                (0.3, 0.92),
            ]);
        }
        Icone::Imagem => {
            fechada(&caixa);
            linha(
                &[
                    (0.0, 0.8),
                    (0.35, 0.45),
                    (0.6, 0.7),
                    (0.75, 0.55),
                    (1.0, 0.8),
                ],
                traco,
            );
            pintor.circle_filled(em(0.72, 0.32), 1.5, cor);
        }
        Icone::Biblioteca => {
            fechada(&[(0.0, 0.05), (0.25, 0.05), (0.25, 0.95), (0.0, 0.95)]);
            fechada(&[(0.35, 0.05), (0.6, 0.05), (0.6, 0.95), (0.35, 0.95)]);
            fechada(&[(0.65, 0.12), (0.85, 0.05), (1.0, 0.9), (0.82, 0.95)]);
        }
        Icone::Ajustar => {
            for (x, y, dx, dy) in [
                (0.0, 0.05, 0.3, 0.3),
                (1.0, 0.05, -0.3, 0.3),
                (1.0, 0.95, -0.3, -0.3),
                (0.0, 0.95, 0.3, -0.3),
            ] {
                linha(&[(x, y + dy), (x, y), (x + dx, y)], traco);
            }
        }
        Icone::Markdown => escrito("M↓", 11.0),
        Icone::Exportar => {
            linha(
                &[(0.05, 0.65), (0.05, 0.95), (0.95, 0.95), (0.95, 0.65)],
                traco,
            );
            linha(&[(0.5, 0.0), (0.5, 0.65)], traco);
            linha(&[(0.25, 0.4), (0.5, 0.65), (0.75, 0.4)], traco);
        }
        Icone::Minimapa => {
            fechada(&caixa);
            pintor.rect_filled(Rect::from_min_max(em(0.12, 0.5), em(0.5, 0.78)), 1.0, cor);
        }
        Icone::Riscado | Icone::Cruzado => {
            fechada(&caixa);
            for x in [0.3, 0.65] {
                linha(&[(x - 0.3, 0.6), (x + 0.2, 0.1)], traco);
                linha(&[(x, 0.9), (x + 0.35, 0.55)], traco);
                if icone == Icone::Cruzado {
                    linha(&[(x - 0.3, 0.4), (x + 0.2, 0.9)], traco);
                    linha(&[(x, 0.1), (x + 0.35, 0.45)], traco);
                }
            }
        }
        Icone::Cheio => {
            pintor.rect_filled(Rect::from_min_max(em(0.0, 0.1), em(1.0, 0.9)), 2.0, cor);
        }
        Icone::Espessura(n) => {
            linha(
                &[(0.0, 0.5), (1.0, 0.5)],
                Stroke::new(f32::from(n) * 1.2, cor),
            );
        }
        Icone::Continuo => linha(&[(0.0, 0.5), (1.0, 0.5)], Stroke::new(2.0, cor)),
        Icone::Tracejado | Icone::Pontilhado => {
            let (cheio, vao) = if icone == Icone::Tracejado {
                (4.0, 3.0)
            } else {
                (1.5, 2.5)
            };
            pintor.extend(Shape::dashed_line(
                &[em(0.0, 0.5), em(1.0, 0.5)],
                Stroke::new(2.0, cor),
                cheio,
                vao,
            ));
        }
        Icone::Letra(letras) => escrito(letras, if letras.len() > 1 { 11.0 } else { 13.0 }),
        Icone::Ponta { qual, no_inicio } => {
            // Desenha a ponta à direita e espelha para o começo.
            let x = |x: f32| if no_inicio { 1.0 - x } else { x };
            linha(&[(x(0.0), 0.5), (x(1.0), 0.5)], traco);
            match qual {
                Some("arrow") => linha(&[(x(0.65), 0.15), (x(1.0), 0.5), (x(0.65), 0.85)], traco),
                Some("triangle") => {
                    pintor.add(Shape::convex_polygon(
                        vec![em(x(0.55), 0.15), em(x(1.0), 0.5), em(x(0.55), 0.85)],
                        cor,
                        traco,
                    ));
                }
                Some("circle") => {
                    pintor.circle_filled(em(x(0.85), 0.5), 3.5, cor);
                }
                Some("bar") => linha(&[(x(1.0), 0.1), (x(1.0), 0.9)], traco),
                _ => {}
            }
        }
        Icone::Canto { redondo } => {
            if redondo {
                linha(
                    &[
                        (0.05, 1.0),
                        (0.05, 0.55),
                        (0.15, 0.3),
                        (0.35, 0.15),
                        (0.6, 0.08),
                        (1.0, 0.08),
                    ],
                    traco,
                );
            } else {
                linha(&[(0.05, 1.0), (0.05, 0.08), (1.0, 0.08)], traco);
            }
        }
        Icone::Recolher => linha(&[(0.35, 0.15), (0.7, 0.5), (0.35, 0.85)], traco),
        Icone::Mostrar => linha(&[(0.65, 0.15), (0.3, 0.5), (0.65, 0.85)], traco),
    }
}
