//! O modo ao vivo desenha as colunas e os cartões de link sobre as linhas deles, como faz com as
//! tabelas: fora do cursor o bloco aparece pronto; com o cursor nele, aparece o Markdown. Os
//! comentários `%%…%%` ficam à vista, apagados.
use eframe::egui;
use egui_commonmark::CommonMarkCache;
use rustidian::{blocks, editor::Markdown};
use std::{ops::Range, path::Path, sync::Arc};

/// Um bloco que pode ser desenhado.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveBlock {
    pub bytes: Range<usize>,
    pub characters: Range<usize>,
    /// Vazio: um bloco de colunas. Repartido: o bloco é copiado a cada quadro.
    pub cards: Arc<Vec<blocks::LinkCard>>,
    /// O texto do bloco, resumido uma vez por versão da nota: chave da altura medida.
    source: egui::Id,
    /// A altura suposta enquanto não foi desenhado.
    estimate: f32,
    /// A altura medida da última vez que foi desenhado, e a largura para a qual vale.
    pub height: f32,
    pub width: f32,
}

/// O que há destes blocos na nota; refeito quando o texto muda.
#[derive(Clone, Default)]
pub struct Marks {
    pub blocks: Vec<LiveBlock>,
    /// Os `%%…%%`, em caracteres.
    pub comments: Vec<Range<usize>>,
}

impl Marks {
    pub fn new(path: &Path, text: &str, parsed: &Markdown) -> Self {
        let columns = blocks::column_blocks(text, &parsed.callouts);
        let links = blocks::link_paragraphs(text);
        let comments = blocks::comment_ranges(text);
        if columns.is_empty() && links.is_empty() && comments.is_empty()
            // Um desenho do Excalidraw usa `%%` na estrutura dele: nada muda nele.
            || rustidian::excalidraw::e_desenho(path, text)
        {
            return Self::default();
        }
        // Contados a partir do anterior: do começo a cada vez, muitos blocos custariam caro.
        let (mut byte, mut count) = (0, 0);
        let mut character = |at: usize| {
            if at >= byte {
                count += text[byte..at].chars().count();
            } else {
                count -= text[at..byte].chars().count();
            }
            byte = at;
            count
        };
        let mut characters = |range: &Range<usize>| character(range.start)..character(range.end);
        let mut found: Vec<LiveBlock> = columns
            .into_iter()
            .filter_map(|index| {
                let callout = &parsed.callouts[index];
                // Recolhido, fica o callout como é.
                if callout.folded == Some(true) {
                    return None;
                }
                let start = callout.range.start;
                let end = start + text[callout.range.clone()].trim_end().len();
                Some((start..end, Vec::new()))
            })
            .chain(links)
            .map(|(bytes, cards)| {
                let source = &text[bytes.clone()];
                let estimate = if cards.is_empty() {
                    source.lines().count() as f32 * 24.0 + 24.0
                } else {
                    cards.len() as f32 * 72.0
                };
                LiveBlock {
                    characters: characters(&bytes),
                    source: egui::Id::unique(source),
                    estimate,
                    bytes,
                    cards: Arc::new(cards),
                    height: 0.0,
                    width: 0.0,
                }
            })
            .collect();
        found.sort_by_key(|block| block.bytes.start);
        Self {
            blocks: found,
            comments: comments.iter().map(characters).collect(),
        }
    }

    /// Os blocos a desenhar neste quadro: os que o cursor (`active_line`) e a busca não tocam,
    /// com a altura de cada um para a largura `width`.
    pub fn drawn(
        &self,
        ctx: &egui::Context,
        width: f32,
        active_line: Option<&Range<usize>>,
        matched: Option<&Range<usize>>,
        previous: &[LiveBlock],
    ) -> Vec<LiveBlock> {
        // Com o botão apertado nada troca entre desenhado e Markdown: o texto andaria debaixo
        // de uma seleção que está sendo arrastada.
        let held = ctx.input(|input| input.pointer.primary_down());
        self.blocks
            .iter()
            .filter(|block| {
                let touched = active_line.is_some_and(|line| {
                    line.start <= block.bytes.end && line.end >= block.bytes.start
                }) || matched.is_some_and(|found| {
                    found.start < block.bytes.end && found.end > block.bytes.start
                });
                if held {
                    previous
                        .binary_search_by_key(&block.bytes.start, |shown| shown.bytes.start)
                        .is_ok_and(|at| previous[at].bytes == block.bytes)
                } else {
                    !touched
                }
            })
            .map(|block| LiveBlock {
                height: ctx
                    .data(|data| data.get_temp::<f32>(height_id(block.source, width)))
                    .unwrap_or(block.estimate),
                width,
                ..block.clone()
            })
            .collect()
    }
}

fn height_id(source: egui::Id, width: f32) -> egui::Id {
    egui::Id::unique(("live-block", source, width.round() as i32))
}

