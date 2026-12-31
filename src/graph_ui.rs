use crate::{
    graph_animation::{Playback, Timeline},
    theme, ui_probe,
};
use eframe::egui::{
    self, Align, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};
use rustidian::{
    graph::{self, Graph, Group, Kind, Options, View},
    graph_clusters,
    graph_filters::{self, Catalog, Facet},
    graph_follow::Follow,
    graph_layout::{self, Arrangement, Camera, Forces, Geometry},
    query::Query,
    vault::{Note, Vault},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant, SystemTime},
};

/// Quantas vezes seguidas um cálculo que morre é refeito antes de desistir.
const MAX_FAILURES: u8 = 3;

pub enum Action {
    Open { path: PathBuf, kind: Kind },
    CloseLocal,
}

#[derive(Clone, PartialEq)]
struct Key {
    generation: u64,
    options: Options,
    forces: Forces,
    arrangement: Arrangement,
    root: Option<PathBuf>,
}

struct Ready {
    key: Key,
    local: bool,
    graph: Arc<Graph>,
    result: Result<Scene, String>,
}

struct Scene {
    view: View,
    geometry: Geometry,
    degree: Vec<usize>,
    labels: Vec<usize>,
    /// O assunto de cada nó, para as cores.
    communities: Vec<Option<usize>>,
    /// Quantos nomes do começo de `labels` são das notas centrais dos grupos: aparecem mesmo de
    /// longe, para dizer o que é cada grupo.
    central: usize,
    timeline: Timeline,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Display {
    arrows: bool,
    fade: f32,
    size: f32,
    thickness: f32,
    colors: ColorMode,
    /// Os ligados ao nó arrastado vão junto.
    follow: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum ColorMode {
    Groups,
    LinkDirection,
    #[default]
    Communities,
}

impl ColorMode {
    fn label(self) -> &'static str {
        match self {
            Self::Groups => "Groups",
            Self::LinkDirection => "Link direction",
            Self::Communities => "Topics",
        }
    }
}

impl Default for Display {
    fn default() -> Self {
        Self {
            arrows: false,
            fade: 0.0,
            size: 1.0,
            thickness: 1.0,
            colors: ColorMode::default(),
            follow: true,
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    options: Options,
    forces: Forces,
    arrangement: Arrangement,
    /// O arranjo em que a câmera foi enquadrada; `None` numa sessão de antes dos arranjos.
    fitted_as: Option<Arrangement>,
    display: Display,
    camera: Camera,
    camera_root: Option<PathBuf>,
    fitted: bool,
    settings: bool,
    sections: [bool; 4],
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            options: Default::default(),
            forces: Default::default(),
            arrangement: Default::default(),
            fitted_as: None,
            display: Default::default(),
            camera: Default::default(),
            camera_root: None,
            fitted: false,
            settings: true,
            sections: [false, false, true, false],
        }
    }
}

impl Preferences {
    fn normalize(&mut self) {
        // Sessão de antes dos arranjos: a câmera não serve para o desenho novo, e a cor que era a
        // padrão dá lugar à dos assuntos. Quem escolheu grupos de cor continua com eles.
        if self.fitted_as != Some(self.arrangement) {
            self.fitted = false;
            if self.fitted_as.is_none() && self.display.colors == ColorMode::LinkDirection {
                self.display.colors = ColorMode::Communities;
            }
        }
        self.options.depth = self.options.depth.clamp(1, 5);
        self.forces = self.forces.normalized();
        for (value, fallback, min, max) in [
            (&mut self.display.fade, 0.0, -3.0, 3.0),
            (&mut self.display.size, 1.0, 0.1, 5.0),
            (&mut self.display.thickness, 1.0, 0.1, 5.0),
        ] {
            *value = if value.is_finite() {
                value.clamp(min, max)
            } else {
                fallback
            };
        }
        if !self.camera.zoom.is_finite() || self.camera.pan.iter().any(|value| !value.is_finite()) {
            self.camera = Camera::default();
            self.fitted = false;
        }
        self.camera.zoom = self.camera.zoom.clamp(0.02, 12.0);
        for value in &mut self.camera.pan {
            *value = value.clamp(-1_000_000.0, 1_000_000.0);
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    global: Preferences,
    local: Preferences,
    local_open: bool,
}

enum DragTarget {
    Node {
        path: PathBuf,
        /// Os lugares de todos antes do arrasto, para o Esc devolver.
        before: HashMap<PathBuf, [f32; 2]>,
        offset: Vec2,
    },
    Canvas {
        origin: Pos2,
        before: [f32; 2],
    },
}

struct Drag {
    target: DragTarget,
    button: egui::PointerButton,
    cancelled: bool,
}

struct Pane {
    preferences: Preferences,
    anchor: Option<PathBuf>,
    requested: Option<Key>,
    changed: Instant,
    ready: Option<Arc<Ready>>,
    fit: bool,
    positions: HashMap<PathBuf, [f32; 2]>,
    drag: Option<Drag>,
    /// As molas do arrasto, até pararem.
    follow: Option<Follow>,
    playback: Option<Playback>,
    /// Houve gravação desde que a cena foi calculada: as datas da linha do tempo podem ser outras.
    dates_old: bool,
    /// A linha do tempo refeita ao animar depois de uma gravação; sem ela vale a da cena.
    timeline: Option<Timeline>,
    /// Qual lista de filtro (pasta, tipo, autor) está aberta no painel, e o que se buscou nela.
    facet_open: [bool; 3],
    facet_search: [String; 3],
}

impl Default for Pane {
    fn default() -> Self {
        Self {
            preferences: Default::default(),
            anchor: None,
            requested: None,
            changed: Instant::now(),
            ready: None,
            fit: true,
            positions: HashMap::new(),
            drag: None,
            follow: None,
            playback: None,
            dates_old: false,
            timeline: None,
            facet_open: [false; 3],
            facet_search: Default::default(),
        }
    }
}

#[derive(Default)]
pub struct Manager {
    pub local_open: bool,
    global: Pane,
    local: Pane,
    source: Option<Arc<Vault>>,
    graph: Option<Arc<Graph>>,
    worker: Option<Receiver<Ready>>,
    /// Cálculos seguidos que morreram sem resposta (a thread entrou em pânico).
    failures: u8,
    generation: u64,
    changed: bool,
    /// `source` é de antes de gravações que não mudaram o grafo: um cálculo novo copia o cofre
    /// outra vez.
    stale: bool,
    /// A revisão do cofre que `source` e o grafo representam.
    seen: u64,
    /// A área do grafo global na tela.
    #[cfg(test)]
    canvas: Option<Rect>,
    /// Quantos cálculos foram pedidos à thread.
    #[cfg(test)]
    pub computed: usize,
}

impl Manager {
    pub fn snapshot(&self) -> State {
        State {
            global: self.global.preferences.clone(),
            local: self.local.preferences.clone(),
            local_open: self.local_open,
        }
    }

    pub fn restore(&mut self, mut state: State) {
        self.reset();
        state.global.normalize();
        state.local.normalize();
        self.global.fit = !state.global.fitted;
        self.local.fit = !state.local.fitted;
        self.global.preferences = state.global;
        self.local.preferences = state.local;
        self.local_open = state.local_open;
        self.changed = false;
    }

    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub fn set_active_note(&mut self, path: Option<&std::path::Path>) {
        self.global.anchor = path.map(std::path::Path::to_owned);
    }

    pub fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.source = None;
        self.graph = None;
        self.stale = false;
        self.failures = 0;
    }

    /// Uma nota foi gravada; `before` é a revisão do cofre antes dessa gravação. Sem mudança no
    /// que o grafo mostra (ligações, tags, filtros), nada é recalculado nem copiado.
    pub fn note_saved(&mut self, vault: &Vault, path: &std::path::Path, before: u64) {
        if !self.still_valid(vault, path, before) {
            self.invalidate();
            return;
        }
        self.seen = vault.revision();
        self.stale = true;
        self.global.dates_old = true;
        self.local.dates_old = true;
    }

    fn still_valid(&self, vault: &Vault, path: &std::path::Path, before: u64) -> bool {
        let Some(source) = &self.source else {
            return false;
        };
        // Outra coisa mudou o cofre sem avisar (uma nota criada, por exemplo).
        if before != self.seen {
            return false;
        }
        if vault.is_guest(path) {
            return true;
        }
        match (source.note(path), vault.note(path)) {
            (Some(old), Some(new)) => {
                old.text == new.text
                    || (graph::note_shape(old) == graph::note_shape(new)
                        && self.same_matches(old, new))
            }
            // Um anexo (um quadro, por exemplo): o grafo só olha se ele existe.
            (None, None) => {
                source.attachments.iter().any(|file| file == path)
                    && vault.attachments.iter().any(|file| file == path)
            }
            _ => false,
        }
    }

    /// Toda busca em uso (filtro e grupos) responde igual para o texto de antes e o de agora.
    fn same_matches(&self, old: &Note, new: &Note) -> bool {
        [&self.global, &self.local].into_iter().all(|pane| {
            std::iter::once(&pane.preferences.options)
                .chain(pane.requested.iter().map(|key| &key.options))
                .chain(pane.ready.iter().map(|ready| &ready.key.options))
                .flat_map(|options| {
                    std::iter::once(&options.filter)
                        .chain(options.groups.iter().map(|group| &group.query))
                })
                .filter(|query| !query.trim().is_empty())
                .all(|query| {
                    Query::parse(query)
                        .ok()
                        .is_none_or(|query| query.matches(old) == query.matches(new))
                })
        })
    }

    pub fn reset(&mut self) {
        self.invalidate();
        self.local_open = false;
        self.global = Pane::default();
        self.local = Pane::default();
    }

    /// `true` se o cálculo em andamento morreu sem resposta.
    fn poll(&mut self) -> bool {
        let mut died = false;
        let result = match self.worker.as_ref().map(Receiver::try_recv) {
            Some(Ok(ready)) => Some(ready),
            // A thread morreu sem responder: solta o "calculando" para pedir outro cálculo.
            Some(Err(TryRecvError::Disconnected)) => {
                died = true;
                self.worker = None;
                self.failures = self.failures.saturating_add(1);
                None
            }
            Some(Err(TryRecvError::Empty)) | None => None,
        };
        if let Some(ready) = result {
            self.worker = None;
            self.failures = 0;
            if ready.key.generation == self.generation {
                self.graph = Some(ready.graph.clone());
                let pane = if ready.local {
                    &mut self.local
                } else {
                    &mut self.global
                };
                if pane
                    .ready
                    .as_ref()
                    .is_some_and(|old| old.key.root != ready.key.root)
                {
                    pane.fit = true;
                }
                if pane.preferences.fitted_as != Some(ready.key.arrangement) {
                    pane.fit = true;
                }
                // Recalcular porque o cofre mudou não desfaz os nós arrastados.
                let same_view = pane.ready.as_ref().is_some_and(|old| {
                    old.key.root == ready.key.root
                        && old.key.options == ready.key.options
                        && old.key.forces == ready.key.forces
                        && old.key.arrangement == ready.key.arrangement
                });
                if !same_view {
                    pane.positions.clear();
                }
                pane.drag = None;
                pane.follow = None;
                pane.playback = None;
                pane.dates_old = false;
                pane.timeline = None;
                pane.ready = Some(Arc::new(ready));
            }
        }
        died
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        vault: &Vault,
        root: Option<PathBuf>,
        local: bool,
        blocked: bool,
    ) -> Option<Action> {
        let ctx = ui.ctx().clone();
        ui_probe::scope(
            &ctx,
            if local {
                "local-graph:"
            } else {
                "global-graph:"
            },
            || self.show_inner(ui, vault, root, local, blocked),
        )
    }

    fn show_inner(
        &mut self,
        ui: &mut egui::Ui,
        vault: &Vault,
        root: Option<PathBuf>,
        local: bool,
        blocked: bool,
    ) -> Option<Action> {
        // Sem repintar, o cálculo seguinte só seria pedido no próximo gesto.
        if self.poll() {
            ui.ctx().request_repaint();
        }
        theme::menu_style(ui);
        let mut pane = if local {
            std::mem::take(&mut self.local)
        } else {
            std::mem::take(&mut self.global)
        };
        let previous = pane.preferences.clone();
        // Os valores dos filtros vêm do grafo já calculado; durante um recálculo vale o anterior.
        let catalog_graph = self
            .graph
            .clone()
            .or_else(|| pane.ready.as_ref().map(|ready| ready.graph.clone()));
        if local && pane.preferences.camera_root != root {
            pane.preferences.camera_root = root.clone();
            pane.fit = true;
            pane.positions.clear();
            pane.drag = None;
            pane.follow = None;
            pane.playback = None;
        }
        let mut action = None;
        ui.add_enabled_ui(!blocked, |ui| {
            // Same height and centre line as the note header beside it.
            let header = egui::vec2(
                ui.available_width(),
                theme::space::CONTROL + 2.0 * theme::space::XS,
            );
            ui.allocate_ui_with_layout(header, Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_height(header.y);
                let title = root.as_deref().map_or_else(
                    || "Visão de grafo".to_owned(),
                    |path| format!("Grafo de {}", rustidian::vault::file_title(path)),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if local {
                        let close = theme::icon_button(ui, theme::Icon::Close, "Close local graph");
                        ui_probe::record(ui.ctx(), "close", close.rect);
                        if close.clicked() {
                            action = Some(Action::CloseLocal);
                        }
                    }
                    let settings = ui.selectable_label(pane.preferences.settings, "Configurações");
                    ui_probe::record(ui.ctx(), "settings", settings.rect);
                    if settings.clicked() {
                        pane.preferences.settings = !pane.preferences.settings;
                    }
                    let fit = ui.button(rustidian::i18n::t("Fit"));
                    ui_probe::record(ui.ctx(), "fit", fit.rect);
                    if fit.clicked() {
                        pane.fit = true;
                    }
                    ui.add(
                        egui::Label::new(RichText::new(title).size(13.0))
                            .truncate()
                            .halign(Align::Min),
                    );
                });
            })
        });
        ui.separator();
        let (rect, response) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.0)),
            Sense::click_and_drag(),
        );
        ui_probe::record(ui.ctx(), "canvas", rect);
        #[cfg(test)]
        if !local {
            self.canvas = Some(rect);
        }
        let panel_width = 240.0_f32.min((rect.width() - 20.0).max(100.0));
        let was_playing = pane.playback.is_some();
        if pane.preferences.settings && !blocked {
            let panel_height = (rect.height() - 44.0).max(40.0);
            egui::Area::new(ui.scope_id().with(("graph-settings", local)))
                .fixed_pos(egui::pos2(
                    rect.right() - panel_width - 10.0,
                    rect.top() + 10.0,
                ))
                .order(egui::Order::Foreground)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(ui.visuals().panel_fill)
                        .corner_radius(8)
                        .inner_margin(crate::theme::space::margin(
                            crate::theme::space::M,
                            crate::theme::space::S,
                        ))
                        .show(ui, |ui| {
                            ui.set_width((panel_width - 24.0).max(76.0));
                            ui.set_max_height(panel_height);
                            egui::ScrollArea::vertical()
                                .id_salt("graph-settings-scroll")
                                .max_height(panel_height)
                                .show(ui, |ui| {
                                    settings(
                                        ui,
                                        &mut pane,
                                        local,
                                        catalog_graph.as_deref().map(|graph| &graph.catalog),
                                    )
                                });
                        });
                });
        }
        if !was_playing
            && pane.playback.is_some()
            && pane.dates_old
            && let Some(ready) = &pane.ready
            && let Ok(scene) = &ready.result
        {
            pane.timeline = Some(chronology(vault, &ready.graph, &scene.view));
        }
        let key = Key {
            generation: self.generation,
            options: pane.preferences.options.clone(),
            forces: pane.preferences.forces,
            arrangement: pane.preferences.arrangement,
            root,
        };
        if pane.requested.as_ref() != Some(&key) {
            pane.changed = Instant::now();
            pane.requested = Some(key.clone());
            self.failures = 0;
        }
        let pending = pane.ready.as_ref().is_none_or(|ready| ready.key != key);
        // Um cálculo que morre sempre não é repetido sem parar: espera o cofre mudar.
        if pending && self.worker.is_none() && self.failures < MAX_FAILURES {
            if pane.ready.is_none() || pane.changed.elapsed() >= Duration::from_millis(120) {
                // Algo mudou sem aviso depois da última gravação: o grafo é refeito junto.
                if self.stale && self.seen != vault.revision() {
                    self.graph = None;
                }
                if self.stale || self.source.is_none() {
                    self.source = None;
                    self.stale = false;
                    self.seen = vault.revision();
                }
                let source = self
                    .source
                    .get_or_insert_with(|| Arc::new(vault.clone()))
                    .clone();
                let graph = self.graph.clone();
                #[cfg(test)]
                {
                    self.computed += 1;
                }
                let request = key.clone();
                let ctx = ui.ctx().clone();
                let (sender, receiver) = mpsc::channel();
                self.worker = Some(receiver);
                std::thread::spawn(move || {
                    let graph = graph.unwrap_or_else(|| Arc::new(Graph::from_vault(&source)));
                    let result = graph
                        .visible(&source, &request.options, request.root.as_deref())
                        .map(|view| {
                            let center = request.root.as_deref().and_then(|path| graph.node(path));
                            let communities = graph_layout::communities(&graph, &view);
                            let geometry = match request.arrangement {
                                Arrangement::Communities => Geometry::grouped(
                                    &graph,
                                    &view,
                                    request.forces,
                                    center,
                                    &communities,
                                ),
                                Arrangement::Free => {
                                    Geometry::compute(&graph, &view, request.forces, center)
                                }
                            };
                            let mut degree = vec![0; graph.nodes.len()];
                            for edge in &view.edges {
                                degree[edge.from] += 1;
                                degree[edge.to] += 1;
                            }
                            let mut labels = view.nodes.clone();
                            labels.sort_by_key(|&index| std::cmp::Reverse(degree[index]));
                            let central = match request.arrangement {
                                Arrangement::Communities => {
                                    central_first(&mut labels, &communities)
                                }
                                Arrangement::Free => 0,
                            };
                            let timeline = chronology(&source, &graph, &view);
                            Scene {
                                view,
                                geometry,
                                degree,
                                labels,
                                communities,
                                central,
                                timeline,
                            }
                        });
                    let _ = sender.send(Ready {
                        key: request,
                        local,
                        graph,
                        result,
                    });
                    ctx.request_repaint();
                });
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(120));
            }
        }
        ui_probe::metric(ui.ctx(), "busy", if pending { 1.0 } else { 0.0 });
        ui_probe::metric(ui.ctx(), "depth", pane.preferences.options.depth as f32);
        let painter = ui.painter().with_clip_rect(rect);
        if let Some(ready) = pane.ready.clone() {
            match &ready.result {
                Ok(scene) => {
                    let Scene { view, geometry, .. } = scene;
                    if let Some(playback) = &mut pane.playback {
                        if playback.tick(ui.input(|input| input.unstable_dt)) {
                            ui.ctx().request_repaint_after(Duration::from_millis(16));
                        } else {
                            pane.playback = None;
                            ui.ctx().request_repaint();
                        }
                    }
                    if pane.fit {
                        let reserved = if pane.preferences.settings {
                            panel_width + 20.0
                        } else {
                            0.0
                        };
                        pane.preferences.camera.fit(
                            geometry.bounds,
                            [(rect.width() - reserved).max(1.0), rect.height()],
                        );
                        pane.preferences.camera.pan[0] -= reserved * 0.5;
                        pane.preferences.fitted = true;
                        pane.preferences.fitted_as = Some(ready.key.arrangement);
                        pane.positions.clear();
                        pane.drag = None;
                        pane.follow = None;
                        pane.fit = false;
                    }
                    if !blocked && response.hovered() {
                        let wheel = ui.ctx().input(|input| input.smooth_scroll_delta().y);
                        if wheel != 0.0 {
                            let pointer =
                                response.hover_pos().unwrap_or(rect.center()) - rect.center();
                            pane.preferences
                                .camera
                                .zoom_at((wheel * 0.003).exp(), [pointer.x, pointer.y]);
                            ui.ctx()
                                .input_mut(|input| input.smooth_scroll_delta = Vec2::ZERO);
                        }
                    }
                    interact(
                        ui,
                        &response,
                        &ready,
                        scene,
                        &mut pane,
                        !pending && !blocked,
                    );
                    follow(ui, &ready, &mut pane);
                    let open = paint(
                        ui,
                        &painter,
                        &response,
                        &ready,
                        scene,
                        &pane,
                        !pending && !blocked,
                    );
                    if open.is_some() {
                        action = open;
                    }
                    ui_probe::metric(ui.ctx(), "node-count", view.nodes.len() as f32);
                    ui_probe::metric(ui.ctx(), "edge-count", view.edges.len() as f32);
                    ui_probe::metric(ui.ctx(), "layout-iterations", geometry.iterations as f32);
                    ui_probe::metric(
                        ui.ctx(),
                        "animation-running",
                        if pane.playback.is_some() { 1.0 } else { 0.0 },
                    );
                    if let Some(playback) = &pane.playback {
                        let timeline = pane.timeline.as_ref().unwrap_or(&scene.timeline);
                        let count = view
                            .nodes
                            .iter()
                            .filter(|&&node| timeline.alpha(node, playback.elapsed) > 0.0)
                            .count();
                        if let Some(date) = timeline.date(playback.elapsed) {
                            let date: chrono::DateTime<chrono::Local> = date.into();
                            painter.text(
                                rect.left_bottom() + egui::vec2(12.0, -12.0),
                                egui::Align2::LEFT_BOTTOM,
                                format!(
                                    "{} · {count}/{} notas",
                                    date.format("%Y-%m-%d"),
                                    view.nodes.len()
                                ),
                                FontId::proportional(13.0),
                                ui.visuals().text_color(),
                            );
                        }
                    }
                    if view.nodes.is_empty() {
                        painter.text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "Nenhuma nota encontrada",
                            FontId::proportional(15.0),
                            ui.visuals().weak_text_color(),
                        );
                    }
                }
                Err(error) => {
                    let text = egui::WidgetText::from(
                        RichText::new(error).color(Color32::from_rgb(220, 135, 110)),
                    );
                    let galley = text.into_galley(
                        ui,
                        Some(egui::TextWrapMode::Wrap),
                        (rect.width() - 40.0).max(40.0),
                        FontId::proportional(13.0),
                    );
                    painter.galley(
                        rect.center() - galley.size() * 0.5,
                        galley,
                        ui.visuals().text_color(),
                    );
                }
            }
        }
        if pending {
            painter.text(
                rect.left_bottom() + egui::vec2(12.0, -12.0),
                egui::Align2::LEFT_BOTTOM,
                if self.failures < MAX_FAILURES {
                    "Atualizando o grafo…"
                } else {
                    rustidian::i18n::t(
                        "The graph could not be computed; it will try again when something changes.",
                    )
                },
                FontId::proportional(12.0),
                ui.visuals().weak_text_color(),
            );
        }
        ui_probe::metric(ui.ctx(), "zoom", pane.preferences.camera.zoom);
        ui_probe::metric(ui.ctx(), "pan-x", pane.preferences.camera.pan[0]);
        ui_probe::metric(ui.ctx(), "pan-y", pane.preferences.camera.pan[1]);
        record_preferences(ui, &pane.preferences);
        self.changed |= previous != pane.preferences;
        if local {
            self.local = pane;
        } else {
            self.global = pane;
        }
        action
    }
}

