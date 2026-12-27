//! Substituir no cofre inteiro (item 18): a linha "Substituir por" do painel de busca, a prévia
//! (quantas ocorrências em quantas notas, linha a linha, uma caixa por nota), a gravação pelo
//! caminho protegido (abas pela própria aba, o resto pelo compare-and-swap do `Vault::save`) e o
//! aviso "Substituído em N notas · Desfazer".
//!
//! O texto do plano vem de `rustidian::replace` (puro); aqui só ficam a tela e o que mexe nas
//! abas e no cofre.

use super::*;
use rustidian::i18n::substituir as txt;
use rustidian::replace::{self, LinePreview, Matcher, NotePlan, Options, Piece, Plan};

/// Quantas linhas de cada nota a prévia mostra antes do "e mais N linhas".
const LINHAS_POR_NOTA: usize = 5;

/// O estado da tela de substituir: a linha do painel, a prévia aberta e o que dá para desfazer.
#[derive(Default)]
pub(crate) struct Substituir {
    open: bool,
    focus: bool,
    replacement: String,
    options: Options,
    requested: bool,
    /// O aviso do painel (busca que não vira troca, expressão inválida, nada a trocar) e a chave
    /// de quando ele vale: some sozinho se a busca ou o texto novo mudam.
    message: Option<(String, String)>,
    review: Option<Review>,
    undo: Option<Undo>,
}

struct Review {
    query: String,
    replacement: String,
    plan: Plan,
}

/// Uma nota alterada: o texto de antes e o de depois, para o desfazer.
struct Applied {
    path: PathBuf,
    before: String,
    after: String,
}

struct Undo {
    root: PathBuf,
    notes: Vec<Applied>,
}

enum Notice {
    Undo,
    Close,
}

impl Substituir {
    /// A prévia está aberta (ela é modal).
    pub(crate) fn active(&self) -> bool {
        self.review.is_some()
    }

    /// O clique em "Substituir tudo" desde a última vez que se perguntou.
    fn take_request(&mut self) -> bool {
        std::mem::take(&mut self.requested)
    }

    fn key(&self, query: &str) -> String {
        format!("{query}\u{1}{}\u{1}{:?}", self.replacement, self.options)
    }

    /// A linha do painel de busca: o botão "Substituir" abre o campo "Substituir por", as duas
    /// opções e o botão "Substituir tudo".
    pub(crate) fn panel(&mut self, ui: &mut egui::Ui, query: &str) {
        ui.horizontal(|ui| {
            if ui.toggle_value(&mut self.open, txt::ABRIR).changed() && self.open {
                self.focus = true;
            }
        });
        if !self.open {
            return;
        }
        ui.add_space(theme::space::XS);
        let field = ui.add(theme::text_field(
            TextEdit::singleline(&mut self.replacement)
                .hint_text(txt::CAMPO)
                .desired_width(f32::INFINITY),
        ));
        crate::ui_probe::record(ui.ctx(), "replace-input", field.rect);
        if std::mem::take(&mut self.focus) {
            field.request_focus();
        }
        // Uma opção por linha: cabem na largura mínima do painel, sem corte.
        for (value, text) in [
            (&mut self.options.case_sensitive, txt::MAIUSCULAS),
            (&mut self.options.whole_word, txt::PALAVRA_INTEIRA),
        ] {
            ui.horizontal(|ui| check(ui, value, RichText::new(text)));
        }
        let query = query.trim();
        if query.len() >= 2 && query.starts_with('/') && query.ends_with('/') {
            ui.label(RichText::new(txt::DICA_REGEX).size(11.0).weak());
        }
        let button = ui.add_enabled(
            !query.is_empty(),
            egui::Button::new(txt::TUDO)
                .min_size(egui::vec2(ui.available_width(), theme::space::CONTROL)),
        );
        crate::ui_probe::record(ui.ctx(), "replace-all", button.rect);
        if button.clicked() {
            self.requested = true;
        }
        if let Some((key, message)) = &self.message
            && *key == self.key(query)
        {
            ui.label(
                RichText::new(message)
                    .size(12.0)
                    .color(ui.visuals().warn_fg_color),
            );
        }
        ui.add_space(theme::space::S);
    }

