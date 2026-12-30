use super::*;

#[derive(Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct EditorPreferences {
    pub reading_view: bool,
    pub source_mode: bool,
    pub show_mode: bool,
    pub inline_title: bool,
    pub readable_line_length: bool,
    /// Download images that notes name by web address. Off by default: opening a note must not
    /// call a server the note names.
    pub remote_images: bool,
    /// Sublinhar palavras desconhecidas (R10). Vale só quando o dicionario esta instalado.
    pub spellcheck: bool,
    /// Meta de palavras escritas por dia, em todas as notas (0: desligada). Ver `word_goal`.
    #[serde(default)]
    pub word_goal: u32,
    /// As contagens de hoje da meta: zeram quando o dia vira. Vão junto com a sessão do cofre.
    #[serde(default)]
    pub word_goal_day: crate::word_goal::Dia,
    /// Avisar no Windows as tarefas com data do dia (hoje e atrasadas). Desligado por padrão.
    #[serde(default)]
    pub notify_tasks: bool,
    /// Os atalhos que a pessoa mudou (item 21): nome do comando -> "Ctrl+Alt+K", ou "" para sem
    /// atalho. Mora aqui, na sessão do cofre, como todas as preferências do app, e não no
    /// `.obsidian/hotkeys.json`, para não mexer no formato do cofre. Ver `rustidian::hotkeys`.
    #[serde(default)]
    pub hotkeys: rustidian::hotkeys::Overrides,
    /// Captura rápida (item 22): um atalho global do Windows abre uma janelinha para anotar.
    /// Desligada por padrão.
    pub quick_capture: bool,
    /// O atalho da captura, no formato "Ctrl+Alt+Shift+Espaço".
    pub quick_capture_shortcut: String,
    pub quick_capture_destination: rustidian::quick_capture::Destination,
    /// U27B G1: a nota que fica na frente quando o cofre abre; sem ela, volta a última sessão.
    #[serde(default)]
    pub startup_note: Option<String>,
    /// O nome que vai nos comentários. Vazio por padrão, e nunca tirado do sistema.
    #[serde(default)]
    pub comment_author: String,
    /// Editar os desenhos do Excalidraw na própria aba (ligado por padrão).
    #[serde(default = "ligado")]
    pub excalidraw_edit: bool,
    /// U27B G4: o minimapa dos desenhos, como a pessoa o deixou.
    pub excalidraw_minimap: bool,
    /// A coluna de estilo dos desenhos recolhida pela pessoa (`None`: depende da largura).
    pub excalidraw_panel_collapsed: Option<bool>,
}

fn ligado() -> bool {
    true
}

impl Default for EditorPreferences {
    fn default() -> Self {
        Self {
            reading_view: false,
            source_mode: false,
            show_mode: true,
            inline_title: true,
            readable_line_length: true,
            remote_images: false,
            spellcheck: true,
            word_goal: 0,
            word_goal_day: crate::word_goal::Dia::default(),
            notify_tasks: false,
            hotkeys: Default::default(),
            quick_capture: false,
            quick_capture_shortcut: rustidian::quick_capture::DEFAULT_SHORTCUT.into(),
            quick_capture_destination: Default::default(),
            startup_note: None,
            comment_author: String::new(),
            excalidraw_edit: true,
            excalidraw_minimap: false,
            excalidraw_panel_collapsed: None,
        }
    }
}

