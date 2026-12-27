//! Captura rápida (item 22): o que o app faz com a janelinha (grava o texto na nota de destino)
//! e a opção nas Configurações. A janela e o atalho estão em `quick_capture_ui` e
//! `quick_capture_win`.
use super::*;
use crate::quick_capture_ui::Outcome;
use rustidian::{
    i18n::t,
    quick_capture::{self, Destination, Shortcut, Target},
};

impl NotesApp {
    /// Cada quadro: o atalho, o aviso do canal e a janelinha.
    pub(super) fn capture_frame(&mut self, ctx: &egui::Context) {
        let preferences = &self.editor_preferences;
        if let Some(warning) = self.capture.sync(
            ctx,
            preferences.quick_capture,
            &preferences.quick_capture_shortcut,
        ) {
            self.error = Some(warning);
        }
        if !self.capture.is_open() {
            return;
        }
        let destination = self.capture_destination();
        let label = match destination {
            Target::Daily => t("Today's daily note").to_owned(),
            Target::Inbox { fallback: false } => quick_capture::INBOX.to_owned(),
            Target::Inbox { fallback: true } => {
                t("Inbox.md (daily notes are not set up)").to_owned()
            }
        };
        match self.capture.show(ctx, &label) {
            // Durante um renomear nada é gravado: a janela fica aberta com o texto.
            Some(Outcome::Save(text)) if self.refuse_while_renaming() => self.capture.keep(text),
            Some(Outcome::Save(text)) => {
                self.capture.close();
                self.save_capture(ctx, &text);
            }
            Some(Outcome::Cancel) => self.capture.close(),
            None => {}
        }
    }

    fn capture_destination(&self) -> Target {
        let configured = self
            .vault
            .as_ref()
            .is_some_and(|vault| rustidian::note_aids::daily_settings_saved(&vault.root));
        quick_capture::choose_target(
            self.editor_preferences.quick_capture_destination,
            configured,
        )
    }

    fn save_capture(&mut self, ctx: &egui::Context, text: &str) {
        let now = chrono::Local::now().fixed_offset();
        let Some(entry) = quick_capture::entry(&now.format("%H:%M").to_string(), text) else {
            return;
        };
        match self.write_capture(ctx, &entry, now) {
            Ok(notice) => self.status = notice,
            Err(error) => self.error = Some(error),
        }
    }

    /// Acrescenta `entry` ao destino e diz onde foi parar. Com a nota aberta numa aba, a edição
    /// vai pela aba (entra no desfazer); senão grava pelo caminho protegido do cofre.
    fn write_capture(
        &mut self,
        ctx: &egui::Context,
        entry: &str,
        now: chrono::DateTime<chrono::FixedOffset>,
    ) -> Result<String, String> {
        if self.renaming() {
            return Err(t("Wait: links are still being updated.").to_owned());
        }
        let target = self.capture_destination();
        let vault = self
            .vault
            .as_mut()
            .ok_or_else(|| t("Open a vault to use quick capture").to_owned())?;
        let path = match target {
            Target::Daily => {
                crate::calendar_ui::criar_pasta_das_diarias(&self.note_aids, vault)?;
                self.note_aids.create_daily(vault, now)?
            }
            Target::Inbox { .. } => PathBuf::from(quick_capture::INBOX),
        };
        let indices: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.document.path == path)
            .map(|(index, _)| index)
            .collect();
        if let Some(&first) = indices.first() {
            let root = vault.root.clone();
            let before = self.tabs[first].document.clone();
            let mut after = before.clone();
            after.text = quick_capture::append(&before.text, entry);
            crate::editor_ui::record_document_edit(ctx, &root, &before, &after);
            for &index in &indices {
                self.tabs[index].document.text.clone_from(&after.text);
                self.tabs[index].edited();
            }
            if self.save(first) {
                let saved = self.tabs[first].document.clone();
                for &other in &indices[1..] {
                    self.tabs[other].replace(saved.clone());
                }
            }
            self.focus_editor();
        } else {
            let mut document = if vault.root.join(&path).is_file() {
                vault.open_document(&path)?
            } else {
                rustidian::vault::Document::new(path.clone())
            };
            document.text = quick_capture::append(&document.text, entry);
            vault.save(&mut document)?;
        }
        self.refresh_file_views();
        let name = path
            .file_stem()
            .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
        Ok(match target {
            Target::Inbox { fallback: true } => {
                t("Noted in {}. Daily notes are not set up in this vault.")
            }
            _ => t("Noted in {}"),
        }
        .replace("{}", &name))
    }

    /// As opções da captura rápida na página Editor das Configurações.
    pub(super) fn quick_capture_settings(&mut self, ui: &mut egui::Ui) -> bool {
        use settings_ui::{group, row, toggle};
        let mut changed = false;
        ui.add_space(crate::theme::space::XL);
        ui.strong(t("Quick capture"));
        ui.add_space(crate::theme::space::S);
        let preferences = &mut self.editor_preferences;
        let capture = &mut self.capture;
        group(ui, |ui| {
            changed |= toggle(
                ui,
                t("Quick capture"),
                t(
                    "A global shortcut opens a small window to jot a note, even when Rustidian is minimized. Off by default.",
                ),
                "settings-quick-capture",
                &mut preferences.quick_capture,
            );
            ui.separator();
            let draft = capture
                .draft
                .get_or_insert_with(|| preferences.quick_capture_shortcut.clone());
            let mut done = false;
            row(
                ui,
                t("Quick capture shortcut"),
                t(
                    "Written like Ctrl+Alt+Shift+Espaço. Needs Ctrl, Alt or Win. Applied when you leave the field.",
                ),
                |ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(draft)
                            .id_salt("settings-quick-capture-shortcut")
                            .desired_width(200.0),
                    );
                    crate::ui_probe::record(
                        ui.ctx(),
                        "settings-quick-capture-shortcut",
                        response.rect,
                    );
                    done = response.lost_focus();
                    false
                },
            );
            match Shortcut::parse(draft) {
                Ok(shortcut) => {
                    if done {
                        preferences.quick_capture_shortcut = shortcut.text();
                        capture.draft = None;
                        changed = true;
                    }
                }
                Err(error) => {
                    ui.label(
                        RichText::new(t(error.message()))
                            .size(13.0)
                            .color(ui.visuals().error_fg_color),
                    );
                }
            }
            if let Some(warning) = &capture.warning {
                ui.label(
                    RichText::new(warning)
                        .size(13.0)
                        .color(ui.visuals().warn_fg_color),
                );
            }
            ui.separator();
            changed |= row(
                ui,
                t("Quick capture destination"),
                t("Where the captured text is added, as a list item with the time."),
                |ui| {
                    let before = preferences.quick_capture_destination;
                    let label = |destination: Destination| match destination {
                        Destination::Daily => t("Today's daily note"),
                        Destination::Inbox => t("Inbox (Inbox.md)"),
                    };
                    let response =
                        egui::ComboBox::from_id_salt("settings-quick-capture-destination")
                            .width(220.0)
                            .icon(theme::combo_chevron)
                            .selected_text(label(before))
                            .show_ui(ui, |ui| {
                                theme::menu_style(ui);
                                for destination in [Destination::Daily, Destination::Inbox] {
                                    ui.selectable_value(
                                        &mut preferences.quick_capture_destination,
                                        destination,
                                        label(destination),
                                    );
                                }
                            });
                    crate::ui_probe::record(
                        ui.ctx(),
                        "settings-quick-capture-destination",
                        response.response.rect,
                    );
                    preferences.quick_capture_destination != before
                },
            );
        });
        changed
    }
}
