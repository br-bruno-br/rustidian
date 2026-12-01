//! Atalhos configuráveis (item 21), em lógica pura: o tipo `Chord`, o texto ("Ctrl+Shift+K"), a
//! lista de atalhos FIXOS do editor, os conflitos e o mapa comando -> atalho.
//!
//! Decisões:
//! - O atalho personalizado SUBSTITUI o padrão daquele comando (como no Obsidian). O padrão que
//!   ficou livre pode ser dado a outro comando; "Restaurar" volta ao padrão do comando.
//! - O que a pessoa personaliza vive num mapa `nome do comando -> "Ctrl+Alt+K"` (`Overrides`),
//!   guardado nas preferências do app. `""` quer dizer "sem atalho" (o padrão foi retirado).
//! - Os atalhos fixos do editor (`FIXED`) e as teclas de edição e de movimento do texto não se
//!   trocam e não se tomam: aparecem como ocupados, e os comandos que já nascem com um desses
//!   (salvar, destacar, alternar quadro, Delete) ficam com o atalho fixo.
//! - Um atalho personalizado precisa de Ctrl ou Alt, ou ser uma tecla de função: letras soltas
//!   são texto.
use crate::commands::{self, Command};
use eframe::egui::{self, Key};
use std::{collections::BTreeMap, fmt};

/// O que a pessoa mudou: nome do comando (o inglês, que é a identidade) -> atalho em texto, ou
/// `""` para "sem atalho".
pub type Overrides = BTreeMap<String, String>;

/// Uma combinação de teclas: modificadores mais uma tecla. Ctrl vale também o Cmd do macOS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: Key,
}

/// Por que um atalho não foi aceito.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Falta Ctrl ou Alt (ou uma tecla de função), ou a tecla não serve de atalho.
    Invalid,
    /// É um atalho fixo do editor; o valor diz o que ele faz (texto em inglês, para o `t()`).
    Reserved(&'static str),
    /// Já é de outro comando (o nome em inglês dele).
    Taken(&'static str),
    /// O atalho deste comando é fixo e não muda.
    Fixed,
    /// Não existe um comando com esse nome.
    Unknown,
    /// A combinação escreveu um caractere neste teclado: é o AltGr (que chega como Ctrl+Alt).
    TypesText,
}

/// Como um comando está agora.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// O padrão do comando (que pode ser nenhum atalho).
    Default,
    /// Um atalho escolhido pela pessoa.
    Custom(Chord),
    /// A pessoa tirou o atalho: o comando fica sem nenhum.
    Removed,
}

/// Um atalho fixo do editor e o que ele faz (o texto em inglês passa pelo `i18n::t`).
pub struct Fixed {
    pub shortcut: &'static str,
    pub action: &'static str,
}

const fn fixed(shortcut: &'static str, action: &'static str) -> Fixed {
    Fixed { shortcut, action }
}

