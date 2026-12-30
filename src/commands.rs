//! The same available commands and shortcuts feed the palette and settings.
use crate::editor::{BlockKind, EditTool, SlashItem};
use nucleo_matcher::{
    Config, Matcher,
    pattern::{AtomKind, CaseMatching, Normalization, Pattern},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scope {
    Global,
    Tab,
    File,
    Document,
    Editor,
}

impl Scope {
    fn includes(self, required: Self) -> bool {
        self >= required
    }
}

pub const ADD_UNIQUE_LINK: &str = "Unique note creator: Add unique internal link";
pub const DUPLICATE_FILE: &str = "Make a copy of the current file";
pub const NEW_DRAWING: &str = "New drawing";
pub const MOVE_FILE: &str = "Move current file to another folder";
// Histórico H3/H4
pub const UNDO_BRANCHES: &str = "History: Undo branches";
pub const FIND_ERASED: &str = "History: Find what I erased";
pub const PASSAGE_HISTORY: &str = "History: History of this passage";
/// A vista das tarefas com data (item 17). Sem atalho: a paleta basta.
pub const SHOW_TASKS: &str = "Tasks: Show tasks with dates";
/// Exportar a nota da aba ativa (item 20). Sem atalho: a paleta e o menu "⋯" da nota bastam.
pub const EXPORT_HTML: &str = "Export note as HTML";
pub const EXPORT_PDF: &str = "Export note as PDF";

/// Se o comando é um dos de exportar a nota (só aparece e só roda numa nota Markdown).
pub fn is_export_command(name: &str) -> bool {
    matches!(name, EXPORT_HTML | EXPORT_PDF)
}
// Notas periódicas (Periodic Notes do Obsidian). Sem atalho: a paleta basta.
pub const OPEN_WEEKLY_NOTE: &str = "Periodic notes: Open weekly note";
pub const OPEN_MONTHLY_NOTE: &str = "Periodic notes: Open monthly note";
pub const OPEN_QUARTERLY_NOTE: &str = "Periodic notes: Open quarterly note";
pub const OPEN_YEARLY_NOTE: &str = "Periodic notes: Open yearly note";
pub const UNDO_CLOSE_TAB: &str = "Undo close tab";
pub const SPLIT_RIGHT: &str = "Split right";
pub const SPLIT_DOWN: &str = "Split down";
pub const CLOSE_PANE: &str = "Close split pane";
pub const TOGGLE_CANVAS_LIBRARY: &str = "Canvas: Toggle note library";
pub const FOCUS_OTHER_PANE: &str = "Focus the other pane";
pub const TOGGLE_NOTE_BOARD: &str = "Board: Toggle between note and board";
pub const TOGGLE_NOTE_BOARD_SHORTCUT: &str = "Ctrl+Shift+B";
pub const GO_TO_NOTE: &str = "Board: Go to the note";
pub const GO_TO_BOARD: &str = "Board: Go to the board";
pub const GO_TO_LIST: &str = "Board: Go to the list";
pub const EXPORT_BOARD_AS_NOTE: &str = "Board: Export the list as a note (copy)";
// Quadro H2/H3: organizar os cartões, seções e filtro. Só valem numa aba de quadro.
pub const BOARD_ALIGN_LEFT: &str = "Board: Align left";
pub const BOARD_ALIGN_CENTER: &str = "Board: Align horizontal centers";
pub const BOARD_ALIGN_RIGHT: &str = "Board: Align right";
pub const BOARD_ALIGN_TOP: &str = "Board: Align top";
pub const BOARD_ALIGN_MIDDLE: &str = "Board: Align vertical middles";
pub const BOARD_ALIGN_BOTTOM: &str = "Board: Align bottom";
pub const BOARD_DISTRIBUTE_H: &str = "Board: Spread horizontally";
pub const BOARD_DISTRIBUTE_V: &str = "Board: Spread vertically";
pub const BOARD_EQUAL_SPACING: &str = "Board: Equal spacing";
pub const BOARD_ARRANGE_GRID: &str = "Board: Arrange in a grid";
pub const BOARD_MIND_MAP: &str = "Board: Mind map from the selected card";
pub const BOARD_TOGGLE_FILTER: &str = "Board: Show or hide the filter";
pub const BOARD_CLEAR_FILTER: &str = "Board: Clear the filter";
pub const BOARD_PICK_SECTION: &str = "Board: Show only one section of the selected note";
pub const BOARD_WHOLE_NOTE: &str = "Board: Show the whole note in the selected card";
pub const BOARD_TAG_CARD: &str = "Board: Tag the selected card";
/// Os comandos do bloco acima, na ordem em que a paleta os lista.
pub const BOARD_COMMANDS: [&str; 16] = [
    BOARD_ALIGN_LEFT,
    BOARD_ALIGN_CENTER,
    BOARD_ALIGN_RIGHT,
    BOARD_ALIGN_TOP,
    BOARD_ALIGN_MIDDLE,
    BOARD_ALIGN_BOTTOM,
    BOARD_DISTRIBUTE_H,
    BOARD_DISTRIBUTE_V,
    BOARD_EQUAL_SPACING,
    BOARD_ARRANGE_GRID,
    BOARD_MIND_MAP,
    BOARD_TOGGLE_FILTER,
    BOARD_CLEAR_FILTER,
    BOARD_PICK_SECTION,
    BOARD_WHOLE_NOTE,
    BOARD_TAG_CARD,
];

/// Se o comando é um dos de organizar o quadro (só aparece e só roda numa aba de quadro).
pub fn is_board_command(name: &str) -> bool {
    BOARD_COMMANDS.contains(&name)
}

/// Modo foco: só o texto numa coluna, sem painéis, abas nem faixa de ícones. Sem atalho: F11 e as
/// combinações com Ctrl já têm dono, e a paleta basta para um modo que se usa de vez em quando.
pub const TOGGLE_FOCUS_MODE: &str = "Toggle focus mode";
pub const CLOSE_OTHER_TABS: &str = "Close all other tabs";
pub const OPEN_FILE: &str = "Open file…";
pub const OPEN_RECENT_NOTE: &str = "Open recent note";
pub const OPEN_FOLDER: &str = "Open folder…";
pub const OPEN_FILE_SHORTCUT: &str = "Ctrl+Shift+O";
pub const OPEN_FOLDER_SHORTCUT: &str = "Ctrl+Alt+O";
#[cfg(feature = "agente")]
pub const OPEN_AGENT: &str = "Agent: Open agent tab";
pub const OPEN_GRAPH: &str = "Graph view: Open graph view";
pub const OPEN_LOCAL_GRAPH: &str = "Graph view: Open local graph";
pub const INCREASE_FONT_SIZE: &str = "Increase font size";
pub const DECREASE_FONT_SIZE: &str = "Decrease font size";
pub const INSERT_TABLE: &str = "Tables: Insert table";
pub const TABLE_FROM_SELECTION: &str = "Tables: Convert selection to table";
pub const FORMAT_TABLE: &str = "Tables: Align the table at the cursor";
pub const FORMAT_ALL_TABLES: &str = "Tables: Align all tables in the note";
/// U27B G1: o cursor vai para o título anterior ou seguinte. Sem atalho: a paleta basta.
pub const PREVIOUS_HEADING: &str = "Go to previous heading";
pub const NEXT_HEADING: &str = "Go to next heading";

// Edição: o que o menu "/", a barra e o botão direito fazem, também pela paleta (e, por isso, com
// atalho configurável). Nenhum tem atalho de fábrica: Ctrl+U já apaga até o começo da linha no
// campo de texto, e negrito e itálico seguem em Ctrl+B e Ctrl+I.
pub const FORMAT_BOLD: &str = "Format: Bold";
pub const FORMAT_ITALIC: &str = "Format: Italic";
pub const FORMAT_UNDERLINE: &str = "Format: Underline";
pub const FORMAT_STRIKETHROUGH: &str = "Format: Strikethrough";
pub const FORMAT_CODE: &str = "Format: Code";
pub const FORMAT_EQUATION: &str = "Format: Inline equation";
pub const FORMAT_INTERNAL_LINK: &str = "Format: Internal link";
pub const FORMAT_EXTERNAL_LINK: &str = "Format: External link";
pub const FORMAT_CLEAR: &str = "Format: Clear formatting";
pub const TURN_TEXT: &str = "Turn into: Text";
pub const TURN_HEADING_1: &str = "Turn into: Heading 1";
pub const TURN_HEADING_2: &str = "Turn into: Heading 2";
pub const TURN_HEADING_3: &str = "Turn into: Heading 3";
pub const TURN_HEADING_4: &str = "Turn into: Heading 4";
pub const TURN_BULLET: &str = "Turn into: Bulleted list";
pub const TURN_NUMBERED: &str = "Turn into: Numbered list";
pub const TURN_TASK: &str = "Turn into: To-do list";
pub const TURN_QUOTE: &str = "Turn into: Quote";
pub const TURN_CODE: &str = "Turn into: Code block";
pub const INSERT_DIVIDER: &str = "Insert: Divider";
pub const INSERT_CALLOUT: &str = "Insert: Callout";
pub const INSERT_CODE: &str = "Insert: Code block";
pub const INSERT_EQUATION: &str = "Insert: Equation block";
pub const INSERT_MERMAID: &str = "Insert: Mermaid diagram";
pub const INSERT_IMAGE: &str = "Insert: Image";
pub const INSERT_EMBED: &str = "Insert: Embedded note";
pub const INSERT_CONTENTS: &str = "Insert: Table of contents";
pub const INSERT_COLUMNS_2: &str = "Insert: 2 columns";
pub const INSERT_COLUMNS_3: &str = "Insert: 3 columns";
pub const COMMENT: &str = "Comment";
pub const RESOLVE_COMMENT: &str = "Resolve comment";

/// Os comandos de edição e o que cada um faz.
pub const EDIT_COMMANDS: [(&str, EditTool); 31] = [
    (FORMAT_BOLD, EditTool::Wrap("**", "**")),
    (FORMAT_ITALIC, EditTool::Wrap("*", "*")),
    (FORMAT_UNDERLINE, EditTool::Underline),
    (FORMAT_STRIKETHROUGH, EditTool::Wrap("~~", "~~")),
    (FORMAT_CODE, EditTool::Wrap("`", "`")),
    (FORMAT_EQUATION, EditTool::Wrap("$", "$")),
    (FORMAT_INTERNAL_LINK, EditTool::Wrap("[[", "]]")),
    (FORMAT_EXTERNAL_LINK, EditTool::ExternalLink),
    (FORMAT_CLEAR, EditTool::ClearFormatting),
    (TURN_TEXT, EditTool::Turn(BlockKind::Paragraph)),
    (TURN_HEADING_1, EditTool::Turn(BlockKind::Heading(1))),
    (TURN_HEADING_2, EditTool::Turn(BlockKind::Heading(2))),
    (TURN_HEADING_3, EditTool::Turn(BlockKind::Heading(3))),
    (TURN_HEADING_4, EditTool::Turn(BlockKind::Heading(4))),
    (TURN_BULLET, EditTool::Turn(BlockKind::Bullet)),
    (TURN_NUMBERED, EditTool::Turn(BlockKind::Numbered)),
    (TURN_TASK, EditTool::Turn(BlockKind::Task)),
    (TURN_QUOTE, EditTool::Turn(BlockKind::Quote)),
    (TURN_CODE, EditTool::Turn(BlockKind::CodeBlock)),
    (INSERT_DIVIDER, EditTool::Insert(SlashItem::Rule)),
    (INSERT_CALLOUT, EditTool::Insert(SlashItem::Callout)),
    (INSERT_CODE, EditTool::Insert(SlashItem::CodeBlock)),
    (INSERT_EQUATION, EditTool::Insert(SlashItem::Equation)),
    (INSERT_MERMAID, EditTool::Insert(SlashItem::Mermaid)),
    (INSERT_IMAGE, EditTool::Insert(SlashItem::Image)),
    (INSERT_EMBED, EditTool::Insert(SlashItem::NoteEmbed)),
    (INSERT_CONTENTS, EditTool::Insert(SlashItem::Contents)),
    (INSERT_COLUMNS_2, EditTool::Insert(SlashItem::Columns(2))),
    (INSERT_COLUMNS_3, EditTool::Insert(SlashItem::Columns(3))),
    (COMMENT, EditTool::Comment),
    (RESOLVE_COMMENT, EditTool::ResolveComment),
];

/// A ação do comando de edição `name`; `None` se não é um deles.
pub fn edit_tool(name: &str) -> Option<EditTool> {
    EDIT_COMMANDS
        .iter()
        .find(|(command, _)| *command == name)
        .map(|(_, tool)| *tool)
}

pub struct Command {
    pub name: &'static str,
    pub shortcut: &'static str,
    pub scope: Scope,
}

impl AsRef<str> for Command {
    fn as_ref(&self) -> &str {
        self.name
    }
}

pub const ALL: &[Command] = &[
    Command {
        name: OPEN_FILE,
        shortcut: OPEN_FILE_SHORTCUT,
        scope: Scope::Global,
    },
    Command {
        name: OPEN_RECENT_NOTE,
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: OPEN_FOLDER,
        shortcut: OPEN_FOLDER_SHORTCUT,
        scope: Scope::Global,
    },
    #[cfg(feature = "agente")]
    Command {
        name: OPEN_AGENT,
        shortcut: "Ctrl+Shift+A",
        scope: Scope::Global,
    },
    Command {
        name: OPEN_GRAPH,
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: OPEN_LOCAL_GRAPH,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: INCREASE_FONT_SIZE,
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: DECREASE_FONT_SIZE,
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: CLOSE_OTHER_TABS,
        shortcut: "",
        scope: Scope::Tab,
    },
    Command {
        name: UNDO_CLOSE_TAB,
        shortcut: "Ctrl+Shift+T",
        scope: Scope::Global,
    },
    Command {
        name: SPLIT_RIGHT,
        shortcut: "",
        scope: Scope::Tab,
    },
    Command {
        name: SPLIT_DOWN,
        shortcut: "",
        scope: Scope::Tab,
    },
    Command {
        name: CLOSE_PANE,
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: FOCUS_OTHER_PANE,
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: TOGGLE_CANVAS_LIBRARY,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: TOGGLE_NOTE_BOARD,
        shortcut: TOGGLE_NOTE_BOARD_SHORTCUT,
        scope: Scope::Document,
    },
    Command {
        name: GO_TO_NOTE,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: GO_TO_BOARD,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: GO_TO_LIST,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: EXPORT_BOARD_AS_NOTE,
        shortcut: "",
        scope: Scope::Document,
    },
    // Quadro H2/H3
    Command {
        name: BOARD_ALIGN_LEFT,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_ALIGN_CENTER,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_ALIGN_RIGHT,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_ALIGN_TOP,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_ALIGN_MIDDLE,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_ALIGN_BOTTOM,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_DISTRIBUTE_H,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_DISTRIBUTE_V,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_EQUAL_SPACING,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_ARRANGE_GRID,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_MIND_MAP,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_TOGGLE_FILTER,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_CLEAR_FILTER,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_PICK_SECTION,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_WHOLE_NOTE,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: BOARD_TAG_CARD,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: MOVE_FILE,
        shortcut: "",
        scope: Scope::File,
    },
    Command {
        name: DUPLICATE_FILE,
        shortcut: "",
        scope: Scope::File,
    },
    Command {
        name: "Toggle pin",
        shortcut: "",
        scope: Scope::Tab,
    },
    Command {
        name: "New tab",
        shortcut: "Ctrl+T",
        scope: Scope::Global,
    },
    Command {
        name: "Close current tab",
        shortcut: "Ctrl+W",
        scope: Scope::Tab,
    },
    Command {
        name: "Go to next tab",
        shortcut: "Ctrl+Tab",
        scope: Scope::Tab,
    },
    Command {
        name: "Go to previous tab",
        shortcut: "Ctrl+Shift+Tab",
        scope: Scope::Tab,
    },
    Command {
        name: ADD_UNIQUE_LINK,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: INSERT_TABLE,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: TABLE_FROM_SELECTION,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: FORMAT_TABLE,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: FORMAT_ALL_TABLES,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: FORMAT_BOLD,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: FORMAT_ITALIC,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: FORMAT_UNDERLINE,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: FORMAT_STRIKETHROUGH,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: FORMAT_CODE,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: FORMAT_EQUATION,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: FORMAT_INTERNAL_LINK,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: FORMAT_EXTERNAL_LINK,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: FORMAT_CLEAR,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: TURN_TEXT,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: TURN_HEADING_1,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: TURN_HEADING_2,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: TURN_HEADING_3,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: TURN_HEADING_4,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: TURN_BULLET,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: TURN_NUMBERED,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: TURN_TASK,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: TURN_QUOTE,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: TURN_CODE,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: INSERT_COLUMNS_2,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: INSERT_COLUMNS_3,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: COMMENT,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: RESOLVE_COMMENT,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: INSERT_DIVIDER,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: INSERT_CALLOUT,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: INSERT_CODE,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: INSERT_EQUATION,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: INSERT_MERMAID,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: INSERT_IMAGE,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: INSERT_EMBED,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: INSERT_CONTENTS,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: PREVIOUS_HEADING,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: NEXT_HEADING,
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: "Unique note creator: Create new unique note",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Random note: Open random note",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: SHOW_TASKS,
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: EXPORT_HTML,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: EXPORT_PDF,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: "File recovery: Open local history",
        shortcut: "",
        scope: Scope::Global,
    },
    // Histórico H3/H4
    Command {
        name: UNDO_BRANCHES,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: FIND_ERASED,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: PASSAGE_HISTORY,
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: "Workspaces: Manage workspace layouts",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Workspaces: Load workspace layout",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Workspaces: Save layout",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Workspaces: Save and load another layout",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "New note",
        shortcut: "Ctrl+N",
        scope: Scope::Global,
    },
    Command {
        name: "New canvas",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: NEW_DRAWING,
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "New folder",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Daily notes: Open today's daily note",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: OPEN_WEEKLY_NOTE,
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: OPEN_MONTHLY_NOTE,
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: OPEN_QUARTERLY_NOTE,
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: OPEN_YEARLY_NOTE,
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Templates: Insert template",
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: "Templates: Insert current date",
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: "Templates: Insert current time",
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: "Open a file",
        shortcut: "Ctrl+O",
        scope: Scope::Global,
    },
    Command {
        name: "Open vault",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Open another vault",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Create new vault",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Save note",
        shortcut: "Ctrl+S",
        scope: Scope::Document,
    },
    Command {
        name: "Save a copy",
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: "Reading view",
        shortcut: "Ctrl+E",
        scope: Scope::Document,
    },
    Command {
        name: "Live preview",
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: "Source editing",
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: "Split source and preview",
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: "Add property",
        shortcut: "Ctrl+;",
        scope: Scope::Document,
    },
    Command {
        name: crate::highlight::NativeColor::Blue.command(),
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: crate::highlight::NativeColor::Green.command(),
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: crate::highlight::NativeColor::Orange.command(),
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: crate::highlight::NativeColor::Purple.command(),
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: crate::highlight::NativeColor::Red.command(),
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: crate::highlight::NativeColor::Yellow.command(),
        shortcut: "",
        scope: Scope::Editor,
    },
    Command {
        name: "Highlight selection",
        shortcut: "Ctrl+Shift+H",
        scope: Scope::Document,
    },
    Command {
        name: crate::highlight::Color::Cyan.command(),
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: crate::highlight::Color::Green.command(),
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: crate::highlight::Color::Orange.command(),
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: crate::highlight::Color::Red.command(),
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: crate::highlight::Color::Yellow.command(),
        shortcut: "",
        scope: Scope::Document,
    },
    Command {
        name: "Rename or move file",
        shortcut: "F2",
        scope: Scope::Global,
    },
    Command {
        name: "Move file to system Trash",
        shortcut: "Delete",
        scope: Scope::Global,
    },
    Command {
        name: "Bookmark current file",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Show bookmarks",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Toggle left sidebar",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Toggle right sidebar",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: TOGGLE_FOCUS_MODE,
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Switch appearance",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Refresh vault",
        shortcut: "",
        scope: Scope::Global,
    },
    Command {
        name: "Open settings",
        shortcut: "Ctrl+,",
        scope: Scope::Global,
    },
];

/// The name shown to the user. The English `name` stays the command's identity (dispatch, the
/// screen test's probe ids); the palette shows this and matches a query against either.
pub fn label(name: &str) -> &str {
    match name {
        ADD_UNIQUE_LINK => "Criador de nota única: Adicionar link interno único",
        DUPLICATE_FILE => "Fazer uma cópia do arquivo atual",
        MOVE_FILE => "Mover o arquivo atual para outra pasta",
        SHOW_TASKS => "Tarefas: Mostrar tarefas com data",
        EXPORT_HTML => "Exportar nota como HTML",
        EXPORT_PDF => "Exportar nota como PDF",
        UNDO_CLOSE_TAB => "Reabrir aba fechada",
        SPLIT_RIGHT => "Dividir à direita",
        SPLIT_DOWN => "Dividir abaixo",
        CLOSE_PANE => "Fechar o painel dividido",
        FOCUS_OTHER_PANE => "Ir para o outro painel",
        TOGGLE_CANVAS_LIBRARY => "Quadro: Mostrar ou esconder a biblioteca de notas",
        TOGGLE_NOTE_BOARD => "Quadro: Alternar entre nota, quadro e lista",
        GO_TO_NOTE => "Ir para a nota",
        GO_TO_BOARD => "Ir para o quadro",
        GO_TO_LIST => "Ir para a lista",
        EXPORT_BOARD_AS_NOTE => "Quadro: Exportar a lista como nota (cópia)",
        // Quadro H2/H3
        BOARD_ALIGN_LEFT => "Quadro: Alinhar à esquerda",
        BOARD_ALIGN_CENTER => "Quadro: Alinhar pelo centro (na horizontal)",
        BOARD_ALIGN_RIGHT => "Quadro: Alinhar à direita",
        BOARD_ALIGN_TOP => "Quadro: Alinhar pelo topo",
        BOARD_ALIGN_MIDDLE => "Quadro: Alinhar pelo meio (na vertical)",
        BOARD_ALIGN_BOTTOM => "Quadro: Alinhar pela base",
        BOARD_DISTRIBUTE_H => "Quadro: Distribuir na horizontal",
        BOARD_DISTRIBUTE_V => "Quadro: Distribuir na vertical",
        BOARD_EQUAL_SPACING => "Quadro: Espaçamento igual",
        BOARD_ARRANGE_GRID => "Quadro: Arrumar em grade",
        BOARD_MIND_MAP => "Quadro: Mapa mental a partir do cartão selecionado",
        BOARD_TOGGLE_FILTER => "Quadro: Mostrar ou esconder o filtro",
        BOARD_CLEAR_FILTER => "Quadro: Limpar o filtro",
        BOARD_PICK_SECTION => "Quadro: Mostrar só uma seção da nota selecionada",
        BOARD_WHOLE_NOTE => "Quadro: Mostrar a nota inteira no cartão selecionado",
        BOARD_TAG_CARD => "Quadro: Etiquetar o cartão selecionado",
        CLOSE_OTHER_TABS => "Fechar todas as outras abas",
        OPEN_FILE => "Abrir arquivo…",
        OPEN_RECENT_NOTE => "Abrir nota recente",
        OPEN_FOLDER => "Abrir pasta…",
        OPEN_GRAPH => "Visão de grafo: Abrir grafo geral",
        OPEN_LOCAL_GRAPH => "Visão de grafo: Abrir grafo local",
        INCREASE_FONT_SIZE => "Aumentar tamanho da fonte",
        DECREASE_FONT_SIZE => "Diminuir tamanho da fonte",
        INSERT_TABLE => "Tabelas: Inserir tabela",
        TABLE_FROM_SELECTION => "Tabelas: Converter a seleção em tabela",
        FORMAT_TABLE => "Tabelas: Alinhar a tabela sob o cursor",
        FORMAT_ALL_TABLES => "Tabelas: Alinhar todas as tabelas da nota",
        "Agent: Open agent tab" => "Agente: Abrir aba do agente",
        "Toggle pin" => "Fixar ou desafixar aba",
        "New tab" => "Nova aba",
        "Close current tab" => "Fechar aba atual",
        "Go to next tab" => "Ir para a próxima aba",
        "Go to previous tab" => "Ir para a aba anterior",
        "Unique note creator: Create new unique note" => "Criador de nota única: Criar nota única",
        "Random note: Open random note" => "Nota aleatória: Abrir nota aleatória",
        "File recovery: Open local history" => "Histórico: Versões da nota (restaurar)",
        // Histórico H3/H4
        UNDO_BRANCHES => "Histórico: Galhos do desfazer",
        FIND_ERASED => "Histórico: Achar o que apaguei",
        PASSAGE_HISTORY => "Histórico: Versões deste trecho",
        "Workspaces: Manage workspace layouts" => {
            "Espaços de trabalho: Gerenciar layouts de espaço de trabalho"
        }
        "Workspaces: Load workspace layout" => {
            "Espaços de trabalho: Carregar layout de espaço de trabalho"
        }
        "Workspaces: Save layout" => "Espaços de trabalho: Salvar layout",
        "Workspaces: Save and load another layout" => {
            "Espaços de trabalho: Salvar e carregar outro layout"
        }
        "New note" => "Nova nota",
        "New canvas" => "Novo quadro",
        NEW_DRAWING => "Novo desenho",
        "New folder" => "Nova pasta",
        "Daily notes: Open today's daily note" => "Notas diárias: Abrir a nota diária de hoje",
        OPEN_WEEKLY_NOTE => "Notas periódicas: Abrir nota semanal",
        OPEN_MONTHLY_NOTE => "Notas periódicas: Abrir nota mensal",
        OPEN_QUARTERLY_NOTE => "Notas periódicas: Abrir nota trimestral",
        OPEN_YEARLY_NOTE => "Notas periódicas: Abrir nota anual",
        "Templates: Insert template" => "Modelos: Inserir modelo",
        "Templates: Insert current date" => "Modelos: Inserir data atual",
        "Templates: Insert current time" => "Modelos: Inserir hora atual",
        "Open a file" => "Abrir um arquivo",
        "Open vault" => "Abrir cofre",
        "Open another vault" => "Abrir outro cofre",
        "Create new vault" => "Criar novo cofre",
        "Save note" => "Salvar nota",
        "Save a copy" => "Salvar uma cópia",
        "Reading view" => "Modo de leitura",
        "Live preview" => "Pré-visualização ao vivo",
        "Source editing" => "Edição do código-fonte",
        "Split source and preview" => "Dividir código-fonte e pré-visualização",
        "Add property" => "Adicionar propriedade",
        "Highlight Cyan" => "Destacar em ciano",
        "Highlight Green" => "Destacar em verde",
        "Highlight Orange" => "Destacar em laranja",
        "Highlight Red" => "Destacar em vermelho",
        "Highlight Yellow" => "Destacar em amarelo",
        "Toggle blue highlight" => "Alternar destaque azul",
        "Toggle green highlight" => "Alternar destaque verde",
        "Toggle orange highlight" => "Alternar destaque laranja",
        "Toggle purple highlight" => "Alternar destaque roxo",
        "Toggle red highlight" => "Alternar destaque vermelho",
        "Toggle yellow highlight" => "Alternar destaque amarelo",
        "Highlight selection" => "Destacar seleção",
        "Rename or move file" => "Renomear ou mover arquivo",
        "Move file to system Trash" => "Mover arquivo para a Lixeira",
        "Bookmark current file" => "Favoritar o arquivo atual",
        "Show bookmarks" => "Mostrar favoritos",
        "Toggle left sidebar" => "Alternar painel lateral esquerdo",
        "Toggle right sidebar" => "Alternar painel lateral direito",
        TOGGLE_FOCUS_MODE => "Alternar modo foco",
        "Switch appearance" => "Alternar tema claro/escuro",
        "Refresh vault" => "Atualizar cofre",
        "Open settings" => "Abrir configurações",
        FORMAT_BOLD => "Formatar: Negrito",
        FORMAT_ITALIC => "Formatar: Itálico",
        FORMAT_UNDERLINE => "Formatar: Sublinhado",
        FORMAT_STRIKETHROUGH => "Formatar: Tachado",
        FORMAT_CODE => "Formatar: Código",
        FORMAT_EQUATION => "Formatar: Equação na linha",
        FORMAT_INTERNAL_LINK => "Formatar: Link interno",
        FORMAT_EXTERNAL_LINK => "Formatar: Link externo",
        FORMAT_CLEAR => "Formatar: Limpar formatação",
        TURN_TEXT => "Transformar em: Texto",
        TURN_HEADING_1 => "Transformar em: Título 1",
        TURN_HEADING_2 => "Transformar em: Título 2",
        TURN_HEADING_3 => "Transformar em: Título 3",
        TURN_HEADING_4 => "Transformar em: Título 4",
        TURN_BULLET => "Transformar em: Lista com marcadores",
        TURN_NUMBERED => "Transformar em: Lista numerada",
        TURN_TASK => "Transformar em: Lista de tarefas",
        TURN_QUOTE => "Transformar em: Citação",
        TURN_CODE => "Transformar em: Bloco de código",
        INSERT_DIVIDER => "Inserir: Linha divisória",
        INSERT_CALLOUT => "Inserir: Callout",
        INSERT_CODE => "Inserir: Bloco de código",
        INSERT_EQUATION => "Inserir: Equação em bloco",
        INSERT_MERMAID => "Inserir: Diagrama Mermaid",
        INSERT_IMAGE => "Inserir: Imagem",
        INSERT_EMBED => "Inserir: Nota incorporada",
        INSERT_CONTENTS => "Inserir: Sumário",
        INSERT_COLUMNS_2 => "Inserir: 2 colunas",
        INSERT_COLUMNS_3 => "Inserir: 3 colunas",
        COMMENT => "Comentar",
        RESOLVE_COMMENT => "Resolver comentário",
        PREVIOUS_HEADING | NEXT_HEADING => crate::i18n::t(name),
        other => other,
    }
}

const TRASH_FILE: &str = "Move file to system Trash";

pub fn ranked(query: &str, scope: Scope) -> Vec<&'static Command> {
    let query = query.trim();
    let pattern = Pattern::new(
        query,
        CaseMatching::Ignore,
        Normalization::Smart,
        AtomKind::Fuzzy,
    );
    let mut matcher = Matcher::new(Config::DEFAULT);
    let available = || ALL.iter().filter(|command| scope.includes(command.scope));
    // A query matches the identifying (English) name, fuzzily, or the name shown (Portuguese),
    // by whole pieces: a fuzzy match on the longer Portuguese text would find too much.
    let shown_pattern = Pattern::new(
        query,
        CaseMatching::Ignore,
        Normalization::Smart,
        AtomKind::Substring,
    );
    // Um comando que apaga não entra por letras soltas: "tema" casava com "Move file to
    // sysTEM trAsh" e punha a lixeira ao lado do tema. Ele ainda entra pelos pedaços inteiros.
    //
    // O terceiro valor diz se o comando casou só por letras soltas do nome em inglês: esses vêm
    // depois dos que casam com o nome mostrado ("tema" trazia "Modelos: Inserir data atual" por
    // "TEMplAtes"). Um pedaço inteiro do nome em inglês ("graph") conta como casamento direto.
    let lower = query.to_lowercase();
    let mut scored: Vec<(&'static Command, u32, bool)> = pattern
        .match_list(available(), &mut matcher)
        .into_iter()
        .filter(|(command, _)| {
            command.name != TRASH_FILE || command.name.to_lowercase().contains(&lower)
        })
        .map(|(command, score)| {
            let loose = !command.name.to_lowercase().contains(&lower);
            (command, score, loose)
        })
        .collect();
    for (shown, score) in shown_pattern.match_list(available().map(Shown), &mut matcher) {
        match scored
            .iter_mut()
            .find(|(known, _, _)| std::ptr::eq(*known, shown.0))
        {
            Some(entry) => {
                entry.1 = entry.1.max(score);
                entry.2 = false;
            }
            None => scored.push((shown.0, score, false)),
        }
    }
    // O casamento por pedaços do nucleo falha quando o nome mostrado tem letra acentuada e a
    // busca não (digitar "direita" não achava "Dividir à direita"). Este complemento compara sem
    // acento nem maiúscula e só acrescenta o que o nucleo não achou.
    let words: Vec<String> = query.split_whitespace().map(fold).collect();
    if !words.is_empty() {
        for command in available() {
            let shown = fold(label(command.name));
            if !words.iter().all(|word| shown.contains(word.as_str())) {
                continue;
            }
            match scored
                .iter_mut()
                .find(|(known, _, _)| std::ptr::eq(*known, command))
            {
                Some(entry) => entry.2 = false,
                None => scored.push((command, 1, false)),
            }
        }
    }
    scored.sort_by_key(|entry| (entry.2, std::cmp::Reverse(entry.1)));
    let mut matches: Vec<_> = scored.into_iter().map(|(command, _, _)| command).collect();
    if let Some(index) = matches.iter().position(|command| {
        command.name.eq_ignore_ascii_case(query) || label(command.name).eq_ignore_ascii_case(query)
    }) {
        let exact = matches.remove(index);
        matches.insert(0, exact);
    }
    matches
}

/// Minúsculas e sem acento (só o que o português usa), para comparar o que se digita com o nome
/// mostrado.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|character| match character {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

struct Shown(&'static Command);

impl AsRef<str> for Shown {
    fn as_ref(&self) -> &str {
        label(self.0.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_portable_and_native_highlight_names_win_over_similar_commands() {
        for command in crate::highlight::Color::ALL
            .into_iter()
            .map(|color| color.command())
            .chain(
                crate::highlight::NativeColor::ALL
                    .into_iter()
                    .map(|color| color.command()),
            )
        {
            assert_eq!(ranked(command, Scope::Editor)[0].name, command);
            assert_eq!(
                ranked(&command.to_lowercase(), Scope::Editor)[0].name,
                command
            );
        }
        assert!(ranked("not an available command 987654", Scope::Editor).is_empty());
    }
    #[test]
    fn a_busca_acha_o_nome_mostrado_com_ou_sem_acento() {
        for query in [
            "Dividir à direita",
            "dividir a direita",
            "direita",
            "à direita",
        ] {
            assert_eq!(ranked(query, Scope::Editor)[0].name, SPLIT_RIGHT, "{query}");
        }
        assert_eq!(ranked("Dividir abaixo", Scope::Tab)[0].name, SPLIT_DOWN);
        assert!(ranked("Dividir à direita", Scope::Global).is_empty());
        assert_eq!(
            ranked("outro painel", Scope::Global)[0].name,
            FOCUS_OTHER_PANE
        );
    }

    #[test]
    fn native_color_toggles_require_an_actual_document_editor() {
        for color in crate::highlight::NativeColor::ALL {
            assert_eq!(
                ranked(color.command(), Scope::Editor)[0].name,
                color.command()
            );
            for unavailable in [Scope::Document, Scope::File, Scope::Tab, Scope::Global] {
                assert!(
                    ranked(color.command(), unavailable)
                        .iter()
                        .all(|command| command.name != color.command())
                );
            }
        }
    }

    #[test]
    fn os_comandos_das_notas_periodicas_valem_sem_aba_e_tem_nome_em_portugues() {
        for (name, shown) in [
            (OPEN_WEEKLY_NOTE, "Abrir nota semanal"),
            (OPEN_MONTHLY_NOTE, "Abrir nota mensal"),
            (OPEN_QUARTERLY_NOTE, "Abrir nota trimestral"),
            (OPEN_YEARLY_NOTE, "Abrir nota anual"),
        ] {
            assert_eq!(ranked(name, Scope::Global)[0].name, name);
            assert_eq!(ranked(shown, Scope::Global)[0].name, name, "{shown}");
            assert_eq!(label(name), format!("Notas periódicas: {shown}"));
        }
    }

    #[test]
    fn unique_link_requires_an_editor_but_note_navigation_remains_global() {
        assert_eq!(
            ranked(ADD_UNIQUE_LINK, Scope::Editor)[0].name,
            ADD_UNIQUE_LINK
        );
        assert!(ranked(ADD_UNIQUE_LINK, Scope::Document).is_empty());
        assert!(ranked(ADD_UNIQUE_LINK, Scope::Tab).is_empty());
        assert!(ranked(ADD_UNIQUE_LINK, Scope::File).is_empty());
        assert!(ranked(ADD_UNIQUE_LINK, Scope::Global).is_empty());
        for name in [
            "Random note: Open random note",
            "Unique note creator: Create new unique note",
            OPEN_GRAPH,
        ] {
            assert_eq!(ranked(name, Scope::Global)[0].name, name);
        }
    }

    #[test]
    fn tab_actions_need_a_tab_but_creation_remains_available_without_one() {
        for name in [
            "Toggle pin",
            CLOSE_OTHER_TABS,
            "Close current tab",
            "Go to next tab",
            "Go to previous tab",
        ] {
            assert_eq!(ranked(name, Scope::Tab)[0].name, name);
            assert!(ranked(name, Scope::Global).is_empty());
        }
        assert_eq!(ranked("New tab", Scope::Global)[0].name, "New tab");
        assert_eq!(ranked(DUPLICATE_FILE, Scope::File)[0].name, DUPLICATE_FILE);
        assert!(ranked(DUPLICATE_FILE, Scope::Tab).is_empty());
        assert_eq!(ranked(MOVE_FILE, Scope::File)[0].name, MOVE_FILE);
        assert!(ranked(MOVE_FILE, Scope::Tab).is_empty());
        assert_eq!(
            ranked(OPEN_LOCAL_GRAPH, Scope::Document)[0].name,
            OPEN_LOCAL_GRAPH
        );
        for unavailable in [Scope::Global, Scope::Tab, Scope::File] {
            assert!(
                ranked(OPEN_LOCAL_GRAPH, unavailable)
                    .iter()
                    .all(|command| command.name != OPEN_LOCAL_GRAPH)
            );
        }
    }

    #[test]
    fn os_atalhos_do_quadro_sao_unicos_e_os_comandos_aparecem_na_busca() {
        let mut seen = std::collections::HashSet::new();
        for command in ALL.iter().filter(|command| !command.shortcut.is_empty()) {
            assert!(
                seen.insert(command.shortcut),
                "atalho repetido: {}",
                command.shortcut
            );
        }
        assert_eq!(TOGGLE_NOTE_BOARD_SHORTCUT, "Ctrl+Shift+B");
        assert_eq!(
            ranked("alternar nota quadro", Scope::Document)[0].name,
            TOGGLE_NOTE_BOARD
        );
        // Um atalho só (Ctrl+Shift+B cicla); ir direto a um modo é pela paleta, sem atalho.
        assert!(ALL.iter().all(|command| command.shortcut != "Ctrl+Alt+B"));
        for (query, wanted) in [
            ("ir para a nota", GO_TO_NOTE),
            ("ir para o quadro", GO_TO_BOARD),
            ("ir para a lista", GO_TO_LIST),
        ] {
            assert_eq!(ranked(query, Scope::Document)[0].name, wanted, "{query}");
            assert_eq!(label(wanted).to_lowercase(), query);
        }
        assert!(ranked(EXPORT_BOARD_AS_NOTE, Scope::Global).is_empty());
    }

    #[test]
    fn os_comandos_de_organizar_o_quadro_estao_na_paleta_com_nome_em_portugues() {
        assert_eq!(BOARD_COMMANDS.len(), 16);
        for name in BOARD_COMMANDS {
            assert!(is_board_command(name));
            assert!(ALL.iter().any(|command| command.name == name), "{name}");
            let shown = label(name);
            assert!(shown.starts_with("Quadro: "), "{name} -> {shown}");
            // A paleta acha pelo nome mostrado e só onde há um documento.
            assert_eq!(ranked(shown, Scope::Document)[0].name, name, "{shown}");
            assert!(ranked(shown, Scope::Global).is_empty(), "{shown}");
        }
        assert!(!is_board_command(EXPORT_BOARD_AS_NOTE));
        assert_eq!(
            ranked("alinhar esquerda", Scope::Document)[0].name,
            BOARD_ALIGN_LEFT
        );
        assert_eq!(ranked("grade", Scope::Document)[0].name, BOARD_ARRANGE_GRID);
    }

    #[test]
    fn letras_soltas_do_nome_em_ingles_vem_depois_do_nome_mostrado() {
        let lista = ranked("tema", Scope::File);
        let modelo = lista
            .iter()
            .position(|command| label(command.name).starts_with("Modelos:"));
        let tema = lista
            .iter()
            .position(|command| label(command.name).contains("tema"))
            .expect("algum comando com \"tema\" no nome");
        if let Some(modelo) = modelo {
            assert!(
                tema < modelo,
                "{:?}",
                lista.iter().map(|c| label(c.name)).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn historico_traz_primeiro_as_versoes_da_nota() {
        let first = ranked("histórico", Scope::File)[0].name;
        assert_eq!(first, "File recovery: Open local history");
        assert_eq!(label(first), "Histórico: Versões da nota (restaurar)");
        assert_eq!(ranked("restaurar", Scope::File)[0].name, first);
    }

    #[test]
    fn a_lixeira_nao_aparece_por_letras_soltas() {
        let names = |query| -> Vec<&str> {
            ranked(query, Scope::File)
                .iter()
                .map(|command| command.name)
                .collect()
        };
        assert!(names("tema").contains(&"Switch appearance"));
        assert!(!names("tema").contains(&TRASH_FILE), "{:?}", names("tema"));
        assert!(names("lixeira").contains(&TRASH_FILE));
        assert!(names("trash").contains(&TRASH_FILE));
    }

    #[test]
    fn os_comandos_de_edicao_estao_na_paleta_com_nome_em_portugues_e_sem_atalho() {
        for (name, tool) in EDIT_COMMANDS {
            let command = ALL.iter().find(|command| command.name == name).expect(name);
            assert_eq!(command.scope, Scope::Editor, "{name}");
            assert_eq!(command.shortcut, "", "{name}");
            assert_eq!(edit_tool(name), Some(tool), "{name}");
            let shown = label(name);
            assert_ne!(shown, name, "falta o nome em português");
            assert_eq!(ranked(shown, Scope::Editor)[0].name, name, "{shown}");
            assert_eq!(ranked(name, Scope::Editor)[0].name, name);
            assert!(ranked(shown, Scope::Document).is_empty(), "{shown}");
        }
        assert_eq!(edit_tool("Save note"), None);
        assert_eq!(
            ranked("sublinhado", Scope::Editor)[0].name,
            FORMAT_UNDERLINE
        );
    }

    #[test]
    fn fuzzy_commands_find_abbreviations_and_exclude_image_edits() {
        assert_eq!(ranked("srcedt", Scope::Document)[0].name, "Source editing");
        assert_eq!(
            ranked("Highlight selection", Scope::Document)[0].name,
            "Highlight selection"
        );
        assert!(ranked("Highlight", Scope::File).is_empty());
        assert_eq!(
            ranked("", Scope::File)
                .iter()
                .filter(|command| command.name == "Open settings")
                .count(),
            1
        );
    }
}
