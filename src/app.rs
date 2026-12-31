mod captura;
mod conflito;
#[path = "escritor_ui.rs"]
pub(crate) mod escritor_ui;
#[path = "historico_ui.rs"]
pub(crate) mod historico_ui;
mod listagem;
mod memo;
mod renomear_fundo;
#[path = "replace_ui.rs"]
pub(crate) mod replace_ui;
#[path = "settings_ui.rs"]
pub(crate) mod settings_ui;
#[path = "sync_ui.rs"]
pub(crate) mod sync_ui;

use crate::{
    file_tree::{FileAction, Tree},
    preview,
    theme::{self, Icon, icon_button},
};
use eframe::egui::{
    self, Align, Color32, FontId, Key, Layout, RichText, ScrollArea, Stroke, TextEdit,
};
use egui_commonmark::CommonMarkCache;
use rustidian::commands::Scope;
use rustidian::tab::{ClosedTab, Tab, View};
use rustidian::vault::{Document, Vault};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
enum Dialog {
    QuickOpen,
    NewFolder,
    SaveCopy,
    OpenVault,
    Commands,
    RenameNote,
    TrashNote,
    AddProperty,
    InsertTable,
    BookmarkTitle,
    InsertTemplate,
    Settings,
}
/// H2b: os três jeitos de ver o mesmo assunto: a nota, o quadro desenhado e a Lista do quadro.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BoardMode {
    Note,
    Board,
    List,
}

/// A largura de cada segmento do seletor Nota | Quadro | Lista do cabeçalho.
const SEGMENT_WIDTH: f32 = 56.0;
const MODE_SELECTOR_WIDTH: f32 = 3.0 * SEGMENT_WIDTH;

impl BoardMode {
    /// O nome que aparece no rodapé e no seletor do cabeçalho.
    fn label(self) -> &'static str {
        match self {
            BoardMode::Note => "Nota",
            BoardMode::Board => "Quadro",
            BoardMode::List => "Lista",
        }
    }
}

#[derive(Clone)]
enum Pending {
    CloseTab(usize),
    CloseOtherTabs(u64),
    CloseTabsToRight(u64),
    Quit,
    /// Ctrl+Q's "Sair do Rustidian?" question, asked when nothing is unsaved.
    ConfirmQuit,
    ChangeVault,
    OpenVault(PathBuf, Option<PathBuf>),
    LoadWorkspace(String),
    RestoreSnapshot(Box<crate::recovery_ui::Restore>),
    /// Botão do meio numa aba (painel, id): "Fechar a aba «nome»?" antes de fechar.
    CloseTabByMiddle(usize, u64),
}

struct DraggedTab(u64);

struct PreparedVault {
    vault: Vault,
    tree: Tree,
    files: listagem::Files,
    /// A new watcher, or `None` when the current one was updated in place.
    monitoring: Option<Monitoring>,
    /// Folders gained watches after the scan.
    watched: bool,
    watch_warning: Option<String>,
}

const ATTENTION_DELAY: Duration = Duration::from_millis(1500);
/// Quantas notas recentes ficam guardadas (e aparecem no Ctrl+O com a busca vazia).
pub(crate) const RECENT_NOTES_LIMIT: usize = 20;
/// Right-sidebar tab of the daily-notes calendar: after the Agent tab (3) when the `agente` feature
/// is on, otherwise the last tab.
pub(crate) const CALENDAR_TAB: u8 = if cfg!(feature = "agente") { 4 } else { 3 };
/// Last right-sidebar tab; the calendar is always the last one.
pub(crate) const LAST_RIGHT_TAB: u8 = CALENDAR_TAB;

type SharedWatch = Arc<Mutex<rustidian::watcher::Watch>>;

struct Monitoring {
    watcher: Option<SharedWatch>,
    events: Receiver<notify::Result<notify::Event>>,
    overflow: Arc<AtomicBool>,
}

struct Loading {
    receiver: Receiver<Result<PreparedVault, String>>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Loading {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

/// O começo (em caracteres) do título de `#` anterior ou seguinte à linha de `caret`. O título
/// sublinhado (setext) e o `#` dentro de bloco de código ficam de fora.
fn heading_near(text: &str, caret: usize, next: bool) -> Option<usize> {
    let line_of = |character: usize| text.chars().take(character).filter(|c| *c == '\n').count();
    let current = line_of(caret);
    let mut headings = rustidian::structure::outline(text)
        .into_iter()
        .map(|heading| heading.character)
        .filter(|character| {
            text.chars().skip(*character).find(|c| !c.is_whitespace()) == Some('#')
        });
    if next {
        headings.find(|character| line_of(*character) > current)
    } else {
        headings
            .take_while(|character| line_of(*character) < current)
            .last()
    }
}

pub struct NotesApp {
    pub(crate) vault: Option<Vault>,
    tree: Tree,
    pub(crate) tabs: Vec<Tab>,
    /// As abas fechadas que o Ctrl+Shift+T reabre, com o número que tinham (e voltam a ter).
    closed_tabs: Vec<(u64, ClosedTab)>,
    /// Os comandos que a paleta rodou nesta sessão, o mais recente primeiro: com a busca vazia,
    /// vêm no topo (como no Obsidian), e repetir um comando vira Ctrl+P, Enter.
    pub(crate) recent_commands: Vec<&'static str>,
    /// As notas que as abas mostraram por último, a mais recente primeiro (até 20), pelo caminho
    /// do cofre. Ficam no estado do cofre, não no `workspace.json` do Obsidian (que o app não usa).
    pub(crate) recent_notes: Vec<PathBuf>,
    /// O seletor de notas está no modo "Abrir nota recente": só as recentes. Zera ao abrir outro
    /// diálogo ou ao fechar este (ver `dialogs` e `ask`).
    pub(crate) recent_only: bool,
    /// Índice da aba ativa NO PAINEL COM O FOCO: tudo (paleta, busca, atalhos) age nela.
    pub(crate) active: usize,
    /// Quais abas cada painel mostra e qual está ativa em cada um (R15). As abas ficam todas em
    /// `tabs`; com um painel só, o app se comporta como antes da divisão.
    pub(crate) panes: rustidian::panes::Panes,
    /// O que o editor guarda do texto desenhado, para o painel sem foco (cada painel tem o seu,
    /// senão duas notas diferentes se desfariam a cada quadro).
    pane_caches: crate::editor_ui::DocCaches,
    /// Onde cada painel foi desenhado no último quadro dividido (vazio sem divisão).
    pub(crate) pane_rects: Vec<egui::Rect>,
    search: String,
    /// As últimas pesquisas deste cofre, a mais recente primeiro.
    pub(crate) search_history: Vec<String>,
    search_cache: rustidian::query::Cache,
    searching: bool,
    search_focus: bool,
    pub(crate) show_left: bool,
    pub(crate) show_right: bool,
    /// Modo foco: só o texto, numa coluna centralizada. Nunca vai para a sessão nem para o espaço
    /// de trabalho, e não mexe em `show_left`/`show_right`: ao sair, os painéis estão como estavam.
    pub(crate) focus_mode: bool,
    /// Quando (tempo do egui) o modo foco ligou: o aviso "Esc para sair" fica claro uns segundos.
    focus_started: f64,
    /// A altura da área do texto no último quadro: o modo foco deixa meia altura de folga no fim
    /// da nota, para as últimas linhas também poderem ir ao meio da tela.
    focus_viewport_height: f32,
    pub(crate) dark: bool,
    #[cfg(feature = "agente")]
    agent: crate::terminal_ui::Panel,
    page_pan: crate::page_pan::PagePan,
    selection_scroll: crate::selection_scroll::SelectionScroll,
    pub(crate) appearance: theme::Appearance,
    system_theme: theme::SystemTheme,
    pub(crate) palette: theme::palette::Palette,
    pub(crate) confirm_trash: bool,
    dialog_skip_trash: bool,
    cache: CommonMarkCache,
    dialog: Option<Dialog>,
    dialog_input: String,
    dialog_path: Option<PathBuf>,
    dialog_focus: bool,
    /// The rename dialog has still to select the name in its field.
    dialog_select_name: bool,
    dialog_selected: usize,
    settings_page: settings_ui::Page,
    files: listagem::Files,
    /// Quantas vezes a árvore ou a busca foram remontadas depois de gravar.
    #[cfg(test)]
    listings_built: usize,
    pending: Option<Pending>,
    /// H2b: a nota `X.md` que o app oferece criar, perguntando antes ("Criar a nota X?"), quando
    /// o usuário pede "Nota" num quadro `X.canvas` sem nota par.
    pair_note_ask: Option<PathBuf>,
    error: Option<String>,
    status: String,
    /// A aba, o arquivo e o modo em que `status` foi escrito: ao mudar qualquer um, a mensagem velha sai.
    status_scope: (Option<u64>, PathBuf, Option<BoardMode>),
    allow_close: bool,
    started: Instant,
    first_frame: bool,
    window_title: String,
    pub(crate) ctx: egui::Context,
    loading: Option<Loading>,
    /// Files and folders from later launches; see `instance`.
    #[cfg(unix)]
    pub(crate) launches: Option<Receiver<crate::instance::Request>>,
    /// Launches that wait to hear this window has the focus; see
    /// `instance::Instance::serve`.
    #[cfg(unix)]
    showing: Vec<mpsc::Sender<crate::instance::Reply>>,
    /// When to check that a window just opened has focus. GNOME may leave it
    /// behind the window being typed in; it then asks for attention, so
    /// "Rustidian pronto" appears instead of nothing.
    attention_check: Option<Instant>,
    watcher: Option<SharedWatch>,
    watch_events: Option<Receiver<notify::Result<notify::Event>>>,
    watch_overflow: Arc<AtomicBool>,
    refresh_due: Option<Instant>,
    /// Files the watcher reported since the last refresh. Rustidian's own
    /// saves are among them; the refresh re-indexes only if one holds
    /// something the vault does not already have.
    refresh_paths: std::collections::HashSet<PathBuf>,
    /// Events were lost or folders gained watches: the refresh must re-index.
    refresh_required: bool,
    /// Item 7: notas com edição pendente cujo arquivo mudou fora do app (ver `conflito.rs`).
    conflict: conflito::State,
    /// Notes the last full index did not find, kept until a second index confirms they are gone.
    doubtful_missing: std::collections::BTreeSet<PathBuf>,
    /// The tab the last measured frame was drawn on (`RUSTIDIAN_PERF`).
    perf_tab: Option<u64>,
    loading_root: Option<PathBuf>,
    startup_document: Option<PathBuf>,
    /// Um `rustidian://…` recebido na linha de comando, seguido depois que o cofre carrega.
    pub(crate) startup_uri: Option<String>,
    find: crate::editor_ui::Find,
    editor: crate::editor_ui::Editor,
    title: crate::title_ui::Title,
    /// O título e as propriedades do painel sem o foco (os de `title` e `properties` são os do
    /// painel `pane_state_owner`, o que tinha o foco no último alinhamento).
    pane_title: crate::title_ui::Title,
    pane_properties: crate::properties_ui::Properties,
    pane_state_owner: usize,
    /// O painel que acabou de fechar, até o próximo alinhamento.
    pane_closed: Option<usize>,
    pending_anchor: Option<String>,
    new_tab_gesture: bool,
    /// Ctrl+Alt+clique (ou Ctrl+Alt+Enter) num link: abrir no outro painel.
    split_gesture: bool,
    properties: crate::properties_ui::Properties,
    pub(crate) sort_descending: bool,
    collapse_epoch: u64,
    reveal_folder: Option<PathBuf>,
    /// The active note the explorer last scrolled to; a new one is revealed once.
    revealed_note: Option<PathBuf>,
    reset_tree_scroll: bool,
    pub(crate) bookmarks: rustidian::bookmarks::Bookmarks,
    pub(crate) show_bookmarks: bool,
    pub(crate) right_tab: u8,
    /// Backlinks panel: the unlinked mentions section is open, and its last result with
    /// the note it was for and when it was computed (seconds of UI time).
    unlinked_open: bool,
    unlinked_cache: Option<(
        std::path::PathBuf,
        f64,
        Vec<rustidian::vault::LinkedMention>,
    )>,
    /// H2a: em quais quadros cada nota aparece, e quando (tempo da interface) e para qual nota
    /// o painel de links o conferiu pela última vez.
    canvas_index: rustidian::canvas_index::CanvasIndex,
    canvas_index_check: Option<(std::path::PathBuf, f64)>,
    pub(crate) ui_zoom: f32,
    pub(crate) document_font_size: u8,
    pub(crate) fonts: theme::fonts::Fonts,
    /// Chosen font names that are not installed, shown under the font settings.
    pub(crate) missing_fonts: Vec<String>,
    pub(crate) editor_preferences: settings_ui::EditorPreferences,
    pub(crate) autosave_enabled: bool,
    autosave: rustidian::autosave::Writer,
    vault_manager: crate::vault_manager::Manager,
    open_picker: rustidian::native_picker::Picker,
    /// "Inserir imagem": o seletor de arquivo e o pedido do editor, enquanto a pessoa escolhe.
    image_picker: rustidian::native_picker::Picker,
    image_request: Option<crate::editor_ui::ImageRequest>,
    reveal_result: Option<Receiver<Result<(), String>>>,
    pub(crate) note_aids: rustidian::note_aids::Config,
    pub(crate) calendar: crate::calendar_ui::Calendar,
    /// Captura rápida (item 22): o atalho global e a janelinha.
    pub(crate) capture: crate::quick_capture_ui::Capture,
    template_source: Option<(u64, String)>,
    template_choices: Result<rustidian::search::FileMatcher, String>,
    workspace_manager: crate::workspace_ui::Manager,
    pub(crate) sidebar_widths: [f32; 2],
    pub(crate) restore_sidebars: [bool; 2],
    pub(crate) recovery_config: rustidian::recovery::Config,
    /// O histórico completo das notas (H1): uma linha de fundo dona de `.rustidian/historico.redb`.
    pub(crate) historico: Option<rustidian::historico_fundo::Historico>,
    historico_ui: historico_ui::Ligacao,
    pub(crate) espaco: historico_ui::EspacoDoHistorico,
    recovery_changed_paths: std::collections::HashSet<PathBuf>,
    recovery_index_paths: std::collections::HashSet<PathBuf>,
    recovery_saved: std::collections::HashMap<PathBuf, String>,
    recovery_manager: crate::recovery_ui::Manager,
    /// H3/H4: galhos do desfazer, achar o que apaguei, histórico do trecho.
    escritor: escritor_ui::Manager,
    file_move: crate::file_move_ui::Manager,
    replace: replace_ui::Substituir,
    /// A vista das tarefas com data (item 17) e o índice delas.
    pub(crate) tarefas: crate::tasks_ui::State,
    /// Exportar a nota ativa em HTML ou PDF (item 20).
    pub(crate) export: crate::export_ui::ExportUi,
    page_preview: crate::page_preview::Manager,
    pub(crate) graph: crate::graph_ui::Manager,
    memos: memo::Memos,
    pub(crate) canvases: crate::canvas_ui::Manager,
    /// As abas de desenho do Excalidraw (só para ver) e a exportação delas.
    pub(crate) desenhos: rustidian::excalidraw::vista::Gerente,
    /// Notas que um cartão do quadro está editando sem que haja aba para elas (H1): um `Tab` sem
    /// painel, com o autosave e o portão do sync de qualquer nota. Ver `canvas_notes`.
    pub(crate) card_tabs: Vec<Tab>,
    pub(crate) always_update_links: bool,
    sync: sync_ui::SyncPanel,
    /// O renomear gravando em segundo plano (ver `renomear_fundo`).
    rename_job: Option<renomear_fundo::Job>,
    /// Quanto o quadro espera o renomear acabar antes de deixá-lo em segundo plano.
    pub(crate) rename_wait: Duration,
    /// A pergunta "atualizar os links?" aberta veio de um renomear: a resposta grava em fundo.
    links_from_rename: bool,
}

/// Ctrl+Z na Leitura logo depois de "Resolver": devolve o comentário, pelo mesmo histórico que o
/// editor usa. Outras mudanças continuam a ser desfeitas só no editor.
fn undo_resolved_comment(
    ui: &egui::Ui,
    tab: &mut Tab,
    state: &mut egui::widgets::text_edit::TextEditState,
) {
    let key = egui::Id::unique(("resolved-comment", &tab.document.path));
    let mut resolved = ui
        .data(|data| data.get_temp::<Vec<(String, String)>>(key))
        .unwrap_or_default();
    let Some((before, after)) = resolved.pop() else {
        return;
    };
    let undo = ui.input_mut(|input| {
        after == tab.document.text
            && !input.modifiers.shift
            && input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)
    });
    if !undo {
        return;
    }
    let cursor = state
        .cursor
        .char_range()
        .unwrap_or_else(|| egui::text::CCursorRange::one(egui::text::CCursor::new(0)));
    let mut history = state.undoer();
    history.undo(&(cursor, tab.document.text.clone()));
    state.set_undoer(history);
    tab.document.text = before;
    tab.edited();
    ui.data_mut(|data| data.insert_temp(key, resolved));
    ui.ctx().request_repaint();
}

impl NotesApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        root: &Path,
        started: Instant,
        startup_document: Option<PathBuf>,
    ) -> Self {
        theme::apply_appearance(&cc.egui_ctx, theme::palette::app_wide_appearance());
        crate::window::disable_builtin_quit(&cc.egui_ctx);
        theme::install_fonts(&cc.egui_ctx);
        theme::install_icons(&cc.egui_ctx);
        crate::syntax::prepare();
        let mut app = Self {
            vault: None,
            tree: Tree::default(),
            tabs: Vec::new(),
            closed_tabs: Vec::new(),
            recent_commands: Vec::new(),
            recent_notes: Vec::new(),
            recent_only: false,
            active: 0,
            panes: rustidian::panes::Panes::new(),
            pane_caches: Default::default(),
            pane_rects: Vec::new(),
            search: String::new(),
            search_history: Vec::new(),
            search_cache: Default::default(),
            searching: false,
            search_focus: false,
            show_left: true,
            show_right: false,
            focus_mode: false,
            focus_started: 0.0,
            focus_viewport_height: 0.0,
            dark: cc.egui_ctx.theme() == egui::Theme::Dark,
            #[cfg(feature = "agente")]
            agent: Default::default(),
            page_pan: Default::default(),
            selection_scroll: Default::default(),
            appearance: theme::palette::app_wide_appearance(),
            system_theme: Default::default(),
            palette: theme::palette::app_wide(),
            cache: CommonMarkCache::default(),
            dialog: None,
            dialog_input: String::new(),
            confirm_trash: true,
            dialog_skip_trash: false,
            dialog_path: None,
            dialog_focus: false,
            dialog_select_name: false,
            dialog_selected: 0,
            settings_page: Default::default(),
            files: listagem::Files::empty(),
            #[cfg(test)]
            listings_built: 0,
            pending: None,
            pair_note_ask: None,
            error: None,
            status: "Pronto".into(),
            status_scope: (None, PathBuf::new(), None),
            allow_close: false,
            started,
            first_frame: true,
            window_title: String::new(),
            ctx: cc.egui_ctx.clone(),
            loading: None,
            #[cfg(unix)]
            launches: None,
            #[cfg(unix)]
            showing: Vec::new(),
            attention_check: Some(Instant::now() + ATTENTION_DELAY),
            watcher: None,
            watch_events: None,
            watch_overflow: Arc::default(),
            refresh_due: None,
            refresh_paths: Default::default(),
            refresh_required: false,
            conflict: Default::default(),
            doubtful_missing: Default::default(),
            perf_tab: None,
            loading_root: None,
            startup_document,
            startup_uri: None,
            find: Default::default(),
            editor: Default::default(),
            title: Default::default(),
            pane_title: Default::default(),
            pane_properties: Default::default(),
            pane_state_owner: 0,
            pane_closed: None,
            pending_anchor: None,
            new_tab_gesture: false,
            split_gesture: false,
            properties: Default::default(),
            sort_descending: false,
            collapse_epoch: 0,
            reveal_folder: None,
            revealed_note: None,
            reset_tree_scroll: false,
            bookmarks: Default::default(),
            show_bookmarks: false,
            right_tab: 0,
            unlinked_open: false,
            unlinked_cache: None,
            canvas_index: Default::default(),
            canvas_index_check: None,
            ui_zoom: 1.0,
            document_font_size: theme::DEFAULT_DOCUMENT_FONT_SIZE,
            fonts: Default::default(),
            missing_fonts: Vec::new(),
            editor_preferences: Default::default(),
            autosave_enabled: true,
            autosave: Default::default(),
            vault_manager: Default::default(),
            open_picker: Default::default(),
            image_picker: Default::default(),
            image_request: None,
            reveal_result: None,
            note_aids: Default::default(),
            calendar: Default::default(),
            capture: Default::default(),
            template_source: None,
            template_choices: Err(String::new()),
            workspace_manager: Default::default(),
            sidebar_widths: [300.0, 234.0],
            restore_sidebars: [false; 2],
            recovery_config: Default::default(),
            historico: None,
            historico_ui: Default::default(),
            espaco: Default::default(),
            recovery_changed_paths: Default::default(),
            recovery_index_paths: Default::default(),
            recovery_saved: Default::default(),
            recovery_manager: Default::default(),
            escritor: Default::default(),
            file_move: Default::default(),
            replace: Default::default(),
            tarefas: Default::default(),
            export: Default::default(),
            page_preview: Default::default(),
            graph: Default::default(),
            memos: Default::default(),
            canvases: Default::default(),
            desenhos: Default::default(),
            card_tabs: Vec::new(),
            always_update_links: false,
            sync: Default::default(),
            rename_job: None,
            // Nos testes o renomear termina antes de o teste seguir; o de segundo plano zera isto.
            rename_wait: Duration::from_millis(if cfg!(test) { 30_000 } else { 15 }),
            links_from_rename: false,
        };
        theme::palette::select(&cc.egui_ctx, app.palette);
        app.load_vault(root);
        app
    }

    fn view(&self) -> View {
        self.tabs
            .get(self.active)
            .map_or(View::Live, |tab| tab.view)
    }

    fn set_view(&mut self, view: View) {
        // Um quadro só tem dois modos: desenhado (Read) e código-fonte.
        let view = if matches!(view, View::Live | View::Split)
            && self.tabs.get(self.active).is_some_and(|tab| {
                rustidian::canvas::is_canvas(&tab.document.path) && !tab.document.is_blank()
            }) {
            View::Source
        } else {
            view
        };
        if matches!(view, View::Live | View::Read | View::Split)
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| rustidian::html_import::is_html(&tab.document.path))
            && !self.edit_html_as_markdown()
        {
            return;
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.set_view(view);
        }
        self.focus_editor();
    }

    /// Liga ou desliga o modo foco. Só liga o desenho enxuto: `show_left`, `show_right`, as larguras
    /// e as abas não são tocados, então ao sair tudo está como estava.
    fn set_focus_mode(&mut self, on: bool) {
        if self.focus_mode == on {
            return;
        }
        self.focus_mode = on;
        self.editor.typewriter_enter = on;
        if on {
            self.focus_started = self.ctx.input(|input| input.time);
        }
        self.focus_editor();
    }

    fn focus_editor(&mut self) {
        self.editor.focus = self.tabs.get(self.active).is_some_and(|tab| {
            !matches!(tab.view, View::Read | View::Graph)
                && !tab.document.is_blank()
                && !tab.document.is_image()
        });
        self.ctx.request_repaint();
    }

    /// A barra de status do modo foco: o aviso de como sair, claro nos primeiros segundos e depois
    /// bem fraco, e, à direita, só o que pede atenção (a nota ainda não gravada).
    fn focus_status(&mut self, ui: &mut egui::Ui) {
        const CLARO: f64 = 5.0;
        const DESBOTAR: f64 = 1.5;
        let elapsed = ui.input(|input| input.time) - self.focus_started;
        let fade = ((elapsed - CLARO) / DESBOTAR).clamp(0.0, 1.0) as f32;
        if fade < 1.0 {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        let aviso = ui
            .visuals()
            .weak_text_color()
            .gamma_multiply(1.0 - 0.65 * fade);
        ui.horizontal_centered(|ui| {
            ui.add_space(theme::space::M);
            ui.label(
                RichText::new("Modo foco · Esc para sair")
                    .size(11.0)
                    .color(aviso),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(theme::space::M);
                let Some(tab) = self.tabs.get(self.active) else {
                    return;
                };
                if !tab.document.dirty() {
                    return;
                }
                let conflito = self.has_conflict(tab.id());
                if self.autosave_enabled
                    && self.error.is_none()
                    && !tab.autosave_failed
                    && !conflito
                {
                    ui.label(RichText::new("Salvando…").size(11.0).weak());
                } else {
                    ui.label(
                        RichText::new(if conflito {
                            rustidian::i18n::conflito::RODAPE
                        } else {
                            "Não salvo"
                        })
                        .size(11.0)
                        .strong()
                        .color(ui.visuals().warn_fg_color),
                    );
                }
                let color = theme::unsaved_dot_color(
                    ui,
                    self.autosave_enabled,
                    conflito,
                    tab.autosave_failed || self.error.is_some(),
                );
                theme::unsaved_dot(ui, color, rustidian::i18n::salvar::PONTO_DA_BARRA);
            });
        });
    }

    /// Esc sai do modo foco, mas só se ninguém mais o usou neste quadro: o editor, a busca, os
    /// menus e os diálogos tiram o Esc da fila quando o usam (`consume_key`), e o que estava aberto
    /// quando o quadro começou (`busy`) também fica com ele. Chamado no fim do quadro.
    fn leave_focus_on_escape(&mut self, ctx: &egui::Context, busy: bool) {
        if !self.focus_mode || busy {
            return;
        }
        // O quadro e a tela de grafo têm o seu Esc (desmarcar, fechar): ficam com ele.
        if self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.view == View::Graph || crate::canvas_ui::is_canvas_tab(tab))
        {
            return;
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            self.set_focus_mode(false);
        }
    }

    fn show_view_mode(&mut self, ui: &mut egui::Ui) {
        let current = self.view();
        let canvas = self.tabs.get(self.active).is_some_and(|tab| {
            rustidian::canvas::is_canvas(&tab.document.path) && !tab.document.is_blank()
        });
        let drawing = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.is_drawing());
        let label = match current {
            View::Read if drawing => "Excalidraw",
            View::Read
                if canvas && self.tabs.get(self.active).is_some_and(|tab| tab.board_list) =>
            {
                "Board list"
            }
            View::Read if canvas => "Canvas",
            View::Read => "Reading",
            View::Live => "Live preview",
            View::Source => "Source mode",
            View::Split => "Split view",
            View::Graph => "Graph",
        };
        let text = RichText::new(rustidian::i18n::t(label))
            .color(theme::accent(ui))
            .size(11.0);
        let mut requested = None;
        let plain_text = self.tabs.get(self.active).is_some_and(|tab| {
            tab.document.is_plain_text() && !rustidian::html_import::is_html(&tab.document.path)
        });
        let response = if current == View::Graph || (plain_text && !canvas) {
            ui.label(text)
        } else {
            ui.menu_button(text, |ui| {
                theme::menu_style(ui);
                let choices: &[(&str, View)] = if canvas {
                    &[("Canvas", View::Read), ("Source mode", View::Source)]
                } else if drawing {
                    &[("Excalidraw", View::Read), ("Source mode", View::Source)]
                } else {
                    &[
                        ("Reading", View::Read),
                        ("Source mode", View::Source),
                        ("Live Preview", View::Live),
                    ]
                };
                for &(name, view) in choices {
                    let choice = ui.selectable_label(current == view, rustidian::i18n::t(name));
                    if crate::ui_probe::enabled() {
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("view-choice:{name}"),
                            choice.rect,
                        );
                    }
                    if choice.clicked() {
                        requested = Some(view);
                        ui.close();
                    }
                }
            })
            .response
        };
        if crate::ui_probe::enabled() {
            crate::ui_probe::record(ui.ctx(), format!("view-mode:{label}"), response.rect);
        }
        if let Some(view) = requested {
            self.set_view(view);
        }
    }

    fn toggle_reading(&mut self) {
        if self
            .tabs
            .get(self.active)
            .is_some_and(|tab| rustidian::html_import::is_html(&tab.document.path))
        {
            self.set_view(View::Read);
            return;
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.toggle_reading();
        }
        self.focus_editor();
    }

    fn edit_html_as_markdown(&mut self) -> bool {
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let Some(vault) = &mut self.vault else {
            return false;
        };
        match vault.import_html(&tab.document) {
            Ok(document) => {
                let path = document.path.clone();
                self.error = None;
                self.open_note_at(&path, true);
                let Some(tab) = self
                    .tabs
                    .get_mut(self.active)
                    .filter(|tab| tab.document.path == path)
                else {
                    return false;
                };
                tab.set_view(View::Live);
                self.status = format!(
                    "{} criado a partir de HTML",
                    rustidian::paths::display_path(&path)
                );
                true
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }

    fn load_vault(&mut self, root: &Path) {
        self.settle_rename();
        self.settle_saves();
        #[cfg(feature = "agente")]
        {
            self.agent = Default::default();
        }
        self.page_pan = Default::default();
        self.persist_session();
        self.loading_root = Some(root.to_owned());
        self.queue_index(root.to_owned());
        self.status = "Abrindo cofre…".into();
    }

    fn queue_index(&mut self, root: PathBuf) {
        self.recovery_index_paths
            .extend(self.recovery_changed_paths.drain());
        let (sender, receiver) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.loading = Some(Loading {
            receiver,
            cancelled: cancelled.clone(),
        });
        let ctx = self.ctx.clone();
        let opening = self.loading_root.is_some();
        let document = self
            .loading_root
            .is_some()
            .then(|| self.startup_document.clone())
            .flatten();
        let current_watch = self
            .loading_root
            .is_none()
            .then(|| self.watcher.clone())
            .flatten()
            .filter(|_| self.vault.as_ref().is_some_and(|vault| vault.root == root));
        let spawned = std::thread::Builder::new()
            .name("rustidian-index".into())
            .spawn(move || {
                let prepare = || -> Result<_, String> {
                    if opening {
                        // Se este build é outro que o da última abertura, copia os bancos do cofre
                        // (histórico e sync) ANTES de entregar o cofre: o histórico e a sincronização
                        // só abrem os bancos depois que `self.vault` existe. Falha só avisa no stderr.
                        rustidian::copias::conferir_ao_abrir(
                            rustidian::copias::Locais::do_sistema(&root).as_ref(),
                        );
                    }
                    let vault =
                        Vault::open_cancellable(&root, || cancelled.load(Ordering::Relaxed))?;
                    if let Some(path) = &document {
                        vault.open_document(path)?;
                    }
                    let tree = Tree::from_vault(&vault);
                    let files = listagem::Files::from_vault(&vault);
                    let update = |watch: &mut rustidian::watcher::Watch| {
                        watch.update(&vault.folders, || cancelled.load(Ordering::Relaxed))
                    };
                    if let Some(watch) = current_watch {
                        let update =
                            update(&mut watch.lock().unwrap_or_else(PoisonError::into_inner));
                        return Ok(PreparedVault {
                            watched: matches!(update, Ok(true)),
                            watch_warning: update
                                .err()
                                .map(|error| rustidian::watcher::describe(&error)),
                            vault,
                            tree,
                            files,
                            monitoring: None,
                        });
                    }
                    let (events_sender, events) = mpsc::sync_channel(256);
                    let overflow = Arc::new(AtomicBool::new(false));
                    let handler_overflow = overflow.clone();
                    let handler_ctx = ctx.clone();
                    let watch_root = vault.root.clone();
                    let watcher = rustidian::watcher::Watch::new(
                        &vault.root,
                        move |event: notify::Result<notify::Event>| {
                            if let Ok(event) = &event
                                && (!(event.kind.is_modify()
                                    || event.kind.is_create()
                                    || event.kind.is_remove())
                                    || !event.paths.iter().any(|path| {
                                        path.strip_prefix(&watch_root).is_ok_and(|relative| {
                                            !rustidian::vault::is_watch_noise(relative)
                                        })
                                    }))
                            {
                                return;
                            }
                            if matches!(
                                events_sender.try_send(event),
                                Err(mpsc::TrySendError::Full(_))
                            ) {
                                handler_overflow.store(true, Ordering::Relaxed);
                            }
                            handler_ctx.request_repaint();
                        },
                    );
                    let (watcher, update) = match watcher {
                        Ok(mut watch) => {
                            let update = update(&mut watch);
                            (Some(Arc::new(Mutex::new(watch))), update)
                        }
                        Err(error) => (None, Err(error)),
                    };
                    Ok(PreparedVault {
                        watched: matches!(update, Ok(true)),
                        watch_warning: update
                            .err()
                            .map(|error| rustidian::watcher::describe(&error)),
                        vault,
                        tree,
                        files,
                        monitoring: Some(Monitoring {
                            watcher,
                            events,
                            overflow,
                        }),
                    })
                };
                match prepare() {
                    Ok(prepared) => {
                        if cancelled.load(Ordering::Relaxed) {
                            return;
                        }
                        let _ = sender.send(Ok(prepared));
                        ctx.request_repaint();
                    }
                    Err(error) => {
                        let _ = sender.send(Err(error));
                        ctx.request_repaint();
                    }
                }
            });
        if let Err(error) = spawned {
            self.loading = None;
            self.loading_root = None;
            self.error = Some(format!(
                "Não foi possível iniciar a indexação do cofre: {error}"
            ));
        }
    }

    fn background(&mut self, ctx: &egui::Context) {
        crate::ui_probe::metric(
            ctx,
            "vault-loading",
            f32::from(u8::from(self.loading_root.is_some())),
        );
        crate::ui_probe::metric(
            ctx,
            "vault-indexing",
            f32::from(u8::from(self.loading.is_some())),
        );
        let finished = self.autosave.finished();
        self.commit_saves(finished);
        self.poll_rename();
        // Durante o renomear os avisos do disco esperam: aplicados depois, sobre o índice novo.
        let renaming = self.renaming();
        if self.watch_overflow.swap(false, Ordering::Relaxed) {
            self.refresh_required = true;
            self.refresh_due = Some(Instant::now() + Duration::from_millis(150));
            self.conflict.check = true;
        }
        let mut renamed = Vec::new();
        if !renaming && let Some(events) = &self.watch_events {
            for _ in 0..256 {
                let Ok(event) = events.try_recv() else {
                    break;
                };
                match event {
                    Ok(event)
                        if (event.kind.is_modify()
                            || event.kind.is_create()
                            || event.kind.is_remove())
                            && self.vault.as_ref().is_some_and(|vault| {
                                event.paths.iter().any(|path| {
                                    path.strip_prefix(&vault.root).is_ok_and(|relative| {
                                        !rustidian::vault::is_watch_noise(relative)
                                    })
                                })
                            })
                            && (matches!(
                                event.kind,
                                notify::EventKind::Create(notify::event::CreateKind::Folder)
                                    | notify::EventKind::Remove(notify::event::RemoveKind::Folder)
                                    | notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
                            ) || event.paths.iter().any(|p| {
                                p.is_dir()
                                    || rustidian::assets::is_image(p)
                                    || rustidian::vault::is_text_document(p)
                                    || rustidian::excalidraw::nome_de_desenho_puro(p)
                                    || p.extension().is_none()
                            })) =>
                    {
                        if let Some(vault) = &self.vault {
                            if matches!(
                                event.kind,
                                notify::EventKind::Modify(notify::event::ModifyKind::Name(
                                    notify::event::RenameMode::Both
                                ))
                            ) && let [from, to] = event.paths.as_slice()
                                && let (Ok(from), Ok(to)) =
                                    (from.strip_prefix(&vault.root), to.strip_prefix(&vault.root))
                                && from != to
                                && !rustidian::vault::is_watch_noise(from)
                                && !rustidian::vault::is_watch_noise(to)
                                && from
                                    .components()
                                    .chain(to.components())
                                    .all(|part| matches!(part, std::path::Component::Normal(_)))
                            {
                                renamed.push((from.to_owned(), to.to_owned()));
                            }
                            for path in &event.paths {
                                if let Ok(relative) = path.strip_prefix(&vault.root)
                                    && rustidian::vault::is_markdown(relative)
                                    && !rustidian::vault::is_watch_noise(relative)
                                {
                                    self.recovery_changed_paths.insert(relative.to_owned());
                                }
                            }
                        }
                        for path in event
                            .paths
                            .iter()
                            .filter(|path| rustidian::assets::is_image(path))
                        {
                            ctx.forget_image(&format!("file://{}", path.display()));
                        }
                        // An editor's temporary file says nothing about the vault; its real
                        // file has an event of its own.
                        let root = self.vault.as_ref().map(|vault| vault.root.clone());
                        self.refresh_paths
                            .extend(event.paths.into_iter().filter(|path| {
                                root.as_ref()
                                    .and_then(|root| path.strip_prefix(root).ok())
                                    .is_none_or(|relative| {
                                        !rustidian::vault::is_editor_temporary(relative)
                                    })
                            }));
                        self.refresh_due = Some(Instant::now() + Duration::from_millis(150));
                        self.conflict.check = true;
                    }
                    Err(error) => self.error = Some(rustidian::watcher::describe(&error)),
                    _ => {}
                }
            }
        }
        if !renamed.is_empty() {
            for (source, destination) in renamed {
                self.relocate_tabs(&source, &destination);
            }
            self.persist_session();
        }
        if !renaming
            && self.loading.is_none()
            && self.refresh_due.is_some_and(|due| Instant::now() >= due)
        {
            self.refresh_due = None;
            let paths = std::mem::take(&mut self.refresh_paths);
            let required = std::mem::take(&mut self.refresh_required);
            if let Some(root) = self.vault.as_ref().map(|vault| vault.root.clone())
                && (required || !paths.iter().all(|path| self.holds_known_text(path)))
                && (required || !self.refresh_edited_notes(&paths))
            {
                self.queue_index(root);
            }
        }
        let result = self
            .loading
            .as_ref()
            .filter(|_| !renaming || self.loading_root.is_some())
            .and_then(|loading| match loading.receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                    "A indexação do cofre foi interrompida. Tente abrir a pasta de novo.".into(),
                )),
            });
        if let Some(result) = result {
            self.loading = None;
            match result {
                Ok(prepared) => {
                    let PreparedVault {
                        mut vault,
                        tree,
                        files,
                        monitoring,
                        watched,
                        watch_warning,
                    } = prepared;
                    if let Some(Monitoring {
                        watcher,
                        events,
                        overflow,
                    }) = monitoring
                    {
                        self.watcher = watcher;
                        self.watch_events = Some(events);
                        self.watch_overflow = overflow;
                    }
                    if let Some(warning) = watch_warning {
                        self.error = Some(warning);
                    }
                    let opening = self.loading_root.take().is_some();
                    if opening {
                        self.graph.reset();
                    } else {
                        self.graph.invalidate();
                    }
                    if opening {
                        self.file_move = Default::default();
                        self.replace = Default::default();
                        self.tarefas = Default::default();
                        self.page_preview.close();
                        self.closed_tabs.clear();
                        let app_json = rustidian::paths::read_obsidian::<serde_json::Value>(
                            &vault.root,
                            "app.json",
                        )
                        .unwrap_or_else(|error| {
                            self.error = Some(error);
                            Default::default()
                        });
                        let flag = |name: &str| {
                            app_json
                                .get(name)
                                .and_then(|value| value.as_bool())
                                .unwrap_or(false)
                        };
                        self.always_update_links = flag("alwaysUpdateLinks");
                        preview::set_strict_line_breaks(ctx, flag("strictLineBreaks"));
                        rustidian::export::set_strict_line_breaks(flag("strictLineBreaks"));
                        self.workspace_manager.open = false;
                        self.recovery_manager = Default::default();
                        self.escritor = Default::default();
                        self.historico = None;
                        self.historico_ui = Default::default();
                        self.recovery_changed_paths.clear();
                        self.recovery_index_paths.clear();
                        self.recovery_saved.clear();
                        self.recovery_config = rustidian::recovery::Config::from_obsidian(
                            &vault.root,
                        )
                        .unwrap_or_else(|error| {
                            self.error = Some(error);
                            Default::default()
                        });
                        self.sidebar_widths = [300.0, 234.0];
                        self.restore_sidebars = [true; 2];
                        self.bookmarks = Default::default();
                        self.right_tab = 0;
                        self.ui_zoom = 1.0;
                        let appearance = rustidian::paths::read_obsidian::<serde_json::Value>(
                            &vault.root,
                            "appearance.json",
                        )
                        .unwrap_or_else(|error| {
                            self.error = Some(error);
                            Default::default()
                        });
                        self.fonts = theme::fonts::Fonts::from_obsidian(&appearance);
                        self.document_font_size = appearance
                            .get("baseFontSize")
                            .and_then(serde_json::Value::as_u64)
                            .map_or(theme::DEFAULT_DOCUMENT_FONT_SIZE, |size| {
                                size.clamp(10, 30) as u8
                            });
                        self.editor_preferences = Default::default();
                        self.autosave_enabled = true;
                        // Cada cofre pergunta de novo até a sessão dele dizer o contrário.
                        self.confirm_trash = true;
                        ctx.set_zoom_factor(1.0);
                        crate::file_tree::clear_clipboard(ctx);
                        self.show_bookmarks = false;
                        self.sort_descending = false;
                        self.collapse_epoch = 0;
                        self.reveal_folder = None;
                        self.reset_tree_scroll = true;
                        let (note_aids, import_errors) =
                            rustidian::note_aids::Config::from_obsidian_partial(&vault.root);
                        self.note_aids = note_aids;
                        if !import_errors.is_empty() {
                            self.error = Some(import_errors.join("\n"));
                        }
                        let first = vault
                            .notes
                            .iter()
                            .find(|n| n.path == Path::new("Home.md"))
                            .or_else(|| vault.notes.first())
                            .map(|n| n.path.clone());
                        self.tabs.clear();
                        self.card_tabs.clear();
                        // Nada do quadro do cofre antigo se grava no novo.
                        self.canvases.largar_edicoes(None);
                        self.active = 0;
                        self.search.clear();
                        self.refresh_due = None;
                        self.refresh_paths.clear();
                        self.refresh_required = false;
                        self.doubtful_missing.clear();
                        self.tree = tree;
                        self.files = files;
                        self.search_cache.invalidate();
                        eprintln!(
                            "vault={} notes={} index_us={} warnings={}",
                            vault.root.display(),
                            vault.notes.len(),
                            vault.index_time.as_micros(),
                            vault.warnings.len()
                        );
                        // A file opened from outside (an agent, `op`) names its folder only to
                        // read it; that folder is not a vault Masih chose.
                        if self.startup_document.is_none()
                            && let Err(error) = self.vault_manager.remember(&vault.root)
                        {
                            self.error = Some(error);
                        }
                        self.vault = Some(vault);
                        self.vault_manager.close();
                        let restored = self.restore_session(ctx);
                        self.missing_fonts = theme::set_fonts(ctx, &self.fonts);
                        if !restored && let Some(path) = first {
                            self.open_note(&path);
                        }
                        if self.startup_document.is_none() && self.startup_uri.is_none() {
                            self.open_startup_note();
                        }
                        if let Some(path) = self.startup_document.take() {
                            self.open_note_at(&path, true);
                        }
                        if let Some(uri) = self.startup_uri.take() {
                            self.open_app_uri(&uri, true);
                        }
                    } else {
                        // The new index starts without guests: those with a tab open stay.
                        if let Some(previous) = &self.vault {
                            vault.keep_guests(previous, |path| {
                                self.tabs.iter().any(|tab| tab.document.path == path)
                            });
                        }
                        // Indexing already read these saved bytes off the UI thread.
                        // Capture changed files even when they have no editor tab.
                        for note in &vault.notes {
                            if self.recovery_index_paths.remove(&note.path)
                                && !historico_ui::aba_ja_tem_o_texto(
                                    &self.tabs,
                                    &self.card_tabs,
                                    &note.path,
                                    &note.text,
                                )
                            {
                                self.recovery_saved
                                    .insert(note.path.clone(), note.text.clone());
                            }
                        }
                        self.recovery_index_paths.clear();
                        for tab in &mut self.tabs {
                            if !tab.document.dirty() && !tab.document.is_blank() {
                                match vault.open_document(&tab.document.path) {
                                    Ok(document) if document.text != tab.document.text => {
                                        crate::editor_ui::clear_document_history(
                                            &self.ctx,
                                            &vault.root,
                                            &document.path,
                                        );
                                        tab.replace(document)
                                    }
                                    Err(error) => self.error = Some(error),
                                    _ => {}
                                }
                            }
                        }
                        let (mut tree, mut files) = (tree, files);
                        let mut renamed_notes = Vec::new();
                        // A scan that came up short must not drop a note: what it missed is
                        // checked again at the next one, and a note that merely moved follows.
                        if let Some(previous) = &self.vault {
                            let reconciled = vault.reconcile(previous, &mut self.doubtful_missing);
                            if reconciled.changed {
                                tree = Tree::from_vault(&vault);
                                files = listagem::Files::from_vault(&vault);
                            }
                            if reconciled.recheck {
                                self.refresh_required = true;
                                self.refresh_due =
                                    Some(Instant::now() + Duration::from_millis(400));
                            }
                            renamed_notes = reconciled.renamed;
                        }
                        self.tree = tree;
                        self.files = files;
                        self.search_cache.invalidate();
                        self.vault = Some(vault);
                        if !renamed_notes.is_empty() {
                            for (source, destination) in renamed_notes {
                                self.relocate_tabs(&source, &destination);
                            }
                            self.persist_session();
                        }
                    }
                    // O índice das tarefas com data é refeito a partir deste cofre.
                    self.tarefas.invalidate();
                    if let Some(vault) = &self.vault {
                        // Só na abertura: uma releitura de fundo (watcher, sync) não pode apagar
                        // o aviso que o usuário acabou de receber no rodapé.
                        if opening {
                            self.status =
                                rustidian::i18n::contagem(vault.notes.len(), "nota", "notas");
                        }
                        if !vault.warnings.is_empty() {
                            self.error = Some(format!(
                                "Alguns arquivos não puderam ser indexados: {}",
                                vault.warnings.join("; ")
                            ));
                        }
                    }
                    if watched {
                        // Catch changes between the scan and completed registration once;
                        // the follow-up scan reuses these watches.
                        self.refresh_required = true;
                        self.refresh_due = Some(Instant::now() + Duration::from_millis(150));
                    }
                    self.cache = CommonMarkCache::default();
                }
                Err(error) => {
                    self.recovery_changed_paths
                        .extend(self.recovery_index_paths.drain());
                    self.loading_root = None;
                    self.startup_document = None;
                    self.startup_uri = None;
                    if self.vault_manager.open {
                        self.vault_manager.show_error(error.clone());
                    }
                    self.error = Some(error);
                }
            }
        }
        self.tend_card_tabs();
        // O arquivo de uma aba suja mudou fora do app? A conferência espera a releitura assentar.
        if self.conflict.check && self.refresh_due.is_none() {
            self.conflict.check = self.detect_conflicts();
        }
        let mut saves = Vec::new();
        for (index, tab) in self.tabs.iter().enumerate() {
            if self.autosave_enabled
                && self.loading_root.is_none()
                && !self.open_picker.active()
                && tab.document.dirty()
                && !tab.autosave_failed
                && !self.has_conflict(tab.id())
                && !self.rename_locked(&tab.document.path)
                && !self.autosave.busy(tab.id())
                && let Some(edited) = tab.edited_at
            {
                let remaining = Duration::from_millis(600).saturating_sub(edited.elapsed());
                if remaining.is_zero() && self.pending.is_none() {
                    saves.push(index);
                } else {
                    ctx.request_repaint_after(remaining.max(Duration::from_millis(20)));
                }
            }
        }
        for index in saves {
            self.autosave(index);
        }
        let mut card_saves = Vec::new();
        for (index, tab) in self.card_tabs.iter().enumerate() {
            if self.autosave_enabled
                && self.loading_root.is_none()
                && !self.open_picker.active()
                && tab.document.dirty()
                && !tab.autosave_failed
                && !self.rename_locked(&tab.document.path)
                && !self.autosave.busy(tab.id())
                && let Some(edited) = tab.edited_at
            {
                let remaining = Duration::from_millis(600).saturating_sub(edited.elapsed());
                if remaining.is_zero() && self.pending.is_none() {
                    card_saves.push(index);
                } else {
                    ctx.request_repaint_after(remaining.max(Duration::from_millis(20)));
                }
            }
        }
        for index in card_saves {
            self.autosave_card(index);
        }
        // A running index wakes the window when it ends; repainting until then
        // would redraw an unchanged window every frame.
        if let Some(due) = self.refresh_due
            && self.loading.is_none()
        {
            ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
        }
        self.sync_tick(ctx);
        self.historico_tick(ctx);
        self.tasks_tick(ctx);
    }

    /// As tarefas com data: lê o que estiver pendente e, ligado o aviso, manda o do dia.
    fn tasks_tick(&mut self, ctx: &egui::Context) {
        if self.loading.is_some() || self.loading_root.is_some() {
            return;
        }
        let Some(vault) = &self.vault else {
            return;
        };
        self.tarefas.refresh(vault);
        if self.editor_preferences.notify_tasks {
            if let Some(text) = self.tarefas.due_notice() {
                crate::tasks_ui::send_notice(&text);
                self.tarefas.notices.push(text);
            }
            // O dia pode virar com o app aberto: confere de novo daqui a pouco.
            ctx.request_repaint_after(Duration::from_secs(60));
        }
    }

    /// Notes edited outside Rustidian, and nothing else, are re-read in place: only their entries
    /// change, with no scan of the vault. `false` when something else changed (a new, removed or
    /// renamed file, a folder, too many files) and the vault needs its full index.
    fn refresh_edited_notes(&mut self, paths: &std::collections::HashSet<PathBuf>) -> bool {
        const MOST_NOTES: usize = 32;
        let Some(vault) = &mut self.vault else {
            return false;
        };
        let mut relative = Vec::new();
        for path in paths {
            let Ok(path) = path.strip_prefix(&vault.root) else {
                return false;
            };
            if !rustidian::vault::is_watch_noise(path) {
                relative.push(path.to_owned());
            }
        }
        if relative.len() > MOST_NOTES {
            return false;
        }
        let Some(changed) = vault.refresh_changed(&relative) else {
            return false;
        };
        // What the full index does on swapping the vault in, for these notes.
        self.recovery_index_paths
            .extend(self.recovery_changed_paths.drain());
        for path in std::mem::take(&mut self.recovery_index_paths) {
            if let Some(note) = vault.note(&path)
                && !historico_ui::aba_ja_tem_o_texto(&self.tabs, &self.card_tabs, &path, &note.text)
            {
                self.recovery_saved.insert(path, note.text.clone());
            }
        }
        for tab in self.tabs.iter_mut().chain(self.card_tabs.iter_mut()) {
            if changed.contains(&tab.document.path)
                && !tab.document.dirty()
                && !tab.document.is_blank()
            {
                match vault.open_document(&tab.document.path) {
                    Ok(document) if document.text != tab.document.text => {
                        // O que veio de fora (outro programa ou outro aparelho) não se desfaz com
                        // Ctrl+Z: ele levaria embora a mudança e a sincronização a espalharia.
                        crate::editor_ui::clear_document_history(
                            &self.ctx,
                            &vault.root,
                            &document.path,
                        );
                        tab.replace(document)
                    }
                    Err(error) => self.error = Some(error),
                    _ => {}
                }
            }
        }
        if !changed.is_empty() {
            self.tarefas.note_changed(changed.iter().cloned());
            self.graph.invalidate();
            self.search_cache.invalidate();
            self.cache = CommonMarkCache::default();
        }
        true
    }

    /// Whether a file the watcher reported holds what Rustidian already has
    /// for it, as after its own save; anything else needs a re-index.
    fn holds_known_text(&self, path: &Path) -> bool {
        let Some(vault) = &self.vault else {
            return false;
        };
        let Ok(relative) = path.strip_prefix(&vault.root) else {
            return false;
        };
        let saved = self
            .tabs
            .iter()
            .find(|tab| tab.document.path == relative)
            .and_then(|tab| tab.document.saved_text());
        vault.holds_known_text(relative, saved)
    }

    fn open_recovery(&mut self, current_file: bool) {
        if let (Some(historico), Some(vault)) = (&self.historico, &self.vault) {
            let path = current_file
                .then(|| {
                    self.tabs
                        .get(self.active)
                        .filter(|tab| {
                            tab.view != View::Graph
                                && tab.document.path.is_relative()
                                && rustidian::vault::is_markdown(&tab.document.path)
                        })
                        .map(|tab| tab.document.path.clone())
                })
                .flatten();
            self.dialog = None;
            self.editor.focus = false;
            self.recovery_manager
                .open(historico.leitor(), vault, path, &self.ctx);
        }
    }

    /// H3/H4: a nota aberta (caminho no cofre e texto de agora), se der para usar o histórico.
    fn escritor_alvo(&mut self) -> Option<(PathBuf, String)> {
        let tab = self.tabs.get(self.active).filter(|tab| {
            tab.view != View::Graph
                && tab.document.path.is_relative()
                && rustidian::vault::is_markdown(&tab.document.path)
        });
        let alvo = tab.map(|tab| (tab.document.path.clone(), tab.document.text.clone()));
        if alvo.is_none() || self.historico.is_none() {
            self.error = Some("Abra primeiro uma nota Markdown de um cofre.".into());
            return None;
        }
        alvo
    }

    /// O painel de tarefas só abre com um cofre aberto.
    fn show_tasks_panel(&mut self) {
        if self.vault.is_some() {
            self.tarefas.open_panel();
        }
    }

    fn open_undo_branches(&mut self) {
        let Some((nota, _)) = self.escritor_alvo() else {
            return;
        };
        if let Some(historico) = &self.historico {
            self.dialog = None;
            self.editor.focus = false;
            self.escritor.abrir_galhos(historico, nota);
        }
    }

    fn open_find_erased(&mut self) {
        let Some((nota, texto)) = self.escritor_alvo() else {
            return;
        };
        if let Some(historico) = &self.historico {
            self.dialog = None;
            self.editor.focus = false;
            self.escritor.abrir_apagados(historico, nota, &texto);
        }
    }

    fn open_passage_history(&mut self) {
        let Some((nota, texto)) = self.escritor_alvo() else {
            return;
        };
        let faixa = self
            .tabs
            .get(self.active)
            .and_then(|tab| self.editor.selected_chars(tab));
        let Some(faixa) = faixa else {
            self.error =
                Some("Selecione primeiro o trecho da nota que você quer investigar.".into());
            return;
        };
        if let Some(historico) = &self.historico {
            self.dialog = None;
            self.editor.focus = false;
            self.escritor.abrir_trecho(historico, nota, &texto, faixa);
        }
    }

    /// O diálogo de H3/H4 e o que ele pediu ao editor. Tudo entra como edição normal da nota:
    /// o Ctrl+Z desfaz, o autosave grava e a árvore do desfazer registra.
    fn show_escritor(&mut self, ctx: &egui::Context) {
        let acao = self.escritor.show(ctx);
        if let Some((nota, no)) = self.escritor.galho_pedido()
            && let Some(historico) = &self.historico
        {
            match historico.ir_para_galho(&nota, no) {
                Ok(rx) => self.escritor.esperar_galho(rx),
                Err(erro) => self.escritor.erro(erro),
            }
        }
        let Some(acao) = acao else {
            if !self.escritor.open {
                self.focus_editor();
            }
            return;
        };
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if self.rename_locked(&tab.document.path) {
            self.refuse_while_renaming();
            return;
        }
        match acao {
            escritor_ui::Acao::IrPara { nota, texto } => {
                if tab.document.path != nota {
                    self.error = Some("A nota mudou: abra os galhos de novo.".into());
                } else {
                    let atual = tab.document.text.clone();
                    let (comeco, fim_antigo, meio) = menor_troca(&atual, &texto);
                    if fim_antigo > comeco || !meio.is_empty() {
                        self.editor.replace_chars(tab, comeco..fim_antigo, meio);
                    }
                    self.status = "Nota levada ao galho escolhido (Ctrl+Z desfaz)".into();
                }
            }
            escritor_ui::Acao::Reinserir(texto) => {
                self.editor.insert_text(tab, texto);
                self.status = "Trecho reinserido".into();
            }
            escritor_ui::Acao::TrocarSelecao {
                faixa,
                esperado,
                texto,
            } => {
                let igual = tab
                    .document
                    .text
                    .chars()
                    .skip(faixa.start)
                    .take(faixa.len());
                if igual.eq(esperado.chars()) {
                    self.editor.replace_chars(tab, faixa, texto);
                    self.status = "Seleção trocada pela versão escolhida".into();
                } else {
                    self.error =
                        Some("A seleção mudou: abra o histórico do trecho de novo.".into());
                }
            }
        }
        self.focus_editor();
    }

    fn restore_snapshot(&mut self, request: crate::recovery_ui::Restore) {
        self.settle_saves();
        let result = match (&self.historico, &mut self.vault) {
            (Some(historico), Some(vault)) => rustidian::historico_fundo::restaurar(
                historico,
                vault,
                &request.expected,
                &request.text,
            ),
            _ => Err("Abra um cofre primeiro.".into()),
        };
        match result {
            Ok(document) => {
                let mut found = false;
                for tab in &mut self.tabs {
                    if tab.document.path == document.path {
                        tab.replace(document.clone());
                        found = true;
                    }
                }
                if !found {
                    self.tabs.push(Tab::new(document.clone()));
                    self.active = self.tabs.len() - 1;
                }
                if let Some(vault) = &self.vault {
                    self.tree = Tree::from_vault(vault);
                    self.files = listagem::Files::from_vault(vault);
                }
                self.cache = Default::default();
                self.search_cache.invalidate();
                self.recovery_manager.restored(document, &self.ctx);
                self.status = "Nota restaurada. A versão de antes continua no histórico.".into();
                self.focus_editor();
                self.error = None;
                self.ctx.request_repaint();
            }
            Err(error) => {
                self.recovery_manager.error(error.clone());
                self.error = Some(error);
            }
        }
    }

    fn open_note(&mut self, path: &Path) {
        self.open_note_at(path, false);
    }

    /// "Abrir uma nota" nas preferências: ela vem para a frente numa aba própria, e as abas da
    /// sessão continuam abertas. Se a nota não existe, fica o que a sessão deixou, com um aviso.
    fn open_startup_note(&mut self) {
        let Some(name) = self
            .editor_preferences
            .startup_note
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
        else {
            return;
        };
        let Some(vault) = &self.vault else {
            return;
        };
        let typed = PathBuf::from(name.trim_start_matches(['/', '\\']));
        let markdown = rustidian::paths::markdown_name(&typed);
        let found = [typed, markdown]
            .into_iter()
            .find(|path| vault.note(path).is_some() || vault.attachments.contains(path))
            .or_else(|| vault.resolve_destination(Path::new(""), &name));
        let Some(path) = found else {
            self.error =
                Some(rustidian::i18n::t("The startup note was not found: {}").replace("{}", &name));
            return;
        };
        // As abas da sessão continuam abertas: a nota de abertura só vem para a frente
        // (ativa a aba que já a mostra, ou abre uma nova).
        self.open_note_at(&path, true);
    }

    /// O cursor vai para o título (`#` a `######`) anterior ou seguinte à linha em que está.
    fn go_to_heading(&mut self, ctx: &egui::Context, next: bool) {
        if !self.editable_note() {
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let caret = ctx
            .data(|data| data.get_temp::<egui::Id>(egui::Id::unique(("note-caret", tab.id()))))
            .and_then(|id| egui::widgets::text_edit::TextEditState::load(ctx, id))
            .and_then(|state| state.cursor.char_range())
            .map_or(0, |range| range.primary.index.0);
        let found = heading_near(&tab.document.text, caret, next);
        match found {
            Some(character) => {
                self.editor.jump = Some(character);
                self.focus_editor();
            }
            None => {
                self.status = rustidian::i18n::t(if next {
                    "There is no next heading"
                } else {
                    "There is no previous heading"
                })
                .to_owned();
            }
        }
    }

    fn open_note_at(&mut self, path: &Path, new_tab: bool) {
        let new_tab = new_tab
            || self.tabs.get(self.active).is_some_and(|tab| {
                // Aba fixada, ou aba que o outro painel também mostra: abrir outra nota não a
                // troca no lugar (o outro painel perderia a nota dele).
                (tab.pinned || self.panes.shown_in(tab.id()) > 1) && tab.document.path != path
            });
        if !new_tab
            && self
                .tabs
                .get(self.active)
                .is_some_and(|t| t.document.path == path)
        {
            self.tabs[self.active].show_document();
            self.focus_editor();
            return;
        }
        // Uma nota já aberta mostra a aba dela, nunca uma cópia do texto em outra aba. A aba
        // atual não muda de nota, então também não precisa ser gravada antes.
        if let Some(index) = self.tabs.iter().position(|t| t.document.path == path) {
            self.active = index;
            self.tabs[index].show_document();
            self.focus_editor();
            return;
        }
        if !new_tab
            && self
                .tabs
                .get(self.active)
                .is_some_and(|t| t.document.dirty())
            && !self.save(self.active)
        {
            return;
        }
        let Some(vault) = &self.vault else {
            return;
        };
        match vault.open_document(path) {
            Ok(document) => {
                if new_tab || self.tabs.is_empty() {
                    let mut tab = Tab::new(document);
                    self.editor_preferences.apply(&mut tab);
                    tab.open_drawing_view();
                    self.tabs.push(tab);
                    self.active = self.tabs.len() - 1;
                } else if let Err(error) = self.tabs[self.active].open(document) {
                    self.error = Some(error.into());
                }
                self.cache = CommonMarkCache::default();
                self.find = Default::default();
                self.focus_editor();
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn navigate(&mut self, back: bool) {
        if back && self.view() == View::Graph && !self.tabs[self.active].document.is_blank() {
            self.tabs[self.active].show_document();
            self.focus_editor();
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let mut history = tab.history.clone();
        let path = if back {
            history.back()
        } else {
            history.forward()
        };
        let Some(path) = path else {
            return;
        };
        // Como em `open_note_at`: uma nota já aberta mostra a aba dela. O histórico das duas
        // abas fica como está, e a posição de cada uma continua a valer para o que ela mostra.
        let active = self.active;
        if let Some(index) = self
            .tabs
            .iter()
            .enumerate()
            .position(|(index, tab)| index != active && tab.document.path == path)
        {
            self.active = index;
            self.tabs[index].show_document();
            self.focus_editor();
            return;
        }
        if self.tabs[active].document.dirty() && !self.save(active) {
            return;
        }
        let Some(vault) = &self.vault else {
            return;
        };
        match vault.open_document(&path) {
            Ok(document) => {
                let tab = &mut self.tabs[active];
                tab.replace(document);
                tab.show_document();
                tab.history = history;
                self.cache = CommonMarkCache::default();
                self.focus_editor();
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn follow_link(&mut self, target: &str) {
        let Some(from) = self
            .tabs
            .get(self.active)
            .map(|tab| tab.document.path.clone())
        else {
            return;
        };
        self.follow_link_from(&from, target);
    }

    fn follow_link_from(&mut self, from: &Path, target: &str) {
        self.page_preview.close();
        if rustidian::uri::is_app_uri(target) {
            self.open_app_uri(target, false);
            return;
        }
        // `C:\…` não é esquema de URL: um arquivo do cofre abre como nota; o de fora segue como
        // qualquer endereço, abaixo.
        if let Some((path, heading)) = self.note_at_drive_path(target) {
            self.open_linked_file(&path, heading.as_deref(), false);
            return;
        }
        let uri = target.split_once(':').is_some_and(|(scheme, _)| {
            let mut characters = scheme.chars();
            characters
                .next()
                .is_some_and(|character| character.is_ascii_alphabetic())
                && characters.all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
                })
        });
        if uri {
            let local = target
                .strip_prefix("file://")
                .and_then(rustidian::paths::decode)
                .map(PathBuf::from)
                .filter(|path| path.is_file() && rustidian::vault::is_text_document(path));
            if let Some(file) = local {
                self.open_guest_tab(&file);
            } else {
                self.ctx.open_url(egui::OpenUrl::new_tab(target));
            }
            return;
        }
        if let Some(file) = self
            .vault
            .as_ref()
            .and_then(|vault| vault.external_file(from, target))
            .filter(|file| rustidian::vault::is_text_document(file))
        {
            self.open_guest_tab(&file);
            self.jump_to_link_fragment(target);
            return;
        }
        if let Some(uri) = self
            .vault
            .as_ref()
            .and_then(|vault| vault.external_file_uri(from, target))
        {
            self.ctx.open_url(egui::OpenUrl::new_tab(uri));
            return;
        }
        let other_pane = self.split_gesture
            || self
                .ctx
                .input(|input| input.modifiers.command && input.modifiers.alt);
        let new_tab = other_pane
            || self.new_tab_gesture
            || self.tabs.get(self.active).is_some_and(|tab| tab.pinned)
            || self.ctx.input(|input| {
                input.modifiers.command || input.pointer.button_clicked(egui::PointerButton::Middle)
            });
        if !new_tab
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| tab.document.dirty())
            && !self.save(self.active)
        {
            return;
        }
        // Link que não resolve para nota nenhuma, com a data do formato da diária: cria a diária
        // daquele dia (com o modelo) em vez do link quebrado comum.
        if let Some(date) = self
            .vault
            .as_ref()
            .filter(|vault| vault.resolve_destination(from, target).is_none())
            .and_then(|vault| self.note_aids.daily_link_date(vault, target))
        {
            self.open_created_note(
                move |config, vault, now| {
                    let now = rustidian::note_aids::on_date(now, date)
                        .ok_or("A data do link não existe neste calendário.")?;
                    config.create_daily(vault, now)
                },
                new_tab,
                other_pane,
            );
            if self.error.is_none() {
                self.jump_to_link_fragment(target);
            }
            return;
        }
        let result = self
            .vault
            .as_mut()
            .map(|vault| vault.open_link(from, target));
        match result {
            Some(Ok(document)) => {
                if let Some(vault) = &self.vault {
                    self.tree = Tree::from_vault(vault);
                    self.files = listagem::Files::from_vault(vault);
                    self.search_cache.invalidate();
                }
                if other_pane {
                    self.open_note_in_other_pane(
                        &document.path,
                        rustidian::panes::Orientation::Side,
                    );
                } else {
                    self.open_note_at(&document.path, new_tab);
                }
                self.jump_to_link_fragment(target);
            }
            Some(Err(error)) => self.error = Some(error),
            None => {}
        }
    }

    /// O caminho no cofre do arquivo que um endereço absoluto nomeia. O de fora do cofre nem é
    /// consultado no disco, e um atalho que saia do cofre não passa.
    fn vault_file_at(&self, address: &str) -> Option<PathBuf> {
        let root = &self.vault.as_ref()?.root;
        let real_root = root.canonicalize().ok()?;
        let relative = rustidian::uri::inside(root, address)
            .or_else(|| rustidian::uri::inside(&real_root, address))?;
        // O nome como está no disco (maiúsculas inclusive).
        let file = real_root.join(relative).canonicalize().ok()?;
        if !file.is_file() {
            return None;
        }
        file.strip_prefix(&real_root).ok().map(Path::to_owned)
    }

    /// A nota (ou imagem do cofre) que um link com letra de unidade nomeia, e o título pedido.
    fn note_at_drive_path(&self, target: &str) -> Option<(PathBuf, Option<String>)> {
        let target = target.split('|').next()?.trim();
        let decoded = rustidian::paths::decode(target);
        [Some(target), decoded.as_deref()]
            .into_iter()
            .flatten()
            .filter(|text| rustidian::uri::is_drive_path(text))
            .find_map(|text| {
                let (file, heading) = rustidian::uri::split_heading(text);
                let path = self.vault_file_at(file)?;
                let known = rustidian::vault::is_text_document(&path)
                    || self
                        .vault
                        .as_ref()
                        .is_some_and(|vault| vault.attachments.contains(&path));
                let heading = heading.map(|heading| {
                    rustidian::paths::decode(heading).unwrap_or_else(|| heading.to_owned())
                });
                known.then_some((path, heading))
            })
    }

    /// Abre um arquivo do cofre pedido por um link, na aba ou no painel que o gesto pede.
    /// `at_start`: o link veio da linha de comando e não troca a aba que a sessão restaurou.
    fn open_linked_file(&mut self, path: &Path, heading: Option<&str>, at_start: bool) {
        let other_pane = !at_start
            && (self.split_gesture
                || self
                    .ctx
                    .input(|input| input.modifiers.command && input.modifiers.alt));
        let new_tab = at_start
            || other_pane
            || self.new_tab_gesture
            || self.ctx.input(|input| {
                input.modifiers.command || input.pointer.button_clicked(egui::PointerButton::Middle)
            });
        if other_pane {
            self.open_note_in_other_pane(path, rustidian::panes::Orientation::Side);
        } else {
            self.open_note_at(path, new_tab);
        }
        if let Some(heading) = heading
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| tab.document.path == path)
        {
            self.jump_to_anchor(heading);
        }
    }

    /// `obsidian://open?…` e `rustidian://open?…` abrem aqui dentro: só abrem, nunca criam, e
    /// nunca saem do cofre aberto.
    fn open_app_uri(&mut self, uri: &str, at_start: bool) {
        use rustidian::i18n::t;
        use rustidian::uri::Target;
        let request = match rustidian::uri::parse(uri) {
            Ok(request) => request,
            Err(problem) => {
                self.error = Some(t(problem.message_key()).to_owned());
                return;
            }
        };
        let Some(vault) = &self.vault else {
            self.error = Some(t("Open a vault first.").to_owned());
            return;
        };
        let open_name = vault
            .root
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let other_vault = request
            .vault
            .as_deref()
            .filter(|name| name.to_lowercase() != open_name);
        let (asked, found) = match &request.target {
            // Um caminho absoluto já diz onde está; o nome do cofre não conta.
            Some(Target::Path(address)) => (address.as_str(), self.vault_file_at(address)),
            Some(Target::File(name)) if other_vault.is_none() => {
                // O caminho como o cofre o guarda (no Windows, com `\`).
                let exact = |path: PathBuf| {
                    vault.note(&path).map(|note| note.path.clone()).or_else(|| {
                        vault
                            .attachments
                            .iter()
                            .find(|known| **known == path)
                            .cloned()
                    })
                };
                let found = exact(PathBuf::from(name))
                    .or_else(|| exact(PathBuf::from(format!("{name}.md"))))
                    // `resolve_destination` corta em `#` e `|`: com eles, só o nome exato.
                    .or_else(|| {
                        (!name.contains(['#', '|']))
                            .then(|| vault.resolve_destination(Path::new(""), name))
                            .flatten()
                    });
                (name.as_str(), found)
            }
            _ => {
                if let Some(other) = other_vault {
                    self.error = Some(
                        t("This link is for the vault «{}», which is not the open one.")
                            .replace("{}", other),
                    );
                }
                return;
            }
        };
        match found {
            Some(path) => self.open_linked_file(&path, request.heading.as_deref(), at_start),
            None => {
                self.error = Some(
                    t("This link names a file that is not in the open vault: {}")
                        .replace("{}", asked),
                );
            }
        }
    }

    fn jump_to_link_fragment(&mut self, target: &str) {
        if let Some((_, fragment)) = target.split_once('#') {
            let fragment = fragment.split('|').next().unwrap_or(fragment);
            let decoded = rustidian::paths::decode(fragment);
            self.jump_to_anchor(decoded.as_deref().unwrap_or(fragment));
        }
    }

    fn jump_to_anchor(&mut self, fragment: &str) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if let Some(character) = rustidian::structure::find_anchor(&tab.document.text, fragment) {
            if self.view() == View::Read {
                self.pending_anchor = Some(fragment.into());
            } else {
                self.editor.jump = Some(character);
            }
        } else {
            self.error = Some(format!(
                "Não foi possível encontrar o título ou bloco: {fragment}"
            ));
        }
    }

    /// A aba cuja gravação falhou e que ainda tem texto a gravar (a ativa primeiro): o aviso de
    /// erro oferece "Tentar de novo" para ela. Os cartões do quadro e os demais caminhos de
    /// gravação ficam fora.
    fn aba_que_nao_gravou(&self) -> Option<usize> {
        let falhou = |tab: &Tab| {
            tab.autosave_failed
                && tab.document.dirty()
                && !tab.document.is_blank()
                && !tab.document.is_image()
        };
        if self.tabs.get(self.active).is_some_and(falhou) {
            return Some(self.active);
        }
        self.tabs.iter().position(falhou)
    }

    /// O caminho completo do arquivo da aba no disco, como o sistema o mostra.
    fn caminho_no_disco(&self, index: usize) -> String {
        let Some(tab) = self.tabs.get(index) else {
            return String::new();
        };
        let path = &tab.document.path;
        let full = match &self.vault {
            Some(vault) if path.is_relative() => vault.root.join(path),
            _ => path.clone(),
        };
        let text = full.display().to_string();
        // No Windows a raiz do cofre pode vir como `\\?\C:\...`.
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
    }

    fn save(&mut self, index: usize) -> bool {
        self.settle_saves();
        if self
            .tabs
            .get(index)
            .is_some_and(|tab| tab.view == View::Graph && !tab.document.dirty())
        {
            return true;
        }
        if self
            .tabs
            .get(index)
            .is_some_and(|tab| tab.document.is_image())
        {
            return true;
        }
        if self
            .tabs
            .get(index)
            .is_some_and(|tab| tab.document.is_blank())
        {
            self.create_note();
            return false;
        }
        // O disco mudou fora do app desde a última leitura: o aviso decide, nada é sobrescrito.
        if self.note_conflict(index) {
            return false;
        }
        if let (Some(vault), Some(tab)) = (&mut self.vault, self.tabs.get_mut(index)) {
            let before = vault.revision();
            match vault.save(&mut tab.document) {
                Ok(()) => {
                    self.saved(index, Some(before));
                    return true;
                }
                Err(error) => {
                    tab.autosave_failed = true;
                    // Mudou entre a conferência e a gravação: o aviso no lugar do erro cru.
                    if !self.note_conflict(index) {
                        self.error = Some(error);
                    }
                }
            }
        }
        false
    }

    /// Autosave writes notes that exist on disk on a background thread; a blank
    /// tab or new note takes `save`, which creates its file.
    fn autosave(&mut self, index: usize) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        if self.has_conflict(tab.id()) {
            return;
        }
        if tab.document.is_blank() || tab.document.saved_text().is_none() {
            self.save(index);
            return;
        }
        let Some(vault) = &self.vault else {
            return;
        };
        match vault.prepare_save(&tab.document) {
            Ok(save) => {
                let wake = self.ctx.clone();
                self.autosave
                    .submit(tab.id(), save, move || wake.request_repaint());
            }
            Err(error) => {
                self.tabs[index].autosave_failed = true;
                self.error = Some(error);
            }
        }
    }

    /// Finishes running autosaves. Anything that writes, moves or deletes notes,
    /// or asks whether edits are unsaved, calls this first.
    fn settle_saves(&mut self) {
        let finished = self.autosave.wait();
        self.commit_saves(finished);
    }

    fn commit_saves(&mut self, finished: Vec<rustidian::autosave::Done>) {
        for done in finished {
            // A tab that has since closed, moved or reloaded keeps its own saved
            // state; the file watcher re-indexes the written note.
            let Some(index) = self.tabs.iter().position(|tab| {
                tab.id() == done.tab
                    && tab.document.path == done.save.path
                    && tab.document.saved_text() == Some(done.save.original())
            }) else {
                // Um cartão aberto do quadro (H1) passa pelo mesmo caminho.
                if let Some(index) = self.card_tabs.iter().position(|tab| {
                    tab.id() == done.tab
                        && tab.document.path == done.save.path
                        && tab.document.saved_text() == Some(done.save.original())
                }) {
                    match (done.result, &mut self.vault) {
                        (Ok(()), Some(vault)) => {
                            let before = vault.revision();
                            vault.commit_save(&mut self.card_tabs[index].document, done.save.text);
                            self.card_saved(index, Some(before));
                        }
                        (Ok(()), None) => {}
                        (Err(error), _) => {
                            self.card_tabs[index].autosave_failed = true;
                            self.error = Some(error);
                        }
                    }
                }
                continue;
            };
            match (done.result, &mut self.vault) {
                (Ok(()), Some(vault)) => {
                    let before = vault.revision();
                    vault.commit_save(&mut self.tabs[index].document, done.save.text);
                    self.saved(index, Some(before));
                }
                (Ok(()), None) => {}
                (Err(error), _) => {
                    self.tabs[index].autosave_failed = true;
                    if !self.note_conflict(index) {
                        self.error = Some(error);
                    }
                }
            }
        }
    }

    /// What follows a note's bytes reaching the disk. `before` é a revisão do cofre antes de
    /// indexar o gravado; `None` quando mais coisas podem ter mudado junto.
    fn saved(&mut self, index: usize, before: Option<u64>) {
        let tab = &mut self.tabs[index];
        self.status = format!(
            "{} salvo",
            rustidian::paths::display_path(&tab.document.path)
        );
        // Text typed while an autosave was writing still needs its own save.
        if !tab.document.dirty() {
            tab.edited_at = None;
        }
        tab.autosave_failed = false;
        let path = tab.document.path.clone();
        self.refresh_clean_copies(index);
        self.after_note_saved_in(before.map(|before| (path.as_path(), before)));
    }

    /// Depois de gravar, as outras abas LIMPAS da mesma nota passam a mostrar o que foi gravado.
    /// Uma aba com edição pendente nunca é tocada.
    fn refresh_clean_copies(&mut self, saved: usize) {
        let source = &self.tabs[saved].document;
        if source.is_blank() || source.is_image() {
            return;
        }
        let copies: Vec<usize> = (0..self.tabs.len())
            .filter(|&index| {
                let other = &self.tabs[index].document;
                index != saved
                    && other.path == source.path
                    && !other.dirty()
                    && other.saved_text() != source.saved_text()
            })
            .collect();
        if copies.is_empty() {
            return;
        }
        // Se já se digitou mais na aba que gravou, o que foi para o disco é lido de lá.
        let written = if source.dirty() {
            let Some(Ok(document)) = self
                .vault
                .as_ref()
                .map(|vault| vault.open_document(&source.path))
            else {
                return;
            };
            document
        } else {
            source.clone()
        };
        for index in copies {
            self.tabs[index].replace(written.clone());
        }
        self.cache = CommonMarkCache::default();
    }

    /// Há um diálogo na tela que pode estar mostrando o erro da ação que a pessoa pediu.
    fn dialog_com_erro_aberto(&self) -> bool {
        self.dialog.is_some() || self.pending.is_some() || self.recovery_manager.active()
    }

    /// What follows bytes reaching the disk when more than one known note may have changed.
    fn after_note_saved(&mut self) {
        self.after_note_saved_in(None);
    }

    /// What follows any note's bytes reaching the disk (a tab's or a canvas card's). `note` é a
    /// nota gravada e a revisão do cofre antes dela.
    fn after_note_saved_in(&mut self, note: Option<(&Path, u64)>) {
        // Um diálogo aberto (o do histórico, o aviso de restaurar, os de nome e de pasta) mostra o
        // erro da própria ação: o salvamento de outra nota não pode apagá-lo.
        // O aviso de um texto de desenho que não gravou também fica (o Ctrl+S salva logo depois).
        if !self.dialog_com_erro_aberto() && !self.desenhos.tem_texto_pendente() {
            self.error = None;
        }
        if let Some(vault) = &self.vault {
            if !self.tree.is_current(vault) {
                self.tree = Tree::from_vault(vault);
                #[cfg(test)]
                {
                    self.listings_built += 1;
                }
            }
            if !self.files.is_current(vault) {
                self.files = listagem::Files::from_vault(vault);
                #[cfg(test)]
                {
                    self.listings_built += 1;
                }
            }
        }
        self.search_cache.invalidate();
        match (&self.vault, note) {
            (Some(vault), Some((path, before))) => self.graph.note_saved(vault, path, before),
            _ => self.graph.invalidate(),
        }
        self.sync.notify_saved();
    }

    /// Autosave of a note a canvas card is editing (no tab): the same background write.
    fn autosave_card(&mut self, index: usize) {
        let Some(tab) = self.card_tabs.get(index) else {
            return;
        };
        if tab.document.saved_text().is_none() {
            return;
        }
        let Some(vault) = &self.vault else {
            return;
        };
        match vault.prepare_save(&tab.document) {
            Ok(save) => {
                let wake = self.ctx.clone();
                self.autosave
                    .submit(tab.id(), save, move || wake.request_repaint());
            }
            Err(error) => {
                self.card_tabs[index].autosave_failed = true;
                self.error = Some(error);
            }
        }
    }

    /// What follows a canvas card's note reaching the disk.
    fn card_saved(&mut self, index: usize, before: Option<u64>) {
        let tab = &mut self.card_tabs[index];
        self.status = format!(
            "{} salvo",
            rustidian::paths::display_path(&tab.document.path)
        );
        if !tab.document.dirty() {
            tab.edited_at = None;
        }
        tab.autosave_failed = false;
        let path = tab.document.path.clone();
        self.after_note_saved_in(before.map(|before| (path.as_path(), before)));
    }

    /// Saves every note a canvas card edited and nobody saved yet, now.
    fn save_cards(&mut self) -> bool {
        for index in 0..self.card_tabs.len() {
            if !self.card_tabs[index].document.dirty() {
                continue;
            }
            let before = self.vault.as_ref().map(Vault::revision);
            let saved = match (&mut self.vault, self.card_tabs.get_mut(index)) {
                (Some(vault), Some(tab)) => vault.save(&mut tab.document),
                _ => continue,
            };
            match saved {
                Ok(()) => self.card_saved(index, before),
                Err(error) => {
                    self.card_tabs[index].autosave_failed = true;
                    self.error = Some(error);
                    return false;
                }
            }
        }
        true
    }

    /// Keeps one `Document` per note (H1). When a note a canvas card edits also has a tab, the
    /// tab takes over what the card holds (its unsaved edit included) and the card closes; a
    /// card nobody edits any more and that has nothing to save goes away.
    fn tend_card_tabs(&mut self) {
        if self.card_tabs.is_empty() {
            return;
        }
        let live: Vec<u64> = self.tabs.iter().map(Tab::id).collect();
        let editing = self.canvases.editing_notes(|id| live.contains(&id));
        let mut index = 0;
        while index < self.card_tabs.len() {
            let id = self.card_tabs[index].id();
            let busy = self.autosave.busy(id);
            let path = self.card_tabs[index].document.path.clone();
            if let Some(owner) = self
                .tabs
                .iter()
                .position(|tab| tab.document.path == path && !tab.document.is_blank())
            {
                let both_dirty =
                    self.card_tabs[index].document.dirty() && self.tabs[owner].document.dirty();
                if busy || both_dirty {
                    index += 1;
                    continue;
                }
                let card = self.card_tabs.remove(index);
                let tab = &mut self.tabs[owner];
                if card.document.dirty() || card.document.text != tab.document.text {
                    let dirty = card.document.dirty();
                    tab.replace(card.document);
                    if dirty {
                        tab.edited();
                    }
                    self.cache = CommonMarkCache::default();
                }
                continue;
            }
            let card = &self.card_tabs[index];
            let keep = busy || card.document.dirty() || editing.contains(&card.document.path);
            if keep {
                index += 1;
            } else {
                self.card_tabs.remove(index);
            }
        }
    }

    fn dirty(&mut self) -> bool {
        self.settle_saves();
        self.tabs.iter().any(|tab| tab.document.dirty())
            || self.card_tabs.iter().any(|tab| tab.document.dirty())
            || self.desenhos.tem_texto_pendente()
            || self.canvases.tem_edicao_pendente(&self.tabs)
    }

    fn new_tab(&mut self) {
        let mut tab = Tab::new(Document::blank());
        self.editor_preferences.apply(&mut tab);
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        self.editor.focus = false;
    }

    fn step_tab(&mut self, back: bool) {
        if !self.tabs.is_empty() {
            let delta = if back { self.tabs.len() - 1 } else { 1 };
            self.active = (self.active + delta) % self.tabs.len();
            self.focus_editor();
        }
    }

    fn toggle_pin(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.pinned = !tab.pinned;
        }
    }

    fn ask(&mut self, dialog: Dialog) {
        // Estes mudam o texto da aba: não abrem sobre uma que o renomear está reescrevendo.
        if matches!(
            dialog,
            Dialog::AddProperty | Dialog::InsertTable | Dialog::InsertTemplate
        ) && self.refuse_locked_tab()
        {
            return;
        }
        self.recent_only = false;
        self.dialog_skip_trash = false;
        self.template_source = (dialog == Dialog::InsertTemplate)
            .then(|| {
                self.tabs
                    .get(self.active)
                    .map(|tab| (tab.id(), tab.document.text.clone()))
            })
            .flatten();
        if dialog == Dialog::InsertTemplate {
            self.template_choices = self
                .vault
                .as_ref()
                .map(|vault| {
                    self.note_aids
                        .template_paths(vault)
                        .map(rustidian::search::FileMatcher::new)
                })
                .unwrap_or_else(|| Err("Abra um cofre primeiro.".into()));
        }
        if matches!(
            dialog,
            Dialog::SaveCopy | Dialog::AddProperty | Dialog::InsertTable
        ) && self.view() == View::Graph
        {
            return;
        }
        if matches!(
            dialog,
            Dialog::SaveCopy | Dialog::AddProperty | Dialog::InsertTable
        ) && self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.document.is_image())
        {
            self.error = Some("Escolha uma nota Markdown para esta ação.".into());
            return;
        }
        self.editor.focus = false;
        self.ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        self.dialog_path = None;
        self.dialog_input = match dialog {
            Dialog::RenameNote | Dialog::TrashNote => self
                .tabs
                .get(self.active)
                .map(|tab| tab.document.path.display().to_string())
                .unwrap_or_default(),
            Dialog::NewFolder => self
                .tabs
                .get(self.active)
                .and_then(|tab| tab.document.path.parent())
                .unwrap_or(Path::new(""))
                .join("Sem título")
                .display()
                .to_string(),
            Dialog::SaveCopy => self
                .tabs
                .get(self.active)
                .map(|tab| format!("{} copy.md", tab.document.title()))
                .unwrap_or_default(),
            Dialog::OpenVault => self
                .vault
                .as_ref()
                .map(|vault| vault.root.display().to_string())
                .unwrap_or_default(),
            Dialog::InsertTable => "3x3".into(),
            _ => String::new(),
        };
        self.dialog_selected = 0;
        self.dialog = Some(dialog);
        self.dialog_focus = true;
        self.dialog_select_name = dialog == Dialog::RenameNote;
    }

    fn dialog_shortcut(&mut self, ctx: &egui::Context, key: Key, dialog: Dialog) {
        let requested = ctx.input_mut(|input| {
            let trigger = input.events.iter().position(|event| matches!(event,
                egui::Event::Key { key: pressed_key, pressed: true, modifiers, .. }
                    if *pressed_key == key && modifiers.matches_logically(egui::Modifiers::COMMAND)
            ));
            if let Some(trigger) = trigger {
                // Escape before the opening shortcut dismisses the previous
                // dialog. An Escape after it still closes the new dialog.
                let mut index = 0;
                input.events.retain(|event| {
                    let earlier = index < trigger;
                    index += 1;
                    !(earlier
                        && matches!(event,
                            egui::Event::Key { key: Key::Escape, pressed: true, modifiers, .. }
                                if modifiers.matches_logically(egui::Modifiers::NONE)
                        ))
                });
            }
            input.consume_key(egui::Modifiers::COMMAND, key)
        });
        if requested {
            self.ask(dialog);
        }
    }

    fn ask_file(&mut self, dialog: Dialog, path: PathBuf) {
        if matches!(dialog, Dialog::RenameNote | Dialog::TrashNote) && self.refuse_while_renaming()
        {
            return;
        }
        self.ask(dialog);
        self.dialog_input = path.display().to_string();
        self.dialog_path = Some(path);
        if dialog == Dialog::TrashNote && !self.confirm_trash && self.submit_dialog(dialog) {
            self.dialog = None;
            self.focus_editor();
        }
    }

    /// Confirma e grava o campo de texto que ficou aberto num desenho. `todos`: também nos que
    /// estão na tela (salvar, fechar, sair).
    fn encerrar_desenhos(&mut self, todos: bool) {
        if todos {
            // O mesmo vale para o texto de cartão, grupo ou aresta aberto num quadro.
            self.canvases.confirmar_edicoes(&mut self.tabs);
        }
        let (sobras, erros) = self.desenhos.encerrar(&self.ctx, todos);
        if let Some(erro) = erros.into_iter().last() {
            self.error = Some(erro);
        }
        for sobra in sobras {
            self.gravar_sobra(sobra, "The drawing changed and the edit was not saved");
        }
    }

    /// O estado (câmera, desfazer, miniaturas) só fica para as abas que existem ou podem voltar.
    fn podar_quadros(&mut self) {
        let tabs = &self.tabs;
        let closed = &self.closed_tabs;
        self.canvases.podar(|id| {
            tabs.iter().any(|tab| tab.id() == id) || closed.iter().any(|(closed, _)| *closed == id)
        });
    }

    /// O texto que ficou num quadro que a aba deixou vai para o arquivo dele.
    fn recolher_quadros(&mut self) {
        let (sobras, perdidas) = self.canvases.recolher_orfas(&self.tabs);
        for sobra in sobras {
            self.gravar_sobra(sobra, "The board changed and the edit was not saved");
        }
        self.avisar_quadros(perdidas);
    }

    /// O que não dá para gravar vai no aviso, para não sumir calado. `true` se havia algo.
    fn avisar_quadros(&mut self, perdidas: Vec<crate::canvas_ui::Perdida>) -> bool {
        let Some(perdida) = perdidas.last() else {
            return false;
        };
        let onde = self.guardar_nao_gravado(
            perdidas
                .iter()
                .map(|perdida| (perdida.caminho.as_path(), perdida.texto.as_str())),
        );
        self.error = Some(format!(
            "{}: {} — «{}»{onde}",
            rustidian::i18n::t("The board changed and the edit was not saved"),
            perdida.caminho.display(),
            perdidas
                .iter()
                .map(|perdida| perdida.texto.as_str())
                .collect::<Vec<_>>()
                .join("» «")
        ));
        true
    }

    /// O texto que não pôde ser gravado vai também para um arquivo no estado do app: o aviso some
    /// com o próximo erro ou salvamento, o arquivo fica. Devolve o trecho do aviso que diz onde
    /// (vazio se nem isso deu para gravar).
    fn guardar_nao_gravado<'a>(
        &self,
        textos: impl IntoIterator<Item = (&'a Path, &'a str)>,
    ) -> String {
        let Some(arquivo) = self.vault.as_ref().and_then(|vault| {
            rustidian::paths::state_file(&vault.root, "texto-nao-gravado", "txt")
        }) else {
            return String::new();
        };
        let agora = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let blocos: String = textos
            .into_iter()
            .map(|(caminho, texto)| {
                format!("==== {agora} · {} ====\n{texto}\n\n", caminho.display())
            })
            .collect();
        // Sempre ao fim: um texto guardado antes nunca é apagado.
        let gravou = arquivo
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&arquivo)
            })
            .and_then(|mut file| std::io::Write::write_all(&mut file, blocos.as_bytes()));
        match gravou {
            Ok(()) => format!(
                " — {} {}",
                rustidian::i18n::t("The text was also saved in"),
                arquivo.display()
            ),
            Err(_) => String::new(),
        }
    }

    /// Um campo de texto pendente nunca fica fora de vista: se a gravação o recusou e a aba
    /// passou a outra coisa (um link, o explorador, o histórico, o Markdown), o desenho volta à
    /// frente, com o campo e o aviso.
    fn mostrar_campo_oculto(&mut self) {
        let tabs = &self.tabs;
        let Some(estado) = self.desenhos.retirar_campo_oculto(|aba, caminho| {
            tabs.iter()
                .any(|tab| tab.id() == aba && tab.is_drawing_tab() && tab.document.path == caminho)
        }) else {
            return;
        };
        let aviso = self.error.take();
        let caminho = estado.caminho().to_owned();
        let mut estado = Box::new(estado);
        if !estado.quebrado() {
            self.open_note_at(&caminho, true);
            let aba = self
                .tabs
                .get_mut(self.active)
                .filter(|tab| tab.document.path == caminho && tab.is_drawing())
                .map(|tab| {
                    tab.set_view(View::Read);
                    tab.id()
                });
            if let Some(aba) = aba {
                match self.desenhos.devolver(aba, *estado) {
                    Ok(()) => {
                        self.error = aviso;
                        self.ctx.request_repaint();
                        return;
                    }
                    Err(de_volta) => estado = de_volta,
                }
            }
        }
        // Não há onde mostrar o campo: o que foi escrito vai no aviso, para não sumir calado.
        self.error = Some(format!(
            "{}: {} — «{}»",
            rustidian::i18n::t("The drawing changed and the edit was not saved"),
            caminho.display(),
            estado.texto_do_campo().unwrap_or_default()
        ));
    }

    /// Grava o texto na aba que ainda tem o desenho; se nenhuma tem, direto no cofre. Nunca passa
    /// por cima de um texto diferente daquele em que a edição foi feita.
    fn gravar_sobra(&mut self, sobra: rustidian::excalidraw::vista::Sobra, aviso: &'static str) {
        self.settle_saves();
        let perdido = || format!("{}: {}", rustidian::i18n::t(aviso), sobra.caminho.display());
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.document.path == sobra.caminho)
        {
            if self.tabs[index].document.text != sobra.antes {
                let onde =
                    self.guardar_nao_gravado([(sobra.caminho.as_path(), sobra.depois.as_str())]);
                self.error = Some(format!("{}{onde}", perdido()));
                return;
            }
            self.tabs[index].document.text = sobra.depois;
            self.tabs[index].edited();
            self.save(index);
            return;
        }
        let Some(vault) = &mut self.vault else {
            return;
        };
        let gravado = vault
            .open_document(&sobra.caminho)
            .and_then(|mut documento| {
                if documento.text != sobra.antes {
                    return Err(perdido());
                }
                documento.text = sobra.depois.clone();
                vault.save(&mut documento)
            });
        if let Err(erro) = gravado {
            let onde = self.guardar_nao_gravado([(sobra.caminho.as_path(), sobra.depois.as_str())]);
            self.error = Some(format!("{erro}{onde}"));
        }
    }

    fn save_all(&mut self) -> bool {
        self.encerrar_desenhos(true);
        self.settle_saves();
        for index in 0..self.tabs.len() {
            if self.tabs[index].document.dirty() && !self.save(index) {
                return false;
            }
        }
        self.save_cards()
    }

    /// A regra de todo caminho que fecha abas: confirma o campo de texto aberto nos desenhos e
    /// só deixa fechar se nenhuma das abas `ids` ficou com um texto que não deu para gravar (ele
    /// continua no campo, com o aviso).
    fn liberar_desenhos(&mut self, ids: &[u64]) -> bool {
        self.encerrar_desenhos(true);
        !ids.iter().any(|&id| self.desenhos.campo_aberto(id))
    }

    fn ids_das_abas(&self, indices: &[usize]) -> Vec<u64> {
        indices
            .iter()
            .filter_map(|&index| self.tabs.get(index).map(Tab::id))
            .collect()
    }

    /// As abas que a ação pendente fecha; `None`: o que ela faz larga tudo (sair, trocar de
    /// cofre ou de espaço de trabalho).
    fn abas_do_pendente(&self, pending: &Pending) -> Option<Vec<u64>> {
        let indices = match pending {
            Pending::CloseTab(index) => vec![*index],
            Pending::CloseOtherTabs(keep) => rustidian::tab::other_tab_indices(&self.tabs, *keep),
            Pending::CloseTabsToRight(keep) => rustidian::tab::right_tab_indices(&self.tabs, *keep),
            _ => return None,
        };
        Some(self.ids_das_abas(&indices))
    }

    fn request_close_tab(&mut self, index: usize) {
        if self.tabs[index].pinned {
            self.toggle_pin(index);
            return;
        }
        let id = self.tabs[index].id();
        if !self.liberar_desenhos(&[id]) {
            return;
        }
        if self.tabs[index].document.dirty() && !self.save(index) {
            self.pending = Some(Pending::CloseTab(index));
        } else {
            self.close_tab(index);
        }
    }

    fn close_tab(&mut self, index: usize) {
        let tab = self.tabs.remove(index);
        let id = tab.id();
        if let Some(closed) = tab.into_closed() {
            self.closed_tabs.push((id, closed));
        }
        if index < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
        self.focus_editor();
    }

    fn request_close_other_tabs(&mut self) {
        let Some(keep) = self.tabs.get(self.active).map(Tab::id) else {
            return;
        };
        self.request_close_other_tabs_for(keep);
    }

    fn request_close_other_tabs_for(&mut self, keep: u64) {
        let indices = rustidian::tab::other_tab_indices(&self.tabs, keep);
        if !self.liberar_desenhos(&self.ids_das_abas(&indices)) {
            return;
        }
        if indices
            .into_iter()
            .all(|index| !self.tabs[index].document.dirty() || self.save(index))
        {
            self.close_other_tabs(keep);
        } else {
            self.pending = Some(Pending::CloseOtherTabs(keep));
        }
    }

    fn close_other_tabs(&mut self, keep: u64) {
        // Reference closes in visual order, so Undo restores the rightmost first.
        let indices = rustidian::tab::other_tab_indices(&self.tabs, keep);
        self.close_tab_group(indices, keep);
    }

    fn request_close_tabs_to_right(&mut self, keep: u64) {
        let indices = rustidian::tab::right_tab_indices(&self.tabs, keep);
        if !self.liberar_desenhos(&self.ids_das_abas(&indices)) {
            return;
        }
        if indices
            .into_iter()
            .all(|index| !self.tabs[index].document.dirty() || self.save(index))
        {
            self.close_tabs_to_right(keep);
        } else {
            self.pending = Some(Pending::CloseTabsToRight(keep));
        }
    }

    fn close_tabs_to_right(&mut self, keep: u64) {
        let indices = rustidian::tab::right_tab_indices(&self.tabs, keep);
        self.close_tab_group(indices, keep);
    }

    fn close_tab_group(&mut self, indices: Vec<usize>, keep: u64) {
        for (removed, index) in indices.into_iter().enumerate() {
            self.close_tab(index - removed);
        }
        if let Some(index) = self.tabs.iter().position(|tab| tab.id() == keep) {
            self.active = index;
        }
        self.focus_editor();
    }

    fn undo_close_tab(&mut self) {
        let Some((_, closed)) = self.closed_tabs.pop() else {
            return;
        };
        self.page_preview.close();
        // Uma nota já aberta mostra a aba dela, nunca uma segunda cópia. A aba fechada não
        // guarda texto (uma edição só some com ela pelo "Descartar"), então a aberta fica como
        // está, com a edição que tiver.
        if !closed.path().as_os_str().is_empty()
            && let Some(index) = self
                .tabs
                .iter()
                .position(|tab| tab.document.path == closed.path())
        {
            self.active = index;
            self.tabs[index].show_document();
            self.find = Default::default();
            self.error = None;
            self.focus_editor();
            return;
        }
        let document = if closed.path().as_os_str().is_empty() {
            Ok(Document::blank())
        } else {
            self.vault
                .as_ref()
                .ok_or_else(|| "Abra um cofre antes de reabrir uma aba.".to_owned())
                .and_then(|vault| vault.open_document(closed.path()))
        };
        match document {
            Ok(document) => {
                if !closed.matches_saved_text(&document)
                    && let Some(vault) = &self.vault
                {
                    crate::editor_ui::clear_document_history(&self.ctx, &vault.root, closed.path());
                }
                let tab = closed.restore(document);
                if self.tabs.len() == 1
                    && self.tabs[0].document.is_blank()
                    && self.tabs[0].view != View::Graph
                {
                    self.tabs.clear();
                }
                self.tabs.push(tab);
                self.active = self.tabs.len() - 1;
                self.find = Default::default();
                self.error = None;
                self.focus_editor();
            }
            Err(error) => {
                if self
                    .tabs
                    .get(self.active)
                    .is_none_or(|tab| !tab.document.is_blank())
                {
                    self.new_tab();
                }
                self.error = Some(error);
            }
        }
    }

    fn set_document_font_size(&mut self, size: u8) {
        let before = self.document_font_size;
        self.document_font_size = size.clamp(10, 30);
        if self.document_font_size != before {
            if let Err(error) = self.write_session() {
                self.document_font_size = before;
                self.error = Some(format!("As configurações não foram salvas: {error}"));
            } else {
                self.settings_saved();
            }
            self.ctx.request_repaint();
        }
        self.focus_editor();
    }

    fn settings_saved(&mut self) {
        self.status = "Configurações salvas".into();
        if self
            .error
            .as_deref()
            .is_some_and(|error| error.starts_with("As configurações não foram salvas:"))
        {
            self.error = None;
        }
    }

    fn run_pending(&mut self, pending: Pending, ctx: &egui::Context) {
        match pending {
            Pending::CloseTab(index) => self.close_tab(index),
            Pending::CloseOtherTabs(keep) => self.close_other_tabs(keep),
            Pending::CloseTabsToRight(keep) => self.close_tabs_to_right(keep),
            Pending::Quit | Pending::ConfirmQuit => self.quit(ctx, "unsaved-changes dialog"),
            Pending::ChangeVault => self.ask(Dialog::OpenVault),
            Pending::OpenVault(root, document) => {
                self.startup_document = document;
                self.load_vault(&root);
            }
            Pending::LoadWorkspace(name) => self.load_workspace(&name),
            Pending::RestoreSnapshot(request) => self.restore_snapshot(*request),
            Pending::CloseTabByMiddle(pane, id) => {
                if let Some(index) = self.tabs.iter().position(|tab| tab.id() == id) {
                    self.request_close_tab_in_pane(pane, index);
                }
            }
        }
    }

    /// A pergunta do botão do meio, no molde de "Sair do Rustidian?": Fechar ou Enter segue a
    /// mesma rota do × (grava, ou pergunta o que fazer com a edição); Cancelar, Esc ou um clique
    /// fora deixam a aba como está.
    fn middle_close_dialog(&mut self, ctx: &egui::Context, pane: usize, id: u64) {
        use rustidian::i18n::t;
        let Some(title) = self.tabs.iter().find(|tab| tab.id() == id).map(Tab::title) else {
            self.pending = None;
            return;
        };
        let mut answer = None;
        let response = egui::Modal::new(egui::Id::unique("middle-close-tab"))
            .frame(theme::dialog_frame(ctx))
            .show(ctx, |ui| {
                theme::dialog_style(ui);
                ui.set_width(440.0);
                ui.heading(t("Close the tab «{}»?").replace("{}", &title));
                ui.add_space(theme::space::L);
                ui.horizontal(|ui| {
                    let close = ui.button(t("Confirm closing the tab"));
                    crate::ui_probe::record(ctx, "middle-close-confirm", close.rect);
                    let cancel = ui.button(t("Cancel closing the tab"));
                    crate::ui_probe::record(ctx, "middle-close-cancel", cancel.rect);
                    // As teclas respondem à pergunta; o texto atrás dela não as recebe.
                    ui.memory_mut(|memory| {
                        if let Some(focused) = memory.focused()
                            && focused != close.id
                            && focused != cancel.id
                        {
                            memory.surrender_focus(focused);
                        }
                    });
                    if cancel.clicked() {
                        answer = Some(false);
                    } else if close.clicked()
                        || ui
                            .input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Enter))
                    {
                        answer = Some(true);
                    }
                });
            });
        if answer.is_none() && response.should_close() {
            answer = Some(false);
        }
        if let Some(close) = answer {
            self.pending = None;
            if close {
                self.run_pending(Pending::CloseTabByMiddle(pane, id), ctx);
            }
            if self.pending.is_none() && self.dialog.is_none() {
                self.focus_editor();
            }
            ctx.request_repaint();
        }
    }

    /// Close now, unsaved edits included: the user chose that in the
    /// unsaved-changes dialog, or a signal asked.
    fn quit(&mut self, ctx: &egui::Context, source: &'static str) {
        self.settle_rename();
        self.persist_session();
        self.allow_close = true;
        crate::window::close(ctx, source);
    }

    /// A close request from any source: the quit dialog, the title bar, the
    /// window manager or a signal. Unsaved edits first ask; a close that goes
    /// ahead prints `close: <source>`.
    fn on_close_request(&mut self, ctx: &egui::Context) {
        let source = crate::window::take_close_source(ctx);
        self.settle_rename();
        self.open_picker.cancel();
        self.image_picker.cancel();
        self.image_request = None;
        self.encerrar_desenhos(true);
        let dirty = self.dirty();
        if !dirty {
            self.persist_session();
        }
        if dirty && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        } else {
            eprintln!("close: {source}");
        }
    }

    fn quit_shortcut(&mut self, ctx: &egui::Context) {
        if let Some(question) = crate::window::quit_question(ctx, || self.dirty()) {
            self.pending = Some(match question {
                crate::window::QuitQuestion::Quit => Pending::ConfirmQuit,
                crate::window::QuitQuestion::UnsavedChanges => Pending::Quit,
            });
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() || self.conflict_visible() {
            return;
        }
        if self.loading_root.is_some()
            || self.open_picker.active()
            || self.image_request.is_some()
            || self.vault_manager.open
            || self.workspace_manager.open
            || self.tarefas.open
            || self.recovery_manager.active()
            || self.escritor.active()
            || self.file_move.active()
            || self.replace.active()
            || self.capture.is_open()
        {
            return;
        }
        if crate::diagram_view::is_full(ctx) {
            // Sair do app continua valendo; o resto agiria na nota escondida atrás do diagrama.
            self.quit_shortcut(ctx);
            return;
        }
        // Atalhos configuráveis (item 21): a captura da página de Atalhos e os personalizados,
        // antes dos padrões abaixo (que não veem o que ela consumiu).
        self.hotkeys_input(ctx);
        if self.dialog.is_none() {
            // Ctrl+Shift+A só abre a aba do agente com a feature `agente`; sem ela nada acontece.
            // H2b: Ctrl+Shift+B cicla Nota, Quadro e Lista.
            if ctx.input_mut(|input| {
                input.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::B)
            }) {
                self.cycle_board_mode();
            }
            if ctx.input_mut(|input| {
                input.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::A)
            }) {
                #[cfg(feature = "agente")]
                if self.show_right
                    && self.right_tab == 3
                    && ctx.memory(|memory| memory.has_focus(crate::terminal_ui::focus_id()))
                {
                    self.show_right = false;
                    self.focus_editor();
                } else {
                    self.open_agent();
                }
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Comma)) {
                self.ask(Dialog::Settings);
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Semicolon)) {
                self.ask(Dialog::AddProperty);
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F2))
                && self.view() != View::Graph
                && let Some(path) = self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.path.clone())
            {
                self.ask_file(Dialog::RenameNote, path);
            }

            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::ArrowLeft)) {
                self.navigate(true);
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::ArrowRight)) {
                self.navigate(false);
            }
            if ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::F)
            }) {
                self.set_focus_mode(false);
                self.show_left = true;
                self.searching = true;
                self.show_bookmarks = false;
                self.search_focus = true;
                self.editor.focus = false;
            } else if !self.tabs.get(self.active).is_some_and(|tab| {
                // Com o foco no desenho, o Ctrl+F é a busca dele.
                tab.is_drawing_tab() && self.desenhos.quer_ctrl_f(ctx, tab.id())
            }) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F))
                && self
                    .tabs
                    .get(self.active)
                    .is_some_and(|tab| !tab.document.is_image() && tab.view != View::Graph)
            {
                self.find.open = true;
                self.find.focus = true;
                self.editor.focus = false;
            }
            if ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::Tab)
            }) && !self.tabs.is_empty()
            {
                self.step_tab(true);
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Tab))
                && !self.tabs.is_empty()
            {
                self.step_tab(false);
            }
        }
        self.quit_shortcut(ctx);
        // Com um diálogo aberto, abrir ou fechar abas faria o que ele confirmar cair em outra nota.
        if self.dialog.is_none() {
            if ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::T)
            }) {
                self.undo_close_tab();
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::T)) {
                self.new_tab();
            }
        }
        if self.dialog.is_none()
            && ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::O)
            })
        {
            self.start_open_picker(rustidian::native_picker::Kind::File);
            return;
        }
        if self.dialog.is_none()
            && ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::ALT, Key::O)
            })
        {
            self.start_open_picker(rustidian::native_picker::Kind::Folder);
            return;
        }
        self.dialog_shortcut(ctx, Key::O, Dialog::QuickOpen);
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::N)) {
            self.create_note();
        }
        self.dialog_shortcut(ctx, Key::P, Dialog::Commands);
        if self.dialog.is_none()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::E))
        {
            self.toggle_reading();
        }
        if self.dialog.is_none()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::W))
            && !self.tabs.is_empty()
        {
            self.request_close_tab_in_pane(self.panes.focus(), self.active);
        }
    }

    fn ribbon(&mut self, ui: &mut egui::Ui) {
        if self.focus_mode {
            return;
        }
        egui::Panel::left("ribbon")
            .exact_size(theme::space::CONTROL + 2.0 * theme::space::S)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(theme::space::margin(theme::space::S, theme::space::XS)),
            )
            .show(ui, |ui| {
                if icon_button(ui, Icon::SidebarLeft, "Toggle left sidebar").clicked() {
                    self.show_left = !self.show_left;
                }

                let new_note = theme::icon_toggle(ui, Icon::NewNote, "New note · Ctrl+N", false);
                crate::ui_probe::record(ui.ctx(), "ribbon-new-note", new_note.rect);
                if new_note.clicked() {
                    self.create_note();
                }
                let graph = ui.add_enabled_ui(self.vault.is_some(), |ui| {
                    theme::icon_toggle(
                        ui,
                        Icon::Graph,
                        "Open graph view",
                        self.tabs
                            .get(self.active)
                            .is_some_and(|tab| tab.view == View::Graph),
                    )
                    .on_disabled_hover_text("Abra um cofre primeiro.")
                });
                if graph.inner.clicked() {
                    self.open_global_graph();
                }
                if icon_button(ui, Icon::DailyNote, "Open today's daily note").clicked() {
                    self.open_daily();
                }
                if theme::icon_toggle(
                    ui,
                    Icon::Recovery,
                    "Open local history",
                    self.recovery_manager.active(),
                )
                .clicked()
                {
                    self.open_recovery(true);
                }
                if theme::icon_toggle(
                    ui,
                    Icon::Templates,
                    "Insert template",
                    self.dialog == Some(Dialog::InsertTemplate),
                )
                .clicked()
                {
                    if self.editable_note() {
                        self.ask(Dialog::InsertTemplate);
                    } else {
                        self.status = "Abra uma nota para inserir um modelo.".into();
                    }
                }
                ui.allocate_ui_with_layout(
                    ui.available_size(),
                    Layout::bottom_up(Align::Center),
                    |ui| {
                        if theme::icon_toggle(
                            ui,
                            Icon::Commands,
                            "Command palette · Ctrl+P",
                            self.dialog == Some(Dialog::Commands),
                        )
                        .clicked()
                        {
                            self.ask(Dialog::Commands);
                        }
                    },
                );
            });
    }

    fn change_vault(&mut self) {
        if self.dirty() {
            self.pending = Some(Pending::ChangeVault);
        } else {
            self.ask(Dialog::OpenVault);
        }
    }

    fn request_vault(&mut self, root: PathBuf) {
        self.request_open_input(root, None);
    }

    fn request_open_input(&mut self, root: PathBuf, document: Option<PathBuf>) {
        if self.vault.as_ref().is_some_and(|vault| vault.root == root) {
            self.vault_manager.close();
            if let Some(path) = document {
                // Keep the current editor, Undo and pin intact, including unsaved buffers.
                self.open_note_at(&path, true);
            } else {
                self.focus_editor();
            }
        } else if self.dirty() {
            self.vault_manager.close();
            self.pending = Some(Pending::OpenVault(root, document));
        } else {
            self.startup_document = document;
            self.load_vault(&root);
        }
    }

    fn start_open_picker(&mut self, kind: rustidian::native_picker::Kind) {
        let title = match kind {
            rustidian::native_picker::Kind::File => "Abrir arquivo",
            rustidian::native_picker::Kind::Folder => "Abrir pasta",
        };
        match self.open_picker.start(
            kind,
            self.vault.as_ref().map(|vault| vault.root.as_path()),
            title,
        ) {
            Ok(()) => {
                self.dialog = None;
                self.page_preview.close();
                self.editor.focus = false;
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Abre o seletor de arquivo para "Inserir imagem". A nota só muda depois da escolha.
    fn begin_image_pick(&mut self, request: crate::editor_ui::ImageRequest) {
        if self.image_request.is_some() {
            return;
        }
        // Nos testes não se abre janela nenhuma: eles respondem por `finish_image_pick`.
        #[cfg(not(test))]
        if let Err(error) = self.image_picker.start_image(
            self.vault.as_ref().map(|vault| vault.root.as_path()),
            rustidian::i18n::t("Insert image"),
        ) {
            self.error = Some(error);
            return;
        }
        self.image_request = Some(request);
        self.dialog = None;
        self.page_preview.close();
        self.editor.focus = false;
    }

    /// A resposta do seletor: cancelar deixa a nota como estava; o arquivo escolhido entra no
    /// cofre e o `![[ ]]` vai onde foi pedido, se a nota ainda é a mesma.
    pub(crate) fn finish_image_pick(&mut self, chosen: Result<Option<PathBuf>, String>) {
        let Some(request) = self.image_request.take() else {
            return;
        };
        let path = match chosen {
            Ok(Some(path)) => path,
            Ok(None) => return self.focus_editor(),
            Err(error) => {
                self.error = Some(error);
                return self.focus_editor();
            }
        };
        let same = self.tabs.get(self.active).is_some_and(|tab| {
            tab.id() == request.tab
                && tab.document.path == request.path
                && tab.document.text == request.source
        });
        if !same {
            self.error = Some(
                rustidian::i18n::t(
                    "The note changed while the image was being chosen. Nothing was inserted.",
                )
                .into(),
            );
            return self.focus_editor();
        }
        match self.import_image_file(&path) {
            Ok(link) => self
                .editor
                .place_image(&self.tabs[self.active], request.target, link),
            Err(error) => {
                self.error = Some(error);
                self.focus_editor();
            }
        }
    }

    /// O destino do link para a imagem `path`: ela mesma, se já é um anexo do cofre; senão, uma
    /// cópia feita por `import_attachment`, que nunca sobrescreve.
    fn import_image_file(&mut self, path: &Path) -> Result<String, String> {
        if !rustidian::assets::is_image(path) {
            return Err("Escolha um arquivo de imagem compatível.".into());
        }
        let vault = self.vault.as_mut().ok_or("Abra um cofre primeiro.")?;
        let inside = path.canonicalize().ok().and_then(|absolute| {
            let root = vault.root.canonicalize().ok()?;
            absolute.strip_prefix(root).ok().map(Path::to_path_buf)
        });
        let attached = match inside.filter(|relative| vault.attachments.contains(relative)) {
            Some(relative) => relative,
            None => {
                let bytes = std::fs::read(path)
                    .map_err(|error| format!("Não foi possível ler a imagem: {error}"))?;
                let name = path.file_name().ok_or("Nome de imagem inválido.")?;
                vault.import_attachment(Path::new(name), &bytes)?
            }
        };
        self.refresh_file_views();
        Ok(rustidian::paths::wiki_destination(&attached))
    }

    /// The vault root and file a launch or the picker names.
    fn resolve_system_selection(
        &self,
        kind: rustidian::native_picker::Kind,
        path: &Path,
    ) -> Result<(PathBuf, Option<PathBuf>), String> {
        use rustidian::{native_picker::Kind, vaults};
        match kind {
            Kind::Folder => vaults::folder(path).map(|root| (root, None)),
            Kind::File => {
                (|| {
                    let absolute = path.canonicalize().map_err(|error| {
                        format!("Não foi possível abrir {}: {error}", path.display())
                    })?;
                    let current = self.vault.as_ref().map(|vault| vault.root.as_path());
                    let target =
                        if let Some(current) = current.filter(|root| absolute.starts_with(root)) {
                            // Within the active vault, keep its links and workspace context.
                            vaults::resolve_input(&absolute, Some(current), &[])?
                        } else {
                            let registered = vaults::Vaults::open().ok();
                            let default = rustidian::vaults::default_vault();
                            let roots = registered.as_ref().map_or(&[][..], |list| list.roots());
                            vaults::resolve_input(&absolute, default.as_deref(), roots)?
                        };
                    if target.1.is_none() {
                        return Err("Escolha um arquivo Markdown, de texto ou de código-fonte que já exista.".into());
                    }
                    Ok(target)
                })()
            }
        }
    }

    /// Open a file of another vault as a tab of this window, where it lies. The
    /// notes already open stay open.
    fn open_guest_tab(&mut self, file: &Path) {
        let Ok(absolute) = file.canonicalize() else {
            self.error = Some(format!("Não foi possível abrir {}", file.display()));
            return;
        };
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.document.path == absolute)
        {
            self.active = index;
            self.tabs[index].show_document();
            self.focus_editor();
            return;
        }
        let Some(vault) = &mut self.vault else {
            return;
        };
        match vault.open_guest(&absolute) {
            Ok(document) => {
                let mut tab = Tab::new(document);
                self.editor_preferences.apply(&mut tab);
                tab.open_drawing_view();
                self.tabs.push(tab);
                self.active = self.tabs.len() - 1;
                self.cache = CommonMarkCache::default();
                self.find = Default::default();
                self.focus_editor();
            }
            Err(error) => {
                self.error = Some(error);
                self.focus_editor();
            }
        }
    }

    fn open_system_selection(&mut self, kind: rustidian::native_picker::Kind, path: PathBuf) {
        match self.resolve_system_selection(kind, &path) {
            Ok((root, document)) => self.request_open_input(root, document),
            Err(error) => {
                self.error = Some(error);
                self.focus_editor();
            }
        }
    }

    fn manage_vaults(&mut self) {
        self.vault_manager
            .show_chooser(self.vault.as_ref().map(|vault| vault.root.as_path()));
    }

    fn save_bookmarks(&mut self, before: rustidian::bookmarks::Bookmarks) -> bool {
        self.ctx.request_repaint();
        if let Err(error) = self.write_session() {
            self.bookmarks = before;
            self.status = "Favoritos não salvos".into();
            self.error = Some(format!(
                "As alterações nos favoritos não foram salvas. {error}"
            ));
            return false;
        }
        self.status = "Favoritos salvos".into();
        if !self.dirty() {
            self.error = None;
        }
        true
    }

    fn add_bookmark(&mut self, path: &Path) {
        let Some(vault) = &self.vault else {
            return;
        };
        let before = self.bookmarks.clone();
        match self.bookmarks.add(vault, path) {
            Ok(true) => {
                self.save_bookmarks(before);
            }
            Ok(false) => self.status = "Este arquivo já está nos favoritos".into(),
            Err(error) => self.error = Some(error),
        }
        self.ctx.request_repaint();
    }

    fn open_sidebar_note(&mut self, path: &Path, new_tab: bool) {
        self.open_note_at(path, new_tab);
        self.editor.focus = false;
        self.ctx.memory_mut(|memory| {
            let id = crate::file_tree::note_list_id();
            if !memory.has_focus(id) {
                memory.request_focus(id);
            }
        });
        self.ctx.request_repaint();
    }

    fn bookmark_list(
        &mut self,
        ui: &mut egui::Ui,
        visible_files: &mut Option<Vec<PathBuf>>,
    ) -> Option<PathBuf> {
        ui.add_space(theme::space::M);
        ui.label(RichText::new("Favoritos").size(12.0).strong().weak());
        ui.add_space(theme::space::S);
        let can_add = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| !tab.document.is_blank());
        let add = ui.add_enabled(
            can_add,
            egui::Button::new(RichText::new("Favoritar o arquivo atual").size(13.0))
                .frame_when_inactive(false),
        );
        crate::ui_probe::record(ui.ctx(), "bookmark-add-current", add.rect);
        if add.clicked()
            && let Some(path) = self
                .tabs
                .get(self.active)
                .map(|tab| tab.document.path.clone())
        {
            self.add_bookmark(&path);
        }
        ui.add_space(theme::space::S);
        if self.bookmarks.items.is_empty() {
            ui.label(RichText::new("Nenhum favorito ainda").small().weak());
        }
        let mut open = None;
        let mut action = None;
        theme::sidebar_scroll()
            .id_salt("bookmarks")
            .max_height((ui.available_height() - 64.0).max(0.0))
            .show(ui, |ui| {
                for (index, item) in self.bookmarks.items.iter().enumerate() {
                    let active = self
                        .tabs
                        .get(self.active)
                        .is_some_and(|tab| tab.document.path == item.path);
                    let exists = self.vault.as_ref().is_some_and(|vault| {
                        vault.notes.iter().any(|note| note.path == item.path)
                            || vault.attachments.contains(&item.path)
                    });
                    if exists && let Some(paths) = visible_files.as_mut() {
                        paths.push(item.path.clone());
                    }
                    let label = if exists {
                        item.label()
                    } else {
                        format!("{} (ausente)", item.label())
                    };
                    let response = crate::file_tree::file_row(ui, &item.path, &label, active)
                        .on_hover_text(item.path.display().to_string());
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("bookmark:{}", item.path.display()),
                        response.rect,
                    );
                    crate::file_tree::reveal_note_row(ui, &item.path, response.rect);
                    response.context_menu(|ui| {
                        theme::menu_style(ui);
                        for (name, label, enabled) in [
                            ("title", "Editar título…", true),
                            ("up", "Mover para cima", index > 0),
                            (
                                "down",
                                "Mover para baixo",
                                index + 1 < self.bookmarks.items.len(),
                            ),
                            ("remove", "Remover favorito", true),
                        ] {
                            let response = ui.add_enabled(enabled, egui::Button::new(label));
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("bookmark-{name}"),
                                response.rect,
                            );
                            if response.clicked() {
                                action = Some((item.path.clone(), name));
                                ui.close();
                            }
                        }
                    });
                    if response.clicked() {
                        open = Some(item.path.clone());
                    }
                }
            });
        if let Some((path, action)) = action {
            if action == "title" {
                let title = self
                    .bookmarks
                    .items
                    .iter()
                    .find(|item| item.path == path)
                    .and_then(|item| item.title.clone())
                    .unwrap_or_default();
                self.ask(Dialog::BookmarkTitle);
                self.dialog_path = Some(path);
                self.dialog_input = title;
            } else {
                let before = self.bookmarks.clone();
                match action {
                    "up" => self.bookmarks.move_item(&path, -1),
                    "down" => self.bookmarks.move_item(&path, 1),
                    "remove" => self.bookmarks.remove(&path),
                    _ => {}
                }
                self.save_bookmarks(before);
            }
        }
        open
    }

    pub(crate) fn workspace_layout(&self) -> rustidian::workspaces::Layout {
        rustidian::workspaces::Layout {
            tabs: self
                .tabs
                .iter()
                .map(|tab| rustidian::workspaces::SavedTab {
                    path: tab.document.path.clone(),
                    view: tab.view,
                    editing_view: tab.editing_view(),
                    pinned: tab.pinned,
                })
                .collect(),
            active: self.active,
            left: self.show_left,
            right: self.show_right,
            left_width: self.sidebar_widths[0],
            right_width: self.sidebar_widths[1],
            right_tab: self.right_tab,
            panes: self
                .panes
                .save(|id| self.tabs.iter().position(|tab| tab.id() == id)),
        }
    }

    fn show_workspaces(&mut self, load_only: bool) {
        let Some(vault) = &self.vault else {
            self.error = Some("Abra um cofre primeiro.".into());
            return;
        };
        self.workspace_manager.show_manager(&vault.root, load_only);
        self.dialog = None;
        self.editor.focus = false;
        self.ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
    }

    fn save_named_workspace(&mut self) -> Result<bool, String> {
        let vault = self.vault.as_ref().ok_or("Abra um cofre primeiro.")?;
        let mut list = rustidian::workspaces::Workspaces::open(&vault.root)?;
        let Some(name) = list.active().map(str::to_owned) else {
            return Ok(false);
        };
        list.save(
            &name,
            self.workspace_layout(),
            chrono::Local::now().timestamp_millis(),
        )?;
        self.status = format!("Espaço de trabalho salvo: {name}");
        Ok(true)
    }

    fn request_workspace(&mut self, name: String) {
        if self.dirty() {
            self.workspace_manager.open = false;
            self.pending = Some(Pending::LoadWorkspace(name));
        } else {
            self.load_workspace(&name);
        }
    }

    fn load_workspace(&mut self, name: &str) {
        let load = || -> Result<_, String> {
            let vault = self.vault.as_ref().ok_or("Abra um cofre primeiro.")?;
            let mut list = rustidian::workspaces::Workspaces::open(&vault.root)?;
            let layout = list
                .entries()
                .iter()
                .find(|entry| entry.name == name)
                .ok_or("Este espaço de trabalho não existe mais.")?
                .layout
                .clone();
            let restored = layout.restore(vault)?;
            list.activate(name)?;
            Ok((layout, restored))
        };
        match load() {
            Ok((layout, restored)) => {
                self.tabs = restored.tabs;
                self.active = restored.active;
                self.panes = restored.panes.unwrap_or_default();
                self.show_left = layout.left;
                self.show_right = layout.right;
                self.right_tab = layout.right_tab.min(LAST_RIGHT_TAB);
                self.sidebar_widths = [
                    layout.left_width.clamp(180.0, 450.0),
                    layout.right_width.clamp(170.0, 420.0),
                ];
                self.restore_sidebars = [true; 2];
                self.workspace_manager.open = false;
                self.error = None;
                self.find = Default::default();
                self.title = Default::default();
                self.properties = Default::default();
                self.pane_title = Default::default();
                self.pane_properties = Default::default();
                self.pane_state_owner = self.panes.focus();
                self.pane_closed = None;
                self.pending_anchor = None;
                self.status = format!("Espaço de trabalho carregado: {name}");
                self.focus_editor();
            }
            Err(error) => {
                if self.workspace_manager.open {
                    self.workspace_manager.show_error(error);
                } else {
                    self.error = Some(error);
                }
            }
        }
    }

    fn prepare_sidebar(&mut self, ui: &egui::Ui, salt: &str, index: usize) {
        if self.restore_sidebars[index] {
            let state = egui::containers::panel::PanelState {
                outer_rect: egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(self.sidebar_widths[index], 1.0),
                ),
            };
            ui.ctx()
                .data_mut(|data| data.insert_persisted(ui.scope_id().with(salt), state));
            self.restore_sidebars[index] = false;
        }
    }

    fn capture_sidebar(&mut self, ui: &egui::Ui, salt: &str, index: usize) {
        if let Some(state) =
            egui::containers::panel::PanelState::load(ui.ctx(), ui.scope_id().with(salt))
        {
            self.sidebar_widths[index] = state.size().x;
            crate::ui_probe::record(ui.ctx(), format!("sidebar:{salt}"), state.outer_rect);
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        if !self.show_left || self.focus_mode {
            return;
        }
        // The explorer follows the active note when it changes (open, tab switch,
        // link) and never otherwise, so the user's own scrolling stays put.
        let active = self
            .tabs
            .get(self.active)
            .map(|tab| tab.document.path.clone());
        if active != self.revealed_note {
            if !self.searching
                && !self.show_bookmarks
                && let Some(path) = &active
            {
                crate::file_tree::reveal(ui.ctx(), path);
            }
            self.revealed_note = active;
        }
        let mut selected = None;
        let navigation_enabled = ui.is_enabled() && !self.interaction_blocked();
        let collect_paths = navigation_enabled
            && ui.memory(|memory| memory.has_focus(crate::file_tree::note_list_id()))
            && ui.input(|input| {
                input.modifiers.is_none()
                    && [Key::ArrowUp, Key::ArrowDown, Key::Home, Key::End]
                        .iter()
                        .any(|key| input.key_pressed(*key))
            });
        let mut visible_files = collect_paths.then(Vec::new);
        self.prepare_sidebar(ui, "explorer", 0);
        let pane = egui::Panel::left("explorer")
            .default_size(300.0)
            .min_size(180.0)
            .max_size(450.0)
            .frame(
                egui::Frame::NONE
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(theme::space::margin(theme::space::M, 0.0)),
            )
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 40.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_min_height(40.0);
                        let files = theme::icon_toggle(
                            ui,
                            Icon::Files,
                            "File explorer",
                            !self.searching && !self.show_bookmarks,
                        );
                        if files.clicked() {
                            crate::search_field::remember(&mut self.search_history, &self.search);
                            self.searching = false;
                            self.show_bookmarks = false;
                        }
                        let search = theme::icon_toggle(
                            ui,
                            Icon::Search,
                            "Search notes",
                            self.searching && !self.show_bookmarks,
                        );
                        if search.clicked() {
                            self.searching = true;
                            self.show_bookmarks = false;
                            self.search_focus = true;
                        }
                        let bookmarks = theme::icon_toggle(
                            ui,
                            Icon::Bookmark,
                            "Bookmarks",
                            self.show_bookmarks,
                        );
                        crate::ui_probe::record(ui.ctx(), "bookmarks-tab", bookmarks.rect);
                        if bookmarks.clicked() {
                            crate::search_field::remember(&mut self.search_history, &self.search);
                            self.show_bookmarks = true;
                        }
                        let selected = if self.show_bookmarks {
                            &bookmarks
                        } else if self.searching {
                            &search
                        } else {
                            &files
                        };
                        ui.painter().line_segment(
                            [selected.rect.left_bottom(), selected.rect.right_bottom()],
                            Stroke::new(1.5, theme::accent(ui)),
                        );
                    },
                );
                if !self.show_bookmarks && !self.searching {
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 40.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_min_height(40.0);
                            ui.spacing_mut().item_spacing.x = theme::space::XS;
                            // Keep all four controls inside even the minimum-width pane.
                            let controls_width =
                                4.0 * theme::space::CONTROL + 3.0 * theme::space::XS;
                            ui.add_space((ui.available_width() - controls_width).max(0.0));
                            if theme::icon_toggle(ui, Icon::NewNote, "New note · Ctrl+N", false)
                                .clicked()
                            {
                                self.create_note();
                            }
                            let new_folder = theme::icon_toggle(
                                ui,
                                Icon::NewFolder,
                                "New folder",
                                self.dialog == Some(Dialog::NewFolder),
                            );
                            crate::ui_probe::record(ui.ctx(), "new-folder", new_folder.rect);
                            if new_folder.clicked() {
                                self.ask(Dialog::NewFolder);
                            }
                            let sort = icon_button(ui, Icon::Sort, "Change sort order");
                            crate::ui_probe::record(ui.ctx(), "file-sort", sort.rect);
                            egui::Popup::menu(&sort).show(|ui| {
                                theme::menu_style(ui);
                                for (descending, label, probe) in [
                                    (false, "Nome do arquivo (A a Z)", "sort-ascending"),
                                    (true, "Nome do arquivo (Z a A)", "sort-descending"),
                                ] {
                                    let response = ui.selectable_label(
                                        self.sort_descending == descending,
                                        label,
                                    );
                                    crate::ui_probe::record(ui.ctx(), probe, response.rect);
                                    if response.clicked() {
                                        self.sort_descending = descending;
                                        self.reset_tree_scroll = true;
                                        ui.close();
                                    }
                                }
                            });
                            let collapse =
                                icon_button(ui, Icon::CollapseAll, "Collapse all folders");
                            crate::ui_probe::record(ui.ctx(), "file-collapse", collapse.rect);
                            if collapse.clicked() {
                                self.collapse_epoch = self.collapse_epoch.wrapping_add(1);
                                self.reveal_folder = None;
                            }
                        },
                    );
                    ui.add_space(theme::space::S);
                }

                if self.show_bookmarks {
                    selected = self
                        .bookmark_list(ui, &mut visible_files)
                        .map(FileAction::Open);
                } else if self.searching {
                    let input = crate::search_field::show(
                        ui,
                        &mut self.search,
                        &mut self.search_history,
                        "Buscar nas suas notas…",
                    );
                    crate::ui_probe::record(ui.ctx(), "search-input", input.rect);
                    if self.search_focus {
                        input.request_focus();
                        self.search_focus = false;
                    }
                    self.replace.panel(ui, &self.search);
                    ui.add_space(theme::space::S);
                    if self.search.is_empty() && !self.search_history.is_empty() {
                        if let Some(text) =
                            crate::search_field::recent(ui, &mut self.search_history)
                        {
                            self.search = text;
                            self.search_focus = true;
                        }
                        ui.add_space(theme::space::S);
                    }
                    if let Some(vault) = &self.vault {
                        self.search_cache.update(&self.search, vault);
                        let results = &self.search_cache.paths;
                        if let Some(paths) = visible_files.as_mut() {
                            paths.clone_from(results);
                        }
                        if let Some(error) = &self.search_cache.error {
                            ui.colored_label(
                                Color32::from_rgb(220, 135, 110),
                                RichText::new(error).size(12.0),
                            );
                        }
                        // Na mesma margem dos nomes dos resultados.
                        ui.horizontal(|ui| {
                            ui.add_space(theme::space::S);
                            ui.label(
                                RichText::new(rustidian::i18n::contagem(
                                    results.len(),
                                    "resultado",
                                    "resultados",
                                ))
                                .small()
                                .weak(),
                            );
                        });
                        // Como abrir ao lado, junto dos resultados e à vista (a dica do mouse só
                        // aparece para quem para em cima de um resultado).
                        if !results.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(theme::space::S);
                                ui.label(
                                    RichText::new("Ctrl+Alt+clique abre ao lado").small().weak(),
                                );
                            });
                        }
                        let target = crate::file_tree::pending_reveal(ui.ctx());
                        let mut search_scroll = theme::sidebar_scroll().id_salt("search-results");
                        if let Some(index) = target
                            .as_ref()
                            .and_then(|path| results.iter().position(|item| item == path))
                        {
                            search_scroll = search_scroll.vertical_scroll_offset(
                                (index as f32 * 52.0).min(
                                    (results.len() as f32 * 52.0
                                        - (ui.available_height() - 64.0).max(0.0))
                                    .max(0.0),
                                ),
                            );
                        }
                        let scroll = search_scroll
                            .max_height((ui.available_height() - 64.0).max(0.0))
                            .show_rows(ui, 52.0, results.len(), |ui, rows| {
                                for note in &results[rows] {
                                    let row = ui.allocate_ui_with_layout(
                                        egui::vec2(ui.available_width(), 52.0),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            // Keep rendered rows aligned with show_rows' virtual stride.
                                            ui.set_min_height(52.0);
                                            // One clickable row; title and path share its inset.
                                            let (rect, _) = ui.allocate_exact_size(
                                                egui::vec2(
                                                    ui.available_width(),
                                                    52.0 - theme::space::XS,
                                                ),
                                                egui::Sense::hover(),
                                            );
                                            let result = ui.interact(
                                                rect,
                                                ui.scope_id().with(("search-result", note)),
                                                egui::Sense::click(),
                                            );
                                            if result.hovered() || result.has_focus() {
                                                ui.painter().rect_filled(
                                                    rect,
                                                    4,
                                                    theme::hover_fill(ui),
                                                );
                                            }
                                            let mut text = ui.new_child(
                                                egui::UiBuilder::new()
                                                    .max_rect(rect.shrink2(egui::vec2(
                                                        theme::space::S,
                                                        theme::space::S,
                                                    )))
                                                    .layout(egui::Layout::top_down(
                                                        egui::Align::Min,
                                                    )),
                                            );
                                            text.spacing_mut().item_spacing.y = 0.0;
                                            let title = text.add(
                                                egui::Label::new(
                                                    RichText::new(
                                                        note.file_stem()
                                                            .unwrap_or_default()
                                                            .to_string_lossy(),
                                                    )
                                                    .size(14.0),
                                                )
                                                .selectable(false)
                                                .truncate(),
                                            );
                                            // Embaixo do nome: a pasta (com /, sem .md) e o
                                            // trecho que fez a nota aparecer, com o termo marcado.
                                            let pasta = note
                                                .parent()
                                                .filter(|parent| !parent.as_os_str().is_empty())
                                                .map(rustidian::paths::display_path);
                                            let trecho = vault.note(note).and_then(|found| {
                                                rustidian::query::snippet(&found.text, &self.search)
                                            });
                                            let weak = text.visuals().weak_text_color();
                                            let strong = text.visuals().strong_text_color();
                                            let font = egui::FontId::proportional(12.0);
                                            let mut job = egui::text::LayoutJob::default();
                                            let marca_fundo = text.visuals().selection.bg_fill;
                                            let mut push = |part: &str, color: Color32| {
                                                let mut format =
                                                    egui::TextFormat::simple(font.clone(), color);
                                                // O termo achado ganha fundo, como um realce.
                                                if color == strong {
                                                    format.background = marca_fundo;
                                                }
                                                job.append(part, 0.0, format);
                                            };
                                            if let Some(pasta) = &pasta {
                                                push(pasta, weak);
                                                if trecho.is_some() {
                                                    push(" · ", weak);
                                                }
                                            }
                                            if let Some((trecho, marcas)) = &trecho {
                                                let mut feito = 0;
                                                for marca in marcas {
                                                    push(&trecho[feito..marca.start], weak);
                                                    push(&trecho[marca.clone()], strong);
                                                    feito = marca.end;
                                                }
                                                push(&trecho[feito..], weak);
                                            }
                                            let path = text.add(
                                                egui::Label::new(job).selectable(false).truncate(),
                                            );
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("search-title:{}", note.display()),
                                                title.rect,
                                            );
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("search-path:{}", note.display()),
                                                path.rect,
                                            );
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("search:{}", note.display()),
                                                result.rect,
                                            );
                                            // O caminho para abrir em outra aba ou painel, que
                                            // nenhuma tela mostrava.
                                            let result = result.on_hover_text(
                                                "Clique: abrir · Ctrl+clique: nova aba · \
                                                 Ctrl+Alt+clique: outro painel",
                                            );
                                            if result.clicked() {
                                                selected = Some(FileAction::Open(note.clone()));
                                            }
                                            // Os mesmos caminhos no botão direito, para quem não
                                            // sabe os atalhos.
                                            result.context_menu(|ui| {
                                                theme::menu_style(ui);
                                                for (icone, rotulo, acao) in [
                                                    (
                                                        theme::Icon::NewTab,
                                                        "Abrir em nova aba",
                                                        FileAction::OpenInNewTab(note.clone()),
                                                    ),
                                                    (
                                                        theme::Icon::Split,
                                                        "Abrir no outro painel",
                                                        FileAction::OpenInOtherPane(note.clone()),
                                                    ),
                                                ] {
                                                    if theme::menu_item(ui, icone, rotulo).clicked()
                                                    {
                                                        selected = Some(acao);
                                                        ui.close();
                                                    }
                                                }
                                            });
                                        },
                                    );
                                    if target.as_ref() == Some(note) {
                                        crate::file_tree::reveal_note_row(
                                            ui,
                                            note,
                                            row.response.rect,
                                        );
                                    }
                                }
                            });
                        crate::ui_probe::record(ui.ctx(), "search-viewport", scroll.inner_rect);
                    }
                } else {
                    // The vault name and the tree outside every folder take a drop into
                    // the vault root; its highlight is painted behind both.
                    let root_drop = ui.painter().add(egui::Shape::Noop);
                    let root = ui.label(
                        RichText::new(
                            self.vault
                                .as_ref()
                                .map(Vault::name)
                                .unwrap_or("Nenhum cofre".into()),
                        )
                        .size(12.0)
                        .strong()
                        .weak(),
                    );
                    crate::ui_probe::record(ui.ctx(), "file-tree-root", root.rect);
                    let root = root.interact(egui::Sense::click());
                    ui.add_space(theme::space::S);
                    let mut tree_scroll = theme::sidebar_scroll()
                        .id_salt("file-tree")
                        .max_height((ui.available_height() - 64.0).max(0.0));
                    if self.reset_tree_scroll {
                        tree_scroll = tree_scroll.vertical_scroll_offset(0.0);
                        self.reset_tree_scroll = false;
                    }
                    let mut drop_folder = None;
                    let scroll = tree_scroll.show(ui, |ui| {
                        let (action, revealed) = self.tree.show(
                            ui,
                            "",
                            self.tabs
                                .get(self.active)
                                .map(|tab| tab.document.path.as_path()),
                            self.sort_descending,
                            self.collapse_epoch,
                            self.reveal_folder.as_deref(),
                            &mut visible_files,
                            &mut drop_folder,
                        );
                        selected = action;
                        if revealed {
                            self.reveal_folder = None;
                        }
                        crate::file_tree::drag_scroll(ui);
                    });
                    if self.vault.is_some() {
                        root.context_menu(|ui| {
                            theme::menu_style(ui);
                            crate::file_tree::creation_menu(ui, Path::new(""), &mut selected);
                            crate::file_tree::paste_menu(ui, Path::new(""), &mut selected);
                            crate::file_tree::reveal_menu(ui, Path::new(""), &mut selected);
                        });
                    }
                    if let Some(action) = crate::file_tree::finish_drag(
                        ui,
                        drop_folder,
                        root.rect.union(scroll.inner_rect),
                        root_drop,
                    ) {
                        selected = Some(action);
                    }
                    crate::ui_probe::record(ui.ctx(), "file-tree-viewport", scroll.inner_rect);
                    crate::ui_probe::metric(
                        ui.ctx(),
                        "file-tree-offset",
                        scroll.state.clamped_offset().y,
                    );
                    // Scrolling the tree by hand drops a reveal still waiting for its row.
                    if ui.rect_contains_pointer(scroll.inner_rect.expand2(egui::vec2(8.0, 0.0)))
                        && ui.input(|input| {
                            input.pointer.any_down()
                                || input
                                    .events
                                    .iter()
                                    .any(|event| matches!(event, egui::Event::MouseWheel { .. }))
                        })
                    {
                        crate::file_tree::cancel_reveal(ui.ctx());
                    }
                }
                ui.allocate_ui_with_layout(
                    ui.available_size(),
                    Layout::bottom_up(Align::LEFT),
                    |ui| {
                        let name = self
                            .vault
                            .as_ref()
                            .map(Vault::name)
                            .unwrap_or_else(|| "Abrir cofre…".into());
                        // A row as tall as its controls, clear of the status bar: a plain
                        // `horizontal` row is shorter, and the controls spilled under the bar.
                        ui.add_space(theme::space::XS);
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), theme::space::CONTROL),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                let width = (ui.available_width()
                                    - theme::space::CONTROL
                                    - theme::space::S)
                                    .max(40.0);
                                let vault = ui.add_sized(
                                    [width, theme::space::CONTROL],
                                    egui::Button::new((
                                        theme::icon_image(
                                            Icon::Disclosure,
                                            ui.visuals().weak_text_color(),
                                        )
                                        .rotate(
                                            std::f32::consts::FRAC_PI_2,
                                            egui::Vec2::splat(0.5),
                                        ),
                                        RichText::new(name).size(13.0),
                                    ))
                                    .frame(false)
                                    .truncate(),
                                );
                                crate::ui_probe::record(ui.ctx(), "vault-profile", vault.rect);
                                if vault.clicked() {
                                    self.manage_vaults();
                                }
                                let settings =
                                    icon_button(ui, Icon::Settings, "Open settings · Ctrl+,");
                                crate::ui_probe::record(ui.ctx(), "open-settings", settings.rect);
                                if settings.clicked() {
                                    self.ask(Dialog::Settings);
                                }
                            },
                        );
                        ui.separator();
                    },
                );
            });
        self.capture_sidebar(ui, "explorer", 0);
        let list = ui.interact(
            pane.response.rect,
            crate::file_tree::note_list_id(),
            egui::Sense::focusable_noninteractive(),
        );
        let visible_files = visible_files.as_deref().unwrap_or_default();
        if list.has_focus()
            && navigation_enabled
            && let Some(key) = crate::file_tree::note_list_key(ui)
        {
            if key == Key::Enter {
                list.surrender_focus();
                self.focus_editor();
            } else if !visible_files.is_empty() {
                let current = self.tabs.get(self.active).and_then(|tab| {
                    visible_files
                        .iter()
                        .position(|path| *path == tab.document.path)
                });
                let last = visible_files.len() - 1;
                let index = match key {
                    Key::Home => 0,
                    Key::End => last,
                    Key::ArrowUp => current.map_or(last, |index| index.saturating_sub(1)),
                    _ => current.map_or(0, |index| (index + 1).min(last)),
                };
                let path = visible_files[index].clone();
                crate::file_tree::reveal(ui.ctx(), &path);
                selected = Some(FileAction::Open(path));
            }
        }
        // Ctrl+C/X/V de arquivos: só na árvore, com o foco nela.
        if navigation_enabled && !self.searching && !self.show_bookmarks {
            // Roda em todo quadro: é ele que anota onde foi o último clique.
            let keys = crate::file_tree::clipboard_keys(ui, pane.response.rect, list.has_focus());
            selected = selected.or(keys);
        }
        if let Some(action) = selected {
            match action {
                // Ctrl+Alt+clique no explorador ou na busca abre no outro painel, como num link.
                FileAction::Open(path)
                    if self.split_gesture
                        || ui.ctx().input(|i| i.modifiers.command && i.modifiers.alt) =>
                {
                    self.open_note_in_other_pane(&path, rustidian::panes::Orientation::Side);
                }
                FileAction::Open(path) => self.open_sidebar_note(
                    &path,
                    self.new_tab_gesture || ui.ctx().input(|i| i.modifiers.command),
                ),
                FileAction::NewNote(folder) => self.create_note_in(&folder),
                FileAction::NewCanvas(folder) => self.create_canvas_in(&folder),
                FileAction::NewDrawing(folder) => self.create_drawing_in(&folder),
                FileAction::NewFolder(folder) => {
                    self.ask(Dialog::NewFolder);
                    self.dialog_path = Some(folder);
                    self.dialog_input = "Sem título".into();
                }
                FileAction::OpenInNewTab(path) => self.open_note_at(&path, true),
                FileAction::OpenInOtherPane(path) => {
                    self.open_note_in_other_pane(&path, rustidian::panes::Orientation::Side)
                }
                FileAction::Copy(path) => {
                    self.duplicate_file(&path);
                }
                FileAction::Move(path) => self.ask_move_file(path),
                FileAction::MoveMany(paths) => {
                    if let Some(vault) = &self.vault {
                        self.file_move.open_many(vault, paths);
                        self.editor.focus = false;
                    }
                }
                FileAction::TrashMany(paths) => {
                    self.file_move.ask_trash(paths);
                    self.editor.focus = false;
                }
                FileAction::MoveManyInto { sources, folder } => {
                    self.move_entries(&sources, &folder, false)
                }
                FileAction::Reveal(path) => self.reveal_in_file_manager(path),
                FileAction::CopyPath(path) => {
                    if let Some(vault) = &self.vault {
                        ui.ctx()
                            .copy_text(vault.root.join(path).display().to_string());
                    }
                }
                FileAction::Rename(path) => self.ask_file(Dialog::RenameNote, path),
                FileAction::Trash(path) => self.ask_file(Dialog::TrashNote, path),
                FileAction::Bookmark(path) => self.add_bookmark(&path),
                FileAction::MoveInto { source, folder } => self.drop_into(&source, &folder),
                FileAction::Clip { paths, cut } => self.clip_files(paths, cut),
                FileAction::Paste(folder) => self.paste_files(folder),
            }
        }
    }

    fn details(&mut self, ui: &mut egui::Ui) {
        let agent_tab = cfg!(feature = "agente") && self.right_tab == 3;
        // The user opened the Agent on purpose; it stays until the editor would lose its minimum.
        let minimum = if agent_tab { 480.0 } else { 700.0 };
        if !self.show_right
            || self.focus_mode
            || ui.available_width() < minimum
            || self.view() == View::Graph
        {
            return;
        }
        let calendar_tab = self.right_tab == CALENDAR_TAB;
        let document = self.tabs.get(self.active).map(|tab| &tab.document);
        if document.is_none() && !agent_tab && !calendar_tab {
            return;
        }
        let outline = document
            .filter(|_| self.right_tab == 0)
            .map(|document| self.memos.outline(&document.text))
            .unwrap_or_default();
        let outgoing = document
            .filter(|_| self.right_tab == 2)
            .zip(self.vault.as_ref())
            .map(|(document, vault)| self.memos.outgoing(vault, document))
            .unwrap_or_default();
        let backlinks = document
            .filter(|_| self.right_tab == 1)
            .zip(self.vault.as_ref())
            .map(|(document, vault)| self.memos.backlinks(vault, &document.path, &self.tabs))
            .unwrap_or_default();
        let now = self.ctx.input(|input| input.time);
        let on_boards = if self.right_tab == 1 {
            document.map(|document| document.path.clone())
        } else {
            None
        };
        let on_boards = match (on_boards, self.vault.as_ref()) {
            (Some(path), Some(vault)) => {
                let stale = match &self.canvas_index_check {
                    Some((checked, at)) => checked != &path || now - at > 1.0,
                    None => true,
                };
                if stale {
                    let boards: Vec<_> = vault
                        .attachments
                        .iter()
                        .filter(|file| rustidian::canvas::is_canvas(file))
                        .cloned()
                        .collect();
                    let open: Vec<_> = self
                        .tabs
                        .iter()
                        .filter(|tab| rustidian::canvas::is_canvas(&tab.document.path))
                        .map(|tab| (tab.document.path.as_path(), tab.document.text.as_str()))
                        .collect();
                    self.canvas_index.sync(&vault.root, &boards, &open);
                    self.canvas_index_check = Some((path.clone(), now));
                }
                self.canvas_index
                    .occurrences(&path)
                    .into_iter()
                    .cloned()
                    .collect::<Vec<_>>()
            }
            _ => Vec::new(),
        };
        let mut open_board = None;
        let unlinked = if self.right_tab == 1 && self.unlinked_open {
            let path = document.map(|document| document.path.clone());
            let stale = match (&self.unlinked_cache, &path) {
                (Some((cached, at, _)), Some(path)) => cached != path || now - at > 2.0,
                _ => true,
            };
            if stale && let (Some(path), Some(vault)) = (path, self.vault.as_ref()) {
                let open: Vec<_> = self
                    .tabs
                    .iter()
                    .map(|tab| (tab.document.path.as_path(), tab.document.text.as_str()))
                    .collect();
                let found = vault.unlinked_mentions(&path, &open);
                self.unlinked_cache = Some((path, now, found));
            }
            self.unlinked_cache
                .as_ref()
                .map(|(_, _, found)| found.clone())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut link_unlinked = None;
        #[cfg(feature = "agente")]
        let root = agent_tab
            .then(|| self.vault.as_ref().map(|vault| vault.root.clone()))
            .flatten();
        let mut selected_backlink = None;
        let mut follow = None;
        let mut jump = None;
        let mut calendar_action = None;
        self.prepare_sidebar(ui, "details", 1);
        egui::Panel::right("details")
            .default_size(234.0)
            .min_size(170.0)
            .max_size((ui.available_width() - 300.0).clamp(170.0, 640.0))
            .frame(
                egui::Frame::NONE
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(theme::space::margin(theme::space::INSET, theme::space::M)),
            )
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    // Rótulos curtos e folga menor, para caber numa linha na largura padrão do
                    // painel ("Links de saída" caía sozinho embaixo). O nome inteiro fica na dica
                    // e no título abaixo.
                    ui.spacing_mut().button_padding.x = theme::space::S;
                    // Sem espaço entre as abas: a aba do calendário é só ícone, e as quatro cabem nos
                    // 209 px da largura padrão. O padding de cada aba já as separa.
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (tab, title, full, key) in [
                        (0, "Sumário", "Sumário", "outline"),
                        (1, "Entrada", "Links de entrada", "backlinks"),
                        (2, "Saída", "Links de saída", "outgoing"),
                        #[cfg(feature = "agente")]
                        (3, "Agente", "Agente", "agent"),
                        (
                            CALENDAR_TAB,
                            rustidian::i18n::t("Calendar"),
                            rustidian::i18n::t("Daily notes calendar"),
                            "calendar",
                        ),
                    ] {
                        let response = if key == "calendar" {
                            // Só o ícone, com o mesmo fundo de selecionado das abas de texto. A dica e o
                            // nome de acessibilidade são o título, "Calendário". O ícone tem 15 px, a altura
                            // do texto da aba (31 px de botão menos 8 px de padding em cima e embaixo), para
                            // a aba não ficar mais alta que as de texto.
                            let selecionada = self.right_tab == tab;
                            let resposta = ui
                                .add(
                                    egui::Button::image(
                                        theme::icon_image(
                                            Icon::DailyNote,
                                            ui.visuals().text_color(),
                                        )
                                        .fit_to_exact_size(egui::vec2(15.0, 15.0)),
                                    )
                                    .selected(selecionada)
                                    .frame_when_inactive(selecionada)
                                    .frame(true),
                                )
                                .on_hover_text(title);
                            resposta.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::Button,
                                    true,
                                    selecionada,
                                    title,
                                )
                            });
                            if resposta.clicked() {
                                self.right_tab = tab;
                            }
                            resposta
                        } else {
                            ui.selectable_value(
                                &mut self.right_tab,
                                tab,
                                RichText::new(title).size(12.0),
                            )
                            .on_hover_text(full)
                        };
                        crate::ui_probe::record(ui.ctx(), format!("panel:{key}"), response.rect);
                    }
                });
                ui.add_space(theme::space::S);
                if agent_tab {
                    #[cfg(feature = "agente")]
                    match &root {
                        Some(root) => {
                            // The editor's code font.
                            let font = ui
                                .scope(|ui| {
                                    theme::document_style(ui, self.document_font_size);
                                    egui::TextStyle::Monospace.resolve(ui.style())
                                })
                                .inner;
                            self.agent.show(ui, root, &font);
                        }
                        None => {
                            ui.label(RichText::new("Abra um cofre para usar o agente").weak());
                        }
                    }
                    return;
                }
                theme::sidebar_scroll().show(ui, |ui| {
                    if self.right_tab == 0 {
                        ui.horizontal(|ui| {
                            ui.add(theme::icon_image(
                                Icon::Outline,
                                ui.visuals().weak_text_color(),
                            ));
                            ui.label(RichText::new("Sumário").size(14.0).strong());
                        });
                        ui.add_space(theme::space::S);
                        if outline.is_empty() {
                            ui.label(RichText::new("Nenhum título ainda").size(13.0).weak());
                        }
                        for heading in outline {
                            let depth = heading.level;
                            ui.horizontal_wrapped(|ui| {
                                ui.add_space((depth.saturating_sub(1) * 10) as f32);
                                if ui
                                    .selectable_label(
                                        false,
                                        RichText::new(&heading.title).size(13.0),
                                    )
                                    .clicked()
                                {
                                    jump = Some(heading.title);
                                }
                            });
                        }
                    }
                    if self.right_tab == 1 {
                        ui.label(RichText::new("Links de entrada").size(14.0).strong());
                        ui.add_space(theme::space::S);
                        let count = ui.label(
                            RichText::new(rustidian::i18n::contagem(
                                backlinks.len(),
                                "menção com link",
                                "menções com link",
                            ))
                            .size(12.0)
                            .weak(),
                        );
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("backlink-count:{}", backlinks.len()),
                            count.rect,
                        );
                        ui.add_space(theme::space::S);
                        let mut previous_source = None;
                        for mention in backlinks {
                            let first = previous_source.as_ref() != Some(&mention.path);
                            if first {
                                ui.add_space(theme::space::S);
                                ui.label(
                                    RichText::new(rustidian::paths::display_path(&mention.path))
                                        .size(13.0)
                                        .strong(),
                                );
                                previous_source = Some(mention.path.clone());
                            }
                            let format = egui::TextFormat {
                                font_id: egui::FontId::proportional(12.0),
                                color: ui.visuals().text_color(),
                                ..Default::default()
                            };
                            let label = mention.label().replace(['\r', '\n'], " ");
                            let mut job = egui::text::LayoutJob::default();
                            job.wrap.max_width = (ui.available_width() - 12.0).max(24.0);
                            // "linha 4 ·" em cinza: só "4:" não dizia o que era.
                            job.append(
                                &format!("linha {} · ", mention.line),
                                0.0,
                                egui::TextFormat {
                                    color: ui.visuals().weak_text_color(),
                                    ..format.clone()
                                },
                            );
                            job.append(&mention.before, 0.0, format.clone());
                            job.append(
                                &label,
                                0.0,
                                egui::TextFormat {
                                    color: theme::accent(ui),
                                    ..format.clone()
                                },
                            );
                            job.append(&mention.after, 0.0, format);
                            let row = ui
                                .add(egui::Button::new(job).frame_when_inactive(false))
                                .on_hover_text(mention.path.display().to_string());
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("backlink-label:{label}"),
                                row.rect,
                            );
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!(
                                    "backlink-mention:{}:{}",
                                    mention.path.display(),
                                    mention.range.start
                                ),
                                row.rect,
                            );
                            if first {
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    format!("backlink:{}", mention.path.display()),
                                    row.rect,
                                );
                            }
                            if theme::link_clicked(&row) {
                                selected_backlink = Some(mention);
                            }
                            ui.add_space(theme::space::XS);
                        }
                        if !on_boards.is_empty() {
                            ui.add_space(theme::space::M);
                            ui.label(
                                RichText::new(format!("Nos quadros ({})", on_boards.len()))
                                    .size(14.0)
                                    .strong(),
                            );
                            ui.add_space(theme::space::S);
                            for occurrence in &on_boards {
                                let text = occurrence.label();
                                let row = ui
                                    .add(
                                        egui::Button::new(RichText::new(text).size(12.0))
                                            .frame_when_inactive(false),
                                    )
                                    .on_hover_text(occurrence.board.display().to_string());
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    format!(
                                        "board-occurrence:{}:{}",
                                        occurrence.board.display(),
                                        occurrence.node_id
                                    ),
                                    row.rect,
                                );
                                if theme::link_clicked(&row) {
                                    open_board = Some(occurrence.clone());
                                }
                                ui.add_space(theme::space::XS);
                            }
                        }
                        ui.add_space(theme::space::M);
                        let title = if self.unlinked_open {
                            rustidian::i18n::contagem(
                                unlinked.len(),
                                "menção sem link",
                                "menções sem link",
                            )
                        } else {
                            "Menções sem link".to_owned()
                        };
                        // Sem recuo próprio, na margem do título de cima; a seta é desenhada (os
                        // símbolos ▾/▸ faltam em algumas fontes e viravam um quadrado).
                        let header = ui
                            .scope(|ui| {
                                ui.spacing_mut().button_padding.x = 0.0;
                                ui.add(
                                    egui::Button::new(
                                        RichText::new(format!("     {title}")).size(12.0).weak(),
                                    )
                                    .frame_when_inactive(false),
                                )
                            })
                            .inner;
                        let seta = egui::pos2(header.rect.left() + 5.0, header.rect.center().y);
                        let pontos = if self.unlinked_open {
                            vec![
                                seta + egui::vec2(-4.0, -2.0),
                                seta + egui::vec2(4.0, -2.0),
                                seta + egui::vec2(0.0, 3.0),
                            ]
                        } else {
                            vec![
                                seta + egui::vec2(-2.0, -4.0),
                                seta + egui::vec2(3.0, 0.0),
                                seta + egui::vec2(-2.0, 4.0),
                            ]
                        };
                        ui.painter().add(egui::Shape::convex_polygon(
                            pontos,
                            ui.visuals().weak_text_color(),
                            Stroke::NONE,
                        ));
                        crate::ui_probe::record(
                            ui.ctx(),
                            "unlinked-toggle".to_owned(),
                            header.rect,
                        );
                        if header.clicked() {
                            self.unlinked_open = !self.unlinked_open;
                            self.unlinked_cache = None;
                        }
                        if self.unlinked_open {
                            let mut previous_source = None;
                            for mention in unlinked {
                                if previous_source.as_ref() != Some(&mention.path) {
                                    ui.add_space(theme::space::S);
                                    ui.label(
                                        RichText::new(rustidian::paths::display_path(
                                            &mention.path,
                                        ))
                                        .size(13.0)
                                        .strong(),
                                    );
                                    previous_source = Some(mention.path.clone());
                                }
                                let format = egui::TextFormat {
                                    font_id: egui::FontId::proportional(12.0),
                                    color: ui.visuals().text_color(),
                                    ..Default::default()
                                };
                                let mut job = egui::text::LayoutJob::default();
                                job.wrap.max_width = (ui.available_width() - 12.0).max(24.0);
                                // "linha 4 ·" em cinza: só "4:" não dizia o que era.
                                job.append(
                                    &format!("linha {} · ", mention.line),
                                    0.0,
                                    egui::TextFormat {
                                        color: ui.visuals().weak_text_color(),
                                        ..format.clone()
                                    },
                                );
                                job.append(&mention.before, 0.0, format.clone());
                                job.append(
                                    &mention.link,
                                    0.0,
                                    // Fundo leve, não sublinhado de link: ainda não é um link.
                                    egui::TextFormat {
                                        background: ui
                                            .visuals()
                                            .selection
                                            .bg_fill
                                            .gamma_multiply(0.5),
                                        ..format.clone()
                                    },
                                );
                                job.append(&mention.after, 0.0, format);
                                // O trecho na largura toda e "Criar link" embaixo, à direita: ao
                                // lado, o botão espremia o trecho numa coluna de 70 px (ou, numa
                                // linha horizontal, o texto passava por baixo dele).
                                let row = ui
                                    .add(egui::Button::new(job).wrap().frame_when_inactive(false))
                                    .on_hover_text(mention.path.display().to_string());
                                let link = ui
                                    .with_layout(
                                        egui::Layout::right_to_left(egui::Align::Min),
                                        |ui| {
                                            ui.add_space(theme::space::S);
                                            // Com borda: sem ela parecia texto solto.
                                            ui.add(
                                                egui::Button::new(
                                                    RichText::new("Criar link").small(),
                                                )
                                                .stroke((1.0, ui.visuals().weak_text_color())),
                                            )
                                            .on_hover_text("Transformar esta menção em [[link]]")
                                        },
                                    )
                                    .inner;
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    format!(
                                        "unlinked:{}:{}",
                                        mention.path.display(),
                                        mention.range.start
                                    ),
                                    link.rect,
                                );
                                if link.clicked() {
                                    link_unlinked = Some(mention.clone());
                                } else if theme::link_clicked(&row) {
                                    selected_backlink = Some(mention);
                                }
                                ui.add_space(theme::space::XS);
                            }
                        }
                    }
                    if self.right_tab == 2 {
                        ui.label(RichText::new("Links de saída").size(14.0).strong());
                        ui.add_space(theme::space::S);
                        if outgoing.is_empty() {
                            ui.label(
                                RichText::new("Conecte uma nota com [[links]]")
                                    .size(12.0)
                                    .weak(),
                            );
                        }
                        for target in outgoing {
                            let label = target
                                .split_once('|')
                                .map(|(_, label)| label)
                                .unwrap_or(&target);
                            let row = ui.add(
                                egui::Button::new(
                                    RichText::new(label).size(13.0).color(theme::accent(ui)),
                                )
                                .frame_when_inactive(false),
                            );
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("outgoing:{target}"),
                                row.rect,
                            );
                            if row.clicked() {
                                follow = Some(target);
                            }
                        }
                    }
                    if self.right_tab == CALENDAR_TAB {
                        let input = crate::calendar_ui::Input {
                            vault: self.vault.as_ref(),
                            config: &self.note_aids,
                            today: chrono::Local::now().date_naive(),
                            active: self
                                .tabs
                                .get(self.active)
                                .map(|tab| tab.document.path.as_path()),
                        };
                        calendar_action = crate::calendar_ui::show(ui, &mut self.calendar, &input);
                    }
                });
            });
        self.capture_sidebar(ui, "details", 1);
        match calendar_action {
            Some(crate::calendar_ui::Action::Open { path, new_tab }) => {
                self.open_note_at(&path, new_tab);
            }
            Some(crate::calendar_ui::Action::Create { date, new_tab }) => self.open_created_note(
                move |config, vault, now| {
                    let now = rustidian::note_aids::on_date(now, date)
                        .ok_or("A data do dia não existe neste calendário.")?;
                    crate::calendar_ui::criar_pasta_das_diarias(config, vault)?;
                    config.create_daily(vault, now)
                },
                new_tab,
                false,
            ),
            None => {}
        }
        if let Some(fragment) = jump {
            self.jump_to_anchor(&fragment);
        }
        if let Some(mention) = selected_backlink {
            self.open_linked_mention(mention);
        }
        if let Some(occurrence) = open_board {
            self.open_board_at(&occurrence);
        }
        if let Some(mention) = link_unlinked {
            self.link_unlinked_mention(mention);
        }
        if let Some(target) = follow {
            self.follow_link(&target);
        }
    }

    /// Replace an unlinked mention with a wikilink to the active note: in its open tab when the
    /// note is open (undo and autosave cover it), else straight on disk.
    fn link_unlinked_mention(&mut self, mention: rustidian::vault::LinkedMention) {
        if self.refuse_while_renaming() {
            return;
        }
        self.unlinked_cache = None;
        let Some(target) = self
            .tabs
            .get(self.active)
            .map(|tab| tab.document.path.clone())
        else {
            return;
        };
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let link = rustidian::unlinked::link_text(
            &vault.link_target(&mention.path, &target),
            &mention.link,
        );
        let changed = "A menção mudou. Ela foi listada de novo com o texto atual.";
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|tab| tab.document.path == mention.path)
        {
            if tab.document.text.get(mention.range.clone()) != Some(mention.link.as_str()) {
                self.error = Some(changed.into());
                return;
            }
            tab.document.text.replace_range(mention.range, &link);
            tab.edited();
            return;
        }
        let mut document = match vault.open_document(&mention.path) {
            Ok(document) => document,
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        };
        if document.text.get(mention.range.clone()) != Some(mention.link.as_str()) {
            self.error = Some(changed.into());
            return;
        }
        document.text.replace_range(mention.range, &link);
        if let Err(error) = vault.save(&mut document) {
            self.error = Some(error.to_string());
        }
    }

    /// Roda um comando de organizar o quadro (H2/H3) na aba ativa, se for um quadro.
    fn run_board_command(&mut self, name: &str) {
        if self.active >= self.tabs.len() {
            return;
        }
        let (before, after) = self.tabs.split_at_mut(self.active);
        let Some((tab, after)) = after.split_first_mut() else {
            return;
        };
        if !crate::canvas_ui::is_canvas_tab(tab) {
            return;
        }
        if self
            .rename_job
            .as_ref()
            .is_some_and(|job| job.locks(&tab.document.path))
        {
            self.error =
                Some(rustidian::i18n::t("Wait: links are still being updated.").to_owned());
            return;
        }
        let notes = crate::canvas_notes::Notes::new(
            self.vault.as_ref(),
            before,
            after,
            &mut self.card_tabs,
        );
        self.canvases.run_command(tab, name, &notes);
    }

    /// Abre o quadro onde a nota aparece e centraliza o cartão dela.
    fn open_board_at(&mut self, occurrence: &rustidian::canvas_index::Occurrence) {
        self.open_note(&occurrence.board);
        if let Some(tab) = self
            .tabs
            .get(self.active)
            .filter(|tab| tab.document.path == occurrence.board)
        {
            self.canvases.focar_no(tab, &occurrence.node_id);
        }
    }

    fn open_linked_mention(&mut self, mention: rustidian::vault::LinkedMention) {
        let new_tab = self.new_tab_gesture
            || self.ctx.input(|input| {
                input.modifiers.command || input.pointer.button_clicked(egui::PointerButton::Middle)
            });
        self.open_note_at(&mention.path, new_tab);
        let Some(tab) = self
            .tabs
            .get_mut(self.active)
            .filter(|tab| tab.document.path == mention.path)
        else {
            return;
        };
        if tab.document.text.get(mention.range.clone()) != Some(mention.link.as_str()) {
            self.error = Some(
                "A menção com link mudou. Selecione-a de novo para abrir o local atual.".into(),
            );
            return;
        }
        if matches!(tab.view, View::Read | View::Graph) {
            tab.set_view(tab.editing_view());
        }
        let start = tab.document.text[..mention.range.start].chars().count();
        let end = start + mention.link.chars().count();
        self.editor.reveal = Some((tab.id(), start..end));
        self.focus_editor();
    }

    /// Marca (ou desmarca) uma tarefa da vista de tarefas com data. Nota aberta numa aba: a edição
    /// vai pela aba, como o clique na caixa do editor, e entra no desfazer e no salvamento
    /// automático. Nota fechada: lê, marca e salva pelo cofre. `expected` é o texto que a vista
    /// mostrava; se a tarefa mudou desde então, nada é marcado.
    fn toggle_dated_task(&mut self, path: &Path, ordinal: usize, expected: &str) {
        if self.refuse_while_renaming() {
            return;
        }
        let changed = "A tarefa mudou. A lista foi atualizada com o texto atual.";
        let still_there = |text: &str| {
            rustidian::tasks::find(path, text, ordinal)
                .is_some_and(|task| !task.done && task.text == expected)
        };
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .chain(self.card_tabs.iter_mut())
            .find(|tab| tab.document.path == path)
        {
            if !still_there(&tab.document.text)
                || !rustidian::editor::toggle_task(&mut tab.document.text, ordinal)
            {
                let text = tab.document.text.clone();
                self.tarefas.text_changed(path, &text);
                self.error = Some(changed.into());
                return;
            }
            tab.edited();
            let text = tab.document.text.clone();
            self.tarefas.text_changed(path, &text);
            return;
        }
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let mut document = match vault.open_document(path) {
            Ok(document) => document,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        if !still_there(&document.text)
            || !rustidian::editor::toggle_task(&mut document.text, ordinal)
        {
            self.tarefas.text_changed(path, &document.text);
            self.error = Some(changed.into());
            return;
        }
        match vault.save(&mut document) {
            Ok(()) => self.tarefas.text_changed(path, &document.text),
            Err(error) => self.error = Some(error),
        }
    }

    /// Abre a nota da tarefa com a linha dela selecionada.
    fn open_task_line(&mut self, path: &Path, line: usize) {
        self.open_note_at(path, false);
        let Some(tab) = self
            .tabs
            .get_mut(self.active)
            .filter(|tab| tab.document.path == path)
        else {
            return;
        };
        if matches!(tab.view, View::Read | View::Graph) {
            tab.set_view(tab.editing_view());
        }
        let text = &tab.document.text;
        let mut start = 0;
        for _ in 1..line {
            match text[start..].find('\n') {
                Some(next) => start += next + 1,
                None => break,
            }
        }
        let end = text[start..]
            .find('\n')
            .map_or(text.len(), |next| start + next);
        let line_text = text[start..end].trim_end_matches('\r');
        let first = text[..start].chars().count();
        self.editor.reveal = Some((tab.id(), first..first + line_text.chars().count()));
        self.focus_editor();
    }

    fn open_global_graph(&mut self) {
        if self.vault.is_none() || self.view() == View::Graph {
            return;
        }
        if self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.document.dirty())
            && !self.save(self.active)
        {
            return;
        }
        if self.tabs.is_empty() || self.tabs[self.active].pinned {
            self.new_tab();
        }
        self.tabs[self.active].set_view(View::Graph);
        self.find = Default::default();
        self.page_preview.close();
        self.focus_editor();
    }

    fn local_graph_available(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|tab| {
            tab.view != View::Graph
                && !tab.document.is_blank()
                && !tab.document.is_image()
                && !tab.document.is_plain_text()
        })
    }

    fn interaction_blocked(&self) -> bool {
        self.conflict_visible()
            || self.dialog.is_some()
            || crate::diagram_view::is_full(&self.ctx)
            || self.open_picker.active()
            || self.image_request.is_some()
            || self.pending.is_some()
            || self.loading_root.is_some()
            || self.vault_manager.open
            || self.workspace_manager.open
            || self.tarefas.open
            || self.recovery_manager.active()
            || self.escritor.active()
            || self.file_move.active()
            || self.replace.active()
    }

    fn graph_view(&mut self, ui: &mut egui::Ui, local: bool) {
        let blocked = self.interaction_blocked();
        self.graph.set_active_note(
            self.tabs
                .get(self.active)
                .map(|tab| tab.document.path.as_path()),
        );
        let root = local.then(|| self.tabs[self.active].document.path.clone());
        let action = self
            .vault
            .as_ref()
            .and_then(|vault| self.graph.show(ui, vault, root, local, blocked));
        match action {
            Some(crate::graph_ui::Action::CloseLocal) => self.graph.local_open = false,
            Some(crate::graph_ui::Action::Open { path, kind }) => match kind {
                rustidian::graph::Kind::Note | rustidian::graph::Kind::Attachment => {
                    self.open_note(&path)
                }
                rustidian::graph::Kind::Unresolved => {
                    self.follow_link_from(Path::new(""), &path.to_string_lossy())
                }
                rustidian::graph::Kind::Tag => {
                    self.search = format!("tag:{}", path.display());
                    self.searching = true;
                    self.set_focus_mode(false);
                    self.show_left = true;
                    self.show_bookmarks = false;
                    self.search_focus = true;
                    self.editor.focus = false;
                }
            },
            None => {}
        }
    }

    // -- Tela dividida (R15) ---------------------------------------------------------------

    /// Põe os painéis de acordo com as abas que existem e com a aba ativa do app. Os comandos
    /// antigos mexem em `tabs` e em `active` sem saber de painéis; isto concilia, uma vez por
    /// quadro, e devolve ao app a aba que o painel com o foco manda mostrar.
    fn sync_panes(&mut self) {
        let live: Vec<u64> = self.tabs.iter().map(Tab::id).collect();
        let current = self.tabs.get(self.active).map(Tab::id);
        // Qual painel ficou sem abas vivas (o sem foco primeiro): é o que o ajuste fecha.
        let (count, focus) = (self.panes.len(), self.panes.focus());
        let emptied = (0..count)
            .filter(|&pane| self.panes.tabs_of(pane).iter().all(|id| !live.contains(id)))
            .min_by_key(|&pane| pane == focus);
        self.panes.reconcile(&live, current);
        if self.panes.len() < count {
            self.pane_closed = emptied;
        }
        let wanted = self.panes.focused_active();
        if wanted != current {
            self.active_from_panes();
            self.find = Default::default();
            self.focus_editor();
        }
    }

    /// `active` passa a ser a aba ativa do painel com o foco.
    fn active_from_panes(&mut self) {
        if let Some(id) = self.panes.focused_active()
            && let Some(index) = self.tabs.iter().position(|tab| tab.id() == id)
        {
            self.active = index;
        }
    }

    /// O foco do teclado vai para o painel: a paleta, a busca e os atalhos passam a agir na aba
    /// ativa dele.
    fn focus_pane(&mut self, pane: usize) {
        if !self.panes.focus_pane(pane) {
            return;
        }
        self.active_from_panes();
        self.find = Default::default();
        self.focus_editor();
        self.persist_session();
    }

    /// Divide a tela mostrando a aba ativa nos dois painéis (a mesma nota, em memória uma vez).
    fn split_active(&mut self, orientation: rustidian::panes::Orientation) {
        if let Some(id) = self.tabs.get(self.active).map(Tab::id) {
            self.split_tab(id, orientation);
        }
    }

    fn split_tab(&mut self, id: u64, orientation: rustidian::panes::Orientation) {
        if !self
            .tabs
            .iter()
            .any(|tab| tab.id() == id && !tab.document.is_blank())
        {
            return;
        }
        self.sync_panes();
        if self.panes.is_split() {
            // Já dividido: a aba também passa a aparecer num painel que ainda não a mostra.
            let target = (0..self.panes.len())
                .find(|pane| !self.panes.shows(*pane, id))
                .or_else(|| self.panes.other())
                .unwrap_or(0);
            self.panes.show_in(target, id);
        } else if !self.panes.split(orientation, id) {
            return;
        }
        self.active_from_panes();
        self.find = Default::default();
        self.focus_editor();
        self.persist_session();
    }

    /// Abre a nota no outro painel (cria a divisão se ainda não há). Se a nota já está aberta numa
    /// aba, é essa mesma aba que aparece no outro painel, então as duas vistas são uma nota só.
    fn open_note_in_other_pane(&mut self, path: &Path, orientation: rustidian::panes::Orientation) {
        self.sync_panes();
        let existing = self
            .tabs
            .iter()
            .find(|tab| tab.document.path == path)
            .map(Tab::id);
        let id = match existing {
            Some(id) => id,
            None => {
                let Some(vault) = &self.vault else {
                    return;
                };
                match vault.open_document(path) {
                    Ok(document) => {
                        let mut tab = Tab::new(document);
                        self.editor_preferences.apply(&mut tab);
                        tab.open_drawing_view();
                        let id = tab.id();
                        // Ainda sem painel: só o painel de destino vai listá-la.
                        self.tabs.push(tab);
                        id
                    }
                    Err(error) => {
                        self.error = Some(error);
                        return;
                    }
                }
            }
        };
        match self.panes.other() {
            Some(other) => self.panes.show_in(other, id),
            None => {
                if !self.panes.split(orientation, id) {
                    return;
                }
            }
        }
        if let Some(index) = self.tabs.iter().position(|tab| tab.id() == id) {
            self.tabs[index].show_document();
        }
        self.active_from_panes();
        self.cache = CommonMarkCache::default();
        self.find = Default::default();
        self.focus_editor();
        self.persist_session();
    }

    /// Fecha o painel: as abas dele passam para o vizinho; nenhuma nota é fechada.
    fn close_pane(&mut self, pane: usize) {
        if !self.panes.is_split() {
            return;
        }
        self.panes.close_pane(pane);
        self.pane_closed = Some(pane);
        self.active_from_panes();
        self.find = Default::default();
        self.focus_editor();
        self.persist_session();
    }

    /// Fecha a aba no painel. Se o outro painel também a mostra, ela só sai da lista deste; a
    /// nota continua aberta (e a pergunta de salvar só vem quando a última vista fecha).
    fn request_close_tab_in_pane(&mut self, pane: usize, index: usize) {
        let Some(id) = self.tabs.get(index).map(Tab::id) else {
            return;
        };
        if self.panes.is_split() && self.panes.shown_in(id) > 1 {
            self.panes.unshow(pane, id);
            match self.panes.tabs_of(pane).last().copied() {
                Some(next) => self.panes.show_in(pane, next),
                None => {
                    self.panes.close_pane(pane);
                    self.pane_closed = Some(pane);
                }
            }
            self.active_from_panes();
            self.focus_editor();
            self.persist_session();
            return;
        }
        self.request_close_tab(index);
    }

    /// O foco mudou de painel: o título e as propriedades de cada um vão junto com ele, ou o
    /// nome que estava sendo digitado num painel se perderia.
    fn align_pane_state(&mut self) {
        // Um painel fechou: fica o título e as propriedades do painel que sobrou. Ajusta aqui,
        // fora do desenho dos painéis, onde nada está trocado.
        if let Some(closed) = self.pane_closed.take() {
            if self.pane_state_owner == closed {
                self.swap_pane_state();
            }
            self.pane_title = Default::default();
            self.pane_properties = Default::default();
            self.pane_state_owner = self.panes.focus();
        }
        let focus = self.panes.focus();
        if self.pane_state_owner != focus {
            self.swap_pane_state();
            self.pane_state_owner = focus;
        }
    }

    fn swap_pane_state(&mut self) {
        std::mem::swap(&mut self.title, &mut self.pane_title);
        std::mem::swap(&mut self.properties, &mut self.pane_properties);
    }

    /// Roda `body` com a aba ativa do painel no lugar de `active`. O painel com o foco desenha
    /// como sempre; o outro não pega o cursor nem a busca do painel focado e usa o seu próprio
    /// jogo de análise do texto. Se o usuário agiu nele (clicou numa aba, abriu uma nova), ele
    /// passa a ser o painel com o foco.
    fn pane_scope(&mut self, pane: usize, body: impl FnOnce(&mut Self)) {
        self.align_pane_state();
        if pane == self.panes.focus() {
            body(self);
            return;
        }
        let Some(own) = self
            .panes
            .active_of(pane)
            .and_then(|id| self.tabs.iter().position(|tab| tab.id() == id))
        else {
            return;
        };
        let own_id = self.tabs[own].id();
        let backup = self.tabs.get(self.active).map(Tab::id);
        self.active = own;
        let focus = std::mem::take(&mut self.editor.focus);
        let jump = self.editor.jump.take();
        let reveal = self.editor.reveal.take();
        let find = std::mem::take(&mut self.find);
        let anchor = self.pending_anchor.take();
        self.editor.swap_caches(&mut self.pane_caches);
        self.swap_pane_state();
        body(self);
        self.swap_pane_state();
        self.editor.swap_caches(&mut self.pane_caches);
        // O pulo para um trecho e o "mostrar" são do painel com o foco, não deste.
        self.editor.jump = jump;
        self.editor.reveal = reveal;
        if self.tabs.get(self.active).map(Tab::id) == Some(own_id) {
            self.pending_anchor = anchor;
            self.find = find;
            self.editor.focus = focus;
            if let Some(index) = backup.and_then(|id| self.tabs.iter().position(|t| t.id() == id)) {
                self.active = index;
            }
        } else {
            // Mexeu na lista de abas deste painel: ele passa a ser o ativo.
            self.panes.focus_pane(pane);
            self.persist_session();
        }
    }

    /// O pedido de foco por clique: o painel sob o ponteiro, ao apertar o botão, fica com o foco.
    fn focus_pane_under_pointer(&mut self, ui: &egui::Ui, rects: &[egui::Rect]) {
        if self.dialog.is_some() || self.pending.is_some() {
            return;
        }
        let pressed = ui.input(|input| {
            input
                .pointer
                .any_pressed()
                .then(|| input.pointer.interact_pos())
                .flatten()
        });
        if let Some(position) = pressed
            && let Some(pane) = rects.iter().position(|rect| rect.contains(position))
            && pane != self.panes.focus()
        {
            self.focus_pane(pane);
        }
    }

    /// A área de edição dividida: um painel em cada retângulo e a divisória arrastável entre eles.
    fn split_content(&mut self, ui: &mut egui::Ui) {
        use rustidian::panes::{DIVIDER, Orientation};
        let area = ui.available_rect_before_wrap();
        let side = self.panes.orientation() == Orientation::Side;
        let total = if side { area.width() } else { area.height() };
        let sizes = self.panes.sizes(total);
        let mut rects = Vec::with_capacity(sizes.len());
        let mut at = if side { area.left() } else { area.top() };
        for size in &sizes {
            rects.push(if side {
                egui::Rect::from_min_max(
                    egui::pos2(at, area.top()),
                    egui::pos2(at + size, area.bottom()),
                )
            } else {
                egui::Rect::from_min_max(
                    egui::pos2(area.left(), at),
                    egui::pos2(area.right(), at + size),
                )
            });
            at += size + DIVIDER;
        }
        self.focus_pane_under_pointer(ui, &rects);
        self.pane_rects.clone_from(&rects);
        for (pane, rect) in rects.iter().enumerate() {
            let rect = *rect;
            ui.scope_builder(
                egui::UiBuilder::new()
                    .id_salt(("pane", pane))
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::Min)),
                |ui| {
                    ui.set_clip_rect(rect.intersect(ui.clip_rect()));
                    crate::ui_probe::record(ui.ctx(), format!("pane:{pane}"), rect);
                    self.pane_scope(pane, |app| app.pane_body(ui, pane));
                },
            );
        }
        let mut released = false;
        for divider in 0..rects.len().saturating_sub(1) {
            let rect = if side {
                egui::Rect::from_min_max(
                    egui::pos2(rects[divider].right(), area.top()),
                    egui::pos2(rects[divider + 1].left(), area.bottom()),
                )
            } else {
                egui::Rect::from_min_max(
                    egui::pos2(area.left(), rects[divider].bottom()),
                    egui::pos2(area.right(), rects[divider + 1].top()),
                )
            };
            crate::ui_probe::record(ui.ctx(), format!("pane-divider:{divider}"), rect);
            let response = ui
                .interact(
                    rect,
                    ui.scope_id().with(("pane-divider", divider)),
                    egui::Sense::drag(),
                )
                .on_hover_cursor(if side {
                    egui::CursorIcon::ResizeHorizontal
                } else {
                    egui::CursorIcon::ResizeVertical
                });
            if response.dragged() {
                let delta = response.drag_delta();
                self.panes
                    .drag(divider, if side { delta.x } else { delta.y }, total);
            }
            released |= response.drag_stopped();
            let color = if response.hovered() || response.dragged() {
                theme::interactive(ui)
            } else {
                ui.visuals().widgets.noninteractive.bg_stroke.color
            };
            let line = rect.center();
            ui.painter().line_segment(
                if side {
                    [
                        egui::pos2(line.x, rect.top()),
                        egui::pos2(line.x, rect.bottom()),
                    ]
                } else {
                    [
                        egui::pos2(rect.left(), line.y),
                        egui::pos2(rect.right(), line.y),
                    ]
                },
                Stroke::new(1.5, color),
            );
        }
        if released {
            self.persist_session();
        }
    }

    fn content(&mut self, ui: &mut egui::Ui) {
        self.sync_panes();
        self.align_pane_state();
        let background = ui.visuals().window_fill;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(background))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if self.open_picker.active() || self.image_request.is_some() {
                    ui.disable();
                }
                if self.loading_root.is_some() {
                    ui.centered_and_justified(|ui| {
                        ui.label("Abrindo cofre…");
                    });
                    return;
                }
                if self.focus_mode && self.panes.is_split() {
                    // O foco mostra um painel só: o que tem o cursor.
                    self.pane_rects.clear();
                    let focused = self.panes.focus();
                    self.pane_scope(focused, |app| app.pane_body(ui, focused));
                } else if self.panes.is_split() {
                    self.split_content(ui);
                } else {
                    self.pane_rects.clear();
                    self.pane_body(ui, 0);
                }
            });
    }

    /// Uma faixa de abas e o que ela mostra: o corpo de um painel (o único, sem divisão).
    fn pane_body(&mut self, ui: &mut egui::Ui, pane: usize) {
        {
            {
                if !self.focus_mode {
                    self.tab_strip(ui, pane);
                }
                if self.view() == View::Graph {
                    egui::Frame::NONE
                        .inner_margin(theme::space::margin(theme::space::M, theme::space::M))
                        .show(ui, |ui| self.graph_view(ui, false));
                    return;
                }
                if self
                    .tabs
                    .get(self.active)
                    .is_none_or(|tab| tab.document.is_blank())
                {
                    ui.vertical_centered(|ui| {
                        ui.add_space((ui.available_height() * 0.35).max(60.0));
                        ui.label(
                            RichText::new(if self.loading.is_some() {
                                "Abrindo cofre…"
                            } else {
                                "Nenhum arquivo aberto"
                            })
                            .size(24.0),
                        );
                        ui.add_space(theme::space::XL);
                        if ui.link("Criar nova nota (Ctrl+N)").clicked() {
                            self.create_note();
                        }
                        if ui.link("Ir para o arquivo (Ctrl+O)").clicked() {
                            self.ask(Dialog::QuickOpen);
                        }
                        if !self.tabs.is_empty() && ui.link("Fechar").clicked() {
                            self.close_tab(self.active);
                        }
                    });
                    return;
                }
                if self.graph.local_open
                    && !self.focus_mode
                    && self.local_graph_available()
                    && pane == self.panes.focus()
                {
                    let maximum = (ui.available_width() - 180.0).max(160.0);
                    egui::Panel::right("local-graph-pane")
                        .default_size(440.0)
                        .size_range(160.0..=maximum)
                        .resizable(true)
                        .frame(
                            egui::Frame::side_top_panel(ui.style())
                                .inner_margin(theme::space::margin(theme::space::INSET, 0.0)),
                        )
                        .show(ui, |ui| {
                            crate::ui_probe::record(ui.ctx(), "local-graph-pane", ui.max_rect());
                            self.graph_view(ui, true);
                        });
                }
                egui::Frame::NONE
                    .inner_margin(theme::space::margin(theme::space::M, 0.0))
                    .show(ui, |ui| {
                        // O foco esconde também a faixa de voltar, avançar e modo da nota.
                        if self.focus_mode {
                            return;
                        }
                        ui.allocate_ui_with_layout(
                            egui::vec2(
                                ui.available_width(),
                                theme::space::CONTROL + 2.0 * theme::space::XS,
                            ),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                if ui
                                    .add_enabled_ui(
                                        self.tabs[self.active].history.can_back(),
                                        |ui| {
                                            icon_button(ui, Icon::Back, "Navigate back · Alt+Left")
                                        },
                                    )
                                    .inner
                                    .clicked()
                                {
                                    self.navigate(true);
                                }
                                if ui
                                    .add_enabled_ui(
                                        self.tabs[self.active].history.can_forward(),
                                        |ui| {
                                            icon_button(
                                                ui,
                                                Icon::Forward,
                                                "Navigate forward · Alt+Right",
                                            )
                                        },
                                    )
                                    .inner
                                    .clicked()
                                {
                                    self.navigate(false);
                                }
                                let path = rustidian::paths::header_path(
                                    &self.tabs[self.active].document.path,
                                )
                                .replace('/', " / ");
                                let available = ui.available_width();
                                // Icon buttons on the right: two, or four for images.
                                let icons = if self.tabs[self.active].document.is_image() {
                                    4.0
                                } else {
                                    2.0
                                };
                                let actions_width = icons * theme::space::CONTROL
                                    + (icons - 1.0) * theme::space::S
                                    + theme::space::S
                                    + if self.board_mode().is_some() {
                                        MODE_SELECTOR_WIDTH + theme::space::M
                                    } else {
                                        0.0
                                    };
                                ui.allocate_ui_with_layout(
                                    egui::vec2(
                                        (available - actions_width).max(20.0),
                                        theme::space::CONTROL,
                                    ),
                                    Layout::left_to_right(Align::Center)
                                        .with_main_align(Align::Center),
                                    |ui| {
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(
                                                (available - actions_width).max(20.0),
                                                theme::space::CONTROL,
                                            ),
                                            egui::Sense::hover(),
                                        );
                                        let galley = egui::WidgetText::from(
                                            RichText::new(path).size(13.0).weak(),
                                        )
                                        .into_galley(
                                            ui,
                                            Some(egui::TextWrapMode::Truncate),
                                            rect.width(),
                                            FontId::proportional(13.0),
                                        );
                                        let position = rect.center() - galley.size() / 2.0;
                                        ui.painter().galley(
                                            position,
                                            galley,
                                            ui.visuals().weak_text_color(),
                                        );
                                    },
                                );
                                // Nota | Quadro | Lista: o mesmo assunto em três jeitos de ver.
                                let focused = !self.panes.is_split() || pane == self.panes.focus();
                                if let Some(target) = self.mode_selector(ui, focused) {
                                    self.go_to_mode(target);
                                }
                                if self.tabs[self.active].document.is_image() {
                                    use rustidian::tab::ImageScale;
                                    for (label, scale) in
                                        [("Fit", ImageScale::Fit), ("100%", ImageScale::Actual)]
                                    {
                                        let response = ui.selectable_label(
                                            self.tabs[self.active].image_scale == scale,
                                            rustidian::i18n::t(label),
                                        );
                                        crate::ui_probe::record(
                                            ui.ctx(),
                                            format!("image-scale:{label}"),
                                            response.rect,
                                        );
                                        if response.clicked() {
                                            self.tabs[self.active].image_scale = scale;
                                        }
                                    }
                                    let more = icon_button(ui, Icon::More, "More options");
                                    egui::Popup::menu(&more).show(|ui| {
                                        theme::menu_style(ui);
                                        for (label, dialog) in [
                                            ("Rename or move…", Dialog::RenameNote),
                                            ("Delete file", Dialog::TrashNote),
                                        ] {
                                            let activated = if dialog == Dialog::TrashNote {
                                                theme::delete_menu_item(ui, label).1
                                            } else {
                                                ui.button(rustidian::i18n::t(label)).clicked()
                                            };
                                            if activated {
                                                self.ask_file(
                                                    dialog,
                                                    self.tabs[self.active].document.path.clone(),
                                                );
                                                ui.close();
                                            }
                                        }
                                    });
                                    return;
                                }
                                let reading = self.view() == View::Read;
                                if icon_button(
                                    ui,
                                    if reading { Icon::Edit } else { Icon::Reading },
                                    if reading {
                                        "Current view: reading\nClick to edit · Ctrl+E"
                                    } else {
                                        "Current view: editing\nClick to read · Ctrl+E"
                                    },
                                )
                                .clicked()
                                {
                                    self.toggle_reading();
                                }
                                let more = icon_button(ui, Icon::More, "More options");
                                egui::Popup::menu(&more).show(|ui| {
                                    theme::menu_style(ui);
                                    if ui.button("Salvar · Ctrl+S").clicked() {
                                        self.encerrar_desenhos(true);
                                        self.save(self.active);
                                        ui.close();
                                    }
                                    if ui.button("Salvar uma cópia…").clicked() {
                                        self.ask(Dialog::SaveCopy);
                                        ui.close();
                                    }
                                    if self.export_available() {
                                        for (label, format) in [
                                            ("Export as HTML…", crate::export_ui::Format::Html),
                                            ("Export as PDF…", crate::export_ui::Format::Pdf),
                                        ] {
                                            let response = ui.button(rustidian::i18n::t(label));
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("note-menu:{label}"),
                                                response.rect,
                                            );
                                            if response.clicked() {
                                                self.start_export(format);
                                                ui.close();
                                            }
                                        }
                                    }
                                    ui.separator();
                                    for (label, dialog) in [
                                        ("Rename or move…", Dialog::RenameNote),
                                        ("Delete file", Dialog::TrashNote),
                                    ] {
                                        let (response, activated) = if dialog == Dialog::TrashNote {
                                            theme::delete_menu_item(ui, label)
                                        } else {
                                            let response = ui.button(rustidian::i18n::t(label));
                                            let activated = response.clicked();
                                            (response, activated)
                                        };
                                        crate::ui_probe::record(
                                            ui.ctx(),
                                            format!("note-menu:{label}"),
                                            response.rect,
                                        );
                                        if activated {
                                            self.ask_file(
                                                dialog,
                                                self.tabs[self.active].document.path.clone(),
                                            );
                                            ui.close();
                                        }
                                    }
                                    ui.separator();
                                    for (label, view) in [
                                        ("Modo de leitura", View::Read),
                                        ("Pré-visualização ao vivo", View::Live),
                                        ("Edição do código-fonte", View::Source),
                                        ("Dividir código-fonte e pré-visualização", View::Split),
                                    ] {
                                        if ui.selectable_label(self.view() == view, label).clicked()
                                        {
                                            self.set_view(view);
                                            ui.close();
                                        }
                                    }
                                    ui.separator();
                                    if ui.button(rustidian::commands::OPEN_GRAPH).clicked() {
                                        self.open_global_graph();
                                        ui.close();
                                    }
                                    if self.local_graph_available()
                                        && ui
                                            .button(rustidian::commands::OPEN_LOCAL_GRAPH)
                                            .clicked()
                                    {
                                        self.graph.local_open = true;
                                        ui.close();
                                    }
                                });
                            },
                        );
                    });
                self.document_view(ui);
            }
        }
    }

    fn document_view(&mut self, ui: &mut egui::Ui) {
        let view = self.view();
        if view == View::Graph {
            return;
        }
        if self.active >= self.tabs.len() {
            return;
        }
        // Nota no renomear em andamento: só para leitura até ele terminar.
        if self.rename_locked(&self.tabs[self.active].document.path) {
            ui.disable();
        }
        // O que acabou de entrar nesta aba (também um quadro ou uma imagem, para a volta deles
        // contar) pode ter mudado no disco enquanto estava fechado.
        if let Some(vault) = &self.vault {
            let tab = &self.tabs[self.active];
            let last = egui::Id::unique(("note-history-checked", tab.id()));
            if ui.data(|data| data.get_temp::<PathBuf>(last)).as_ref() != Some(&tab.document.path) {
                ui.data_mut(|data| data.insert_temp(last, tab.document.path.clone()));
                crate::editor_ui::forget_stale_history(ui.ctx(), &vault.root, &tab.document);
            }
        }
        let (before, after) = self.tabs.split_at_mut(self.active);
        let (tab, after) = after.split_first_mut().expect("active tab was checked");
        if crate::canvas_ui::is_canvas_tab(tab) {
            self.pending_anchor = None;
            let job = self.rename_job.as_ref();
            let locked = |path: &Path| job.is_some_and(|job| job.locks(path));
            let mut notes = crate::canvas_notes::Notes::new(
                self.vault.as_ref(),
                before,
                after,
                &mut self.card_tabs,
            )
            .with_read_only(&locked);
            let outcome = self.canvases.show(ui, tab, &mut notes);
            if let Some(error) = outcome.error {
                self.error = Some(error);
            }
            if let Some(request) = outcome.to_note {
                let board = tab.document.path.clone();
                let made = match self.vault.as_mut() {
                    Some(vault) => write_new_note(
                        vault,
                        board.parent().unwrap_or(Path::new("")),
                        &request.text,
                        |taken| rustidian::board_note::note_file_name(&request.text, taken),
                    ),
                    None => Err("Abra um cofre primeiro.".to_owned()),
                };
                match made {
                    Ok(path) => {
                        let slashed = path.to_string_lossy().replace('\\', "/");
                        if self
                            .canvases
                            .convert_to_note(tab, &request.node_id, &slashed)
                        {
                            self.status = format!(
                                "Cartão transformado na nota {} (desfazer volta o cartão de texto; a nota fica)",
                                path.display()
                            );
                        }
                        self.refresh_file_views();
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            if let Some(target) = outcome.aside {
                self.open_note_in_other_pane(
                    Path::new(&target),
                    rustidian::panes::Orientation::Side,
                );
            }
            if outcome.export_list {
                self.export_board_list();
            }
            if let Some(target) = outcome.follow {
                self.follow_link(&target);
            }
            return;
        }
        // Um quadro que saiu da tela (modo código-fonte) fecha o campo aberto, já no texto.
        self.canvases.encerrar_edicao(tab);
        // O desenho do Excalidraw: a vista devolve o texto novo ao fim de cada gesto, e ele segue
        // o salvar de sempre. Com a edição desligada, é só para ver.
        if tab.is_drawing_tab() {
            self.pending_anchor = None;
            // O minimapa e a coluna recolhida moram nas preferências, e voltam com o cofre.
            self.desenhos.minimapa = self.editor_preferences.excalidraw_minimap;
            self.desenhos.painel_recolhido = self.editor_preferences.excalidraw_panel_collapsed;
            let outcome = self.desenhos.show(
                ui,
                tab.id(),
                &tab.document.path,
                &tab.document.text,
                self.vault.as_ref(),
                self.editor_preferences.excalidraw_edit,
            );
            if crate::ui_probe::enabled() {
                for (name, rect) in &outcome.marcas {
                    crate::ui_probe::record(ui.ctx(), *name, *rect);
                }
            }
            if let Some(texto) = outcome.novo_texto {
                tab.document.text = texto;
                tab.edited();
                ui.ctx().request_repaint();
            }
            if let Some(error) = outcome.erro {
                self.error = Some(error);
            }
            if let Some(notice) = outcome.aviso {
                self.status = notice;
            }
            if outcome.ver_markdown {
                self.set_view(View::Source);
            }
            if let Some(target) = outcome.seguir {
                self.follow_link(&target);
            }
            if self.desenhos.minimapa != self.editor_preferences.excalidraw_minimap
                || self.desenhos.painel_recolhido
                    != self.editor_preferences.excalidraw_panel_collapsed
            {
                self.editor_preferences.excalidraw_minimap = self.desenhos.minimapa;
                self.editor_preferences.excalidraw_panel_collapsed = self.desenhos.painel_recolhido;
                self.persist_session();
            }
            return;
        }
        let open_notes: Vec<_> = before
            .iter()
            .chain(after.iter())
            .map(|tab| (tab.document.path.as_path(), tab.document.text.as_str()))
            .collect();
        if tab.document.is_image() {
            self.pending_anchor = None;
            if let Some(vault) = &self.vault {
                crate::image_view::show(
                    ui,
                    &vault.root.join(&tab.document.path),
                    ui.scope_id().with(("image", tab.id(), &tab.document.path)),
                    tab.image_scale,
                );
            }
            return;
        }
        let id = ui
            .scope_id()
            .with(("note-editor", tab.id(), tab.editor_path()));
        // Onde os comandos de título leem o cursor: o editor desta aba que teve o foco por último.
        let caret_key = egui::Id::unique(("note-caret", tab.id()));
        if self.editor.has_focus(ui.ctx(), id)
            || ui
                .data(|data| data.get_temp::<egui::Id>(caret_key))
                .is_none()
        {
            ui.data_mut(|data| data.insert_temp(caret_key, id));
        }
        if let Some(vault) = &self.vault {
            let shared =
                crate::editor_ui::document_history(ui.ctx(), &vault.root, &tab.document.path);
            let mut state =
                egui::widgets::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            state.share_undoer_with(&shared);
            #[cfg(feature = "agente")]
            crate::terminal_ui::note_context(
                ui.ctx(),
                &vault.root,
                &tab.document.path,
                &tab.document.text,
                state.cursor.char_range(),
            );
            let history_key =
                ui.input(|input| input.key_pressed(Key::Z) || input.key_pressed(Key::Y));
            let allowed = history_key
                && self.dialog.is_none()
                && self.pending.is_none()
                && !self.open_picker.active()
                && !self.vault_manager.open
                && !self.workspace_manager.open
                && !self.tarefas.open
                && !self.recovery_manager.active()
                && !self.escritor.active()
                && !self.file_move.active()
                && !self.replace.active()
                && ui.is_enabled()
                && ui.memory(|memory| memory.allows_interaction(ui.layer_id()));
            let in_note = self.editor.has_focus(ui.ctx(), id)
                || crate::table_layout::has_focus(ui.ctx(), &tab.document.path);
            let unfocused = !ui.ctx().egui_wants_keyboard_input();
            let shortcuts = allowed && (in_note || view == View::Read && unfocused);
            while crate::table_layout::history(
                ui.ctx(),
                &tab.document.path,
                &tab.document.text,
                &mut state,
                shortcuts,
            ) {}
            if shortcuts && view == View::Read {
                undo_resolved_comment(ui, tab, &mut state);
            }
            // Com o cursor no corpo, num valor do painel de propriedades, ou em lugar nenhum.
            // Dividido, só o painel com o foco responde.
            if allowed
                && matches!(view, View::Live | View::Read)
                && (in_note || unfocused || self.properties.editing(ui.ctx()))
                && self
                    .panes
                    .active_of(self.panes.focus())
                    .is_none_or(|id| id == tab.id())
            {
                let in_field = self.properties.editing(ui.ctx());
                crate::editor_ui::undo_property_edit(ui, tab, &mut state, in_field, in_note);
            }
            state.store(ui.ctx(), id);
        }
        crate::editor_ui::find_bar(ui, &mut self.find, tab, id);
        let mut follow = None;
        self.editor
            .comment_author
            .clone_from(&self.editor_preferences.comment_author);
        let anchor = self.pending_anchor.take();
        let mut add_property = false;
        let mut renamed_title = None;
        let title = tab.document.title();
        let mut area = ScrollArea::vertical()
            .id_salt(("document", tab.id(), tab.editor_path()))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .auto_shrink([false, false]);
        // A tab restored from the last session returns to where it was read, once.
        if let Some(offset) = tab.restore_scroll.take() {
            area = area.vertical_scroll_offset(offset);
        }
        let scroll_id =
            ui.make_persistent_id(egui::IdSalt::new(("document", tab.id(), tab.editor_path())));
        let focus = self.focus_mode;
        // No foco, meia altura de folga no fim: as últimas linhas também sobem ao meio da tela.
        let end_padding = if focus {
            (self.focus_viewport_height * 0.5).max(80.0)
        } else {
            80.0
        };
        let area = self.selection_scroll.apply(ui.ctx(), scroll_id, area);
        let scroll = self.page_pan.scroll_area(scroll_id, area).show(ui, |ui| {
            theme::document_style(ui, self.document_font_size);
            let width = ui.available_width();
            // O foco usa sempre a largura de leitura, mesmo com ela desligada nas configurações.
            let content_width = if self.editor_preferences.readable_line_length || focus {
                width.min(920.0)
            } else {
                width
            }
            .min((width - 48.0).max(100.0));
            crate::ui_probe::metric(ui.ctx(), "document-content-width", content_width);
            let margin = ((width - content_width) / 2.0).max(0.0);
            if view == View::Split {
                ui.columns(2, |columns| {
                    follow = self.editor.show(
                        &mut columns[0],
                        tab,
                        id,
                        &mut self.find,
                        &mut self.files,
                        self.vault.as_mut(),
                        &open_notes,
                    );
                    let preview_link = preview::show(
                        &mut columns[1],
                        &mut self.cache,
                        tab,
                        anchor.as_deref(),
                        self.vault.as_ref(),
                    );
                    follow = follow.take().or(preview_link);
                });
            } else {
                ui.horizontal_top(|ui| {
                    ui.add_space(margin);
                    ui.allocate_ui_with_layout(
                        egui::vec2(content_width, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(content_width);
                            ui.add_space(32.0); // obsidian metric: document top
                            // A nota que já abre com `# <nome>` não repete o nome em cima
                            // (fora enquanto o nome está sendo editado).
                            let inline_title = self.editor_preferences.inline_title
                                && (self.title.editing_for(&tab.document.path)
                                    || !rustidian::editor::opens_with_title(
                                        &tab.document.text,
                                        &title,
                                    ));
                            if inline_title
                                && let Some(name) = self.title.show(ui, &tab.document.path, &title)
                            {
                                renamed_title = Some((tab.document.path.clone(), name));
                            }
                            if self.title.take_body_focus() {
                                self.editor.focus = true;
                            }
                            if inline_title {
                                ui.add_space(16.218); // obsidian metric: inline title gap
                            }
                            if matches!(view, View::Live | View::Read) {
                                add_property = crate::editor_ui::slow(
                                    "properties",
                                    tab.document.text.len(),
                                    || {
                                        let root =
                                            self.vault.as_ref().map(|vault| vault.root.as_path());
                                        self.properties.show(ui, tab, root)
                                    },
                                );
                            }
                            if view == View::Read {
                                follow = preview::show(
                                    ui,
                                    &mut self.cache,
                                    tab,
                                    anchor.as_deref(),
                                    self.vault.as_ref(),
                                );
                            } else {
                                let bytes = tab.document.text.len();
                                follow = crate::editor_ui::slow("editor show", bytes, || {
                                    self.editor.show(
                                        ui,
                                        tab,
                                        id,
                                        &mut self.find,
                                        &mut self.files,
                                        self.vault.as_mut(),
                                        &open_notes,
                                    )
                                });
                            }
                            ui.add_space(ui.available_height().max(end_padding));
                        },
                    );
                });
            }
        });
        crate::ui_probe::record(ui.ctx(), "document-viewport", scroll.inner_rect);
        self.focus_viewport_height = scroll.inner_rect.height();
        self.page_pan.viewport(&scroll);
        self.selection_scroll.after_show(ui.ctx(), id, &scroll);
        crate::ui_probe::metric(
            ui.ctx(),
            "document-scroll-y",
            scroll.state.clamped_offset().y,
        );
        // Remembered for the session file, so a restart returns to this spot.
        tab.scroll_y = scroll.state.clamped_offset().y;
        if let Some((source, name)) = renamed_title {
            if name.is_empty() || name.contains(['/', '\\']) || matches!(name.as_str(), "." | "..")
            {
                self.error = Some("Digite um nome de arquivo sem separadores de pasta.".into());
                self.title.reject();
            } else {
                let extension = source
                    .extension()
                    .and_then(|value| value.to_str())
                    .unwrap_or("md");
                let target = source.with_file_name(format!("{name}.{extension}"));
                let previous = self.dialog_path.replace(source);
                let previous_input =
                    std::mem::replace(&mut self.dialog_input, target.display().to_string());
                if !self.submit_dialog(Dialog::RenameNote) {
                    self.title.reject();
                }
                self.dialog_path = previous;
                self.dialog_input = previous_input;
            }
        }
        if add_property {
            self.ask(Dialog::AddProperty);
        }
        if let Some(request) = self.editor.block_completion.take()
            && let Err(error) = self.complete_block_link(ui.ctx(), request)
        {
            self.error = Some(error);
            self.focus_editor();
        }
        for action in std::mem::take(&mut self.editor.embed_actions) {
            self.apply_preview_action(ui.ctx(), Some(action));
        }
        if let Some(target) = self.properties.follow.take().or(follow) {
            self.follow_link(&target);
        }
    }

    fn complete_block_link(
        &mut self,
        ctx: &egui::Context,
        request: crate::editor_ui::BlockCompletion,
    ) -> Result<(), String> {
        if self.refuse_while_renaming() {
            return Ok(());
        }
        self.settle_saves();
        let source_index = self
            .tabs
            .iter()
            .position(|tab| tab.id() == request.tab)
            .ok_or("A aba de origem não está mais aberta.")?;
        let source = self.tabs[source_index].document.clone();
        let query = format!("[[{}", request.completion.query);
        let typed = source
            .text
            .get(request.completion.range.clone())
            .ok_or("O link mudou. Escolha o bloco de novo.")?;
        if !typed.starts_with(&query) {
            return Err("O link mudou. Escolha o bloco de novo.".into());
        }
        let target_indices: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(index, tab)| (tab.document.path == request.path).then_some(index))
            .collect();
        let target = if let Some(&index) = target_indices.first() {
            self.tabs[index].document.clone()
        } else {
            self.vault
                .as_ref()
                .ok_or("Nenhum cofre aberto.")?
                .read(&request.path)?
        };
        if target.text.get(request.block.range.clone()) != Some(request.block.text.as_str())
            || target_indices
                .iter()
                .any(|&index| self.tabs[index].document.text != target.text)
            || self
                .tabs
                .iter()
                .any(|tab| tab.document.path == source.path && tab.document.text != source.text)
        {
            return Err("O bloco ou um rascunho aberto mudou. Escolha o bloco de novo; nada foi sobrescrito.".into());
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let mut id = format!("r{stamp:x}");
        while rustidian::structure::find_anchor(&target.text, &format!("^{id}")).is_some() {
            id.push('a');
        }
        let (position, insertion) = request.block.id_edit(&id);
        let mut changed = target.clone();
        if position > changed.text.len() || !changed.text.is_char_boundary(position) {
            return Err("O bloco mudou. Escolha-o de novo.".into());
        }
        changed.text.insert_str(position, &insertion);
        let mut completion = request.completion;
        let destination = format!("{}{id}", request.prefix);
        let mut caret = None;
        if source.path == target.path {
            if position <= completion.range.start {
                completion.range.start += insertion.len();
                completion.range.end += insertion.len();
            }
            caret = Some(rustidian::editor::complete_link(
                &mut changed.text,
                &completion,
                &destination,
            ));
        }
        // A failed target write leaves both drafts and the link untouched.
        self.vault
            .as_mut()
            .ok_or("Nenhum cofre aberto.")?
            .save(&mut changed)?;
        let root = self.vault.as_ref().expect("vault was checked").root.clone();
        crate::editor_ui::record_document_edit(ctx, &root, &target, &changed);
        for &index in &target_indices {
            self.tabs[index].replace(changed.clone());
        }
        if source.path != target.path {
            let mut after = source.clone();
            caret = Some(rustidian::editor::complete_link(
                &mut after.text,
                &completion,
                &destination,
            ));
            crate::editor_ui::record_document_edit(ctx, &root, &source, &after);
            for tab in &mut self.tabs {
                if tab.document.path == source.path {
                    tab.document.text.clone_from(&after.text);
                    tab.edited();
                }
            }
        }
        self.editor.jump = caret;
        self.active = source_index;
        self.focus_editor();
        self.refresh_file_views();
        self.error = None;
        self.status = "Referência de bloco inserida".into();
        Ok(())
    }

    fn tab_strip(&mut self, ui: &mut egui::Ui, pane: usize) {
        crate::ui_probe::metric(ui.ctx(), "tab-count", self.tabs.len() as f32);
        let mut close = None;
        let mut close_others = None;
        let mut close_right = None;
        let mut pin = None;
        let mut moved = None;
        let mut split_tab: Option<(u64, rustidian::panes::Orientation)> = None;
        let mut ask_close = None;
        // As abas que este painel lista (todas, se não há divisão), pelo índice em `tabs`.
        let visible: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| self.panes.shows(pane, tab.id()))
            .map(|(index, _)| index)
            .collect();
        let focused_pane = !self.panes.is_split() || pane == self.panes.focus();
        // Em linha, o botão do painel lateral direito fica no último painel; em coluna, no de cima.
        let show_chrome = !self.panes.is_split()
            || match self.panes.orientation() {
                rustidian::panes::Orientation::Side => pane + 1 == self.panes.len(),
                rustidian::panes::Orientation::Stacked => pane == 0,
            };
        let strip = egui::Frame::NONE
            .fill(ui.visuals().panel_fill)
            .inner_margin(theme::space::margin(theme::space::S, 0.0))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing = egui::vec2(theme::space::XS, 0.0);
                ui.horizontal(|ui| {
                    let count = visible.len().max(1) as f32;
                    // With no tabs the strip takes no room, so New tab sits at the left as in Obsidian.
                    let width = if visible.is_empty() {
                        0.0
                    } else {
                        (ui.available_width() - 148.0)
                            .max(80.0)
                            .min(200.0 * count + 4.0 * (count - 1.0))
                    };
                    let tab_width = ((width - 4.0 * (count - 1.0)) / count).clamp(32.0, 200.0);
                    let selected = self.tabs.get(self.active);
                    let reveal_key = (
                        selected.map_or(0, Tab::id),
                        selected.map(|tab| tab.document.path.clone()),
                        visible.len(),
                        width.to_bits(),
                    );
                    let state_id = ui.scope_id().with("tab-reveal");
                    let reveal_active = ui.data_mut(|data| {
                        let changed = data
                            .get_temp::<(u64, Option<PathBuf>, usize, u32)>(state_id)
                            .as_ref()
                            != Some(&reveal_key);
                        data.insert_temp(state_id, reveal_key);
                        changed
                    });
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, theme::space::CONTROL + 2.0 * theme::space::XS),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_min_size(egui::vec2(
                                width,
                                theme::space::CONTROL + 2.0 * theme::space::XS,
                            ));
                            ScrollArea::horizontal()
                                .id_salt("tab-strip")
                                .max_height(40.0)
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| {
                                    ui.add_space(theme::space::S);
                                    ui.horizontal(|ui| {
                                        for &index in &visible {
                                            let tab = &self.tabs[index];
                                            let (_, rect) =
                                                ui.allocate_space(egui::vec2(tab_width, 33.0));
                                            let response = ui.interact(
                                                rect,
                                                ui.scope_id().with(("tab", tab.id())),
                                                egui::Sense::click_and_drag(),
                                            );
                                            response.dnd_set_drag_payload(DraggedTab(tab.id()));
                                            if response.drag_started() {
                                                self.active = index;
                                                self.editor.focus = false;
                                                response.request_focus();
                                            }
                                            response.widget_info(|| {
                                                egui::WidgetInfo::selected(
                                                    egui::Role::Tab,
                                                    ui.is_enabled(),
                                                    index == self.active,
                                                    tab.title(),
                                                )
                                            });
                                            let active = index == self.active;
                                            let show_close = tab.pinned
                                                || active
                                                || ui.rect_contains_pointer(rect);
                                            if active
                                                && reveal_active
                                                && !egui::DragAndDrop::has_payload_of_type::<
                                                    DraggedTab,
                                                >(
                                                    ui.ctx()
                                                )
                                            {
                                                ui.scroll_to_rect_animation(
                                                    rect,
                                                    Some(Align::Center),
                                                    egui::style::ScrollAnimation::none(),
                                                );
                                            }
                                            if rect.intersects(ui.clip_rect()) {
                                                let probe_path =
                                                    tab.document.path.display().to_string();
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    format!("tab:{probe_path}"),
                                                    rect.intersect(ui.clip_rect()),
                                                );
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    format!("tab-full:{probe_path}"),
                                                    rect,
                                                );
                                            }
                                            // Com a tela dividida, só a aba do painel que recebe o
                                            // teclado fica "levantada" (fundo da página, texto
                                            // cheio); a do outro painel fica rasa e esmaecida.
                                            let raised = active && focused_pane;
                                            if raised || response.hovered() {
                                                ui.painter().rect_filled(
                                                    rect,
                                                    6,
                                                    if raised {
                                                        ui.visuals().window_fill
                                                    } else {
                                                        ui.visuals().widgets.hovered.weak_bg_fill
                                                    },
                                                );
                                            }
                                            // O ponto de "não gravado" fica antes do título, na cor do
                                            // tema (acento, aviso ou erro) e com dica e nome acessível.
                                            let dirty = tab.document.dirty();
                                            let dot_room = if dirty { 14.0 } else { 0.0 };
                                            if dirty {
                                                let color = theme::unsaved_dot_color(
                                                    ui,
                                                    self.autosave_enabled,
                                                    self.has_conflict(tab.id()),
                                                    tab.autosave_failed,
                                                );
                                                theme::unsaved_dot_at(
                                                    ui,
                                                    egui::Rect::from_center_size(
                                                        egui::pos2(
                                                            rect.left() + 14.0,
                                                            rect.center().y,
                                                        ),
                                                        egui::vec2(10.0, 10.0),
                                                    ),
                                                    ui.scope_id().with(("tab-dot", tab.id())),
                                                    color,
                                                    rustidian::i18n::salvar::PONTO_DA_ABA,
                                                );
                                            }
                                            let galley = egui::WidgetText::from(
                                                RichText::new(tab.title()).size(13.0),
                                            )
                                            .into_galley(
                                                ui,
                                                Some(egui::TextWrapMode::Truncate),
                                                (tab_width
                                                    - dot_room
                                                    - if show_close { 46.0 } else { 20.0 })
                                                .max(1.0),
                                                FontId::proportional(13.0),
                                            );
                                            ui.painter().galley(
                                                egui::pos2(
                                                    rect.left() + 10.0 + dot_room,
                                                    rect.center().y - galley.size().y / 2.0,
                                                ),
                                                galley,
                                                if active && !focused_pane {
                                                    ui.visuals().weak_text_color()
                                                } else {
                                                    ui.visuals().text_color()
                                                },
                                            );
                                            let cross = egui::Rect::from_center_size(
                                                rect.right_center() - egui::vec2(16.0, 0.0),
                                                egui::vec2(24.0, 26.0),
                                            );
                                            let closing = ui
                                                .interact(
                                                    cross,
                                                    ui.scope_id().with(("close-tab", tab.id())),
                                                    egui::Sense::click(),
                                                )
                                                .on_hover_text(if tab.pinned {
                                                    "Desafixar"
                                                } else {
                                                    "Fechar aba · Ctrl+W"
                                                });
                                            if show_close {
                                                theme::control_feedback(ui, &closing);
                                                theme::icon_image(
                                                    if tab.pinned {
                                                        Icon::Pin
                                                    } else {
                                                        Icon::Close
                                                    },
                                                    if closing.hovered() {
                                                        ui.visuals().text_color()
                                                    } else if tab.pinned {
                                                        theme::accent(ui)
                                                    } else {
                                                        ui.visuals().weak_text_color()
                                                    },
                                                )
                                                .fit_to_exact_size(egui::vec2(12.0, 12.0))
                                                .paint_at(
                                                    ui,
                                                    egui::Rect::from_center_size(
                                                        cross.center(),
                                                        egui::vec2(12.0, 12.0),
                                                    ),
                                                );
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    format!(
                                                        "{}:{}",
                                                        if tab.pinned {
                                                            "unpin-tab"
                                                        } else {
                                                            "close-tab"
                                                        },
                                                        tab.document.path.display()
                                                    ),
                                                    cross,
                                                );
                                            }
                                            if closing.clicked() {
                                                if tab.pinned {
                                                    pin = Some(index);
                                                } else {
                                                    close = Some(index);
                                                }
                                            } else if closing.middle_clicked()
                                                || response.middle_clicked()
                                            {
                                                // Não é um gesto padrão: pergunta antes. A aba
                                                // fixada o ignora.
                                                if !tab.pinned {
                                                    ask_close = Some(tab.id());
                                                }
                                            } else if response.clicked() {
                                                self.active = index;
                                                self.editor.focus = false;
                                                response.request_focus();
                                            }
                                            if response.has_focus() {
                                                ui.memory_mut(|memory| {
                                                    memory.set_focus_lock_filter(
                                                        response.id,
                                                        egui::EventFilter {
                                                            horizontal_arrows: true,
                                                            ..Default::default()
                                                        },
                                                    );
                                                });
                                                let here = visible
                                                    .iter()
                                                    .position(|shown| *shown == index)
                                                    .unwrap_or(0);
                                                let target = ui.input_mut(|input| {
                                                    if input.consume_key(
                                                        egui::Modifiers::NONE,
                                                        Key::ArrowLeft,
                                                    ) {
                                                        Some(
                                                            visible[(here + visible.len() - 1)
                                                                % visible.len()],
                                                        )
                                                    } else if input.consume_key(
                                                        egui::Modifiers::NONE,
                                                        Key::ArrowRight,
                                                    ) {
                                                        Some(visible[(here + 1) % visible.len()])
                                                    } else if input.consume_key(
                                                        egui::Modifiers::NONE,
                                                        Key::Home,
                                                    ) {
                                                        Some(visible[0])
                                                    } else if input.consume_key(
                                                        egui::Modifiers::NONE,
                                                        Key::End,
                                                    ) {
                                                        Some(visible[visible.len() - 1])
                                                    } else {
                                                        None
                                                    }
                                                });
                                                if let Some(target) = target {
                                                    self.active = target;
                                                    self.editor.focus = false;
                                                    ui.memory_mut(|memory| {
                                                        memory.request_focus(
                                                            ui.scope_id().with((
                                                                "tab",
                                                                self.tabs[target].id(),
                                                            )),
                                                        )
                                                    });
                                                    ui.ctx().request_repaint();
                                                }
                                            }
                                            // The note's full path; a blank tab has none to copy.
                                            let copy_target = if tab.document.is_blank() {
                                                None
                                            } else {
                                                self.vault.as_ref().map(|vault| {
                                                    vault.root.join(&tab.document.path)
                                                })
                                            };
                                            response.context_menu(|ui| {
                                                theme::menu_style(ui);
                                                let action =
                                                    theme::menu_item(ui, Icon::Close, "Close");
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "tab-menu-close",
                                                    action.rect,
                                                );
                                                if action.clicked() {
                                                    close = Some(index);
                                                    ui.close();
                                                }
                                                let action = ui
                                                    .add_enabled_ui(
                                                        !rustidian::tab::other_tab_indices(
                                                            &self.tabs,
                                                            tab.id(),
                                                        )
                                                        .is_empty(),
                                                        |ui| {
                                                            theme::menu_item(
                                                                ui,
                                                                Icon::Close,
                                                                "Close others",
                                                            )
                                                        },
                                                    )
                                                    .inner;
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "tab-menu-close-others",
                                                    action.rect,
                                                );
                                                if action.clicked() {
                                                    close_others = Some(tab.id());
                                                    ui.close();
                                                }
                                                let action = ui
                                                    .add_enabled_ui(
                                                        !rustidian::tab::right_tab_indices(
                                                            &self.tabs,
                                                            tab.id(),
                                                        )
                                                        .is_empty(),
                                                        |ui| {
                                                            theme::menu_item(
                                                                ui,
                                                                Icon::Close,
                                                                "Close tabs to the right",
                                                            )
                                                        },
                                                    )
                                                    .inner;
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "tab-menu-close-right",
                                                    action.rect,
                                                );
                                                if action.clicked() {
                                                    close_right = Some(tab.id());
                                                    ui.close();
                                                }
                                                ui.separator();
                                                let action = theme::menu_item(
                                                    ui,
                                                    Icon::Pin,
                                                    if tab.pinned { "Unpin" } else { "Pin" },
                                                );
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "tab-menu-pin",
                                                    action.rect,
                                                );
                                                if action.clicked() {
                                                    pin = Some(index);
                                                    ui.close();
                                                }
                                                ui.separator();
                                                for (label, orientation) in [
                                                    (
                                                        "Split right",
                                                        rustidian::panes::Orientation::Side,
                                                    ),
                                                    (
                                                        "Split down",
                                                        rustidian::panes::Orientation::Stacked,
                                                    ),
                                                ] {
                                                    let action = ui
                                                        .add_enabled_ui(
                                                            !tab.document.is_blank(),
                                                            |ui| {
                                                                theme::menu_item(
                                                                    ui,
                                                                    Icon::Split,
                                                                    label,
                                                                )
                                                            },
                                                        )
                                                        .inner;
                                                    if action.clicked() {
                                                        split_tab = Some((tab.id(), orientation));
                                                        ui.close();
                                                    }
                                                }
                                                ui.separator();
                                                let action = ui
                                                    .add_enabled_ui(copy_target.is_some(), |ui| {
                                                        theme::menu_item(
                                                            ui,
                                                            Icon::Copy,
                                                            "Copy path",
                                                        )
                                                    })
                                                    .inner;
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "tab-menu-copy-path",
                                                    action.rect,
                                                );
                                                if action.clicked() {
                                                    if let Some(path) = &copy_target {
                                                        ui.ctx()
                                                            .copy_text(path.display().to_string());
                                                    }
                                                    ui.close();
                                                }
                                                let action = ui
                                                    .add_enabled_ui(copy_target.is_some(), |ui| {
                                                        theme::menu_item(
                                                            ui,
                                                            Icon::Copy,
                                                            "Copy file name",
                                                        )
                                                    })
                                                    .inner;
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "tab-menu-copy-name",
                                                    action.rect,
                                                );
                                                if action.clicked() {
                                                    if let Some(name) = copy_target
                                                        .as_ref()
                                                        .and_then(|path| path.file_name())
                                                    {
                                                        ui.ctx().copy_text(
                                                            name.to_string_lossy().into_owned(),
                                                        );
                                                    }
                                                    ui.close();
                                                }
                                            });
                                            if response.dnd_hover_payload::<DraggedTab>().is_some()
                                            {
                                                let after = ui
                                                    .input(|input| input.pointer.latest_pos())
                                                    .is_some_and(|pointer| {
                                                        pointer.x > rect.center().x
                                                    });
                                                let x =
                                                    if after { rect.right() } else { rect.left() };
                                                ui.painter().line_segment(
                                                    [
                                                        egui::pos2(x, rect.top() + 3.0),
                                                        egui::pos2(x, rect.bottom() - 3.0),
                                                    ],
                                                    Stroke::new(3.0, theme::accent(ui)),
                                                );
                                                if let Some(payload) =
                                                    response.dnd_release_payload::<DraggedTab>()
                                                {
                                                    moved = Some((
                                                        payload.0,
                                                        index + usize::from(after),
                                                    ));
                                                }
                                            }
                                            if active {
                                                ui.painter().line_segment(
                                                    [rect.left_bottom(), rect.right_bottom()],
                                                    Stroke::new(
                                                        2.0,
                                                        if focused_pane {
                                                            theme::interactive(ui)
                                                        } else {
                                                            ui.visuals().weak_text_color()
                                                        },
                                                    ),
                                                );
                                            }
                                        }
                                    });
                                    if egui::DragAndDrop::has_payload_of_type::<DraggedTab>(
                                        ui.ctx(),
                                    ) && let Some(pointer) =
                                        ui.input(|input| input.pointer.latest_pos())
                                    {
                                        let clip = ui.clip_rect();
                                        if (clip.top()..=clip.bottom()).contains(&pointer.y) {
                                            let direction = if pointer.x < clip.left() + 24.0 {
                                                1.0
                                            } else if pointer.x > clip.right() - 24.0 {
                                                -1.0
                                            } else {
                                                0.0
                                            };
                                            if direction != 0.0 {
                                                ui.scroll_with_delta(egui::vec2(
                                                    direction * 12.0,
                                                    0.0,
                                                ));
                                                ui.ctx().request_repaint();
                                            }
                                        }
                                    }
                                });
                        },
                    );
                    let new_tab = icon_button(ui, Icon::NewTab, "New tab · Ctrl+T");
                    crate::ui_probe::record(ui.ctx(), "new-tab", new_tab.rect);
                    if new_tab.clicked() {
                        self.new_tab();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !show_chrome {
                            return;
                        }
                        let toggle = icon_button(ui, Icon::SidebarRight, "Toggle right sidebar");
                        crate::ui_probe::record(ui.ctx(), "toggle-right-sidebar", toggle.rect);
                        if toggle.clicked() {
                            self.show_right = !self.show_right;
                        }
                        #[cfg(feature = "agente")]
                        {
                            let showing = self.show_right && self.right_tab == 3;
                            let agent = ui
                                .add_enabled_ui(self.vault.is_some(), |ui| {
                                    ui.selectable_label(showing, RichText::new("Agente").size(13.0))
                                        .on_hover_text("Terminal do agente")
                                        .on_disabled_hover_text("Abra um cofre primeiro.")
                                })
                                .inner;
                            crate::ui_probe::record(ui.ctx(), "toggle-agent", agent.rect);
                            if agent.clicked() {
                                if showing {
                                    self.show_right = false;
                                } else {
                                    self.open_agent();
                                }
                            }
                        }
                    });
                });
            });
        crate::ui_probe::record(ui.ctx(), "tab-strip-background", strip.response.rect);
        if let Some((id, slot)) = moved
            && let Some(from) = self.tabs.iter().position(|tab| tab.id() == id)
        {
            // Largar a aba na lista de outro painel a muda para lá.
            if !self.panes.shows(pane, id) {
                self.panes.move_to(pane, id);
            }
            let to = slot.saturating_sub(usize::from(from < slot));
            if from != to {
                let tab = self.tabs.remove(from);
                self.tabs.insert(to, tab);
                self.active = to;
            } else {
                self.active = from;
            }
            self.persist_session();
        }
        if let Some((id, orientation)) = split_tab {
            self.split_tab(id, orientation);
        }
        if let Some(index) = close {
            self.request_close_tab_in_pane(pane, index);
        }
        if let Some(id) = ask_close {
            self.pending = Some(Pending::CloseTabByMiddle(pane, id));
            ui.ctx().request_repaint();
        }
        if let Some(keep) = close_others {
            self.request_close_other_tabs_for(keep);
        }
        if let Some(keep) = close_right {
            self.request_close_tabs_to_right(keep);
        }
        if let Some(index) = pin {
            self.toggle_pin(index);
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        // O modo "só recentes" dura só enquanto o seletor de notas está aberto.
        if self.dialog != Some(Dialog::QuickOpen) {
            self.recent_only = false;
        }
        if self.image_request.is_some() {
            if let Some(result) = self.image_picker.poll() {
                self.finish_image_pick(result);
                ctx.request_repaint();
            } else {
                let mut cancel = false;
                let response = egui::Modal::new(egui::Id::unique("image-picker"))
                    .frame(theme::dialog_frame(ctx))
                    .show(ctx, |ui| {
                        theme::dialog_style(ui);
                        ui.set_width(400.0);
                        ui.heading(rustidian::i18n::t("Insert image"));
                        ui.label(rustidian::i18n::t("Choose an image in the file browser."));
                        ui.add_space(theme::space::L);
                        let button = ui.button("Cancelar");
                        crate::ui_probe::record(ctx, "image-picker-cancel", button.rect);
                        cancel = button.clicked();
                    });
                if cancel || response.should_close() {
                    self.image_picker.cancel();
                    self.finish_image_pick(Ok(None));
                } else {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
            return;
        }
        if self.open_picker.active() {
            let kind = self.open_picker.kind();
            if let Some(result) = self.open_picker.poll() {
                match result {
                    Ok(Some(path)) => self.open_system_selection(kind, path),
                    Ok(None) => self.focus_editor(),
                    Err(error) => {
                        self.error = Some(error);
                        self.focus_editor();
                    }
                }
                ctx.request_repaint();
            } else {
                let mut cancel = false;
                let response = egui::Modal::new(egui::Id::unique("system-open-picker"))
                    .frame(theme::dialog_frame(ctx))
                    .show(ctx, |ui| {
                        theme::dialog_style(ui);
                        ui.set_width(400.0);
                        ui.heading(match kind {
                            rustidian::native_picker::Kind::File => "Abrir arquivo",
                            rustidian::native_picker::Kind::Folder => "Abrir pasta",
                        });
                        ui.label("Escolha um item existente no navegador de arquivos.");
                        ui.add_space(theme::space::L);
                        let button = ui.button("Cancelar");
                        crate::ui_probe::record(ctx, "system-open-cancel", button.rect);
                        crate::ui_probe::record(ctx, "system-open-picker", ui.max_rect());
                        cancel = button.clicked();
                    });
                if cancel || response.should_close() {
                    self.open_picker.cancel();
                    self.focus_editor();
                } else {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
            return;
        }
        if self.show_conflict(ctx) {
            return;
        }
        if matches!(self.pending, Some(Pending::ConfirmQuit)) {
            if crate::window::quit_dialog(ctx).is_some() {
                self.pending = None;
            }
            if self.pending.is_none() && self.dialog.is_none() && !self.allow_close {
                self.focus_editor();
            }
            return;
        }
        if let Some(Pending::CloseTabByMiddle(pane, id)) = self.pending {
            self.middle_close_dialog(ctx, pane, id);
            return;
        }
        if let Some(pending) = self.pending.clone() {
            let response = egui::Modal::new(egui::Id::unique("unsaved-changes"))
                .frame(theme::dialog_frame(ctx))
                .show(ctx, |ui| {
                    theme::dialog_style(ui);
                    ui.set_width(440.0);
                    ui.heading("Manter suas alterações?");
                    ui.label(
                        "Você tem edições não salvas. Salve-as antes de continuar ou descarte-as.",
                    );
                    ui.add_space(theme::space::L);
                    ui.horizontal(|ui| {
                        let save = ui.button("Salvar e continuar");
                        crate::ui_probe::record(ctx, "pending-save", save.rect);
                        // Um texto que não grava não vai embora com o "Salvar": o diálogo sai e
                        // o campo fica, com o aviso.
                        let preso = save.clicked()
                            && match self.abas_do_pendente(&pending) {
                                Some(ids) => !self.liberar_desenhos(&ids),
                                None => {
                                    self.encerrar_desenhos(true);
                                    let ilegiveis = self.canvases.largar_ilegiveis(&self.tabs);
                                    self.avisar_quadros(ilegiveis)
                                        || self.desenhos.tem_texto_pendente()
                                }
                            };
                        if preso {
                            self.pending = None;
                        } else if save.clicked() {
                            let indices: Vec<usize> = match &pending {
                                Pending::CloseTab(index) => vec![*index],
                                Pending::CloseOtherTabs(keep) => {
                                    rustidian::tab::other_tab_indices(&self.tabs, *keep)
                                        .into_iter()
                                        .filter(|&index| self.tabs[index].document.dirty())
                                        .collect()
                                }
                                Pending::CloseTabsToRight(keep) => {
                                    rustidian::tab::right_tab_indices(&self.tabs, *keep)
                                        .into_iter()
                                        .filter(|&index| self.tabs[index].document.dirty())
                                        .collect()
                                }
                                _ => self
                                    .tabs
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, tab)| tab.document.dirty())
                                    .map(|(i, _)| i)
                                    .collect(),
                            };
                            // Sair ou trocar de cofre ou de espaço de trabalho larga também
                            // as notas editadas dentro de cartões: elas se gravam antes.
                            let larga_cartoes = matches!(
                                pending,
                                Pending::Quit
                                    | Pending::ConfirmQuit
                                    | Pending::ChangeVault
                                    | Pending::OpenVault(..)
                                    | Pending::LoadWorkspace(_)
                            );
                            let mut gravou = indices.into_iter().all(|index| self.save(index));
                            if gravou && larga_cartoes {
                                self.settle_saves();
                                gravou = self.save_cards();
                            }
                            if gravou {
                                let mut next = pending.clone();
                                if let Pending::RestoreSnapshot(request) = &mut next
                                    && let Some(tab) = self
                                        .tabs
                                        .iter()
                                        .find(|tab| tab.document.path == request.expected.path)
                                {
                                    request.expected = tab.document.clone();
                                }
                                self.pending = None;
                                // A ação que tinha falhado deu certo: o erro velho sai.
                                self.error = None;
                                self.run_pending(next, ctx);
                            }
                        }
                        let discard = ui.button("Descartar");
                        crate::ui_probe::record(ctx, "pending-discard", discard.rect);
                        if discard.clicked() {
                            self.pending = None;
                            if !matches!(pending, Pending::RestoreSnapshot(_)) {
                                let largam = self.abas_do_pendente(&pending);
                                self.desenhos.largar_campos(largam.as_deref());
                                self.canvases.largar_edicoes(largam.as_deref());
                                // As notas editadas em cartões também são descartadas, ou o
                                // salvamento automático as gravaria depois. Trocar de cofre
                                // ainda pode ser cancelado no diálogo seguinte.
                                if largam.is_none() && !matches!(pending, Pending::ChangeVault) {
                                    self.card_tabs.retain(|tab| !tab.document.dirty());
                                }
                            }
                            self.run_pending(pending.clone(), ctx);
                        }
                        let cancel = ui.button("Cancelar");
                        crate::ui_probe::record(ctx, "pending-cancel", cancel.rect);
                        if cancel.clicked() {
                            self.pending = None;
                        }
                    });
                    if let Some(error) = &self.error {
                        ui.colored_label(Color32::from_rgb(235, 157, 132), error);
                    }
                });
            if response.should_close() {
                self.pending = None;
            }
            if self.pending.is_none() && self.dialog.is_none() && !self.allow_close {
                self.focus_editor();
            }
            return;
        }
        if self.vault_manager.open {
            let root = self.vault_manager.show(
                ctx,
                self.vault.as_ref().map(|vault| vault.root.as_path()),
                self.loading_root.is_some(),
            );
            if let Some(root) = root {
                self.request_vault(root);
            } else if !self.vault_manager.open {
                if self.loading_root.take().is_some() {
                    self.loading = None;
                    self.status = "Pronto".into();
                }
                self.focus_editor();
            }
            return;
        }
        if self.replace_dialog(ctx) {
            return;
        }
        if self.file_move.active() {
            if let Some(action) = self.file_move.show(ctx) {
                match action {
                    crate::file_move_ui::Action::Move {
                        sources,
                        folder,
                        create,
                    } => {
                        if sources.len() == 1
                            && self
                                .vault
                                .as_ref()
                                .is_some_and(|vault| !vault.folders.contains(&sources[0]))
                        {
                            self.move_file(&sources[0], &folder, create);
                        } else {
                            self.move_entries(&sources, &folder, create);
                        }
                    }
                    crate::file_move_ui::Action::Trash(paths) => self.trash_entries(ctx, &paths),
                    crate::file_move_ui::Action::Update { updates, always } => {
                        if always {
                            self.always_update_links = true;
                        }
                        if std::mem::take(&mut self.links_from_rename) {
                            self.start_link_updates(updates);
                        } else {
                            self.update_move_links(updates, None);
                        }
                        if let Err(error) = self.write_session() {
                            self.error = Some(error);
                        }
                    }
                }
            }
            if !self.file_move.active() {
                self.focus_editor();
            }
            return;
        }
        if self.tarefas.open {
            if let Some(action) = self.tarefas.show(ctx) {
                match action {
                    crate::tasks_ui::Action::Toggle(path, ordinal, text) => {
                        self.toggle_dated_task(&path, ordinal, &text);
                    }
                    crate::tasks_ui::Action::Open(path, line) => self.open_task_line(&path, line),
                }
            }
            if !self.tarefas.open {
                self.focus_editor();
            }
            return;
        }
        if self.workspace_manager.open {
            let layout = self.workspace_layout();
            if let Some(name) = self.workspace_manager.show(ctx, &layout) {
                self.request_workspace(name);
            } else if !self.workspace_manager.open {
                self.focus_editor();
            }
            return;
        }
        if self.escritor.open {
            self.show_escritor(ctx);
            return;
        }
        if self.recovery_manager.open {
            if let (Some(vault), Some(historico)) = (&self.vault, &self.historico) {
                if let Some(request) = self.recovery_manager.show(
                    ctx,
                    vault,
                    historico,
                    &textos_abertos(&self.tabs, &self.card_tabs),
                ) {
                    if self.tabs.iter().any(|tab| {
                        tab.document.path == request.expected.path && tab.document.dirty()
                    }) {
                        self.pending = Some(Pending::RestoreSnapshot(Box::new(request)));
                    } else {
                        self.restore_snapshot(request);
                    }
                } else if !self.recovery_manager.active() {
                    self.focus_editor();
                }
            }
            return;
        }
        let Some(dialog) = self.dialog else {
            return;
        };
        // egui's top-modal layer comes from the previous frame. Handle a
        // newly opened dialog's Escape here before its first modal pass.
        if self.dialog_focus
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.dialog = None;
            self.template_source = None;
            self.focus_editor();
            return;
        }
        let title = match dialog {
            Dialog::QuickOpen if self.recent_only => "Abrir nota recente",
            Dialog::QuickOpen => "Abrir um arquivo",
            Dialog::NewFolder => "Nova pasta",
            Dialog::SaveCopy => "Salvar uma cópia",
            Dialog::OpenVault => "Abrir cofre",
            Dialog::Commands => "Paleta de comandos",
            Dialog::RenameNote => "Renomear ou mover",
            Dialog::TrashNote => "Mover para a Lixeira?",
            Dialog::AddProperty => "Adicionar propriedade",
            Dialog::InsertTable => "Inserir tabela",
            Dialog::BookmarkTitle => "Editar título do favorito",
            Dialog::Settings => "Configurações",
            Dialog::InsertTemplate => "Inserir modelo",
        };
        let mut close = false;
        let mut submit = false;
        let submit_enter = ctx.input(|i| {
            i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        ..
                    }
                )
            })
        });
        let open_in_new_tab = ctx.input(|i| i.events.iter().any(|event| matches!(event, egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if modifiers.command)));
        let navigate_down = matches!(
            dialog,
            Dialog::QuickOpen | Dialog::Commands | Dialog::InsertTemplate
        ) && ctx
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown));
        let navigate_up = matches!(
            dialog,
            Dialog::QuickOpen | Dialog::Commands | Dialog::InsertTemplate
        ) && ctx
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp));
        let mut select = None;
        let mut create_note = false;
        let mut run_command = None;
        let mut recovery_action = None;
        let mut configure_templates = false;
        let mut modal =
            egui::Modal::new(egui::Id::unique("main-dialog")).frame(theme::dialog_frame(ctx));
        if dialog == Dialog::Settings {
            modal = modal.frame(theme::dialog_frame(ctx).inner_margin(0));
        }
        let response = modal.show(ctx, |ui| {
            theme::dialog_style(ui);
            if dialog == Dialog::Settings {
                self.settings_ui(ui, ctx, &mut close, &mut recovery_action);
                return;
            }
            ui.set_width(if matches!(dialog, Dialog::Commands | Dialog::Settings) {
                650.0
            } else {
                500.0
            });
            if dialog != Dialog::Commands {
                close |= theme::dialog_header(ui, title, "Fechar diálogo").clicked();
                ui.add_space(theme::space::S);
            }
            if dialog == Dialog::NewFolder && let Some(parent) = &self.dialog_path {
                let location = if parent.as_os_str().is_empty() {
                    "Raiz do cofre".to_owned()
                } else {
                    parent.display().to_string()
                };
                let label = ui.label(RichText::new(format!("Local: {location}")).weak());
                crate::ui_probe::record(ui.ctx(), format!("folder-create-location:{}", parent.display()), label.rect);
            }
            let hint = match dialog {
                Dialog::QuickOpen if self.recent_only => "Buscar nas notas recentes…",
                Dialog::QuickOpen => "Buscar um arquivo…",
                Dialog::SaveCopy => "Pasta/Nota.md",
                Dialog::NewFolder if self.dialog_path.is_some() => "Nova pasta",
                Dialog::NewFolder => "Pasta/Nova pasta",
                Dialog::OpenVault => "/caminho/para/seu/cofre",
                Dialog::Commands => "Selecione um comando…",
                Dialog::Settings => "Buscar configurações e atalhos…",
                Dialog::InsertTemplate => "Buscar modelos…",
                Dialog::BookmarkTitle => "Deixe em branco para usar o nome do arquivo",
                Dialog::RenameNote
                    if self.vault.as_ref().is_some_and(|vault| {
                        self.dialog_path
                            .as_ref()
                            .is_some_and(|path| vault.folders.contains(path))
                    }) =>
                {
                    "Pasta/Novo nome"
                }
                Dialog::RenameNote
                    if self
                        .tabs
                        .get(self.active)
                        .is_some_and(|tab| tab.document.is_image()) =>
                {
                    "Pasta/Novo nome de arquivo"
                }
                Dialog::RenameNote | Dialog::TrashNote => "Pasta/Nota.md",
                Dialog::AddProperty => "Nome da propriedade",
                Dialog::InsertTable => "Colunas x linhas, por exemplo 3x4",
            };
            let input_id = ui.make_persistent_id(("dialog-input", title));
            let focus_settled = ui.memory(|memory| {
                memory.has_focus(input_id) && memory.had_focus_last_frame(input_id)
            });
            if dialog != Dialog::TrashNote
                && self.dialog_focus && !ui.memory(|memory| memory.has_focus(input_id)) {
                ui.memory_mut(|memory| memory.request_focus(input_id));
            }
            let input = if dialog == Dialog::TrashNote {
                let response = ui.strong(&self.dialog_input);
                crate::ui_probe::record(ctx, "trash-target", response.rect);
                response
            } else {
                ui.add(TextEdit::singleline(&mut self.dialog_input)
                    .id(input_id)
                    .desired_width(f32::INFINITY)
                    .hint_text(hint))
            };
            if self.dialog_focus && dialog != Dialog::TrashNote {
                // A new Area/menu may still be completing its first layout pass.
                // Claim before input, then retain focus until it survives a pass.
                if !ui.memory(|memory| memory.has_focus(input_id)) {
                    input.request_focus();
                }
                self.dialog_focus =
                    dialog != Dialog::TrashNote && (!focus_settled || ui.is_sizing_pass());
                if self.dialog_focus {
                    ctx.request_repaint();
                }
            }
            // Rename opens with only the name selected. Repeated while the focus settles (a
            // field without it drops its selection), never over something typed.
            if self.dialog_select_name && dialog == Dialog::RenameNote && input.has_focus() {
                if !input.changed() {
                    let folder = self.vault.as_ref().is_some_and(|vault| {
                        self.dialog_path
                            .as_ref()
                            .is_some_and(|path| vault.folders.contains(path))
                    });
                    let name = rustidian::paths::rename_selection(&self.dialog_input, folder);
                    let mut state =
                        egui::widgets::text_edit::TextEditState::load(ui.ctx(), input_id)
                            .unwrap_or_default();
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(name.start),
                            egui::text::CCursor::new(name.end),
                        )));
                    state.store(ui.ctx(), input_id);
                }
                self.dialog_select_name = !input.changed() && self.dialog_focus;
            }
            if dialog != Dialog::TrashNote {
                crate::ui_probe::record(ui.ctx(), "dialog-input", input.rect);
            }
            if input.has_focus() {
                crate::ui_probe::record(ui.ctx(), "dialog-input-focused", input.rect);
            }
            let enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
            ui.add_space(theme::space::M);
            if let Some(error) = &self.error {
                let label = ui.label(
                    RichText::new(error)
                        .size(13.0)
                        .color(Color32::from_rgb(235, 157, 132)),
                );
                crate::ui_probe::record(ctx, "dialog-error", label.rect);
            }
            match dialog {
                Dialog::QuickOpen => {
                    let matches = if self.recent_only {
                        self.recent_matches(&self.dialog_input)
                    } else {
                        let ranked = self.files.rank(&self.dialog_input, 100);
                        self.recent_first_when_empty(ranked)
                    };
                    if input.changed() {
                        self.dialog_selected = 0;
                    }
                    if navigate_down {
                        self.dialog_selected =
                            (self.dialog_selected + 1).min(matches.len().saturating_sub(1));
                    }
                    if navigate_up {
                        self.dialog_selected = self.dialog_selected.saturating_sub(1);
                    }
                    self.dialog_selected =
                        self.dialog_selected.min(matches.len().saturating_sub(1));
                    let enter = submit_enter;
                    if enter {
                        select = matches.get(self.dialog_selected).cloned();
                    }
                    ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                        for (index, path) in matches.iter().enumerate() {
                            let row = ui.add(
                                egui::Button::new(rustidian::paths::display_path(path))
                                    .selected(index == self.dialog_selected)
                                    .frame_when_inactive(index == self.dialog_selected)
                                    .min_size(egui::vec2(ui.available_width(), theme::space::CONTROL)),
                            );
                            if crate::ui_probe::enabled() {
                                crate::ui_probe::record(
                                    ctx,
                                    format!("quick-open:{}", path.display()),
                                    row.rect,
                                );
                            }
                            if row.clicked() {
                                select = Some(path.clone());
                            }
                            if index == self.dialog_selected
                                && (enter
                                    || ui.input(|i| {
                                        i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowUp)
                                    }))
                            {
                                row.scroll_to_me(Some(Align::Center));
                            }
                        }
                    });
                    if matches.is_empty() && self.recent_only {
                        ui.label(RichText::new("Nenhuma nota recente").weak());
                    } else if matches.is_empty() {
                        ui.label("Nenhum arquivo encontrado");
                        if !self.dialog_input.trim().is_empty() {
                            let create = ui.button("Criar nota");
                            crate::ui_probe::record(ui.ctx(), "quick-create", create.rect);
                            create_note = create.clicked() || enter;
                        }
                    }
                    ui.label(
                        RichText::new(if matches.is_empty()
                            && !self.recent_only
                            && !self.dialog_input.trim().is_empty()
                        {
                            "Enter para criar · Ctrl+Enter para uma nova aba"
                        } else {
                            "↑ ↓ para navegar · Enter para abrir · Ctrl+Enter para uma nova aba"
                        })
                            .size(11.0)
                            .weak(),
                    );
                }
                Dialog::InsertTemplate => {
                    match &mut self.template_choices {
                        Err(error) => {
                            let label = ui.label(error.as_str());
                            crate::ui_probe::record(ctx, "template-error", label.rect);
                            let configure = ui.button("Abrir configurações de Modelos");
                            crate::ui_probe::record(ctx, "template-configure", configure.rect);
                            configure_templates = configure.clicked();
                        }
                        Ok(matcher) => {
                            let folder = Path::new(self.note_aids.templates.folder.trim());
                            let matches = matcher.rank(&self.dialog_input, 100);
                            if input.changed() {
                                self.dialog_selected = 0;
                            }
                            if navigate_down {
                                self.dialog_selected =
                                    (self.dialog_selected + 1).min(matches.len().saturating_sub(1));
                            }
                            if navigate_up {
                                self.dialog_selected = self.dialog_selected.saturating_sub(1);
                            }
                            self.dialog_selected =
                                self.dialog_selected.min(matches.len().saturating_sub(1));
                            ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                                for (index, path) in matches.iter().enumerate() {
                                    let label = rustidian::paths::display_path(
                                        path.strip_prefix(folder).unwrap_or(path),
                                    );
                                    let row = ui.add(
                                        egui::Button::new(label)
                                            .selected(index == self.dialog_selected)
                                            .frame_when_inactive(index == self.dialog_selected)
                                            .min_size(egui::vec2(ui.available_width(), theme::space::CONTROL)),
                                    );
                                    crate::ui_probe::record(
                                        ctx,
                                        format!("template:{}", path.display()),
                                        row.rect,
                                    );
                                    if row.clicked()
                                        || submit_enter && index == self.dialog_selected
                                    {
                                        select = Some(path.clone());
                                    }
                                    if index == self.dialog_selected
                                        && (navigate_down || navigate_up)
                                    {
                                        row.scroll_to_me(Some(Align::Center));
                                    }
                                }
                            });
                            if matches.is_empty() {
                                ui.weak("Nenhum modelo encontrado");
                            }
                        }
                    }
                    ui.weak("↑ ↓ navegar · Enter para inserir o modelo · Esc para fechar");
                }
                Dialog::Commands => {
                    let mut matches = self.palette_commands(&self.dialog_input);
                    if self.dialog_input.trim().is_empty() {
                        // A ordenação é estável: os recentes sobem, na ordem em que foram usados,
                        // e o resto fica como estava.
                        matches.sort_by_key(|command| {
                            self.recent_commands
                                .iter()
                                .position(|name| *name == command.name)
                                .unwrap_or(usize::MAX)
                        });
                    }
                    if input.changed() {
                        self.dialog_selected = 0;
                    }
                    if navigate_down {
                        self.dialog_selected =
                            (self.dialog_selected + 1).min(matches.len().saturating_sub(1));
                    }
                    if navigate_up {
                        self.dialog_selected = self.dialog_selected.saturating_sub(1);
                    }
                    self.dialog_selected =
                        self.dialog_selected.min(matches.len().saturating_sub(1));
                    ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                        for (index, command) in matches.iter().enumerate() {
                            // O atalho em cinza, mas na linha escolhida na cor do texto: o
                            // cinza sobre o fundo de destaque ficava ilegível (2,6:1).
                            let escolhido = index == self.dialog_selected;
                            let atalho = RichText::new(rustidian::hotkeys::shown(
                                command,
                                &self.editor_preferences.hotkeys,
                            ))
                            .color(if escolhido {
                                ui.visuals().text_color()
                            } else {
                                ui.visuals().weak_text_color()
                            });
                            let row = ui.add(
                                egui::Button::new(rustidian::commands::label(command.name))
                                    .right_text(atalho)
                                    .selected(index == self.dialog_selected)
                                    .frame_when_inactive(index == self.dialog_selected)
                                    .min_size(egui::vec2(ui.available_width(), theme::space::CONTROL)),
                            );
                            crate::ui_probe::record(
                                ctx,
                                format!("command:{}", command.name),
                                row.rect,
                            );
                            if row.clicked() {
                                run_command = Some(command.name);
                            }
                            if index == self.dialog_selected && (navigate_down || navigate_up) {
                                row.scroll_to_me(Some(Align::Center));
                            }
                        }
                    });
                    if matches.is_empty() {
                        ui.label("Nenhum comando encontrado");
                    }
                    // Uma separação entre a lista e a dica: o último item não encosta nela.
                    ui.separator();
                    ui.label(
                        RichText::new("↑ ↓ navegar · Enter para executar · Esc para fechar")
                            .size(11.0)
                            .weak(),
                    );
                    if submit_enter {
                        run_command = matches
                            .get(self.dialog_selected)
                            .map(|command| command.name);
                    }
                }
                _ => {
                    if dialog == Dialog::TrashNote {
                        ui.label(if self.dialog_path.as_ref().is_some_and(|path| {
                            self.vault
                                .as_ref()
                                .is_some_and(|vault| vault.folders.contains(path))
                        }) {
                            "A pasta e tudo o que há nela poderão ser recuperados da Lixeira do seu computador."
                        } else {
                            "O arquivo poderá ser recuperado da Lixeira do seu computador."
                        });
                    }
                    if dialog == Dialog::TrashNote {
                        let response = ui.checkbox(&mut self.dialog_skip_trash, "Não perguntar de novo");
                        crate::ui_probe::record(ui.ctx(), "trash-dont-ask", response.rect);
                    }
                    if dialog == Dialog::RenameNote {
                        ui.label(if self.always_update_links {
                            "Os links serão atualizados. Digite um novo caminho dentro deste cofre."
                        } else {
                            rustidian::i18n::t(
                                "Type a new path inside this vault. If links are affected, you choose whether to update them.",
                            )
                        });
                    }
                    if dialog == Dialog::OpenVault {
                        ui.label(
                            RichText::new("Abrir um cofre não modifica os arquivos dele.")
                                .small()
                                .weak(),
                        );
                    }
                    if dialog == Dialog::InsertTable {
                        ui.label(
                            RichText::new(format!(
                                "Colunas x linhas; a primeira linha é o cabeçalho. Até {} colunas e {} linhas.",
                                rustidian::tables::MAX_NEW_COLUMNS,
                                rustidian::tables::MAX_NEW_ROWS
                            ))
                            .small()
                            .weak(),
                        );
                    }
                    let (action, cancel) = theme::dialog_actions(ui, match dialog {
                        Dialog::OpenVault => "Abrir pasta",
                        Dialog::NewFolder => "Criar pasta",
                        Dialog::RenameNote => "Renomear",
                        Dialog::TrashNote => "Mover para a Lixeira",
                        Dialog::AddProperty => "Adicionar propriedade",
                        Dialog::InsertTable => "Inserir tabela",
                        Dialog::SaveCopy => "Salvar cópia",
                        Dialog::BookmarkTitle => "Salvar título",
                        _ => unreachable!(),
                    }, dialog == Dialog::TrashNote);
                    submit = action.clicked() || (enter && !cancel.has_focus());
                    close |= cancel.clicked() || (enter && cancel.has_focus());
                }
            }
        });
        crate::ui_probe::record(ctx, "dialog-bounds", response.response.rect);
        if response.should_close() {
            close = true;
        }
        if configure_templates && !close {
            self.template_source = None;
            self.ask(Dialog::Settings);
            self.settings_page = settings_ui::Page::Templates;
            return;
        }
        if let Some(clear) = recovery_action {
            if clear {
                self.recovery_manager.request_clear();
            } else {
                self.open_recovery(false);
                return;
            }
        }
        if self.recovery_manager.active()
            && !self.recovery_manager.open
            && let (Some(vault), Some(historico)) = (&self.vault, &self.historico)
        {
            let _ = self.recovery_manager.show(
                ctx,
                vault,
                historico,
                &textos_abertos(&self.tabs, &self.card_tabs),
            );
            if let Some(error) = self.recovery_manager.take_error() {
                self.error = Some(error);
            }
            if let Some(notice) = self.recovery_manager.take_notice() {
                self.status = notice;
            }
        }
        if let Some(command) = run_command {
            self.recent_commands.retain(|name| *name != command);
            self.recent_commands.insert(0, command);
            self.recent_commands.truncate(8);
            self.dialog = None;
            self.command(command, ctx);
            return;
        }
        if create_note {
            let name = self.dialog_input.clone();
            close = self
                .create_quick_note(&name, open_in_new_tab || ctx.input(|i| i.modifiers.command));
        }
        if let Some(path) = select {
            if dialog == Dialog::InsertTemplate {
                if !self.insert_template(&path) {
                    return;
                }
            } else {
                self.open_note_at(&path, open_in_new_tab || ctx.input(|i| i.modifiers.command));
            }
            close = true;
        }
        if submit && !close {
            close = self.submit_dialog(dialog);
        }
        if close {
            self.dialog = None;
            self.template_source = None;
            if matches!(dialog, Dialog::RenameNote | Dialog::TrashNote)
                && !submit
                && self.tabs.iter().all(|tab| !tab.document.dirty())
            {
                self.error = None;
            }
            self.focus_editor();
        }
    }

    /// A nota que a aba ativa mostra vai para o topo das recentes (sem repetir).
    fn remember_recent_note(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let path = &tab.document.path;
        if path.as_os_str().is_empty()
            || path.is_absolute()
            || self.recent_notes.first() == Some(path)
        {
            return;
        }
        let path = path.clone();
        self.recent_notes.retain(|recent| *recent != path);
        self.recent_notes.insert(0, path);
        self.recent_notes.truncate(RECENT_NOTES_LIMIT);
    }

    /// Uma nota que saiu (foi para a lixeira) sai das recentes; a pasta leva as notas dela.
    fn forget_recent_notes(&mut self, removed: &Path) {
        self.recent_notes
            .retain(|recent| !recent.starts_with(removed));
    }

    /// As notas recentes que ainda estão no cofre, a mais recente primeiro, sem a ativa (ela já
    /// está na tela).
    fn recent_candidates(&self) -> Vec<PathBuf> {
        let Some(vault) = &self.vault else {
            return Vec::new();
        };
        let active = self
            .tabs
            .get(self.active)
            .map(|tab| tab.document.path.clone());
        self.recent_notes
            .iter()
            .filter(|path| active.as_ref() != Some(*path))
            .filter(|path| vault.note(path).is_some() || vault.attachments.contains(path))
            .cloned()
            .collect()
    }

    /// O seletor no modo "Abrir nota recente": só as recentes. Com busca, filtra por elas (na
    /// ordem do casamento); com a busca vazia, na ordem de uso.
    fn recent_matches(&self, query: &str) -> Vec<PathBuf> {
        let recent = self.recent_candidates();
        if query.trim().is_empty() {
            return recent;
        }
        rustidian::search::FileMatcher::new(recent).rank(query, 100)
    }

    /// Com a busca vazia, o Ctrl+O abre pelas recentes, a mais recente primeiro. A nota ativa não
    /// fica no topo (já está na tela): vai para o fim. O resto segue na ordem em que veio.
    fn recent_first_when_empty(&self, matches: Vec<PathBuf>) -> Vec<PathBuf> {
        if !self.dialog_input.trim().is_empty() {
            return matches;
        }
        let active = self
            .tabs
            .get(self.active)
            .map(|tab| tab.document.path.clone());
        let (active_hits, rest): (Vec<PathBuf>, Vec<PathBuf>) = matches
            .into_iter()
            .partition(|path| active.as_ref() == Some(path));
        let mut ordered = self.recent_candidates();
        for path in rest {
            if !ordered.contains(&path) {
                ordered.push(path);
            }
        }
        ordered.extend(active_hits);
        ordered.truncate(100);
        ordered
    }

    fn relocate_tabs(&mut self, source: &Path, destination: &Path) {
        self.relocate_tabs_with(source, destination, &[]);
    }

    /// `rewritten`: notas cujo texto a operação já gravou no disco (os links de um renomear); as
    /// abas limpas delas releem, além das que mudaram de caminho.
    fn relocate_tabs_with(&mut self, source: &Path, destination: &Path, rewritten: &[PathBuf]) {
        // O histórico segue a nota (ou a pasta) para o nome novo.
        if let Some(historico) = &self.historico
            && source.is_relative()
            && destination.is_relative()
        {
            historico.renomear(source, destination);
        }
        // O que ficou esperando para ir ao histórico com o nome antigo vai com o nome novo.
        self.recovery_saved = std::mem::take(&mut self.recovery_saved)
            .into_iter()
            .map(|(path, texto)| {
                (
                    rustidian::paths::moved_path(&path, source, destination, true),
                    texto,
                )
            })
            .collect();
        self.retarget_boards(source, destination);
        self.canvases.relocate(source, destination);
        crate::explorer_selection::moved(&self.ctx, source, destination);
        crate::file_tree::relocate_clipboard(&self.ctx, source, destination);
        self.page_preview.close();
        if let Some(vault) = &self.vault {
            crate::editor_ui::relocate_histories(&self.ctx, &vault.root, source, destination);
        }
        self.bookmarks.rename(source, destination);
        // As recentes acompanham o nome novo (uma nota ou a pasta inteira), sem repetir.
        for recent in &mut self.recent_notes {
            *recent = rustidian::paths::moved_path(recent.as_path(), source, destination, true);
        }
        let mut seen: Vec<PathBuf> = Vec::new();
        self.recent_notes.retain(|recent| {
            if seen.contains(recent) {
                false
            } else {
                seen.push(recent.clone());
                true
            }
        });
        for (_, closed) in &mut self.closed_tabs {
            closed.rename_path(source, destination);
        }
        for tab in self.tabs.iter_mut().chain(self.card_tabs.iter_mut()) {
            tab.history.rename_path(source, destination);
            let moved = rustidian::paths::moved_path(&tab.document.path, source, destination, true);
            // Só relê quem mudou de caminho, quem está onde a origem foi parar (um arquivo posto
            // por cima) e quem teve o texto reescrito: as outras abas não mudaram.
            let reread = moved != tab.document.path
                || moved.starts_with(destination)
                || rewritten.contains(&moved)
                || rewritten.contains(&tab.document.path);
            tab.document.path = moved;
            if let Some(vault) = &self.vault
                && reread
                && !tab.document.is_blank()
                && !tab.document.dirty()
                && let Ok(document) = vault.open_document(&tab.document.path)
            {
                tab.replace(document);
            }
        }
        self.follow_startup_note(source, destination);
    }

    /// U27B G1: a preferência "nota de abertura" acompanha a nota (ou a pasta) renomeada ou
    /// movida. Sem extensão continua sem extensão.
    fn follow_startup_note(&mut self, source: &Path, destination: &Path) {
        let Some(name) = self
            .editor_preferences
            .startup_note
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            return;
        };
        let typed = PathBuf::from(name.trim_start_matches(['/', '\\']));
        let markdown = rustidian::paths::markdown_name(&typed);
        let moved = if markdown == source || (typed == source && typed.extension().is_some()) {
            // A própria nota (ou anexo).
            let mut moved = destination.to_owned();
            if typed.extension().is_none() && moved.extension().is_some_and(|ext| ext == "md") {
                moved.set_extension("");
            }
            moved
        } else if let Ok(suffix) = typed.strip_prefix(source)
            && !suffix.as_os_str().is_empty()
        {
            // Dentro da pasta renomeada.
            destination.join(suffix)
        } else if typed.components().count() == 1
            && source.file_name().is_some_and(|file| {
                let file = file.to_string_lossy().to_lowercase();
                [&typed, &markdown]
                    .iter()
                    .any(|path| path.to_string_lossy().to_lowercase() == file)
            })
            && self
                .vault
                .as_ref()
                .is_some_and(|vault| vault.resolve_destination(Path::new(""), name).is_none())
        {
            // Escrita só pelo nome, sem a pasta, e o nome antigo não leva mais a nada.
            destination.to_owned()
        } else {
            return;
        };
        self.editor_preferences.startup_note = Some(rustidian::paths::slashed(&moved));
        self.persist_session();
    }

    /// Windows keeps a directory handle open on every watched folder, and a folder with one
    /// below it cannot be renamed, moved or deleted ("Acesso negado"; pendência A19). The
    /// folders about to change give up their watches first; `watch_again` reads the vault
    /// and watches the folders at their new names once the change is done. Elsewhere the
    /// system lets a watched folder move, so nothing is released.
    fn release_watches(&mut self, folders: &[PathBuf]) -> bool {
        #[cfg(windows)]
        if let Some(watch) = &self.watcher {
            let mut watch = watch.lock().unwrap_or_else(PoisonError::into_inner);
            // No short-circuit: every folder is released.
            return folders
                .iter()
                .fold(0, |count, folder| count + watch.release(folder))
                > 0;
        }
        let _ = folders;
        false
    }

    /// Re-read the vault after `release_watches`: it puts the watches back and picks up
    /// whatever changed outside the app while they were off.
    fn watch_again(&mut self, released: bool) {
        if released {
            self.refresh_required = true;
            self.refresh_due = Some(Instant::now());
        }
    }

    fn refresh_file_views(&mut self) {
        if let Some(vault) = &self.vault {
            self.tree = Tree::from_vault(vault);
            self.files = listagem::Files::from_vault(vault);
        }
        self.search_cache.invalidate();
        self.graph.invalidate();
        self.cache = CommonMarkCache::default();
        self.ctx.request_repaint();
    }

    fn show_page_preview(&mut self, ctx: &egui::Context) {
        let blocked = self.interaction_blocked() || self.view() == View::Graph;
        let action = self.page_preview.show(
            ctx,
            self.vault.as_ref(),
            &self.tabs,
            self.active,
            blocked,
            self.document_font_size,
        );
        self.apply_preview_action(ctx, action);
    }

    fn apply_preview_action(
        &mut self,
        ctx: &egui::Context,
        action: Option<crate::page_preview::Action>,
    ) {
        match action {
            Some(crate::page_preview::Action::Open { from, target }) => {
                self.follow_link_from(&from, &target)
            }
            Some(crate::page_preview::Action::Edit { before, mut after }) => {
                if self.rename_locked(&before.path) {
                    self.refuse_while_renaming();
                    self.page_preview.close();
                    return;
                }
                let indices: Vec<_> = self
                    .tabs
                    .iter()
                    .enumerate()
                    .filter(|(_, tab)| tab.document.path == before.path)
                    .map(|(index, _)| index)
                    .collect();
                if indices
                    .iter()
                    .any(|&index| self.tabs[index].document.text != before.text)
                {
                    self.error = Some("O destino mudou enquanto a pré-visualização estava aberta. Reabra a pré-visualização antes de editá-lo.".into());
                    self.page_preview.close();
                    return;
                }
                if !indices.is_empty()
                    && let Some(vault) = &self.vault
                {
                    crate::editor_ui::record_document_edit(ctx, &vault.root, &before, &after);
                }
                for &index in &indices {
                    self.tabs[index].document.text.clone_from(&after.text);
                    self.tabs[index].edited();
                }
                if let Some(&index) = indices.first() {
                    if self.autosave_enabled && self.save(index) {
                        let saved = self.tabs[index].document.clone();
                        for &other in &indices[1..] {
                            self.tabs[other].replace(saved.clone());
                        }
                    }
                } else if let Some(vault) = &mut self.vault {
                    match vault.save(&mut after) {
                        Ok(()) => self.refresh_file_views(),
                        Err(error) => {
                            let mut tab = Tab::new(after);
                            tab.edited();
                            tab.autosave_failed = true;
                            self.tabs.push(tab);
                            self.error = Some(error);
                            self.page_preview.close();
                        }
                    }
                }
            }
            None => {}
        }
    }

    fn move_entries(&mut self, sources: &[PathBuf], folder: &Path, create: bool) {
        if self.refuse_while_renaming() {
            return;
        }
        self.links_from_rename = false;
        if !self.save_all() {
            self.move_failed(
                self.error
                    .clone()
                    .unwrap_or_else(|| "Salve suas alterações antes de mover arquivos.".into()),
            );
            return;
        }
        let released = self.release_watches(sources);
        let result = self
            .vault
            .as_mut()
            .ok_or_else(|| rustidian::operations::MoveFailure::from("Abra um cofre primeiro."))
            .and_then(|vault| vault.begin_move_entries(sources, folder, create));
        self.watch_again(released);
        match result {
            Ok(Some(moved)) => {
                let count = moved.paths.len();
                for (from, to) in &moved.paths {
                    self.relocate_tabs(from, to);
                }
                self.reveal_folder = Some(folder.to_owned());
                let status = format!(
                    "{count} itens movidos para {}",
                    if folder.as_os_str().is_empty() {
                        "/".into()
                    } else {
                        folder.display().to_string()
                    }
                );
                if self.always_update_links || moved.updates.counts().0 == 0 {
                    self.file_move.moved(None);
                    self.update_move_links(moved.updates, Some(status.clone()));
                } else {
                    self.file_move.moved(Some(moved.updates));
                }
                self.status = status;
                self.refresh_file_views();
            }
            Ok(None) => self.file_move.moved(None),
            Err(failure) => self.move_interrupted(failure),
        }
        if let Err(error) = self.write_session() {
            self.error = Some(error);
        }
    }

    /// Um mover em lote parou no meio: o que ficou no lugar novo leva as abas junto.
    fn move_interrupted(&mut self, failure: rustidian::operations::MoveFailure) {
        for (from, to) in &failure.moved {
            self.relocate_tabs(from, to);
        }
        self.move_failed(failure.message);
        self.refresh_file_views();
    }

    fn trash_entries(&mut self, ctx: &egui::Context, sources: &[PathBuf]) {
        if self.refuse_while_renaming() {
            return;
        }
        let paths = match self
            .vault
            .as_ref()
            .ok_or_else(|| "Abra um cofre primeiro.".to_owned())
            .and_then(|vault| vault.selected_entries(sources))
        {
            Ok(paths) => paths,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        if !self.save_all() {
            return;
        }
        let active = self.tabs.get(self.active).map(Tab::id);
        let mut removed = Vec::new();
        let mut failures = Vec::new();
        let in_vault = self.sync_trash_in_vault();
        let released = self.release_watches(&paths);
        if let Some(vault) = &mut self.vault {
            for path in paths {
                let moved = if in_vault {
                    vault.trash_entry_in_vault(&path)
                } else {
                    vault.trash_entry(&path)
                };
                match moved {
                    Ok(()) => removed.push(path),
                    Err(error) => failures.push(format!("{}: {error}", path.display())),
                }
            }
        }
        self.watch_again(released);
        for path in &removed {
            self.forget_recent_notes(path);
        }
        self.tabs.retain(|tab| {
            !removed
                .iter()
                .any(|path| tab.document.path.starts_with(path))
        });
        self.card_tabs.retain(|tab| {
            !removed
                .iter()
                .any(|path| tab.document.path.starts_with(path))
        });
        if let Some(index) = self.tabs.iter().position(|tab| Some(tab.id()) == active) {
            self.active = index;
        } else {
            self.new_tab();
        }
        self.status = format!(
            "{} itens movidos para {}",
            removed.len(),
            if in_vault {
                "a lixeira do cofre"
            } else {
                "Lixeira do sistema"
            }
        );
        if in_vault {
            self.sync.notify_saved();
        }
        self.error = (!failures.is_empty())
            .then(|| format!("Alguns itens não foram excluídos: {}", failures.join("; ")));
        self.refresh_file_views();
        crate::explorer_selection::reset(ctx);
        if let Err(error) = self.write_session() {
            self.error = Some(error);
        }
    }

    fn reveal_in_file_manager(&mut self, relative: PathBuf) {
        let Some(vault) = &self.vault else {
            return;
        };
        let path = vault.root.join(&relative);
        if relative
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
            || !path.exists()
        {
            self.error = Some("Este arquivo ou pasta não está mais no cofre.".into());
            return;
        }
        let (sender, result) = mpsc::channel();
        self.reveal_result = Some(result);
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(rustidian::native_picker::reveal(&path));
            ctx.request_repaint();
        });
        self.error = None;
        self.status = "Abrindo o gerenciador de arquivos do sistema…".into();
    }

    fn ask_move_file(&mut self, source: PathBuf) {
        if self.refuse_while_renaming() {
            return;
        }
        if let Some(vault) = &self.vault {
            self.file_move.open(vault, source);
            self.editor.focus = false;
        }
    }

    /// Os links de um mover são gravados como os de um renomear, fora da thread da tela. Sem
    /// nota a reescrever, não há o que esperar.
    fn update_move_links(
        &mut self,
        updates: rustidian::operations::LinkUpdates,
        status: Option<String>,
    ) {
        if updates.notes().is_empty() {
            self.apply_move_links(updates);
        } else {
            self.start_link_updates_then(updates, status);
        }
    }

    fn apply_move_links(&mut self, updates: rustidian::operations::LinkUpdates) {
        let Some(vault) = &mut self.vault else {
            return;
        };
        let outcome = vault.finish_link_updates(updates);
        // The file is already moved; only reload clean documents whose links changed.
        for tab in &mut self.tabs {
            if !tab.document.is_blank()
                && !tab.document.dirty()
                && let Ok(document) = vault.open_document(&tab.document.path)
            {
                tab.replace(document);
            }
        }
        self.error = (!outcome.warnings.is_empty()).then(|| {
            format!(
                "Arquivo movido. Alguns links precisam de revisão: {}",
                outcome.warnings.join("; ")
            )
        });
        self.status = format!(
            "Movido para {} · {} arquivos atualizados",
            outcome.path.display(),
            outcome.updated_notes
        );
        self.refresh_file_views();
    }

    fn move_file(&mut self, source: &Path, folder: &Path, create: bool) {
        if self.refuse_while_renaming() {
            return;
        }
        self.links_from_rename = false;
        if !self.save_all() {
            let error = self
                .error
                .clone()
                .unwrap_or_else(|| "Salve suas alterações antes de mover o arquivo.".into());
            self.move_failed(error);
            return;
        }
        let result = self
            .vault
            .as_mut()
            .ok_or_else(|| "Abra um cofre primeiro.".to_owned())
            .and_then(|vault| vault.begin_move_file(source, folder, create));
        match result {
            Ok(Some(updates)) => {
                self.relocate_tabs(source, updates.path());
                self.reveal_folder = Some(folder.to_owned());
                self.status = format!("Movido para {}", updates.path().display());
                self.error = None;
                let automatic = self.always_update_links || updates.counts().0 == 0;
                self.file_move.moved(None);
                if automatic {
                    self.update_move_links(updates, None);
                } else {
                    self.file_move.moved(Some(updates));
                }
                self.refresh_file_views();
            }
            Ok(None) => self.file_move.moved(None),
            Err(error) => self.move_failed(error),
        }
        if let Err(error) = self.write_session() {
            self.error = Some(error);
        }
    }

    /// Copiar ou recortar no explorador: guarda os caminhos na área interna deste cofre.
    fn clip_files(&mut self, paths: Vec<PathBuf>, cut: bool) {
        let Some(vault) = &self.vault else {
            return;
        };
        let root = vault.root.clone();
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| crate::file_tree::exists_in_vault(&root, path))
            .collect();
        if paths.is_empty() {
            return;
        }
        // O texto na área de transferência do sistema é o que faz o Ctrl+V chegar como evento.
        self.ctx.copy_text(
            paths
                .iter()
                .map(|path| root.join(path).display().to_string())
                .collect::<Vec<_>>()
                .join("\n"),
        );
        self.status = format!(
            "{}: {}",
            rustidian::i18n::t(if cut { "Items cut" } else { "Items copied" }),
            rustidian::i18n::contagem(paths.len(), "item", "itens")
        );
        crate::file_tree::set_clipboard(
            &self.ctx,
            crate::file_tree::Clipboard { root, paths, cut },
        );
    }

    /// Colar no explorador. O recorte usa o mover (com os links); a cópia nunca sobrescreve.
    fn paste_files(&mut self, folder: Option<PathBuf>) {
        let Some(held) = crate::file_tree::clipboard(&self.ctx) else {
            return;
        };
        let Some(vault) = &self.vault else {
            return;
        };
        if held.root != vault.root {
            crate::file_tree::clear_clipboard(&self.ctx);
            return;
        }
        let folder = folder.unwrap_or_else(|| {
            crate::file_tree::paste_target(
                &vault.folders,
                &crate::explorer_selection::roots(&self.ctx),
            )
        });
        let root = held.root;
        let sources: Vec<PathBuf> = held
            .paths
            .into_iter()
            .filter(|path| crate::file_tree::exists_in_vault(&root, path))
            .collect();
        if sources.is_empty() {
            crate::file_tree::clear_clipboard(&self.ctx);
            self.error =
                Some(rustidian::i18n::t("The copied items are no longer in the vault").into());
            return;
        }
        if sources.iter().any(|source| folder.starts_with(source)) {
            self.error = Some(rustidian::i18n::t("A folder cannot be pasted into itself").into());
            return;
        }
        if held.cut {
            let moving: Vec<PathBuf> = sources
                .into_iter()
                .filter(|source| source.parent() != Some(folder.as_path()))
                .collect();
            if moving.is_empty() {
                self.status = rustidian::i18n::t("The items are already in this folder").into();
                return;
            }
            self.error = None;
            self.move_entries(&moving, &folder, false);
            // Só o que não saiu do lugar continua recortado.
            let paths: Vec<PathBuf> = moving
                .into_iter()
                .filter(|path| crate::file_tree::exists_in_vault(&root, path))
                .collect();
            if paths.is_empty() {
                crate::file_tree::clear_clipboard(&self.ctx);
            } else {
                crate::file_tree::set_clipboard(
                    &self.ctx,
                    crate::file_tree::Clipboard {
                        root,
                        paths,
                        cut: true,
                    },
                );
            }
            return;
        }
        // A cópia sai do disco: os rascunhos vão para lá antes.
        if !self.save_all() {
            return;
        }
        let mut pasted = 0;
        let mut failures = Vec::new();
        for source in &sources {
            match crate::file_tree::copy_into(&root, source, &folder) {
                Ok(_) => pasted += 1,
                Err(error) => failures.push(format!("{}: {error}", source.display())),
            }
        }
        self.error = (!failures.is_empty()).then(|| {
            format!(
                "{}: {}",
                rustidian::i18n::t("Some items were not pasted"),
                failures.join("; ")
            )
        });
        if pasted > 0 {
            if !folder.as_os_str().is_empty() {
                self.reveal_folder = Some(folder);
            }
            self.status = format!(
                "{}: {}",
                rustidian::i18n::t("Items pasted"),
                rustidian::i18n::contagem(pasted, "item", "itens")
            );
            self.sync.notify_saved();
            self.queue_index(root);
        }
    }

    /// The Move picker shows a failed move; a drag in the explorer has no picker.
    fn move_failed(&mut self, error: String) {
        if self.file_move.active() {
            self.file_move.error(error);
        } else {
            self.error = Some(error);
        }
    }

    /// A drag in the explorer let go of `source` over `folder` ("" is the vault root).
    /// A file takes the Move dialog's operation, a folder the folder rename, with a
    /// number after a taken folder name as Obsidian does. The tree stays where it is.
    fn drop_into(&mut self, source: &Path, folder: &Path) {
        let Some(vault) = &self.vault else {
            return;
        };
        if vault.folders.iter().any(|path| path == source) {
            let name = source
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let mut target = folder.join(&name);
            let mut counter = 0;
            while std::fs::symlink_metadata(vault.root.join(&target)).is_ok() {
                counter += 1;
                target = folder.join(format!("{name} {counter}"));
            }
            let previous = self.dialog_path.replace(source.to_owned());
            let previous_input =
                std::mem::replace(&mut self.dialog_input, target.display().to_string());
            self.submit_dialog(Dialog::RenameNote);
            self.dialog_path = previous;
            self.dialog_input = previous_input;
        } else {
            self.move_file(source, folder, false);
        }
        self.reveal_folder = None;
    }

    fn submit_dialog(&mut self, dialog: Dialog) -> bool {
        let input = self.dialog_input.trim().to_owned();
        if dialog == Dialog::BookmarkTitle {
            let Some(path) = self.dialog_path.clone() else {
                return false;
            };
            let before = self.bookmarks.clone();
            self.bookmarks.set_title(&path, &input);
            return self.save_bookmarks(before);
        }
        if dialog == Dialog::NewFolder {
            if input.is_empty() {
                self.error = Some("Digite um nome de pasta.".into());
                return false;
            }
            let path = self
                .dialog_path
                .as_ref()
                .map_or_else(|| PathBuf::from(&input), |parent| parent.join(&input));
            let result = self
                .vault
                .as_mut()
                .ok_or("Abra um cofre primeiro.".to_owned())
                .and_then(|vault| vault.create_folder(&path));
            return match result {
                Ok(()) => {
                    self.tree = Tree::from_vault(self.vault.as_ref().unwrap());
                    self.reveal_folder = Some(path.clone());
                    self.searching = false;
                    self.show_bookmarks = false;
                    self.status = format!("Pasta {} criada", path.display());
                    self.error = None;
                    true
                }
                Err(error) => {
                    self.error = Some(error);
                    false
                }
            };
        }
        // O diálogo pode ter sido aberto antes de o renomear começar.
        if matches!(dialog, Dialog::InsertTable | Dialog::AddProperty) && self.refuse_locked_tab() {
            return false;
        }
        if dialog == Dialog::InsertTable {
            let Some((columns, rows)) = rustidian::tables::parse_size(&input) else {
                self.error = Some("Digite colunas x linhas, por exemplo 3x4.".into());
                return false;
            };
            let Some(markdown) = rustidian::tables::blank_table(columns, rows) else {
                self.error = Some(format!(
                    "Use de 1 a {} colunas e de 1 a {} linhas.",
                    rustidian::tables::MAX_NEW_COLUMNS,
                    rustidian::tables::MAX_NEW_ROWS
                ));
                return false;
            };
            let Some(tab) = self.tabs.get(self.active) else {
                return false;
            };
            self.editor
                .table_command(tab, crate::editor_ui::TableEdit::New(markdown));
            self.error = None;
            return true;
        }
        if dialog == Dialog::AddProperty {
            let Some(tab) = self.tabs.get_mut(self.active) else {
                return false;
            };
            let before = tab.document.text.clone();
            let result =
                rustidian::metadata::frontmatter(&tab.document.text).and_then(|existing| {
                    if existing.is_some_and(|properties| {
                        properties
                            .values
                            .contains_key(serde_yaml_ng::Value::String(input.clone()))
                    }) {
                        return Err("Esta propriedade já existe.".into());
                    }
                    let value = if matches!(input.as_str(), "aliases" | "tags" | "cssclasses") {
                        serde_yaml_ng::Value::Sequence(Vec::new())
                    } else {
                        serde_yaml_ng::Value::String(String::new())
                    };
                    rustidian::metadata::set_property(&mut tab.document.text, &input, value)
                });
            return match result {
                Ok(()) => {
                    tab.edited();
                    if let Some(vault) = &self.vault {
                        crate::editor_ui::record_property_edit(
                            &self.ctx,
                            &vault.root,
                            &tab.document,
                            before,
                            false,
                            false,
                        );
                    }
                    tab.set_view(View::Live);
                    self.error = None;
                    true
                }
                Err(error) => {
                    self.error = Some(error);
                    false
                }
            };
        }
        if matches!(dialog, Dialog::RenameNote | Dialog::TrashNote) {
            if self.refuse_while_renaming() {
                return false;
            }
            let Some(source) = self.dialog_path.clone() else {
                self.error = Some("Escolha um arquivo primeiro.".into());
                return false;
            };
            if !self.save_all() {
                return false;
            }
            if dialog == Dialog::RenameNote {
                let mut target = PathBuf::from(&input);
                if target.extension().is_none()
                    && !self
                        .vault
                        .as_ref()
                        .is_some_and(|vault| vault.folders.contains(&source))
                {
                    target.set_extension(
                        source
                            .extension()
                            .unwrap_or_else(|| std::ffi::OsStr::new("md")),
                    );
                }
                // Os erros de nome e destino saem já, com o diálogo aberto; o resto é da thread.
                let checked = self
                    .vault
                    .as_ref()
                    .ok_or_else(|| "Abra um cofre primeiro.".to_owned())
                    .and_then(|vault| vault.check_rename(&source, &target));
                if let Err(error) = checked {
                    self.error = Some(error);
                    return false;
                }
                return self.start_rename(source, target);
            }
            let released = self.release_watches(std::slice::from_ref(&source));
            let in_vault = self.sync_trash_in_vault();
            let result = self
                .vault
                .as_mut()
                .ok_or_else(|| "Abra um cofre primeiro.".to_owned())
                .and_then(|vault| {
                    if in_vault {
                        vault.trash_entry_in_vault(&source)
                    } else {
                        vault.trash_entry(&source)
                    }
                });
            self.watch_again(released);
            match result {
                Ok(()) => {
                    if self.dialog_skip_trash {
                        self.confirm_trash = false;
                    }
                    let active_id = self.tabs.get(self.active).map(Tab::id);
                    let deleted_active = self
                        .tabs
                        .get(self.active)
                        .is_some_and(|tab| tab.document.path.starts_with(&source));
                    self.forget_recent_notes(&source);
                    self.tabs
                        .retain(|tab| !tab.document.path.starts_with(&source));
                    if deleted_active {
                        self.new_tab();
                    } else {
                        self.active = self
                            .tabs
                            .iter()
                            .position(|tab| Some(tab.id()) == active_id)
                            .unwrap_or(0);
                    }
                    let in_vault = self.sync_trash_in_vault();
                    self.status = format!(
                        "{} movido para {}",
                        source.display(),
                        if in_vault {
                            "a lixeira do cofre"
                        } else {
                            "Lixeira do sistema"
                        }
                    );
                    if in_vault {
                        self.sync.notify_saved();
                    }
                    self.error = None;
                }
                Err(error) => {
                    self.error = Some(error);
                    return false;
                }
            }
            if let Some(vault) = &self.vault {
                self.tree = Tree::from_vault(vault);
                self.files = listagem::Files::from_vault(vault);
                self.search_cache.invalidate();
            }
            self.cache = CommonMarkCache::default();
            if let Err(error) = self.write_session() {
                self.error = Some(error);
            }
            self.ctx.request_repaint();
            return true;
        }
        if input.is_empty() {
            self.error = Some("Digite primeiro um nome ou caminho de pasta.".into());
            return false;
        }
        if dialog == Dialog::OpenVault {
            match rustidian::vaults::folder(Path::new(&input)) {
                Ok(root) => {
                    self.load_vault(&root);
                    return true;
                }
                Err(error) => {
                    self.error = Some(error);
                    return false;
                }
            }
        }
        let mut path = PathBuf::from(input);
        if path.extension().is_none() {
            path.set_extension("md");
        }
        if self.tabs.iter().any(|tab| tab.document.path == path) {
            self.error = Some("Esta nota já está aberta. Escolha outro nome.".into());
            return false;
        }
        let mut document = Document::new(path);
        document.text = self
            .tabs
            .get(self.active)
            .map(|tab| tab.document.text.clone())
            .unwrap_or_default();
        let Some(vault) = &mut self.vault else {
            self.error = Some("Abra um cofre antes de criar uma nota.".into());
            return false;
        };
        // A successful create validates containment and prevents name collisions.
        match vault.save(&mut document) {
            Ok(()) => {
                self.tree = Tree::from_vault(vault);
                self.files = listagem::Files::from_vault(vault);
                self.search_cache.invalidate();
                self.error = None;
                self.status = format!("{} criado", rustidian::paths::display_path(&document.path));
                self.tabs.push(Tab::new(document));
                self.active = self.tabs.len() - 1;
                self.set_view(View::Live);
                true
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }

    /// Os comandos que a paleta oferece para `query` agora: só os que valem na aba e no estado de
    /// hoje. A paleta e os atalhos personalizados usam esta mesma lista.
    pub(crate) fn palette_commands(
        &self,
        query: &str,
    ) -> Vec<&'static rustidian::commands::Command> {
        let tab = self.tabs.get(self.active);
        let scope = if tab.is_none() {
            Scope::Global
        } else if tab.is_some_and(|tab| tab.document.is_blank() || tab.view == View::Graph) {
            Scope::Tab
        } else if tab.is_some_and(|tab| tab.document.is_image()) {
            Scope::File
        } else if self.can_edit_active() {
            Scope::Editor
        } else {
            Scope::Document
        };
        let mut matches = rustidian::commands::ranked(query, scope);
        if !self.local_graph_available() {
            matches.retain(|command| command.name != rustidian::commands::OPEN_LOCAL_GRAPH);
        }
        if self.view() == View::Graph {
            matches.retain(|command| {
                !matches!(
                    command.name,
                    "Rename or move file" | "Move file to system Trash" | "Bookmark current file"
                )
            });
        }
        if tab.is_none_or(|tab| rustidian::tab::other_tab_indices(&self.tabs, tab.id()).is_empty())
        {
            matches.retain(|command| command.name != rustidian::commands::CLOSE_OTHER_TABS);
        }
        // Formatar e inserir Markdown não vale num arquivo de código nem num quadro.
        if tab.is_none_or(|tab| tab.document.is_plain_text()) {
            matches.retain(|command| rustidian::commands::edit_tool(command.name).is_none());
        }
        if !self.export_available() {
            matches.retain(|command| !rustidian::commands::is_export_command(command.name));
        }
        if !tab.is_some_and(crate::canvas_ui::is_canvas_tab) {
            matches.retain(|command| {
                !matches!(
                    command.name,
                    rustidian::commands::TOGGLE_CANVAS_LIBRARY
                        | rustidian::commands::EXPORT_BOARD_AS_NOTE
                ) && !rustidian::commands::is_board_command(command.name)
            });
        }
        // Nota, quadro e Lista: só onde há o que alternar, e sem o comando que leva
        // ao modo em que já se está.
        let mode = self.board_mode();
        matches.retain(|command| match command.name {
            rustidian::commands::TOGGLE_NOTE_BOARD => mode.is_some(),
            rustidian::commands::GO_TO_NOTE => mode.is_some_and(|mode| mode != BoardMode::Note),
            rustidian::commands::GO_TO_BOARD => mode.is_some_and(|mode| mode != BoardMode::Board),
            rustidian::commands::GO_TO_LIST => mode.is_some_and(|mode| mode != BoardMode::List),
            _ => true,
        });
        if !self.panes.is_split() {
            matches.retain(|command| {
                !matches!(
                    command.name,
                    rustidian::commands::CLOSE_PANE | rustidian::commands::FOCUS_OTHER_PANE
                )
            });
        }
        if self.closed_tabs.is_empty() {
            matches.retain(|command| command.name != rustidian::commands::UNDO_CLOSE_TAB);
        }
        matches
    }

    fn command(&mut self, command: &str, ctx: &egui::Context) {
        if let Some(color) = rustidian::highlight::NativeColor::ALL
            .into_iter()
            .find(|color| command == color.command())
        {
            if self.refuse_locked_tab() {
                return;
            }
            if let Some(tab) = self.tabs.get(self.active).filter(|tab| {
                !tab.document.is_blank()
                    && !tab.document.is_image()
                    && !matches!(tab.view, View::Read | View::Graph)
            }) {
                self.editor.native_highlight(tab, color);
                ctx.request_repaint();
            } else {
                self.error =
                    Some("Escolha uma nota Markdown editável para destacar o texto.".into());
            }
            return;
        }
        let highlight = rustidian::highlight::Color::ALL
            .into_iter()
            .find(|color| color.command() == command)
            .or_else(|| {
                (command == "Highlight selection").then_some(rustidian::highlight::Color::Yellow)
            });
        if let Some(color) = highlight {
            if self.refuse_locked_tab() {
                return;
            }
            if let Some(tab) = self.tabs.get(self.active).filter(|tab| {
                !tab.document.is_image() && !matches!(tab.view, View::Read | View::Graph)
            }) {
                self.editor.highlight(tab, color);
                ctx.request_repaint();
            } else {
                self.error =
                    Some("Escolha uma nota Markdown editável para destacar o texto.".into());
            }
            return;
        }
        match command {
            #[cfg(feature = "agente")]
            rustidian::commands::OPEN_AGENT => self.open_agent(),
            rustidian::commands::OPEN_GRAPH => self.open_global_graph(),
            rustidian::commands::OPEN_LOCAL_GRAPH if self.local_graph_available() => {
                self.graph.local_open = true;
                self.ctx.request_repaint();
            }
            rustidian::commands::MOVE_FILE
            | rustidian::commands::DUPLICATE_FILE
            | "Rename or move file"
            | "Move file to system Trash"
            | "Bookmark current file"
                if self.view() == View::Graph => {}
            rustidian::commands::MOVE_FILE => {
                if let Some(path) = self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.path.clone())
                {
                    self.ask_move_file(path);
                }
            }
            rustidian::commands::DUPLICATE_FILE => {
                if let Some(path) = self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.path.clone())
                {
                    self.duplicate_file(&path);
                }
            }
            "Toggle pin" => self.toggle_pin(self.active),
            rustidian::commands::UNDO_CLOSE_TAB => self.undo_close_tab(),
            rustidian::commands::CLOSE_OTHER_TABS => self.request_close_other_tabs(),
            rustidian::commands::INCREASE_FONT_SIZE => {
                self.set_document_font_size(self.document_font_size.saturating_add(1))
            }
            rustidian::commands::DECREASE_FONT_SIZE => {
                self.set_document_font_size(self.document_font_size.saturating_sub(1))
            }
            "New tab" => self.new_tab(),
            "Close current tab" if !self.tabs.is_empty() => {
                self.request_close_tab_in_pane(self.panes.focus(), self.active)
            }
            rustidian::commands::SPLIT_RIGHT => {
                self.split_active(rustidian::panes::Orientation::Side)
            }
            rustidian::commands::SPLIT_DOWN => {
                self.split_active(rustidian::panes::Orientation::Stacked)
            }
            rustidian::commands::CLOSE_PANE => self.close_pane(self.panes.focus()),
            rustidian::commands::TOGGLE_CANVAS_LIBRARY => {
                if let Some(tab) = self.tabs.get(self.active)
                    && crate::canvas_ui::is_canvas_tab(tab)
                {
                    self.canvases.toggle_library(tab.id());
                }
            }
            rustidian::commands::TOGGLE_NOTE_BOARD => self.cycle_board_mode(),
            rustidian::commands::GO_TO_NOTE => self.go_to_mode(BoardMode::Note),
            rustidian::commands::GO_TO_BOARD => self.go_to_mode(BoardMode::Board),
            rustidian::commands::GO_TO_LIST => self.go_to_mode(BoardMode::List),
            rustidian::commands::EXPORT_BOARD_AS_NOTE => self.export_board_list(),
            name if rustidian::commands::is_board_command(name) => self.run_board_command(name),
            rustidian::commands::FOCUS_OTHER_PANE => {
                if let Some(other) = self.panes.other() {
                    self.focus_pane(other);
                }
            }
            "Go to next tab" => self.step_tab(false),
            "Go to previous tab" => self.step_tab(true),
            "File recovery: Open local history" => self.open_recovery(true),
            // Histórico H3/H4
            rustidian::commands::EXPORT_HTML => self.start_export(crate::export_ui::Format::Html),
            rustidian::commands::EXPORT_PDF => self.start_export(crate::export_ui::Format::Pdf),
            rustidian::commands::SHOW_TASKS => self.show_tasks_panel(),
            rustidian::commands::UNDO_BRANCHES => self.open_undo_branches(),
            rustidian::commands::FIND_ERASED => self.open_find_erased(),
            rustidian::commands::PASSAGE_HISTORY => self.open_passage_history(),
            "Workspaces: Manage workspace layouts" => self.show_workspaces(false),
            "Workspaces: Load workspace layout" => self.show_workspaces(true),
            "Workspaces: Save layout" | "Workspaces: Save and load another layout" => {
                match self.save_named_workspace() {
                    Ok(true) => {
                        if command == "Workspaces: Save and load another layout" {
                            self.show_workspaces(true);
                        }
                    }
                    Ok(false) => self.show_workspaces(false),
                    Err(error) => self.error = Some(error),
                }
            }
            "Daily notes: Open today's daily note" => self.open_daily(),
            rustidian::commands::OPEN_WEEKLY_NOTE => {
                self.open_periodic(rustidian::note_aids::Period::Weekly)
            }
            rustidian::commands::OPEN_MONTHLY_NOTE => {
                self.open_periodic(rustidian::note_aids::Period::Monthly)
            }
            rustidian::commands::OPEN_QUARTERLY_NOTE => {
                self.open_periodic(rustidian::note_aids::Period::Quarterly)
            }
            rustidian::commands::OPEN_YEARLY_NOTE => {
                self.open_periodic(rustidian::note_aids::Period::Yearly)
            }
            "Unique note creator: Create new unique note" => {
                self.open_created_note(rustidian::note_aids::Config::create_unique, false, false);
            }
            rustidian::commands::ADD_UNIQUE_LINK if self.editable_note() => {
                if let Some(vault) = &self.vault {
                    match self
                        .note_aids
                        .unique_link(vault, chrono::Local::now().fixed_offset())
                    {
                        Ok(text) => self.editor.insert_wiki_link(&self.tabs[self.active], text),
                        Err(error) => self.error = Some(error),
                    }
                }
            }
            "Random note: Open random note" => {
                if let Some(path) = self
                    .vault
                    .as_ref()
                    .and_then(rustidian::note_aids::random_note)
                {
                    self.open_note(&path);
                } else {
                    self.status = "Nenhuma nota Markdown neste cofre.".into();
                }
            }
            "Templates: Insert template" if self.editable_note() => {
                self.ask(Dialog::InsertTemplate);
            }
            "Templates: Insert current date" | "Templates: Insert current time"
                if self.editable_note() =>
            {
                let variable = if command.ends_with("date") {
                    "{{date}}"
                } else {
                    "{{time}}"
                };
                let tab = &self.tabs[self.active];
                let text = self.note_aids.expand(
                    variable,
                    &tab.document.title(),
                    chrono::Local::now().fixed_offset(),
                );
                self.editor.insert_text(tab, text);
            }
            "Open settings" => self.ask(Dialog::Settings),
            name if rustidian::commands::edit_tool(name).is_some() => {
                if self.editable_note()
                    && let Some(tool) = rustidian::commands::edit_tool(name)
                    && let Some(tab) = self
                        .tabs
                        .get(self.active)
                        .filter(|tab| !tab.document.is_plain_text())
                {
                    self.editor.run_tool(tab, tool);
                    ctx.request_repaint();
                }
            }
            rustidian::commands::PREVIOUS_HEADING => self.go_to_heading(ctx, false),
            rustidian::commands::NEXT_HEADING => self.go_to_heading(ctx, true),
            rustidian::commands::INSERT_TABLE if self.editable_note() => {
                self.ask(Dialog::InsertTable)
            }
            rustidian::commands::TABLE_FROM_SELECTION
            | rustidian::commands::FORMAT_TABLE
            | rustidian::commands::FORMAT_ALL_TABLES
                if self.editable_note() =>
            {
                let operation = match command {
                    rustidian::commands::TABLE_FROM_SELECTION => {
                        crate::editor_ui::TableEdit::FromSelection
                    }
                    rustidian::commands::FORMAT_TABLE => crate::editor_ui::TableEdit::FormatAtCaret,
                    _ => crate::editor_ui::TableEdit::FormatAll,
                };
                self.editor
                    .table_command(&self.tabs[self.active], operation);
            }
            "New note" => self.create_note(),
            "New canvas" => self.create_canvas_in(Path::new("")),
            rustidian::commands::NEW_DRAWING => {
                let pasta = self
                    .tabs
                    .get(self.active)
                    .and_then(|tab| tab.document.path.parent())
                    .map(Path::to_owned)
                    .unwrap_or_default();
                self.create_drawing_in(&pasta);
            }
            "New folder" => self.ask(Dialog::NewFolder),
            "Add property" => self.ask(Dialog::AddProperty),
            "Rename or move file" => {
                if let Some(path) = self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.path.clone())
                {
                    self.ask_file(Dialog::RenameNote, path);
                }
            }
            "Move file to system Trash" => {
                if let Some(path) = self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.path.clone())
                {
                    self.ask_file(Dialog::TrashNote, path);
                }
            }
            rustidian::commands::OPEN_FILE => {
                self.start_open_picker(rustidian::native_picker::Kind::File)
            }
            rustidian::commands::OPEN_FOLDER => {
                self.start_open_picker(rustidian::native_picker::Kind::Folder)
            }
            "Open a file" => self.ask(Dialog::QuickOpen),
            rustidian::commands::OPEN_RECENT_NOTE => {
                self.ask(Dialog::QuickOpen);
                self.recent_only = true;
            }
            "Open vault" => self.change_vault(),
            "Open another vault" => self.manage_vaults(),
            "Create new vault" => {
                self.vault_manager
                    .show_create(self.vault.as_ref().map(|vault| vault.root.as_path()));
            }
            "Bookmark current file" => {
                if let Some(path) = self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.path.clone())
                {
                    self.add_bookmark(&path);
                }
            }
            "Show bookmarks" => {
                self.set_focus_mode(false);
                self.show_left = true;
                self.show_bookmarks = true;
            }
            "Save note" => {
                self.encerrar_desenhos(true);
                self.save(self.active);
                self.save_cards();
            }
            "Save a copy" => self.ask(Dialog::SaveCopy),
            "Live preview" => self.set_view(View::Live),
            "Reading view" => self.set_view(View::Read),
            "Source editing" => self.set_view(View::Source),
            "Split source and preview" => self.set_view(View::Split),
            // No modo foco os painéis já estão escondidos: pedir um deles sai do foco, em vez de
            // trocar um estado que ninguém vê.
            "Toggle left sidebar" if self.focus_mode => self.set_focus_mode(false),
            "Toggle right sidebar" if self.focus_mode => self.set_focus_mode(false),
            "Toggle left sidebar" => self.show_left = !self.show_left,
            "Toggle right sidebar" => self.show_right = !self.show_right,
            rustidian::commands::TOGGLE_FOCUS_MODE => self.set_focus_mode(!self.focus_mode),
            // Sem atalho: só pela paleta de comandos. Troca claro e escuro e mantém a paleta de
            // cores; grava como o seletor das Configurações (a sessão na hora e o app inteiro).
            "Switch appearance" => {
                let (dark, appearance) = (self.dark, self.appearance);
                self.dark = !dark;
                self.appearance = theme::Appearance::from_dark(self.dark);
                theme::apply(ctx, self.dark);
                if let Err(error) = self.write_session() {
                    (self.dark, self.appearance) = (dark, appearance);
                    theme::apply_appearance(ctx, appearance);
                    self.error = Some(format!("As configurações não foram salvas: {error}"));
                } else {
                    theme::palette::remember_appearance(self.appearance);
                }
            }
            "Refresh vault" => {
                if let Some(vault) = &self.vault {
                    self.queue_index(vault.root.clone());
                }
            }
            _ => {}
        }
    }

    fn duplicate_file(&mut self, path: &Path) {
        let folder = self
            .vault
            .as_ref()
            .is_some_and(|vault| vault.folders.iter().any(|entry| entry == path));
        let drafts: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| {
                tab.document.dirty()
                    && if folder {
                        tab.document.path.starts_with(path)
                    } else {
                        tab.document.path == path
                    }
            })
            .map(|(index, _)| index)
            .collect();
        for index in drafts {
            if !self.save(index) {
                return;
            }
        }
        let Some(vault) = &mut self.vault else {
            return;
        };
        let copied = if folder {
            vault.duplicate_folder(path)
        } else {
            vault.duplicate_file(path)
        };
        match copied {
            Ok(copy) => {
                self.refresh_file_views();
                self.error = None;
                if folder {
                    self.status = format!("Pasta copiada para {}", copy.display());
                    self.reveal_folder = Some(copy.clone());
                    crate::explorer_selection::select(&self.ctx, &copy);
                } else {
                    self.open_note_at(&copy, true);
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// A aba ativa é uma nota Markdown de verdade (não imagem, quadro nem grafo): só então exporta.
    fn export_available(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|tab| {
            !tab.document.is_blank()
                && !tab.document.is_image()
                && tab.view != View::Graph
                && rustidian::vault::is_markdown(&tab.document.path)
        })
    }

    /// Exportar a nota ativa: o diálogo de salvar, o arquivo e (no PDF) o Edge rodam em threads.
    fn start_export(&mut self, format: crate::export_ui::Format) {
        if !self.export_available() {
            self.error = Some("Abra uma nota Markdown para exportar.".into());
            return;
        }
        let tab = &self.tabs[self.active];
        let job = crate::export_ui::Job::new(
            format,
            self.vault.as_ref(),
            &tab.document.path,
            &tab.document.text,
        );
        match self.export.start(&self.ctx, job) {
            Ok(()) => {
                self.error = None;
                self.status = match format {
                    crate::export_ui::Format::Html => "Exportando a nota em HTML…".into(),
                    crate::export_ui::Format::Pdf => "Exportando a nota em PDF…".into(),
                };
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn editable_note(&mut self) -> bool {
        if self.can_edit_active() {
            true
        } else if self
            .tabs
            .get(self.active)
            .is_some_and(|tab| self.rename_locked(&tab.document.path))
        {
            self.refuse_while_renaming();
            false
        } else {
            self.error = Some("Abra primeiro uma nota em um modo de edição.".into());
            false
        }
    }

    fn can_edit_active(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|tab| {
            !tab.document.is_blank()
                && !tab.document.is_image()
                && !matches!(tab.view, View::Read | View::Graph)
                && !self.rename_locked(&tab.document.path)
        })
    }

    fn create_quick_note(&mut self, name: &str, new_tab: bool) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        let path = rustidian::paths::markdown_name(Path::new(name));
        if path
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
            || rustidian::vault::is_ignored_path(&path)
        {
            self.error = Some("Escolha um caminho de nota visível dentro deste cofre.".into());
            return false;
        }
        if self.refuse_while_renaming() {
            return false;
        }
        let new_tab = new_tab || self.tabs.get(self.active).is_some_and(|tab| tab.pinned);
        if !new_tab
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| tab.document.dirty())
            && !self.save(self.active)
        {
            return false;
        }
        let Some(vault) = &mut self.vault else {
            self.error = Some("Abra um cofre antes de criar uma nota.".into());
            return false;
        };
        let mut document = Document::new(path.clone());
        if let Err(error) = vault.save(&mut document) {
            self.error = Some(error);
            return false;
        }
        self.refresh_file_views();
        self.error = None;
        self.open_note_at(&path, new_tab);
        self.set_view(View::Live);
        self.status = format!("{} criado", rustidian::paths::display_path(&path));
        true
    }

    fn create_note(&mut self) {
        self.create_note_in(Path::new(""));
    }

    fn create_note_in(&mut self, folder: &Path) {
        let Some(vault) = &mut self.vault else {
            self.error = Some("Abra um cofre antes de criar uma nota.".into());
            return;
        };
        match vault.create_untitled_in(folder) {
            Ok(document) => {
                let path = document.path.clone();
                let title = document.title();
                self.refresh_file_views();
                self.dialog = None;
                self.error = None;
                self.status = format!("{} criado", rustidian::paths::display_path(&path));
                if self
                    .tabs
                    .get(self.active)
                    .is_some_and(|tab| tab.document.is_blank() && !tab.pinned)
                {
                    self.tabs[self.active] = Tab::new(document);
                } else {
                    self.tabs.push(Tab::new(document));
                    self.active = self.tabs.len() - 1;
                }
                self.set_view(View::Live);
                if self.editor_preferences.inline_title {
                    self.editor.focus = false;
                    self.align_pane_state();
                    self.title.begin_edit(&path, &title);
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// O modo da aba ativa: nota, quadro desenhado ou Lista do quadro. `None` para o que não é
    /// nota nem quadro (imagem, texto puro, aba em branco, grafo).
    fn board_mode(&self) -> Option<BoardMode> {
        let tab = self.tabs.get(self.active)?;
        if tab.document.is_blank() || tab.document.is_image() || tab.view == View::Graph {
            return None;
        }
        // Um desenho não é nota nem quadro: não se converte.
        if tab.is_drawing() {
            return None;
        }
        if rustidian::canvas::is_canvas(&tab.document.path) {
            Some(if tab.board_list && tab.view != View::Source {
                BoardMode::List
            } else {
                BoardMode::Board
            })
        } else if rustidian::vault::is_markdown(&tab.document.path) {
            Some(BoardMode::Note)
        } else {
            None
        }
    }

    /// O seletor segmentado "Nota | Quadro | Lista" do cabeçalho: marca o modo atual e devolve o
    /// modo em que o usuário tocou (outro que o atual). Cada segmento tem a altura de um controle
    /// (32 px), para o toque.
    fn mode_selector(&self, ui: &mut egui::Ui, focused: bool) -> Option<BoardMode> {
        let current = self.board_mode()?;
        let mut picked = None;
        let modes = [BoardMode::Note, BoardMode::Board, BoardMode::List];
        ui.spacing_mut().item_spacing.x = 0.0;
        for (index, mode) in modes.into_iter().enumerate() {
            let radius = 6;
            let corners = egui::CornerRadius {
                nw: if index == 0 { radius } else { 0 },
                sw: if index == 0 { radius } else { 0 },
                ne: if index == modes.len() - 1 { radius } else { 0 },
                se: if index == modes.len() - 1 { radius } else { 0 },
            };
            let selected = mode == current;
            // O modo atual com fundo neutro e texto cheio; os outros em cinza. Sem a cor de
            // destaque: o seletor aparece em toda nota e não deve ser o que mais chama a atenção.
            // No painel sem foco (tela dividida) nada fica cheio, para o painel ativo se destacar.
            let mut text = RichText::new(mode.label()).size(13.0);
            text = if selected && focused {
                text.strong().color(ui.visuals().strong_text_color())
            } else if selected {
                text.color(ui.visuals().text_color())
            } else {
                text.color(ui.visuals().weak_text_color())
            };
            // O modo atual fica marcado nos dois painéis (o fundo diz o modo); o painel com foco
            // se distingue pelo texto cheio e pela aba.
            let mut button = egui::Button::new(text);
            if selected {
                button = button.fill(ui.visuals().widgets.hovered.weak_bg_fill);
            }
            let response = ui
                .add(
                    button
                        .frame(true)
                        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                        .selected(selected)
                        .corner_radius(corners)
                        .min_size(egui::vec2(SEGMENT_WIDTH, theme::space::CONTROL)),
                )
                .on_hover_text(match mode {
                    BoardMode::Note => "Ver como nota",
                    BoardMode::Board => "Ver como quadro",
                    BoardMode::List => "Ver o quadro como lista",
                });
            crate::ui_probe::record(
                ui.ctx(),
                format!("board-mode-select:{}", mode.label()),
                response.rect,
            );
            if response.clicked() && !selected {
                picked = Some(mode);
            }
        }
        ui.spacing_mut().item_spacing.x = theme::space::S;
        picked
    }

    /// Uma mensagem de status vale para a aba e o modo em que nasceu: ao trocar de aba ou de
    /// modo (nota, quadro, Lista) ela sai, para o rodapé não contar o que já não é verdade.
    /// Uma mensagem escrita neste mesmo quadro (`before` é o texto do começo dele) fica.
    fn status_follows_scope(&mut self, before: &str) {
        let scope = (
            self.tabs.get(self.active).map(Tab::id),
            self.tabs
                .get(self.active)
                .map(|tab| tab.document.path.clone())
                .unwrap_or_default(),
            self.board_mode(),
        );
        if scope != self.status_scope {
            if self.status == before {
                self.status.clear();
            }
            self.status_scope = scope;
        }
    }

    /// H2b: Ctrl+Shift+B cicla Nota, Quadro e Lista. Da Lista volta à nota par (ou ao quadro,
    /// se a nota par não existe). Num quadro em código-fonte, volta ao quadro desenhado.
    fn cycle_board_mode(&mut self) {
        let Some(mode) = self.board_mode() else {
            if self.tabs.get(self.active).is_some_and(|tab| {
                !tab.document.is_blank() && !tab.document.is_image() && tab.view != View::Graph
            }) {
                self.status = "Só uma nota ou um quadro alterna.".into();
            }
            return;
        };
        if mode == BoardMode::Board
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| tab.view == View::Source)
        {
            self.go_to_mode(BoardMode::Board);
            return;
        }
        let next = match mode {
            BoardMode::Note => BoardMode::Board,
            BoardMode::Board => BoardMode::List,
            BoardMode::List if self.pair_note().is_some() => BoardMode::Note,
            BoardMode::List => BoardMode::Board,
        };
        self.go_to_mode(next);
    }

    /// H2b: vai para o modo pedido (atalho, paleta e seletor do cabeçalho usam este caminho).
    /// Quadro e Lista criam o quadro par de uma nota se ele não existe; Nota, num quadro sem
    /// nota par, só avisa.
    fn go_to_mode(&mut self, target: BoardMode) {
        let Some(current) = self.board_mode() else {
            return;
        };
        let source = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.view == View::Source);
        match (current, target) {
            (BoardMode::Note, BoardMode::Note) => {}
            (BoardMode::Note, BoardMode::Board) => {
                self.open_board_of_note();
            }
            (BoardMode::Note, BoardMode::List) => {
                if self.open_board_of_note() {
                    self.set_board_list(true);
                }
            }
            (BoardMode::Board | BoardMode::List, BoardMode::Note) => self.open_pair_note(),
            (BoardMode::Board, BoardMode::Board) | (BoardMode::List, BoardMode::Board) => {
                if source {
                    self.set_view(View::Read);
                }
                self.set_board_list(false);
            }
            (BoardMode::Board, BoardMode::List) => self.set_board_list(true),
            (BoardMode::List, BoardMode::List) => {}
        }
    }

    /// Liga ou desliga a Lista na aba ativa, se ela é um quadro (e a mostra desenhada, não como
    /// código-fonte).
    fn set_board_list(&mut self, on: bool) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if !rustidian::canvas::is_canvas(&tab.document.path) || tab.document.is_blank() {
            return;
        }
        if on && tab.view == View::Source {
            tab.set_view(View::Read);
        }
        tab.board_list = on;
    }

    /// A nota `X.md` par do quadro ativo, se o quadro está na aba e a nota existe no cofre.
    fn pair_note(&self) -> Option<PathBuf> {
        let tab = self.tabs.get(self.active)?;
        if !rustidian::canvas::is_canvas(&tab.document.path) {
            return None;
        }
        let note = rustidian::board_note::note_of(&tab.document.path);
        self.vault
            .as_ref()
            .is_some_and(|vault| vault.note(&note).is_some())
            .then_some(note)
    }

    /// Da nota `X.md` ao quadro par `X.canvas`, na mesma aba: cria o quadro a partir da nota se
    /// ele não existe (sem tocar no `.md`) e o abre. `false` se não deu.
    fn open_board_of_note(&mut self) -> bool {
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let note = tab.document.path.clone();
        let text = tab.document.text.clone();
        let board = rustidian::board_note::board_of(&note);
        let open_here = self.tabs.iter().any(|tab| tab.document.path == board);
        let on_disk = self
            .vault
            .as_ref()
            .is_some_and(|vault| std::fs::symlink_metadata(vault.root.join(&board)).is_ok());
        if !open_here && !on_disk {
            let Some(vault) = self.vault.as_mut() else {
                self.error = Some("Abra um cofre antes de criar um quadro.".into());
                return false;
            };
            let linked = rustidian::board_note::linked_files(&note, &text, |target| {
                vault.resolve_destination(&note, target)
            });
            let canvas = rustidian::board_note::board_from_note(&note, &linked);
            let mut document = Document::new(board.clone());
            document.text = canvas.to_json();
            if let Err(error) = vault.save(&mut document) {
                self.error = Some(error);
                return false;
            }
            self.refresh_file_views();
            self.status = format!(
                "Quadro {} criado a partir da nota ({} ligadas). A nota não foi alterada.",
                board.display(),
                linked.len()
            );
        }
        self.open_note(&board);
        self.tabs
            .get(self.active)
            .is_some_and(|tab| tab.document.path == board)
    }

    /// Do quadro `X.canvas` à nota par `X.md`, se ela existe.
    fn open_pair_note(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if !rustidian::canvas::is_canvas(&tab.document.path) {
            return;
        }
        match self.pair_note() {
            Some(note) => self.open_note(&note),
            // Sem nota par: pergunta, dentro do app, se é para criar (ver `pair_note_dialog`).
            None => self.pair_note_ask = Some(rustidian::board_note::note_of(&tab.document.path)),
        }
    }

    /// "Criar a nota X?": a pergunta de quando se pede "Nota" num quadro sem nota par. Criar gera
    /// `X.md` com `# X` e abre no modo Nota; Cancelar (ou Esc) deixa tudo como estava.
    fn pair_note_dialog(&mut self, ctx: &egui::Context) {
        let Some(note) = self.pair_note_ask.clone() else {
            return;
        };
        let title = rustidian::vault::file_title(&note);
        let mut answer = None;
        let response = egui::Modal::new(egui::Id::unique("pair-note-ask"))
            .frame(theme::dialog_frame(ctx))
            .show(ctx, |ui| {
                theme::dialog_style(ui);
                ui.set_width(440.0);
                ui.heading(format!("Criar a nota {title}?"));
                ui.label(
                    "Este quadro ainda não tem uma nota com o mesmo nome. A nota nasce com o título e o quadro continua como está.",
                );
                ui.add_space(theme::space::L);
                ui.horizontal(|ui| {
                    let size = egui::vec2(96.0, theme::space::CONTROL);
                    let create = ui.add(egui::Button::new("Criar").min_size(size));
                    crate::ui_probe::record(ctx, "pair-note-create", create.rect);
                    let cancel = ui.add(egui::Button::new("Cancelar").min_size(size));
                    crate::ui_probe::record(ctx, "pair-note-cancel", cancel.rect);
                    if cancel.clicked() {
                        answer = Some(false);
                    } else if create.clicked()
                        || ui.input_mut(|input| {
                            input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                        })
                    {
                        answer = Some(true);
                    }
                });
            });
        crate::ui_probe::record(ctx, "dialog:pair-note", response.response.rect);
        if answer.is_none() && response.should_close() {
            answer = Some(false);
        }
        match answer {
            Some(true) => {
                self.pair_note_ask = None;
                self.create_pair_note(&note);
            }
            Some(false) => {
                self.pair_note_ask = None;
                self.focus_editor();
            }
            None => {}
        }
    }

    /// Cria a nota `note` (`X.md`, vazia com `# X`) ao lado do quadro e abre no modo Nota.
    fn create_pair_note(&mut self, note: &Path) {
        let Some(vault) = self.vault.as_mut() else {
            self.error = Some("Abra um cofre antes de criar uma nota.".into());
            return;
        };
        let mut document = Document::new(note.to_path_buf());
        document.text = format!(
            "# {}

",
            document.title()
        );
        if let Err(error) = vault.save(&mut document) {
            self.error = Some(error);
            return;
        }
        self.refresh_file_views();
        self.open_note(note);
        self.status = format!("Nota {} criada.", note.display());
    }

    /// H2b: grava a visão Lista do quadro ativo como uma nota NOVA (uma cópia: nunca sobrescreve
    /// nada e não acompanha o quadro).
    fn export_board_list(&mut self) {
        if self.active >= self.tabs.len() {
            return;
        }
        let (before, after) = self.tabs.split_at_mut(self.active);
        let Some((tab, after)) = after.split_first_mut() else {
            return;
        };
        if !crate::canvas_ui::is_canvas_tab(tab) {
            return;
        }
        let notes = crate::canvas_notes::Notes::new(
            self.vault.as_ref(),
            before,
            after,
            &mut self.card_tabs,
        );
        let text = match crate::canvas_ui::list_markdown(tab, &notes) {
            Ok(text) => text,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let board = tab.document.path.clone();
        let Some(vault) = self.vault.as_mut() else {
            self.error = Some("Abra um cofre primeiro.".into());
            return;
        };
        match write_new_note(
            vault,
            board.parent().unwrap_or(Path::new("")),
            &text,
            |taken| rustidian::board_note::export_file_name(&board, taken),
        ) {
            Ok(path) => {
                self.refresh_file_views();
                self.status = format!("Cópia criada: {} (não acompanha o quadro)", path.display());
                self.open_note_at(&path, true);
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// H2b: uma nota (ou pasta) mudou de nome ou de lugar pelo app: os cartões dos quadros que
    /// apontavam para ela passam a apontar para o lugar novo. Quadro aberto numa aba é mexido na
    /// aba (autosave e portão do sync de sempre); quadro fechado, pelo caminho normal de salvar.
    fn retarget_boards(&mut self, source: &Path, destination: &Path) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let from = source.to_string_lossy().replace('\\', "/");
        let to = destination.to_string_lossy().replace('\\', "/");
        let mut changed = 0usize;
        let mut failed = Vec::new();
        for tab in self
            .tabs
            .iter_mut()
            .filter(|tab| rustidian::canvas::is_canvas(&tab.document.path))
        {
            if let Some(text) =
                rustidian::canvas_index::retarget_files(&tab.document.text, &from, &to)
            {
                tab.document.text = text;
                tab.edited();
                changed += 1;
            }
        }
        let open: Vec<PathBuf> = self
            .tabs
            .iter()
            .map(|tab| tab.document.path.clone())
            .collect();
        let boards: Vec<PathBuf> = vault
            .attachments
            .iter()
            .filter(|path| rustidian::canvas::is_canvas(path) && !open.contains(path))
            .cloned()
            .collect();
        for board in boards {
            let Ok(mut document) = vault.open_document(&board) else {
                continue;
            };
            let Some(text) = rustidian::canvas_index::retarget_files(&document.text, &from, &to)
            else {
                continue;
            };
            document.text = text;
            match vault.save(&mut document) {
                Ok(()) => changed += 1,
                Err(error) => failed.push(format!("{}: {error}", board.display())),
            }
        }
        if changed > 0 && failed.is_empty() {
            self.canvas_index_check = None;
            self.ctx.request_repaint();
        }
        if !failed.is_empty() {
            self.error = Some(format!(
                "Alguns quadros não acompanharam o novo nome: {}",
                failed.join("; ")
            ));
        }
    }

    /// Cria um quadro vazio (`Quadro.canvas`, `Quadro 1.canvas`...) na pasta e abre numa aba.
    fn create_canvas_in(&mut self, folder: &Path) {
        let Some(vault) = &mut self.vault else {
            self.error = Some("Abra um cofre antes de criar um quadro.".into());
            return;
        };
        let mut created = None;
        for number in 0..10_000u32 {
            let name = if number == 0 {
                "Quadro.canvas".to_owned()
            } else {
                format!("Quadro {number}.canvas")
            };
            let path = folder.join(name);
            let absolute = vault.root.join(&path);
            if std::fs::symlink_metadata(&absolute).is_ok() {
                continue;
            }
            let mut document = Document::new(path);
            document.text = rustidian::canvas::EMPTY.to_owned();
            match vault.save(&mut document) {
                Ok(()) => {
                    created = Some(document);
                    break;
                }
                // Outra janela pode ter criado este nome agora: tenta o próximo.
                Err(_) if std::fs::symlink_metadata(&absolute).is_ok() => continue,
                Err(error) => {
                    self.error = Some(error);
                    return;
                }
            }
        }
        let Some(document) = created else {
            self.error = Some("Não foi possível achar um nome de quadro livre.".into());
            return;
        };
        let path = document.path.clone();
        self.refresh_file_views();
        self.dialog = None;
        self.error = None;
        self.status = format!("{} criado", rustidian::paths::display_path(&path));
        if self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.document.is_blank() && !tab.pinned)
        {
            self.tabs[self.active] = Tab::new(document);
        } else {
            self.tabs.push(Tab::new(document));
            self.active = self.tabs.len() - 1;
        }
        self.ctx.request_repaint();
    }

    /// "Novo desenho": um `.excalidraw.md` vazio em `folder`, sem sobrescrever nada, já aberto.
    fn create_drawing_in(&mut self, folder: &Path) {
        use rustidian::i18n::t;
        let Some(vault) = &mut self.vault else {
            self.error = Some(t("Open a vault before creating a drawing.").into());
            return;
        };
        let base = format!("Desenho {}", chrono::Local::now().format("%Y-%m-%d %Hh%M"));
        let mut created = None;
        for number in 1..10_000u32 {
            let name = if number == 1 {
                format!("{base}.excalidraw.md")
            } else {
                format!("{base} {number}.excalidraw.md")
            };
            let path = folder.join(name);
            let absolute = vault.root.join(&path);
            if std::fs::symlink_metadata(&absolute).is_ok() {
                continue;
            }
            let mut document = Document::new(path);
            document.text = rustidian::excalidraw::desenho_novo();
            match vault.save(&mut document) {
                Ok(()) => {
                    created = Some(document.path);
                    break;
                }
                // Outra janela pode ter criado este nome agora: tenta o próximo.
                Err(_) if std::fs::symlink_metadata(&absolute).is_ok() => continue,
                Err(error) => {
                    self.error = Some(error);
                    return;
                }
            }
        }
        let Some(path) = created else {
            self.error = Some(t("No free drawing name was found.").into());
            return;
        };
        self.refresh_file_views();
        self.dialog = None;
        self.error = None;
        self.status = format!(
            "{}: {}",
            t("Drawing created"),
            rustidian::paths::display_path(&path)
        );
        let new_tab = !self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.document.is_blank() && !tab.pinned);
        self.open_note_at(&path, new_tab);
        // A aba em branco reaproveitada também abre desenhada.
        if let Some(tab) = self.tabs.get_mut(self.active)
            && tab.document.path == path
        {
            tab.open_drawing_view();
        }
        self.ctx.request_repaint();
    }

    fn open_daily(&mut self) {
        self.open_created_note(rustidian::note_aids::Config::create_daily, false, false);
    }

    fn open_periodic(&mut self, period: rustidian::note_aids::Period) {
        self.open_created_note(
            move |config, vault, now| config.create_periodic(vault, period, now),
            false,
            false,
        );
    }

    /// Cria a nota com `create` e a abre no lugar, em aba nova ou no outro painel.
    fn open_created_note(
        &mut self,
        create: impl FnOnce(
            &rustidian::note_aids::Config,
            &mut Vault,
            chrono::DateTime<chrono::FixedOffset>,
        ) -> rustidian::vault::Result<PathBuf>,
        new_tab: bool,
        other_pane: bool,
    ) {
        if self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.document.dirty())
            && !self.save(self.active)
        {
            return;
        }
        let Some(vault) = &mut self.vault else {
            return;
        };
        match create(&self.note_aids, vault, chrono::Local::now().fixed_offset()) {
            Ok(path) => {
                self.tree = Tree::from_vault(vault);
                self.files = listagem::Files::from_vault(vault);
                self.search_cache.invalidate();
                self.error = None;
                if other_pane {
                    self.open_note_in_other_pane(&path, rustidian::panes::Orientation::Side);
                } else {
                    self.open_note_at(&path, new_tab);
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn insert_template(&mut self, path: &Path) -> bool {
        if !self.editable_note() {
            return false;
        }
        let tab = &self.tabs[self.active];
        if !self
            .template_source
            .as_ref()
            .is_some_and(|(id, source)| *id == tab.id() && source == &tab.document.text)
        {
            self.error = Some("Esta nota mudou enquanto o seletor de modelos estava aberto. Feche e reabra o seletor para escolher um ponto de inserção.".into());
            return false;
        }
        let Some(vault) = &self.vault else {
            return false;
        };
        match self.note_aids.render_template(
            vault,
            path,
            &tab.document.title(),
            chrono::Local::now().fixed_offset(),
        ) {
            Ok(text) => {
                self.editor.insert_text(tab, text);
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }
}

impl eframe::App for NotesApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        #[cfg(feature = "agente")]
        self.agent.raw_input(ctx, raw);
        self.system_theme.update(ctx, raw, self.appearance);
        self.page_pan.raw_input(
            ctx,
            raw,
            !self.interaction_blocked() && self.view() != View::Graph,
        );
        let editing_tab = self
            .tabs
            .get(self.active)
            .filter(|tab| {
                matches!(tab.view, View::Live | View::Source | View::Split)
                    && !tab.document.is_image()
            })
            .map(Tab::id);
        self.editor
            .raw_input(ctx, raw, editing_tab, self.view() == View::Live);
    }

    /// Runs before every `ui` pass and alone while the window is hidden, so
    /// hand-offs, signals and close requests never wait for a drawn frame.
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Only the single-instance hand-off (Unix) raises the window.
        #[cfg(not(unix))]
        let _ = &frame;
        let result = self
            .reveal_result
            .as_ref()
            .and_then(|receiver| match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                    "O pedido ao gerenciador de arquivos foi interrompido. Tente de novo.".into(),
                )),
            });
        if let Some(result) = result {
            self.reveal_result = None;
            match result {
                Ok(()) => self.status = "Mostrado no gerenciador de arquivos do sistema".into(),
                Err(error) => {
                    self.status.clear();
                    eprintln!("O pedido ao gerenciador de arquivos falhou: {error}");
                    self.error = Some(
                        "Não foi possível mostrar este item no gerenciador de arquivos do sistema. Tente de novo.".into(),
                    );
                }
            }
        }
        if let Some(outcome) = self.export.poll(&self.ctx) {
            match outcome {
                crate::export_ui::Outcome::Done(path) => {
                    self.status = format!("Exportado: {}", path.display());
                }
                crate::export_ui::Outcome::Failed(error) => {
                    self.status.clear();
                    self.error = Some(error);
                }
                crate::export_ui::Outcome::Cancelled => self.status.clear(),
            }
        }
        if let Some(outcome) = self.desenhos.poll(&self.ctx) {
            use rustidian::excalidraw::exportar::Aviso;
            match outcome {
                Aviso::Exportado(path) => {
                    self.status = format!("Exportado: {}", path.display());
                }
                Aviso::Falhou(error) => {
                    self.status.clear();
                    self.error = Some(error);
                }
                Aviso::Cancelado => self.status.clear(),
            }
        }
        #[cfg(unix)]
        let launches: Vec<_> = self
            .launches
            .as_ref()
            .map(|launches| launches.try_iter().collect())
            .unwrap_or_default();
        #[cfg(unix)]
        for crate::instance::Request { path, token, shown } in launches {
            let kind = |path: &Path| {
                if path.is_dir() {
                    rustidian::native_picker::Kind::Folder
                } else {
                    rustidian::native_picker::Kind::File
                }
            };
            // What is on screen stays. A file of another vault opens as a tab
            // beside the notes being read, so a second agent's file never
            // replaces the first; a folder of another vault, which has no tab,
            // gets a window of its own.
            let other_vault = path.as_ref().and_then(|path| {
                let kind = kind(path);
                self.resolve_system_selection(kind, path)
                    .ok()
                    .filter(|(root, _)| {
                        self.vault.as_ref().is_some_and(|vault| vault.root != *root)
                    })
                    .map(|_| kind)
            });
            match (&path, other_vault) {
                (Some(path), Some(rustidian::native_picker::Kind::File)) => {
                    eprintln!(
                        "hand-off: {} is another vault; opening a tab",
                        path.display()
                    );
                    crate::window::bring_forward(ctx, frame, token.as_deref());
                    self.showing.push(shown);
                    self.open_guest_tab(path);
                    continue;
                }
                (Some(path), Some(rustidian::native_picker::Kind::Folder)) => {
                    eprintln!(
                        "hand-off: {} is another vault; this window stays",
                        path.display()
                    );
                    let _ = shown.send(crate::instance::Reply::Separate);
                    continue;
                }
                _ => {}
            }
            crate::window::bring_forward(ctx, frame, token.as_deref());
            self.showing.push(shown);
            if let Some(path) = path {
                self.open_system_selection(kind(&path), path);
            }
        }
        // A launch exits once this window has the focus. One that waits in
        // vain opens a window of its own instead; see `instance`.
        #[cfg(unix)]
        if !self.showing.is_empty() && ctx.input(|input| input.viewport().focused) == Some(true) {
            for shown in self.showing.drain(..) {
                let _ = shown.send(crate::instance::Reply::Shown);
            }
        }
        if let Some(signal) = crate::window::take_signal() {
            self.quit(ctx, signal);
        }
        if ctx.input(|input| input.viewport().close_requested()) {
            self.on_close_request(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let status_before = self.status.clone();
        self.draw(ui, frame);
        // O desenho que saiu da tela neste quadro (outra aba, outra nota) fecha o que ficou aberto.
        self.encerrar_desenhos(false);
        self.mostrar_campo_oculto();
        self.recolher_quadros();
        self.podar_quadros();
        self.status_follows_scope(&status_before);
    }
}

impl NotesApp {
    fn draw(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let frame_started = Instant::now();
        self.remember_recent_note();
        // A frame that starts on another tab than the last one is a tab switch.
        let switched_tab =
            rustidian::perf::enabled() && self.perf_tab != self.tabs.get(self.active).map(Tab::id);
        let ctx = ui.ctx().clone();
        // Only an agent reads the context file, so a vault without one gets no
        // `.rustidian` folder (on 3 Nov it appeared in ~/Desktop and changed notes
        // the GUI checks protect).
        #[cfg(feature = "agente")]
        if let Some(vault) = &self.vault
            && self.agent.running()
        {
            crate::terminal_ui::write_note_context(&ctx, &vault.root);
        }
        if let Some(due) = self.attention_check {
            let now = Instant::now();
            if now < due {
                ctx.request_repaint_after(due - now);
            } else {
                self.attention_check = None;
                if ctx.input(|input| input.viewport().focused) != Some(true) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                        egui::UserAttentionType::Informational,
                    ));
                }
            }
        }
        rustidian::assets::set_remote_images(self.editor_preferences.remote_images);
        // Corretor ortografico (R10): liga/desliga e recolhe o dicionario carregado ou baixado
        // em segundo plano; enquanto ha trabalho la, pede outro quadro.
        self.editor
            .spelling
            .set_enabled(self.editor_preferences.spellcheck);
        if self.editor.spelling.poll() {
            ctx.request_repaint();
        }
        if self.editor.spelling.busy() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        self.dark = ctx.theme() == egui::Theme::Dark;
        crate::ui_probe::metric(
            &ctx,
            "appearance-system",
            if self.appearance == theme::Appearance::System {
                1.0
            } else {
                0.0
            },
        );
        crate::ui_probe::metric(&ctx, "appearance-dark", if self.dark { 1.0 } else { 0.0 });
        let local_graph_open = self.graph.local_open;
        // Event modifiers retain the gesture even if Control was released in
        // this frame. The editor consumes Ctrl+Enter before following its link.
        self.new_tab_gesture = ctx.input(|input| {
            input.events.iter().any(|event| match event {
                egui::Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    modifiers,
                    ..
                } => modifiers.command,
                egui::Event::PointerButton {
                    button,
                    pressed: false,
                    modifiers,
                    ..
                } => modifiers.command || *button == egui::PointerButton::Middle,
                _ => false,
            })
        });
        self.split_gesture = ctx.input(|input| {
            input.events.iter().any(|event| match event {
                egui::Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    modifiers,
                    ..
                }
                | egui::Event::PointerButton {
                    pressed: false,
                    modifiers,
                    ..
                } => modifiers.command && modifiers.alt,
                _ => false,
            })
        });
        // O que já usava o Esc antes deste quadro (diálogo, menu, busca...) fica com ele; o modo
        // foco só sai com um Esc que ninguém usou.
        let escape_busy = self.dialog.is_some()
            || crate::diagram_view::is_full(&ctx)
            || self.conflict_visible()
            || self.pending.is_some()
            || self.loading_root.is_some()
            || self.open_picker.active()
            || self.image_request.is_some()
            || self.vault_manager.open
            || self.workspace_manager.open
            || self.tarefas.open
            || self.recovery_manager.active()
            || self.escritor.active()
            || self.file_move.active()
            || self.replace.active()
            || self.find.open
            || egui::Popup::is_any_open(&ctx);
        if !self.conflict_visible() && self.pending.is_none() {
            crate::diagram_view::escape(&ctx);
        }
        self.editor.typewriter = self.focus_mode;
        self.sync_panes();
        self.background(&ctx);
        if crate::table_layout::take_changed(&ctx)
            && let Err(error) = self.write_session()
        {
            self.error = Some(format!("As larguras da tabela não foram salvas: {error}"));
        }
        self.shortcuts(&ctx);
        let title = format!(
            "{} — {} — {}",
            self.tabs
                .get(self.active)
                .map(Tab::title)
                .unwrap_or("Nova aba".into()),
            self.vault.as_ref().map(Vault::name).unwrap_or_default(),
            rustidian::APP_NAME
        );
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
        let file_actions_enabled = self.dialog.is_none()
            && !self.conflict_visible()
            && self.pending.is_none()
            && self.loading_root.is_none()
            && !self.open_picker.active()
            && !self.vault_manager.open
            && !self.workspace_manager.open
            && !self.tarefas.open
            && !self.recovery_manager.active()
            && !self.escritor.active()
            && !self.file_move.active()
            && !self.replace.active();
        if let Some(kind) = crate::window::title_bar(ui, &self.window_title, file_actions_enabled) {
            self.start_open_picker(kind);
        }
        let mut status_panel = egui::Panel::bottom("status")
            .exact_size(if self.focus_mode { 22.0 } else { 28.0 })
            .resizable(false);
        if self.focus_mode {
            // Sem faixa de cor: a barra some no fundo da nota e só o texto fraco fica.
            status_panel = status_panel.frame(egui::Frame::NONE.fill(ui.visuals().window_fill));
        }
        let status = status_panel.show(ui, |ui| {
            if self.focus_mode {
                self.focus_status(ui);
                return;
            }
            ui.horizontal(|ui| {
                ui.add_space(theme::space::S);
                if let Some(mode) = self.board_mode() {
                    let chip = ui.label(
                        // Discreto, como o resto da barra: na cor de destaque parecia um link.
                        RichText::new(mode.label()).size(11.0).weak(),
                    );
                    crate::ui_probe::record(ui.ctx(), "board-mode", chip.rect);
                    ui.add_space(theme::space::S);
                }
                // "<nota> salvo" sai do rodapé assim que a nota muda de novo: com "Não salvo" à
                // direita, as duas mensagens se contradiziam.
                let stale_saved = self.status.ends_with(" salvo")
                    && self
                        .tabs
                        .get(self.active)
                        .is_some_and(|tab| tab.document.dirty());
                // Sem mensagem, o rodapé diz quantas notas o cofre tem: o aviso de quando o cofre
                // abre saía ao abrir a primeira nota, e o total passava a não aparecer em lugar
                // nenhum (pendência A9).
                let notas;
                let andamento = self.rename_status();
                let texto = if let Some(andamento) = &andamento {
                    andamento
                } else if stale_saved || self.status.is_empty() {
                    notas = self.vault.as_ref().map_or_else(String::new, |vault| {
                        rustidian::i18n::contagem(vault.notes.len(), "nota", "notas")
                    });
                    &notas
                } else {
                    &self.status
                };
                ui.label(RichText::new(texto).size(11.0).weak());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(theme::space::M);
                    self.sync_status_label(ui);
                    if self
                        .tabs
                        .get(self.active)
                        .is_some_and(|tab| tab.document.is_image() && tab.view != View::Graph)
                    {
                        ui.label(RichText::new("Imagem").size(11.0).weak());
                        return;
                    }
                    if self.editor_preferences.show_mode {
                        self.show_view_mode(ui);
                    }
                    if let Some(document) = self.tabs.get(self.active).map(|tab| &tab.document)
                        && self.view() != View::Graph
                    {
                        let textos = self
                            .tabs
                            .get(self.active)
                            .filter(|tab| tab.is_drawing_tab())
                            .and_then(|tab| self.desenhos.textos(tab.id()));
                        let contado = textos.as_deref().unwrap_or(&document.text);
                        // Marcas de Markdown sozinhas ("-", "#", "[ ]") não são palavras; a
                        // regra mora em `word_goal`.
                        let (palavras, caracteres) = self.memos.counts(contado);
                        ui.label(
                            RichText::new(format!(
                                "{}   {}",
                                rustidian::i18n::contagem(palavras, "palavra", "palavras"),
                                rustidian::i18n::contagem(caracteres, "caractere", "caracteres")
                            ))
                            .size(11.0)
                            .weak(),
                        );
                        // UPSTREAM-27 F-C: com seleção na nota, a contagem do trecho.
                        if let Some(tab) = self.tabs.get(self.active)
                            && matches!(tab.view, View::Live | View::Source | View::Split)
                            && let Some(faixa) = self.editor.selected_chars(tab)
                        {
                            let (palavras, caracteres) =
                                self.memos.selection(&tab.document.text, faixa);
                            ui.label(
                                RichText::new(rustidian::i18n::selecionados(palavras, caracteres))
                                    .size(11.0)
                                    .weak(),
                            );
                        }
                        // Vários cursores (Alt+clique, Ctrl+D): a barra diz quantos há.
                        let cursores = self.tabs.get(self.active).map_or(1, |tab| {
                            if matches!(tab.view, View::Live | View::Source | View::Split) {
                                self.editor.cursors_in(tab.id())
                            } else {
                                1
                            }
                        });
                        if cursores > 1 {
                            ui.label(
                                RichText::new(rustidian::i18n::cursores(cursores))
                                    .size(11.0)
                                    .weak(),
                            );
                        }
                        // A meta do dia (item 12): desligada (0), não aparece nem é contada.
                        let meta = self.editor_preferences.word_goal;
                        if meta > 0 {
                            let editado = self.tabs.get(self.active).and_then(|tab| tab.edited_at);
                            crate::word_goal::barra(
                                ui,
                                &mut self.editor_preferences.word_goal_day,
                                meta,
                                &document.path,
                                &document.text,
                                editado,
                            );
                        }
                        // Com o salvamento automático em dia, a nota suja só espera a
                        // vez de gravar: "Salvando…", discreto. "Não salvo" em destaque
                        // fica para quando é preciso agir (autosave desligado ou falhou).
                        let conflito = self
                            .tabs
                            .get(self.active)
                            .is_some_and(|tab| self.has_conflict(tab.id()));
                        let salva_sozinha = self.autosave_enabled
                            && self.error.is_none()
                            && !conflito
                            && !self
                                .tabs
                                .get(self.active)
                                .is_some_and(|tab| tab.autosave_failed);
                        if document.dirty() && salva_sozinha {
                            ui.label(RichText::new("Salvando…").size(11.0).weak());
                        } else if document.dirty() {
                            ui.label(
                                // Depois de uma gravação que falhou, o aviso pode ser
                                // fechado; o rodapé continua dizendo, em destaque.
                                RichText::new(if conflito {
                                    rustidian::i18n::conflito::RODAPE
                                } else {
                                    "Não salvo"
                                })
                                .size(if self.error.is_some() { 12.0 } else { 11.0 })
                                .strong()
                                .color(if self.error.is_some() {
                                    ui.visuals().error_fg_color
                                } else {
                                    ui.visuals().warn_fg_color
                                }),
                            );
                        }
                        if document.dirty() {
                            let color = theme::unsaved_dot_color(
                                ui,
                                self.autosave_enabled,
                                conflito,
                                self.error.is_some()
                                    || self
                                        .tabs
                                        .get(self.active)
                                        .is_some_and(|tab| tab.autosave_failed),
                            );
                            theme::unsaved_dot(ui, color, rustidian::i18n::salvar::PONTO_DA_BARRA);
                        }
                    }
                });
            });
        });
        self.replace_notice(&ctx);
        crate::ui_probe::record(ui.ctx(), "status-bar", status.response.rect);
        if self.dialog.is_none()
            && let Some(error) = self.error.clone()
        {
            egui::Area::new(egui::Id::unique("error"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -36.0))
                .show(&ctx, |ui| {
                    // Fundo e borda no tom de alerta: no fundo do editor, uma falha que pode
                    // custar texto parecia um aviso comum.
                    let warn = ui.visuals().warn_fg_color;
                    let fill = ui.visuals().window_fill.lerp_to_gamma(warn, 0.10);
                    let frame = theme::notice_frame(&ctx)
                        .fill(fill)
                        .stroke(egui::Stroke::new(1.0, warn.gamma_multiply(0.7)));
                    frame.show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.add(
                                theme::icon_image(
                                    theme::Icon::CalloutWarning,
                                    ui.visuals().warn_fg_color,
                                )
                                .fit_to_exact_size(egui::vec2(16.0, 16.0)),
                            );
                            ui.vertical(|ui| {
                                ui.set_max_width(320.0);
                                let message = ui.add(
                                    egui::Label::new(
                                        RichText::new(rustidian::i18n::sem_codigo_do_sistema(
                                            &error,
                                        ))
                                        .size(13.0),
                                    )
                                    .wrap(),
                                );
                                crate::ui_probe::record(ui.ctx(), "error-notice", message.rect);
                                // Gravação que falhou: o arquivo que não foi gravado e o botão
                                // que tenta de novo no mesmo lugar (pendência A32).
                                let falhou = self.aba_que_nao_gravou();
                                if let Some(index) = falhou {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(rustidian::i18n::salvar::arquivo(
                                                &self.caminho_no_disco(index),
                                            ))
                                            .size(12.0)
                                            .weak(),
                                        )
                                        .wrap(),
                                    );
                                }
                                let salvar_copia = self
                                    .tabs
                                    .get(self.active)
                                    .is_some_and(|tab| tab.document.dirty());
                                if falhou.is_some() || salvar_copia {
                                    ui.horizontal_wrapped(|ui| {
                                        if let Some(index) = falhou {
                                            let again = ui
                                                .add(
                                                    egui::Button::new(
                                                        rustidian::i18n::salvar::TENTAR_DE_NOVO,
                                                    )
                                                    .stroke((1.0, ui.visuals().weak_text_color())),
                                                )
                                                .on_hover_text(
                                                    rustidian::i18n::salvar::TENTAR_DE_NOVO_DICA,
                                                );
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                "error-retry",
                                                again.rect,
                                            );
                                            if again.clicked() && self.save(index) {
                                                self.error = None;
                                            }
                                        }
                                        if salvar_copia {
                                            let copy = ui.add(
                                                egui::Button::new("Salvar uma cópia…")
                                                    .stroke((1.0, ui.visuals().weak_text_color())),
                                            );
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                "error-save-copy",
                                                copy.rect,
                                            );
                                            if copy.clicked() {
                                                self.ask(Dialog::SaveCopy);
                                            }
                                        }
                                    });
                                }
                            });
                            let dismiss = theme::icon_button(ui, theme::Icon::Close, "Dismiss");
                            crate::ui_probe::record(ui.ctx(), "error-dismiss", dismiss.rect);
                            if dismiss.clicked() {
                                self.error = None;
                            }
                        });
                    });
                });
        }
        self.sync_window(&ctx);
        self.ribbon(ui);
        self.sidebar(ui);
        self.details(ui);
        self.content(ui);
        if let Some(request) = self.editor.image_request.take() {
            self.begin_image_pick(request);
        }
        if let Some(comando) = self.editor.history_request.take() {
            self.command(comando, &ctx);
        }
        if let Some(query) = self.editor.search_request.take() {
            self.search = query;
            self.set_focus_mode(false);
            self.show_left = true;
            self.searching = true;
            self.show_bookmarks = false;
            self.search_focus = true;
            self.editor.focus = false;
        }
        if !ctx.input(|input| input.pointer.any_down())
            && (self.graph.take_changed() || local_graph_open != self.graph.local_open)
            && let Err(error) = self.write_session()
        {
            self.error = Some(format!(
                "As configurações do grafo não foram salvas: {error}"
            ));
        }
        self.show_page_preview(&ctx);
        crate::diagram_view::show_full(&ctx);
        self.capture_frame(&ctx);
        self.dialogs(&ctx);
        self.pair_note_dialog(&ctx);
        if let Some(error) = self.editor.error.take() {
            self.error = Some(error);
        }
        // Apply this frame's text events before saving. Ctrl+S can arrive in
        // the same frame as the final characters of a fast typing burst.
        if self.pending.is_none()
            && !self.open_picker.active()
            && self.loading_root.is_none()
            && !self.vault_manager.open
            && !self.workspace_manager.open
            && !self.tarefas.open
            && !self.recovery_manager.active()
            && !self.escritor.active()
            && !self.file_move.active()
            && !self.replace.active()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, Key::S))
        {
            self.encerrar_desenhos(true);
            self.save(self.active);
            self.save_cards();
        }
        self.leave_focus_on_escape(&ctx, escape_busy);
        crate::ui_probe::frame_time(&ctx, frame_started);
        if rustidian::perf::enabled() {
            let size = || self.vault.as_ref().map(Vault::perf_size);
            let elapsed = frame_started.elapsed();
            if switched_tab {
                // The first tab of the session is not a switch.
                if self.perf_tab.is_some() {
                    rustidian::perf::record("trocar_aba", elapsed, size());
                }
                self.perf_tab = self.tabs.get(self.active).map(Tab::id);
            }
            if elapsed >= rustidian::perf::SLOW_FRAME {
                rustidian::perf::record("quadro_lento", elapsed, size());
            }
        }
        if frame_started.elapsed() > Duration::from_millis(300) {
            eprintln!(
                "slow: a whole frame took {} ms (active note {} bytes)",
                frame_started.elapsed().as_millis(),
                self.tabs
                    .get(self.active)
                    .map_or(0, |tab| tab.document.text.len())
            );
        }
        self.canvases.conferir_grade(&ctx);
        crate::ui_probe::flush(&ctx);
        if self.first_frame {
            eprintln!(
                "first_ui_frame_prepared_us={}",
                self.started.elapsed().as_micros()
            );
            self.first_frame = false;
        }
    }
}

impl NotesApp {
    /// The Agent terminal lives in the right sidebar beside the open note.
    #[cfg(feature = "agente")]
    fn open_agent(&mut self) {
        if self.vault.is_none() {
            self.error = Some("Abra um cofre antes de usar o agente.".into());
            return;
        }
        self.set_focus_mode(false);
        self.show_right = true;
        self.right_tab = 3;
        if self.sidebar_widths[1] < 360.0 {
            self.sidebar_widths[1] = 380.0;
            self.restore_sidebars[1] = true;
        }
        self.agent.focus();
        self.editor.focus = false;
        self.page_preview.close();
        self.ctx.request_repaint();
    }
}

/// Grava uma nota NOVA na pasta (nunca sobrescreve: o cofre recusa um nome que já existe e o
/// nome é escolhido entre os livres). `pick(ocupado)` dá o nome do arquivo; devolve o caminho
/// relativo ao cofre.
/// O texto de cada nota aberta (abas e cartões do quadro), com as mudanças que ainda não foram salvas.
fn textos_abertos<'a>(tabs: &'a [Tab], cards: &'a [Tab]) -> Vec<(&'a Path, &'a str)> {
    tabs.iter()
        .chain(cards)
        .map(|tab| (tab.document.path.as_path(), tab.document.text.as_str()))
        .collect()
}

fn write_new_note(
    vault: &mut Vault,
    folder: &Path,
    text: &str,
    pick: impl Fn(&dyn Fn(&str) -> bool) -> String,
) -> Result<PathBuf, String> {
    for _ in 0..50 {
        let name = pick(&|name: &str| {
            std::fs::symlink_metadata(vault.root.join(folder).join(name)).is_ok()
                || vault.note(&folder.join(name)).is_some()
        });
        let path = folder.join(name);
        let mut document = Document::new(path.clone());
        document.text = text.to_owned();
        match vault.save(&mut document) {
            Ok(()) => return Ok(path),
            // Outra janela pode ter criado este nome agora: escolhe de novo.
            Err(_) if std::fs::symlink_metadata(vault.root.join(&path)).is_ok() => continue,
            Err(error) => return Err(error),
        }
    }
    Err("Não foi possível achar um nome de nota livre.".into())
}

/// Fluxos de GUI sem janela (R8a), no módulo-filho para enxergar os campos privados do app.
#[cfg(test)]
mod gui_tests;

/// A menor troca que leva `antes` a `depois`: onde começa (em caracteres), onde termina em `antes`
/// e o texto novo daquele miolo. Mexer só no que mudou preserva o cursor e o resto da nota.
fn menor_troca(antes: &str, depois: &str) -> (usize, usize, String) {
    let a: Vec<char> = antes.chars().collect();
    let d: Vec<char> = depois.chars().collect();
    let comeco = a.iter().zip(&d).take_while(|(x, y)| x == y).count();
    let max_fim = a.len().min(d.len()) - comeco;
    let fim = a
        .iter()
        .rev()
        .zip(d.iter().rev())
        .take_while(|(x, y)| x == y)
        .count()
        .min(max_fim);
    (
        comeco,
        a.len() - fim,
        d[comeco..d.len() - fim].iter().collect(),
    )
}