/// Os atalhos fixos do editor: ocupados, não se trocam nem se tomam. Os de mouse aparecem aqui
/// para a pessoa ver, mas só os de teclado entram na conferência de conflitos.
pub const FIXED: &[Fixed] = &[
    fixed("Ctrl+clique", "Open a link in a new tab"),
    fixed("Ctrl+Alt+clique", "Open a link in the other pane"),
    fixed("Alt+Enter", "Follow a link in the same tab"),
    fixed("Ctrl+Enter", "Open a link in a new tab"),
    fixed("Ctrl+Alt+Enter", "Open a link in the other pane"),
    fixed("Alt+clique", "Add a cursor"),
    fixed("Ctrl+D", "Select the next occurrence"),
    fixed("Ctrl+Alt+Up", "Add a cursor on the line above or below"),
    fixed("Ctrl+Alt+Down", "Add a cursor on the line above or below"),
    fixed("Esc", "Back to one cursor, or close"),
    fixed("Ctrl+Shift+B", "Cycle note, board and list"),
    fixed("Ctrl+Alt+B", "Reserved for the board"),
    fixed("Ctrl+Z", "Undo and redo"),
    fixed("Ctrl+Y", "Undo and redo"),
    fixed("Ctrl+Shift+Z", "Undo and redo"),
    fixed("Ctrl+C", "Copy, cut and paste"),
    fixed("Ctrl+X", "Copy, cut and paste"),
    fixed("Ctrl+V", "Copy, cut and paste"),
    fixed("Ctrl+A", "Select all"),
    fixed("Ctrl+S", "Save the note"),
    fixed("Ctrl+B", "Bold and italic"),
    fixed("Ctrl+I", "Bold and italic"),
    fixed("Ctrl+Shift+H", "Highlight the selection"),
    fixed("Ctrl+L", "Turn the lines into a checklist"),
    fixed("Ctrl+P", "Open the command palette"),
    fixed("Ctrl+F", "Search in the note"),
    fixed("Ctrl+Shift+F", "Search in all notes"),
    fixed("Alt+Left", "Go back and forward"),
    fixed("Alt+Right", "Go back and forward"),
    fixed("Alt+Up", "Move the lines up or down"),
    fixed("Alt+Down", "Move the lines up or down"),
    fixed("Shift+Alt+Up", "Duplicate the lines up or down"),
    fixed("Shift+Alt+Down", "Duplicate the lines up or down"),
];

/// As teclas de edição e de movimento do texto: com qualquer modificador, são do editor.
const TEXT_KEYS: [Key; 13] = [
    Key::ArrowUp,
    Key::ArrowDown,
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::Home,
    Key::End,
    Key::PageUp,
    Key::PageDown,
    Key::Backspace,
    Key::Delete,
    Key::Insert,
    Key::Enter,
    Key::Escape,
];
const TEXT_ACTION: &str = "Moving and editing text (arrows, Home, End, Backspace, Delete, Enter)";

const FUNCTION_KEYS: [Key; 24] = [
    Key::F1,
    Key::F2,
    Key::F3,
    Key::F4,
    Key::F5,
    Key::F6,
    Key::F7,
    Key::F8,
    Key::F9,
    Key::F10,
    Key::F11,
    Key::F12,
    Key::F13,
    Key::F14,
    Key::F15,
    Key::F16,
    Key::F17,
    Key::F18,
    Key::F19,
    Key::F20,
    Key::F21,
    Key::F22,
    Key::F23,
    Key::F24,
];

/// A tecla como se escreve num atalho: a pontuação pelo próprio sinal, o resto pelo nome.
fn key_text(key: Key) -> &'static str {
    match key {
        Key::Comma => ",",
        Key::Semicolon => ";",
        Key::Colon => ":",
        Key::Period => ".",
        Key::Slash => "/",
        Key::Backslash => "\\",
        Key::Minus => "-",
        Key::Equals => "=",
        Key::Quote => "'",
        Key::Backtick => "`",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::OpenCurlyBracket => "{",
        Key::CloseCurlyBracket => "}",
        Key::Pipe => "|",
        Key::Questionmark => "?",
        Key::Exclamationmark => "!",
        // O "+" separa as partes; a tecla se escreve por extenso.
        Key::Plus => "Plus",
        other => other.name(),
    }
}

/// As teclas que servem de atalho personalizado: letras, números, pontuação, F1 a F24 e Tab.
fn usable_key(key: Key) -> bool {
    let name = key.name();
    let letter_or_digit = name.len() == 1 && name.chars().all(|c| c.is_ascii_alphanumeric());
    letter_or_digit
        || FUNCTION_KEYS.contains(&key)
        || key == Key::Tab
        || matches!(
            key,
            Key::Comma
                | Key::Semicolon
                | Key::Colon
                | Key::Period
                | Key::Slash
                | Key::Backslash
                | Key::Minus
                | Key::Equals
                | Key::Quote
                | Key::Backtick
                | Key::OpenBracket
                | Key::CloseBracket
                | Key::OpenCurlyBracket
                | Key::CloseCurlyBracket
                | Key::Pipe
                | Key::Questionmark
                | Key::Exclamationmark
                | Key::Plus
        )
}