impl EditorPreferences {
    pub fn apply(&self, tab: &mut Tab) {
        if !tab.document.is_image() && !tab.document.is_plain_text() {
            tab.set_view(if self.source_mode {
                View::Source
            } else {
                View::Live
            });
            if self.reading_view {
                tab.set_view(View::Read);
            }
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Page {
    #[default]
    Appearance,
    Interface,
    Editor,
    Files,
    Hotkeys,
    Sync,
    Daily,
    Templates,
    Unique,
    Recovery,
}

impl Page {
    const ALL: [Self; 10] = [
        Self::Appearance,
        Self::Interface,
        Self::Editor,
        Self::Files,
        Self::Hotkeys,
        Self::Sync,
        Self::Daily,
        Self::Templates,
        Self::Unique,
        Self::Recovery,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Interface => "Interface",
            Self::Editor => "Editor",
            Self::Files => "Files and links",
            Self::Hotkeys => "Hotkeys",
            Self::Sync => "Sync",
            Self::Daily => "Daily notes",
            Self::Templates => "Templates",
            Self::Unique => "Unique note creator",
            Self::Recovery => "File recovery",
        }
    }

    /// The page name shown; `label` stays English because the screen test finds pages by it.
    fn shown(self) -> &'static str {
        match self {
            Self::Appearance => "Aparência",
            Self::Interface => "Interface",
            Self::Editor => "Editor",
            Self::Files => "Arquivos e links",
            Self::Hotkeys => "Atalhos",
            Self::Sync => "Sincronização",
            Self::Daily => "Notas diárias",
            Self::Templates => "Modelos",
            Self::Unique => "Criador de nota única",
            Self::Recovery => "Recuperação de arquivos",
        }
    }

    fn matches(self, query: &str) -> bool {
        self.terms_match(query) || (self == Self::Hotkeys && hotkeys_match_any(query))
    }

    /// A busca bate com o assunto da página (não com uma linha dela).
    fn terms_match(self, query: &str) -> bool {
        let terms = match self {
            Self::Appearance => {
                "appearance base color scheme theme system dark light font text size interface monospace family aparência aparencia cor esquema tema escuro claro fonte tamanho texto"
            }
            Self::Interface => "interface zoom nível",
            Self::Editor => {
                "editor spelling spell check corretor ortografia dicionario editing files save autosave default view source live preview inline title readable line length status mode privacy images internet web remote load edição edicao modo padrão título linha largura privacidade imagens salvar salvamento automático meta palavras dia escrita captura rápida atalho global quick capture excalidraw desenho desenhos drawing"
            }
            Self::Files => {
                "files and links automatically update move folder arquivos links atualizar automaticamente mover pasta lixeira when opening vault startup note restore session ao abrir o cofre retomar última ultima sessão sessao nota inicial"
            }
            Self::Hotkeys => "hotkeys keyboard shortcuts commands atalhos teclado comandos",
            Self::Sync => {
                "sync synchronization server address token passphrase device connect disconnect keys devices sincronização sincronizar servidor endereço senha dispositivo conectar"
            }
            Self::Daily => {
                "daily notes date format folder template new file location notas diárias data formato pasta modelo local"
            }
            Self::Templates => {
                "templates date time format folder location modelos data hora formato pasta local"
            }
            Self::Unique => {
                "unique notes prefix format folder template new file location notas únicas prefixo formato pasta modelo local"
            }
            Self::Recovery => {
                "file recovery snapshots history interval length days keep recuperação recuperacao arquivos versões histórico intervalo dias"
            }
        };
        query.split_whitespace().all(|word| terms.contains(word))
    }
}

impl NotesApp {
    fn editor_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        group(ui, |ui| {
            changed |= choice(
                ui,
                "Modo padrão para novas abas",
                "O modo em que uma nova aba Markdown é aberta.",
                "settings-default-view",
                &mut self.editor_preferences.reading_view,
                ["Editing view", "Reading view"],
            );
            ui.separator();
            changed |= choice(
                ui,
                "Modo de edição padrão",
                "O modo de edição com que uma nova aba começa.",
                "settings-editing-mode",
                &mut self.editor_preferences.source_mode,
                ["Live Preview", "Source mode"],
            );
            ui.separator();
            changed |= toggle(
                ui,
                "Mostrar o modo de edição na barra de status",
                "Mostra o modo de edição na barra de status.",
                "settings-show-mode",
                &mut self.editor_preferences.show_mode,
            );
        });
        ui.add_space(crate::theme::space::XL);
        ui.strong("Exibição");
        ui.add_space(crate::theme::space::S);
        group(ui, |ui| {
            changed |= toggle(
                ui,
                "Título embutido",
                "Mostra o nome do arquivo como um título editável junto ao conteúdo.",
                "settings-inline-title",
                &mut self.editor_preferences.inline_title,
            );
            ui.separator();
            changed |= toggle(
                ui,
                "Largura de linha confortável",
                "Limita a largura máxima das linhas. Cabe menos conteúdo na tela, mas blocos longos de texto ficam mais legíveis.",
                "settings-readable-line-length",
                &mut self.editor_preferences.readable_line_length,
            );
        });
        ui.add_space(crate::theme::space::XL);
        ui.strong(rustidian::i18n::t("Drawings"));
        ui.add_space(crate::theme::space::S);
        group(ui, |ui| {
            changed |= toggle(
                ui,
                rustidian::i18n::t("Edit drawings"),
                rustidian::i18n::t(
                    "Draw and change elements in drawing tabs. Off: drawing tabs are view only.",
                ),
                "settings-edit-drawings",
                &mut self.editor_preferences.excalidraw_edit,
            );
        });
        ui.add_space(crate::theme::space::XL);
        ui.strong("Privacidade");
        ui.add_space(crate::theme::space::S);
        group(ui, |ui| {
            changed |= toggle(
                ui,
                "Carregar imagens da internet",
                "Desligado: notas com imagens da web (http ou https) não fazem nenhum pedido de rede; um marcador toma o lugar e um clique carrega aquela imagem.",
                "settings-remote-images",
                &mut self.editor_preferences.remote_images,
            );
        });
        ui.add_space(crate::theme::space::XL);
        ui.strong("Corretor ortográfico");
        ui.add_space(crate::theme::space::S);
        changed |= self.spelling_settings(ui);
        ui.add_space(crate::theme::space::XL);
        ui.strong("Salvamento");
        ui.add_space(crate::theme::space::S);
        group(ui, |ui| {
            changed |= toggle(
                ui,
                "Salvar automaticamente",
                "Salva as alterações após 600 ms sem digitar.",
                "settings-autosave",
                &mut self.autosave_enabled,
            );
        });
        ui.add_space(crate::theme::space::XL);
        ui.strong(rustidian::i18n::t("Writing"));
        ui.add_space(crate::theme::space::S);
        group(ui, |ui| {
            changed |= row(
                ui,
                rustidian::i18n::t("Daily word goal"),
                rustidian::i18n::t(
                    "Words to write per day, across all notes. 0 turns the goal off.",
                ),
                |ui| {
                    let response = ui.add(
                        egui::DragValue::new(&mut self.editor_preferences.word_goal)
                            .range(0..=1_000_000)
                            .speed(5.0),
                    );
                    crate::ui_probe::record(ui.ctx(), "settings-word-goal", response.rect);
                    response.changed()
                },
            );
            ui.separator();
            changed |= row(
                ui,
                rustidian::i18n::t("Your name in comments"),
                rustidian::i18n::t("Goes with the comments you write. Empty: no name."),
                |ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.editor_preferences.comment_author)
                            .desired_width(160.0),
                    );
                    crate::ui_probe::record(ui.ctx(), "settings-comment-author", response.rect);
                    response.changed()
                },
            );
        });
        ui.add_space(crate::theme::space::XL);
        ui.strong(rustidian::i18n::t("Tasks with dates"));
        ui.add_space(crate::theme::space::S);
        group(ui, |ui| {
            changed |= toggle(
                ui,
                rustidian::i18n::t("Warn about the day's tasks in Windows"),
                rustidian::i18n::t(
                    "At startup and once a day, a Windows notice tells how many dated tasks are due today or overdue. Off by default.",
                ),
                "settings-notify-tasks",
                &mut self.editor_preferences.notify_tasks,
            );
        });
        changed |= self.quick_capture_settings(ui);
        changed
    }

    /// U27B G1: o que aparece quando o cofre abre.
    fn startup_note_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut chosen = self.editor_preferences.startup_note.is_some();
        let mut changed = choice(
            ui,
            rustidian::i18n::t("When opening the vault"),
            rustidian::i18n::t("What appears in front when a vault opens."),
            "settings-startup",
            &mut chosen,
            ["Restore the last session", "Open a note"],
        );
        if changed {
            self.editor_preferences.startup_note = chosen.then(String::new);
        }
        if let Some(path) = &mut self.editor_preferences.startup_note {
            ui.separator();
            changed |= text(
                ui,
                rustidian::i18n::t("Note to open"),
                rustidian::i18n::t("Path inside the vault, such as Folder/Note."),
                "settings-startup-note",
                path,
                "",
            );
        }
        changed
    }

    /// O corretor ortografico: liga/desliga e o dicionario pt-BR (baixado uma vez, fora do binario).
    fn spelling_settings(&mut self, ui: &mut egui::Ui) -> bool {
        use rustidian::spell::Status;
        let mut changed = false;
        group(ui, |ui| {
            changed |= toggle(
                ui,
                "Corrigir ortografia (pt-BR)",
                "Sublinha as palavras que o dicionário não conhece. Só em prosa: front matter, código, matemática, links e números ficam de fora.",
                "settings-spellcheck",
                &mut self.editor_preferences.spellcheck,
            );
            ui.separator();
            let spelling = &self.editor.spelling;
            let installed = spelling.is_installed();
            let status = spelling.status().clone();
            let description = match (&status, &spelling.message) {
                (_, Some(error)) => format!("Não deu certo: {error}"),
                (Status::Downloading, _) => "Baixando o dicionário…".to_string(),
                (Status::Loading, _) => "Carregando o dicionário…".to_string(),
                (Status::Ready, _) => {
                    "Instalado (VERO, do LibreOffice). Fica na pasta de dados do app, fora do programa.".to_string()
                }
                _ if installed => "Instalado. Ligue o corretor para usar.".to_string(),
                _ => "Não instalado. São uns 5 MB, baixados uma vez do repositório do LibreOffice e conferidos por sha256.".to_string(),
            };
            let can_download =
                !installed && !matches!(status, Status::Downloading | Status::Loading);
            let retry = installed && self.editor.spelling.message.is_some();
            row(ui, "Dicionário pt-BR", &description, |ui| {
                if can_download || retry {
                    let label = if retry {
                        "Tentar de novo"
                    } else {
                        "Baixar dicionário pt-BR"
                    };
                    let response = ui.button(label);
                    crate::ui_probe::record(
                        ui.ctx(),
                        "settings-spellcheck-download",
                        response.rect,
                    );
                    if response.clicked() {
                        self.editor.spelling.start_download();
                    }
                }
                false
            });
        });
        changed
    }

    pub(super) fn settings_ui(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        close: &mut bool,
        recovery_action: &mut Option<bool>,
    ) {
        theme::dialog_style(ui);
        ui.style_mut().spacing.slider_width = 120.0;
        // Cores da paleta, não cinzas fixos: com cinza puro a tela parecia de outro aplicativo. A
        // coluna da esquerda tem o tom da barra lateral do app; os blocos, o meio-termo entre ele
        // e o fundo.
        let side = ui.visuals().panel_fill;
        let blocks = ui.visuals().window_fill.lerp_to_gamma(side, 0.5);
        ui.style_mut().visuals.faint_bg_color = blocks;
        let width = (ctx.content_rect().width() - 48.0).clamp(360.0, 900.0);
        let height = (ctx.content_rect().height() - 100.0).clamp(260.0, 672.0);
        ui.set_width(width);
        let before = (
            self.dark,
            self.appearance,
            self.palette,
            self.ui_zoom,
            self.document_font_size,
            self.fonts.clone(),
            self.editor_preferences.clone(),
            self.autosave_enabled,
            self.note_aids.clone(),
            self.recovery_config.clone(),
            self.always_update_links,
            self.confirm_trash,
        );
        let mut changed = false;
        ui.horizontal_top(|ui| {
            egui::Frame::new()
                .fill(side)
                .inner_margin(crate::theme::space::margin(crate::theme::space::M, crate::theme::space::M))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(if width < 600.0 { 152.0 } else { 188.0 });
                        ui.spacing_mut().item_spacing.y = crate::theme::space::XS;
                        ui.set_min_height(height - 24.0);
                        let input = ui.add(
                            TextEdit::singleline(&mut self.dialog_input)
                                .hint_text("Buscar configurações…")
                                .desired_width(f32::INFINITY),
                        );
                        crate::ui_probe::record(ctx, "dialog-input", input.rect);
                        if self.dialog_focus {
                            input.request_focus();
                            self.dialog_focus = false;
                        }
                        if input.has_focus() {
                            crate::ui_probe::record(ctx, "dialog-input-focused", input.rect);
                        }
                        let query = self.dialog_input.to_lowercase();
                        if !query.is_empty()
                            && !self.settings_page.matches(&query)
                            && let Some(page) =
                                Page::ALL.into_iter().find(|page| page.matches(&query))
                        {
                            self.settings_page = page;
                        }
                        ui.add_space(crate::theme::space::M);
                        ScrollArea::vertical()
                            .id_salt("settings-navigation")
                            .max_height(height - 60.0)
                            .show(ui, |ui| {
                                for page in Page::ALL {
                                    if page == Page::Appearance {
                                        ui.weak("Opções");
                                        ui.add_space(crate::theme::space::XS);
                                    }
                                    if page == Page::Daily {
                                        ui.add_space(crate::theme::space::M);
                                        ui.weak("Plugins essenciais");
                                        ui.add_space(crate::theme::space::XS);
                                    }
                                    if page.matches(&query) {
                                        let response =
                                            navigation_row(ui, page, page == self.settings_page);
                                        crate::ui_probe::record(
                                            ctx,
                                            format!("settings-page:{}", page.label()),
                                            response.rect,
                                        );
                                        if response.clicked() {
                                            self.settings_page = page;
                                        }
                                    }
                                }
                            });
                    });
                });
            ui.add_space(crate::theme::space::L);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 24.0).max(140.0));
                ui.set_min_height(height);
                ui.add_space(crate::theme::space::XL);
                let button = theme::dialog_header(ui, "Configurações", "Fechar configurações");
                crate::ui_probe::record(ctx, "settings-close", button.rect);
                *close |= button.clicked();
                ui.add_space(crate::theme::space::M);
                let query = self.dialog_input.to_lowercase();
                if !self.settings_page.matches(&query) {
                    ui.weak("Nenhuma configuração encontrada.");
                    return;
                }
                ctx.data_mut(|data| data.insert_temp(egui::Id::unique("settings-query"), query.clone()));
                let content = ScrollArea::vertical()
                    .id_salt(("settings-content", self.settings_page as u8))
                    .max_height(height - 100.0)
                    .show(ui, |ui| {
                        if self.settings_page == Page::Editor {
                            changed |= self.editor_settings(ui);
                            return;
                        }
                        if self.settings_page == Page::Sync {
                            self.sync_settings(ui, ctx);
                            return;
                        }
                        if self.settings_page == Page::Appearance {
                            changed |= theme::palette::picker(ui, &mut self.palette, self.dark);
                        }
                        if self.settings_page == Page::Hotkeys {
                            ui.weak(rustidian::i18n::t(
                                "Press Set, then the new shortcut. It needs Ctrl or Alt, or a function key, and replaces the command's usual one.",
                            ));
                            ui.add_space(crate::theme::space::M);
                        }
                        group(ui, |ui| match self.settings_page {
                            Page::Appearance => {
                                changed |=
                                    row(
                                        ui,
                                        "Esquema de cores",
                                        "Siga o sistema ou escolha uma aparência clara ou escura.",
                                        |ui| {
                                            let before = self.appearance;
                                            let response = egui::ComboBox::from_id_salt(
                                                "settings-color-scheme",
                                            )
                                            // A mesma largura das listas de fonte: os valores
                                            // ficam numa coluna só.
                                            .width(180.0)
                                            .icon(theme::combo_chevron)
                                            .selected_text(rustidian::i18n::t(self.appearance.label()))
                                            .show_ui(ui, |ui| {
                                                theme::menu_style(ui);
                                                for appearance in [theme::Appearance::System, theme::Appearance::Dark, theme::Appearance::Light] {
                                                    let label = appearance.label();
                                                    let response = ui.selectable_value(
                                                        &mut self.appearance,
                                                        appearance,
                                                        rustidian::i18n::t(label),
                                                    );
                                                    crate::ui_probe::record(
                                                        ctx,
                                                        format!("settings-theme:{}", label),
                                                        response.rect,
                                                    );
                                                }
                                            });
                                            crate::ui_probe::record(
                                                ctx,
                                                "settings-dark",
                                                response.response.rect,
                                            );
                                            self.appearance != before
                                        },
                                    );
                                ui.separator();
                                changed |= row(
                                    ui,
                                    "Tamanho da fonte",
                                    "Tamanho da fonte em pixels, que vale para a edição e a leitura.",
                                    |ui| {
                                        let response = theme::slider(
                                            ui,
                                            egui::Slider::new(&mut self.document_font_size, 10..=30),
                                        );
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-font-size",
                                            response.rect,
                                        );
                                        response.changed()
                                    },
                                );
                                for (title, description, id, value, mono) in [
                                    (
                                        "Fonte da interface",
                                        "Fonte de menus, painéis laterais e diálogos.",
                                        "settings-interface-font",
                                        &mut self.fonts.interface,
                                        false,
                                    ),
                                    (
                                        "Fonte do texto",
                                        "Fonte da edição e da leitura.",
                                        "settings-text-font",
                                        &mut self.fonts.text,
                                        false,
                                    ),
                                    (
                                        "Fonte monoespaçada",
                                        "Fonte de blocos de código e de código em linha.",
                                        "settings-monospace-font",
                                        &mut self.fonts.monospace,
                                        true,
                                    ),
                                ] {
                                    ui.separator();
                                    let missing = self.missing_fonts.iter().any(|name| name == &*value);
                                    let description = if missing {
                                        format!(
                                            "{value} não está instalada ou o arquivo da fonte não pôde ser aberto; a fonte padrão será usada."
                                        )
                                    } else {
                                        description.to_owned()
                                    };
                                    changed |= row(ui, title, &description, |ui| {
                                        font_choice(ui, id, value, mono)
                                    });
                                }
                            }
                            Page::Interface => {
                                changed |= row(
                                    ui,
                                    "Nível de zoom",
                                    "Redimensiona a interface e o documento juntos.",
                                    |ui| {
                                        let response = theme::slider(
                                            ui,
                                            egui::Slider::new(&mut self.ui_zoom, 0.75..=1.5)
                                                .step_by(0.05),
                                        );
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-zoom",
                                            response.rect,
                                        );
                                        response.changed()
                                    },
                                );
                            }
                            Page::Editor => unreachable!(),
                            Page::Sync => unreachable!(),
                            Page::Files => {
                                changed |= toggle(
                                    ui,
                                    "Atualizar links internos automaticamente",
                                    "Atualiza os links ao mover ou renomear arquivos.",
                                    "settings-update-move-links",
                                    &mut self.always_update_links,
                                );
                                ui.separator();
                                changed |= toggle(
                                    ui,
                                    "Confirmar antes de mover para a Lixeira",
                                    "Mostra uma confirmação antes de mover arquivos ou pastas para a Lixeira.",
                                    "settings-confirm-trash",
                                    &mut self.confirm_trash,
                                );
                                ui.separator();
                                changed |= self.startup_note_settings(ui);
                            }
                            Page::Hotkeys => changed |= self.hotkeys_rows(ui, ctx),
                            Page::Daily => {
                                changed |= text(
                                    ui,
                                    "Formato da data",
                                    "Como os nomes dos arquivos das notas diárias são formatados.",
                                    "settings-daily-format",
                                    &mut self.note_aids.daily.format,
                                    "YYYY-MM-DD",
                                );
                                ui.separator();
                                changed |= text(
                                    ui,
                                    "Local dos novos arquivos",
                                    "Pasta das novas notas diárias.",
                                    "settings-daily-folder",
                                    &mut self.note_aids.daily.folder,
                                    "Pasta do cofre",
                                );
                                ui.separator();
                                changed |= text(
                                    ui,
                                    "Local do arquivo de modelo",
                                    "Uma nota para usar como modelo diário.",
                                    "settings-daily-template",
                                    &mut self.note_aids.daily.template,
                                    "Nota de modelo (opcional)",
                                );
                            }
                            Page::Templates => {
                                changed |= text(
                                    ui,
                                    "Local da pasta de modelos",
                                    "Pasta que contém seus modelos.",
                                    "settings-template-folder",
                                    &mut self.note_aids.templates.folder,
                                    "Escolha uma pasta do cofre",
                                );
                                ui.separator();
                                changed |= text(
                                    ui,
                                    "Formato da data",
                                    "Formato da variável de data.",
                                    "settings-template-date",
                                    &mut self.note_aids.templates.date_format,
                                    "YYYY-MM-DD",
                                );
                                ui.separator();
                                changed |= text(
                                    ui,
                                    "Formato da hora",
                                    "Formato da variável de hora.",
                                    "settings-template-time",
                                    &mut self.note_aids.templates.time_format,
                                    "HH:mm",
                                );
                            }
                            Page::Unique => {
                                changed |= text(
                                    ui,
                                    "Local dos novos arquivos",
                                    "Pasta das notas únicas.",
                                    "settings-unique-folder",
                                    &mut self.note_aids.unique.folder,
                                    "Pasta do cofre",
                                );
                                ui.separator();
                                changed |= text(
                                    ui,
                                    "Local do arquivo de modelo",
                                    "Uma nota para usar como modelo.",
                                    "settings-unique-template",
                                    &mut self.note_aids.unique.template,
                                    "Nota de modelo (opcional)",
                                );
                                ui.separator();
                                changed |= text(
                                    ui,
                                    "Formato do prefixo único",
                                    "Formato da data nos nomes das notas únicas.",
                                    "settings-unique-format",
                                    &mut self.note_aids.unique.format,
                                    "YYYYMMDDHHmm",
                                );
                            }
                            Page::Recovery => {
                                changed |= toggle(
                                    ui,
                                    "Manter o histórico de recuperação de arquivos",
                                    "Desligado: nada é gravado, e o histórico já salvo é apagado. O histórico fica em .rustidian/ no cofre e não é sincronizado.",
                                    "settings-recovery-enabled",
                                    &mut self.recovery_config.enabled,
                                );
                                ui.separator();
                                changed |= row(
                                    ui,
                                    "Intervalo das versões antigas",
                                    "Passado o período abaixo, fica 1 versão a cada N minutos até 7 dias; depois 1 por dia até 30 dias e 1 por semana para sempre. Com 0, todas ficam até 7 dias.",
                                    |ui| {
                                        let response = ui.add(
                                            egui::DragValue::new(
                                                &mut self.recovery_config.interval_minutes,
                                            )
                                            .range(0.0..=f64::MAX)
                                            .speed(0.1)
                                            .custom_formatter(|n, _| rustidian::i18n::minutos(n))
                                            .custom_parser(rustidian::i18n::numero_do_campo),
                                        );
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-recovery-interval",
                                            response.rect,
                                        );
                                        response.changed()
                                    },
                                );
                                ui.separator();
                                changed |= row(
                                    ui,
                                    "Guardar todas as versões por",
                                    "Nesse período nenhuma versão sai. Versões com nome nunca saem. A mudança vale depois de 1 minuto.",
                                    |ui| {
                                        let response = ui.add(
                                            egui::DragValue::new(
                                                &mut self.recovery_config.keep_days,
                                            )
                                            .range(1.0..=f64::MAX)
                                            .custom_formatter(|n, _| rustidian::i18n::dias(n))
                                            .custom_parser(rustidian::i18n::numero_do_campo),
                                        );
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-recovery-days",
                                            response.rect,
                                        );
                                        response.changed()
                                    },
                                );
                                ui.separator();
                                changed |= row(
                                    ui,
                                    "Passos do desfazer por nota",
                                    "O Ctrl+Z que fica depois de fechar a nota: quantos passos guardar. Passando, os mais antigos saem. Ver os galhos: Ctrl+P, \"Galhos do desfazer\".",
                                    |ui| {
                                        let response = ui.add(
                                            egui::DragValue::new(
                                                &mut self.recovery_config.undo_max_steps,
                                            )
                                            .range(100..=1_000_000)
                                            .speed(50.0)
                                            .suffix(" passos"),
                                        );
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-recovery-undo-steps",
                                            response.rect,
                                        );
                                        response.changed()
                                    },
                                );
                                ui.separator();
                                changed |= row(
                                    ui,
                                    "Espaço do desfazer por nota",
                                    "Teto de espaço do desfazer guardado de cada nota (o que bater primeiro, passos ou espaço).",
                                    |ui| {
                                        let response = ui.add(
                                            egui::DragValue::new(
                                                &mut self.recovery_config.undo_max_kb,
                                            )
                                            .range(64..=524_288)
                                            .speed(16.0)
                                            .suffix(" KB"),
                                        );
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-recovery-undo-kb",
                                            response.rect,
                                        );
                                        response.changed()
                                    },
                                );
                                ui.separator();
                                {
                                    let ligado = self.recovery_config.enabled;
                                    self.espaco.quadro(
                                        ctx,
                                        self.historico.as_ref(),
                                        ligado,
                                        self.recovery_manager.active(),
                                    );
                                    let rotulo = self.espaco.rotulo(ligado);
                                    let ocupado = self.espaco.compactando();
                                    let pronto = ligado
                                        && !ocupado
                                        && !self.espaco.calculando()
                                        && self.historico.is_some();
                                    let aviso = self.espaco.aviso.clone();
                                    let mut compactar = false;
                                    row(ui, "Espaço", &rotulo, |ui| {
                                        let botao = ui.add_enabled(
                                            pronto,
                                            egui::Button::new("Compactar agora"),
                                        );
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-recovery-compact",
                                            botao.rect,
                                        );
                                        compactar = botao.clicked();
                                        if ocupado {
                                            ui.spinner();
                                        }
                                        false
                                    });
                                    if let Some(aviso) = aviso
                                        && ligado
                                    {
                                        ui.label(RichText::new(aviso).size(13.0).weak());
                                    }
                                    if compactar && let Some(historico) = &self.historico {
                                        self.espaco.compactar(historico);
                                    }
                                }
                                ui.separator();
                                row(
                                    ui,
                                    "Versões",
                                    "Veja ou apague o histórico de recuperação salvo.",
                                    |ui| {
                                        let ready = !self.recovery_manager.active();
                                        let clear =
                                            ui.add_enabled(ready, egui::Button::new("Limpar"));
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-recovery-clear",
                                            clear.rect,
                                        );
                                        if clear.clicked() {
                                            *recovery_action = Some(true);
                                        }
                                        let view = ui.add_enabled(ready, egui::Button::new("Ver"));
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-recovery-view",
                                            view.rect,
                                        );
                                        if ready {
                                            crate::ui_probe::record(
                                                ctx,
                                                "settings-recovery-view-ready",
                                                view.rect,
                                            );
                                        }
                                        if view.clicked() {
                                            *recovery_action = Some(false);
                                        }
                                        false
                                    },
                                );
                            }
                        });
                        if self.settings_page == Page::Hotkeys {
                            hotkeys_fixed_list(ui);
                        }
                    });
                crate::ui_probe::record(ctx, "settings-viewport", content.inner_rect);
                if let Some(error) = &self.error {
                    ui.add_space(crate::theme::space::M);
                    ui.colored_label(ui.visuals().error_fg_color, error);
                    crate::ui_probe::record(ctx, "dialog-error", ui.min_rect());
                }
            });
        });
        if changed {
            if self.fonts != before.5 {
                self.missing_fonts = theme::set_fonts(ctx, &self.fonts);
            }
            theme::palette::select(ctx, self.palette);
            theme::apply_appearance(ctx, self.appearance);
            self.dark = ctx.theme() == egui::Theme::Dark;
            if let Err(error) = self.write_session() {
                (
                    self.dark,
                    self.appearance,
                    self.palette,
                    self.ui_zoom,
                    self.document_font_size,
                    self.fonts,
                    self.editor_preferences,
                    self.autosave_enabled,
                    self.note_aids,
                    self.recovery_config,
                    self.always_update_links,
                    self.confirm_trash,
                ) = before;
                self.error = Some(format!("As configurações não foram salvas: {error}"));
                self.missing_fonts = theme::set_fonts(ctx, &self.fonts);
                theme::palette::select(ctx, self.palette);
                theme::apply_appearance(ctx, self.appearance);
            } else {
                if self.palette != before.2 {
                    theme::palette::remember(self.palette);
                }
                if self.appearance != before.1 {
                    theme::palette::remember_appearance(self.appearance);
                }
                self.settings_saved();
            }
            ctx.set_zoom_factor(self.ui_zoom);
            ctx.request_repaint();
        }
    }
}

