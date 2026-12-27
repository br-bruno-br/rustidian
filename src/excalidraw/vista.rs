//! A aba de desenho e o desenho embutido numa nota (`![[x.excalidraw]]`).
//! Zoom com Ctrl+roda (ou pinça) no ponteiro, roda para rolar, botão do meio ou Espaço+arrastar
//! para mover, "Ajustar", "Ver como Markdown" e "Exportar SVG…". Com a edição ligada, a aba
//! também edita (`editor.rs`); o desenho embutido é só para ver.
//!
//! Nada aqui toca no documento: a vista recebe o texto emprestado (`&str`) e devolve pedidos
//! (`Saida`) para o app, entre eles o texto novo ao fim de um gesto. A câmera vive na memória,
//! por aba, e nunca vai para o arquivo.

use super::cena::{Alinhamento, Cena};
use super::desenho::{self, Caixa, Cor, Fonte, Imagem, Pintura, Ponto, Prim, Texto};
use super::editor::{Base, Edicao, Ferramenta};
use super::exportar::{self, Aviso, Exportacao, Trabalho};
use super::{Envelope, ModoTexto, nome_de_desenho_puro, resolver_desenho, texto_novo};
use crate::{i18n::t, vault::Vault};
use eframe::egui::{
    self, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2,
    emath::TSTransform,
    epaint::{TextShape, Vertex},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
};

const ZOOM_MIN: f32 = 0.1;
const ZOOM_MAX: f32 = 30.0;
/// A folga em volta do desenho no "Ajustar", em pontos da tela.
const MARGEM: f32 = 40.0;
/// Acima disto o arquivo é lido numa thread, com "Abrindo desenho…" na tela.
const ARQUIVO_GRANDE: usize = 256 * 1024;
/// A altura máxima de um desenho embutido numa nota.
const ALTURA_DO_EMBUTIDO: f32 = 600.0;
/// A folga do desenho embutido, em unidades do desenho.
const FOLGA_DO_EMBUTIDO: f64 = 8.0;
/// O maior corpo de fonte pedido ao atlas; acima disso o texto é ampliado.
const MAIOR_CORPO: f32 = 96.0;

/// O que a aba pede ao app depois de um quadro.
#[derive(Default)]
pub struct Saida {
    /// O botão "Ver como Markdown".
    pub ver_markdown: bool,
    /// Um link de `embeddable`/`iframe` em que se clicou.
    pub seguir: Option<String>,
    pub aviso: Option<String>,
    pub erro: Option<String>,
    /// O texto novo do documento, ao fim de um gesto de edição.
    pub novo_texto: Option<String>,
    /// Retângulos para o `ui_probe` do app.
    pub marcas: Vec<(&'static str, Rect)>,
}

struct Desenho {
    cena: Cena,
    modo: ModoTexto,
}

fn ler(caminho: &Path, texto: &str) -> Result<Desenho, String> {
    let envelope = Envelope::ler_arquivo(caminho, texto).map_err(|erro| erro.to_string())?;
    let cena = Cena::de(&envelope).map_err(|erro| erro.to_string())?;
    Ok(Desenho {
        cena,
        modo: envelope.modo,
    })
}

enum Carga {
    Abrindo(Receiver<Result<Desenho, String>>),
    Pronta(Box<Desenho>),
    Erro(String),
}

/// O que se guarda de uma aba de desenho.
pub struct Estado {
    caminho: PathBuf,
    /// O texto do documento de onde a cena saiu: se muda, relê.
    fonte: String,
    carga: Carga,
    /// A pintura, com o tema (claro ou escuro) e a revisão da cena em que foi feita.
    pintura: Option<(bool, u64, Arc<Pintura>)>,
    /// O ponto do desenho que fica no canto de cima à esquerda.
    pan: [f64; 2],
    zoom: f32,
    ajustar: bool,
    area: Rect,
    /// Caminho do `[[...]]` → URI do arquivo do cofre.
    uris: HashMap<String, String>,
    edicao: Edicao,
}

impl Estado {
    fn novo(ctx: &egui::Context, caminho: &Path, texto: &str) -> Self {
        let carga = if texto.len() > ARQUIVO_GRANDE {
            let (envio, recebo) = mpsc::channel();
            let (arquivo, conteudo) = (caminho.to_owned(), texto.to_owned());
            let ctx = ctx.clone();
            let criada = std::thread::Builder::new()
                .name("excalidraw-ler".into())
                .spawn(move || {
                    let _ = envio.send(ler(&arquivo, &conteudo));
                    ctx.request_repaint();
                });
            match criada {
                Ok(_) => Carga::Abrindo(recebo),
                Err(erro) => Carga::Erro(erro.to_string()),
            }
        } else {
            match ler(caminho, texto) {
                Ok(desenho) => Carga::Pronta(Box::new(desenho)),
                Err(erro) => Carga::Erro(erro),
            }
        };
        Self {
            caminho: caminho.to_owned(),
            fonte: texto.to_owned(),
            carga,
            pintura: None,
            pan: [0.0, 0.0],
            zoom: 1.0,
            ajustar: true,
            area: Rect::NOTHING,
            uris: HashMap::new(),
            edicao: Edicao::default(),
        }
    }

