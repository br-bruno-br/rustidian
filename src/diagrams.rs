//! Native Mermaid rendering, once per source/theme, away from the UI thread.
use crate::diagram_view::{self, Diagram};
use eframe::egui;
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, SyncSender},
    },
    time::{Duration, Instant},
};

#[derive(Clone)]
enum State {
    Pending,
    Ready {
        uri: String,
        micros: u64,
        natural: egui::Vec2,
    },
    Failed(String),
}

struct Entry {
    source: String,
    dark: bool,
    state: State,
}
struct Job {
    source: String,
    dark: bool,
    uri: String,
    ctx: egui::Context,
}
struct Renderer {
    jobs: SyncSender<Job>,
    cache: Arc<Mutex<VecDeque<Entry>>>,
    renders: Arc<AtomicUsize>,
}

fn render(source: &str, dark: bool) -> Result<String, String> {
    let mut options = mermaid_rs_renderer::RenderOptions::mermaid_default();
    if dark {
        options.theme = mermaid_rs_renderer::Theme::dark();
    }
    options.theme.font_family = "Inter".into();
    let background = options.theme.background.clone();
    mermaid_rs_renderer::render_with_options(source, options)
        .map(|svg| without_background(svg, &background))
        .map_err(|error| error.to_string())
}

/// Tira o retângulo de fundo, que vem logo depois da abertura do `<svg>`: o fundo é o do quadro,
/// na cor da paleta em uso. Gráfico XY e linha do tempo pintam um segundo, também na origem.
fn without_background(mut svg: String, background: &str) -> String {
    let opening = svg.find('>').map_or(0, |end| end + 1);
    if svg[opening..].starts_with("<rect ")
        && let Some(end) = svg[opening..].find("/>")
    {
        svg.replace_range(opening..opening + end + 2, "");
    }
    if let Some(start) = svg.find("<rect x=\"0\" y=\"0\" ")
        && let Some(end) = svg[start..].find("/>")
        && svg[start..start + end].ends_with(&format!("fill=\"{background}\""))
    {
        svg.replace_range(start..start + end + 2, "");
    }
    svg
}

fn svg_paths(svg: &str) -> Result<(String, egui::Vec2), String> {
    usvg::Tree::from_str(svg, &crate::svg_loader::svg_options())
        .map(|tree| {
            let size = tree.size();
            (
                tree.to_string(&usvg::WriteOptions::default()),
                egui::vec2(size.width(), size.height()),
            )
        })
        .map_err(|error| error.to_string())
}

impl Renderer {
    fn new() -> Self {
        let (jobs, incoming) = mpsc::sync_channel::<Job>(2);
        let cache = Arc::new(Mutex::new(VecDeque::<Entry>::new()));
        let rendered_cache = Arc::clone(&cache);
        let renders = Arc::new(AtomicUsize::new(0));
        let rendered_count = Arc::clone(&renders);
        std::thread::spawn(move || {
            while let Ok(job) = incoming.recv() {
                let start = Instant::now();
                let result = std::panic::catch_unwind(|| {
                    render(&job.source, job.dark).and_then(|svg| svg_paths(&svg))
                })
                .unwrap_or_else(|_| Err("Não foi possível exibir este diagrama.".into()));
                rendered_count.fetch_add(1, Ordering::Relaxed);
                let mut cache = rendered_cache
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                if let Some(entry) = cache
                    .iter_mut()
                    .find(|entry| entry.source == job.source && entry.dark == job.dark)
                {
                    entry.state = match result {
                        Ok((svg, natural)) => {
                            job.ctx.include_bytes(job.uri.clone(), svg.into_bytes());
                            State::Ready {
                                uri: job.uri,
                                micros: start.elapsed().as_micros() as u64,
                                natural,
                            }
                        }
                        Err(error) => State::Failed(error),
                    };
                }
                drop(cache);
                job.ctx.request_repaint();
            }
        });
        Self {
            jobs,
            cache,
            renders,
        }
    }

