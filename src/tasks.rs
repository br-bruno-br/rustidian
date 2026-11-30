//! Tarefas com data (item 17): lê o formato do plugin Tasks do Obsidian (`- [ ] Pagar 📅 2026-12-03`)
//! e agrupa as abertas em atrasadas, de hoje e dos próximos 7 dias. O arquivo não muda de formato:
//! aqui só se lê. "Hoje" vem sempre de fora, para os testes não dependerem do relógio.
use chrono::NaiveDate;
use pulldown_cmark::{Event, Options, Parser};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

/// Uma tarefa de nota que tem ao menos uma data (📅 vencimento, ⏳ agendada, 🛫 início).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatedTask {
    /// A nota, relativa ao cofre.
    pub path: PathBuf,
    /// Qual marcador de tarefa da nota é este (o mesmo `ordinal` de `editor::toggle_task`).
    pub ordinal: usize,
    /// A linha da tarefa na nota, a partir de 1.
    pub line: usize,
    /// O texto da tarefa, sem os emojis de data nem as datas.
    pub text: String,
    pub due: Option<NaiveDate>,
    pub scheduled: Option<NaiveDate>,
    pub start: Option<NaiveDate>,
    pub done: bool,
}

impl DatedTask {
    /// A data que decide o grupo: o vencimento, ou a agendada quando não há vencimento. A data de
    /// início só diz quando a tarefa pode começar, não quando vence.
    pub fn date(&self) -> Option<NaiveDate> {
        self.due.or(self.scheduled)
    }
}

/// As tarefas abertas com data, por grupo, cada grupo em ordem de data.
#[derive(Debug, Default)]
pub struct Groups<'a> {
    pub overdue: Vec<&'a DatedTask>,
    pub today: Vec<&'a DatedTask>,
    pub week: Vec<&'a DatedTask>,
}

/// As tarefas datadas de uma nota (abertas e feitas). Tarefas em bloco de código, ou sem data
/// válida, ficam de fora.
pub fn parse_note(path: &Path, text: &str) -> Vec<DatedTask> {
    // O caso comum: nota sem nenhum emoji de data. Nem chega a interpretar o Markdown.
    if !text.contains(['📅', '⏳', '🛫']) {
        return Vec::new();
    }
    // Os mesmos marcadores, na mesma ordem, que `editor::toggle_task` conta: o `ordinal` daqui
    // serve a ela.
    let body = crate::metadata::frontmatter(text)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    let mut found = Vec::new();
    let (mut counted_to, mut line) = (0, 1);
    for (ordinal, (range, done)) in Parser::new_ext(&text[body..], Options::ENABLE_TASKLISTS)
        .into_offset_iter()
        .filter_map(|(event, range)| match event {
            Event::TaskListMarker(done) => Some((range, done)),
            _ => None,
        })
        .enumerate()
    {
        let after = body + range.end;
        let end = text[after..].find('\n').map_or(text.len(), |at| after + at);
        let Some(dates) = scan_dates(text[after..end].trim_end_matches('\r')) else {
            continue;
        };
        let at = body + range.start;
        line += text[counted_to..at]
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count();
        counted_to = at;
        found.push(DatedTask {
            path: path.to_owned(),
            ordinal,
            line,
            text: dates.text,
            due: dates.due,
            scheduled: dates.scheduled,
            start: dates.start,
            done,
        });
    }
    found
}

/// O que sobra de uma linha de tarefa depois de tirar os emojis de data e as datas.
struct Scanned {
    text: String,
    due: Option<NaiveDate>,
    scheduled: Option<NaiveDate>,
    start: Option<NaiveDate>,
}