    fn receber(&mut self) {
        let resultado = match &self.carga {
            Carga::Abrindo(recebo) => match recebo.try_recv() {
                Ok(resultado) => resultado,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    Err(t("The drawing could not be opened").to_owned())
                }
            },
            _ => return,
        };
        self.carga = match resultado {
            Ok(desenho) => Carga::Pronta(Box::new(desenho)),
            Err(erro) => Carga::Erro(erro),
        };
    }

    /// O erro de leitura, se o desenho não abriu.
    pub fn erro(&self) -> Option<&str> {
        match &self.carga {
            Carga::Erro(erro) => Some(erro),
            _ => None,
        }
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn pan(&self) -> [f64; 2] {
        self.pan
    }

    /// Onde o desenho é pintado, em pontos da tela.
    pub fn area(&self) -> Rect {
        self.area
    }

    /// Quantos elementos estão sendo pintados.
    pub fn itens(&self) -> usize {
        self.pintura
            .as_ref()
            .map_or(0, |(_, _, pintura)| pintura.itens.len())
    }

    /// Os ids selecionados na edição.
    pub fn selecao(&self) -> &[String] {
        &self.edicao.selecao
    }

    /// Fecha o gesto de edição: o texto novo sai em `saida` para o app salvar.
    fn gravar(&mut self, saida: &mut Saida) {
        if let Some(erro) = self.edicao.erro.take() {
            saida.erro = Some(erro);
        }
        if !std::mem::take(&mut self.edicao.pendente) {
            return;
        }
        let Some(cena) = self.edicao.cena.as_ref() else {
            return;
        };
        match texto_novo(&self.fonte, cena) {
            Ok(Some(novo)) => {
                if let Carga::Pronta(lido) = &mut self.carga {
                    lido.cena = cena.cena().clone();
                }
                self.fonte.clone_from(&novo);
                saida.novo_texto = Some(novo);
            }
            Ok(None) => {}
            // O que não se grava também não fica na tela.
            Err(erro) => {
                saida.erro = Some(erro.to_string());
                self.edicao.cena = None;
                self.pintura = None;
            }
        }
    }

    /// Os dados para exportar o desenho como está (sempre no tema claro: é um documento).
    fn trabalho(&self, vault: Option<&Vault>) -> Option<Trabalho> {
        let Carga::Pronta(desenho) = &self.carga else {
            return None;
        };
        let pintura = desenho::pintar(&desenho.cena, desenho.modo, false);
        let mut imagens = HashMap::new();
        if let Some(vault) = vault {
            for prim in pintura.itens.iter().flat_map(|item| &item.prims) {
                if let Prim::Imagem(imagem) = prim
                    && let Fonte::Cofre(escrito) = &imagem.fonte
                    && let Some(arquivo) = vault.resolve_attachment(&self.caminho, escrito)
                {
                    imagens.insert(escrito.clone(), arquivo);
                }
            }
        }
        Some(Trabalho {
            pintura,
            fundo: desenho::cor_de_fundo(&desenho.cena),
            imagens,
            nome: exportar::nome_do_arquivo(&self.caminho),
        })
    }
}

/// As abas de desenho abertas e a exportação em andamento.
#[derive(Default)]
pub struct Gerente {
    abas: HashMap<u64, Estado>,
    pub exportacao: Exportacao,
}

impl Gerente {
    pub fn estado(&self, aba: u64) -> Option<&Estado> {
        self.abas.get(&aba)
    }