pub(super) fn row(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    control: impl FnOnce(&mut egui::Ui) -> bool,
) -> bool {
    ui.add_space(crate::theme::space::M);
    let label_width = (ui.available_width() - 180.0).max(100.0);
    let changed = ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(label_width, 0.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.spacing_mut().item_spacing.y = crate::theme::space::XS;
                ui.label(title);
                if !description.is_empty() {
                    ui.label(RichText::new(description).size(13.0).weak());
                }
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), control)
            .inner
    });
    reveal_match(ui, title, changed.response.rect);
    ui.add_space(crate::theme::space::M);
    changed.inner
}

/// Searching settings scrolls the first matching row into view, once per query.
fn reveal_match(ui: &egui::Ui, title: &str, rect: egui::Rect) {
    let (query, shown): (String, Option<String>) = ui.ctx().data(|data| {
        (
            data.get_temp(egui::Id::unique("settings-query"))
                .unwrap_or_default(),
            data.get_temp(egui::Id::unique("settings-query-shown")),
        )
    });
    let title = title.to_lowercase();
    if query.is_empty()
        || shown.as_deref() == Some(query.as_str())
        || !query.split_whitespace().all(|word| title.contains(word))
    {
        return;
    }
    ui.scroll_to_rect(rect, Some(Align::Center));
    ui.ctx()
        .data_mut(|data| data.insert_temp(egui::Id::unique("settings-query-shown"), query));
}