fn toggle(ui: &mut egui::Ui, value: &mut bool, label: &str, probe: &str) {
    let response = ui.checkbox(value, label);
    ui_probe::record(ui.ctx(), probe, response.rect);
}

fn section(ui: &mut egui::Ui, open: &mut bool, label: &str) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
    ui_probe::record(
        ui.ctx(),
        format!("section:{}", label.to_lowercase()),
        response.rect,
    );
    if response.clicked() {
        *open = !*open;
    }
    let color = if response.hovered() {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    theme::icon_image(theme::Icon::Disclosure, color)
        .rotate(
            if *open {
                std::f32::consts::FRAC_PI_2
            } else {
                0.0
            },
            Vec2::splat(0.5),
        )
        .paint_at(
            ui,
            Rect::from_center_size(rect.left_center() + egui::vec2(5.0, 0.0), Vec2::splat(12.0)),
        );
    ui.painter().text(
        rect.left_center() + egui::vec2(20.0, 0.0),
        egui::Align2::LEFT_CENTER,
        rustidian::i18n::t(label),
        FontId::proportional(13.0),
        ui.visuals().text_color(),
    );
    *open
}

fn slider(ui: &mut egui::Ui, slider: egui::Slider<'_>, probe: &str) {
    ui.push_id(probe, |ui| {
        let response = theme::slider(ui, slider);
        let rail_key = ui.scope_id().with("rail");
        // Slider returns the number-field ID while it is edited. Retain the real
        // rail ID so both input paths keep their native behavior.
        if let Some(native) = ui.ctx().read_response(response.id)
            && !native.sense.senses_click()
        {
            ui.data_mut(|data| data.insert_temp(rail_key, native.id));
        }
        if let Some(rail) = ui
            .data(|data| data.get_temp::<egui::Id>(rail_key))
            .and_then(|id| ui.ctx().read_response(id))
        {
            // Sense clicks as well as drags: a complete press/release in one
            // frame must update the rail, even when no drag was started.
            let rail = rail.interact(Sense::click());
            if rail.clicked() || rail.is_pointer_button_down_on() {
                rail.request_focus();
            }
        }
        ui_probe::record(ui.ctx(), probe, response.rect);
    });
}