    /// A prévia como janela modal. Devolve as notas marcadas quando se confirma.
    fn show_review(&mut self, ctx: &egui::Context) -> Option<Vec<NotePlan>> {
        let review = self.review.as_mut()?;
        let mut apply = false;
        let mut close = false;
        let dark = ctx.global_style().visuals.dark_mode;
        let frame = theme::dialog_frame(ctx);
        let response = egui::Modal::new(egui::Id::unique("replace-review"))
            .frame(frame)
            .show(ctx, |ui| {
                let width = (ctx.content_rect().width() - 48.0).clamp(300.0, 780.0);
                ui.set_width(width - frame.total_margin().sum().x);
                theme::dialog_style(ui);
                close = theme::dialog_header(ui, txt::TITULO, "Fechar").clicked();
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{}  →  {}", review.query, review.replacement))
                            .strong(),
                    )
                    .truncate(),
                );
                let notes = review.plan.selected();
                ui.label(txt::resumo(review.plan.selected_occurrences(), notes));
                let height = ctx.content_rect().height() * 0.5;
                egui::ScrollArea::vertical()
                    .id_salt("replace-review-scroll")
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        // Linhas coladas ao nome da nota: o respiro é entre uma nota e outra.
                        ui.spacing_mut().item_spacing.y = crate::theme::space::XS / 2.0;
                        for note in &mut review.plan.notes {
                            note_block(ui, note, dark);
                        }
                    });
                let (submit, cancel) =
                    theme::dialog_actions_enabled(ui, &txt::confirmar(notes), false, notes > 0);
                crate::ui_probe::record(ctx, "replace-confirm", submit.rect);
                crate::ui_probe::record(ctx, "replace-cancel", cancel.rect);
                close |= cancel.clicked();
                apply = submit.clicked();
            });
        if apply {
            let review = self.review.take()?;
            return Some(
                review
                    .plan
                    .notes
                    .into_iter()
                    .filter(|note| note.included && note.blocked.is_none())
                    .collect(),
            );
        }
        if close || response.should_close() {
            self.review = None;
        }
        None
    }

    /// O aviso de rodapé depois de gravar: "Substituído em N notas · Desfazer".
    fn show_notice(&mut self, ctx: &egui::Context) -> Option<Notice> {
        let undo = self.undo.as_ref()?;
        let count = undo.notes.len();
        let mut notice = None;
        egui::Area::new(egui::Id::unique("replace-undo-notice"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -40.0))
            .show(ctx, |ui| {
                theme::notice_frame(ctx).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(txt::feito(count));
                        ui.label(RichText::new("·").weak());
                        let undo = ui.button(txt::DESFAZER);
                        crate::ui_probe::record(ctx, "replace-undo", undo.rect);
                        if undo.clicked() {
                            notice = Some(Notice::Undo);
                        }
                        let close = icon_button(ui, Icon::Close, txt::FECHAR_AVISO);
                        if close.clicked() {
                            notice = Some(Notice::Close);
                        }
                    });
                });
            });
        notice
    }
}

