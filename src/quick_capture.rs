//! Captura rápida (item 22): a parte pura. Monta o texto que vai ao fim da nota, escolhe o
//! destino e lê o atalho global escrito como texto ("Ctrl+Alt+Shift+Espaço"). Nada aqui toca o
//! sistema: o atalho de verdade está em `quick_capture_win` e a janelinha em `quick_capture_ui`.
use serde::{Deserialize, Serialize};

/// O atalho de fábrica. Nenhum comando do app usa Espaço com Ctrl+Alt+Shift.
pub const DEFAULT_SHORTCUT: &str = "Ctrl+Alt+Shift+Espaço";

/// A nota de entrada, na raiz do cofre, para quem não usa notas diárias.
pub const INBOX: &str = "Inbox.md";

/// Para onde vai o que se captura.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Destination {
    /// A nota diária de hoje.
    #[default]
    Daily,
    /// A `Inbox.md` na raiz do cofre.
    Inbox,
}

/// O destino que vale de fato, depois de olhar se o cofre tem notas diárias configuradas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Daily,
    /// `fallback`: o dono pediu a diária, mas o cofre não a tem configurada.
    Inbox {
        fallback: bool,
    },
}

pub fn choose_target(wanted: Destination, daily_configured: bool) -> Target {
    match wanted {
        Destination::Daily if daily_configured => Target::Daily,
        Destination::Daily => Target::Inbox { fallback: true },
        Destination::Inbox => Target::Inbox { fallback: false },
    }
}

/// O item de lista com a hora: `- 14:05 texto`, e as linhas seguintes recuadas. `None` quando
/// não há texto. As quebras de linha saem como `\n`; `append` põe as do arquivo.
pub fn entry(time: &str, text: &str) -> Option<String> {
    let text = text.replace("\r\n", "\n");
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut lines = text.lines().map(str::trim_end);
    let mut entry = format!("- {time} {}", lines.next().unwrap_or_default());
    for line in lines {
        entry.push('\n');
        if !line.is_empty() {
            entry.push_str("  ");
            entry.push_str(line);
        }
    }
    Some(entry)
}

/// `existing` com `entry` no fim, uma linha por vez, na quebra de linha que o arquivo já usa.
pub fn append(existing: &str, entry: &str) -> String {
    let eol = if existing.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut text = String::with_capacity(existing.len() + entry.len() + 2);
    text.push_str(existing);
    if !existing.is_empty() && !existing.ends_with('\n') {
        text.push_str(eol);
    }
    for line in entry.lines() {
        text.push_str(line);
        text.push_str(eol);
    }
    text
}

/// A tecla principal do atalho.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Space,
    /// `A` a `Z`, em maiúscula.
    Letter(char),
    /// `0` a `9`.
    Digit(u8),
    /// `F1` a `F24`.
    Function(u8),
}

/// Um atalho global: modificadores mais uma tecla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: Key,
}

/// Por que um texto não é um atalho. `message` devolve a chave em inglês para `i18n::t`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShortcutError {
    Empty,
    NoKey,
    TwoKeys,
    UnknownKey(String),
    NoModifier,
}

impl ShortcutError {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Empty => "Type a shortcut, such as Ctrl+Alt+Shift+Espaço",
            Self::NoKey => "The shortcut needs a key besides Ctrl, Alt, Shift or Win",
            Self::TwoKeys => "The shortcut takes only one key",
            Self::UnknownKey(_) => "Unknown key; use a letter, a digit, F1 to F24 or Espaço",
            Self::NoModifier => "Use Ctrl, Alt or Win together with the key",
        }
    }
}