/// Pinta os `%%…%%` (em caracteres, em ordem) com `color`, partindo as seções do texto.
pub fn fade(job: &mut egui::text::LayoutJob, comments: &[Range<usize>], color: egui::Color32) {
    if comments.is_empty() {
        return;
    }
    let mut sections = Vec::with_capacity(job.sections.len() + 2 * comments.len());
    let mut character = 0;
    let mut next = 0;
    for section in std::mem::take(&mut job.sections) {
        let (from, to) = (section.byte_range.start.0, section.byte_range.end.0);
        let Some(text) = job.text.get(from..to) else {
            sections.push(section);
            continue;
        };
        let mut piece = from;
        let mut faded = false;
        let mut cuts = Vec::new();
        for (offset, _) in text.char_indices() {
            while comments
                .get(next)
                .is_some_and(|range| range.end <= character)
            {
                next += 1;
            }
            let inside = comments
                .get(next)
                .is_some_and(|range| range.contains(&character));
            if offset == 0 {
                faded = inside;
            } else if inside != faded {
                cuts.push((piece..from + offset, faded));
                piece = from + offset;
                faded = inside;
            }
            character += 1;
        }
        cuts.push((piece..to, faded));
        for (index, (range, faded)) in cuts.into_iter().enumerate() {
            let mut part = section.clone();
            part.byte_range = range.start.into()..range.end.into();
            if index > 0 {
                part.leading_space = 0.0;
            }
            if faded && part.format.color != egui::Color32::TRANSPARENT {
                part.format.color = color;
            }
            sections.push(part);
        }
    }
    job.sections = sections;
}

/// O que se fez num bloco desenhado.
#[derive(Default)]
pub struct Outcome {
    pub follow: Option<String>,
    /// A tarefa clicada, contada na nota inteira.
    pub task: Option<usize>,
    /// Um clique sem ação própria: o caractere onde pôr o cursor.
    pub place: Option<usize>,
    /// Onde os blocos estão na tela.
    pub rects: Vec<egui::Rect>,
}

/// Onde e com o que desenhar.
pub struct Area<'a> {
    pub id: egui::Id,
    pub text: &'a str,
    pub path: &'a Path,
    pub vault: Option<&'a rustidian::vault::Vault>,
    /// A margem esquerda do texto e o que está à vista.
    pub left: f32,
    pub clip: egui::Rect,
}

/// Desenha os blocos; `top` diz onde começa a linha do caractere dado.
pub fn paint(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    drawn: &[LiveBlock],
    area: &Area<'_>,
    top: impl Fn(usize) -> f32,
) -> Outcome {
    let mut outcome = Outcome::default();
    for (ordinal, block) in drawn.iter().enumerate() {
        let width = block.width;
        let rect = egui::Rect::from_min_size(
            egui::pos2(area.left, top(block.characters.start)),
            egui::vec2(width, block.height),
        );
        outcome.rects.push(rect);
        let Some(source) = area.text.get(block.bytes.clone()) else {
            continue;
        };
        if !rect.intersects(area.clip) {
            continue;
        }
        crate::ui_probe::record(ui.ctx(), format!("live-block:{ordinal}"), rect);
        // O bloco é dono do ponteiro: sem isto o texto por baixo leva o cursor para dentro dele
        // ao apertar o botão, e o que se ia clicar some antes de o botão soltar. Vem antes dos
        // controles do bloco, que ficam por cima.
        ui.interact(
            rect.intersect(area.clip),
            area.id.with(("live-block-area", block.characters.start)),
            egui::Sense::click_and_drag(),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt((area.id, "live-block", block.characters.start))
                .max_rect(egui::Rect::from_min_size(
                    rect.min,
                    egui::vec2(width, 100_000.0),
                ))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.set_clip_rect(area.clip);
        let mut acted = false;
        if block.cards.is_empty() {
            let fragment = crate::preview::show_fragment(
                &mut child,
                cache,
                source,
                area.path,
                area.id.with(("live-columns", block.characters.start)),
                area.vault,
            );
            acted = fragment.consumed || fragment.follow.is_some() || fragment.task.is_some();
            if let Some(shown) = fragment.task {
                // As tarefas antes do bloco, na nota inteira.
                let before = blocks::task_markers(area.text)
                    .iter()
                    .take_while(|at| **at < block.bytes.start)
                    .count();
                outcome.task = Some(before + shown);
            }
            if fragment.follow.is_some() {
                outcome.follow = fragment.follow;
            }
        } else {
            child.spacing_mut().item_spacing.y = 0.0;
            for (index, card) in block.cards.iter().enumerate() {
                if index > 0 {
                    child.add_space(crate::theme::space::S);
                }
                let (_, open) = child
                    .push_id(index, |ui| crate::video_card::link_card(ui, card))
                    .inner;
                if open {
                    acted = true;
                    outcome.follow = Some(card.url.clone());
                }
            }
        }
        let height = child.min_rect().height() + 4.0;
        if (height - block.height).abs() > 0.5 {
            ui.ctx()
                .data_mut(|data| data.insert_temp(height_id(block.source, block.width), height));
            ui.ctx().request_repaint();
        }
        let clicked = ui
            .input(|input| {
                input
                    .pointer
                    .primary_clicked()
                    .then(|| input.pointer.interact_pos())
                    .flatten()
            })
            .filter(|pos| rect.contains(*pos) && area.clip.contains(*pos))
            .filter(|pos| ui.ctx().layer_id_at(*pos) == Some(ui.layer_id()));
        if !acted && clicked.is_some() {
            outcome.place = Some(block.characters.start);
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O que se copia a cada quadro (o bloco, também o que está fora da tela) não copia os cartões.
    #[test]
    fn os_blocos_de_cada_quadro_repartem_os_cartoes() {
        let text = "https://a.com\n\nfim\n";
        let marks = Marks::new(Path::new("n.md"), text, &Markdown::parse(text));
        let drawn = marks.drawn(&egui::Context::default(), 400.0, None, None, &[]);
        assert!(Arc::ptr_eq(&marks.blocks[0].cards, &drawn[0].cards));
    }
}