/// An installed font family, or the default (empty), with a search field.
fn font_choice(ui: &mut egui::Ui, id: &str, value: &mut String, mono: bool) -> bool {
    let before = value.clone();
    let search_id = egui::Id::unique(id).with("search");
    let response = egui::ComboBox::from_id_salt(id)
        .icon(theme::combo_chevron)
        .width(180.0)
        .height(320.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .selected_text(if value.is_empty() {
            rustidian::i18n::t("Default")
        } else {
            value.as_str()
        })
        .show_ui(ui, |ui| {
            theme::menu_style(ui);
            // Each opening starts with an empty, focused search.
            let opened = ui
                .data_mut(|data| data.remove_temp::<bool>(search_id.with("opened")))
                .is_some();
            let mut search: String = if opened {
                String::new()
            } else {
                ui.data(|data| data.get_temp(search_id)).unwrap_or_default()
            };
            let field = ui.add(
                egui::TextEdit::singleline(&mut search)
                    .hint_text("Buscar fontes")
                    .desired_width(f32::INFINITY),
            );
            if opened {
                field.request_focus();
            }
            crate::ui_probe::record(ui.ctx(), format!("{id}-search"), field.rect);
            ui.data_mut(|data| data.insert_temp(search_id, search.clone()));
            let search = search.to_lowercase();
            let names = std::iter::once("").chain(
                theme::fonts::installed(mono)
                    .iter()
                    .map(String::as_str)
                    .filter(|name| name.to_lowercase().contains(&search)),
            );
            for name in names {
                let label = if name.is_empty() { "Default" } else { name };
                let response = ui.selectable_label(*value == name, rustidian::i18n::t(label));
                crate::ui_probe::record(ui.ctx(), format!("{id}:{label}"), response.rect);
                if response.clicked() {
                    *value = name.to_owned();
                    ui.close();
                }
            }
        });
    if response.response.clicked() {
        ui.data_mut(|data| data.insert_temp(search_id.with("opened"), true));
    }
    crate::ui_probe::record(ui.ctx(), id, response.response.rect);
    *value != before
}

pub(super) fn toggle(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    id: &str,
    value: &mut bool,
) -> bool {
    row(ui, title, description, |ui| {
        let response = switch(ui, value);
        crate::ui_probe::record(ui.ctx(), id, response.rect);
        response.changed()
    })
}

fn text(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    id: &str,
    value: &mut String,
    hint: &str,
) -> bool {
    row(ui, title, description, |ui| {
        let response = ui.add(
            TextEdit::singleline(value)
                .id_salt(id)
                .hint_text(hint)
                .desired_width(ui.available_width()),
        );
        crate::ui_probe::record(ui.ctx(), id, response.rect);
        response.changed()
    })
}

fn navigation_row(ui: &mut egui::Ui, page: Page, selected: bool) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 25.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, page.shown())
    });
    if selected || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(
            rect,
            6,
            if selected {
                Color32::from_gray(if ui.visuals().dark_mode { 45 } else { 216 })
            } else {
                theme::hover_fill(ui)
            },
        );
    }
    let icon = match page {
        Page::Appearance => Icon::Appearance,
        Page::Interface => Icon::SidebarLeft,
        Page::Editor => Icon::Edit,
        Page::Files => Icon::Files,
        Page::Hotkeys => Icon::Commands,
        Page::Sync => Icon::OpenLink,
        Page::Daily => Icon::DailyNote,
        Page::Templates => Icon::Templates,
        Page::Unique => Icon::NewNote,
        Page::Recovery => Icon::Recovery,
    };
    theme::icon_image(icon, ui.visuals().weak_text_color()).paint_at(
        ui,
        egui::Rect::from_center_size(
            egui::pos2(rect.left() + 16.0, rect.center().y),
            egui::vec2(16.0, 16.0),
        ),
    );
    ui.painter().text(
        egui::pos2(rect.left() + 32.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        page.shown(),
        FontId::proportional(13.0),
        ui.visuals().text_color(),
    );
    response
}

