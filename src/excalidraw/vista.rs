//! A aba de desenho e o desenho embutido numa nota (`![[x.excalidraw]]`).
//! Zoom com Ctrl+roda (ou pinça) no ponteiro, roda para rolar, botão do meio ou Espaço+arrastar
//! para mover, "Ajustar", "Ver como Markdown" e "Exportar SVG…". Com a edição ligada, a aba
//! também edita (`editor.rs`); o desenho embutido é só para ver. Com o foco no desenho, Ctrl+F
//! procura nos textos (`busca.rs`); o minimapa é ligado na barra.
//!
//! Nada aqui toca no documento: a vista recebe o texto emprestado (`&str`) e devolve pedidos
//! (`Saida`) para o app, entre eles o texto novo ao fim de um gesto. A câmera vive na memória,
//! por aba, e nunca vai para o arquivo.

use super::busca::{self, Busca, Pedido};
use super::cena::{Alinhamento, Cena, Tipo};
use super::desenho::{self, Caixa, Cor, Fonte, Imagem, Pintura, Ponto, Prim, Texto};
use super::editor::{Base, Edicao, Ferramenta};
use super::exportar::{self, Aviso, Exportacao, Trabalho};
use super::icones::{self, Icone};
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
    /// A busca aberta, e os ids do desenho e do campo dela (para o foco).
    busca: Option<Busca>,
    tela_id: Option<egui::Id>,
    busca_id: Option<egui::Id>,
    /// O último quadro em que o desenho foi mostrado.
    visto: u64,
    /// O campo de texto ficou fora da tela e não deu para gravar: o aviso já saiu.
    recusado: bool,
    /// O destino de um link cuja nota não existe, esperando o sim para criar.
    criar: Option<String>,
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
            busca: None,
            tela_id: None,
            busca_id: None,
            visto: 0,
            recusado: false,
            criar: None,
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

    /// O arquivo do desenho.
    pub fn caminho(&self) -> &Path {
        &self.caminho
    }

    /// O que está escrito no campo de texto aberto.
    pub fn texto_do_campo(&self) -> Option<&str> {
        self.edicao.texto_do_campo()
    }

    /// O arquivo deixou de abrir como desenho: não há onde pintar o campo.
    pub fn quebrado(&self) -> bool {
        matches!(self.carga, Carga::Erro(_))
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

    /// O achado atual (a partir de 1) e quantos há, com a busca aberta.
    pub fn busca(&self) -> Option<(usize, usize)> {
        let busca = self.busca.as_ref()?;
        Some(((busca.atual + 1).min(busca.total), busca.total))
    }

    /// Se o duplo clique entrou num grupo.
    pub fn no_grupo(&self) -> bool {
        self.edicao.dentro.is_some()
    }

    /// Fecha o gesto de edição: o texto novo sai em `saida` para o app salvar.
    fn gravar(&mut self, saida: &mut Saida) {
        if let Some(erro) = self.edicao.erro.take() {
            saida.erro = Some(erro);
        }
        if let Some(aviso) = self.edicao.aviso.take() {
            saida.aviso = Some(aviso);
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
    /// O minimapa no canto do desenho, ligado na barra.
    pub minimapa: bool,
    /// A coluna de estilo recolhida (`Some`: a pessoa escolheu; senão, depende da largura).
    pub painel_recolhido: Option<bool>,
    /// Estados que saíram de uma aba com o campo de texto ainda aberto.
    orfaos: Vec<Estado>,
}

/// O que um desenho fora da tela ainda tinha para gravar.
pub struct Sobra {
    pub caminho: PathBuf,
    /// O texto do arquivo em que a edição foi feita.
    pub antes: String,
    pub depois: String,
}

impl Gerente {
    pub fn estado(&self, aba: u64) -> Option<&Estado> {
        self.abas.get(&aba)
    }

    /// O foco está no desenho da aba `aba` (ou no campo da busca dele): o Ctrl+F é do desenho.
    pub fn quer_ctrl_f(&self, ctx: &egui::Context, aba: u64) -> bool {
        self.abas.get(&aba).is_some_and(|estado| {
            [estado.tela_id, estado.busca.as_ref().and(estado.busca_id)]
                .into_iter()
                .flatten()
                .any(|id| ctx.memory(|m| m.has_focus(id)))
        })
    }

    /// Fecha o que ficou aberto nos desenhos que não apareceram neste quadro (ou em todos, ao
    /// salvar, fechar ou sair): o campo de texto é confirmado. Devolve o que há para gravar e os
    /// avisos.
    pub fn encerrar(&mut self, ctx: &egui::Context, todos: bool) -> (Vec<Sobra>, Vec<String>) {
        let quadro = ctx.cumulative_frame_nr();
        let (mut sobras, mut erros) = (Vec::new(), Vec::new());
        for estado in self.abas.values_mut().chain(self.orfaos.iter_mut()) {
            let fora = estado.visto != quadro;
            if !(todos || fora) || !estado.edicao.aberto() || (estado.recusado && !todos) {
                continue;
            }
            let antes = estado.fonte.clone();
            estado.edicao.encerrar(ctx, &antes, fora);
            let mut saida = Saida::default();
            estado.gravar(&mut saida);
            estado.recusado = estado.edicao.campo_aberto();
            erros.extend(saida.erro);
            if let Some(depois) = saida.novo_texto {
                sobras.push(Sobra {
                    caminho: estado.caminho.clone(),
                    antes,
                    depois,
                });
            }
        }
        self.orfaos.retain(|estado| estado.edicao.aberto());
        (sobras, erros)
    }

    /// Há um campo de texto aberto na aba.
    pub fn campo_aberto(&self, aba: u64) -> bool {
        self.abas
            .get(&aba)
            .is_some_and(|estado| estado.edicao.campo_aberto())
    }

    /// Tira daqui o estado de um campo de texto que não se vê mais: a gravação o recusou e a aba
    /// passou a outra coisa (`mostra` diz se a aba ainda mostra aquele desenho), ou o arquivo
    /// deixou de abrir. Quem chama o mostra de novo (`devolver`) ou avisa o que se perdeu.
    pub fn retirar_campo_oculto(&mut self, mostra: impl Fn(u64, &Path) -> bool) -> Option<Estado> {
        let campo = |e: &Estado| e.edicao.campo_aberto();
        if let Some(posicao) = self.orfaos.iter().position(|e| campo(e) && e.recusado) {
            return Some(self.orfaos.remove(posicao));
        }
        let aba = self.abas.iter().find_map(|(&aba, e)| {
            (campo(e) && (e.quebrado() || (e.recusado && !mostra(aba, &e.caminho)))).then_some(aba)
        })?;
        self.abas.remove(&aba)
    }

    /// O campo volta à tela, na aba `aba`. Se ela já tem outro campo aberto, o estado volta a quem
    /// chamou.
    pub fn devolver(&mut self, aba: u64, mut estado: Estado) -> Result<(), Box<Estado>> {
        if self
            .abas
            .get(&aba)
            .is_some_and(|atual| atual.edicao.campo_aberto())
        {
            return Err(Box::new(estado));
        }
        estado.recusado = false;
        estado.edicao.focar_campo();
        self.abas.insert(aba, estado);
        Ok(())
    }

    /// Só para os testes: a próxima gravação do campo de texto da aba é recusada.
    #[doc(hidden)]
    pub fn simular_recusa(&mut self, aba: u64) {
        if let Some(estado) = self.abas.get_mut(&aba) {
            estado.edicao.recusar_nos_testes = true;
        }
    }

    /// Há texto escrito num campo que ainda não entrou no desenho (nem pôde ser gravado).
    pub fn tem_texto_pendente(&self) -> bool {
        self.abas
            .values()
            .chain(&self.orfaos)
            .any(|estado| estado.edicao.texto_pendente())
    }

    /// Descarta o que estiver nos campos das abas `abas`; `None`: em todos.
    pub fn largar_campos(&mut self, abas: Option<&[u64]>) {
        match abas {
            Some(abas) => {
                for aba in abas {
                    if let Some(estado) = self.abas.get_mut(aba) {
                        estado.edicao.largar_campo();
                    }
                }
            }
            None => {
                for estado in self.abas.values_mut() {
                    estado.edicao.largar_campo();
                }
                self.orfaos.clear();
            }
        }
    }

    /// Os textos do desenho da aba, um por linha.
    pub fn textos(&self, aba: u64) -> Option<String> {
        let estado = self.abas.get(&aba)?;
        let Carga::Pronta(lido) = &estado.carga else {
            return None;
        };
        let textos: Vec<&str> = estado
            .edicao
            .cena(&lido.cena)
            .vivos()
            .filter(|e| e.geo.tipo == Tipo::Texto)
            .map(|e| e.geo.texto_original.as_deref().unwrap_or(&e.geo.texto))
            .collect();
        Some(textos.join("\n"))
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
            // A aba passou a outro arquivo com o campo aberto: o texto ainda vai ser gravado.
            if let Some(antigo) = self.abas.insert(aba, novo)
                && antigo.caminho != caminho
                && antigo.edicao.aberto()
            {
                self.orfaos.push(antigo);
            }
        }
        let mut saida = Saida::default();
        let ocupada = self.exportacao.ocupada();
        let mut minimapa = self.minimapa;
        let Some(estado) = self.abas.get_mut(&aba) else {
            return saida;
        };
        estado.receber();
        estado.visto = ctx.cumulative_frame_nr();
        estado.recusado = false;
        if !editar && estado.edicao.cena.is_some() {
            estado.edicao = Edicao::default();
            estado.pintura = None;
        }

        let pronta = matches!(estado.carga, Carga::Pronta(_));
        let mut exportar = false;
        ui.scope(|ui| {
            // Os botões de texto têm a altura dos de ícone: tudo alinhado.
            ui.spacing_mut().interact_size.y = 24.0;
            ui.spacing_mut().button_padding.y = 2.0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.add_space(8.0);
                let ajustar = icones::botao(ui, Icone::Ajustar, t("Fit"), false, pronta);
                saida.marcas.push(("excalidraw-ajustar", ajustar.rect));
                if ajustar.clicked() && pronta {
                    estado.ajustar = true;
                    ui.ctx().request_repaint();
                }
                let markdown =
                    icones::botao(ui, Icone::Markdown, t("View as Markdown"), false, true);
                saida.marcas.push(("excalidraw-markdown", markdown.rect));
                saida.ver_markdown = markdown.clicked();
                let pode = pronta && !ocupada;
                let botao = icones::botao(ui, Icone::Exportar, t("Export SVG…"), false, pode);
                saida.marcas.push(("excalidraw-exportar", botao.rect));
                exportar = botao.clicked() && pode;
                let mapa = icones::botao(ui, Icone::Minimapa, t("Minimap"), minimapa, true);
                saida.marcas.push(("excalidraw-botao-minimapa", mapa.rect));
                if mapa.clicked() {
                    minimapa = !minimapa;
                }
                if editar && pronta {
                    ui.separator();
                    estado
                        .edicao
                        .barra(ui, nome_de_desenho_puro(caminho), &mut saida.marcas);
                }
                if pronta {
                    ui.add_space(6.0);
                    ui.weak(format!("{:.0}%", estado.zoom * 100.0));
                }
            });
        });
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
            let recolhido = &mut self.painel_recolhido;
            tela(
                ui,
                estado,
                vault,
                &mut saida,
                (aba, editar),
                (minimapa, recolhido),
            );
            estado.gravar(&mut saida);
        }

        self.minimapa = minimapa;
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