impl Chord {
    pub fn new(ctrl: bool, alt: bool, shift: bool, key: Key) -> Self {
        Self {
            ctrl,
            alt,
            shift,
            key,
        }
    }

    /// "Ctrl+Shift+K", em qualquer ordem e caixa; `None` se não for um atalho.
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let (last, modifiers) = parts.split_last()?;
        let (mut ctrl, mut alt, mut shift) = (false, false, false);
        for part in modifiers {
            match part.to_lowercase().as_str() {
                "ctrl" | "control" | "cmd" | "command" => ctrl = true,
                "alt" | "option" | "opt" => alt = true,
                "shift" => shift = true,
                _ => return None,
            }
        }
        if last.is_empty() {
            return None;
        }
        Key::from_name(last).map(|key| Self::new(ctrl, alt, shift, key))
    }

    /// Serve de atalho personalizado: tecla aceita e, com ela, Ctrl ou Alt (ou tecla de função).
    pub fn bindable(&self) -> bool {
        usable_key(self.key) && (self.ctrl || self.alt || FUNCTION_KEYS.contains(&self.key))
    }

    /// Ctrl+Alt: o AltGr de um teclado como o ABNT2 chega assim. Se o aperto escreveu um caractere
    /// (`typed_text`), é a pessoa digitando, não um atalho.
    pub fn may_be_altgr(&self) -> bool {
        self.ctrl && self.alt
    }

    /// O evento de tecla é este atalho, com os modificadores exatos (sem Shift ou Alt a mais).
    pub fn is(&self, key: Key, modifiers: &egui::Modifiers) -> bool {
        self.key == key
            && self.ctrl == (modifiers.command || modifiers.ctrl)
            && self.alt == modifiers.alt
            && self.shift == modifiers.shift
    }

    /// O atalho que um evento de tecla formou.
    pub fn from_event(key: Key, modifiers: &egui::Modifiers) -> Self {
        Self::new(
            modifiers.command || modifiers.ctrl,
            modifiers.alt,
            modifiers.shift,
            key,
        )
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
        ] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(key_text(self.key))
    }
}

/// Chegou texto neste quadro: uma tecla escreveu um caractere. Junto com Ctrl+Alt é o AltGr
/// digitando ("/" em AltGr+Q no ABNT2), e o aperto tem de ir ao editor, não ao atalho.
pub fn typed_text(events: &[egui::Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, egui::Event::Text(text) if !text.is_empty()))
}

/// Tira da fila os apertos deste atalho (o egui repete a tecla no mesmo quadro quando ela fica
/// apertada); diz se havia algum. Os modificadores têm de ser exatos: Ctrl+Alt+K não é Ctrl+K.
pub fn consume(events: &mut Vec<egui::Event>, chord: Chord) -> bool {
    let before = events.len();
    events.retain(|event| {
        !matches!(
            event,
            egui::Event::Key { key, pressed: true, modifiers, .. } if chord.is(*key, modifiers)
        )
    });
    events.len() != before
}

/// Tira da fila o primeiro aperto de tecla (qualquer um) e devolve a tecla e os modificadores.
pub fn take_first_key(events: &mut Vec<egui::Event>) -> Option<(Key, egui::Modifiers)> {
    let index = events
        .iter()
        .position(|event| matches!(event, egui::Event::Key { pressed: true, .. }))?;
    match events.remove(index) {
        egui::Event::Key { key, modifiers, .. } => Some((key, modifiers)),
        _ => None,
    }
}

/// O comando com este nome.
pub fn command(name: &str) -> Option<&'static Command> {
    commands::ALL.iter().find(|command| command.name == name)
}

/// O atalho padrão do comando.
pub fn default_chord(command: &Command) -> Option<Chord> {
    (!command.shortcut.is_empty())
        .then(|| Chord::parse(command.shortcut))
        .flatten()
}

