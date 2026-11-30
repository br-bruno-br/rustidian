//! A vista "Tarefas com data" (item 17): as tarefas abertas que têm data, em Atrasadas, Hoje e
//! Próximos 7 dias. Abre pelo comando da paleta, numa janela modal como a dos espaços de trabalho.
//! O índice (`rustidian::tasks::Index`) só é refeito na abertura do cofre, quando o watcher avisa
//! de notas mudadas e quando a vista abre; nunca a cada quadro. O aviso do Windows também mora
//! aqui: quando avisar e o que dizer; o gesto de avisar fica em `notify_windows`.
use crate::{theme, ui_probe};
use chrono::NaiveDate;
use eframe::egui::{self, Align, Layout, RichText, ScrollArea};
use rustidian::{
    i18n::t,
    tasks::{self, DatedTask, Index},
    vault::Vault,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct State {
    pub open: bool,
    index: Index,
    /// O índice já foi montado com o cofre atual.
    scanned: bool,
    /// Notas que o watcher disse que mudaram e ainda não foram relidas.
    changed: HashSet<PathBuf>,
    /// O dia do último aviso do Windows: um por dia.
    last_notice: Option<NaiveDate>,
    /// "Hoje" fixo, para os testes de tela; no uso normal vem do relógio.
    pub today_override: Option<NaiveDate>,
    /// O que o aviso diria, em ordem; o aviso real só sai em `cfg(not(test))`.
    pub notices: Vec<String>,
}

/// O que o usuário pediu na vista.
pub enum Action {
    /// Marcar a tarefa (nota, ordinal do marcador na nota, texto que a vista mostrava).
    Toggle(PathBuf, usize, String),
    /// Abrir a nota na linha da tarefa (nota, linha a partir de 1).
    Open(PathBuf, usize),
}

impl State {
    pub fn today(&self) -> NaiveDate {
        self.today_override
            .unwrap_or_else(|| chrono::Local::now().date_naive())
    }

    /// O cofre foi trocado ou reindexado inteiro: tudo precisa ser relido.
    pub fn invalidate(&mut self) {
        self.scanned = false;
    }

    /// O watcher disse que estas notas mudaram.
    pub fn note_changed(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        self.changed.extend(paths);
    }

    /// Abre a vista; relê o cofre, para ela incluir o que se escreveu e salvou agora há pouco.
    pub fn open_panel(&mut self) {
        self.open = true;
        self.scanned = false;
    }

    /// Faz a leitura que estiver pendente (tudo, ou só as notas mudadas). Sem pendência não faz
    /// nada, então pode ser chamada a cada quadro.
    pub fn refresh(&mut self, vault: &Vault) {
        if !self.scanned {
            self.index.rebuild(
                vault
                    .notes
                    .iter()
                    .filter(|note| rustidian::vault::is_markdown(&note.path))
                    .map(|note| (note.path.as_path(), note.text.as_str())),
            );
            self.scanned = true;
            self.changed.clear();
        } else if !self.changed.is_empty() {
            for path in std::mem::take(&mut self.changed) {
                match vault.note(&path) {
                    Some(note) if rustidian::vault::is_markdown(&path) => {
                        self.index.update(&path, &note.text);
                    }
                    _ => self.index.remove(&path),
                }
            }
        }
    }

    /// Depois de marcar uma tarefa: o texto novo da nota, sem esperar a releitura do cofre.
    pub fn text_changed(&mut self, path: &Path, text: &str) {
        self.index.update(path, text);
    }

    /// O aviso do dia, se for a hora: no máximo um por dia, e só quando há tarefa de hoje ou
    /// atrasada. Quem chama decide se o aviso está ligado.
    pub fn due_notice(&mut self) -> Option<String> {
        let today = self.today();
        if self.last_notice == Some(today) || !self.scanned {
            return None;
        }
        self.last_notice = Some(today);
        let (due_today, overdue) = self.index.counts(today);
        tasks::summary(due_today, overdue)
    }

    /// Os grupos de agora, para os testes de tela.
    #[cfg(test)]
    pub fn groups(&self) -> tasks::Groups<'_> {
        tasks::group(self.index.all(), self.today())
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<Action> {
        let today = self.today();
        let groups = tasks::group(self.index.all(), today);
        let mut action = None;
        let mut close = false;
        let id = egui::Id::unique("tasks-modal");
        let response = egui::Modal::new(id)
            .frame(theme::dialog_frame(ctx))
            .show(ctx, |ui| {
                theme::dialog_style(ui);
                ui.set_width((ctx.content_rect().width() - 48.0).clamp(300.0, 760.0));
                let button = theme::dialog_header(ui, t("Tasks with dates"), "Fechar");
                ui_probe::record(ctx, "tasks-close", button.rect);
                close = button.clicked();
                ui.add_space(theme::space::S);
                if groups.overdue.is_empty() && groups.today.is_empty() && groups.week.is_empty() {
                    ui.label(
                        RichText::new(t("No open task with a date until the next 7 days.")).weak(),
                    );
                    return;
                }
                let max_height = (ctx.content_rect().height() - 220.0).clamp(120.0, 520.0);
                ScrollArea::vertical()
                    .id_salt("tasks-rows")
                    .max_height(max_height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (title, list, overdue) in [
                            (t("Overdue"), &groups.overdue, true),
                            (t("Today"), &groups.today, false),
                            (t("Next 7 days"), &groups.week, false),
                        ] {
                            if list.is_empty() {
                                continue;
                            }
                            let color = if overdue {
                                ui.visuals().error_fg_color
                            } else {
                                ui.visuals().text_color()
                            };
                            ui.add_space(theme::space::S);
                            ui.label(
                                RichText::new(format!("{title} ({})", list.len()))
                                    .strong()
                                    .color(color),
                            );
                            ui.separator();
                            for task in list {
                                if let Some(chosen) = row(ui, task, today) {
                                    action = Some(chosen);
                                }
                            }
                        }
                    });
            });
        ui_probe::record(ctx, "tasks-modal", response.response.rect);
        if close || response.should_close() {
            self.open = false;
        }
        if action.is_some() {
            // Abrir a nota fecha a vista; marcar uma tarefa deixa aberta, para marcar as outras.
            if matches!(action, Some(Action::Open(..))) {
                self.open = false;
            }
        }
        action
    }
}

