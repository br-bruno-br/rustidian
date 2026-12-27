//! O painel flutuante de estilo: cores, preenchimento, traço, tamanho do texto, pontas de seta,
//! opacidade e cantos.

use super::*;

/// Uma mudança pedida no painel.
enum Estilo {
    Valor(&'static str, Value),
    Cantos(bool),
    Fonte(f64),
    Opacidade { valor: f64, fim: bool },
}

/// O que o painel mostra marcado.
struct Atual {
    geo: Geometria,
    /// O tamanho do primeiro texto da seleção (ou preso nela).
    fonte: Option<f64>,
    /// As pontas da primeira linha ou seta.
    pontas: Option<(Option<String>, Option<String>)>,
}

/// As cores do traço do Excalidraw, como vão para o arquivo e como aparecem.
const CORES_DO_TRACO: [(&str, Color32); 8] = [
    ("#1e1e1e", Color32::from_rgb(0x1e, 0x1e, 0x1e)),
    ("#e03131", Color32::from_rgb(0xe0, 0x31, 0x31)),
    ("#c2255c", Color32::from_rgb(0xc2, 0x25, 0x5c)),
    ("#9c36b5", Color32::from_rgb(0x9c, 0x36, 0xb5)),
    ("#6741d9", Color32::from_rgb(0x67, 0x41, 0xd9)),
    ("#1971c2", Color32::from_rgb(0x19, 0x71, 0xc2)),
    ("#2f9e44", Color32::from_rgb(0x2f, 0x9e, 0x44)),
    ("#f08c00", Color32::from_rgb(0xf0, 0x8c, 0x00)),
];

const CORES_DO_FUNDO: [(&str, Option<Color32>); 8] = [
    ("transparent", None),
    ("#ffc9c9", Some(Color32::from_rgb(0xff, 0xc9, 0xc9))),
    ("#fcc2d7", Some(Color32::from_rgb(0xfc, 0xc2, 0xd7))),
    ("#eebefa", Some(Color32::from_rgb(0xee, 0xbe, 0xfa))),
    ("#d0bfff", Some(Color32::from_rgb(0xd0, 0xbf, 0xff))),
    ("#a5d8ff", Some(Color32::from_rgb(0xa5, 0xd8, 0xff))),
    ("#b2f2bb", Some(Color32::from_rgb(0xb2, 0xf2, 0xbb))),
    ("#ffec99", Some(Color32::from_rgb(0xff, 0xec, 0x99))),
];

/// Os textos selecionados e os presos no que está selecionado.
fn textos_da_selecao(cena: &Cena, ids: &[String]) -> Vec<String> {
    let mut saida: Vec<String> = Vec::new();
    for id in ids {
        if let Some(texto) = texto_de(cena, id)
            && !saida.contains(&texto)
        {
            saida.push(texto);
        }
    }
    saida
}

impl Edicao {
    /// O painel com o estilo do primeiro selecionado; o que se escolhe vale para todos.
    pub(in crate::excalidraw) fn painel_de_estilo(
        &mut self,
        ui: &egui::Ui,
        area: Rect,
        base: &Base,
    ) {
        if self.selecao.is_empty() || self.gesto.is_some() || self.campo.is_some() {
            return;
        }
        let cena = self.cena(base.lido);
        let escolhidos: Vec<&Elemento> = self
            .selecao
            .iter()
            .filter_map(|id| cena.elemento(id))
            .collect();
        let Some(geo) = escolhidos.first().map(|e| e.geo.clone()) else {
            return;
        };
        let fonte = textos_da_selecao(cena, &self.selecao)
            .first()
            .and_then(|id| cena.elemento(id))
            .map(|e| fonte_do_texto(&e.geo).0);
        let pontas = escolhidos
            .iter()
            .find(|e| matches!(e.geo.tipo, Tipo::Linha | Tipo::Seta))
            .map(|e| (e.geo.ponta_inicio.clone(), e.geo.ponta_fim.clone()));
        let atual = Atual { geo, fonte, pontas };
        let mut pedido = None;
        egui::Area::new(ui.scope_id().with(("excalidraw-estilo", base.aba)))
            .order(egui::Order::Middle)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(area.right_top() + Vec2::new(-8.0, 8.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(230.0);
                    // A `Area` limita a altura à do quadro anterior: sem isto o painel não
                    // cresceria quando a seleção passa a pedir mais controles.
                    let alto = (area.height() - 32.0).max(80.0);
                    ui.set_max_height(alto);
                    egui::ScrollArea::vertical()
                        .max_height(alto)
                        .show(ui, |ui| pedido = estilos(ui, &atual));
                });
            });
        if let Some(pedido) = pedido {
            self.estilizar(ui.ctx(), pedido, base.fonte);
            ui.ctx().request_repaint();
        }
    }

    fn estilizar(&mut self, ctx: &egui::Context, pedido: Estilo, fonte: &str) {
        let ids = self.selecao.clone();
        let (feito, fim) = match pedido {
            Estilo::Valor(chave, valor) => (
                self.aplicar(fonte, |cena| cena.definir_estilo(&refs(&ids), chave, valor)),
                true,
            ),
            Estilo::Cantos(redondo) => (
                self.aplicar(fonte, |cena| cena.arredondar(&refs(&ids), redondo)),
                true,
            ),
            Estilo::Fonte(tamanho) => (
                self.aplicar(fonte, |cena| {
                    for id in textos_da_selecao(cena.cena(), &ids) {
                        redimensionar_letra(cena, ctx, &id, tamanho)?;
                    }
                    Ok(())
                }),
                true,
            ),
            // Enquanto o controle é arrastado, só a tela muda.
            Estilo::Opacidade { valor, fim } => (
                self.aplicar(fonte, |cena| {
                    cena.cancelar_passo();
                    cena.definir_estilo(&refs(&ids), "opacity", numero(valor))
                }),
                fim,
            ),
        };
        if feito && fim {
            self.concluir();
            self.focar = true;
        }
    }
}

