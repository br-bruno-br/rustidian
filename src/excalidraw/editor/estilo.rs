//! A coluna de estilo ao lado do desenho: cores (amostras e código), preenchimento, traço, tamanho
//! do texto, pontas de seta, opacidade e cantos.

use super::*;

/// Uma mudança pedida no painel.
enum Estilo {
    Valor(&'static str, Value),
    /// Uma cor digitada: vai para a seleção de quando o campo ganhou o foco.
    Cor {
        chave: &'static str,
        cor: String,
        ids: Vec<String>,
        /// Só o Enter devolve o foco ao desenho: sair do campo pode ser ir para o outro.
        focar: bool,
    },
    Cantos(bool),
    Fonte(f64),
    Opacidade {
        valor: f64,
        fim: bool,
    },
}

/// O que o painel mostra marcado.
struct Atual {
    geo: Geometria,
    /// O tamanho do primeiro texto da seleção (ou preso nela).
    fonte: Option<f64>,
    /// As pontas da primeira linha ou seta.
    pontas: Option<(Option<String>, Option<String>)>,
}

/// As cores do traço e do fundo do Excalidraw, como vão para o arquivo.
const CORES_DO_TRACO: [&str; 8] = [
    "#1e1e1e", "#e03131", "#c2255c", "#9c36b5", "#6741d9", "#1971c2", "#2f9e44", "#f08c00",
];
const CORES_DO_FUNDO: [&str; 8] = [
    "transparent",
    "#ffc9c9",
    "#fcc2d7",
    "#eebefa",
    "#d0bfff",
    "#a5d8ff",
    "#b2f2bb",
    "#ffec99",
];

/// O que se digita num campo de cor enquanto ele tem o foco.
#[derive(Debug, Clone)]
pub(super) struct CorDigitada {
    texto: String,
    /// O que o campo mostrava ao ganhar o foco.
    inicial: String,
    ids: Vec<String>,
}

/// As duas cores com campo: a chave no arquivo e o nome do campo (para a tela e a acessibilidade).
const CAMPOS_DE_COR: [(&str, &str); 2] = [
    ("strokeColor", "Stroke color code"),
    ("backgroundColor", "Background color code"),
];

/// Os textos selecionados e os presos no que está selecionado.
fn textos_da_selecao(cena: &Cena, ids: &[String]) -> Vec<String> {
    let pedidos: HashSet<&str> = ids.iter().map(String::as_str).collect();
    cena.vivos()
        .filter(|t| {
            t.geo.tipo == Tipo::Texto
                && (pedidos.contains(t.id.as_str())
                    || t.geo
                        .container
                        .as_deref()
                        .is_some_and(|c| pedidos.contains(c)))
        })
        .map(|t| t.id.clone())
        .collect()
}

impl Edicao {
    /// O estilo do primeiro selecionado, na coluna `ui`; o que se escolhe vale para todos.
    pub(in crate::excalidraw) fn painel_de_estilo(&mut self, ui: &mut egui::Ui, base: &Base) {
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
        if let Some(pedido) = estilos(ui, &atual, &self.selecao, &mut self.cores) {
            // No meio de um gesto ou com o campo aberto o painel só mostra.
            if self.gesto.is_none() && self.campo.is_none() {
                self.estilizar(ui.ctx(), pedido, base.fonte);
                ui.ctx().request_repaint();
            }
        }
    }

    /// Aplica o que ficou digitado nos campos de cor: o clique no desenho muda a seleção antes
    /// de o painel ver o campo perder o foco.
    pub(in crate::excalidraw) fn confirmar_cores(&mut self, ctx: &egui::Context, fonte: &str) {
        for (i, (chave, _)) in CAMPOS_DE_COR.into_iter().enumerate() {
            let Some(digitada) = self.cores[i].take() else {
                continue;
            };
            if digitada.texto != digitada.inicial
                && let Some(cor) = desenho::normalizar_cor(&digitada.texto)
                && self.gesto.is_none()
                && self.campo.is_none()
            {
                let pedido = Estilo::Cor {
                    chave,
                    cor,
                    ids: digitada.ids,
                    focar: false,
                };
                self.estilizar(ctx, pedido, fonte);
            }
        }
    }