/// O texto da data na linha: dia/mês, e o ano quando não é o de hoje.
fn date_label(date: NaiveDate, today: NaiveDate) -> String {
    use chrono::Datelike;
    if date.year() == today.year() {
        date.format("%d/%m").to_string()
    } else {
        date.format("%d/%m/%Y").to_string()
    }
}

/// Uma tarefa: a caixa, o texto (clica e abre a nota na linha), a data e o nome da nota.
fn row(ui: &mut egui::Ui, task: &DatedTask, today: NaiveDate) -> Option<Action> {
    const DATE_WIDTH: f32 = 64.0;
    const NOTE_WIDTH: f32 = 150.0;
    let mut action = None;
    let spacing = ui.spacing().item_spacing.x;
    ui.horizontal_top(|ui| {
        let mut checked = false;
        let checkbox = theme::checkbox(ui, &mut checked);
        let label = format!("{}: {}", t("Mark as done"), task.text);
        checkbox.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, true, checked, label.clone())
        });
        ui_probe::record(
            ui.ctx(),
            format!("tasks-check:{}:{}", task.path.display(), task.ordinal),
            checkbox.rect,
        );
        if checkbox.clicked() {
            action = Some(Action::Toggle(
                task.path.clone(),
                task.ordinal,
                task.text.clone(),
            ));
        }
        let text_width =
            (ui.available_width() - DATE_WIDTH - NOTE_WIDTH - spacing * 2.0).max(120.0);
        ui.allocate_ui_with_layout(
            egui::vec2(text_width, 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(text_width);
                let text = ui
                    .add(
                        egui::Label::new(RichText::new(&task.text))
                            .wrap()
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                ui_probe::record(
                    ui.ctx(),
                    format!("tasks-text:{}:{}", task.path.display(), task.ordinal),
                    text.rect,
                );
                if text.clicked() {
                    action = Some(Action::Open(task.path.clone(), task.line));
                }
            },
        );
        if let Some(date) = task.date() {
            ui.add_sized(
                [DATE_WIDTH, 0.0],
                egui::Label::new(RichText::new(date_label(date, today)).weak()),
            );
        }
        let name = rustidian::vault::file_title(&task.path);
        ui.add_sized(
            [NOTE_WIDTH, 0.0],
            egui::Label::new(RichText::new(name).weak()).truncate(),
        )
        .on_hover_text(rustidian::paths::display_path(&task.path));
    });
    action
}

/// Manda o aviso de verdade para o Windows. Nos testes (e fora do Windows) não faz nada: o que se
/// diria fica em `State::notices`.
pub fn send_notice(text: &str) {
    #[cfg(all(windows, not(test)))]
    rustidian::notify_windows::show("Rustidian", text);
    #[cfg(not(all(windows, not(test))))]
    let _ = text;
}
