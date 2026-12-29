//! Item 7: o arquivo de uma nota mudou fora do app (sync, Obsidian, outro editor) enquanto a aba
//! tem edição não salva. O que já existia: a gravação (`PendingSave::write`) só troca o arquivo se
//! ele ainda tem o texto que a aba leu, e recusa em silêncio relativo ("Nada foi sobrescrito"). Aqui
//! entra a detecção antes da gravação (watcher e Ctrl+S) e o aviso com as três escolhas. Enquanto
//! há conflito aberto numa aba, o autosave dela não roda.
use super::*;

/// Uma aba com edição não salva cujo arquivo já não é o que ela leu.
pub(super) struct Conflict {
    tab: u64,
    /// "Decidir depois": o aviso fecha, mas nada é gravado até o Ctrl+S trazê-lo de volta.
    dismissed: bool,
    /// "Usar a do disco" pediu confirmação: a tela mostra a pergunta no lugar das três escolhas.
    confirm_discard: bool,
}

#[derive(Default)]
pub(super) struct State {
    list: Vec<Conflict>,
    /// O watcher falou de arquivos: confere as abas sujas assim que a releitura assentar.
    pub(super) check: bool,
}

#[derive(Clone, Copy)]
enum Choice {
    KeepBoth,
    Mine,
    Disk,
}

impl NotesApp {
    /// A aba `tab` tem um conflito aberto: seu autosave não pode rodar.
    pub(super) fn has_conflict(&self, tab: u64) -> bool {
        self.conflict
            .list
            .iter()
            .any(|conflict| conflict.tab == tab)
    }

    /// O aviso está na tela (a aba ativa tem conflito e ninguém o adiou).
    pub(super) fn conflict_visible(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|tab| {
            self.conflict
                .list
                .iter()
                .any(|conflict| conflict.tab == tab.id() && !conflict.dismissed)
        })
    }

    /// O arquivo como está no disco, se a aba tem edição pendente e o disco já não é o texto que
    /// ela leu ou gravou por último. Lê o conteúdo (a data do arquivo tem resolução grossa).
    fn diverged_disk(&self, index: usize) -> Option<Document> {
        let tab = self.tabs.get(index)?;
        let document = &tab.document;
        if document.is_blank() || document.is_image() || !document.dirty() {
            return None;
        }
        let saved = document.saved_text()?;
        let disk = self.vault.as_ref()?.read(&document.path).ok()?;
        (disk.text != saved).then_some(disk)
    }

    /// Confere a aba `index` e abre o conflito dela, se houver; `true` quando há conflito aberto.
    /// Um disco que já tem o mesmo texto da aba não é conflito: a aba só passa a tê-lo como salvo.
    /// É também o que o Ctrl+S chama, e por isso traz de volta um aviso adiado.
    pub(super) fn note_conflict(&mut self, index: usize) -> bool {
        let Some(id) = self.tabs.get(index).map(Tab::id) else {
            return false;
        };
        let known = self
            .conflict
            .list
            .iter()
            .position(|conflict| conflict.tab == id);
        match self.diverged_disk(index) {
            Some(disk) if disk.text == self.tabs[index].document.text => {
                self.tabs[index].replace(disk);
                self.conflict.list.retain(|conflict| conflict.tab != id);
                false
            }
            Some(_) => {
                match known {
                    Some(position) => self.conflict.list[position].dismissed = false,
                    None => self.conflict.list.push(Conflict {
                        tab: id,
                        dismissed: false,
                        confirm_discard: false,
                    }),
                }
                true
            }
            None => {
                self.conflict.list.retain(|conflict| conflict.tab != id);
                false
            }
        }
    }

    /// Depois que o watcher falou: confere as abas sujas. `true` quando alguma gravação ainda
    /// estava a caminho (o disco dela ainda não bate com a aba) e a conferência precisa voltar.
    pub(super) fn detect_conflicts(&mut self) -> bool {
        let live: Vec<u64> = self.tabs.iter().map(Tab::id).collect();
        self.conflict
            .list
            .retain(|conflict| live.contains(&conflict.tab));
        let mut waiting = false;
        for index in 0..self.tabs.len() {
            if self.autosave.busy(self.tabs[index].id()) {
                waiting = true;
            } else if self.tabs[index].document.dirty() || self.has_conflict(self.tabs[index].id())
            {
                self.note_conflict(index);
            }
        }
        waiting
    }

    /// O texto de uma nota que mudou fora: o aviso das três escolhas, na aba ativa.
    /// `true` quando ele está na tela (o resto da interface espera).
    pub(super) fn show_conflict(&mut self, ctx: &egui::Context) -> bool {
        use rustidian::i18n::conflito as texto;
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let id = tab.id();
        let Some(position) = self
            .conflict
            .list
            .iter()
            .position(|conflict| conflict.tab == id && !conflict.dismissed)
        else {
            return false;
        };
        let name = tab.document.title();
        let confirming = self.conflict.list[position].confirm_discard;
        let mut choice = None;
        let mut ask_discard = false;
        let mut back = false;
        let mut later = false;
        let response = egui::Modal::new(egui::Id::unique("conflito-da-nota"))
            .frame(theme::dialog_frame(ctx))
            .show(ctx, |ui| {
                theme::dialog_style(ui);
                ui.set_width(500.0);
                if confirming {
                    ui.heading(texto::DESCARTAR_TITULO);
                    ui.label(texto::descartar_corpo(&name));
                    ui.add_space(theme::space::L);
                    ui.horizontal(|ui| {
                        if ui.button(texto::DESCARTAR_SIM).clicked() {
                            choice = Some(Choice::Disk);
                        }
                        if ui.button(texto::DESCARTAR_VOLTAR).clicked() {
                            back = true;
                        }
                    });
                    return;
                }
                ui.heading(texto::TITULO);
                ui.label(texto::corpo(&name));
                ui.add_space(theme::space::L);
                for (label, hint, kind) in [
                    (texto::MANTER, texto::MANTER_DICA, 0),
                    (texto::MINHA, texto::MINHA_DICA, 1),
                    (texto::DISCO, texto::DISCO_DICA, 2),
                ] {
                    ui.horizontal(|ui| {
                        let button = ui.add_sized([150.0, 28.0], egui::Button::new(label));
                        ui.add(egui::Label::new(RichText::new(hint).weak()).wrap());
                        if button.clicked() {
                            match kind {
                                0 => choice = Some(Choice::KeepBoth),
                                1 => choice = Some(Choice::Mine),
                                _ => ask_discard = true,
                            }
                        }
                    });
                    ui.add_space(theme::space::S);
                }
                ui.add_space(theme::space::S);
                if ui.button(texto::DEPOIS).clicked() {
                    later = true;
                }
            });
        if response.should_close() && !back {
            if confirming {
                back = true;
            } else {
                later = true;
            }
        }
        if ask_discard {
            self.conflict.list[position].confirm_discard = true;
        }
        if back {
            self.conflict.list[position].confirm_discard = false;
        }
        if later {
            self.conflict.list[position].dismissed = true;
            self.error = Some(texto::pendente(&name));
            self.focus_editor();
        }
        if let Some(choice) = choice {
            self.resolve_conflict(id, choice);
            self.focus_editor();
        }
        ctx.request_repaint();
        true
    }

    fn resolve_conflict(&mut self, id: u64, choice: Choice) {
        use rustidian::i18n::conflito as texto;
        let Some(index) = self.tabs.iter().position(|tab| tab.id() == id) else {
            self.conflict.list.retain(|conflict| conflict.tab != id);
            return;
        };
        self.settle_saves();
        let path = self.tabs[index].document.path.clone();
        let mine = self.tabs[index].document.text.clone();
        let Some(vault) = &mut self.vault else {
            return;
        };
        let disk = match vault.read(&path) {
            Ok(disk) => disk,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let status = match choice {
            Choice::Disk => {
                self.show_disk_over_mine(index, disk);
                texto::STATUS_DISCO.to_owned()
            }
            Choice::Mine => {
                let mut document = disk;
                document.text = mine;
                if let Err(error) = vault.save(&mut document) {
                    self.error = Some(error);
                    return;
                }
                self.tabs[index].replace(document);
                self.saved(index, None);
                texto::STATUS_MINHA.to_owned()
            }
            Choice::KeepBoth => {
                let copy = match write_copy(vault, &path, &mine) {
                    Ok(copy) => copy,
                    Err(error) => {
                        self.error = Some(error);
                        return;
                    }
                };
                self.show_disk_over_mine(index, disk);
                if !copy.is_absolute() {
                    self.open_background_tab(&copy);
                }
                self.after_note_saved();
                texto::status_manter(&rustidian::paths::display_path(&copy))
            }
        };
        self.conflict.list.retain(|conflict| conflict.tab != id);
        self.error = None;
        self.status = status;
        self.cache = CommonMarkCache::default();
        self.search_cache.invalidate();
        self.graph.invalidate();
    }

    /// A aba passa a mostrar `disk`. A troca entra no desfazer da nota: o Ctrl+Z traz de volta o
    /// texto que a aba tinha.
    fn show_disk_over_mine(&mut self, index: usize, disk: Document) {
        if let Some(vault) = &self.vault {
            crate::editor_ui::record_document_edit(
                &self.ctx,
                &vault.root,
                &self.tabs[index].document,
                &disk,
            );
        }
        self.tabs[index].replace(disk);
    }

    /// Abre `path` numa aba nova sem trocar a aba ativa.
    fn open_background_tab(&mut self, path: &Path) {
        let Some(vault) = &self.vault else {
            return;
        };
        match vault.open_document(path) {
            Ok(document) => {
                let mut tab = Tab::new(document);
                self.editor_preferences.apply(&mut tab);
                self.tabs.push(tab);
            }
            Err(error) => self.error = Some(error),
        }
    }
}