fn switch(ui: &mut egui::Ui, value: &mut bool) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(40.0, 22.0), egui::Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), *value, "")
    });
    let fill = if *value {
        theme::accent(ui)
    } else {
        Color32::from_gray(if ui.visuals().dark_mode { 63 } else { 190 })
    };
    ui.painter().rect_filled(rect, 11, fill);
    ui.painter().circle_filled(
        egui::pos2(
            if *value {
                rect.right() - 11.0
            } else {
                rect.left() + 11.0
            },
            rect.center().y,
        ),
        9.0,
        Color32::WHITE,
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            13,
            Stroke::new(1.0, theme::accent(ui)),
            egui::StrokeKind::Outside,
        );
    }
    response
}

fn choice(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    id: &str,
    value: &mut bool,
    labels: [&str; 2],
) -> bool {
    row(ui, title, description, |ui| {
        let before = *value;
        let response = egui::ComboBox::from_id_salt(id)
            .width(180.0)
            .icon(theme::combo_chevron)
            .selected_text(rustidian::i18n::t(labels[usize::from(*value)]))
            .show_ui(ui, |ui| {
                theme::menu_style(ui);
                for (i, label) in labels.into_iter().enumerate() {
                    let r = ui.selectable_value(value, i == 1, rustidian::i18n::t(label));
                    crate::ui_probe::record(ui.ctx(), format!("{id}:{label}"), r.rect);
                }
            });
        crate::ui_probe::record(ui.ctx(), id, response.response.rect);
        *value != before
    })
}