    /// Uma vez por quadro do app: o fim de uma exportação.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Aviso> {
        self.exportacao.poll(ctx)
    }

    /// Desenha a aba `aba`, que mostra o documento `caminho` com o texto `texto`. Com `editar`
    /// desligado, a aba é só para ver.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        aba: u64,
        caminho: &Path,
        texto: &str,
        vault: Option<&Vault>,
        editar: bool,
    ) -> Saida {
        let ctx = ui.ctx().clone();
        let guardado = self
            .abas
            .get(&aba)
            .map(|estado| (estado.caminho == caminho, estado.fonte == texto));
        if guardado != Some((true, true)) {
            let mut novo = Estado::novo(&ctx, caminho, texto);
            // O mesmo arquivo mudou por fora (ou foi editado como Markdown): a câmera fica.
            if let Some((true, _)) = guardado
                && let Some(antigo) = self.abas.get(&aba)
            {
                (novo.pan, novo.zoom, novo.ajustar) = (antigo.pan, antigo.zoom, antigo.ajustar);
                novo.edicao.herdar(&antigo.edicao);
            }
            self.abas.insert(aba, novo);
        }
        let mut saida = Saida::default();
        let ocupada = self.exportacao.ocupada();
        let Some(estado) = self.abas.get_mut(&aba) else {
            return saida;
        };
        estado.receber();
        if !editar && estado.edicao.cena.is_some() {
            estado.edicao = Edicao::default();
            estado.pintura = None;
        }

        let pronta = matches!(estado.carga, Carga::Pronta(_));
        let mut exportar = false;
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let ajustar = ui.add_enabled(pronta, egui::Button::new(t("Fit")));
            saida.marcas.push(("excalidraw-ajustar", ajustar.rect));
            if ajustar.clicked() {
                estado.ajustar = true;
                ui.ctx().request_repaint();
            }
            let markdown = ui.button(t("View as Markdown"));
            saida.marcas.push(("excalidraw-markdown", markdown.rect));
            saida.ver_markdown = markdown.clicked();
            let botao = ui.add_enabled(pronta && !ocupada, egui::Button::new(t("Export SVG…")));
            saida.marcas.push(("excalidraw-exportar", botao.rect));
            exportar = botao.clicked();
            if pronta {
                ui.weak(format!("{:.0}%", estado.zoom * 100.0));
            }
        });
        if editar && pronta {
            estado
                .edicao
                .barra(ui, nome_de_desenho_puro(caminho), &mut saida.marcas);
        }
        ui.add_space(4.0);

        let erro = estado.erro().map(str::to_owned);
        if let Some(erro) = erro {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new(t("The drawing could not be opened")).strong());
                ui.label(erro);
                ui.weak(t("Use View as Markdown to see the file as text."));
            });
        } else if matches!(estado.carga, Carga::Abrindo(_)) {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.spinner();
                ui.label(t("Opening drawing…"));
            });
        } else {
            tela(ui, estado, vault, &mut saida, editar.then_some(aba));
            estado.gravar(&mut saida);
        }

        if exportar && let Some(trabalho) = estado.trabalho(vault) {
            match self.exportacao.iniciar(&ctx, trabalho) {
                Ok(()) => saida.aviso = Some(t("Exporting the drawing as SVG…").to_owned()),
                Err(erro) => saida.erro = Some(erro),
            }
        }
        saida
    }
}

/// O ponto do desenho no canto e o zoom que fazem a caixa caber em `tamanho`, sem passar de 100%.
fn ajuste(caixa: Option<Caixa>, tamanho: Vec2) -> ([f64; 2], f32) {
    let Some(caixa) = caixa else {
        return ([0.0, 0.0], 1.0);
    };
    let largura = (caixa.largura() as f32).max(1.0);
    let altura = (caixa.altura() as f32).max(1.0);
    let zoom = ((tamanho.x - 2.0 * MARGEM) / largura)
        .min((tamanho.y - 2.0 * MARGEM) / altura)
        .clamp(ZOOM_MIN, 1.0);
    let centro = [(caixa.x0 + caixa.x1) / 2.0, (caixa.y0 + caixa.y1) / 2.0];
    (
        [
            centro[0] - f64::from(tamanho.x / 2.0 / zoom),
            centro[1] - f64::from(tamanho.y / 2.0 / zoom),
        ],
        zoom,
    )
}

