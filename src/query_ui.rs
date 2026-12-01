//! Bloco `query` na Leitura: no lugar do código, a lista clicável das notas do cofre que batem com
//! a busca escrita dentro dele. O resultado fica em cache na memória do egui e só é refeito
//! quando a revisão do cofre muda (a busca roda a cada quadro, então não pode varrer o cofre toda
//! vez).

use crate::theme::space;
use eframe::egui;
use rustidian::i18n::busca_na_nota as texto;
use rustidian::query::{ReadingList, reading_list};
use std::sync::Arc;

#[derive(Clone)]
struct Cached {
    revision: u64,
    search: String,
    outcome: Arc<Result<ReadingList, String>>,
}

/// Desenha a lista; devolve a resposta do painel e o destino do link clicado (o mesmo texto que
/// um `[[wikilink]]` entrega, para o `app.rs` abrir a nota pela rota de sempre).
pub fn show(
    ui: &mut egui::Ui,
    vault: &rustidian::vault::Vault,
    from: &std::path::Path,
    search: &str,
    ordinal: usize,
) -> (egui::Response, Option<String>) {
    let outcome = outcome(ui.ctx(), vault, from, search, ordinal);
    let mut clicked = None;
    let frame = egui::Frame::NONE
        .fill(ui.visuals().code_bg_color)
        .corner_radius(7)
        .inner_margin(space::margin(space::L, space::M))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = space::XS;
            match &*outcome {
                Err(error) => {
                    ui.label(
                        egui::RichText::new(format!("{}: {error}", texto::INVALIDA))
                            .small()
                            .color(ui.visuals().error_fg_color),
                    );
                }
                Ok(list) if list.total == 0 => {
                    ui.label(egui::RichText::new(texto::NENHUMA).small().weak());
                }
                Ok(list) => {
                    ui.label(
                        egui::RichText::new(texto::encontradas(list.total))
                            .small()
                            .weak(),
                    );
                    for hit in &list.hits {
                        ui.horizontal(|ui| {
                            let link = ui
                                .add(egui::Link::new(egui::RichText::new(&hit.title).underline()));
                            if link.on_hover_text(&hit.path).clicked() {
                                clicked = Some(hit.target.clone());
                            }
                            if !hit.folder.is_empty() {
                                ui.weak(&hit.folder);
                            }
                        });
                    }
                    if list.total > list.hits.len() {
                        ui.weak(texto::mais(list.total - list.hits.len()));
                    }
                }
            }
        });
    crate::ui_probe::record(
        ui.ctx(),
        format!("reading-query:{ordinal}"),
        frame.response.rect,
    );
    (frame.response, clicked)
}

fn outcome(
    ctx: &egui::Context,
    vault: &rustidian::vault::Vault,
    from: &std::path::Path,
    search: &str,
    ordinal: usize,
) -> Arc<Result<ReadingList, String>> {
    // A posição do bloco (nota e ordem) e o texto da busca; o valor guarda a revisão do cofre.
    let id = egui::Id::unique(("reading-query", from, ordinal));
    let revision = vault.revision();
    if let Some(cached) = ctx.data(|data| data.get_temp::<Cached>(id))
        && cached.revision == revision
        && cached.search == search
    {
        return cached.outcome;
    }
    let outcome = Arc::new(reading_list(vault, search, from));
    ctx.data_mut(|data| {
        data.insert_temp(
            id,
            Cached {
                revision,
                search: search.to_owned(),
                outcome: outcome.clone(),
            },
        );
    });
    outcome
}