    fn request(&self, ctx: &egui::Context, source: &str, dark: bool) -> State {
        let mut cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(index) = cache
            .iter()
            .position(|entry| entry.source == source && entry.dark == dark)
        {
            let entry = cache.remove(index).unwrap();
            let state = entry.state.clone();
            cache.push_back(entry);
            return state;
        }
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let uri = format!(
            "bytes://mermaid/{}.svg",
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let job = Job {
            source: source.into(),
            dark,
            uri,
            ctx: ctx.clone(),
        };
        if self.jobs.try_send(job).is_err() {
            ctx.request_repaint_after(Duration::from_millis(20));
            return State::Pending;
        }
        if cache.len() >= 16
            && let Some(Entry {
                state: State::Ready { uri, .. },
                ..
            }) = cache.pop_front()
        {
            ctx.forget_image(&uri);
        }
        cache.push_back(Entry {
            source: source.into(),
            dark,
            state: State::Pending,
        });
        State::Pending
    }
}

pub fn image(ui: &egui::Ui, source: &str) -> Result<Option<Diagram>, String> {
    let renderer = ui.ctx().data_mut(|data| {
        Arc::clone(
            data.get_temp_mut_or_insert_with(egui::Id::unique("mermaid-renderer"), || {
                Arc::new(Renderer::new())
            }),
        )
    });
    let state = renderer.request(ui.ctx(), source, ui.visuals().dark_mode);
    crate::ui_probe::metric(
        ui.ctx(),
        "diagram-render-count",
        renderer.renders.load(Ordering::Relaxed) as f32,
    );
    match state {
        State::Pending => Ok(None),
        State::Failed(error) => Err(error),
        State::Ready {
            uri,
            micros,
            natural,
        } => {
            crate::ui_probe::metric(ui.ctx(), "diagram-render-us", micros as f32);
            Ok(Some(Diagram {
                uri,
                natural,
                source: source.to_owned(),
            }))
        }
    }
}

pub fn show(ui: &mut egui::Ui, source: &str, ordinal: usize) -> egui::Response {
    ui.vertical(|ui| match image(ui, source) {
        Ok(Some(diagram)) => {
            let size = diagram_view::frame_size(&diagram, ui.available_width());
            let (id, rect) = ui.allocate_space(size);
            let response = diagram_view::show(ui, rect, id.with(ordinal), &diagram);
            crate::ui_probe::record(ui.ctx(), "mermaid-diagram", response.rect);
        }
        Ok(None) => {
            ui.weak("Renderizando o diagrama…");
        }
        Err(error) => {
            let response =
                ui.colored_label(ui.visuals().error_fg_color, format!("Mermaid: {error}"));
            crate::ui_probe::record(ui.ctx(), "mermaid-error", response.rect);
            crate::code_ui::reading(ui, source, "mermaid", ordinal);
        }
    })
    .response
}

#[cfg(test)]
mod tests {
    #[test]
    fn nenhum_tipo_traz_fundo_proprio() {
        for source in [
            "flowchart TD\n A[Um] --> B[Dois]",
            "xychart-beta\n title \"Vendas\"\n x-axis [jan, fev]\n y-axis \"Total\" 0 --> 10\n bar [3, 7]",
            "timeline\n title Obra\n 2024 : Projeto\n 2025 : Entrega",
        ] {
            for dark in [false, true] {
                let svg = super::render(source, dark).unwrap();
                let opening = svg.find('>').unwrap() + 1;
                assert!(!svg[opening..].starts_with("<rect "), "{source}");
                assert!(!svg.contains("<rect x=\"0\" y=\"0\" "), "{source}");
            }
        }
    }

    #[test]
    fn native_mermaid_renders_nodes_in_both_themes() {
        for dark in [false, true] {
            let svg = super::render("flowchart LR\n A[Write] --> B[Read]", dark).unwrap();
            assert!(svg.contains("<svg") && svg.contains("Write") && svg.contains("Read"));
            let opening = svg.find('>').unwrap() + 1;
            assert!(!svg[opening..].starts_with("<rect "), "sem fundo próprio");
            let (paths, size) = super::svg_paths(&svg).unwrap();
            assert!(paths.contains("<path") && !paths.contains("<text"));
            assert!(size.x > 100.0 && size.y > 30.0);
        }
        assert!(super::render("not a diagram", false).is_err());
    }
}