#[derive(Clone, Copy)]
pub(super) struct Camera {
    origem: Pos2,
    pan: [f64; 2],
    pub(super) zoom: f32,
}

impl Camera {
    pub(super) fn tela(&self, p: Ponto) -> Pos2 {
        Pos2::new(
            self.origem.x + (p[0] - self.pan[0]) as f32 * self.zoom,
            self.origem.y + (p[1] - self.pan[1]) as f32 * self.zoom,
        )
    }

    pub(super) fn desenho(&self, p: Pos2) -> Ponto {
        [
            self.pan[0] + f64::from((p.x - self.origem.x) / self.zoom),
            self.pan[1] + f64::from((p.y - self.origem.y) / self.zoom),
        ]
    }
}

/// A pintura guardada, refeita quando o tema ou a cena mudam.
fn pintura_de(
    guardada: &mut Option<(bool, u64, Arc<Pintura>)>,
    cena: &Cena,
    modo: ModoTexto,
    revisao: u64,
    escuro: bool,
) -> Arc<Pintura> {
    match guardada {
        Some((tema, qual, pintura)) if *tema == escuro && *qual == revisao => pintura.clone(),
        _ => {
            let nova = Arc::new(desenho::pintar(cena, modo, escuro));
            *guardada = Some((escuro, revisao, nova.clone()));
            nova
        }
    }
}