fn settings(ui: &mut egui::Ui, pane: &mut Pane, local: bool, catalog: Option<&Catalog>) {
    ui.spacing_mut().item_spacing = egui::vec2(crate::theme::space::S, crate::theme::space::S);
    ui.spacing_mut().slider_width = (ui.available_width() - 46.0).clamp(36.0, 170.0);
    ui.style_mut()
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(13.0));
    if section(ui, &mut pane.preferences.sections[0], "Filters") {
        let filter = ui.add(
            egui::TextEdit::singleline(&mut pane.preferences.options.filter)
                .hint_text("Buscar arquivos…")
                .desired_width(f32::INFINITY),
        );
        ui_probe::record(ui.ctx(), "filter", filter.rect);
        for facet in [Facet::Folder, Facet::Type, Facet::Author] {
            facet_filter(ui, pane, facet, catalog);
        }
        if local {
            ui.label("Profundidade");
            slider(
                ui,
                egui::Slider::new(&mut pane.preferences.options.depth, 1..=5),
                "depth-slider",
            );
            toggle(
                ui,
                &mut pane.preferences.options.incoming,
                "Links de entrada",
                "incoming",
            );
            toggle(
                ui,
                &mut pane.preferences.options.outgoing,
                "Links de saída",
                "outgoing",
            );
            toggle(
                ui,
                &mut pane.preferences.options.neighbor_links,
                "Links de vizinhos",
                "neighbor",
            );
        }
        toggle(ui, &mut pane.preferences.options.tags, "Tags", "tags");
        toggle(
            ui,
            &mut pane.preferences.options.attachments,
            "Anexos",
            "attachments",
        );
        toggle(
            ui,
            &mut pane.preferences.options.existing_only,
            "Somente arquivos existentes",
            "existing-only",
        );
        if !local {
            toggle(
                ui,
                &mut pane.preferences.options.orphans,
                "Órfãos",
                "orphans",
            );
        }
        ui.add_space(crate::theme::space::XS);
    }
    if section(ui, &mut pane.preferences.sections[1], "Groups") {
        let mut remove = None;
        let mut reorder = None;
        let group_count = pane.preferences.options.groups.len();
        let owner = ui.scope_id();
        for (index, group) in pane.preferences.options.groups.iter_mut().enumerate() {
            let row = ui.push_id(index, |ui| {
                ui.horizontal(|ui| {
                    let query = ui.add(
                        egui::TextEdit::singleline(&mut group.query)
                            .desired_width((ui.available_width() - 90.0).max(30.0))
                            .hint_text("Termo de busca"),
                    );
                    ui_probe::record(ui.ctx(), format!("group:{index}:query"), query.rect);
                    let mut rgb = [group.color[0], group.color[1], group.color[2]];
                    let color = ui.color_edit_button_srgb(&mut rgb);
                    ui_probe::record(ui.ctx(), format!("group:{index}:color"), color.rect);
                    group.color = [rgb[0], rgb[1], rgb[2], 255];
                    let delete = theme::icon_button(ui, theme::Icon::Close, "Delete group");
                    ui_probe::record(ui.ctx(), format!("group:{index}:delete"), delete.rect);
                    if delete.clicked() {
                        remove = Some(index);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let drag =
                        ui.dnd_drag_source(ui.scope_id().with("drag"), (owner, index), |ui| {
                            ui.small("Arrastar")
                        });
                    ui_probe::record(ui.ctx(), format!("group:{index}:drag"), drag.response.rect);
                    if index > 0 && ui.small_button("Mover para cima").clicked() {
                        reorder = Some((index, index - 1));
                    }
                    if index + 1 < group_count && ui.small_button("Mover para baixo").clicked() {
                        reorder = Some((index, index + 1));
                    }
                });
            });
            if let Some(payload) = row.response.dnd_release_payload::<(egui::Id, usize)>()
                && payload.0 == owner
                && payload.1 < group_count
                && payload.1 != index
            {
                reorder = Some((payload.1, index));
            }
        }
        if let Some(index) = remove {
            pane.preferences.options.groups.remove(index);
        } else if let Some((from, to)) = reorder {
            let group = pane.preferences.options.groups.remove(from);
            pane.preferences.options.groups.insert(to, group);
        }
        let add = ui.button("Novo grupo");
        ui_probe::record(ui.ctx(), "group-add", add.rect);
        if add.clicked() {
            pane.preferences.display.colors = ColorMode::Groups;
            pane.preferences.options.groups.push(Group {
                query: String::new(),
                color: [224, 82, 82, 255],
            });
        }
        ui.add_space(crate::theme::space::XS);
    }
    if section(ui, &mut pane.preferences.sections[2], "Display") {
        ui.label(rustidian::i18n::t("Arrangement"));
        let arrangement = egui::ComboBox::from_id_salt("graph-arrangement")
            .selected_text(arrangement_label(pane.preferences.arrangement))
            .show_ui(ui, |ui| {
                for arrangement in [Arrangement::Communities, Arrangement::Free] {
                    ui.selectable_value(
                        &mut pane.preferences.arrangement,
                        arrangement,
                        arrangement_label(arrangement),
                    );
                }
            });
        ui_probe::record(ui.ctx(), "arrangement", arrangement.response.rect);
        ui.label("Colorir por");
        let color_mode = egui::ComboBox::from_id_salt("graph-color-mode")
            .selected_text(rustidian::i18n::t(pane.preferences.display.colors.label()))
            .show_ui(ui, |ui| {
                for mode in [
                    ColorMode::Communities,
                    ColorMode::Groups,
                    ColorMode::LinkDirection,
                ] {
                    let response = ui.selectable_value(
                        &mut pane.preferences.display.colors,
                        mode,
                        rustidian::i18n::t(mode.label()),
                    );
                    ui_probe::record(
                        ui.ctx(),
                        format!("color-mode:{}", mode.label()),
                        response.rect,
                    );
                }
            });
        ui_probe::record(ui.ctx(), "color-mode", color_mode.response.rect);
        if pane.preferences.display.colors == ColorMode::LinkDirection {
            for (label, relation) in [("Entrada", 1), ("Saída", 2), ("Ambas as direções", 3)] {
                ui.colored_label(direction_color(ui, relation), label);
            }
            ui.small(if local {
                "Em relação à nota atual"
            } else {
                "Nota atual; passe o mouse sobre outra para ver as conexões dela"
            });
        }
        if pane.preferences.display.colors == ColorMode::Communities {
            ui.small(rustidian::i18n::t(
                "Each color is a set of notes with many links between them.",
            ));
        }
        toggle(ui, &mut pane.preferences.display.arrows, "Setas", "arrows");
        toggle(
            ui,
            &mut pane.preferences.display.follow,
            rustidian::i18n::t("Linked notes follow the drag"),
            "follow",
        );
        for (label, value, range, probe) in [
            (
                "Limite de esmaecimento do texto",
                &mut pane.preferences.display.fade,
                -3.0..=3.0,
                "text-fade",
            ),
            (
                "Tamanho dos nós",
                &mut pane.preferences.display.size,
                0.1..=5.0,
                "node-size",
            ),
            (
                "Espessura dos links",
                &mut pane.preferences.display.thickness,
                0.1..=5.0,
                "link-thickness",
            ),
        ] {
            ui.label(label);
            slider(ui, egui::Slider::new(value, range), probe);
        }
        let running = pane.playback.is_some();
        let available = pane.ready.as_ref().is_some_and(|ready| {
            ready
                .result
                .as_ref()
                .is_ok_and(|scene| !scene.view.nodes.is_empty())
        });
        let animate = ui.add_enabled(available, egui::Button::new(if running { "Parar animação" } else { "Animar" }))
            .on_hover_text("Reproduz as notas pela data de criação; usa a data de modificação quando a de criação não está disponível.");
        ui_probe::record(
            ui.ctx(),
            if running { "animate-stop" } else { "animate" },
            animate.rect,
        );
        if animate.clicked() {
            pane.playback = if running {
                None
            } else {
                Some(Playback::default())
            };
            ui.ctx().request_repaint();
        }
        ui.add_space(crate::theme::space::XS);
    }
    if section(ui, &mut pane.preferences.sections[3], "Forces") {
        for (label, value, range, probe) in [
            (
                "Força central",
                &mut pane.preferences.forces.center,
                0.0..=1.0,
                "force-center",
            ),
            (
                "Força de repulsão",
                &mut pane.preferences.forces.repel,
                0.0..=20.0,
                "force-repel",
            ),
            (
                "Força dos links",
                &mut pane.preferences.forces.link,
                0.0..=1.0,
                "force-link",
            ),
            (
                "Distância dos links",
                &mut pane.preferences.forces.distance,
                30.0..=500.0,
                "force-distance",
            ),
        ] {
            ui.label(label);
            slider(ui, egui::Slider::new(value, range), probe);
        }
    }
    ui.separator();
    let reset = ui.button("Restaurar configurações padrão");
    ui_probe::record(ui.ctx(), "reset", reset.rect);
    if reset.clicked() {
        pane.preferences.options = Options::default();
        pane.preferences.forces = Forces::default();
        pane.preferences.arrangement = Arrangement::default();
        pane.preferences.display = Display::default();
        pane.fit = true;
        pane.playback = None;
    }
}