/// A tela do desenho: câmera, gestos, busca e pintura.
fn tela(
    ui: &mut egui::Ui,
    estado: &mut Estado,
    vault: Option<&Vault>,
    saida: &mut Saida,
    (aba, editar): (u64, bool),
    (minimapa, recolhido): (bool, &mut Option<bool>),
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

    let tudo = ui.available_rect_before_wrap();
    // O id é fixo para o foco (e o teclado) ficar no desenho entre os quadros.
    ui.advance_cursor_after_rect(tudo);
    let id = ui.scope_id().with(("excalidraw-canvas", aba));
    // Com algo selecionado, a coluna de estilo toma o lado direito: nada fica coberto.
    let com_coluna = editar && estado.edicao.dono(id) && !estado.edicao.selecao.is_empty();
    // Num painel estreito (tela dividida) ela começa recolhida, para sobrar desenho.
    let recolhida = recolhido.unwrap_or(tudo.width() < PAINEL_ESTREITO);
    let largura_da_coluna = if !com_coluna {
        0.0
    } else if recolhida {
        40.0
    } else {
        LARGURA_DA_COLUNA.min(tudo.width() * 0.6)
    };
    let area = Rect::from_min_max(tudo.min, tudo.max - Vec2::new(largura_da_coluna, 0.0));
    let resposta = ui.interact(area, id, Sense::click_and_drag());
    estado.tela_id = Some(id);
    // Só para ver, o clique também dá o foco (para o Ctrl+F).
    if !editar && resposta.clicked() {
        resposta.request_focus();
    }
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

    let id_da_busca = ui.scope_id().with(("excalidraw-busca", aba));
    estado.busca_id = Some(id_da_busca);
    let focado =
        ui.memory(|m| m.has_focus(id) || (estado.busca.is_some() && m.has_focus(id_da_busca)));
    if focado && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
        estado.busca.get_or_insert_with(Busca::nova).focar = 2;
        ui.ctx().request_repaint();
    }
    let mut achados = Vec::new();
    if let Some(busca) = estado.busca.as_mut() {
        let total = busca::achados(estado.edicao.cena(&lido.cena), &busca.termo).len();
        busca.contar(total);
        if matches!(busca.campo(ui, id_da_busca, area), Pedido::Fechar) {
            estado.busca = None;
            resposta.request_focus();
            ui.ctx().request_repaint();
        }
    }
    if let Some(busca) = estado.busca.as_mut() {
        // O termo mudou neste quadro: conta de novo.
        achados = busca::achados(estado.edicao.cena(&lido.cena), &busca.termo);
        busca.contar(achados.len());
        if std::mem::take(&mut busca.centralizar)
            && let Some(cantos) = achados.get(busca.atual)
        {
            let meio = [
                (cantos[0][0] + cantos[2][0]) / 2.0,
                (cantos[0][1] + cantos[2][1]) / 2.0,
            ];
            estado.pan = [
                meio[0] - f64::from(area.width() / 2.0 / estado.zoom),
                meio[1] - f64::from(area.height() / 2.0 / estado.zoom),
            ];
            estado.ajustar = false;
            ui.ctx().request_repaint();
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
    let links = links_de(estado.edicao.cena(&lido.cena), &pintura);
    let link_em = |posicao: Pos2| {
        let ponto = camera.desenho(posicao);
        links
            .iter()
            .rev()
            .find(|(caixa, _)| caixa.contem(ponto))
            .map(|(_, link)| link.as_str())
    };
    // Com uma ferramenta de criar na mão, o clique não segue link. Editando, o clique seleciona:
    // o link segue com Ctrl ou pelo ícone.
    let selecionando = !editar || estado.edicao.ferramenta == Ferramenta::Selecao;
    let pede_link = !editar || ui.input(|input| input.modifiers.command);
    let mut seguir = None;
    if !espaco && selecionando && pede_link {
        if resposta.hovered() && ponteiro.and_then(link_em).is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resposta.clicked_by(egui::PointerButton::Primary) {
            seguir = resposta.interact_pointer_pos().and_then(link_em);
        }
    }
    let mut seguir = seguir.map(str::to_owned);

    let base = editar.then(|| Base {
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
    // O texto que está no campo não aparece por baixo dele.
    let oculto = estado.edicao.editando();
    pintar_itens(
        ui.ctx(),
        &pintor,
        camera,
        &pintura,
        (area, oculto),
        &mut resolver,
    );
    if let Some(busca) = &estado.busca {
        let cor = ui.visuals().hyperlink_color;
        for (n, cantos) in achados.iter().enumerate() {
            let tela: Vec<Pos2> = cantos.iter().map(|&p| camera.tela(p)).collect();
            let (fundo, traco) = if n == busca.atual {
                (cor.gamma_multiply(0.25), Stroke::new(2.0, cor))
            } else {
                (cor.gamma_multiply(0.10), Stroke::new(1.0, cor))
            };
            pintor.add(Shape::convex_polygon(tela, fundo, traco));
        }
    }
    if let Some(base) = &base {
        let visual = ui.visuals();
        let (cor, miolo) = (visual.hyperlink_color, visual.extreme_bg_color);
        estado
            .edicao
            .pintar_sobre(&pintor, camera, &lido.cena, cor, miolo);
        if estado.edicao.dono(resposta.id) {
            if com_coluna {
                let coluna = Rect::from_min_max(Pos2::new(area.max.x, tudo.min.y), tudo.max);
                let estado_da_coluna = (recolhido, recolhida);
                coluna_de_estilo(ui, coluna, aba, estado_da_coluna, &mut estado.edicao, base);
            }
            estado.edicao.campo_de_texto(ui, camera, area, base);
            let centro = camera.desenho(area.center());
            estado.edicao.escolher_imagem(ui.ctx(), centro, base);
            estado.edicao.janelas(ui.ctx(), centro, base);
        }
    }
    // A coluna aparece (ou some) no quadro seguinte ao da seleção.
    if editar && estado.edicao.selecao.is_empty() == com_coluna {
        ui.ctx().request_repaint();
    }
    if selecionando {
        let cor = ui.visuals().hyperlink_color;
        let miolo = ui.visuals().extreme_bg_color;
        for (n, (caixa, link)) in links.iter().enumerate() {
            let canto = camera.tela([caixa.x1, caixa.y0]);
            let botao = Rect::from_center_size(canto + Vec2::new(12.0, -12.0), Vec2::splat(18.0));
            if !area.contains_rect(botao) {
                continue;
            }
            let id = ui.scope_id().with(("excalidraw-link", aba, n));
            let icone = ui.interact(botao, id, Sense::click());
            icone.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, t("Open link")));
            saida.marcas.push(("excalidraw-link", botao));
            pintor.circle(botao.center(), 9.0, miolo, Stroke::new(1.0, cor));
            pintor.text(
                botao.center(),
                egui::Align2::CENTER_CENTER,
                "↗",
                egui::FontId::proportional(12.0),
                cor,
            );
            if icone.on_hover_text(link).clicked() {
                seguir = Some(link.clone());
            }
        }
    }
    if let Some(link) = seguir {
        let destino = destino_do_link(&link).to_owned();
        if nota_que_falta(vault, &estado.caminho, &destino) {
            estado.criar = Some(destino);
        } else {
            saida.seguir = Some(destino);
        }
    }
    confirmar_criacao(ui.ctx(), estado, aba, saida);
    if minimapa {
        desenhar_minimapa(ui, estado, &pintura, area, aba, saida);
    }
}

const LARGURA_DA_COLUNA: f32 = 200.0;
/// Abaixo desta largura do desenho a coluna de estilo começa recolhida.
const PAINEL_ESTREITO: f32 = 520.0;

/// A coluna de estilo, com o botão de recolher.
fn coluna_de_estilo(
    ui: &mut egui::Ui,
    coluna: Rect,
    aba: u64,
    (recolhido, recolhida): (&mut Option<bool>, bool),
    edicao: &mut Edicao,
    base: &Base,
) {
    let traco = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter()
        .line_segment([coluna.left_top(), coluna.left_bottom()], traco);
    let mut filho = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("excalidraw-estilo", aba))
            .max_rect(coluna.shrink2(Vec2::new(7.0, 2.0)))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    filho.set_clip_rect(coluna.intersect(ui.clip_rect()));
    let (icone, nome) = if recolhida {
        (Icone::Mostrar, "Show style panel")
    } else {
        (Icone::Recolher, "Hide style panel")
    };
    if icones::botao(&mut filho, icone, t(nome), false, true).clicked() {
        *recolhido = Some(!recolhida);
        filho.ctx().request_repaint();
    }
    if !recolhida {
        egui::ScrollArea::vertical()
            .id_salt(("excalidraw-estilo-rolagem", aba))
            .auto_shrink(false)
            .show(&mut filho, |ui| edicao.painel_de_estilo(ui, base));
    }
}