/// A tela do desenho: câmera, gestos e pintura. `editar` traz o id da aba quando se pode editar.
fn tela(
    ui: &mut egui::Ui,
    estado: &mut Estado,
    vault: Option<&Vault>,
    saida: &mut Saida,
    editar: Option<u64>,
) {
    let escuro = ui.visuals().dark_mode;
    let Carga::Pronta(lido) = &estado.carga else {
        return;
    };
    let pintura = pintura_de(
        &mut estado.pintura,
        estado.edicao.cena(&lido.cena),
        lido.modo,
        estado.edicao.revisao(),
        escuro,
    );
    let fundo = desenho::cor_de_fundo(&lido.cena);

    let area = ui.available_rect_before_wrap();
    // O id é fixo para o foco (e o teclado) ficar no desenho entre os quadros.
    let resposta = match editar {
        Some(aba) => {
            ui.advance_cursor_after_rect(area);
            let id = ui.scope_id().with(("excalidraw-canvas", aba));
            ui.interact(area, id, Sense::click_and_drag())
        }
        None => ui.allocate_rect(area, Sense::click_and_drag()),
    };
    resposta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Image, true, t("Excalidraw drawing"))
    });
    saida.marcas.push(("excalidraw-tela", area));
    estado.area = area;
    if estado.ajustar && area.width() > 2.0 * MARGEM && area.height() > 2.0 * MARGEM {
        estado.ajustar = false;
        (estado.pan, estado.zoom) = ajuste(pintura.caixa, area.size());
    }

    // Ctrl+roda e pinça: zoom no ponteiro. Roda sozinha: rola (com Shift, para os lados).
    let ponteiro = ui.input(|input| input.pointer.hover_pos());
    if resposta.hovered() {
        let (fator, roda) = ui.input(|input| (input.zoom_delta(), input.smooth_scroll_delta));
        if (fator - 1.0).abs() > 1e-4 {
            if let Some(ponteiro) = ponteiro {
                let antes = Camera {
                    origem: area.min,
                    pan: estado.pan,
                    zoom: estado.zoom,
                }
                .desenho(ponteiro);
                estado.zoom = (estado.zoom * fator).clamp(ZOOM_MIN, ZOOM_MAX);
                let deslocado = (ponteiro - area.min) / estado.zoom;
                estado.pan = [
                    antes[0] - f64::from(deslocado.x),
                    antes[1] - f64::from(deslocado.y),
                ];
                ui.ctx().request_repaint();
            }
        } else if roda != Vec2::ZERO {
            estado.pan[0] -= f64::from(roda.x / estado.zoom);
            estado.pan[1] -= f64::from(roda.y / estado.zoom);
        }
        if roda != Vec2::ZERO {
            ui.input_mut(|input| input.smooth_scroll_delta = Vec2::ZERO);
        }
    }

    // Mover: botão do meio, ou Espaço+arrastar.
    let espaco =
        !ui.ctx().text_edit_focused() && ui.input(|input| input.key_down(egui::Key::Space));
    if resposta.dragged_by(egui::PointerButton::Middle)
        || espaco && resposta.dragged_by(egui::PointerButton::Primary)
    {
        let delta = resposta.drag_delta();
        estado.pan[0] -= f64::from(delta.x / estado.zoom);
        estado.pan[1] -= f64::from(delta.y / estado.zoom);
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if espaco && resposta.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }

    let camera = Camera {
        origem: area.min,
        pan: estado.pan,
        zoom: estado.zoom,
    };
    let link_em = |posicao: Pos2| {
        let ponto = camera.desenho(posicao);
        pintura
            .itens
            .iter()
            .rev()
            .filter(|item| item.caixa.contem(ponto))
            .find_map(|item| item.link.as_deref())
    };
    // Com uma ferramenta de criar na mão, o clique não segue link.
    let selecionando = editar.is_none() || estado.edicao.ferramenta == Ferramenta::Selecao;
    if !espaco && selecionando && resposta.hovered() && ponteiro.and_then(link_em).is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if !espaco
        && selecionando
        && resposta.clicked_by(egui::PointerButton::Primary)
        && let Some(link) = resposta.interact_pointer_pos().and_then(link_em)
    {
        saida.seguir = Some(destino_do_link(link).to_owned());
    }

    let base = editar.map(|aba| Base {
        lido: &lido.cena,
        fonte: &estado.fonte,
        vault,
        aba,
    });
    if let Some(base) = &base {
        estado.edicao.interagir(ui, &resposta, camera, base, espaco);
    }
    // Um gesto deste quadro já aparece nele.
    let pintura = pintura_de(
        &mut estado.pintura,
        estado.edicao.cena(&lido.cena),
        lido.modo,
        estado.edicao.revisao(),
        escuro,
    );

    let pintor = ui.painter_at(area);
    // No tema escuro o fundo é o do app.
    if !escuro {
        pintor.rect_filled(area, 0.0, cor32(fundo));
    }
    let caminho = &estado.caminho;
    let uris = &mut estado.uris;
    let mut resolver = |fonte: &Fonte| {
        if let Fonte::Cofre(escrito) = fonte {
            if let Some(uri) = uris.get(escrito) {
                return Some(uri.clone());
            }
            let uri = uri_da_imagem(vault, caminho, fonte)?;
            uris.insert(escrito.clone(), uri.clone());
            return Some(uri);
        }
        uri_da_imagem(vault, caminho, fonte)
    };
    pintar_itens(ui.ctx(), &pintor, camera, &pintura, area, &mut resolver);
    if let Some(base) = &base {
        let visual = ui.visuals();
        let (cor, miolo) = (visual.hyperlink_color, visual.extreme_bg_color);
        estado
            .edicao
            .pintar_sobre(&pintor, camera, &lido.cena, cor, miolo);
        if estado.edicao.dono(resposta.id) {
            estado.edicao.painel_de_estilo(ui, area, base);
            estado.edicao.campo_de_texto(ui, camera, area, base);
            let centro = camera.desenho(area.center());
            estado.edicao.escolher_imagem(ui.ctx(), centro, base);
        }
    }
}

/// `[[Nota]]` → `Nota`; um endereço fica como está.
fn destino_do_link(link: &str) -> &str {
    link.strip_prefix("[[")
        .and_then(|resto| resto.strip_suffix("]]"))
        .unwrap_or(link)
}

fn uri_da_imagem(vault: Option<&Vault>, desenho: &Path, fonte: &Fonte) -> Option<String> {
    match fonte {
        Fonte::Cofre(escrito) => vault?
            .resolve_attachment(desenho, escrito)
            .map(|arquivo| format!("file://{}", arquivo.display())),
        Fonte::DataUrl(url) => crate::assets::data_image_uri(url),
        Fonte::Web(_) | Fonte::Equacao(_) | Fonte::Nenhuma => None,
    }
}

fn cor32(cor: Cor) -> Color32 {
    Color32::from_rgba_unmultiplied(cor.r, cor.g, cor.b, cor.a)
}

