//! Bloco `dataview` na Leitura: no lugar do código, a tabela da consulta; o que não é suportado
//! mostra o motivo e o bloco como código. Como o bloco `query`, o resultado fica em cache na
//! memória do egui e só é refeito quando a revisão do cofre, o texto ou o dia mudam.

use crate::theme::space;
use eframe::egui;
use rustidian::dataview::{Cell, Table, parse, run};
use rustidian::i18n::{busca_na_nota, t};
use std::{path::Path, sync::Arc};

#[derive(Clone)]
struct Cached {
    revision: u64,
    today: chrono::NaiveDate,
    source: String,
    outcome: Arc<Result<Table, String>>,
}

/// Se o bloco é do Dataview (vazio continua bloco de código comum).
pub fn handles(language: &str, body: &str) -> bool {
    let language = language.trim();
    (language.eq_ignore_ascii_case("dataview") || language.eq_ignore_ascii_case("dataviewjs"))
        && !body.trim().is_empty()
}

/// Desenha o bloco; devolve a resposta do painel e o destino do link clicado.
pub fn show(
    ui: &mut egui::Ui,
    vault: &rustidian::vault::Vault,
    from: &Path,
    language: &str,
    source: &str,
    ordinal: usize,
) -> (egui::Response, Option<String>) {
    let outcome = outcome(ui.ctx(), vault, from, language, source, ordinal);
    let mut clicked = None;
    let response = match &*outcome {
        Err(reason) => {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(format!("{}: {reason}", t("Dataview unsupported")))
                        .small()
                        .color(ui.visuals().error_fg_color),
                );
                crate::code_ui::reading(ui, source, language, ordinal);
            })
            .response
        }
        Ok(table) => {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::XS;
                if table.total == 0 {
                    ui.weak(t("Dataview no results"));
                } else {
                    grid(ui, from, table, ordinal, &mut clicked);
                }
                if table.total > table.rows.len() {
                    ui.weak(busca_na_nota::mais(table.total - table.rows.len()));
                }
            })
            .response
        }
    };
    crate::ui_probe::record(
        ui.ctx(),
        format!("reading-dataview:{ordinal}"),
        response.rect,
    );
    (response, clicked)
}

fn grid(
    ui: &mut egui::Ui,
    from: &Path,
    table: &Table,
    ordinal: usize,
    clicked: &mut Option<String>,
) {
    let columns = table.headers.len() + usize::from(table.with_id);
    egui::ScrollArea::horizontal()
        .id_salt(("reading-dataview", ordinal))
        .auto_shrink([true, true])
        .show(ui, |ui| {
            egui::Grid::new(("reading-dataview-grid", from, ordinal))
                .num_columns(columns)
                .striped(true)
                .spacing([space::L, space::S])
                .show(ui, |ui| {
                    if table.with_id {
                        ui.strong(format!("{} ({})", t("Dataview file column"), table.total));
                    }
                    for header in &table.headers {
                        ui.strong(header);
                    }
                    ui.end_row();
                    for row in &table.rows {
                        for value in row {
                            cell(ui, value, clicked);
                        }
                        ui.end_row();
                    }
                });
        });
}

fn cell(ui: &mut egui::Ui, value: &Cell, clicked: &mut Option<String>) {
    match value {
        Cell::Empty => {
            ui.weak("-");
        }
        Cell::Text(text) => {
            ui.label(text);
        }
        Cell::Link { target, label } => {
            let link = ui.add(egui::Link::new(egui::RichText::new(label).underline()));
            if crate::theme::link_clicked(&link) {
                *clicked = Some(target.clone());
            }
        }
        Cell::List(items) => {
            ui.vertical(|ui| {
                for item in items {
                    cell(ui, item, clicked);
                }
            });
        }
    }
}

fn outcome(
    ctx: &egui::Context,
    vault: &rustidian::vault::Vault,
    from: &Path,
    language: &str,
    source: &str,
    ordinal: usize,
) -> Arc<Result<Table, String>> {
    if language.trim().eq_ignore_ascii_case("dataviewjs") {
        return Arc::new(Err("dataviewjs (JavaScript)".to_owned()));
    }
    let id = egui::Id::unique(("reading-dataview", from, ordinal));
    let revision = vault.revision();
    let today = chrono::Local::now().date_naive();
    if let Some(cached) = ctx.data(|data| data.get_temp::<Cached>(id))
        && cached.revision == revision
        && cached.today == today
        && cached.source == source
    {
        return cached.outcome;
    }
    let outcome = Arc::new(parse(source).map(|query| run(&query, vault, from, today)));
    ctx.data_mut(|data| {
        data.insert_temp(
            id,
            Cached {
                revision,
                today,
                source: source.to_owned(),
                outcome: outcome.clone(),
            },
        );
    });
    outcome
}