/// A caixa do tema com o texto ao lado, que também liga e desliga (a caixa do egui some no escuro).
fn check(ui: &mut egui::Ui, value: &mut bool, text: RichText) -> bool {
    let mut changed = theme::checkbox(ui, value).changed();
    let label = ui
        .add(
            egui::Label::new(text)
                .selectable(false)
                .sense(egui::Sense::click()),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if label.clicked() {
        *value = !*value;
        changed = true;
    }
    changed
}

/// Uma nota na prévia: a caixa, quantas ocorrências e as linhas com o antigo riscado e o novo
/// destacado.
fn note_block(ui: &mut egui::Ui, note: &mut NotePlan, dark: bool) {
    let blocked = note.blocked.is_some();
    ui.horizontal(|ui| {
        let mut included = note.included && !blocked;
        let name = rustidian::paths::slashed(&note.path);
        let changed = ui
            .add_enabled_ui(!blocked, |ui| {
                check(ui, &mut included, RichText::new(name).strong())
            })
            .inner;
        if changed {
            note.included = included;
        }
        ui.label(
            RichText::new(rustidian::i18n::contagem(
                note.occurrences,
                "ocorrência",
                "ocorrências",
            ))
            .size(11.0)
            .weak(),
        );
    });
    if let Some(reason) = &note.blocked {
        ui.horizontal(|ui| {
            ui.add_space(crate::theme::space::XL);
            ui.label(
                RichText::new(reason)
                    .size(11.0)
                    .color(ui.visuals().warn_fg_color),
            );
        });
    }
    for line in note.lines.iter().take(LINHAS_POR_NOTA) {
        ui.horizontal(|ui| {
            ui.add_space(crate::theme::space::XL);
            ui.label(
                RichText::new(format!("{:>4}", line.number))
                    .monospace()
                    .size(11.0)
                    .weak(),
            );
            ui.add(
                egui::Label::new(line_job(ui, line, dark))
                    .selectable(false)
                    .truncate(),
            );
        });
    }
    if note.lines.len() > LINHAS_POR_NOTA {
        ui.horizontal(|ui| {
            ui.add_space(crate::theme::space::XL);
            ui.label(
                RichText::new(txt::linhas_a_mais(note.lines.len() - LINHAS_POR_NOTA))
                    .size(11.0)
                    .weak(),
            );
        });
    }
    ui.add_space(theme::space::S);
}

/// A linha da prévia: o que fica no texto normal, o antigo riscado em vermelho e o novo em verde.
fn line_job(ui: &egui::Ui, line: &LinePreview, dark: bool) -> egui::text::LayoutJob {
    let font = egui::FontId::proportional(13.0);
    let base = ui.visuals().text_color();
    let (old_fg, old_bg, new_fg, new_bg) = if dark {
        (
            Color32::from_rgb(240, 150, 140),
            Color32::from_rgb(85, 40, 40),
            Color32::from_rgb(150, 225, 160),
            Color32::from_rgb(35, 78, 48),
        )
    } else {
        (
            Color32::from_rgb(165, 40, 40),
            Color32::from_rgb(253, 224, 224),
            Color32::from_rgb(18, 105, 45),
            Color32::from_rgb(218, 244, 224),
        )
    };
    let mut job = egui::text::LayoutJob::default();
    for piece in &line.pieces {
        match piece {
            Piece::Plain(text) => {
                job.append(text, 0.0, egui::TextFormat::simple(font.clone(), base));
            }
            Piece::Change { old, new } => {
                job.append(
                    old,
                    0.0,
                    egui::TextFormat {
                        font_id: font.clone(),
                        color: old_fg,
                        background: old_bg,
                        strikethrough: Stroke::new(1.0, old_fg),
                        ..Default::default()
                    },
                );
                job.append(
                    new,
                    3.0,
                    egui::TextFormat {
                        font_id: font.clone(),
                        color: new_fg,
                        background: new_bg,
                        ..Default::default()
                    },
                );
            }
        }
    }
    job
}

impl NotesApp {
    /// O que a tela de substituir pede a cada quadro: abrir a prévia quando se clicou em
    /// "Substituir tudo", e o que a prévia confirmou. Devolve se a prévia ocupa a tela.
    pub(crate) fn replace_dialog(&mut self, ctx: &egui::Context) -> bool {
        if self.replace.take_request() {
            self.begin_replace();
        }
        if !self.replace.active() {
            return false;
        }
        if let Some(notes) = self.replace.show_review(ctx) {
            self.apply_replace(ctx, notes);
        }
        if !self.replace.active() {
            self.focus_editor();
        }
        true
    }

    /// O aviso de desfazer, desenhado por cima da tela.
    pub(crate) fn replace_notice(&mut self, ctx: &egui::Context) {
        if self.replace.undo.as_ref().is_some_and(|undo| {
            self.vault
                .as_ref()
                .is_none_or(|vault| vault.root != undo.root)
        }) {
            self.replace.undo = None;
        }
        match self.replace.show_notice(ctx) {
            Some(Notice::Undo) => self.undo_replace(ctx),
            Some(Notice::Close) => self.replace.undo = None,
            None => {}
        }
    }

    /// Monta o plano das notas que a busca mostra e abre a prévia. O texto de uma nota aberta é o
    /// da aba (com o que ainda não foi salvo); o das outras, o do índice do cofre.
    fn begin_replace(&mut self) {
        let query = self.search.clone();
        let key = self.replace.key(query.trim());
        let matcher = match Matcher::from_query(&query, self.replace.options) {
            Ok(matcher) => matcher,
            Err(error) => {
                self.replace.message = Some((key, error));
                return;
            }
        };
        let Some(vault) = &self.vault else {
            return;
        };
        let replacement = self.replace.replacement.clone();
        let mut plan = {
            let notes: Vec<(&Path, &str)> = self
                .search_cache
                .paths
                .iter()
                .filter_map(|path| {
                    let text = self
                        .tabs
                        .iter()
                        .find(|tab| tab.document.path == *path && !tab.document.is_image())
                        .map(|tab| tab.document.text.as_str())
                        .or_else(|| vault.note(path).map(|note| note.text.as_str()))?;
                    Some((path.as_path(), text))
                })
                .collect();
            replace::plan(&matcher, &replacement, notes)
        };
        for note in &mut plan.notes {
            if self
                .card_tabs
                .iter()
                .any(|tab| tab.document.path == note.path)
            {
                note.included = false;
                note.blocked = Some(txt::ABERTA_NO_QUADRO.into());
            }
        }
        if plan.notes.is_empty() {
            self.replace.message = Some((key, txt::SEM_OCORRENCIA.into()));
            return;
        }
        self.replace.message = None;
        self.replace.review = Some(Review {
            query: query.trim().to_owned(),
            replacement,
            plan,
        });
    }

    /// Grava as notas marcadas. Cada uma passa pelo caminho protegido; a que mudou depois da
    /// prévia fica como está e vai para a lista das puladas.
    fn apply_replace(&mut self, ctx: &egui::Context, notes: Vec<NotePlan>) {
        if self.refuse_while_renaming() {
            return;
        }
        let Some(root) = self.vault.as_ref().map(|vault| vault.root.clone()) else {
            return;
        };
        self.settle_saves();
        let mut applied = Vec::new();
        let mut skipped = Vec::new();
        for note in notes {
            match self.rewrite_note(ctx, &note.path, &note.before, &note.after) {
                Ok(()) => applied.push(Applied {
                    path: note.path,
                    before: note.before,
                    after: note.after,
                }),
                Err(reason) => skipped.push((rustidian::paths::slashed(&note.path), reason)),
            }
        }
        if !applied.is_empty() {
            self.after_note_saved();
        }
        self.status = txt::feito(applied.len());
        self.error = (!skipped.is_empty()).then(|| txt::ficaram_de_fora(&skipped, false));
        self.replace.undo = (!applied.is_empty()).then_some(Undo {
            root,
            notes: applied,
        });
    }

    /// "Desfazer" do aviso: devolve o texto de antes em cada nota, pelo mesmo caminho protegido.
    fn undo_replace(&mut self, ctx: &egui::Context) {
        if self.refuse_while_renaming() {
            return;
        }
        let Some(undo) = self.replace.undo.take() else {
            return;
        };
        self.settle_saves();
        let mut done = 0;
        let mut skipped = Vec::new();
        for note in undo.notes {
            // Quem já deu Ctrl+Z na aba deixou a nota como estava: nada a devolver.
            let tabs: Vec<&Tab> = self
                .tabs
                .iter()
                .filter(|tab| tab.document.path == note.path)
                .collect();
            if !tabs.is_empty() && tabs.iter().all(|tab| tab.document.text == note.before) {
                done += 1;
                continue;
            }
            match self.rewrite_note(ctx, &note.path, &note.after, &note.before) {
                Ok(()) => done += 1,
                Err(reason) => skipped.push((rustidian::paths::slashed(&note.path), reason)),
            }
        }
        self.after_note_saved();
        self.status = txt::desfeito(done);
        self.error = (!skipped.is_empty()).then(|| txt::ficaram_de_fora(&skipped, true));
    }

    /// Troca o texto de uma nota de `expected` para `new_text`, sem nunca sobrescrever o que
    /// mudou. Nota aberta numa aba muda PELA aba (entra no Ctrl+Z da nota e não briga com o
    /// salvamento automático): a limpa grava na hora, a suja fica para o salvamento automático.
    /// As outras vão direto ao disco pelo compare-and-swap do salvar.
    fn rewrite_note(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        expected: &str,
        new_text: &str,
    ) -> Result<(), String> {
        if self.card_tabs.iter().any(|tab| tab.document.path == path) {
            return Err(txt::ABERTA_NO_QUADRO.into());
        }
        let indices: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.document.path == path && !tab.document.is_image())
            .map(|(index, _)| index)
            .collect();
        let vault = self.vault.as_mut().ok_or("Nenhum cofre aberto.")?;
        let Some(&first) = indices.first() else {
            return replace::write_if_unchanged(vault, path, expected, new_text);
        };
        if indices
            .iter()
            .any(|&index| self.tabs[index].document.text != expected)
        {
            return Err(txt::MUDOU_NA_ABA.into());
        }
        let was_dirty = self.tabs[first].document.dirty();
        if !was_dirty {
            // A aba limpa vai gravar: o disco tem de ser o que ela guardou.
            let disk = vault.read(path)?;
            if self.tabs[first].document.saved_text() != Some(disk.text.as_str()) {
                return Err(txt::MUDOU_NO_DISCO.into());
            }
        }
        let before = self.tabs[first].document.clone();
        let mut after = before.clone();
        after.text = new_text.to_owned();
        crate::editor_ui::record_document_edit(ctx, &vault.root, &before, &after);
        for &index in &indices {
            self.tabs[index].document.text = new_text.to_owned();
            self.tabs[index].edited();
        }
        if !was_dirty && self.save(first) {
            let saved = self.tabs[first].document.clone();
            for &other in &indices[1..] {
                self.tabs[other].replace(saved.clone());
            }
        }
        Ok(())
    }
}