/// Lê as datas da linha (depois do `[ ]`). `None` se ela não tem nenhuma data de vencimento,
/// agendada ou de início. Emoji sem data válida depois fica no texto.
fn scan_dates(line: &str) -> Option<Scanned> {
    let mut out = Scanned {
        text: String::with_capacity(line.len()),
        due: None,
        scheduled: None,
        start: None,
    };
    let mut at = 0;
    while let Some(ch) = line[at..].chars().next() {
        let kind = match ch {
            '📅' | '⏳' | '🛫' | '✅' | '➕' | '❌' => Some(ch),
            _ => None,
        };
        if let Some(kind) = kind {
            let mut from = at + ch.len_utf8();
            // O emoji pode vir com o seletor de variação (U+FE0F).
            if line[from..].starts_with('\u{fe0f}') {
                from += '\u{fe0f}'.len_utf8();
            }
            from = line.len() - line[from..].trim_start_matches([' ', '\t']).len();
            if let Some(date) = date_at(line, from) {
                match kind {
                    '📅' => out.due = out.due.or(Some(date)),
                    '⏳' => out.scheduled = out.scheduled.or(Some(date)),
                    '🛫' => out.start = out.start.or(Some(date)),
                    _ => {}
                }
                out.text.push(' ');
                at = from + 10;
                continue;
            }
        }
        out.text.push(ch);
        at += ch.len_utf8();
    }
    if out.due.is_none() && out.scheduled.is_none() && out.start.is_none() {
        return None;
    }
    let mut words: Vec<&str> = out.text.split_whitespace().collect();
    // O id de bloco do Obsidian (`^conta`) no fim da linha não é do texto.
    if words.last().is_some_and(|word| {
        word.len() > 1
            && word.starts_with('^')
            && word[1..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
    }) {
        words.pop();
    }
    out.text = words.join(" ");
    Some(out)
}

/// Os 10 bytes de `AAAA-MM-DD` em `at`, se formam uma data de verdade e não são só o começo de
/// um número maior.
fn date_at(line: &str, at: usize) -> Option<NaiveDate> {
    let text = line.get(at..at + 10)?;
    let bytes = text.as_bytes();
    let shaped = bytes.iter().enumerate().all(|(index, byte)| match index {
        4 | 7 => *byte == b'-',
        _ => byte.is_ascii_digit(),
    });
    if !shaped || line[at + 10..].starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    NaiveDate::from_ymd_opt(
        text[..4].parse().ok()?,
        text[5..7].parse().ok()?,
        text[8..].parse().ok()?,
    )
}

/// A tarefa datada de `ordinal` na nota, se ainda existe com esse número.
pub fn find(path: &Path, text: &str, ordinal: usize) -> Option<DatedTask> {
    parse_note(path, text)
        .into_iter()
        .find(|task| task.ordinal == ordinal)
}

/// Separa as tarefas abertas em atrasadas (antes de `today`), de hoje e dos 7 dias seguintes.
pub fn group<'a>(tasks: impl IntoIterator<Item = &'a DatedTask>, today: NaiveDate) -> Groups<'a> {
    let mut groups = Groups::default();
    for task in tasks {
        let Some(date) = task.date().filter(|_| !task.done) else {
            continue;
        };
        if date < today {
            groups.overdue.push(task);
        } else if date == today {
            groups.today.push(task);
        } else if (date - today).num_days() <= 7 {
            groups.week.push(task);
        }
    }
    for list in [&mut groups.overdue, &mut groups.today, &mut groups.week] {
        list.sort_by(|a, b| (a.date(), &a.path, a.line).cmp(&(b.date(), &b.path, b.line)));
    }
    groups
}

/// A frase do aviso: "3 tarefas para hoje, 1 atrasada". `None` quando não há o que avisar.
pub fn summary(today: usize, overdue: usize) -> Option<String> {
    let for_today = (today > 0).then(|| {
        format!(
            "{today} {} para hoje",
            if today == 1 { "tarefa" } else { "tarefas" }
        )
    });
    let late = |word: &str| {
        let plural = overdue != 1;
        format!(
            "{overdue} {}{} {word}{}",
            "tarefa",
            if plural { "s" } else { "" },
            if plural { "s" } else { "" }
        )
    };
    match (for_today, overdue) {
        (None, 0) => None,
        (Some(today), 0) => Some(today),
        (Some(today), overdue) => Some(format!(
            "{today}, {overdue} atrasada{}",
            if overdue == 1 { "" } else { "s" }
        )),
        (None, _) => Some(late("atrasada")),
    }
}

/// As tarefas datadas do cofre, por nota. Refeito na abertura do cofre e nas notas que mudam; nunca
/// a cada quadro.
#[derive(Default)]
pub struct Index {
    by_note: HashMap<PathBuf, Vec<DatedTask>>,
}