/// Muda o tamanho da letra de um texto e refaz a caixa dele (e a quebra, se está preso).
fn redimensionar_letra(
    cena: &mut CenaEditavel,
    ctx: &egui::Context,
    id: &str,
    tamanho: f64,
) -> Result<(), ErroEscrita> {
    let Some(e) = cena.elemento(id) else {
        return Ok(());
    };
    let (_, altura_linha, mono) = fonte_do_texto(&e.geo);
    let cru = cru_de(cena.cena(), e);
    let dentro = e.geo.container.clone();
    let largura = dentro
        .as_deref()
        .and_then(|c| cena.elemento(c))
        .filter(|c| !linear(&c.geo))
        .map(|c| (c.geo.largura - 2.0 * FOLGA_DO_TEXTO).max(20.0));
    cena.definir_tamanho_fonte(id, tamanho)?;
    let medido = medir(
        ctx,
        &mostrado(cena.modo(), &cru),
        tamanho,
        altura_linha,
        mono,
        largura,
    );
    cena.alterar_texto(id, &cru, Some(&medido))?;
    if let Some(forma) = dentro
        && cena.elemento(&forma).is_some()
    {
        ajustar_textos_presos(cena, ctx, &forma)?;
        cena.acompanhar(&[&forma])?;
    }
    Ok(())
}

/// Um quadradinho de cor; `None` é "sem cor", riscado.
fn amostra(ui: &mut egui::Ui, nome: String, cor: Option<Color32>, marcada: bool) -> bool {
    let (r, resposta) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::click());
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &nome));
    let visual = ui.visuals();
    let borda = if marcada {
        Stroke::new(2.0, visual.hyperlink_color)
    } else {
        Stroke::new(1.0, visual.weak_text_color())
    };
    let pintor = ui.painter();
    match cor {
        Some(cor) => {
            pintor.rect_filled(r, 4.0, cor);
        }
        None => {
            pintor.line_segment([r.left_bottom(), r.right_top()], borda);
        }
    }
    pintor.add(Shape::closed_line(
        vec![
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ],
        borda,
    ));
    resposta.on_hover_text(nome).clicked()
}

/// Uma fileira de opções exclusivas.
fn opcoes<T: Copy>(ui: &mut egui::Ui, lista: &[(&str, T, bool)]) -> Option<T> {
    let mut escolha = None;
    ui.horizontal_wrapped(|ui| {
        for &(nome, valor, marcada) in lista {
            if ui.selectable_label(marcada, t(nome)).clicked() {
                escolha = Some(valor);
            }
        }
    });
    escolha
}