pub(super) fn group<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(12)
        .inner_margin(crate::theme::space::margin(crate::theme::space::XL, 0.0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            contents(ui)
        })
        .inner
}

// ---------------------------------------------------------------------------------------------
// Atalhos configuráveis (item 21). A lógica (conflitos, reservados, mapa) é de
// `rustidian::hotkeys`; aqui ficam a página, a captura do aperto de teclas e o disparo.
// ---------------------------------------------------------------------------------------------

/// O que a página de Atalhos lembra entre quadros (na memória temporária do egui).
#[derive(Clone, Default)]
struct HotkeysUi {
    /// O comando que espera o aperto de teclas ("Definir" foi clicado).
    capturing: Option<String>,
    /// O aviso de uma tentativa recusada, com o comando a que pertence.
    notice: Option<(String, String)>,
}

fn hotkeys_state(ctx: &egui::Context) -> HotkeysUi {
    ctx.data(|data| data.get_temp(egui::Id::unique("hotkeys-ui")))
        .unwrap_or_default()
}

fn set_hotkeys_state(ctx: &egui::Context, state: HotkeysUi) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique("hotkeys-ui"), state));
}

/// O comando entra na busca das configurações: todas as palavras no nome mostrado ou no inglês.
fn command_matches(command: &rustidian::commands::Command, query: &str) -> bool {
    let shown = rustidian::commands::label(command.name).to_lowercase();
    let english = command.name.to_lowercase();
    query
        .split_whitespace()
        .all(|word| shown.contains(word) || english.contains(word))
}