fn pintar_itens(
    ctx: &egui::Context,
    pintor: &egui::Painter,
    camera: Camera,
    pintura: &Pintura,
    visivel: Rect,
    resolver: &mut dyn FnMut(&Fonte) -> Option<String>,
) {
    for item in &pintura.itens {
        let caixa = Rect::from_min_max(
            camera.tela([item.caixa.x0, item.caixa.y0]),
            camera.tela([item.caixa.x1, item.caixa.y1]),
        );
        // A folga cobre a espessura dos traços e a largura estimada dos textos.
        if !caixa.expand(60.0 + caixa.width() * 0.2).intersects(visivel) {
            continue;
        }
        for prim in &item.prims {
            match prim {
                Prim::Area { pontos, cor } => pintar_area(pintor, camera, pontos, cor32(*cor)),
                Prim::Traco {
                    pontos,
                    fechado,
                    espessura,
                    cor,
                } => {
                    let traco =
                        Stroke::new((*espessura as f32 * camera.zoom).max(0.5), cor32(*cor));
                    let tela: Vec<Pos2> = pontos.iter().map(|&p| camera.tela(p)).collect();
                    pintor.add(if *fechado {
                        Shape::closed_line(tela, traco)
                    } else {
                        Shape::line(tela, traco)
                    });
                }
                Prim::Texto(texto) => pintar_texto(pintor, camera, texto),
                Prim::Imagem(imagem) => pintar_imagem(ctx, pintor, camera, imagem, resolver),
            }
        }
    }
}

fn pintar_area(pintor: &egui::Painter, camera: Camera, pontos: &[Ponto], cor: Color32) {
    if pontos.len() < 3 {
        return;
    }
    let mut tela: Vec<Pos2> = pontos.iter().map(|&p| camera.tela(p)).collect();
    if desenho::e_convexo(pontos) {
        // O egui espera o polígono no sentido horário da tela.
        if desenho::area_com_sinal(pontos) < 0.0 {
            tela.reverse();
        }
        pintor.add(Shape::convex_polygon(tela, cor, Stroke::NONE));
        return;
    }
    let mut malha = egui::Mesh::default();
    for posicao in tela {
        malha.colored_vertex(posicao, cor);
    }
    for [a, b, c] in desenho::triangular(pontos) {
        malha.add_triangle(a as u32, b as u32, c as u32);
    }
    pintor.add(Shape::mesh(malha));
}

fn pintar_texto(pintor: &egui::Painter, camera: Camera, texto: &Texto) {
    let tamanho = texto.tamanho as f32 * camera.zoom;
    // Pequeno demais para ler (ou um número impossível): não pinta.
    if !(2.0..=20_000.0).contains(&tamanho) {
        return;
    }
    let corpo = (tamanho.min(MAIOR_CORPO) * 4.0).round() / 4.0;
    let escala = tamanho / corpo;
    let fonte = if texto.mono {
        FontId::monospace(corpo)
    } else {
        FontId::proportional(corpo)
    };
    let cor = cor32(texto.cor);
    // Unidades do desenho por ponto do texto diagramado.
    let por_ponto = f64::from(escala / camera.zoom);
    for (i, linha) in texto.linhas.iter().enumerate() {
        if linha.is_empty() {
            continue;
        }
        let diagramado = pintor.layout_no_wrap(linha.clone(), fonte.clone(), cor);
        let largura = f64::from(diagramado.size().x) * por_ponto;
        let altura = f64::from(diagramado.size().y) * por_ponto;
        let x = match texto.alinhamento {
            Alinhamento::Esquerda => texto.x,
            Alinhamento::Centro => texto.x - largura / 2.0,
            Alinhamento::Direita => texto.x - largura,
        };
        let y = texto.y + i as f64 * texto.altura_linha + (texto.altura_linha - altura) / 2.0;
        let posicao = camera.tela(desenho::girar([x, y], texto.centro, texto.angulo));
        let mut forma = TextShape::new(
            Pos2::new(posicao.x / escala, posicao.y / escala),
            diagramado,
            cor,
        );
        forma.angle = texto.angulo as f32;
        let mut forma = Shape::Text(forma);
        if escala != 1.0 {
            forma.transform(TSTransform::from_scaling(escala));
        }
        pintor.add(forma);
    }
}