impl Shortcut {
    pub fn parse(text: &str) -> Result<Self, ShortcutError> {
        if text.trim().is_empty() {
            return Err(ShortcutError::Empty);
        }
        let mut shortcut = Self {
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
            key: Key::Space,
        };
        let mut key = None;
        for token in text.split('+').map(str::trim) {
            match token.to_lowercase().as_str() {
                "ctrl" | "control" => shortcut.ctrl = true,
                "alt" => shortcut.alt = true,
                "shift" => shortcut.shift = true,
                "win" | "windows" | "super" => shortcut.win = true,
                _ if key.is_some() => return Err(ShortcutError::TwoKeys),
                _ => key = Some(Key::parse(token)?),
            }
        }
        shortcut.key = key.ok_or(ShortcutError::NoKey)?;
        if !(shortcut.ctrl || shortcut.alt || shortcut.win) {
            return Err(ShortcutError::NoModifier);
        }
        Ok(shortcut)
    }

    /// O texto de sempre: `Ctrl+Alt+Shift+Espaço`.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for (on, name) in [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.win, "Win"),
        ] {
            if on {
                text.push_str(name);
                text.push('+');
            }
        }
        text.push_str(&self.key.text());
        text
    }

    /// Os modificadores no formato do `RegisterHotKey` (`MOD_ALT` 1, `MOD_CONTROL` 2,
    /// `MOD_SHIFT` 4, `MOD_WIN` 8).
    pub fn modifier_mask(&self) -> u32 {
        u32::from(self.alt)
            | u32::from(self.ctrl) << 1
            | u32::from(self.shift) << 2
            | u32::from(self.win) << 3
    }

    /// O código de tecla virtual do Windows.
    pub fn virtual_key(&self) -> u32 {
        match self.key {
            Key::Space => 0x20,
            Key::Digit(digit) => 0x30 + u32::from(digit),
            Key::Letter(letter) => u32::from(letter),
            Key::Function(number) => 0x70 + u32::from(number) - 1,
        }
    }
}

impl Key {
    fn parse(token: &str) -> Result<Self, ShortcutError> {
        let lower = token.to_lowercase();
        if matches!(lower.as_str(), "espaço" | "espaco" | "space") {
            return Ok(Self::Space);
        }
        let mut chars = token.chars();
        if let (Some(only), None) = (chars.next(), chars.next()) {
            if only.is_ascii_alphabetic() {
                return Ok(Self::Letter(only.to_ascii_uppercase()));
            }
            if let Some(digit) = only.to_digit(10).filter(|_| only.is_ascii_digit()) {
                return Ok(Self::Digit(digit as u8));
            }
        }
        if let Some(number) = lower
            .strip_prefix('f')
            .and_then(|rest| rest.parse::<u8>().ok())
            && (1..=24).contains(&number)
        {
            return Ok(Self::Function(number));
        }
        Err(ShortcutError::UnknownKey(token.to_owned()))
    }