/// Um filtro de seleção múltipla: o botão abre uma lista com busca, caixas de marcar (cada valor
/// com a contagem de notas) e "Limpar". A lista fica aberta no próprio painel.
fn facet_filter(ui: &mut egui::Ui, pane: &mut Pane, facet: Facet, catalog: Option<&Catalog>) {
    let (slot, title, probe) = match facet {
        Facet::Folder => (0, "Folder", "folder"),
        Facet::Type => (1, "Type", "type"),
        Facet::Author => (2, "Author", "author"),
    };
    let chosen = pane.preferences.options.filters.selected(facet).len();
    let name = rustidian::i18n::t(title);
    let text = if chosen > 0 {
        format!("{name} · {chosen}")
    } else {
        name.to_owned()
    };
    // Sempre com moldura, para parecer botão; o texto na cor de destaque diz que há escolha.
    let visuals = ui.visuals();
    let mut label = RichText::new(text);
    if chosen > 0 {
        label = label.color(theme::accent(ui)).strong();
    }
    let button = ui.add_sized(
        [ui.available_width(), 24.0],
        egui::Button::new(label)
            .fill(visuals.faint_bg_color)
            .stroke(visuals.widgets.noninteractive.bg_stroke),
    );
    ui_probe::record(ui.ctx(), format!("filter-{probe}"), button.rect);
    if button.clicked() {
        pane.facet_open[slot] = !pane.facet_open[slot];
    }
    if !pane.facet_open[slot] {
        return;
    }
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let search = ui.add(
            egui::TextEdit::singleline(&mut pane.facet_search[slot])
                .hint_text(rustidian::i18n::t("Search…"))
                .desired_width(f32::INFINITY),
        );
        ui_probe::record(ui.ctx(), format!("filter-{probe}-search"), search.rect);
        let values = catalog.map_or(&[][..], |catalog| catalog.values(facet));
        let mut rows: Vec<(String, usize)> =
            graph_filters::search(values, &pane.facet_search[slot])
                .into_iter()
                .map(|value| (value.name.clone(), value.count))
                .collect();
        // Uma escolha guardada que o cofre não tem mais continua na lista, para dar para desmarcar.
        let wanted = graph_filters::fold(&pane.facet_search[slot]);
        for name in pane.preferences.options.filters.selected(facet) {
            if !values
                .iter()
                .any(|value| graph_filters::same(&value.name, name))
                && graph_filters::fold(name).contains(&wanted)
            {
                rows.push((name.clone(), 0));
            }
        }
        if rows.is_empty() {
            ui.weak(rustidian::i18n::t("No values"));
        }
        let row_height = ui.spacing().interact_size.y;
        let mut toggled = None;
        egui::ScrollArea::vertical()
            .id_salt(("graph-facet", slot))
            .max_height(160.0)
            .auto_shrink([false, true])
            .show_rows(ui, row_height, rows.len(), |ui, range| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                for (name, count) in &rows[range] {
                    let shown = if name.is_empty() {
                        rustidian::i18n::t("Vault root")
                    } else {
                        name
                    };
                    let mut on = pane.preferences.options.filters.is_selected(facet, name);
                    let response = ui
                        .checkbox(&mut on, format!("{shown} ({count})"))
                        .on_hover_text(shown);
                    ui_probe::record(ui.ctx(), format!("filter-{probe}:{name}"), response.rect);
                    if response.changed() {
                        toggled = Some(name.clone());
                    }
                }
            });
        if let Some(name) = toggled {
            pane.preferences.options.filters.toggle(facet, &name);
        }
        let clear = ui.add_enabled(
            chosen > 0,
            egui::Button::new(rustidian::i18n::t("Clear")).small(),
        );
        ui_probe::record(ui.ctx(), format!("filter-{probe}-clear"), clear.rect);
        if clear.clicked() {
            pane.preferences.options.filters.clear(facet);
        }
    });
}