fn pintar_imagem(
    ctx: &egui::Context,
    pintor: &egui::Painter,
    camera: Camera,
    imagem: &Imagem,
    resolver: &mut dyn FnMut(&Fonte) -> Option<String>,
) {
    let cantos = imagem.cantos().map(|p| camera.tela(p));
    let tamanho = Vec2::new(
        imagem.largura as f32 * camera.zoom,
        imagem.altura as f32 * camera.zoom,
    )
    .clamp(Vec2::splat(1.0), Vec2::splat(4096.0));
    let textura =
        resolver(&imagem.fonte).map(|uri| egui::Image::new(uri).load_for_size(ctx, tamanho));
    match textura {
        Some(Ok(egui::load::TexturePoll::Ready { texture })) => {
            let [u0, v0, u1, v1] = imagem.uv.map(|v| v as f32);
            let (u0, u1) = if imagem.espelho_x { (u1, u0) } else { (u0, u1) };
            let (v0, v1) = if imagem.espelho_y { (v1, v0) } else { (v0, v1) };
            let tom = Color32::WHITE.gamma_multiply(imagem.opacidade as f32);
            let mut malha = egui::Mesh::with_texture(texture.id);
            let uvs = [
                Pos2::new(u0, v0),
                Pos2::new(u1, v0),
                Pos2::new(u1, v1),
                Pos2::new(u0, v1),
            ];
            for (pos, uv) in cantos.into_iter().zip(uvs) {
                malha.vertices.push(Vertex {
                    pos,
                    uv,
                    color: tom,
                });
            }
            malha.add_triangle(0, 1, 2);
            malha.add_triangle(0, 2, 3);
            pintor.add(Shape::mesh(malha));
        }
        // Ainda carregando: só a caixa (o carregador pede o repaint).
        Some(Ok(egui::load::TexturePoll::Pending { .. })) => caixa_vazia(pintor, cantos, ""),
        Some(Err(_)) | None => {
            let rotulo = match &imagem.fonte {
                Fonte::Web(url) => format!("{}: {url}", t("Web image not loaded")),
                Fonte::Equacao(latex) => latex.clone(),
                _ => t("Image not found").to_owned(),
            };
            caixa_vazia(pintor, cantos, &rotulo);
        }
    }
}