/// Os links clicáveis: o do `embeddable` e o de qualquer elemento.
fn links_de(cena: &Cena, pintura: &Pintura) -> Vec<(Caixa, String)> {
    let escritos: HashMap<&str, &str> = cena
        .vivos()
        .filter_map(|e| Some((e.id.as_str(), e.geo.link.as_deref()?)))
        .collect();
    pintura
        .itens
        .iter()
        .filter_map(|item| {
            let link = item
                .link
                .as_deref()
                .or_else(|| escritos.get(item.id.as_str()).copied())?;
            (!link.is_empty()).then(|| (item.caixa, link.to_owned()))
        })
        .collect()
}

/// Seguir o destino criaria uma nota: não é endereço e não resolve para arquivo nenhum.
fn nota_que_falta(vault: Option<&Vault>, desenho: &Path, destino: &str) -> bool {
    let endereco = destino.split_once(':').is_some_and(|(esquema, _)| {
        esquema.starts_with(|c: char| c.is_ascii_alphabetic())
            && esquema
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    !endereco
        && !destino.starts_with('#')
        && vault.is_some_and(|vault| {
            vault.resolve_destination(desenho, destino).is_none()
                && vault.resolve_attachment(desenho, destino).is_none()
        })
}

fn confirmar_criacao(ctx: &egui::Context, estado: &mut Estado, aba: u64, saida: &mut Saida) {
    let Some(destino) = estado.criar.clone() else {
        return;
    };
    let id = egui::Id::unique(("excalidraw-criar", aba));
    let janela = egui::Modal::new(id).show(ctx, |ui| {
        ui.set_width(320.0);
        ui.strong(t("This note does not exist"));
        ui.label(&destino);
        ui.horizontal(|ui| {
            let criar = ui.button(t("Create note")).clicked();
            (criar, ui.button(t("Cancel")).clicked())
        })
        .inner
    });
    let (criar, cancelar) = janela.inner;
    if criar {
        saida.seguir = Some(destino);
    }
    if criar || cancelar || janela.should_close() {
        estado.criar = None;
        ctx.request_repaint();
    }
}

/// O desenho inteiro em miniatura no canto de baixo à esquerda, com a vista marcada; clicar (ou
/// arrastar) leva a vista para lá.
fn desenhar_minimapa(
    ui: &mut egui::Ui,
    estado: &mut Estado,
    pintura: &Pintura,
    area: Rect,
    aba: u64,
    saida: &mut Saida,
) {
    let tamanho = Vec2::new(160.0, 110.0);
    let Some(mundo) = pintura.caixa else {
        return;
    };
    if area.width() < 2.0 * tamanho.x || area.height() < 2.0 * tamanho.y {
        return;
    }
    let quadro = Rect::from_min_size(
        area.left_bottom() + Vec2::new(8.0, -8.0 - tamanho.y),
        tamanho,
    );
    // Uma folga fixa em volta do conteúdo: o mapa não se mexe enquanto se arrasta nele.
    let (largura, altura) = (mundo.largura().max(1.0), mundo.altura().max(1.0));
    let escala = (f64::from(quadro.width()) / (largura * 1.3))
        .min(f64::from(quadro.height()) / (altura * 1.3));
    let meio = [(mundo.x0 + mundo.x1) / 2.0, (mundo.y0 + mundo.y1) / 2.0];
    let no_mapa = |p: Ponto| {
        quadro.center()
            + Vec2::new(
                ((p[0] - meio[0]) * escala) as f32,
                ((p[1] - meio[1]) * escala) as f32,
            )
    };
    let resposta = ui.interact(
        quadro,
        ui.scope_id().with(("excalidraw-minimapa", aba)),
        Sense::click_and_drag(),
    );
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Drawing map")));
    saida.marcas.push(("excalidraw-minimapa", quadro));
    let vista = [
        f64::from(area.width() / estado.zoom),
        f64::from(area.height() / estado.zoom),
    ];
    if (resposta.clicked() || resposta.dragged())
        && let Some(pos) = resposta.interact_pointer_pos()
    {
        let d = pos - quadro.center();
        let alvo = [
            meio[0] + f64::from(d.x) / escala,
            meio[1] + f64::from(d.y) / escala,
        ];
        estado.pan = [alvo[0] - vista[0] / 2.0, alvo[1] - vista[1] / 2.0];
        estado.ajustar = false;
        ui.ctx().request_repaint();
    }
    let visual = ui.visuals();
    let (fundo, fraco, forte) = (
        visual.extreme_bg_color,
        visual.weak_text_color(),
        visual.hyperlink_color,
    );
    let pintor = ui.painter_at(quadro);
    pintor.rect_filled(quadro, 4.0, fundo);
    for item in &pintura.itens {
        let c = item.caixa;
        pintor.rect_filled(
            Rect::from_min_max(no_mapa([c.x0, c.y0]), no_mapa([c.x1, c.y1])),
            0.0,
            fraco.gamma_multiply(0.4),
        );
    }
    let contorno = |r: Rect, traco: Stroke| {
        pintor.add(Shape::closed_line(
            vec![
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
            ],
            traco,
        ));
    };
    let visto = Rect::from_min_max(
        no_mapa(estado.pan),
        no_mapa([estado.pan[0] + vista[0], estado.pan[1] + vista[1]]),
    );
    contorno(visto, Stroke::new(1.5, forte));
    contorno(quadro, Stroke::new(1.0, fraco));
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
    (visivel, oculto): (Rect, Option<&str>),
    resolver: &mut dyn FnMut(&Fonte) -> Option<String>,
) {
    for item in &pintura.itens {
        if oculto == Some(item.id.as_str()) {
            continue;
        }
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
        pintar_itens(
            ui.ctx(),
            &pintor,
            camera,
            pintura,
            (rect, None),
            &mut resolver,
        );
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