/// Grava `text` ao lado de `path` como `Nome (conflito 2026-11-30 1432).md` (sem `:`, que o
/// Obsidian e o Windows não aceitam); com o nome já usado, `... 2.md`. Devolve o caminho da cópia.
fn write_copy(vault: &mut Vault, path: &Path, text: &str) -> Result<PathBuf, String> {
    let stamp = chrono::Local::now().format("%Y-%m-%d %H%M");
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = path
        .extension()
        .map_or_else(|| "md".into(), |extension| extension.to_string_lossy());
    let parent = path.parent().unwrap_or(Path::new(""));
    for number in 1_u32.. {
        let name = if number == 1 {
            format!("{stem} (conflito {stamp}).{extension}")
        } else {
            format!("{stem} (conflito {stamp}) {number}.{extension}")
        };
        let candidate = parent.join(name);
        if path.is_absolute() {
            // Arquivo de fora do cofre (aba convidada): a cópia fica ao lado, sem entrar no índice.
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(mut file) => {
                    use std::io::Write as _;
                    file.write_all(text.as_bytes())
                        .and_then(|()| file.sync_all())
                        .map_err(|error| format!("Não foi possível gravar a cópia: {error}"))?;
                    return Ok(candidate);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("Não foi possível criar a cópia: {error}")),
            }
        }
        if vault.root.join(&candidate).exists() {
            continue;
        }
        let mut copy = Document::new(candidate.clone());
        copy.text = text.to_owned();
        vault.save(&mut copy)?;
        return Ok(candidate);
    }
    Err("Não foi possível achar um nome livre para a cópia.".into())
}