/// A caixa cinza do que não dá para mostrar.
fn caixa_vazia(pintor: &egui::Painter, cantos: [Pos2; 4], rotulo: &str) {
    let cinza = Color32::from_gray(128);
    pintor.add(Shape::convex_polygon(
        cantos.to_vec(),
        cinza.gamma_multiply(0.2),
        Stroke::new(1.0, cinza),
    ));
    if !rotulo.is_empty() {
        let centro = cantos[0] + (cantos[2] - cantos[0]) * 0.5;
        pintor.text(
            centro,
            egui::Align2::CENTER_CENTER,
            rotulo,
            FontId::proportional(12.0),
            cinza,
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Desenho embutido numa nota
// ---------------------------------------------------------------------------------------------

struct Embutido {
    caminho: PathBuf,
    fonte: String,
    escuro: bool,
    resultado: Result<(Pintura, Cor), String>,
}

/// A largura pedida em `![[x.excalidraw|400]]` (o texto alternativo da imagem).
pub fn largura_pedida(alt: &str) -> Option<f32> {
    alt.rsplit('|')
        .next()
        .and_then(|dica| dica.split('x').next())
        .and_then(|largura| largura.parse::<f32>().ok())
        .filter(|largura| *largura > 0.0 && largura.is_finite())
}

/// `![[alvo]]` de um desenho na Leitura: a figura, sem interação além do clique (quem chama abre
/// a aba). `de` é a nota que embute.
pub fn embutido(
    ui: &mut egui::Ui,
    vault: &Vault,
    de: &Path,
    alvo: &str,
    largura: Option<f32>,
    id: egui::Id,
) -> egui::Response {
    let escuro = ui.visuals().dark_mode;
    let Some(caminho) = resolver_desenho(vault, de, alvo) else {
        return ui.weak(format!("{}: {alvo}", t("Drawing not found")));
    };
    let texto = vault.note(&caminho).map_or("", |nota| nota.text.as_str());
    let guardado = ui
        .ctx()
        .data(|data| data.get_temp::<Arc<Embutido>>(id))
        .filter(|g| g.caminho == caminho && g.escuro == escuro && g.fonte == texto);
    let guardado = guardado.unwrap_or_else(|| {
        let resultado = ler(&caminho, texto).map(|lido| {
            (
                desenho::pintar(&lido.cena, lido.modo, escuro),
                desenho::cor_de_fundo(&lido.cena),
            )
        });
        let novo = Arc::new(Embutido {
            caminho: caminho.clone(),
            fonte: texto.to_owned(),
            escuro,
            resultado,
        });
        ui.ctx().data_mut(|data| data.insert_temp(id, novo.clone()));
        novo
    });
    if alvo.contains('#') {
        ui.weak(t("Only the whole drawing can be shown"));
    }
    let (pintura, fundo) = match &guardado.resultado {
        Ok((pintura, fundo)) => (pintura, *fundo),
        Err(erro) => {
            return ui.weak(format!(
                "{} ({alvo}): {erro}",
                t("The drawing could not be opened")
            ));
        }
    };
    let Some(caixa) = pintura.caixa else {
        return ui.weak(format!("{}: {alvo}", t("Empty drawing")));
    };
    let disponivel = ui.available_width().max(1.0);
    let bw = ((caixa.largura() + 2.0 * FOLGA_DO_EMBUTIDO) as f32).max(1.0);
    let bh = ((caixa.altura() + 2.0 * FOLGA_DO_EMBUTIDO) as f32).max(1.0);
    let limite = largura.unwrap_or(disponivel).min(disponivel);
    let mut escala = (limite / bw).min(ALTURA_DO_EMBUTIDO / bh);
    // Sem largura pedida, um desenho pequeno fica do tamanho que tem.
    if largura.is_none() {
        escala = escala.min(1.0);
    }
    let tamanho = Vec2::new(bw * escala, bh * escala).max(Vec2::splat(16.0));
    let (rect, resposta) = ui.allocate_exact_size(tamanho, Sense::click());
    resposta.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Image,
            true,
            format!("{}: {alvo}", t("Excalidraw drawing")),
        )
    });
    if ui.is_rect_visible(rect) {
        let camera = Camera {
            origem: rect.min,
            pan: [caixa.x0 - FOLGA_DO_EMBUTIDO, caixa.y0 - FOLGA_DO_EMBUTIDO],
            zoom: escala,
        };
        let pintor = ui.painter_at(rect);
        if !escuro {
            pintor.rect_filled(rect, 0.0, cor32(fundo));
        }
        let mut resolver = |fonte: &Fonte| uri_da_imagem(Some(vault), &guardado.caminho, fonte);
        pintar_itens(ui.ctx(), &pintor, camera, pintura, rect, &mut resolver);
    }
    resposta.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ajustar_centraliza_sem_passar_de_cem_por_cento() {
        let caixa = Caixa {
            x0: 0.0,
            y0: 0.0,
            x1: 1000.0,
            y1: 500.0,
        };
        let (pan, zoom) = ajuste(Some(caixa), Vec2::new(580.0, 480.0));
        assert!((zoom - 0.5).abs() < 1e-6, "{zoom}");
        assert_eq!(pan, [-80.0, -230.0]);
        // Um desenho pequeno não é ampliado.
        let pequeno = Caixa {
            x0: 0.0,
            y0: 0.0,
            x1: 10.0,
            y1: 10.0,
        };
        assert_eq!(ajuste(Some(pequeno), Vec2::new(500.0, 500.0)).1, 1.0);
        assert_eq!(ajuste(None, Vec2::new(500.0, 500.0)), ([0.0, 0.0], 1.0));
    }

    #[test]
    fn largura_pedida_no_embutido() {
        assert_eq!(largura_pedida("400"), Some(400.0));
        assert_eq!(largura_pedida("300x200"), Some(300.0));
        assert_eq!(largura_pedida("Plano.excalidraw"), None);
    }

    #[test]
    fn link_de_wiki_perde_os_colchetes() {
        assert_eq!(destino_do_link("[[Nota]]"), "Nota");
        assert_eq!(
            destino_do_link("https://exemplo.com"),
            "https://exemplo.com"
        );
    }
}
