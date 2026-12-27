//! Daily notes and source-preserving template variables; no work on idle frames.
use crate::vault::{Document, Result, Vault};
use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};
use std::{
    path::{Component, Path, PathBuf},
    sync::OnceLock,
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub templates: Templates,
    pub daily: Daily,
    pub unique: Unique,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Templates {
    pub folder: String,
    pub date_format: String,
    pub time_format: String,
}

impl Default for Templates {
    fn default() -> Self {
        Self {
            folder: String::new(),
            date_format: "YYYY-MM-DD".into(),
            time_format: "HH:mm".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Daily {
    pub folder: String,
    pub format: String,
    pub template: String,
}

impl Default for Daily {
    fn default() -> Self {
        Self {
            folder: String::new(),
            format: "YYYY-MM-DD".into(),
            template: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Unique {
    pub folder: String,
    pub format: String,
    pub template: String,
}

impl Default for Unique {
    fn default() -> Self {
        Self {
            folder: String::new(),
            format: "YYYYMMDDHHmm".into(),
            template: String::new(),
        }
    }
}

/// Período de uma nota periódica (plugin Periodic Notes do Obsidian).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Weekly,
    Monthly,
    Quarterly,
    Yearly,
}

impl Period {
    /// O formato que o plugin usa quando o campo fica vazio.
    pub const fn default_format(self) -> &'static str {
        match self {
            Self::Weekly => "gggg-[W]ww",
            Self::Monthly => "YYYY-MM",
            Self::Quarterly => "YYYY-[Q]Q",
            Self::Yearly => "YYYY",
        }
    }

    fn turned_off(self) -> &'static str {
        match self {
            Self::Weekly => "Weekly notes are turned off",
            Self::Monthly => "Monthly notes are turned off",
            Self::Quarterly => "Quarterly notes are turned off",
            Self::Yearly => "Yearly notes are turned off",
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PeriodicSetting {
    enabled: bool,
    format: String,
    folder: String,
    template: String,
}

/// `.obsidian/plugins/periodic-notes/data.json`; o que não interessa aqui é ignorado.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PeriodicNotes {
    weekly: Option<PeriodicSetting>,
    monthly: Option<PeriodicSetting>,
    quarterly: Option<PeriodicSetting>,
    yearly: Option<PeriodicSetting>,
}

fn relative(value: &str, empty: bool) -> Result<PathBuf> {
    let path = Path::new(value.trim());
    if (!empty && path.as_os_str().is_empty())
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || crate::vault::is_ignored_path(path)
    {
        return Err("Escolha um caminho relativo visível dentro deste cofre.".into());
    }
    Ok(path.to_owned())
}

impl Config {
    fn read_obsidian(root: &Path) -> (Result<Templates>, Result<Daily>, Result<Unique>) {
        (
            crate::paths::read_obsidian(root, "templates.json"),
            crate::paths::read_obsidian(root, "daily-notes.json"),
            crate::paths::read_obsidian(root, "zk-prefixer.json"),
        )
    }

    /// Import only the small note-creation settings, without writing .obsidian.
    pub fn from_obsidian(root: &Path) -> Result<Self> {
        let (templates, daily, unique) = Self::read_obsidian(root);
        Ok(Self {
            templates: templates?,
            daily: daily?,
            unique: unique?,
        })
    }

    /// Keep valid independent settings and report each failed file without writing it.
    pub fn from_obsidian_partial(root: &Path) -> (Self, Vec<String>) {
        fn recover<T: Default>(value: Result<T>, name: &str, errors: &mut Vec<String>) -> T {
            value.unwrap_or_else(|error| {
                errors.push(format!("{name}: {error}"));
                T::default()
            })
        }
        let (templates, daily, unique) = Self::read_obsidian(root);
        let mut errors = Vec::new();
        let config = Self {
            templates: recover(templates, "templates.json", &mut errors),
            daily: recover(daily, "daily-notes.json", &mut errors),
            unique: recover(unique, "zk-prefixer.json", &mut errors),
        };
        (config, errors)
    }

    pub fn template_paths(&self, vault: &Vault) -> Result<Vec<PathBuf>> {
        if self.templates.folder.trim().is_empty() {
            return Err("Defina antes a pasta de modelos em Configurações → Modelos.".into());
        }
        let folder = relative(&self.templates.folder, false)?;
        if !vault.folders.contains(&folder) {
            return Err("A pasta de modelos não existe neste cofre.".into());
        }
        Ok(vault
            .notes
            .iter()
            .filter(|note| note.path.starts_with(&folder) && crate::vault::is_markdown(&note.path))
            .map(|note| note.path.clone())
            .collect())
    }

    pub fn render_template(
        &self,
        vault: &Vault,
        path: &Path,
        title: &str,
        now: DateTime<FixedOffset>,
    ) -> Result<String> {
        let document = vault.open_document(path)?;
        Ok(self.expand(&document.text, title, now))
    }

    pub fn expand(&self, source: &str, title: &str, now: DateTime<FixedOffset>) -> String {
        self.expand_weeks(source, title, now, false)
    }

    /// `monday_weeks`: semanas de segunda a domingo (ISO), como nas notas periódicas.
    fn expand_weeks(
        &self,
        source: &str,
        title: &str,
        now: DateTime<FixedOffset>,
        monday_weeks: bool,
    ) -> String {
        static VARIABLES: OnceLock<regex::Regex> = OnceLock::new();
        VARIABLES
            .get_or_init(|| regex::Regex::new(r"\{\{(title|date|time)(?::([^}]*))?\}\}").unwrap())
            .replace_all(source, |captures: &regex::Captures<'_>| {
                let kind = &captures[1];
                if kind == "title" {
                    return if captures.get(2).is_none() {
                        title.to_owned()
                    } else {
                        captures[0].to_owned()
                    };
                }
                let default = if kind == "date" {
                    &self.templates.date_format
                } else {
                    &self.templates.time_format
                };
                let fallback = if kind == "date" {
                    "YYYY-MM-DD"
                } else {
                    "HH:mm"
                };
                format_weeks(
                    now,
                    captures.get(2).map_or(default.as_str(), |m| m.as_str()),
                    fallback,
                    monday_weeks,
                )
            })
            .into_owned()
    }

    pub fn create_daily(&self, vault: &mut Vault, now: DateTime<FixedOffset>) -> Result<PathBuf> {
        let name = moment_format(now, self.daily.format.trim(), "YYYY-MM-DD");
        let path = relative(&self.daily.folder, true)?.join(relative(&name, false)?);
        let path = crate::paths::markdown_name(&path);
        let absolute = vault.safe_path(&path, false)?;
        if absolute.exists() {
            vault.open_document(&path)?;
            return Ok(path);
        }
        let mut document = Document::new(path.clone());
        if !self.daily.template.trim().is_empty() {
            let template = crate::paths::markdown_name(&relative(&self.daily.template, false)?);
            document.text = self.render_template(vault, &template, &document.title(), now)?;
        }
        vault.save(&mut document)?;
        Ok(path)
    }

    /// Abre ou cria a nota do período que contém `now`, conforme o `data.json` do Periodic
    /// Notes, lido na hora. A nota que já existe não é regravada. Período desligado ou ausente
    /// devolve o aviso, sem criar nada.
    pub fn create_periodic(
        &self,
        vault: &mut Vault,
        period: Period,
        now: DateTime<FixedOffset>,
    ) -> Result<PathBuf> {
        let settings: PeriodicNotes =
            crate::paths::read_obsidian(&vault.root, "plugins/periodic-notes/data.json")?;
        let setting = match period {
            Period::Weekly => settings.weekly,
            Period::Monthly => settings.monthly,
            Period::Quarterly => settings.quarterly,
            Period::Yearly => settings.yearly,
        }
        .filter(|setting| setting.enabled)
        .ok_or_else(|| crate::i18n::t(period.turned_off()).to_owned())?;
        let format = match setting.format.trim() {
            "" => period.default_format(),
            format => format,
        };
        let name = format_weeks(now, format, period.default_format(), true);
        let path = relative(&setting.folder, true)?.join(relative(&name, false)?);
        let path = crate::paths::markdown_name(&path);
        let absolute = vault.safe_path(&path, false)?;
        if absolute.exists() {
            vault.open_document(&path)?;
            return Ok(path);
        }
        let mut document = Document::new(path.clone());
        if !setting.template.trim().is_empty() {
            let template = crate::paths::markdown_name(&relative(&setting.template, false)?);
            let source = vault.open_document(&template)?.text;
            document.text = self.expand_weeks(&source, &document.title(), now, true);
        }
        vault.save(&mut document)?;
        Ok(path)
    }

    /// A data que o alvo de um link diz quando segue o formato da nota diária configurada. Só
    /// vale se o formato escreve de volta exatamente o alvo (sem alias, âncora ou `.md`): então
    /// o nome que `create_daily` daria a essa data é o próprio alvo.
    pub fn daily_date(&self, target: &str) -> Option<NaiveDate> {
        let format = self.daily.format.trim();
        if format.is_empty() {
            return None;
        }
        let target = target.split('|').next()?.split('#').next()?.trim();
        let target = target.strip_suffix(".md").unwrap_or(target);
        let (pattern, fields) = daily_pattern(format)?;
        let captures = pattern.captures(target)?;
        let (mut year, mut month, mut day) = (None, None, None);
        for (index, field) in fields.iter().enumerate() {
            let value: i32 = captures.get(index + 1)?.as_str().parse().ok()?;
            match field {
                Campo::Ano(2) => year = Some(2000 + value),
                Campo::Ano(_) => year = Some(value),
                Campo::Mes => month = u32::try_from(value).ok(),
                Campo::Dia => day = u32::try_from(value).ok(),
            }
        }
        let date = NaiveDate::from_ymd_opt(year?, month?, day?)?;
        (moment_format(noon(date)?, format, "YYYY-MM-DD") == target).then_some(date)
    }

    /// Como `daily_date`, mas só quando o cofre tem as notas diárias configuradas
    /// (`daily_settings_saved`), a pasta das diárias existe (ou é a raiz) e nenhuma nota do cofre
    /// tem esse nome: uma nota já existente, em qualquer pasta, não é link quebrado.
    pub fn daily_link_date(&self, vault: &Vault, target: &str) -> Option<NaiveDate> {
        if !daily_settings_saved(&vault.root) {
            return None;
        }
        let folder = relative(&self.daily.folder, true).ok()?;
        if !folder.as_os_str().is_empty() && !vault.folders.contains(&folder) {
            return None;
        }
        let date = self.daily_date(target)?;
        let stem = moment_format(noon(date)?, self.daily.format.trim(), "YYYY-MM-DD");
        let file = format!("{stem}.md");
        let name = Path::new(&file).file_name()?;
        (!vault
            .notes
            .iter()
            .any(|note| note.path.file_name() == Some(name)))
        .then_some(date)
    }

    pub fn create_unique(&self, vault: &mut Vault, now: DateTime<FixedOffset>) -> Result<PathBuf> {
        loop {
            let path = self.unique_path(vault, now)?;
            let absolute = vault.safe_path(&path, false)?;
            if !absolute.parent().is_some_and(Path::is_dir) {
                return Err("A pasta de notas únicas não existe neste cofre.".into());
            }
            let mut document = Document::new(path.clone());
            if !self.unique.template.trim().is_empty() {
                let template =
                    crate::paths::markdown_name(&relative(&self.unique.template, false)?);
                document.text = self.render_template(vault, &template, &document.title(), now)?;
            }
            match vault.save(&mut document) {
                Ok(()) => return Ok(path),
                // A concurrent window may win this name after the check.
                // Atomic create left its bytes intact; choose another name.
                Err(_) if absolute.try_exists().unwrap_or(false) => {}
                Err(error) => return Err(error),
            }
        }
    }

    pub fn unique_link(&self, vault: &Vault, now: DateTime<FixedOffset>) -> Result<String> {
        let path = self.unique_path(vault, now)?;
        let name = Path::new(path.file_name().ok_or("Nome de nota única inválido.")?);
        Ok(format!("[[{}]]", crate::paths::wiki_destination(name)))
    }

    fn unique_path(&self, vault: &Vault, now: DateTime<FixedOffset>) -> Result<PathBuf> {
        let folder = relative(&self.unique.folder, true)?;
        let mut stamp = now;
        let mut tried = std::collections::HashSet::new();
        loop {
            let name = moment_format(stamp, self.unique.format.trim(), "YYYYMMDDHHmm");
            if !tried.insert(name.clone()) {
                return Err(format!(
                    "Não foi possível gerar uma nota única com o formato “{}”.",
                    self.unique.format
                ));
            }
            let path = crate::paths::markdown_name(&folder.join(relative(&name, false)?));
            let absolute = vault.safe_path(&path, false)?;
            if !absolute.try_exists().map_err(|error| error.to_string())? {
                return Ok(path);
            }
            stamp = stamp
                .checked_add_signed(Duration::minutes(1))
                .ok_or("Não foi possível avançar o carimbo de data e hora da nota única.")?;
        }
    }
}

pub fn random_note(vault: &Vault) -> Option<PathBuf> {
    let first = fastrand::choice(&vault.notes)?;
    if crate::vault::is_markdown(&first.path) {
        return Some(first.path.clone());
    }
    // Directly opened text documents can share the index after a save. Keep
    // selection uniform over Markdown when such documents are present.
    let mut notes = vault
        .notes
        .iter()
        .filter(|note| crate::vault::is_markdown(&note.path));
    let count = notes.clone().count();
    if count == 0 {
        None
    } else {
        notes
            .nth(fastrand::usize(..count))
            .map(|note| note.path.clone())
    }
}

/// O mesmo instante do relógio de `now` (hora, minuto, segundo e fuso), no dia `date`: a diária
/// de um link recebe a data do link, e a hora de agora.
pub fn on_date(now: DateTime<FixedOffset>, date: NaiveDate) -> Option<DateTime<FixedOffset>> {
    date.and_time(now.time())
        .and_local_timezone(*now.offset())
        .single()
}

/// Diz se o cofre tem as notas diárias configuradas: o `.obsidian/daily-notes.json` que o Obsidian
/// grava ao configurar o plugin. Lê o arquivo como a importação (`paths::read_obsidian`, sem
/// seguir links); arquivo ausente, ligado ou ilegível não conta como configurado.
pub fn daily_settings_saved(root: &Path) -> bool {
    let file = root.join(".obsidian").join("daily-notes.json");
    let plain_file = std::fs::symlink_metadata(&file)
        .is_ok_and(|meta| meta.is_file() && !meta.file_type().is_symlink());
    plain_file && crate::paths::read_obsidian::<Daily>(root, "daily-notes.json").is_ok()
}

/// Campo de data que o formato da diária preenche ao ser lido.
#[derive(Clone, Copy)]
enum Campo {
    /// Ano com 4 dígitos (`YYYY`) ou com 2 (`YY`, lido como 20xx).
    Ano(u8),
    Mes,
    Dia,
}

/// Tokens numéricos do formato da diária: o campo de data e o grupo da regex de cada um.
const CAMPOS: &[(&str, Campo, &str)] = &[
    ("YYYY", Campo::Ano(4), "([0-9]{4})"),
    ("YY", Campo::Ano(2), "([0-9]{2})"),
    ("MM", Campo::Mes, "([0-9]{2})"),
    ("M", Campo::Mes, "([0-9]{1,2})"),
    ("DD", Campo::Dia, "([0-9]{2})"),
    ("D", Campo::Dia, "([0-9]{1,2})"),
];

/// Regex que casa o texto que `moment_format` escreve neste formato, com um grupo por campo de
/// data. `None` para qualquer outra letra (nomes de mês ou de dia, horas, `Do`...) e para campo
/// repetido: nesses formatos o link não é tratado como data da diária.
fn daily_pattern(format: &str) -> Option<(regex::Regex, Vec<Campo>)> {
    let mut pattern = String::from("^");
    let mut fields: Vec<Campo> = Vec::new();
    let mut rest = format;
    while let Some(first) = rest.chars().next() {
        if first == '['
            && let Some(end) = rest.find(']')
        {
            pattern.push_str(&regex::escape(&rest[1..end]));
            rest = &rest[end + 1..];
        } else if let Some(escaped) = rest.strip_prefix('\\')
            && let Some(next) = escaped.chars().next()
        {
            pattern.push_str(&regex::escape(&next.to_string()));
            rest = &escaped[next.len_utf8()..];
        } else if let Some(&(token, campo, group)) =
            CAMPOS.iter().find(|entry| rest.starts_with(entry.0))
        {
            let repeated = fields
                .iter()
                .any(|seen| std::mem::discriminant(seen) == std::mem::discriminant(&campo));
            if repeated {
                return None;
            }
            fields.push(campo);
            pattern.push_str(group);
            rest = &rest[token.len()..];
        } else if first.is_ascii_alphabetic() {
            return None;
        } else {
            pattern.push_str(&regex::escape(&first.to_string()));
            rest = &rest[first.len_utf8()..];
        }
    }
    pattern.push('$');
    Some((regex::Regex::new(&pattern).ok()?, fields))
}

/// Meio-dia de `date` em UTC: só serve para formatar a data sem depender do fuso do relógio.
fn noon(date: NaiveDate) -> Option<DateTime<FixedOffset>> {
    Some(date.and_hms_opt(12, 0, 0)?.and_utc().fixed_offset())
}

/// Moment-style English tokens, including literal brackets and escaped letters.
/// This is used only for explicit commands, never for rendering or indexing.
pub fn moment_format(now: DateTime<FixedOffset>, pattern: &str, fallback: &str) -> String {
    format_weeks(now, pattern, fallback, false)
}

/// `monday_weeks` troca a semana "local" (`gggg`, `ww`, `w`, `e`) da semana que começa no domingo
/// pela semana ISO, de segunda a domingo (o locale pt-BR do Obsidian).
fn format_weeks(
    now: DateTime<FixedOffset>,
    pattern: &str,
    fallback: &str,
    monday_weeks: bool,
) -> String {
    const TOKENS: &[(&str, &str)] = &[
        ("YYYYYY", "extended-year"),
        ("YYYY", "%Y"),
        ("YY", "%y"),
        ("Y", "%Y"),
        ("MMMM", "%B"),
        ("MMM", "%b"),
        ("Mo", "ordinal-month"),
        ("MM", "%m"),
        ("M", "%-m"),
        ("DDDD", "%j"),
        ("DDDo", "ordinal-year"),
        ("DDD", "day-year"),
        ("Do", "ordinal"),
        ("DD", "%d"),
        ("D", "%-d"),
        ("dddd", "%A"),
        ("ddd", "%a"),
        ("dd", "weekday-short"),
        ("do", "ordinal-weekday"),
        ("d", "%w"),
        ("e", "local-weekday"),
        ("HH", "%H"),
        ("H", "%-H"),
        ("hh", "%I"),
        ("h", "%-I"),
        ("kk", "hour-one-padded"),
        ("k", "hour-one"),
        ("mm", "%M"),
        ("m", "%-M"),
        ("ss", "%S"),
        ("s", "%-S"),
        ("ZZ", "%z"),
        ("Z", "%:z"),
        ("zz", "zone-long"),
        ("z", "zone"),
        ("A", "%p"),
        ("a", "%P"),
        ("GGGG", "%G"),
        ("GG", "%g"),
        ("WW", "%V"),
        ("Wo", "ordinal-iso-week"),
        ("W", "iso-week"),
        ("E", "%u"),
        ("gggg", "week-year"),
        ("gg", "short-week-year"),
        ("ww", "week-padded"),
        ("wo", "ordinal-week"),
        ("w", "week"),
        ("Qo", "ordinal-quarter"),
        ("Q", "quarter"),
        ("X", "unix"),
        ("x", "unix-millis"),
        ("LTS", "long-time"),
        ("LT", "short-time"),
        ("LLLL", "long-weekday"),
        ("LLL", "long-datetime"),
        ("LL", "long-date"),
        ("L", "numeric-date"),
        ("llll", "short-weekday"),
        ("lll", "short-datetime"),
        ("ll", "short-date"),
        ("l", "short-numeric-date"),
    ];
    fn ordinal(value: u32) -> String {
        let ending = if (11..=13).contains(&(value % 100)) {
            "th"
        } else {
            match value % 10 {
                1 => "st",
                2 => "nd",
                3 => "rd",
                _ => "th",
            }
        };
        format!("{value}{ending}")
    }
    let mut remaining = if pattern.is_empty() {
        fallback
    } else {
        pattern
    };
    let mut result = String::new();
    let date = now.date_naive();
    let week_start = |year| {
        NaiveDate::from_ymd_opt(year, 1, 1)
            .map(|first| first - Duration::days(first.weekday().num_days_from_sunday().into()))
    };
    let (week_year, week) = if monday_weeks {
        let iso = now.iso_week();
        (iso.year(), iso.week())
    } else {
        let week_year = if week_start(now.year() + 1).is_some_and(|first| date >= first) {
            now.year() + 1
        } else {
            now.year()
        };
        let week =
            week_start(week_year).map_or(1, |first| (date - first).num_days() as u32 / 7 + 1);
        (week_year, week)
    };
    while !remaining.is_empty() {
        if remaining.starts_with('[')
            && let Some(end) = remaining.find(']')
        {
            result.push_str(&remaining[1..end]);
            remaining = &remaining[end + 1..];
            continue;
        }
        if remaining.starts_with('S') {
            let count = remaining
                .bytes()
                .take_while(|byte| *byte == b'S')
                .count()
                .min(9);
            let fraction = format!("{:03}000000", now.timestamp_subsec_millis());
            result.push_str(&fraction[..count]);
            remaining = &remaining[count..];
            continue;
        }
        if let Some(escaped) = remaining.strip_prefix('\\')
            && let Some(character) = escaped.chars().next()
        {
            result.push(character);
            remaining = &escaped[character.len_utf8()..];
            continue;
        }
        if let Some((token, format)) = TOKENS
            .iter()
            .find(|(token, _)| remaining.starts_with(token))
        {
            let value = match *format {
                "extended-year" => format!("{:+07}", now.year()),
                "ordinal-month" => ordinal(now.month()),
                "ordinal" => ordinal(now.day()),
                "ordinal-weekday" => ordinal(now.weekday().num_days_from_sunday()),
                "ordinal-year" => ordinal(now.ordinal()),
                "day-year" => now.ordinal().to_string(),
                "weekday-short" => now.format("%a").to_string()[..2].to_owned(),
                "hour-one" => if now.hour() == 0 { 24 } else { now.hour() }.to_string(),
                "hour-one-padded" => {
                    format!("{:02}", if now.hour() == 0 { 24 } else { now.hour() })
                }
                "iso-week" => now.iso_week().week().to_string(),
                "ordinal-iso-week" => ordinal(now.iso_week().week()),
                "local-weekday" if monday_weeks => now.weekday().num_days_from_monday().to_string(),
                "local-weekday" => now.weekday().num_days_from_sunday().to_string(),
                "week-year" => week_year.to_string(),
                "short-week-year" => format!("{:02}", week_year.rem_euclid(100)),
                "week" => week.to_string(),
                "week-padded" => format!("{week:02}"),
                "ordinal-week" => ordinal(week),
                "ordinal-quarter" => ordinal(now.month0() / 3 + 1),
                "zone" | "zone-long" => String::new(),
                "quarter" => (now.month0() / 3 + 1).to_string(),
                "unix" => now.timestamp().to_string(),
                "unix-millis" => now.timestamp_millis().to_string(),
                "long-time" => moment_format(now, "h:mm:ss A", ""),
                "short-time" => moment_format(now, "h:mm A", ""),
                "long-weekday" => moment_format(now, "dddd, MMMM D, YYYY h:mm A", ""),
                "long-datetime" => moment_format(now, "MMMM D, YYYY h:mm A", ""),
                "long-date" => moment_format(now, "MMMM D, YYYY", ""),
                "numeric-date" => moment_format(now, "MM/DD/YYYY", ""),
                "short-weekday" => moment_format(now, "ddd, MMM D, YYYY h:mm A", ""),
                "short-datetime" => moment_format(now, "MMM D, YYYY h:mm A", ""),
                "short-date" => moment_format(now, "MMM D, YYYY", ""),
                "short-numeric-date" => moment_format(now, "M/D/YYYY", ""),
                format => now.format(format).to_string(),
            };
            result.push_str(&value);
            remaining = &remaining[token.len()..];
        } else {
            let character = remaining.chars().next().unwrap();
            result.push(character);
            remaining = &remaining[character.len_utf8()..];
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn clock() -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339("2026-10-21T13:05:09.123+03:30").unwrap()
    }

    fn with_daily(format: &str) -> Config {
        Config {
            daily: Daily {
                format: format.into(),
                ..Daily::default()
            },
            ..Config::default()
        }
    }

    fn day(year: i32, month: u32, day: u32) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(year, month, day)
    }

    fn at(date: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(&format!("{date}T10:00:00-03:00")).unwrap()
    }

    /// Cofre com este `data.json` do Periodic Notes e um modelo em `Modelos/Periodo.md`.
    fn periodic_vault(data: &str) -> (tempfile::TempDir, Vault) {
        let base = tempfile::tempdir().unwrap();
        fs::create_dir_all(base.path().join(".obsidian/plugins/periodic-notes")).unwrap();
        fs::write(
            base.path()
                .join(".obsidian/plugins/periodic-notes/data.json"),
            data,
        )
        .unwrap();
        fs::create_dir_all(base.path().join("Modelos")).unwrap();
        fs::write(
            base.path().join("Modelos/Periodo.md"),
            "{{title}} {{date:gggg-[W]ww}}",
        )
        .unwrap();
        let vault = Vault::open(base.path()).unwrap();
        (base, vault)
    }

    const PERIODS: [Period; 4] = [
        Period::Weekly,
        Period::Monthly,
        Period::Quarterly,
        Period::Yearly,
    ];

    #[test]
    fn periodicas_usam_os_formatos_padrao_e_a_semana_iso() {
        let (_base, mut vault) = periodic_vault(
            r#"{"weekly":{"enabled":true},"monthly":{"enabled":true,"format":""},
                "quarterly":{"enabled":true},"yearly":{"enabled":true}}"#,
        );
        // 31/12/2024 é terça: já é a semana 1 de 2025, mas ainda dezembro de 2024.
        let names = ["2025-W01.md", "2024-12.md", "2024-Q4.md", "2024.md"];
        for (period, name) in PERIODS.into_iter().zip(names) {
            let path = Config::default()
                .create_periodic(&mut vault, period, at("2024-12-31"))
                .unwrap();
            assert_eq!(path, Path::new(name));
            assert_eq!(fs::read_to_string(vault.root.join(path)).unwrap(), "");
        }
    }

    #[test]
    fn a_semana_periodica_comeca_na_segunda() {
        let (_base, mut vault) = periodic_vault(r#"{"weekly":{"enabled":true}}"#);
        let mut week = |date: &str| -> PathBuf {
            Config::default()
                .create_periodic(&mut vault, Period::Weekly, at(date))
                .unwrap()
        };
        // Domingo ainda é da semana que começou na segunda anterior.
        assert_eq!(week("2025-01-05"), Path::new("2025-W01.md"));
        assert_eq!(week("2025-01-06"), Path::new("2025-W02.md"));
        // O `moment_format` comum continua com a semana que começa no domingo.
        assert_eq!(
            moment_format(at("2025-01-05"), "gggg-[W]ww", ""),
            "2025-W02"
        );
    }

    #[test]
    fn periodica_usa_pasta_modelo_e_nao_regrava_a_existente() {
        let (_base, mut vault) = periodic_vault(
            r#"{"weekly":{"enabled":true,"folder":"Diario/Semanas","template":"Modelos/Periodo"}}"#,
        );
        let path = Config::default()
            .create_periodic(&mut vault, Period::Weekly, at("2024-12-31"))
            .unwrap();
        assert_eq!(path, Path::new("Diario/Semanas/2025-W01.md"));
        let absolute = vault.root.join(&path);
        assert_eq!(
            fs::read_to_string(&absolute).unwrap(),
            "2025-W01 2025-W01",
            "o modelo vê a mesma semana que o nome"
        );
        fs::write(&absolute, "minhas anotações\r\n").unwrap();
        let again = Config::default()
            .create_periodic(&mut vault, Period::Weekly, at("2025-01-02"))
            .unwrap();
        assert_eq!(again, path);
        assert_eq!(
            fs::read(&absolute).unwrap(),
            "minhas anotações\r\n".as_bytes()
        );
    }

    #[test]
    fn periodica_desligada_ou_ausente_avisa_e_nao_cria() {
        let (_base, mut vault) =
            periodic_vault(r#"{"weekly":{"enabled":false},"monthly":{"format":"YYYY-MM"}}"#);
        let notes = vault.notes.len();
        for period in PERIODS {
            let error = Config::default()
                .create_periodic(&mut vault, period, at("2024-12-31"))
                .unwrap_err();
            assert!(error.contains("desligadas"), "{period:?}: {error}");
        }
        assert_eq!(vault.notes.len(), notes);
        // Sem o plugin, o mesmo aviso.
        let base = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(base.path()).unwrap();
        assert!(
            Config::default()
                .create_periodic(&mut vault, Period::Yearly, at("2024-12-31"))
                .is_err()
        );
        assert!(vault.notes.is_empty());
    }

    #[test]
    fn alvo_no_formato_da_diaria_vira_a_data_do_link() {
        let config = with_daily("YYYY-MM-DD");
        assert_eq!(config.daily_date("2026-12-03"), day(2026, 12, 3));
        assert_eq!(config.daily_date("2028-02-29"), day(2028, 2, 29));
        // Alias, âncora e extensão não mudam o nome que o link aponta.
        assert_eq!(config.daily_date("2026-12-03|Hoje"), day(2026, 12, 3));
        assert_eq!(config.daily_date("2026-12-03#Tarefas"), day(2026, 12, 3));
        assert_eq!(config.daily_date("2026-12-03.md"), day(2026, 12, 3));
    }

    #[test]
    fn alvo_que_nao_e_essa_data_no_formato_fica_de_fora() {
        let config = with_daily("YYYY-MM-DD");
        for target in [
            "2026-13-45",
            "2026-02-30",
            "2026-1-3",
            "2026-12-3",
            "3-12-2026",
            "Reunião",
            "Diario/2026-12-03",
            "2026-12-03 Reunião",
            "2026-12-03/",
            "",
        ] {
            assert_eq!(config.daily_date(target), None, "{target:?} não é a diária");
        }
    }

    #[test]
    fn formato_vazio_ou_sem_dia_mes_ano_nao_liga() {
        assert_eq!(with_daily("   ").daily_date("2026-12-03"), None);
        assert_eq!(with_daily("YYYY-MM").daily_date("2026-12"), None);
        assert_eq!(
            with_daily("dddd YYYY-MM-DD").daily_date("Thursday 2026-12-03"),
            None
        );
        assert_eq!(
            with_daily("YYYY-MMMM-DD").daily_date("2026-December-03"),
            None
        );
        assert_eq!(
            with_daily("YYYY-MM-DDTHH").daily_date("2026-12-03T13"),
            None
        );
    }

    #[test]
    fn formatos_com_barras_colchetes_e_ano_curto() {
        assert_eq!(
            with_daily("YYYY/MM/DD").daily_date("2026/12/03"),
            day(2026, 12, 3)
        );
        assert_eq!(
            with_daily("[Diário] D-M-YYYY").daily_date("Diário 3-12-2026"),
            day(2026, 12, 3)
        );
        assert_eq!(
            with_daily("DD.MM.YY").daily_date("03.12.26"),
            day(2026, 12, 3)
        );
    }

    #[test]
    fn data_do_link_vira_o_relogio_da_diaria_e_o_modelo_a_recebe() {
        let config = Config {
            templates: Templates {
                date_format: "DD/MM/YYYY".into(),
                ..Templates::default()
            },
            ..with_daily("YYYY-MM-DD")
        };
        let date = config.daily_date("2026-12-03").unwrap();
        let now = on_date(clock(), date).unwrap();
        assert_eq!(Some(now.date_naive()), day(2026, 12, 3));
        assert_eq!(
            now.format("%H:%M").to_string(),
            "13:05",
            "a hora do relógio fica"
        );
        assert_eq!(
            config.expand("{{date}}|{{title}}|{{time}}", "2026-12-03", now),
            "03/12/2026|2026-12-03|13:05"
        );
    }

    /// Marca o cofre como tendo as notas diárias configuradas (o arquivo que o Obsidian grava).
    fn configured(root: &Path) {
        fs::create_dir_all(root.join(".obsidian")).unwrap();
        fs::write(root.join(".obsidian/daily-notes.json"), "{}").unwrap();
    }

    #[test]
    fn criar_a_diaria_do_link_grava_a_data_do_link_no_nome_e_no_modelo() {
        let base = tempfile::tempdir().unwrap();
        configured(base.path());
        fs::create_dir_all(base.path().join("Diario")).unwrap();
        fs::create_dir_all(base.path().join("Modelos")).unwrap();
        fs::write(
            base.path().join("Modelos/Modelo.md"),
            "{{date}} {{title}} {{time}}",
        )
        .unwrap();
        let mut vault = Vault::open(base.path()).unwrap();
        let config = Config {
            daily: Daily {
                folder: "Diario".into(),
                format: "YYYY-MM-DD".into(),
                template: "Modelos/Modelo".into(),
            },
            ..Config::default()
        };
        let date = config.daily_link_date(&vault, "2026-12-03").unwrap();
        let now = on_date(clock(), date).unwrap();
        let path = config.create_daily(&mut vault, now).unwrap();
        assert_eq!(path, Path::new("Diario/2026-12-03.md"));
        assert_eq!(
            fs::read_to_string(base.path().join(&path)).unwrap(),
            "2026-12-03 2026-12-03 13:05"
        );
    }

    #[test]
    fn pasta_ausente_ou_nota_com_o_mesmo_nome_nao_viram_link_de_diaria() {
        let base = tempfile::tempdir().unwrap();
        fs::create_dir_all(base.path().join("Arquivo")).unwrap();
        fs::write(base.path().join("Arquivo/2026-12-03.md"), "# Antiga\n").unwrap();
        configured(base.path());
        let vault = Vault::open(base.path()).unwrap();
        let with_folder = |folder: &str| Config {
            daily: Daily {
                folder: folder.into(),
                ..Daily::default()
            },
            ..Config::default()
        };
        assert_eq!(
            with_folder("Diario").daily_link_date(&vault, "2026-12-03"),
            None,
            "a pasta das diárias não existe"
        );
        assert_eq!(
            with_folder("Arquivo").daily_link_date(&vault, "2026-12-03"),
            None,
            "a nota já existe nesta pasta"
        );
        assert_eq!(
            with_folder("").daily_link_date(&vault, "2026-12-03"),
            None,
            "a nota já existe em outra pasta"
        );
        assert_eq!(
            with_folder("").daily_link_date(&vault, "2026-11-30"),
            day(2026, 11, 30),
            "na raiz, sem nota com esse nome, o link vira diária"
        );
    }

    #[test]
    fn sem_daily_notes_json_o_link_nao_vira_diaria() {
        let base = tempfile::tempdir().unwrap();
        let config = Config::default();
        let vault = Vault::open(base.path()).unwrap();
        assert_eq!(
            config.daily_link_date(&vault, "2026-12-03"),
            None,
            "o cofre não tem as notas diárias configuradas"
        );
        fs::create_dir_all(base.path().join(".obsidian")).unwrap();
        fs::write(base.path().join(".obsidian/daily-notes.json"), "não é json").unwrap();
        assert_eq!(
            config.daily_link_date(&vault, "2026-12-03"),
            None,
            "um daily-notes.json ilegível não conta como configurado"
        );
        fs::write(base.path().join(".obsidian/daily-notes.json"), "{}").unwrap();
        assert_eq!(
            config.daily_link_date(&vault, "2026-12-03"),
            day(2026, 12, 3),
            "com o arquivo, o formato padrão e a raiz valem"
        );
    }
}