    fn text(self) -> String {
        match self {
            Self::Space => "Espaço".into(),
            Self::Letter(letter) => letter.to_string(),
            Self::Digit(digit) => digit.to_string(),
            Self::Function(number) => format!("F{number}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uma_linha_vira_item_com_hora() {
        assert_eq!(
            entry("14:05", "comprar pão").as_deref(),
            Some("- 14:05 comprar pão")
        );
    }

    #[test]
    fn varias_linhas_ficam_recuadas_sob_o_item() {
        assert_eq!(
            entry("09:30", "ideia\nsegunda linha\n\nterceira").as_deref(),
            Some("- 09:30 ideia\n  segunda linha\n\n  terceira")
        );
    }

    #[test]
    fn sem_texto_nao_ha_o_que_anotar() {
        assert_eq!(entry("14:05", ""), None);
        assert_eq!(entry("14:05", "  \n\t\n "), None);
    }

    #[test]
    fn espacos_das_pontas_e_quebras_do_windows_saem_e_o_recuo_de_dentro_fica() {
        assert_eq!(
            entry("14:05", "\n  a  \r\n  b \n\n").as_deref(),
            Some("- 14:05 a\n    b")
        );
    }

    #[test]
    fn acrescenta_ao_fim_de_arquivo_com_quebra() {
        assert_eq!(append("# Dia\n", "- 14:05 a"), "# Dia\n- 14:05 a\n");
    }

    #[test]
    fn acrescenta_ao_fim_de_arquivo_sem_quebra() {
        assert_eq!(append("# Dia", "- 14:05 a"), "# Dia\n- 14:05 a\n");
    }

    #[test]
    fn arquivo_vazio_recebe_so_o_item() {
        assert_eq!(append("", "- 14:05 a\n  b"), "- 14:05 a\n  b\n");
    }

    #[test]
    fn crlf_do_arquivo_e_mantido_em_todas_as_linhas() {
        assert_eq!(
            append("# Dia\r\n- 08:00 x\r\n", "- 14:05 a\n  b"),
            "# Dia\r\n- 08:00 x\r\n- 14:05 a\r\n  b\r\n"
        );
        assert_eq!(
            append("# Dia\r\nfim", "- 14:05 a"),
            "# Dia\r\nfim\r\n- 14:05 a\r\n"
        );
    }

    #[test]
    fn destino_com_diarias_configuradas() {
        assert_eq!(choose_target(Destination::Daily, true), Target::Daily);
        assert_eq!(
            choose_target(Destination::Inbox, true),
            Target::Inbox { fallback: false }
        );
    }

    #[test]
    fn destino_sem_diarias_cai_na_inbox_e_avisa() {
        assert_eq!(
            choose_target(Destination::Daily, false),
            Target::Inbox { fallback: true }
        );
        assert_eq!(
            choose_target(Destination::Inbox, false),
            Target::Inbox { fallback: false }
        );
    }

    #[test]
    fn o_atalho_padrao_le_e_volta_igual() {
        let shortcut = Shortcut::parse(DEFAULT_SHORTCUT).unwrap();
        assert_eq!(
            shortcut,
            Shortcut {
                ctrl: true,
                alt: true,
                shift: true,
                win: false,
                key: Key::Space
            }
        );
        assert_eq!(shortcut.text(), DEFAULT_SHORTCUT);
        assert_eq!(shortcut.modifier_mask(), 1 | 2 | 4);
        assert_eq!(shortcut.virtual_key(), 0x20);
    }

    #[test]
    fn atalho_aceita_variacoes_e_escreve_no_formato_de_sempre() {
        let shortcut = Shortcut::parse(" shift + CTRL + alt + espaco ").unwrap();
        assert_eq!(shortcut.text(), "Ctrl+Alt+Shift+Espaço");
        assert_eq!(
            Shortcut::parse("Ctrl+Alt+Space"),
            Shortcut::parse("ctrl+alt+espaço")
        );
        let letter = Shortcut::parse("ctrl+alt+k").unwrap();
        assert_eq!(letter.text(), "Ctrl+Alt+K");
        assert_eq!(letter.virtual_key(), 0x4B);
        let digit = Shortcut::parse("Win+7").unwrap();
        assert_eq!((digit.modifier_mask(), digit.virtual_key()), (8, 0x37));
        let function = Shortcut::parse("Alt+F9").unwrap();
        assert_eq!(function.text(), "Alt+F9");
        assert_eq!(function.virtual_key(), 0x70 + 8);
    }

    #[test]
    fn atalho_invalido_diz_o_motivo() {
        assert_eq!(Shortcut::parse("  "), Err(ShortcutError::Empty));
        assert_eq!(Shortcut::parse("Ctrl+Alt"), Err(ShortcutError::NoKey));
        assert_eq!(Shortcut::parse("Ctrl+A+B"), Err(ShortcutError::TwoKeys));
        assert_eq!(
            Shortcut::parse("Ctrl+Alt+Ç"),
            Err(ShortcutError::UnknownKey("Ç".into()))
        );
        assert_eq!(
            Shortcut::parse("Ctrl+F25"),
            Err(ShortcutError::UnknownKey("F25".into()))
        );
        // Sem Ctrl, Alt ou Win a tecla deixaria de funcionar na digitação.
        assert_eq!(Shortcut::parse("Espaço"), Err(ShortcutError::NoModifier));
        assert_eq!(Shortcut::parse("Shift+A"), Err(ShortcutError::NoModifier));
        assert_eq!(
            Shortcut::parse("Ctrl++A"),
            Err(ShortcutError::UnknownKey(String::new()))
        );
    }
}