#[cfg(test)]
impl Manager {
    /// Onde a nota está agora no grafo global, em pontos da tela.
    pub fn test_node_at(&self, path: &str) -> Option<Pos2> {
        let ready = self.global.ready.as_ref()?;
        let scene = ready.result.as_ref().ok()?;
        let node = ready.graph.node(std::path::Path::new(path))?;
        Some(screen_position(
            &self.global,
            &ready.graph,
            &scene.geometry,
            node,
            self.canvas?,
        ))
    }

    /// As molas do arrasto ainda se mexem?
    pub fn test_following(&self) -> bool {
        self.global.follow.is_some()
    }

    pub fn test_set_follow(&mut self, on: bool) {
        self.global.preferences.display.follow = on;
    }

    /// Abre a seção Filtros do grafo global (as seções começam fechadas).
    pub fn test_open_filters(&mut self) {
        self.global.preferences.sections[0] = true;
    }

    /// As notas (só arquivos de nota) que o grafo global mostra agora, em ordem; `None` até o
    /// primeiro cálculo terminar.
    pub fn test_notes(&self) -> Option<Vec<String>> {
        let ready = self.global.ready.as_ref()?;
        let scene = ready.result.as_ref().ok()?;
        // Só vale o resultado do pedido atual: um filtro novo ainda não calculado não conta.
        (self.global.requested.as_ref() == Some(&ready.key)).then_some(())?;
        let mut notes: Vec<String> = scene
            .view
            .nodes
            .iter()
            .map(|&node| &ready.graph.nodes[node])
            .filter(|node| node.kind == Kind::Note)
            .map(|node| node.path.to_string_lossy().replace('\\', "/"))
            .collect();
        notes.sort();
        Some(notes)
    }