/// O atalho fixo do editor que ocupa a combinação, e o que ele faz.
pub fn reserved_by(chord: Chord) -> Option<&'static str> {
    FIXED
        .iter()
        .find(|fixed| Chord::parse(fixed.shortcut) == Some(chord))
        .map(|fixed| fixed.action)
        .or_else(|| TEXT_KEYS.contains(&chord.key).then_some(TEXT_ACTION))
}

/// O atalho deste comando não muda (é um dos fixos do editor).
pub fn is_fixed(name: &str) -> bool {
    command(name)
        .and_then(default_chord)
        .is_some_and(|chord| reserved_by(chord).is_some())
}

/// Um atalho escrito no mapa só vale se o comando existe, o atalho dele não é fixo e a
/// combinação é aceita; o resto (escrito à mão, ou de uma versão que aceitava outra coisa) é
/// ignorado e o padrão volta a valer.
pub fn state(name: &str, overrides: &Overrides) -> State {
    let Some(text) = overrides.get(name) else {
        return State::Default;
    };
    if command(name).is_none() || is_fixed(name) {
        return State::Default;
    }
    if text.is_empty() {
        return State::Removed;
    }
    match Chord::parse(text) {
        Some(chord) if chord.bindable() && reserved_by(chord).is_none() => State::Custom(chord),
        _ => State::Default,
    }
}

/// O atalho que vale para o comando agora: o personalizado, ou o padrão, ou nenhum.
pub fn effective(name: &str, overrides: &Overrides) -> Option<Chord> {
    match state(name, overrides) {
        State::Custom(chord) => Some(chord),
        State::Removed => None,
        State::Default => command(name).and_then(default_chord),
    }
}

/// O texto do atalho que vale (vazio se não há).
pub fn shown(command: &Command, overrides: &Overrides) -> String {
    effective(command.name, overrides)
        .map(|chord| chord.to_string())
        .unwrap_or_default()
}

/// O comando que tem a combinação agora (padrão ou personalizado).
pub fn owner(chord: Chord, overrides: &Overrides) -> Option<&'static str> {
    commands::ALL
        .iter()
        .find(|command| effective(command.name, overrides) == Some(chord))
        .map(|command| command.name)
}

/// Diz se o comando pode ficar com a combinação, sem gravar nada.
pub fn check(overrides: &Overrides, name: &str, chord: Chord) -> Result<(), Refusal> {
    if command(name).is_none() {
        return Err(Refusal::Unknown);
    }
    if is_fixed(name) {
        return Err(Refusal::Fixed);
    }
    // O fixo do editor vem antes do "falta Ctrl": Ctrl+Left diz o que é, não que falta algo.
    if let Some(action) = reserved_by(chord) {
        return Err(Refusal::Reserved(action));
    }
    if !chord.bindable() {
        return Err(Refusal::Invalid);
    }
    match owner(chord, overrides) {
        Some(other) if other != name => Err(Refusal::Taken(other)),
        _ => Ok(()),
    }
}

/// Dá o atalho ao comando, se nada o impede; senão não grava nada.
pub fn assign(overrides: &mut Overrides, name: &str, chord: Chord) -> Result<(), Refusal> {
    check(overrides, name, chord)?;
    if command(name).and_then(default_chord) == Some(chord) {
        restore(overrides, name);
    } else {
        overrides.insert(name.to_owned(), chord.to_string());
    }
    Ok(())
}

/// Tira o atalho do comando (ele fica sem nenhum).
pub fn remove(overrides: &mut Overrides, name: &str) -> Result<(), Refusal> {
    let Some(found) = command(name) else {
        return Err(Refusal::Unknown);
    };
    if is_fixed(name) {
        return Err(Refusal::Fixed);
    }
    if default_chord(found).is_some() {
        overrides.insert(name.to_owned(), String::new());
    } else {
        overrides.remove(name);
    }
    Ok(())
}

/// Volta o comando ao padrão.
pub fn restore(overrides: &mut Overrides, name: &str) {
    overrides.remove(name);
}