/// Os controles do painel, com o estilo atual marcado.
fn estilos(ui: &mut egui::Ui, atual: &Atual) -> Option<Estilo> {
    let g = &atual.geo;
    let mut pedido = None;
    ui.label(t("Stroke"));
    ui.horizontal_wrapped(|ui| {
        for (codigo, cor) in CORES_DO_TRACO {
            let nome = format!("{} {codigo}", t("Stroke"));
            if amostra(ui, nome, Some(cor), g.traco.eq_ignore_ascii_case(codigo)) {
                pedido = Some(Estilo::Valor("strokeColor", json!(codigo)));
            }
        }
    });
    ui.label(t("Background"));
    ui.horizontal_wrapped(|ui| {
        let fundo = g.fundo.as_deref().unwrap_or("transparent");
        for (codigo, cor) in CORES_DO_FUNDO {
            let nome = if cor.is_some() {
                format!("{} {codigo}", t("Background"))
            } else {
                t("No background").to_owned()
            };
            if amostra(ui, nome, cor, fundo.eq_ignore_ascii_case(codigo)) {
                pedido = Some(Estilo::Valor("backgroundColor", json!(codigo)));
            }
        }
    });
    ui.label(t("Fill"));
    let preenchimentos = [
        ("Hachure", "hachure", Preenchimento::Hachura),
        ("Cross-hatch", "cross-hatch", Preenchimento::Cruzado),
        ("Solid", "solid", Preenchimento::Solido),
    ]
    .map(|(nome, codigo, qual)| (nome, codigo, g.preenchimento == qual));
    if let Some(codigo) = opcoes(ui, &preenchimentos) {
        pedido = Some(Estilo::Valor("fillStyle", json!(codigo)));
    }
    ui.label(t("Stroke width"));
    let larguras = [
        ("Thin stroke", 1),
        ("Medium stroke", 2),
        ("Thick stroke", 4),
    ]
    .map(|(nome, l)| (nome, l, (g.espessura - f64::from(l)).abs() < 0.01));
    if let Some(largura) = opcoes(ui, &larguras) {
        pedido = Some(Estilo::Valor("strokeWidth", json!(largura)));
    }
    ui.label(t("Stroke style"));
    let tracos = [
        ("Solid line", "solid", EstiloTraco::Solido),
        ("Dashed", "dashed", EstiloTraco::Tracejado),
        ("Dotted", "dotted", EstiloTraco::Pontilhado),
    ]
    .map(|(nome, codigo, qual)| (nome, codigo, g.estilo_traco == qual));
    if let Some(codigo) = opcoes(ui, &tracos) {
        pedido = Some(Estilo::Valor("strokeStyle", json!(codigo)));
    }
    if let Some(fonte) = atual.fonte {
        ui.label(t("Font size"));
        let tamanhos = [
            ("Text S", 16),
            ("Text M", 20),
            ("Text L", 28),
            ("Text XL", 36),
        ]
        .map(|(nome, n)| (nome, n, (fonte - f64::from(n)).abs() < 0.01));
        if let Some(tamanho) = opcoes(ui, &tamanhos) {
            pedido = Some(Estilo::Fonte(f64::from(tamanho)));
        }
    }
    if let Some((inicio, fim)) = &atual.pontas {
        ui.label(t("Arrowheads"));
        for (chave, marcada, nomes) in [
            (
                "startArrowhead",
                inicio,
                [
                    "No start",
                    "Start arrow",
                    "Start triangle",
                    "Start dot",
                    "Start bar",
                ],
            ),
            (
                "endArrowhead",
                fim,
                ["No end", "End arrow", "End triangle", "End dot", "End bar"],
            ),
        ] {
            let pontas = [
                None,
                Some("arrow"),
                Some("triangle"),
                Some("circle"),
                Some("bar"),
            ];
            let lista: Vec<(&str, Option<&str>, bool)> = nomes
                .into_iter()
                .zip(pontas)
                .map(|(nome, ponta)| (nome, ponta, marcada.as_deref() == ponta))
                .collect();
            if let Some(ponta) = opcoes(ui, &lista) {
                pedido = Some(Estilo::Valor(chave, json!(ponta)));
            }
        }
    }
    let mut opacidade = g.opacidade;
    let controle = ui.add(
        egui::Slider::new(&mut opacidade, 0.0..=100.0)
            .step_by(10.0)
            .text(t("Opacity")),
    );
    if controle.changed() || controle.drag_stopped() {
        pedido = Some(Estilo::Opacidade {
            valor: opacidade,
            fim: !controle.dragged(),
        });
    }
    let mut redondo = g.arredondamento.is_some();
    if ui.checkbox(&mut redondo, t("Round corners")).changed() {
        pedido = Some(Estilo::Cantos(redondo));
    }
    pedido
}