    pub fn test_filters(&self) -> graph_filters::Filters {
        self.global.preferences.options.filters.clone()
    }

    /// Nada calculando e a cena do grafo local é a do pedido atual.
    pub fn test_local_idle(&self) -> bool {
        self.worker.is_none()
            && self
                .local
                .ready
                .as_ref()
                .zip(self.local.requested.as_ref())
                .is_some_and(|(ready, key)| ready.key == *key && key.generation == self.generation)
    }

    pub fn test_set_local_filter(&mut self, filter: &str) {
        self.local.preferences.options.filter = filter.to_owned();
    }

    /// Põe um nó onde o arrasto o deixaria.
    pub fn test_place(&mut self, path: &std::path::Path, at: [f32; 2]) {
        self.local.positions.insert(path.to_owned(), at);
    }

    pub fn test_position(&self, path: &std::path::Path) -> Option<[f32; 2]> {
        self.local.positions.get(path).copied()
    }

    /// O grafo guardado é o mesmo que o cofre daria agora?
    pub fn test_matches(&self, vault: &Vault) -> bool {
        self.graph
            .as_deref()
            .is_some_and(|graph| *graph == Graph::from_vault(vault))
    }
}

fn arrangement_label(arrangement: Arrangement) -> &'static str {
    rustidian::i18n::t(match arrangement {
        Arrangement::Communities => "By topic",
        Arrangement::Free => "Free",
    })
}

/// Traz para o começo a nota mais ligada de cada grupo com 4 notas ou mais e diz quantas são.
/// `labels` já vem da mais para a menos ligada.
fn central_first(labels: &mut [usize], communities: &[Option<usize>]) -> usize {
    let mut sizes = HashMap::<usize, usize>::new();
    for community in communities.iter().flatten() {
        *sizes.entry(*community).or_default() += 1;
    }
    let central: std::collections::HashSet<usize> = labels
        .iter()
        .copied()
        .filter(|&node| {
            // `remove`: só a primeira de cada grupo.
            communities[node]
                .and_then(|community| sizes.remove(&community))
                .is_some_and(|size| size >= 4)
        })
        .collect();
    labels.sort_by_key(|node| !central.contains(node));
    central.len()
}

fn chronology(source: &Vault, graph: &Graph, view: &View) -> Timeline {
    let mut dates = vec![None; graph.nodes.len()];
    for &node in &view.nodes {
        if matches!(graph.nodes[node].kind, Kind::Note | Kind::Attachment) {
            dates[node] = std::fs::metadata(source.root.join(&graph.nodes[node].path))
                .ok()
                .and_then(|metadata| metadata.created().or_else(|_| metadata.modified()).ok());
        }
    }
    // Virtual targets appear with their first real neighbor, never before it.
    for edge in &view.edges {
        for (from, to) in [(edge.from, edge.to), (edge.to, edge.from)] {
            if matches!(graph.nodes[to].kind, Kind::Tag | Kind::Unresolved)
                && let Some(date) = dates[from]
            {
                let date = date.checked_add(Duration::from_nanos(1)).unwrap_or(date);
                dates[to] = Some(dates[to].map_or(date, |before| before.min(date)));
            }
        }
    }
    Timeline::new(
        graph.nodes.len(),
        view.nodes
            .iter()
            .map(|&node| (node, dates[node].unwrap_or(SystemTime::UNIX_EPOCH)))
            .collect(),
    )
}

fn node_opacity(pane: &Pane, scene: &Scene, node: usize) -> f32 {
    let timeline = pane.timeline.as_ref().unwrap_or(&scene.timeline);
    pane.playback
        .as_ref()
        .map_or(1.0, |playback| timeline.alpha(node, playback.elapsed))
}

fn direction_color(ui: &egui::Ui, relation: u8) -> Color32 {
    let [red, green, blue] = match (ui.visuals().dark_mode, relation) {
        (true, 1) => [112, 173, 237],
        (true, 2) => [112, 207, 157],
        (true, _) => [191, 154, 232],
        (false, 1) => [38, 96, 171],
        (false, 2) => [32, 119, 77],
        (false, _) => [116, 67, 164],
    };
    Color32::from_rgb(red, green, blue)
}

/// A cor de um assunto; do 11º em diante elas se repetem.
fn community_color(ui: &egui::Ui, community: usize) -> Color32 {
    const DARK: [u32; 10] = [
        0x5aa9e6, 0xf2a65a, 0x6cc58f, 0xe0709a, 0xa58be0, 0xd8c14a, 0x4fc3c0, 0xe2705f, 0x9bbf4f,
        0xc98bd0,
    ];
    const LIGHT: [u32; 10] = [
        0x2a78b8, 0xc06a14, 0x2c8a55, 0xb83a6b, 0x6d4fbd, 0x927a00, 0x148885, 0xb9402f, 0x62861a,
        0x94529d,
    ];
    let colors = if ui.visuals().dark_mode { DARK } else { LIGHT };
    let [_, red, green, blue] = colors[community % colors.len()].to_be_bytes();
    Color32::from_rgb(red, green, blue)
}

fn record_preferences(ui: &egui::Ui, preferences: &Preferences) {
    if !ui_probe::enabled() {
        return;
    }
    ui_probe::metric(
        ui.ctx(),
        "settings-open",
        u8::from(preferences.settings) as f32,
    );
    for (name, open) in ["filters", "groups", "display", "forces"]
        .into_iter()
        .zip(preferences.sections)
    {
        ui_probe::metric(
            ui.ctx(),
            &format!("section-open:{name}"),
            u8::from(open) as f32,
        );
    }
    for (name, value) in [
        ("text-fade", preferences.display.fade),
        ("node-size", preferences.display.size),
        ("link-thickness", preferences.display.thickness),
        ("force-center", preferences.forces.center),
        ("force-repel", preferences.forces.repel),
        ("force-link", preferences.forces.link),
        ("force-distance", preferences.forces.distance),
        (
            "color-mode",
            u8::from(preferences.display.colors == ColorMode::LinkDirection) as f32,
        ),
    ] {
        ui_probe::metric(ui.ctx(), &format!("value:{name}"), value);
    }
    for (name, checked) in [
        ("tags", preferences.options.tags),
        ("attachments", preferences.options.attachments),
        ("existing-only", preferences.options.existing_only),
        ("orphans", preferences.options.orphans),
        ("incoming", preferences.options.incoming),
        ("outgoing", preferences.options.outgoing),
        ("neighbor", preferences.options.neighbor_links),
        ("arrows", preferences.display.arrows),
    ] {
        ui_probe::metric(
            ui.ctx(),
            &format!("checked:{name}"),
            u8::from(checked) as f32,
        );
    }
}