fn hotkeys_match_any(query: &str) -> bool {
    !query.trim().is_empty()
        && rustidian::commands::ALL
            .iter()
            .any(|command| command_matches(command, query))
}

/// O aviso de uma recusa, no idioma da tela.
fn refusal_text(refusal: rustidian::hotkeys::Refusal) -> String {
    use rustidian::hotkeys::Refusal;
    use rustidian::i18n::t;
    match refusal {
        Refusal::Invalid => t("Use Ctrl or Alt with another key, or a function key.").to_owned(),
        Refusal::Reserved(action) => format!("{}: {}", t("Reserved by the editor"), t(action)),
        Refusal::Taken(name) => format!(
            "{}: {}",
            t("Already used by"),
            rustidian::commands::label(name)
        ),
        Refusal::Fixed => t("This command has a fixed shortcut.").to_owned(),
        Refusal::Unknown => t("Unknown command.").to_owned(),
        Refusal::TypesText => {
            t("This combination types a character on this keyboard (AltGr); pick another.")
                .to_owned()
        }
    }
}

/// Os atalhos fixos do editor, abaixo da lista: ocupados, não se trocam nem se tomam.
fn hotkeys_fixed_list(ui: &mut egui::Ui) {
    use rustidian::i18n::t;
    ui.add_space(crate::theme::space::XL);
    ui.strong(t("Fixed editor shortcuts"));
    ui.add_space(crate::theme::space::XS);
    ui.weak(t("These cannot be changed, and no command can take them."));
    ui.add_space(crate::theme::space::S);
    group(ui, |ui| {
        for fixed in rustidian::hotkeys::FIXED {
            ui.add_space(crate::theme::space::S);
            ui.horizontal(|ui| {
                ui.label(t(fixed.action));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.weak(fixed.shortcut);
                });
            });
            ui.add_space(crate::theme::space::S);
            ui.separator();
        }
    });
}

