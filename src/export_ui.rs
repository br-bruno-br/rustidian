//! Exportar a nota ativa em HTML ou PDF (item 20). O app só manda `Job` e pergunta `poll`: o
//! diálogo de salvar do sistema, a leitura das imagens, a escrita do arquivo e o Edge do PDF rodam
//! em threads, e a janela nunca espera por eles. Nada é gravado no cofre, a menos que o dono escolha
//! uma pasta dele no diálogo.
use eframe::egui;
use rustidian::{export, i18n::t, vault::Vault};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

/// O Edge para de esperar aqui: abrir, desenhar e imprimir uma nota leva segundos.
const EDGE_LIMIT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Html,
    Pdf,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Pdf => "pdf",
        }
    }
}

/// A nota como estava quando o comando rodou: o texto, o nome e onde ficam as imagens dela.
pub struct Job {
    format: Format,
    title: String,
    source: String,
    images: HashMap<String, PathBuf>,
}

impl Job {
    pub fn new(format: Format, vault: Option<&Vault>, note: &Path, source: &str) -> Self {
        let images = vault
            .map(|vault| {
                export::image_targets(source)
                    .into_iter()
                    .filter_map(|target| {
                        let path = vault.resolve_attachment(note, &target)?;
                        Some((target, path))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            format,
            title: rustidian::vault::file_title(note),
            source: source.to_owned(),
            images,
        }
    }

    fn html(&self) -> String {
        export::note_to_html(&self.title, &self.source, &|target| {
            self.images
                .get(target)
                .and_then(|path| export::read_image_file(path))
        })
    }

    /// O nome que o diálogo propõe: o da nota, sem o que o Windows não aceita num arquivo.
    fn file_name(&self) -> String {
        let clean: String = self
            .title
            .chars()
            .map(|c| {
                if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                    || c.is_control()
                {
                    '-'
                } else {
                    c
                }
            })
            .collect();
        let clean = clean.trim().trim_end_matches('.');
        let clean = if clean.is_empty() { "nota" } else { clean };
        format!("{clean}.{}", self.format.extension())
    }
}

pub enum Outcome {
    /// O dono fechou o diálogo de salvar sem escolher.
    Cancelled,
    Done(PathBuf),
    Failed(String),
}

#[derive(Default)]
pub struct ExportUi {
    /// O diálogo de salvar está aberto (numa thread); o trabalho começa quando ele responde.
    choosing: Option<(Receiver<Option<PathBuf>>, Job)>,
    working: Option<Receiver<Result<PathBuf, String>>>,
    /// Para os testes de tela: grava aqui, sem abrir o diálogo do sistema.
    pub forced_output: Option<PathBuf>,
}

impl ExportUi {
    pub fn busy(&self) -> bool {
        self.choosing.is_some() || self.working.is_some()
    }

    pub fn start(&mut self, ctx: &egui::Context, job: Job) -> Result<(), String> {
        if self.busy() {
            return Err("Já há uma exportação em andamento.".into());
        }
        if job.format == Format::Pdf && export::find_edge().is_none() {
            return Err(export::EDGE_MISSING.into());
        }
        if let Some(path) = self.forced_output.clone() {
            self.work(ctx, job, path);
            return Ok(());
        }
        let (sender, receiver) = mpsc::channel();
        let name = job.file_name();
        let format = job.format;
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("export-dialog".into())
            .spawn(move || {
                let _ = sender.send(save_dialog(&name, format));
                ctx.request_repaint();
            })
            .map_err(|error| format!("Não foi possível abrir o diálogo de salvar: {error}"))?;
        self.choosing = Some((receiver, job));
        Ok(())
    }

    fn work(&mut self, ctx: &egui::Context, job: Job, chosen: PathBuf) {
        let path = with_extension(chosen, job.format.extension());
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("export-work".into())
            .spawn({
                let sender = sender.clone();
                let ctx = ctx.clone();
                move || {
                    let _ = sender.send(run(&job, &path).map(|()| path));
                    ctx.request_repaint();
                }
            });
        if let Err(error) = spawned {
            let _ = sender.send(Err(format!("Não foi possível exportar: {error}")));
            ctx.request_repaint();
        }
        self.working = Some(receiver);
    }

    /// Uma vez por quadro: o que terminou desde a última vez, ou `None`.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Outcome> {
        if let Some((receiver, _)) = &self.choosing {
            match receiver.try_recv() {
                Err(TryRecvError::Empty) => return None,
                Ok(None) => {
                    self.choosing = None;
                    return Some(Outcome::Cancelled);
                }
                Ok(Some(path)) => {
                    let (_, job) = self.choosing.take()?;
                    self.work(ctx, job, path);
                }
                Err(TryRecvError::Disconnected) => {
                    self.choosing = None;
                    return Some(Outcome::Failed("O diálogo de salvar falhou.".into()));
                }
            }
        }
        let receiver = self.working.as_ref()?;
        let result = match receiver.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err("A exportação foi interrompida.".into()),
        };
        self.working = None;
        Some(match result {
            Ok(path) => Outcome::Done(path),
            Err(error) => Outcome::Failed(error),
        })
    }
}

fn with_extension(mut path: PathBuf, extension: &str) -> PathBuf {
    if path.extension().is_none() {
        path.set_extension(extension);
    }
    path
}

fn run(job: &Job, output: &Path) -> Result<(), String> {
    let html = job.html();
    match job.format {
        Format::Html => std::fs::write(output, html)
            .map_err(|error| format!("Não foi possível gravar {}: {error}", output.display())),
        Format::Pdf => {
            let edge = export::find_edge().ok_or(export::EDGE_MISSING)?;
            // O HTML provisório fica na pasta temporária do sistema, nunca no cofre.
            let folder = tempfile::Builder::new()
                .prefix("rustidian-export-")
                .tempdir()
                .map_err(|error| format!("Não foi possível criar a pasta provisória: {error}"))?;
            let page = folder.path().join("nota.html");
            std::fs::write(&page, html)
                .map_err(|error| format!("Não foi possível gravar o HTML provisório: {error}"))?;
            export::html_to_pdf(&edge, &page, output, EDGE_LIMIT)
        }
    }
}

/// O diálogo de salvar do sistema; `None` é o dono cancelando.
#[cfg(windows)]
fn save_dialog(name: &str, format: Format) -> Option<PathBuf> {
    let (label, extension) = match format {
        Format::Html => ("Página HTML", "html"),
        Format::Pdf => ("Documento PDF", "pdf"),
    };
    rfd::FileDialog::new()
        .set_title(t(match format {
            Format::Html => "Export note as HTML",
            Format::Pdf => "Export note as PDF",
        }))
        .set_file_name(name)
        .add_filter(label, &[extension])
        .save_file()
}

#[cfg(not(windows))]
fn save_dialog(name: &str, format: Format) -> Option<PathBuf> {
    let output = std::process::Command::new("zenity")
        .args([
            "--file-selection",
            "--save",
            "--confirm-overwrite",
            "--title",
        ])
        .arg(t(match format {
            Format::Html => "Export note as HTML",
            Format::Pdf => "Export note as PDF",
        }))
        .arg("--filename")
        .arg(name)
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let line = text.trim_end_matches(['\r', '\n']);
    (output.status.success() && !line.is_empty()).then(|| PathBuf::from(line))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(title: &str, format: Format) -> Job {
        Job {
            format,
            title: title.into(),
            source: String::new(),
            images: HashMap::new(),
        }
    }

    #[test]
    fn o_nome_proposto_e_o_da_nota_sem_o_que_o_windows_recusa() {
        assert_eq!(job("Plano", Format::Html).file_name(), "Plano.html");
        assert_eq!(job("A/B: C?", Format::Pdf).file_name(), "A-B- C-.pdf");
        assert_eq!(job("  ", Format::Pdf).file_name(), "nota.pdf");
    }

    #[test]
    fn a_extensao_so_entra_se_faltar() {
        assert_eq!(
            with_extension(PathBuf::from("a/b"), "pdf"),
            PathBuf::from("a/b.pdf")
        );
        assert_eq!(
            with_extension(PathBuf::from("a/b.htm"), "html"),
            PathBuf::from("a/b.htm")
        );
    }
}