fn screen_position(
    pane: &Pane,
    graph: &Graph,
    geometry: &Geometry,
    node: usize,
    rect: Rect,
) -> Pos2 {
    let world = pane
        .positions
        .get(&graph.nodes[node].path)
        .copied()
        .unwrap_or(geometry.points[node]);
    let point = pane.preferences.camera.project(world);
    rect.center() + egui::vec2(point[0], point[1])
}

fn node_radius(pane: &Pane, scene: &Scene, node: usize) -> f32 {
    if pane.preferences.arrangement == Arrangement::Communities {
        return (graph_clusters::node_size(scene.degree[node])
            * pane.preferences.camera.zoom.sqrt().clamp(0.35, 1.2)
            * pane.preferences.display.size)
            .max(2.0);
    }
    (((6.0 + 0.5 * (scene.degree[node] as f32).sqrt()).min(9.0)
        * pane.preferences.camera.zoom.sqrt().clamp(0.35, 1.2))
    .min(10.0)
        * pane.preferences.display.size)
        .max(2.0)
}

fn node_at(pane: &Pane, ready: &Ready, scene: &Scene, rect: Rect, pointer: Pos2) -> Option<usize> {
    scene
        .view
        .nodes
        .iter()
        .copied()
        .filter(|&node| node_opacity(pane, scene, node) > 0.0)
        .filter(|&node| {
            screen_position(pane, &ready.graph, &scene.geometry, node, rect).distance_sq(pointer)
                <= (node_radius(pane, scene, node).max(7.0) + 4.0).powi(2)
        })
        .min_by(|&a, &b| {
            screen_position(pane, &ready.graph, &scene.geometry, a, rect)
                .distance_sq(pointer)
                .total_cmp(
                    &screen_position(pane, &ready.graph, &scene.geometry, b, rect)
                        .distance_sq(pointer),
                )
        })
}

fn interact(
    ui: &egui::Ui,
    response: &egui::Response,
    ready: &Ready,
    scene: &Scene,
    pane: &mut Pane,
    interactive: bool,
) {
    if !interactive {
        pane.drag = None;
        return;
    }
    let start_button = [egui::PointerButton::Middle, egui::PointerButton::Primary]
        .into_iter()
        .find(|&button| response.drag_started_by(button));
    if pane.drag.is_none()
        && let Some(button) = start_button
        && let Some(origin) = ui.input(|input| input.pointer.press_origin())
    {
        let node = (button == egui::PointerButton::Primary)
            .then(|| node_at(pane, ready, scene, response.rect, origin))
            .flatten();
        let target = if let Some(node) = node {
            let path = ready.graph.nodes[node].path.clone();
            DragTarget::Node {
                before: pane.positions.clone(),
                path,
                offset: screen_position(pane, &ready.graph, &scene.geometry, node, response.rect)
                    - origin,
            }
        } else {
            DragTarget::Canvas {
                origin,
                before: pane.preferences.camera.pan,
            }
        };
        if let Some(node) = node {
            pane.follow = pane.preferences.display.follow.then(|| {
                Follow::new(
                    node,
                    scene.view.edges.iter().map(|edge| (edge.from, edge.to)),
                    |node| {
                        pane.positions
                            .get(&ready.graph.nodes[node].path)
                            .copied()
                            .unwrap_or(scene.geometry.points[node])
                    },
                )
            });
        }
        pane.drag = Some(Drag {
            target,
            button,
            cancelled: false,
        });
    }
    let Some(drag) = &mut pane.drag else {
        return;
    };
    if !drag.cancelled
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        match &drag.target {
            DragTarget::Node { before, .. } => {
                pane.positions.clone_from(before);
                pane.follow = None;
            }
            DragTarget::Canvas { before, .. } => pane.preferences.camera.pan = *before,
        }
        drag.cancelled = true;
    }
    let (down, pointer) = ui.input(|input| {
        let down = input.pointer.button_down(drag.button);
        // A release and a later hover can share one frame. Commit the release
        // position, not that later hover, and include the drag threshold distance.
        let pointer = if down {
            input.pointer.interact_pos()
        } else {
            input.events.iter().rev().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: false,
                    ..
                } if *button == drag.button => Some(*pos),
                _ => None,
            })
        };
        (down, pointer)
    });
    if !drag.cancelled
        && let Some(pointer) = pointer
    {
        match &drag.target {
            DragTarget::Node { path, offset, .. } => {
                let screen = pointer + *offset - response.rect.center();
                let camera = pane.preferences.camera;
                let at = [
                    (screen.x - camera.pan[0]) / camera.zoom,
                    (screen.y - camera.pan[1]) / camera.zoom,
                ];
                pane.positions.insert(path.clone(), at);
                if let Some(follow) = &mut pane.follow {
                    follow.hold(at);
                }
            }
            DragTarget::Canvas { origin, before } => {
                let delta = pointer - *origin;
                pane.preferences.camera.pan = [before[0] + delta.x, before[1] + delta.y];
            }
        }
    }
    if !down {
        pane.drag = None;
    }
}

/// Um quadro das molas: as notas ligadas à arrastada vão atrás dela, também depois de soltar, até
/// pararem. Parado, não pede mais quadros.
fn follow(ui: &egui::Ui, ready: &Ready, pane: &mut Pane) {
    let Some(follow) = &mut pane.follow else {
        return;
    };
    let moving = follow.advance(ui.input(|input| input.unstable_dt));
    for (node, point, moved) in follow.positions() {
        let path = &ready.graph.nodes[node].path;
        if let Some(position) = pane.positions.get_mut(path) {
            *position = point;
        } else if moved {
            pane.positions.insert(path.clone(), point);
        }
    }
    if moving {
        ui.ctx().request_repaint();
    } else if pane.drag.is_none() {
        pane.follow = None;
    }
}

/// O destaque da nota sob o ponteiro: ela, as ligadas a ela e a força (0 a 1) com que o resto
/// se apaga. A força entra e sai aos poucos, para o grafo não piscar enquanto o ponteiro passa.
fn focus(
    ui: &egui::Ui,
    id: egui::Id,
    view: &View,
    hovered: Option<usize>,
) -> (std::collections::HashSet<usize>, f32) {
    let id = id.with("focus");
    let strength = ui.ctx().animate_bool_with_time(id, hovered.is_some(), 0.18);
    if let Some(node) = hovered {
        ui.data_mut(|data| data.insert_temp(id, node));
    }
    let mut near = std::collections::HashSet::new();
    if strength > 0.0
        && let Some(node) = hovered.or_else(|| ui.data(|data| data.get_temp(id)))
    {
        near.insert(node);
        for edge in &view.edges {
            if edge.from == node {
                near.insert(edge.to);
            } else if edge.to == node {
                near.insert(edge.from);
            }
        }
    }
    (near, strength)
}