impl NotesApp {
    /// As linhas da página de Atalhos: um comando por linha, com o atalho que vale e os botões.
    fn hotkeys_rows(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> bool {
        let query = self.dialog_input.to_lowercase();
        // Uma busca pelo assunto da página ("atalhos") mostra todos; uma pelo nome, só os que casam.
        let all = Page::Hotkeys.terms_match(&query);
        let mut state = hotkeys_state(ctx);
        let mut changed = false;
        for command in rustidian::commands::ALL {
            if !all && !command_matches(command, &query) {
                continue;
            }
            changed |= self.hotkey_row(ui, ctx, command, &mut state);
            ui.separator();
        }
        set_hotkeys_state(ctx, state);
        changed
    }

    fn hotkey_row(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        command: &'static rustidian::commands::Command,
        state: &mut HotkeysUi,
    ) -> bool {
        use rustidian::{hotkeys, i18n::t};
        let name = command.name;
        let overrides = &self.editor_preferences.hotkeys;
        let current = hotkeys::state(name, overrides);
        let effective = hotkeys::effective(name, overrides);
        let fixed = hotkeys::is_fixed(name);
        let capturing = state.capturing.as_deref() == Some(name);
        let notice = state
            .notice
            .as_ref()
            .filter(|(owner, _)| owner == name)
            .map(|(_, text)| text.clone());
        let mut changed = false;
        let mut start_capture = false;
        let mut restore = false;
        let mut remove = false;
        ui.add_space(crate::theme::space::M);
        ui.horizontal(|ui| {
            let label_width = (ui.available_width() - 340.0).max(100.0);
            ui.allocate_ui_with_layout(
                egui::vec2(label_width, crate::theme::space::CONTROL),
                // Sem aviso, o nome fica na altura dos botões; com o aviso, aviso embaixo.
                if notice.is_some() {
                    Layout::top_down(Align::LEFT)
                } else {
                    Layout::left_to_right(Align::Center)
                },
                |ui| {
                    ui.spacing_mut().item_spacing.y = crate::theme::space::XS;
                    ui.label(rustidian::commands::label(name));
                    if let Some(notice) = &notice {
                        ui.label(
                            RichText::new(notice)
                                .size(13.0)
                                .color(ui.visuals().error_fg_color),
                        );
                    }
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if capturing {
                    ui.label(
                        RichText::new(t("Press the shortcut… (Esc cancels)"))
                            .color(ui.visuals().hyperlink_color),
                    );
                    return;
                }
                if fixed {
                    ui.weak(t("Fixed"));
                } else {
                    let set = ui.button(t("Set"));
                    crate::ui_probe::record(ctx, format!("hotkey-set:{name}"), set.rect);
                    start_capture = set.clicked();
                    if effective.is_some() {
                        let clear = ui.button("×").on_hover_text(t("Remove the shortcut"));
                        crate::ui_probe::record(ctx, format!("hotkey-clear:{name}"), clear.rect);
                        remove = clear.clicked();
                    }
                    if current != hotkeys::State::Default {
                        let back = ui
                            .button(t("Restore"))
                            .on_hover_text(t("Back to the usual shortcut"));
                        crate::ui_probe::record(ctx, format!("hotkey-restore:{name}"), back.rect);
                        restore = back.clicked();
                    }
                }
                match effective {
                    Some(chord) => {
                        ui.label(RichText::new(chord.to_string()).strong());
                    }
                    None => {
                        ui.weak(t("No shortcut"));
                    }
                }
            });
        });
        ui.add_space(crate::theme::space::M);
        if start_capture {
            state.capturing = Some(name.to_owned());
            state.notice = None;
        }
        if remove && hotkeys::remove(&mut self.editor_preferences.hotkeys, name).is_ok() {
            state.notice = None;
            changed = true;
        }
        if restore {
            hotkeys::restore(&mut self.editor_preferences.hotkeys, name);
            state.notice = None;
            changed = true;
        }
        changed
    }

    /// Chamado no começo de `shortcuts`, antes dos atalhos padrão. Faz duas coisas:
    /// - com a captura ligada na página de Atalhos, toma o aperto de teclas: Esc cancela, uma
    ///   combinação aceita vira o atalho do comando e uma recusada mostra o aviso na linha;
    /// - fora dela, dispara os atalhos personalizados e engole os padrões que ficaram livres.
    ///
    /// A captura leva todos os apertos de tecla do quadro: nenhum outro atalho os vê.
    pub(super) fn hotkeys_input(&mut self, ctx: &egui::Context) {
        use rustidian::hotkeys;
        let mut state = hotkeys_state(ctx);
        if let Some(name) = state.capturing.clone() {
            if self.dialog != Some(Dialog::Settings) || self.settings_page != Page::Hotkeys {
                // Saiu da página sem terminar: a captura não fica escondida tomando as teclas.
                state.capturing = None;
                set_hotkeys_state(ctx, state);
                return;
            }
            let (pressed, typed) = ctx.input_mut(|input| {
                let typed = hotkeys::typed_text(&input.events);
                // O texto que a tecla escreveria não vai para a busca das configurações.
                input
                    .events
                    .retain(|event| !matches!(event, egui::Event::Text(_) | egui::Event::Ime(_)));
                let first = hotkeys::take_first_key(&mut input.events);
                input
                    .events
                    .retain(|event| !matches!(event, egui::Event::Key { pressed: true, .. }));
                (first, typed)
            });
            if let Some((key, modifiers)) = pressed {
                if key == egui::Key::Escape
                    && !(modifiers.command || modifiers.alt || modifiers.shift)
                {
                    state.capturing = None;
                    state.notice = None;
                } else {
                    let chord = hotkeys::Chord::from_event(key, &modifiers);
                    let before = self.editor_preferences.hotkeys.clone();
                    // Ctrl+Alt que escreveu um caractere é o AltGr: não vira atalho.
                    let assigned = if typed && chord.may_be_altgr() {
                        Err(hotkeys::Refusal::TypesText)
                    } else {
                        hotkeys::assign(&mut self.editor_preferences.hotkeys, &name, chord)
                    };
                    match assigned {
                        Ok(()) => match self.write_session() {
                            Ok(()) => {
                                state.capturing = None;
                                state.notice = None;
                            }
                            Err(error) => {
                                self.editor_preferences.hotkeys = before;
                                self.error =
                                    Some(format!("As configurações não foram salvas: {error}"));
                            }
                        },
                        Err(refusal) => state.notice = Some((name, refusal_text(refusal))),
                    }
                }
            }
            set_hotkeys_state(ctx, state);
            return;
        }
        if self.editor_preferences.hotkeys.is_empty() {
            return;
        }
        let overrides = &self.editor_preferences.hotkeys;
        let custom = hotkeys::custom_bindings(overrides);
        let freed = hotkeys::freed_defaults(overrides);
        // Com um campo de texto em foco, só os que têm Ctrl ou Alt: uma tecla de função sozinha
        // ou um atalho sem modificador não rouba o que a pessoa digita. Nenhum dispara com um
        // diálogo aberto.
        let typing = ctx.text_edit_focused();
        let firing = self.dialog.is_none();
        let mut run = None;
        ctx.input_mut(|input| {
            // AltGr (Ctrl+Alt) que escreveu um caractere no mesmo quadro é a pessoa digitando:
            // o aperto não dispara nem é consumido, e o texto chega ao editor.
            let typed = hotkeys::typed_text(&input.events);
            if firing {
                for (name, chord) in &custom {
                    if typing && !(chord.ctrl || chord.alt) {
                        continue;
                    }
                    if typed && chord.may_be_altgr() {
                        continue;
                    }
                    if run.is_none() && hotkeys::consume(&mut input.events, *chord) {
                        run = Some(*name);
                    }
                }
            }
            // O padrão de um comando que ganhou outro atalho (ou ficou sem) deixa de valer.
            for chord in &freed {
                if typed && chord.may_be_altgr() {
                    continue;
                }
                hotkeys::consume(&mut input.events, *chord);
            }
        });
        if let Some(name) = run
            && self
                .palette_commands("")
                .iter()
                .any(|command| command.name == name)
        {
            self.command(name, ctx);
        }
    }
}