impl Index {
    /// Reconstrói tudo a partir de (caminho, texto) de cada nota.
    pub fn rebuild<'a>(&mut self, notes: impl IntoIterator<Item = (&'a Path, &'a str)>) {
        self.by_note.clear();
        for (path, text) in notes {
            self.update(path, text);
        }
    }

    /// Relê uma nota (o texto atual dela).
    pub fn update(&mut self, path: &Path, text: &str) {
        let tasks = parse_note(path, text);
        if tasks.is_empty() {
            self.by_note.remove(path);
        } else {
            self.by_note.insert(path.to_owned(), tasks);
        }
    }

    pub fn remove(&mut self, path: &Path) {
        self.by_note.remove(path);
    }

    pub fn all(&self) -> impl Iterator<Item = &DatedTask> {
        self.by_note.values().flatten()
    }

    /// Quantas tarefas abertas vencem hoje e quantas estão atrasadas.
    pub fn counts(&self, today: NaiveDate) -> (usize, usize) {
        let groups = group(self.all(), today);
        (groups.today.len(), groups.overdue.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn parse(text: &str) -> Vec<DatedTask> {
        parse_note(Path::new("Nota.md"), text)
    }

    #[test]
    fn le_o_vencimento_depois_do_emoji_e_tira_emoji_e_data_do_texto() {
        let tasks = parse("- [ ] Pagar a conta 📅 2026-12-03\n");
        assert_eq!(tasks.len(), 1);
        let task = &tasks[0];
        assert_eq!(task.due, Some(day(2026, 12, 3)));
        assert_eq!(task.text, "Pagar a conta");
        assert_eq!(task.line, 1);
        assert_eq!(task.ordinal, 0);
        assert!(!task.done);
    }

    #[test]
    fn a_data_pode_estar_em_varios_lugares_da_linha() {
        for line in [
            "- [ ] 📅 2026-12-03 Pagar a conta",
            "- [ ] Pagar 📅 2026-12-03 a conta",
            "- [ ] Pagar a conta 📅2026-12-03",
            "- [ ] Pagar a conta 📅  2026-12-03   ",
            "- [ ] Pagar a conta 📅\u{fe0f} 2026-12-03",
        ] {
            let tasks = parse(&format!("{line}\n"));
            assert_eq!(tasks.len(), 1, "{line:?}");
            assert_eq!(tasks[0].due, Some(day(2026, 12, 3)), "{line:?}");
            assert!(
                tasks[0].text.contains("Pagar") && !tasks[0].text.contains('📅'),
                "{line:?} -> {:?}",
                tasks[0].text
            );
            assert!(!tasks[0].text.contains("2026"), "{line:?}");
        }
        assert_eq!(
            parse("- [ ] Pagar 📅 2026-12-03 a conta\n")[0].text,
            "Pagar a conta"
        );
    }

    #[test]
    fn le_agendada_inicio_e_data_de_conclusao_sem_deixar_no_texto() {
        let tasks =
            parse("- [x] Entregar 🛫 2026-11-20 ⏳ 2026-11-25 📅 2026-12-01 ✅ 2026-11-30\n");
        let task = &tasks[0];
        assert_eq!(task.start, Some(day(2026, 11, 20)));
        assert_eq!(task.scheduled, Some(day(2026, 11, 25)));
        assert_eq!(task.due, Some(day(2026, 12, 1)));
        assert!(task.done);
        assert_eq!(task.text, "Entregar");
        // Sem vencimento, a agendada decide o grupo.
        let only = &parse("- [ ] Ver ⏳ 2026-12-05\n")[0];
        assert_eq!(only.date(), Some(day(2026, 12, 5)));
        // A data de início sozinha não vence nada.
        assert!(parse("- [ ] Ver 🛫 2026-12-05\n")[0].date().is_none());
    }

    #[test]
    fn data_invalida_ou_ausente_nao_vira_tarefa_datada() {
        for line in [
            "- [ ] Pagar 📅 2026-13-45",
            "- [ ] Pagar 📅 2026-02-30",
            "- [ ] Pagar 📅 amanhã",
            "- [ ] Pagar 📅 2026-12-3",
            "- [ ] Pagar 📅",
            "- [ ] Pagar sem data",
            "- [ ] Pagar 2026-12-03",
        ] {
            let tasks = parse(&format!("{line}\n"));
            assert!(
                tasks.iter().all(|task| task.date().is_none()),
                "{line:?}: {tasks:?}"
            );
        }
    }

    #[test]
    fn tarefa_feita_e_lida_mas_marcada_como_feita_e_fora_dos_grupos() {
        let tasks = parse("- [x] Paga 📅 2026-12-01 ✅ 2026-12-01\n- [X] Outra 📅 2026-12-01\n");
        assert_eq!(tasks.len(), 2);
        assert!(tasks.iter().all(|task| task.done));
        let groups = group(&tasks, day(2026, 12, 3));
        assert!(groups.overdue.is_empty() && groups.today.is_empty() && groups.week.is_empty());
    }

    #[test]
    fn ignora_tarefa_em_bloco_de_codigo_e_a_do_front_matter() {
        let text = "---\nnota: \"- [ ] No front 📅 2026-12-03\"\n---\n\n- [ ] Real 📅 2026-12-03\n\n```md\n- [ ] No código 📅 2026-12-03\n```\n\n    - [ ] Recuada 📅 2026-12-03\n";
        let tasks = parse(text);
        assert_eq!(tasks.len(), 1, "{tasks:?}");
        assert_eq!(tasks[0].text, "Real");
        assert_eq!(tasks[0].line, 5);
    }

    #[test]
    fn o_ordinal_conta_toda_tarefa_da_nota_e_serve_ao_toggle_task() {
        let text = "- [ ] Sem data\n- [x] Feita\n- [ ] Com data 📅 2026-12-03\n> - [ ] Na citação 📅 2026-12-04\n";
        let tasks = parse(text);
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].ordinal, 2);
        assert_eq!(tasks[0].line, 3);
        assert_eq!(tasks[1].ordinal, 3);
        assert_eq!(tasks[1].line, 4);
        assert_eq!(tasks[1].text, "Na citação");
        let mut edited = text.to_owned();
        assert!(crate::editor::toggle_task(&mut edited, tasks[0].ordinal));
        assert_eq!(
            edited,
            "- [ ] Sem data\n- [x] Feita\n- [x] Com data 📅 2026-12-03\n> - [ ] Na citação 📅 2026-12-04\n"
        );
    }

    #[test]
    fn linha_com_crlf_e_id_de_bloco_ficam_limpas() {
        let tasks = parse("- [ ] Pagar 📅 2026-12-03 ^conta\r\n- [ ] Ligar 📅 2026-12-04\r\n");
        assert_eq!(tasks[0].text, "Pagar");
        assert_eq!(tasks[1].text, "Ligar");
        assert_eq!(tasks[1].line, 2);
    }

    #[test]
    fn agrupa_atrasadas_hoje_e_proximos_sete_dias_em_ordem() {
        let text = "\
- [ ] A 📅 2026-11-30
- [ ] B 📅 2026-12-03
- [ ] C 📅 2026-12-04
- [ ] D 📅 2026-12-10
- [ ] E 📅 2026-12-11
- [ ] F ⏳ 2026-12-02
- [ ] G 📅 2026-12-03
- [ ] H 📅 2026-10-01
";
        let tasks = parse(text);
        let groups = group(&tasks, day(2026, 12, 3));
        let names = |list: &[&DatedTask]| -> Vec<String> {
            list.iter().map(|task| task.text.clone()).collect()
        };
        assert_eq!(names(&groups.overdue), ["H", "A", "F"]);
        assert_eq!(names(&groups.today), ["B", "G"]);
        assert_eq!(names(&groups.week), ["C", "D"]);
    }

    #[test]
    fn o_indice_refaz_uma_nota_e_conta_hoje_e_atrasadas() {
        let mut index = Index::default();
        index.rebuild([
            (
                Path::new("a.md"),
                "- [ ] Um 📅 2026-12-03\n- [ ] Dois 📅 2026-12-01\n",
            ),
            (
                Path::new("b.md"),
                "- [ ] Três 📅 2026-12-03\nsem tarefa de novo\n",
            ),
            (Path::new("c.md"), "- [ ] Sem emoji\n"),
        ]);
        assert_eq!(index.counts(day(2026, 12, 3)), (2, 1));
        index.update(
            Path::new("a.md"),
            "- [x] Um 📅 2026-12-03\n- [ ] Dois 📅 2026-12-01\n",
        );
        assert_eq!(index.counts(day(2026, 12, 3)), (1, 1));
        index.remove(Path::new("b.md"));
        assert_eq!(index.counts(day(2026, 12, 3)), (0, 1));
    }

    #[test]
    fn a_frase_do_aviso_acerta_singular_e_plural() {
        assert_eq!(
            summary(3, 1).as_deref(),
            Some("3 tarefas para hoje, 1 atrasada")
        );
        assert_eq!(
            summary(1, 2).as_deref(),
            Some("1 tarefa para hoje, 2 atrasadas")
        );
        assert_eq!(summary(2, 0).as_deref(), Some("2 tarefas para hoje"));
        assert_eq!(summary(1, 0).as_deref(), Some("1 tarefa para hoje"));
        assert_eq!(summary(0, 1).as_deref(), Some("1 tarefa atrasada"));
        assert_eq!(summary(0, 4).as_deref(), Some("4 tarefas atrasadas"));
        assert_eq!(summary(0, 0), None);
    }
}