/// Os atalhos personalizados que valem, para disparar: comando e combinação.
pub fn custom_bindings(overrides: &Overrides) -> Vec<(&'static str, Chord)> {
    commands::ALL
        .iter()
        .filter_map(|command| match state(command.name, overrides) {
            State::Custom(chord) => Some((command.name, chord)),
            _ => None,
        })
        .collect()
}

/// Os padrões que ficaram livres (o comando tem outro atalho ou nenhum): o app os engole, para
/// que o antigo deixe de valer.
pub fn freed_defaults(overrides: &Overrides) -> Vec<Chord> {
    commands::ALL
        .iter()
        .filter(|command| state(command.name, overrides) != State::Default)
        .filter_map(default_chord)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(text: &str) -> Chord {
        Chord::parse(text).unwrap_or_else(|| panic!("não leu {text:?}"))
    }

    const A: &str = "Open recent note";
    const B: &str = "Toggle pin";

    #[test]
    fn o_texto_vai_e_volta() {
        for text in [
            "Ctrl+Shift+K",
            "Ctrl+Alt+K",
            "Ctrl+Alt+Shift+K",
            "Ctrl+;",
            "Ctrl+,",
            "Ctrl+Tab",
            "Ctrl+Shift+Tab",
            "F2",
            "Shift+F5",
            "Alt+Left",
            "Ctrl+Alt+Up",
            "Ctrl+1",
            "Delete",
        ] {
            assert_eq!(chord(text).to_string(), text);
        }
        // Qualquer ordem, caixa e apelido chegam ao mesmo atalho.
        for text in [
            "ctrl+shift+k",
            "Shift+Ctrl+K",
            "CTRL + SHIFT + k",
            "control+shift+K",
        ] {
            assert_eq!(chord(text), Chord::new(true, false, true, Key::K), "{text}");
        }
        assert_eq!(chord("Ctrl+Shift+K").to_string(), "Ctrl+Shift+K");
        // Todas as teclas que servem voltam como entraram.
        for key in Key::ALL
            .iter()
            .copied()
            .map(|key| Chord::new(true, false, false, key))
        {
            if key.bindable() {
                assert_eq!(Chord::parse(&key.to_string()), Some(key), "{key}");
            }
        }
    }

    #[test]
    fn texto_que_nao_e_atalho_nao_vira_atalho() {
        for text in [
            "",
            " ",
            "Ctrl+",
            "+",
            "Ctrl+Foo",
            "K+L",
            "Ctrl+Ctrl",
            "Ctrl+Shift",
        ] {
            assert_eq!(Chord::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn precisa_de_ctrl_ou_alt_ou_de_uma_tecla_de_funcao() {
        for text in [
            "Ctrl+K",
            "Alt+K",
            "Ctrl+Alt+K",
            "Ctrl+Shift+K",
            "F5",
            "Shift+F5",
            "F12",
        ] {
            assert!(chord(text).bindable(), "{text}");
        }
        for text in [
            "K",
            "Shift+K",
            "Tab",
            "Shift+Tab",
            "Ctrl+Enter",
            "Ctrl+Space",
        ] {
            assert!(!chord(text).bindable(), "{text}");
        }
    }

    #[test]
    fn os_fixos_do_editor_estao_ocupados() {
        for text in [
            "Ctrl+D",
            "Ctrl+Alt+Up",
            "Ctrl+Alt+Down",
            "Ctrl+Shift+B",
            "Ctrl+Alt+B",
            "Ctrl+Z",
            "Ctrl+Y",
            "Ctrl+C",
            "Ctrl+V",
            "Ctrl+X",
            "Ctrl+A",
            "Ctrl+S",
            "Ctrl+B",
            "Ctrl+I",
            "Ctrl+L",
            "Ctrl+Shift+H",
            "Ctrl+P",
            "Ctrl+F",
            "Ctrl+Shift+F",
            "Alt+Left",
            "Alt+Right",
            "Alt+Up",
            "Alt+Down",
            "Shift+Alt+Up",
        ] {
            assert!(
                reserved_by(chord(text)).is_some(),
                "{text} devia estar reservado"
            );
            let mut overrides = Overrides::new();
            assert!(matches!(
                assign(&mut overrides, A, chord(text)),
                Err(Refusal::Reserved(_))
            ));
            assert!(overrides.is_empty(), "{text}: nada foi gravado");
        }
    }

    #[test]
    fn a_edicao_e_o_movimento_do_texto_sao_reservados_com_qualquer_modificador() {
        for text in [
            "Ctrl+Left",
            "Ctrl+Right",
            "Ctrl+Shift+Left",
            "Ctrl+Backspace",
            "Ctrl+Delete",
            "Ctrl+Home",
            "Ctrl+End",
            "Ctrl+Shift+End",
            "Ctrl+PageUp",
            "Ctrl+Enter",
            "Ctrl+Alt+Enter",
            "Ctrl+Insert",
            "Alt+Backspace",
        ] {
            assert!(reserved_by(chord(text)).is_some(), "{text}");
        }
        // Letra com Ctrl+Alt (que não é fixo) está livre.
        assert_eq!(reserved_by(chord("Ctrl+Alt+K")), None);
        assert_eq!(reserved_by(chord("Ctrl+Shift+K")), None);
        assert_eq!(reserved_by(chord("F5")), None);
    }

    #[test]
    fn a_lista_de_fixos_e_toda_valida_e_cobre_o_que_o_dono_pediu() {
        for fixed in FIXED {
            let is_mouse = fixed.shortcut.to_lowercase().contains("clique");
            assert_eq!(
                Chord::parse(fixed.shortcut).is_none(),
                is_mouse,
                "{}: só os de mouse não são teclas",
                fixed.shortcut
            );
            assert!(!fixed.action.is_empty());
        }
        let listed = |shortcut: &str| FIXED.iter().any(|fixed| fixed.shortcut == shortcut);
        for shortcut in [
            "Ctrl+clique",
            "Ctrl+Alt+clique",
            "Alt+clique",
            "Ctrl+D",
            "Ctrl+Alt+Up",
            "Ctrl+Alt+Down",
            "Esc",
            "Ctrl+Shift+B",
            "Ctrl+Alt+B",
            "Ctrl+Z",
            "Ctrl+Y",
            "Ctrl+C",
            "Ctrl+V",
            "Ctrl+X",
            "Ctrl+A",
            "Ctrl+S",
        ] {
            assert!(listed(shortcut), "{shortcut} falta na lista de fixos");
        }
    }

    #[test]
    fn os_padroes_sao_atalhos_validos_e_so_quatro_comandos_sao_fixos() {
        let mut fixed: Vec<&str> = Vec::new();
        for command in commands::ALL.iter().filter(|c| !c.shortcut.is_empty()) {
            let chord = default_chord(command)
                .unwrap_or_else(|| panic!("o padrão de {} não é atalho", command.name));
            assert_eq!(chord.to_string(), command.shortcut);
            assert_eq!(
                is_fixed(command.name),
                reserved_by(chord).is_some(),
                "{}",
                command.name
            );
            if is_fixed(command.name) {
                fixed.push(command.name);
            }
        }
        fixed.sort_unstable();
        let mut wanted = [
            "Highlight selection",
            "Move file to system Trash",
            "Save note",
            commands::TOGGLE_NOTE_BOARD,
        ];
        wanted.sort_unstable();
        assert_eq!(fixed, wanted);
    }

    #[test]
    fn dar_um_atalho_livre_vale_no_lugar_do_padrao() {
        let mut overrides = Overrides::new();
        assert_eq!(effective(A, &overrides), None);
        assign(&mut overrides, A, chord("Ctrl+Alt+K")).unwrap();
        assert_eq!(effective(A, &overrides), Some(chord("Ctrl+Alt+K")));
        assert_eq!(state(A, &overrides), State::Custom(chord("Ctrl+Alt+K")));
        // "New tab" tinha Ctrl+T: o novo atalho vale no lugar dele.
        assign(&mut overrides, "New tab", chord("Ctrl+Alt+T")).unwrap();
        assert_eq!(effective("New tab", &overrides), Some(chord("Ctrl+Alt+T")));
        assert_eq!(freed_defaults(&overrides), [chord("Ctrl+T")]);
        assert_eq!(
            custom_bindings(&overrides),
            [(A, chord("Ctrl+Alt+K")), ("New tab", chord("Ctrl+Alt+T"))]
        );
    }

    #[test]
    fn conflito_com_um_padrao_diz_de_quem_e_e_nao_grava() {
        let mut overrides = Overrides::new();
        assert_eq!(
            assign(&mut overrides, A, chord("Ctrl+T")),
            Err(Refusal::Taken("New tab"))
        );
        assert_eq!(
            assign(&mut overrides, A, chord("Ctrl+N")),
            Err(Refusal::Taken("New note"))
        );
        assert!(overrides.is_empty());
    }

    #[test]
    fn conflito_com_um_personalizado_diz_de_quem_e() {
        let mut overrides = Overrides::new();
        assign(&mut overrides, A, chord("Ctrl+Alt+K")).unwrap();
        let before = overrides.clone();
        assert_eq!(
            assign(&mut overrides, B, chord("Ctrl+Alt+K")),
            Err(Refusal::Taken(A))
        );
        assert_eq!(overrides, before, "nada mudou");
        // Pedir de novo o atalho que o próprio comando já tem não é conflito.
        assert_eq!(assign(&mut overrides, A, chord("Ctrl+Alt+K")), Ok(()));
    }

    #[test]
    fn tirar_de_um_e_por_no_outro_funciona() {
        let mut overrides = Overrides::new();
        assert!(assign(&mut overrides, A, chord("Ctrl+T")).is_err());
        // Tira o Ctrl+T de "Nova aba": o atalho fica livre e ele fica sem nenhum.
        remove(&mut overrides, "New tab").unwrap();
        assert_eq!(state("New tab", &overrides), State::Removed);
        assert_eq!(effective("New tab", &overrides), None);
        assert_eq!(overrides.get("New tab").map(String::as_str), Some(""));
        assign(&mut overrides, A, chord("Ctrl+T")).unwrap();
        assert_eq!(effective(A, &overrides), Some(chord("Ctrl+T")));
        // E agora "Nova aba" não pode pegar de volta o que é do outro.
        assert_eq!(
            check(&overrides, "New tab", chord("Ctrl+T")),
            Err(Refusal::Taken(A))
        );
        assert_eq!(freed_defaults(&overrides), [chord("Ctrl+T")]);
    }

    #[test]
    fn restaurar_volta_ao_padrao_e_limpa_o_mapa() {
        let mut overrides = Overrides::new();
        assign(&mut overrides, "New tab", chord("Ctrl+Alt+T")).unwrap();
        assign(&mut overrides, A, chord("Ctrl+Alt+K")).unwrap();
        restore(&mut overrides, "New tab");
        assert_eq!(state("New tab", &overrides), State::Default);
        assert_eq!(effective("New tab", &overrides), Some(chord("Ctrl+T")));
        restore(&mut overrides, A);
        assert!(overrides.is_empty());
        assert!(freed_defaults(&overrides).is_empty());
        // Dar de novo o padrão do próprio comando equivale a restaurar.
        assign(&mut overrides, "New tab", chord("Ctrl+Alt+T")).unwrap();
        assign(&mut overrides, "New tab", chord("Ctrl+T")).unwrap();
        assert!(overrides.is_empty());
    }

    #[test]
    fn comando_de_atalho_fixo_nao_muda_nem_perde_o_atalho() {
        let mut overrides = Overrides::new();
        for name in [
            "Save note",
            "Highlight selection",
            commands::TOGGLE_NOTE_BOARD,
        ] {
            assert_eq!(
                assign(&mut overrides, name, chord("Ctrl+Alt+K")),
                Err(Refusal::Fixed)
            );
            assert_eq!(remove(&mut overrides, name), Err(Refusal::Fixed));
        }
        assert_eq!(
            assign(&mut overrides, "No such command", chord("Ctrl+Alt+K")),
            Err(Refusal::Unknown)
        );
        assert!(overrides.is_empty());
    }

    #[test]
    fn so_serve_com_ctrl_ou_alt_ou_tecla_de_funcao() {
        let mut overrides = Overrides::new();
        for text in ["K", "Shift+K", "Shift+Tab"] {
            assert_eq!(
                assign(&mut overrides, A, chord(text)),
                Err(Refusal::Invalid),
                "{text}"
            );
        }
        assign(&mut overrides, A, chord("F7")).unwrap();
    }

    #[test]
    fn o_que_foi_escrito_na_mao_e_invalido_nao_vale() {
        let mut overrides = Overrides::new();
        overrides.insert(A.into(), "isso não é atalho".into());
        overrides.insert(B.into(), "Ctrl+D".into());
        overrides.insert("Save note".into(), "Ctrl+Alt+K".into());
        overrides.insert("No such command".into(), "Ctrl+Alt+J".into());
        assert_eq!(state(A, &overrides), State::Default);
        assert_eq!(effective(A, &overrides), None);
        assert_eq!(effective(B, &overrides), None, "Ctrl+D é reservado");
        assert_eq!(effective("Save note", &overrides), Some(chord("Ctrl+S")));
        assert!(custom_bindings(&overrides).is_empty());
        assert!(freed_defaults(&overrides).is_empty());
    }

    #[test]
    fn a_paleta_mostra_o_atalho_que_vale() {
        let tab = command("New tab").unwrap();
        let mut overrides = Overrides::new();
        assert_eq!(shown(tab, &overrides), "Ctrl+T");
        assign(&mut overrides, "New tab", chord("Ctrl+Alt+T")).unwrap();
        assert_eq!(shown(tab, &overrides), "Ctrl+Alt+T");
        remove(&mut overrides, "New tab").unwrap();
        assert_eq!(shown(tab, &overrides), "");
        assert_eq!(shown(command(A).unwrap(), &overrides), "");
    }

    #[test]
    fn so_ctrl_alt_pode_ser_altgr_e_texto_no_quadro_e_detectado() {
        assert!(chord("Ctrl+Alt+Q").may_be_altgr());
        for text in ["Ctrl+Q", "Alt+Q", "Ctrl+Shift+Q", "F7", "Ctrl+Alt"] {
            assert!(
                !Chord::parse(text).is_some_and(|c| c.may_be_altgr()),
                "{text}"
            );
        }
        assert!(!typed_text(&[]));
        assert!(!typed_text(&[egui::Event::Text(String::new())]));
        assert!(typed_text(&[
            egui::Event::PointerGone,
            egui::Event::Text("/".into())
        ]));
    }

    #[test]
    fn o_aperto_e_consumido_uma_vez_e_so_com_os_modificadores_exatos() {
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let ctrl_alt = egui::Modifiers {
            alt: true,
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let ctrl = egui::Modifiers::CTRL;
        let target = chord("Ctrl+Alt+K");
        let mut events = vec![
            key(Key::K, ctrl),
            key(Key::K, ctrl_alt),
            key(Key::K, ctrl_alt),
        ];
        assert!(!target.is(Key::K, &egui::Modifiers::NONE));
        assert!(target.is(Key::K, &ctrl_alt));
        // Os apertos repetidos no mesmo quadro saem todos; o Ctrl+K sem Alt não é o atalho.
        assert!(consume(&mut events, target));
        assert_eq!(events.len(), 1);
        assert!(!consume(&mut events, target), "um aperto vale uma vez");
        assert_eq!(take_first_key(&mut events), Some((Key::K, ctrl)));
        assert!(events.is_empty());
        assert_eq!(take_first_key(&mut events), None);
    }
}