fn paint(
    ui: &egui::Ui,
    painter: &egui::Painter,
    response: &egui::Response,
    ready: &Ready,
    scene: &Scene,
    pane: &Pane,
    interactive: bool,
) -> Option<Action> {
    let rect = response.rect;
    let Scene {
        view,
        geometry,
        labels,
        communities,
        central,
        ..
    } = scene;
    let screen = |node| screen_position(pane, &ready.graph, geometry, node, rect);
    let radius = |node| node_radius(pane, scene, node);
    let pointer = response.hover_pos();
    let hovered = pointer.and_then(|pointer| node_at(pane, ready, scene, rect, pointer));
    let (near, strength) = focus(ui, response.id, view, hovered);
    let dim = |lit: bool| if lit { 1.0 } else { 1.0 - 0.78 * strength };
    let by_topic = pane.preferences.display.colors == ColorMode::Communities;
    let graph = &ready.graph;
    let root = ready.key.root.as_deref().and_then(|path| graph.node(path));
    let current = pane
        .anchor
        .as_deref()
        .and_then(|path| graph.node(path))
        .filter(|index| view.nodes.contains(index));
    let anchor = (pane.preferences.display.colors == ColorMode::LinkDirection)
        .then_some(root.or(hovered).or(current))
        .flatten();
    let mut directions = HashMap::<usize, u8>::new();
    for edge in &view.edges {
        let opacity = node_opacity(pane, scene, edge.from).min(node_opacity(pane, scene, edge.to));
        if opacity <= 0.0 {
            continue;
        }
        if pane.preferences.display.colors == ColorMode::LinkDirection {
            if anchor == Some(edge.to) {
                *directions.entry(edge.from).or_default() |= 1;
            }
            if anchor == Some(edge.from) {
                *directions.entry(edge.to).or_default() |= 2;
            }
            if anchor.is_none() {
                // A graph opened from an empty/filtered note still has meaningful
                // colors: incoming-only, outgoing-only, and both link roles.
                *directions.entry(edge.to).or_default() |= 1;
                *directions.entry(edge.from).or_default() |= 2;
            }
        }
        let start = screen(edge.from);
        let end = screen(edge.to);
        let radius = radius(edge.from).max(radius(edge.to));
        if !Rect::from_two_pos(start, end)
            .expand(radius)
            .intersects(rect)
        {
            continue;
        }
        let active = hovered == Some(edge.from) || hovered == Some(edge.to);
        let color = if active {
            theme::accent(ui)
        } else if by_topic
            && let Some(community) = communities[edge.from]
            && communities[edge.to] == Some(community)
        {
            community_color(ui, community).gamma_multiply(0.38)
        } else {
            ui.visuals()
                .weak_text_color()
                .gamma_multiply(if by_topic { 0.26 } else { 0.42 })
        };
        let stroke = Stroke::new(
            pane.preferences.display.thickness.max(0.25),
            color.gamma_multiply(opacity * dim(active)),
        );
        if pane.preferences.display.arrows && (end - start).length() > radius * 2.0 {
            let direction = (end - start).normalized();
            let begin = start + direction * radius;
            let target = end - direction * (radius + 2.0);
            painter.arrow(begin, target - begin, stroke);
        } else {
            painter.line_segment([start, end], stroke);
        }
    }
    for &index in &view.nodes {
        let opacity = node_opacity(pane, scene, index);
        if opacity <= 0.0 {
            continue;
        }
        let node = &graph.nodes[index];
        let point = screen(index);
        if !rect.expand(50.0).contains(point) {
            continue;
        }
        let size = radius(index);
        let color = if anchor == Some(index) {
            theme::accent(ui)
        } else if let Some(&relation) = directions.get(&index) {
            direction_color(ui, relation)
        } else if pane.preferences.display.colors == ColorMode::Groups
            && let Some(&group) = view.groups.get(&index)
        {
            let rgba = ready.key.options.groups[group].color;
            Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3])
        } else if by_topic
            && node.kind != Kind::Unresolved
            && Some(index) != root
            && let Some(community) = communities[index]
        {
            community_color(ui, community)
        } else if Some(index) == root || hovered == Some(index) {
            theme::accent(ui)
        } else {
            match node.kind {
                Kind::Unresolved => ui.visuals().weak_text_color().gamma_multiply(0.45),
                Kind::Tag => theme::accent(ui).gamma_multiply(0.8),
                Kind::Attachment => Color32::from_rgb(185, 152, 91),
                Kind::Note => ui.visuals().weak_text_color(),
            }
        };
        painter.circle_filled(
            point,
            size * opacity.sqrt(),
            color.gamma_multiply(opacity * dim(near.contains(&index))),
        );
        if ui_probe::enabled() {
            ui_probe::record(
                ui.ctx(),
                format!("node:{}", node.path.display()),
                Rect::from_center_size(point, Vec2::splat(size.max(7.0) * 2.0)).intersect(rect),
            );
        }
    }
    // Grid cells only find candidates. Exact intersections keep the same labels
    // when a pan moves their rectangles across cell boundaries.
    let mut occupied = HashMap::<(i32, i32), Vec<Rect>>::new();
    let fade =
        ((pane.preferences.camera.zoom * 2.0_f32.powf(-pane.preferences.display.fade) - 0.3) / 0.7)
            .clamp(0.0, 1.0);
    for (index, central) in hovered.map(|index| (index, false)).into_iter().chain(
        labels
            .iter()
            .enumerate()
            .map(|(position, &index)| (index, position < *central))
            .filter(|(index, _)| Some(*index) != hovered),
    ) {
        let opacity = node_opacity(pane, scene, index);
        // A nota central dá nome ao grupo: aparece mesmo com o grafo inteiro na tela.
        let fade = if central { fade.max(0.95) } else { fade } * dim(near.contains(&index));
        if opacity <= 0.0 {
            continue;
        }
        let node = &graph.nodes[index];
        let point = screen(index);
        if !rect.expand(300.0).contains(point) || (fade == 0.0 && hovered != Some(index)) {
            continue;
        }
        let active = hovered == Some(index);
        let color =
            ui.visuals()
                .text_color()
                .gamma_multiply(if active { opacity } else { fade * opacity });
        let font = FontId::proportional(16.0);
        let galley = egui::WidgetText::from(RichText::new(&node.label).color(color)).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            (rect.width() * 0.45).clamp(30.0, 240.0),
            font,
        );
        let position = Pos2::new(
            point.x - galley.size().x * 0.5,
            point.y + radius(index) + 5.0,
        );
        let bounds = Rect::from_min_size(position, galley.size()).expand(3.0);
        let cells = || {
            let x = (bounds.left() / 24.0).floor() as i32..=(bounds.right() / 24.0).floor() as i32;
            let y = (bounds.top() / 24.0).floor() as i32..=(bounds.bottom() / 24.0).floor() as i32;
            x.flat_map(move |x| y.clone().map(move |y| (x, y)))
        };
        if active
            || !cells().any(|cell| {
                occupied
                    .get(&cell)
                    .is_some_and(|others| others.iter().any(|other| other.intersects(bounds)))
            })
        {
            for cell in cells() {
                occupied.entry(cell).or_default().push(bounds);
            }
            painter.galley(position, galley, color);
        }
    }
    if let Some(index) = hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        response.clone().on_hover_ui(|ui| {
            ui.label(RichText::new(&graph.nodes[index].label).size(13.0));
        });
    }
    if pane
        .drag
        .as_ref()
        .is_some_and(|drag| drag.button == egui::PointerButton::Middle && !drag.cancelled)
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    if interactive
        && response.clicked()
        && let Some(index) = hovered
    {
        let node = &graph.nodes[index];
        return Some(Action::Open {
            path: node.path.clone(),
            kind: node.kind,
        });
    }
    None
}

#[cfg(test)]
mod rev_c15 {
    use super::*;

    #[test]
    fn calculo_que_morre_nao_deixa_o_grafo_ocupado_para_sempre() {
        let mut manager = Manager::default();
        let (sender, receiver) = mpsc::channel::<Ready>();
        manager.worker = Some(receiver);
        assert!(!manager.poll());
        assert!(manager.worker.is_some(), "ainda calculando");
        drop(sender);
        assert!(manager.poll(), "avisa para repintar");
        assert!(
            manager.worker.is_none(),
            "a thread morreu: pode pedir outro cálculo"
        );
        assert_eq!(manager.failures, 1);
        manager.invalidate();
        assert_eq!(manager.failures, 0);
    }
}