    fn estilizar(&mut self, ctx: &egui::Context, pedido: Estilo, fonte: &str) {
        let ids = self.selecao.clone();
        let mut focar = true;
        let (feito, fim) = match pedido {
            Estilo::Valor(chave, valor) => (
                self.aplicar(fonte, |cena| cena.definir_estilo(&refs(&ids), chave, valor)),
                true,
            ),
            Estilo::Cor {
                chave,
                cor,
                ids,
                focar: devolver,
            } => {
                focar = devolver;
                let feito = self.aplicar(fonte, |cena| {
                    cena.definir_estilo(&refs(&ids), chave, json!(cor))
                });
                (feito, true)
            }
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
            self.focar |= focar;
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
    let (atual, altura_linha, mono) = fonte_do_texto(&e.geo);
    // O tamanho que já é o dele não remede a caixa.
    if (atual - tamanho).abs() < 0.01 {
        return Ok(());
    }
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

/// Um quadradinho de cor, como ela aparece no desenho (no tema escuro, invertida como a vista
/// faz); `None` é "sem cor", riscado.
fn amostra(ui: &mut egui::Ui, nome: String, codigo: &str, marcada: bool) -> bool {
    let (r, resposta) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
    resposta.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, marcada, &nome));
    let visual = ui.visuals();
    let cor = desenho::ler_cor(codigo).map(|cor| {
        let cor = if visual.dark_mode {
            desenho::escurecer(cor)
        } else {
            cor
        };
        Color32::from_rgb(cor.r, cor.g, cor.b)
    });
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

/// As oito cores, em duas fileiras de quatro.
fn cores(ui: &mut egui::Ui, rotulo: &str, lista: &[&str; 8], atual: &str) -> Option<String> {
    let mut escolha = None;
    ui.label(t(rotulo));
    for fileira in lista.chunks(4) {
        ui.horizontal(|ui| {
            for &codigo in fileira {
                let nome = if codigo == "transparent" {
                    t("No background").to_owned()
                } else {
                    format!("{} {codigo}", t(rotulo))
                };
                if amostra(ui, nome, codigo, atual.eq_ignore_ascii_case(codigo)) {
                    escolha = Some(codigo.to_owned());
                }
            }
        });
    }
    escolha
}

/// O código da cor, abaixo das amostras: mostra a atual e aceita `#rgb`, `#rrggbb` ou
/// `transparent`. Vale com o Enter ou ao sair do campo; o que não é cor é recusado.
fn campo_de_cor(
    ui: &mut egui::Ui,
    (chave, nome): (&'static str, &str),
    atual: &str,
    ids: &[String],
    digitada: &mut Option<CorDigitada>,
) -> Option<Estilo> {
    let id = ui.make_persistent_id(("excalidraw-cor", chave));
    let mut texto = digitada
        .as_ref()
        .map_or_else(|| atual.to_owned(), |d| d.texto.clone());
    let resposta = ui
        .add(
            egui::TextEdit::singleline(&mut texto)
                .id(id)
                .hint_text("#rrggbb")
                .char_limit(16)
                .desired_width(100.0),
        )
        .accessible_name(t(nome));
    if resposta.gained_focus()
        && let Some(mut estado) = egui::widgets::text_edit::TextEditState::load(ui.ctx(), id)
    {
        // Tudo marcado: o que se digita substitui o código atual.
        let tudo = egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(texto.chars().count()),
        );
        estado.cursor.set_char_range(Some(tudo));
        estado.store(ui.ctx(), id);
    }
    if resposta.has_focus() {
        if desenho::normalizar_cor(&texto).is_none() {
            ui.painter().rect_stroke(
                resposta.rect,
                2.0,
                Stroke::new(1.0, ui.visuals().error_fg_color),
                egui::StrokeKind::Outside,
            );
            resposta.clone().on_hover_text(t("Not a color"));
        }
        match digitada {
            Some(d) => d.texto = texto,
            None => {
                *digitada = Some(CorDigitada {
                    texto,
                    inicial: atual.to_owned(),
                    ids: ids.to_vec(),
                });
            }
        }
        return None;
    }
    let saiu = digitada.take()?;
    let (enter, escape) = ui.input(|i| {
        (
            i.key_pressed(egui::Key::Enter),
            i.key_pressed(egui::Key::Escape),
        )
    });
    if !resposta.lost_focus() || escape || (!enter && saiu.texto == saiu.inicial) {
        return None;
    }
    let cor = desenho::normalizar_cor(&saiu.texto)?;
    Some(Estilo::Cor {
        chave,
        cor,
        ids: saiu.ids,
        focar: enter,
    })
}

/// Uma fileira de opções exclusivas, cada uma um desenho com o nome na dica.
fn opcoes<T: Copy>(ui: &mut egui::Ui, lista: &[(&str, Icone, T, bool)]) -> Option<T> {
    let mut escolha = None;
    ui.horizontal(|ui| {
        for &(nome, icone, valor, marcada) in lista {
            if icones::botao(ui, icone, t(nome), marcada, true).clicked() {
                escolha = Some(valor);
            }
        }
    });
    escolha
}

/// Os controles do painel, com o estilo atual marcado.
fn estilos(
    ui: &mut egui::Ui,
    atual: &Atual,
    ids: &[String],
    digitadas: &mut [Option<CorDigitada>; 2],
) -> Option<Estilo> {
    let g = &atual.geo;
    let mut pedido = None;
    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
    let [do_traco, do_fundo] = digitadas;
    if let Some(codigo) = cores(ui, "Stroke", &CORES_DO_TRACO, &g.traco) {
        pedido = Some(Estilo::Valor("strokeColor", json!(codigo)));
    }
    if let Some(digitado) = campo_de_cor(ui, CAMPOS_DE_COR[0], &g.traco, ids, do_traco) {
        pedido = Some(digitado);
    }
    let fundo = g.fundo.as_deref().unwrap_or("transparent");
    if let Some(codigo) = cores(ui, "Background", &CORES_DO_FUNDO, fundo) {
        pedido = Some(Estilo::Valor("backgroundColor", json!(codigo)));
    }
    if let Some(digitado) = campo_de_cor(ui, CAMPOS_DE_COR[1], fundo, ids, do_fundo) {
        pedido = Some(digitado);
    }
    ui.label(t("Fill"));
    let preenchimentos = [
        ("Hachure", Icone::Riscado, "hachure", Preenchimento::Hachura),
        (
            "Cross-hatch",
            Icone::Cruzado,
            "cross-hatch",
            Preenchimento::Cruzado,
        ),
        ("Solid", Icone::Cheio, "solid", Preenchimento::Solido),
    ]
    .map(|(nome, icone, codigo, qual)| (nome, icone, codigo, g.preenchimento == qual));
    if let Some(codigo) = opcoes(ui, &preenchimentos) {
        pedido = Some(Estilo::Valor("fillStyle", json!(codigo)));
    }
    ui.label(t("Stroke width"));
    let larguras = [
        ("Thin stroke", 1u8),
        ("Medium stroke", 2),
        ("Thick stroke", 4),
    ]
    .map(|(nome, l)| {
        let marcada = (g.espessura - f64::from(l)).abs() < 0.01;
        (nome, Icone::Espessura(l), l, marcada)
    });
    if let Some(largura) = opcoes(ui, &larguras) {
        pedido = Some(Estilo::Valor("strokeWidth", json!(largura)));
    }
    ui.label(t("Stroke style"));
    let tracos = [
        ("Solid line", Icone::Continuo, "solid", EstiloTraco::Solido),
        ("Dashed", Icone::Tracejado, "dashed", EstiloTraco::Tracejado),
        (
            "Dotted",
            Icone::Pontilhado,
            "dotted",
            EstiloTraco::Pontilhado,
        ),
    ]
    .map(|(nome, icone, codigo, qual)| (nome, icone, codigo, g.estilo_traco == qual));
    if let Some(codigo) = opcoes(ui, &tracos) {
        pedido = Some(Estilo::Valor("strokeStyle", json!(codigo)));
    }
    if let Some(fonte) = atual.fonte {
        ui.label(t("Font size"));
        let tamanhos = [
            ("Text S", 16u8),
            ("Text M", 20),
            ("Text L", 28),
            ("Text XL", 36),
        ]
        .map(|(nome, n)| {
            // "Texto P": o desenho do botão é a última palavra.
            let letra = t(nome).rsplit(' ').next().unwrap_or(nome);
            let marcada = (fonte - f64::from(n)).abs() < 0.01;
            (nome, Icone::Letra(letra), n, marcada)
        });
        if let Some(tamanho) = opcoes(ui, &tamanhos) {
            pedido = Some(Estilo::Fonte(f64::from(tamanho)));
        }
    }
    if let Some((inicio, fim)) = &atual.pontas {
        ui.label(t("Arrowheads"));
        for (chave, marcada, no_inicio, nomes) in [
            (
                "startArrowhead",
                inicio,
                true,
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
                false,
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
            let mut lista = [("", Icone::Continuo, None, false); 5];
            for ((item, nome), qual) in lista.iter_mut().zip(nomes).zip(pontas) {
                let icone = Icone::Ponta { qual, no_inicio };
                *item = (nome, icone, qual, marcada.as_deref() == qual);
            }
            if let Some(ponta) = opcoes(ui, &lista) {
                pedido = Some(Estilo::Valor(chave, json!(ponta)));
            }
        }
    }
    ui.label(t("Opacity"));
    let mut opacidade = g.opacidade;
    let controle = ui
        .scope(|ui| {
            // O trilho precisa aparecer sobre o fundo da coluna.
            let trilho = ui.visuals().weak_text_color().gamma_multiply(0.6);
            ui.visuals_mut().widgets.inactive.bg_fill = trilho;
            ui.spacing_mut().slider_width = 110.0;
            let controle = ui.add(
                egui::Slider::new(&mut opacidade, 0.0..=100.0)
                    .step_by(10.0)
                    .trailing_fill(true),
            );
            controle
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, t("Opacity")));
            controle
        })
        .inner;
    if controle.changed() || controle.drag_stopped() {
        pedido = Some(Estilo::Opacidade {
            valor: opacidade,
            fim: !controle.dragged(),
        });
    }
    ui.label(t("Round corners"));
    let cantos = [("Sharp corners", false), ("Round corners", true)].map(|(nome, redondo)| {
        let marcada = g.arredondamento.is_some() == redondo;
        (nome, Icone::Canto { redondo }, redondo, marcada)
    });
    if let Some(redondo) = opcoes(ui, &cantos) {
        pedido = Some(Estilo::Cantos(redondo));
    }
    pedido
}
