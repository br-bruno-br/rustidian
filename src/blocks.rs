//! Colunas, comentários e cartões de link (docs/bruno/PLANO-BLOCOS.md). A nota continua um `.md`
//! comum. Aqui só há funções puras: a Leitura, o editor e a exportação perguntam a elas onde está
//! cada bloco.
use crate::{callouts::Callout, editor::Markdown};
use chrono::{Datelike, NaiveDate};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use std::{borrow::Cow, ops::Range, path::Path};

/// O identificador do callout que põe os filhos em colunas.
pub const MULTI_COLUMN: &str = "multi-column";
/// A coluna menos larga que isto passa para a linha de baixo.
pub const MIN_COLUMN: f32 = 180.0;

/// As marcas que seguram o lugar de um comentário escondido no texto que a Leitura analisa. São de
/// uma área de uso privado que fontes de ícones não usam.
const OPEN: char = '\u{10FE00}';
const CLOSE: char = '\u{10FE01}';

/// Sem fórmulas: um `$…$` recusado (preço) esconderia o código e o link que há dentro dele. As
/// fórmulas de verdade saem de [`formulas`], numa segunda passada.
fn options() -> Options {
    Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
}

fn formulas(source: &str) -> Vec<crate::math::Span> {
    if !source.contains('$') {
        return Vec::new();
    }
    Parser::new_ext(source, options() | Options::ENABLE_MATH)
        .into_offset_iter()
        .filter_map(|(event, range)| crate::math::span(source, &event, range))
        .collect()
}

/// Onde o corpo começa: depois das propriedades, também das que o YAML recusou.
fn body_start(text: &str) -> usize {
    match crate::metadata::frontmatter(text) {
        Ok(found) => found.map_or(0, |properties| properties.range.end),
        Err(_) => crate::editor::broken_properties_end(text),
    }
}

/// O que há no corpo e não pode ser partido por um comentário nem por uma marca.
#[derive(Default)]
struct Regions {
    /// Blocos de código.
    code_blocks: Vec<Range<usize>>,
    /// Código na linha e fórmulas.
    inline: Vec<Range<usize>>,
    /// Links e imagens inteiros, com o trecho do destino de cada um.
    links: Vec<(Range<usize>, Range<usize>)>,
    html: Vec<Range<usize>>,
    wiki: Vec<Range<usize>>,
    /// Definições de link: `[r]: https://…`.
    definitions: Vec<Range<usize>>,
    tables: Vec<Range<usize>>,
}

fn regions(text: &str) -> Regions {
    let body = body_start(text);
    let source = &text[body..];
    let mut found = Regions::default();
    let parser = Parser::new_ext(source, options());
    for (_, definition) in parser.reference_definitions().iter() {
        let span = &definition.span;
        found.definitions.push(body + span.start..body + span.end);
    }
    for (event, range) in parser.into_offset_iter() {
        let shifted = body + range.start..body + range.end;
        match event {
            Event::Code(_) => found.inline.push(shifted),
            Event::Start(Tag::CodeBlock(_)) => found.code_blocks.push(shifted),
            // Na imagem, o texto alternativo também é texto: nada nele é comentário.
            Event::Start(Tag::Image { .. }) => found.links.push((shifted.clone(), shifted)),
            Event::Start(Tag::Link { .. }) => {
                let raw = &source[range];
                let destination = match raw.rfind("](") {
                    Some(at) => shifted.start + at..shifted.end,
                    None if raw.starts_with('<') => shifted.clone(),
                    None => shifted.end..shifted.end,
                };
                found.links.push((shifted, destination));
            }
            Event::Html(_) | Event::InlineHtml(_) => found.html.push(shifted),
            Event::Start(Tag::Table(_)) => found.tables.push(shifted),
            _ => {}
        }
    }
    let maths = formulas(source);
    found.inline.extend(
        maths
            .iter()
            .map(|math| body + math.range.start..body + math.range.end),
    );
    if source.contains("[[") {
        found.wiki = crate::vault::wiki_spans_outside(source, &maths)
            .into_iter()
            .map(|(range, _)| body + range.start..body + range.end)
            .collect();
    }
    found
}

fn escaped(text: &str, at: usize) -> bool {
    text.as_bytes()[..at]
        .iter()
        .rev()
        .take_while(|byte| **byte == b'\\')
        .count()
        % 2
        == 1
}

/// Se `at` cai numa das faixas, em ordem e sem se cruzarem.
pub fn covers(ranges: &[Range<usize>], at: usize) -> bool {
    let next = ranges.partition_point(|range| range.end <= at);
    ranges.get(next).is_some_and(|range| range.start <= at)
}

/// Se `range` toca uma das faixas, em ordem e sem se cruzarem.
fn touches(ranges: &[Range<usize>], range: &Range<usize>) -> bool {
    let next = ranges.partition_point(|other| other.end <= range.start);
    ranges
        .get(next)
        .is_some_and(|other| other.start < range.end)
}

/// Os `%%…%%` da nota, na ordem, com as duas marcas. Um `%%` sem par não entra: continua texto.
/// Dentro de código, de fórmula, das propriedades, de HTML e de um endereço que o Markdown
/// delimita (`](…)`, `<…>` e `[r]: …`) o `%%` é texto. Endereço solto não protege: o `%%` ali
/// abre e fecha como em qualquer texto. Sem par, fica visível.
pub fn comment_ranges(text: &str) -> Vec<Range<usize>> {
    if !text.contains("%%") {
        return Vec::new();
    }
    let found = regions(text);
    let mut protected: Vec<Range<usize>> = found
        .code_blocks
        .into_iter()
        .chain(found.inline)
        .chain(found.links.into_iter().map(|(_, destination)| destination))
        .chain(found.wiki)
        .chain(found.html)
        .chain(found.definitions)
        .filter(|range| !range.is_empty())
        .collect();
    protected.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in protected {
        match merged.last_mut().filter(|last| last.end >= range.start) {
            Some(last) => last.end = last.end.max(range.end),
            None => merged.push(range),
        }
    }
    let inside = |at: usize| covers(&merged, at);
    let body = body_start(text);
    let mut ranges = Vec::new();
    let mut open = None;
    let mut from = body;
    while let Some(found) = text[from..].find("%%") {
        let at = from + found;
        if escaped(text, at) || inside(at) || inside(at + 1) {
            from = at + 1;
            continue;
        }
        match open.take() {
            None => open = Some(at),
            Some(start) => ranges.push(start..at + 2),
        }
        from = at + 2;
    }
    ranges
}

/// Um comentário preso a um trecho: `==trecho==%%[Autor ]AAAA-MM-DD: texto%%`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// O trecho com os dois `==`.
    pub highlight: Range<usize>,
    /// O `%%…%%`.
    pub comment: Range<usize>,
    pub author: String,
    pub date: NaiveDate,
    pub text: String,
    /// `==trecho==%%…%%` como estava, para conferir antes de gravar.
    snapshot: String,
}

impl Note {
    /// As mesmas posições num texto em que este começa em `offset`.
    pub fn shifted(mut self, offset: usize) -> Self {
        self.highlight = self.highlight.start + offset..self.highlight.end + offset;
        self.comment = self.comment.start + offset..self.comment.end + offset;
        self
    }

    /// DD/MM, com o ano quando não é o atual.
    pub fn shown_date(&self, current_year: i32) -> String {
        if self.date.year() == current_year {
            self.date.format("%d/%m").to_string()
        } else {
            self.date.format("%d/%m/%Y").to_string()
        }
    }
}

/// `AAAA-MM-DD: ` no começo de `text`: a data, ou `Err` quando tem a forma mas não existe.
fn date_prefix(text: &str) -> Option<Result<NaiveDate, ()>> {
    let bytes = text.as_bytes();
    if bytes.len() < 12 || &bytes[10..12] != b": " {
        return None;
    }
    let shape = bytes[..10].iter().enumerate().all(|(index, byte)| {
        if matches!(index, 4 | 7) {
            *byte == b'-'
        } else {
            byte.is_ascii_digit()
        }
    });
    if !shape {
        return None;
    }
    let number = |range: Range<usize>| text[range].parse::<u32>().unwrap_or(0);
    Some(NaiveDate::from_ymd_opt(number(0..4) as i32, number(5..7), number(8..10)).ok_or(()))
}

/// O miolo de um comentário de trecho: autor (pode ser vazio), data e texto.
fn annotation(inner: &str) -> Option<(String, NaiveDate, String)> {
    if inner.contains(['\n', '\r']) || inner.starts_with(char::is_whitespace) {
        return None;
    }
    for (at, _) in inner.char_indices() {
        if at != 0 && !inner[..at].ends_with(' ') {
            continue;
        }
        let Some(date) = date_prefix(&inner[at..]) else {
            continue;
        };
        let date = date.ok()?;
        let message = inner[at + 12..].trim();
        if message.is_empty() {
            return None;
        }
        return Some((inner[..at].trim_end().to_owned(), date, message.to_owned()));
    }
    None
}

/// O texto com o miolo dos comentários trocado por `x`, byte a byte: um `==` escrito dentro de um
/// comentário não abre nem fecha destaque nenhum.
fn masked(text: &str, comments: &[Range<usize>]) -> String {
    let mut bytes = text.as_bytes().to_vec();
    for range in comments {
        for byte in &mut bytes[range.start + 2..range.end - 2] {
            if !matches!(*byte, b'\n' | b'\r') {
                *byte = b'x';
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_owned())
}

fn notes_among(text: &str, comments: &[Range<usize>]) -> Vec<Note> {
    let candidates: Vec<_> = comments
        .iter()
        .filter(|range| text[..range.start].ends_with("=="))
        .filter_map(|range| {
            annotation(&text[range.start + 2..range.end - 2]).map(|found| (range.clone(), found))
        })
        .collect();
    if candidates.is_empty() {
        return Vec::new();
    }
    let highlights: std::collections::HashMap<usize, Range<usize>> =
        Markdown::parse(&masked(text, comments))
            .highlights
            .into_iter()
            .map(|highlight| (highlight.end, highlight))
            .collect();
    candidates
        .into_iter()
        .filter_map(|(comment, (author, date, message))| {
            let highlight = highlights.get(&comment.start)?.clone();
            let snapshot = text[highlight.start..comment.end].to_owned();
            Some(Note {
                highlight,
                comment,
                author,
                date,
                text: message,
                snapshot,
            })
        })
        .collect()
}

/// Os comentários presos a trechos, na ordem da nota (o número de cada um é a posição mais 1).
pub fn notes(text: &str) -> Vec<Note> {
    notes_among(text, &comment_ranges(text))
}

/// O comentário do trecho ou do `%%…%%` em que o byte `at` está.
pub fn note_at(text: &str, at: usize) -> Option<Note> {
    notes(text)
        .into_iter()
        // O fim fica de fora: ali começa o que vem depois, talvez outro comentário.
        .find(|note| note.highlight.start <= at && at < note.comment.end)
}

/// Apaga o comentário e tira o `==` do trecho. `false` (e o texto intacto) se o que está naquela
/// posição já não é o mesmo.
pub fn resolve(text: &mut String, note: &Note) -> bool {
    let range = note.highlight.start..note.comment.end;
    if text.get(range.clone()) != Some(note.snapshot.as_str()) {
        return false;
    }
    let trecho = text[note.highlight.start + 2..note.highlight.end - 2].to_owned();
    text.replace_range(range, &trecho);
    true
}

/// "Resolver comentário" no byte `at` da nota em `path`. Um desenho do Excalidraw usa `%%` na
/// estrutura: nele nada muda.
pub fn resolve_at(path: &Path, text: &mut String, at: usize) -> Option<Note> {
    if crate::excalidraw::e_desenho(path, text) {
        return None;
    }
    note_at(text, at).filter(|note| resolve(text, note))
}

fn sentinel(index: usize) -> String {
    format!("{OPEN}{index}{CLOSE}")
}

/// Um trecho do texto que a Leitura analisa.
#[derive(Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    Text(&'a str),
    /// O lugar do item `0..` (um comentário de trecho, ou um comentário mostrado como está).
    Mark(usize),
}

/// Parte `text` nas marcas postas por [`hide_comments`] e [`mark_comments`].
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut result = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(OPEN) {
        let after = &rest[at + OPEN.len_utf8()..];
        let mark = after
            .find(CLOSE)
            .and_then(|end| Some((after[..end].parse::<usize>().ok()?, end)));
        let Some((index, end)) = mark else {
            break;
        };
        if at > 0 {
            result.push(Piece::Text(&rest[..at]));
        }
        result.push(Piece::Mark(index));
        rest = &after[end + CLOSE.len_utf8()..];
    }
    if !rest.is_empty() {
        result.push(Piece::Text(rest));
    }
    result
}

/// O texto sem as marcas (para um título, ou para o renderizador reserva).
pub fn without_marks(text: &str) -> Cow<'_, str> {
    if !text.contains(OPEN) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(
        pieces(text)
            .into_iter()
            .filter_map(|piece| match piece {
                Piece::Text(text) => Some(text),
                Piece::Mark(_) => None,
            })
            .collect(),
    )
}

/// O texto sem os comentários, com uma marca no lugar de cada comentário de trecho.
pub struct Hidden {
    pub text: String,
    pub notes: Vec<Note>,
}

/// Esconde os comentários. `None` se não há o que esconder. Uma linha que só tinha comentário sai
/// inteira; `numbered = false` não deixa marca nenhuma (exportação).
pub fn hide_comments(text: &str, numbered: bool) -> Option<Hidden> {
    let comments = comment_ranges(text);
    if comments.is_empty() {
        return None;
    }
    let mut notes = if numbered {
        notes_among(text, &comments)
    } else {
        Vec::new()
    };
    // No cabeçalho de um callout não cabe cartão: o comentário some como qualquer outro.
    let (mut line, mut scanned) = (0, 0);
    notes.retain(|note| {
        if let Some(index) = text[scanned..note.highlight.start].rfind('\n') {
            line = scanned + index + 1;
        }
        scanned = note.highlight.start;
        !callout_header(&text[line..note.highlight.start])
    });
    let mut out = String::with_capacity(text.len());
    let mut line_start = 0;
    let mut touched = false;
    let push = |out: &mut String, line_start: &mut usize, touched: &mut bool, segment: &str| {
        for part in segment.split_inclusive('\n') {
            out.push_str(part);
            if part.ends_with('\n') {
                if *touched && blank(&out[*line_start..]) {
                    out.truncate(*line_start);
                }
                *line_start = out.len();
                *touched = false;
            }
        }
    };
    let mut previous = 0;
    let mut next_note = 0;
    for comment in &comments {
        push(
            &mut out,
            &mut line_start,
            &mut touched,
            &text[previous..comment.start],
        );
        if notes
            .get(next_note)
            .is_some_and(|note| note.comment == *comment)
        {
            out.push_str(&sentinel(next_note));
            next_note += 1;
        } else {
            touched = true;
        }
        previous = comment.end;
    }
    push(&mut out, &mut line_start, &mut touched, &text[previous..]);
    if touched && blank(&out[line_start..]) {
        out.truncate(line_start);
    }
    Some(Hidden { text: out, notes })
}

/// Se o começo de uma linha (até o trecho) é o de um cabeçalho de callout, também dentro de um
/// item de lista.
fn callout_header(before: &str) -> bool {
    let mut rest = before;
    loop {
        rest = rest.trim_start_matches([' ', '\t', '>']);
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let marker = if digits > 0 && rest[digits..].starts_with(['.', ')']) {
            digits + 1
        } else {
            usize::from(rest.starts_with(['-', '*', '+']))
        };
        if marker == 0 || !rest[marker..].starts_with([' ', '\t']) {
            return rest.starts_with("[!");
        }
        rest = &rest[marker..];
    }
}

/// Só recuo, marcas de citação e fim de linha.
fn blank(line: &str) -> bool {
    line.chars().all(|c| c.is_whitespace() || c == '>')
}

/// O texto com uma marca no lugar de cada `%%…%%` e os comentários como estão escritos: o modo ao
/// vivo os mostra apagados, sem escondê-los.
pub fn mark_comments(text: &str) -> Option<(String, Vec<String>)> {
    let comments = comment_ranges(text);
    if comments.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut raw = vec![String::new(); comments.len()];
    let mut previous = 0;
    for (index, range) in comments.iter().enumerate() {
        // Um comentário de várias linhas fica como está: a marca vale por uma linha só.
        if text[range.clone()].contains('\n') {
            continue;
        }
        raw[index] = text[range.clone()].to_owned();
        out.push_str(&text[previous..range.start]);
        out.push_str(&sentinel(index));
        previous = range.end;
    }
    out.push_str(&text[previous..]);
    Some((out, raw))
}

/// Onde está o `[` de cada marcador de tarefa, na ordem que `editor::toggle_task` conta.
pub fn task_markers(text: &str) -> Vec<usize> {
    // O mesmo começo de `toggle_task`: propriedades que o YAML recusou contam como texto.
    let body = crate::metadata::frontmatter(text)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    Parser::new_ext(&text[body..], Options::ENABLE_TASKLISTS)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            matches!(event, Event::TaskListMarker(_)).then_some(body + range.start)
        })
        .collect()
}

/// Os números (para `editor::toggle_task`) das tarefas que não estão dentro de um comentário: a
/// Leitura, que não mostra as outras, conta só estas.
pub fn visible_tasks(text: &str) -> Vec<usize> {
    let comments = comment_ranges(text);
    task_markers(text)
        .into_iter()
        .enumerate()
        .filter(|(_, at)| !covers(&comments, *at))
        .map(|(ordinal, _)| ordinal)
        .collect()
}

/// Por que um trecho não aceita comentário.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Empty,
    Lines,
    /// Código, fórmula, link, propriedades, HTML ou outro comentário.
    Forbidden,
    /// Atravessa a borda de um destaque.
    Partial,
    Already,
    Table,
    /// O comentário desfaria o negrito, uma etiqueta ou outra formatação em volta.
    Formatting,
    NoMessage,
}

impl Refusal {
    pub fn message(self) -> &'static str {
        crate::i18n::t(match self {
            Self::Empty => "Select the text to comment on.",
            Self::Lines => "A comment covers text on a single line.",
            Self::Forbidden => {
                "Comments are not allowed here: code, formula, link, properties or HTML."
            }
            Self::Partial => "The selection crosses a highlight. Select inside or outside it.",
            Self::Already => "This text already has a comment.",
            Self::Table => "The selection cannot span table cells.",
            Self::Formatting => {
                "Commenting here would change the formatting. Select the whole word or passage."
            }
            Self::NoMessage => "Write the comment.",
        })
    }
}

/// Onde o comentário entra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// O trecho sem os `==`.
    pub trecho: Range<usize>,
    /// O trecho já é um destaque: só o `%%` entra, depois dele.
    pub highlight: Option<Range<usize>>,
}

/// Quantos bytes do começo da linha são marca de bloco (citação, título, lista, tarefa, callout).
fn line_prefix(line: &str) -> usize {
    let mut rest = line.trim_start_matches([' ', '\t']);
    let mut quoted = false;
    while let Some(after) = rest.strip_prefix('>') {
        rest = after.trim_start_matches([' ', '\t']);
        quoted = true;
    }
    if quoted
        && rest.starts_with("[!")
        && let Some(end) = rest.find(']')
    {
        rest = rest[end + 1..]
            .trim_start_matches(['+', '-'])
            .trim_start_matches([' ', '\t']);
    }
    let hashes = rest.bytes().take_while(|byte| *byte == b'#').count();
    if (1..=6).contains(&hashes) && rest[hashes..].starts_with([' ', '\t']) {
        rest = rest[hashes..].trim_start_matches([' ', '\t']);
    } else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let marker = if digits > 0 && rest[digits..].starts_with(['.', ')']) {
            digits + 1
        } else {
            usize::from(rest.starts_with(['-', '*', '+']))
        };
        if marker > 0 && rest[marker..].starts_with([' ', '\t']) {
            rest = rest[marker..].trim_start_matches([' ', '\t']);
            for task in ["[ ]", "[x]", "[X]"] {
                if let Some(after) = rest.strip_prefix(task) {
                    rest = after.trim_start_matches([' ', '\t']);
                }
            }
        }
    }
    line.len() - rest.len()
}

/// Se `selection` (em bytes) aceita um comentário, e onde ele entraria.
pub fn comment_target(text: &str, selection: Range<usize>) -> Result<Target, Refusal> {
    let target = place(text, selection)?;
    // Experimenta com um comentário qualquer, antes de haver o que a pessoa vai digitar.
    let comment = "%%2000-01-01: x%%";
    let (result, at, _) = insert(text, &target, comment);
    prove(text, &result, at..at + comment.len())?;
    Ok(target)
}

/// Se, com o comentário em `comment`, ele fica preso ao trecho e a nota continua igual na
/// Leitura.
fn prove(text: &str, result: &str, comment: Range<usize>) -> Result<(), Refusal> {
    if !notes(result).iter().any(|note| note.comment == comment) {
        return Err(Refusal::Forbidden);
    }
    if shape(text) != shape(result) {
        return Err(Refusal::Formatting);
    }
    Ok(())
}

/// O texto sem os comentários, como a Leitura o analisa.
fn shown(text: &str) -> Cow<'_, str> {
    hide_comments(text, false).map_or(Cow::Borrowed(text), |hidden| Cow::Owned(hidden.text))
}

/// Tudo o que não é texto corrido: blocos, ênfases, links e código; as fórmulas; as etiquetas; os
/// `^id`. Um preço (`R$10 … R$20`) não é fórmula: o que há entre os `$` é texto.
type Shape = (Vec<String>, Vec<String>, Vec<String>, Vec<String>);

fn shape(text: &str) -> Shape {
    let shown = shown(text);
    let body = &shown[body_start(&shown)..];
    let events = Parser::new_ext(body, options())
        .filter(|event| !matches!(event, Event::Text(_) | Event::SoftBreak))
        .map(|event| format!("{event:?}"))
        .collect();
    let maths = formulas(body)
        .into_iter()
        .map(|math| math.formula)
        .collect();
    let anchors = shown
        .lines()
        .filter_map(|line| {
            let (_, id) = line.trim_end().rsplit_once(" ^")?;
            (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
                .then(|| id.to_owned())
        })
        .collect();
    (
        events,
        maths,
        crate::metadata::analyze(&shown).tags,
        anchors,
    )
}

/// O texto com o comentário posto em `target`, onde ele começa e onde ficou o trecho.
fn insert(text: &str, target: &Target, comment: &str) -> (String, usize, Range<usize>) {
    let mut result = text.to_owned();
    match &target.highlight {
        Some(highlight) => {
            result.insert_str(highlight.end, comment);
            (result, highlight.end, target.trecho.clone())
        }
        None => {
            let Range { start, end } = target.trecho;
            result.insert_str(end, &format!("=={comment}"));
            result.insert_str(start, "==");
            (result, end + 4, start + 2..end + 2)
        }
    }
}

/// Se a seleção pega só um pedaço de um endereço solto: as marcas no meio dele partiriam o link.
fn cuts_address(text: &str, start: usize, end: usize) -> bool {
    let before = &text[..start];
    let word = before
        .rfind(char::is_whitespace)
        .map_or(before, |space| &before[space..]);
    if word.contains("://") {
        return true;
    }
    if !text[start..end].contains("://") {
        return false;
    }
    let mut after = text[end..].chars();
    match after.next() {
        Some('.') => after.next().is_some_and(char::is_alphanumeric),
        Some(next) => next.is_alphanumeric() || "/?#&=_-+%".contains(next),
        None => false,
    }
}

/// O lugar do comentário, pelas bordas: o que a seleção toca.
fn place(text: &str, selection: Range<usize>) -> Result<Target, Refusal> {
    let selected = text.get(selection.clone()).ok_or(Refusal::Empty)?;
    let mut start = selection.start + selected.len() - selected.trim_start().len();
    let end = selection.start + selected.trim_end().len();
    if start >= end {
        return Err(Refusal::Empty);
    }
    if text[start..end].contains(['\n', '\r']) {
        return Err(Refusal::Lines);
    }
    if start < body_start(text) {
        return Err(Refusal::Forbidden);
    }
    let line = text[..start].rfind('\n').map_or(0, |index| index + 1);
    let line_end = text[start..]
        .find('\n')
        .map_or(text.len(), |index| start + index);
    start = start.max(line + line_prefix(text[line..line_end].trim_end_matches('\r')));
    start += text[start..end.max(start)].len() - text[start..end.max(start)].trim_start().len();
    if start >= end {
        return Err(Refusal::Empty);
    }
    if cuts_address(text, start, end) {
        return Err(Refusal::Formatting);
    }
    let comments = comment_ranges(text);
    let parsed = Markdown::parse(&masked(text, &comments));
    let mut found = regions(text);
    // Um destaque em volta do trecho (ou a própria seleção, com os `==`).
    let mut highlight = None;
    for range in &parsed.highlights {
        if range.start <= start && end <= range.end {
            highlight = Some(range.clone());
        } else if range.start < end && start < range.end {
            return Err(Refusal::Partial);
        }
    }
    let overlaps = |range: &Range<usize>| start < range.end && range.start < end;
    let cuts =
        |range: &Range<usize>| overlaps(range) && !(start <= range.start && range.end <= end);
    found.inline.append(&mut found.wiki);
    found.inline.append(&mut found.html);
    found
        .inline
        .extend(found.links.iter().map(|(link, _)| link.clone()));
    if found.code_blocks.iter().any(overlaps)
        || comments.iter().any(overlaps)
        || found.inline.iter().any(cuts)
        || comments
            .iter()
            .any(|range| start > range.start && start < range.end)
    {
        return Err(Refusal::Forbidden);
    }
    if text[start..end].contains('|') && parsed.tables.iter().any(|table| overlaps(&table.range)) {
        return Err(Refusal::Table);
    }
    // Negrito, itálico e riscado: a seleção leva o trecho inteiro, marcas e tudo, ou fica dentro.
    let body = body_start(text);
    for (event, range) in Parser::new_ext(&text[body..], options()).into_offset_iter() {
        let marks = match event {
            Event::Start(Tag::Strong | Tag::Strikethrough) => 2,
            Event::Start(Tag::Emphasis) => 1,
            _ => continue,
        };
        let range = body + range.start..body + range.end;
        let whole = start <= range.start && range.end <= end;
        let within = range.start + marks <= start && end + marks <= range.end;
        if overlaps(&range) && !whole && !within {
            return Err(Refusal::Formatting);
        }
    }
    if let Some(highlight) = highlight {
        let annotated = comments.iter().any(|range| {
            range.start == highlight.end
                && annotation(&text[range.start + 2..range.end - 2]).is_some()
        });
        if annotated {
            return Err(Refusal::Already);
        }
        let color =
            crate::highlight::NativeColor::prefix(&text[highlight.start + 2..highlight.end - 2])
                .map_or(0, |(_, size)| size);
        return Ok(Target {
            trecho: highlight.start + 2 + color..highlight.end - 2,
            highlight: Some(highlight),
        });
    }
    if text[start..end].contains("==")
        || text[..start].ends_with('=')
        || text[end..].starts_with('=')
    {
        return Err(Refusal::Partial);
    }
    Ok(Target {
        trecho: start..end,
        highlight: None,
    })
}

/// O que se digitou, numa linha só e sem `%%`.
fn one_line(typed: &str) -> String {
    let mut text = typed.replace("\r\n", " ").replace(['\n', '\r'], " ");
    while text.contains("%%") {
        text = text.replace("%%", "%");
    }
    text.trim().to_owned()
}

/// Comenta o trecho `selection` (em bytes). Devolve onde o trecho ficou; em erro o texto não muda.
pub fn add_comment(
    text: &mut String,
    selection: Range<usize>,
    author: &str,
    message: &str,
    date: NaiveDate,
) -> Result<Range<usize>, Refusal> {
    let target = comment_target(text, selection)?;
    // Numa tabela, um `|` digitado partiria a célula.
    let in_table = regions(text)
        .tables
        .iter()
        .any(|table| table.contains(&target.trecho.start));
    let clean = |typed: &str| {
        let line = one_line(typed);
        if in_table {
            line.replace('|', "/")
        } else {
            line
        }
    };
    let message = clean(message);
    if message.is_empty() {
        return Err(Refusal::NoMessage);
    }
    let author = clean(author);
    let author = author.trim_matches('%').trim();
    let space = if author.is_empty() { "" } else { " " };
    // Uma crase solta no comentário pode prender o `%%` que o fecha: vira apóstrofo.
    let mut refusal = Refusal::Forbidden;
    for message in [message.clone(), message.replace('`', "'")] {
        // Um `%` colado no fecho viraria o fecho, e uma `\` o anularia: entra um espaço.
        let gap = if message.ends_with(['%', '\\']) {
            " "
        } else {
            ""
        };
        let comment = format!(
            "%%{author}{space}{}: {message}{gap}%%",
            date.format("%Y-%m-%d")
        );
        let (result, at, trecho) = insert(text, &target, &comment);
        // Confere que a nota lê de volta o que se quis escrever e continua como estava.
        let at = at..at + comment.len();
        let proved = prove(text, &result, at.clone()).and_then(|()| {
            notes(&result)
                .iter()
                .any(|note| note.comment == at && note.text == message.trim())
                .then_some(())
                .ok_or(Refusal::Forbidden)
        });
        match proved {
            Ok(()) => {
                *text = result;
                return Ok(trecho);
            }
            Err(found) => refusal = found,
        }
    }
    Err(refusal)
}

/// Um link `http` ou `https` sozinho na linha, com o que o cartão mostra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkCard {
    pub url: String,
    pub title: String,
    /// `Serviço · tipo`, ou o servidor.
    pub caption: String,
    pub letter: char,
    pub color: [u8; 3],
}

const GREEN: [u8; 3] = [46, 125, 91];
const BLUE: [u8; 3] = [52, 101, 176];
const AMBER: [u8; 3] = [168, 112, 24];
const PURPLE: [u8; 3] = [111, 84, 153];
const RED: [u8; 3] = [176, 78, 58];
const PINK: [u8; 3] = [168, 68, 122];
const GRAY: [u8; 3] = [96, 106, 122];

/// Um servidor mais comprido que isto mostra só o fim, que é o que diz de quem é o site.
const HOST_SHOWN: usize = 60;

fn is_web(url: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        url.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

/// O servidor (em minúsculas, sem usuário nem porta) e o caminho, como o navegador os separa: a
/// barra invertida vale como barra.
fn host_and_path(url: &str) -> (String, String) {
    let rest = url.split_once("://").map_or("", |(_, rest)| rest);
    let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let (authority, rest) = rest.split_at(end);
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => name,
        _ => host,
    };
    let path = rest.split(['?', '#']).next().unwrap_or("");
    (
        host.trim_end_matches('.').to_ascii_lowercase(),
        path.replace('\\', "/"),
    )
}

fn shortened_host(host: &str) -> String {
    let count = host.chars().count();
    if count <= HOST_SHOWN {
        return host.to_owned();
    }
    let end: String = host.chars().skip(count - (HOST_SHOWN - 1)).collect();
    format!("…{end}")
}

/// Serviço, tipo, letra e cor de um site conhecido, pelo servidor exato ou um subdomínio
/// verdadeiro.
type Service = (&'static str, Option<&'static str>, char, [u8; 3]);

fn service(host: &str, path: &str) -> Option<Service> {
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let first = parts.first().copied().unwrap_or("");
    let at = |domain: &str| {
        host.strip_suffix(domain)
            .is_some_and(|before| before.is_empty() || (before.len() > 1 && before.ends_with('.')))
    };
    let maps = Some(("Google Maps", Some("lugar"), 'M', RED));
    // Os mais específicos primeiro.
    if at("drive.google.com") {
        let kind = match (first, parts.get(1).copied()) {
            ("file", _) => Some("arquivo"),
            ("drive", Some("folders")) => Some("pasta"),
            _ => None,
        };
        return Some(("Google Drive", kind, 'D', GREEN));
    }
    if at("docs.google.com") {
        return Some(match first {
            "document" => ("Google Docs", Some("documento"), 'D', BLUE),
            "spreadsheets" => ("Google Drive", Some("planilha"), 'P', GREEN),
            "presentation" => ("Google Drive", Some("apresentação"), 'A', AMBER),
            "forms" => ("Google Drive", Some("formulário"), 'F', PURPLE),
            _ => ("Google Drive", None, 'D', GREEN),
        });
    }
    if at("forms.gle") {
        return Some(("Google Drive", Some("formulário"), 'F', PURPLE));
    }
    if at("calendar.google.com") {
        return Some(("Google Agenda", None, 'A', BLUE));
    }
    let google = matches!(
        host,
        "google.com" | "www.google.com" | "google.com.br" | "www.google.com.br" | "goo.gl"
    );
    if at("maps.google.com") || at("maps.app.goo.gl") || (google && first == "maps") {
        return maps;
    }
    if at("gist.github.com") {
        return Some(("GitHub", Some("gist"), 'G', PURPLE));
    }
    if at("github.com") {
        let kind = match (parts.len(), parts.get(2).copied()) {
            (0, _) => None,
            (1, _) => Some("perfil"),
            (2, _) => Some("repositório"),
            (_, Some("issues")) => Some("issue"),
            (_, Some("pull")) => Some("pull request"),
            (_, Some("blob")) => Some("arquivo"),
            _ => None,
        };
        return Some(("GitHub", kind, 'G', PURPLE));
    }
    if at("gitlab.com") {
        let kind = (parts.len() >= 2).then_some("projeto");
        return Some(("GitLab", kind, 'G', AMBER));
    }
    if at("figma.com") {
        let kind = match first {
            "file" | "design" => Some("design"),
            "board" => Some("quadro"),
            "proto" => Some("protótipo"),
            _ => None,
        };
        return Some(("Figma", kind, 'F', PURPLE));
    }
    if at("notion.so") || at("notion.site") {
        return Some(("Notion", Some("página"), 'N', GRAY));
    }
    if at("trello.com") {
        let kind = match first {
            "b" => Some("quadro"),
            "c" => Some("cartão"),
            _ => None,
        };
        return Some(("Trello", kind, 'T', BLUE));
    }
    if at("dropbox.com") {
        return Some(("Dropbox", None, 'D', BLUE));
    }
    if at("onedrive.live.com") || at("1drv.ms") {
        return Some(("OneDrive", None, 'O', BLUE));
    }
    if at("spotify.com") {
        let kind = match first {
            "track" => Some("música"),
            "album" => Some("álbum"),
            "playlist" => Some("playlist"),
            "episode" => Some("episódio"),
            "show" => Some("podcast"),
            "artist" => Some("artista"),
            _ => None,
        };
        return Some(("Spotify", kind, 'S', GREEN));
    }
    if at("vimeo.com") {
        return Some(("Vimeo", Some("vídeo"), 'V', BLUE));
    }
    if at("loom.com") {
        return Some(("Loom", Some("vídeo"), 'L', PURPLE));
    }
    if at("miro.com") {
        return Some(("Miro", Some("quadro"), 'M', AMBER));
    }
    if at("canva.com") {
        return Some(("Canva", Some("design"), 'C', BLUE));
    }
    if at("slack.com") {
        return Some(("Slack", None, 'S', PURPLE));
    }
    if at("discord.gg") {
        return Some(("Discord", Some("convite"), 'D', PURPLE));
    }
    if at("discord.com") {
        return Some(("Discord", None, 'D', PURPLE));
    }
    if at("chat.whatsapp.com") {
        return Some(("WhatsApp", Some("grupo"), 'W', GREEN));
    }
    if at("wa.me") || at("whatsapp.com") {
        return Some(("WhatsApp", None, 'W', GREEN));
    }
    if at("instagram.com") {
        let kind = match first {
            "p" => Some("publicação"),
            "reel" => Some("reel"),
            "" => None,
            _ => Some("perfil"),
        };
        return Some(("Instagram", kind, 'I', PINK));
    }
    if at("wikipedia.org") {
        return Some(("Wikipédia", Some("artigo"), 'W', GRAY));
    }
    None
}

fn card(url: &str, label: &str) -> Option<LinkCard> {
    if !is_web(url) || url.chars().any(char::is_control) {
        return None;
    }
    let url = url.trim().replace(' ', "%20");
    let after = url.split_once("://").map_or("", |(_, rest)| rest);
    if after.is_empty() || after.starts_with('/') {
        return None;
    }
    let label = label.trim();
    let title = if !label.is_empty() {
        label.to_owned()
    } else {
        match url.get(..8) {
            Some(scheme) if scheme.eq_ignore_ascii_case("https://") => url[8..].to_owned(),
            _ => url.clone(),
        }
    };
    let (host, path) = host_and_path(&url);
    let (caption, letter, color) = match service(&host, &path) {
        Some((name, Some(kind), letter, color)) => (format!("{name} · {kind}"), letter, color),
        Some((name, None, letter, color)) => (name.to_owned(), letter, color),
        None => {
            let letter = host
                .strip_prefix("www.")
                .unwrap_or(&host)
                .chars()
                .find(|c| c.is_alphanumeric())
                .and_then(|c| c.to_uppercase().next())
                .unwrap_or('#');
            (shortened_host(&host), letter, GRAY)
        }
    };
    Some(LinkCard {
        url,
        title,
        caption,
        letter,
        color,
    })
}

/// Um endereço escrito inteiro, sem nada em volta.
fn bare(text: &str) -> Option<&str> {
    (is_web(text) && !text.contains(|c: char| c.is_whitespace() || c == '<' || c == '>'))
        .then_some(text)
}

/// O cartão de uma linha que só tem um link: `https://…`, `<https://…>` ou `[texto](https://…)`.
pub fn link_line(line: &str) -> Option<LinkCard> {
    let line = line.trim();
    // A barra no fim é só a quebra de linha do Markdown.
    let line = line.strip_suffix('\\').unwrap_or(line).trim_end();
    // Há a marca de um comentário na linha: o cartão a engoliria.
    if line.contains(OPEN) {
        return None;
    }
    if let Some(url) = bare(line) {
        return card(url, "");
    }
    if let Some(inner) = line
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
    {
        return bare(inner).and_then(|url| card(url, ""));
    }
    if !line.starts_with('[') || line.starts_with("[[") || !line.ends_with(')') {
        return None;
    }
    let mut url = None;
    let mut label = String::new();
    let mut closed = false;
    for (event, range) in Parser::new_ext(line, Options::ENABLE_STRIKETHROUGH).into_offset_iter() {
        match event {
            Event::Start(Tag::Paragraph) | Event::End(TagEnd::Paragraph) => {}
            Event::Start(Tag::Link {
                link_type: LinkType::Inline,
                dest_url,
                ..
            }) if url.is_none() && range == (0..line.len()) => {
                url = Some(dest_url.into_string());
            }
            Event::End(TagEnd::Link) if url.is_some() && !closed => closed = true,
            // Antes ou depois do link não pode haver nada.
            _ if url.is_none() || closed => return None,
            Event::Text(text) | Event::Code(text) => label.push_str(&text),
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough)
            | Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {}
            _ => return None,
        }
    }
    if !closed {
        return None;
    }
    card(&url?, &label)
}

/// Os cartões de um parágrafo, se todas as linhas dele são links sozinhos.
pub fn link_paragraph(source: &str) -> Option<Vec<LinkCard>> {
    let cards = source
        .trim_end()
        .lines()
        .map(link_line)
        .collect::<Option<Vec<_>>>()?;
    (!cards.is_empty()).then_some(cards)
}

/// Se há alguma linha com cara de link sozinho: barato, para não analisar a nota à toa.
pub fn may_have_link_lines(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim_start();
        match line.as_bytes().first() {
            Some(b'h' | b'H') => is_web(line),
            Some(b'<') => is_web(&line[1..]),
            Some(b'[') => {
                line.contains("](") && line.to_ascii_lowercase().contains("](http")
                    || line.contains("](<")
            }
            _ => false,
        }
    })
}

/// Os parágrafos da nota que viram cartões: fora de lista, citação e tabela. O trecho vai do
/// começo da primeira linha ao fim da última, sem a quebra.
pub fn link_paragraphs(text: &str) -> Vec<(Range<usize>, Vec<LinkCard>)> {
    if !may_have_link_lines(text) {
        return Vec::new();
    }
    let body = body_start(text);
    let mut depth = 0usize;
    let mut found = Vec::new();
    for (event, range) in Parser::new_ext(&text[body..], options()).into_offset_iter() {
        match event {
            Event::Start(
                Tag::BlockQuote(_) | Tag::List(_) | Tag::Table(_) | Tag::FootnoteDefinition(_),
            ) => depth += 1,
            Event::End(
                TagEnd::BlockQuote(_)
                | TagEnd::List(_)
                | TagEnd::Table
                | TagEnd::FootnoteDefinition,
            ) => depth = depth.saturating_sub(1),
            Event::Start(Tag::Paragraph) if depth == 0 => {
                let range = body + range.start..body + range.end;
                if let Some(cards) = link_paragraph(&text[range.clone()]) {
                    let start = text[..range.start].rfind('\n').map_or(0, |index| index + 1);
                    let end = range.start + text[range].trim_end().len();
                    found.push((start..end, cards));
                }
            }
            _ => {}
        }
    }
    if !found.is_empty() {
        // Um link dentro de um comentário continua só texto apagado.
        let comments = comment_ranges(text);
        found.retain(|(range, _)| !touches(&comments, range));
    }
    found
}

/// O bloco de `count` colunas vazias, como o menu o escreve.
pub fn columns_template(count: u8, indent: &str, newline: &str) -> (String, usize) {
    let mut block = format!("{indent}> [!{MULTI_COLUMN}]");
    let mut caret = 0;
    for column in 1..=count {
        block.push_str(&format!(
            "{newline}{indent}>{newline}{indent}> > [!note] Coluna {column}{newline}{indent}> > "
        ));
        if column == 1 {
            caret = block.len();
        }
    }
    (block, caret)
}

/// Se o callout `quote` (o texto inteiro dele) tem um callout filho direto: sem nenhum, um
/// `multi-column` é um callout comum.
pub fn has_column_children(quote: &str) -> bool {
    let mut depth = 0usize;
    let mut lists = 0usize;
    for (event, range) in Parser::new_ext(quote, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::BlockQuote(_)) => {
                if depth == 1 && lists == 0 && Callout::from_range(quote, range).is_some() {
                    return true;
                }
                depth += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => depth = depth.saturating_sub(1),
            Event::Start(Tag::List(_)) => lists += 1,
            Event::End(TagEnd::List(_)) => lists = lists.saturating_sub(1),
            _ => {}
        }
    }
    false
}

/// Os blocos de colunas que o modo ao vivo pode desenhar: os que começam na margem e não estão
/// dentro de outro callout. Devolve o índice de cada um em `callouts`.
pub fn column_blocks(text: &str, callouts: &[Callout]) -> Vec<usize> {
    let mut end = 0;
    let mut found = Vec::new();
    for (index, callout) in callouts.iter().enumerate() {
        if callout.range.start < end {
            continue;
        }
        end = callout.range.end;
        let at_margin = callout.range.start == 0 || text[..callout.range.start].ends_with('\n');
        if callout.identifier == MULTI_COLUMN
            && at_margin
            && has_column_children(&text[callout.range.clone()])
        {
            found.push(index);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 30).unwrap()
    }

    #[test]
    fn porcento_em_html_e_em_endereco_e_texto() {
        let hidden = |text: &str| shown(text).into_owned();
        for text in [
            "<!-- 50%% --> texto %% fim",
            "<div>\n%%x%%\n</div>\n",
            "a <span title=\"%%\">b</span> %% c",
            "<https://a.com/%%x%%>",
            "[a](https://a.com/?q=%%1%%)",
        ] {
            assert_eq!(hidden(text), text);
        }
        for (text, seen) in [
            (
                "a <!-- 50%% --> texto %%nota%% fim",
                "a <!-- 50%% --> texto  fim",
            ),
            ("[a](https://a.com)%%x%% b", "[a](https://a.com) b"),
        ] {
            assert_eq!(hidden(text), seen, "{text:?}");
        }
    }

    /// A tabela de PLANO-BLOCOS.md, "Endereço solto não protege `%%`"; o celular testa a mesma.
    #[test]
    fn endereco_solto_nao_protege_o_porcento() {
        for (text, seen) in [
            ("https://a.com%%nota%% b", "https://a.com b"),
            (
                "veja https://a.com.%%nota%% Pagar. %%outra%%",
                "veja https://a.com. Pagar. ",
            ),
            (
                "**https://a.com**%%nota%% Pagar até sexta. %%outra%%",
                "**https://a.com** Pagar até sexta. ",
            ),
            (
                "veja \"https://a.com\"%%nota%% fim",
                "veja \"https://a.com\" fim",
            ),
            ("%%ver https://a.com%%fim", "fim"),
            ("https://a.com%% nota %% b", "https://a.com b"),
            (
                "==https://a.com== e ==https://b.com==%%2026-12-30: x%% Pagar. %%y%%",
                "==https://a.com== e ==https://b.com== Pagar. ",
            ),
            (
                "a == b ==https://a.com==%%2026-12-30: x%% c",
                "a == b ==https://a.com== c",
            ),
            (
                "[t](https://a.com/1%%2)%%x%% b",
                "[t](https://a.com/1%%2) b",
            ),
            (
                "<https://a.com/1%%2%%3>%%x%% b",
                "<https://a.com/1%%2%%3> b",
            ),
            // A definição de um link também é delimitada pelo Markdown.
            (
                "[r]: https://a.com/1%%2%%3\n\n%%x%% b [r]",
                "[r]: https://a.com/1%%2%%3\n\n b [r]",
            ),
        ] {
            assert_eq!(shown(text), seen, "{text:?}");
        }
        let text = "==https://a.com== e ==https://b.com==%%2026-12-30: x%% Pagar. %%y%%";
        let commented = notes(text);
        assert_eq!(commented.len(), 1);
        assert_eq!(&text[commented[0].highlight.clone()], "==https://b.com==");
        // Um `==` solto antes na linha já abre um destaque (regra do editor): o comentário some,
        // mas não vira cartão.
        assert!(notes("a == b ==https://a.com==%%2026-12-30: x%% c").is_empty());
    }

    #[test]
    fn um_preco_nao_esconde_o_codigo_nem_o_endereco_de_dentro_dele() {
        for text in [
            "R$10 `%%y%%` R$20",
            "R$10 [t](https://a.com/1%%2%%3) por R$20",
        ] {
            assert_eq!(shown(text), text);
        }
        // Fórmula de verdade continua protegendo, e o comentário entre preços some.
        assert_eq!(shown("$a %%b%% c$ x"), "$a %%b%% c$ x");
        assert_eq!(shown("de R$10 por %%x%% R$20"), "de R$10 por  R$20");
    }

    #[test]
    fn comentar_entre_precos() {
        for (text, part, seen) in [
            (
                "de R$10 por hoje R$20",
                "hoje",
                "de R$10 por ==hoje==%%2026-12-30: ver%% R$20",
            ),
            (
                "R$10 ==hoje== R$20",
                "hoje",
                "R$10 ==hoje==%%2026-12-30: ver%% R$20",
            ),
        ] {
            let mut note = text.to_owned();
            let at = note.find(part).unwrap();
            add_comment(&mut note, at..at + part.len(), "", "ver", date()).unwrap();
            assert_eq!(note, seen);
        }
    }

    #[test]
    fn na_tabela_a_barra_vertical_digitada_vira_barra() {
        let mut note = "| a |\n|---|\n".to_owned();
        add_comment(&mut note, 2..3, "A|B", "x|y", date()).unwrap();
        assert_eq!(note, "| ==a==%%A/B 2026-12-30: x/y%% |\n|---|\n");
        // Fora de tabela fica como foi digitada.
        let mut note = "a".to_owned();
        add_comment(&mut note, 0..1, "", "x|y", date()).unwrap();
        assert_eq!(note, "==a==%%2026-12-30: x|y%%");
    }

    #[test]
    fn barra_invertida_e_crase_solta_sao_aceitas() {
        for (typed, written) in [("C:\\", "C:\\ "), ("crase ` solta", "crase ` solta")] {
            let mut note = "x fim".to_owned();
            add_comment(&mut note, 0..1, "", typed, date()).unwrap();
            assert_eq!(note, format!("==x==%%2026-12-30: {written}%% fim"));
            assert_eq!(notes(&note)[0].text, typed);
        }
        // Com outra crase adiante, a digitada vira apóstrofo para o `%%` de fecho valer.
        let mut note = "x e `y`".to_owned();
        add_comment(&mut note, 0..1, "", "usa `z", date()).unwrap();
        assert_eq!(note, "==x==%%2026-12-30: usa 'z%% e `y`");
    }

    #[test]
    fn a_prova_vale_para_o_texto_digitado() {
        // O `<!--` digitado engoliria o fecho até o `-->` da nota.
        let mut note = "um dois --> fim".to_owned();
        assert!(add_comment(&mut note, 0..2, "", "<!--", date()).is_err());
        assert_eq!(note, "um dois --> fim");
    }

    #[test]
    fn comentario_no_rodape_e_escondido() {
        let text = "a[^1]\n\n[^1]: nota\n\n    %%segredo%%\n";
        assert!(!shown(text).contains("segredo"), "{:?}", shown(text));
        let html = crate::export::note_to_html("n", text, &|_| None);
        assert!(!html.contains("segredo"));
    }

    #[test]
    fn propriedades_com_yaml_errado_continuam_propriedades() {
        let text = "---\ntitle: a: b\nx: %%a%%\n---\n%%b%% fim";
        assert_eq!(shown(text), "---\ntitle: a: b\nx: %%a%%\n---\n fim");
    }

    #[test]
    fn as_tarefas_sao_contadas_como_no_clique_com_yaml_errado() {
        let text = "---\ntitle: a: b\n\n- [ ] um\n---\n\n- [ ] dois\n";
        let markers = task_markers(text);
        let mut note = text.to_owned();
        assert!(crate::editor::toggle_task(&mut note, markers.len() - 1));
        assert!(note.ends_with("- [x] dois\n"), "{note}");
    }

    #[test]
    fn resolver_nao_mexe_num_desenho() {
        let text = "==a==%%2026-12-30: x%%";
        let mut note = text.to_owned();
        assert!(resolve_at(Path::new("Plano.excalidraw.md"), &mut note, 2).is_none());
        assert_eq!(note, text);
        assert!(resolve_at(Path::new("Nota.md"), &mut note, 2).is_some());
        assert_eq!(note, "a");
    }

    #[test]
    fn a_marca_interna_nao_aparece_num_callout_dentro_de_lista() {
        let text = "- > [!note] T ==a==%%2026-12-30: x%%";
        let hidden = hide_comments(text, true).unwrap();
        assert_eq!(hidden.text, "- > [!note] T ==a==");
        assert!(hidden.notes.is_empty());
    }

    #[test]
    fn comentario_preso_sem_texto_fica_so_escondido() {
        let text = "==a==%%2026-12-30: %%";
        assert!(notes(text).is_empty());
        assert_eq!(shown(text), "==a==");
    }

    #[test]
    fn barra_no_fim_da_linha_nao_entra_no_endereco() {
        for line in ["[a](https://a.com)\\", "https://a.com\\"] {
            assert_eq!(link_line(line).unwrap().url, "https://a.com", "{line:?}");
            assert_eq!(link_paragraphs(line).len(), 1, "{line:?}");
        }
    }

    #[test]
    fn por_cento_no_texto_alternativo_de_imagem_e_texto() {
        for text in ["![%%a%%](x.png)", "![a %% b](x.png) %% c"] {
            assert_eq!(shown(text), text);
        }
    }

    /// As mesmas entradas e legendas de `android/src/logica/cartoes.rs`.
    #[test]
    fn as_legendas_dos_cartoes_sao_as_do_celular() {
        for (url, caption) in [
            (
                "https://drive.google.com/drive/folders/x",
                "Google Drive · pasta",
            ),
            (
                "https://docs.google.com/document/d/x",
                "Google Docs · documento",
            ),
            ("https://www.google.com/maps/place/x", "Google Maps · lugar"),
            ("https://maps.app.goo.gl/x", "Google Maps · lugar"),
            ("https://calendar.google.com/x", "Google Agenda"),
            ("https://github.com/a/rustidian", "GitHub · repositório"),
            ("https://pt.wikipedia.org/wiki/x", "Wikipédia · artigo"),
            ("https://open.spotify.com/track/x", "Spotify · música"),
            ("https://usuario@github.com:443/a", "GitHub · perfil"),
            ("https://youtube.com/watch?v=x", "youtube.com"),
            (
                "https://docs.google.com.golpe.com/document",
                "docs.google.com.golpe.com",
            ),
            (
                "https://golpedocs.google.com.br/document",
                "golpedocs.google.com.br",
            ),
            ("https://falsogithub.com/a/b", "falsogithub.com"),
            ("https://github.com@evil.com/a", "evil.com"),
            ("https://evil.com\\@github.com/a", "evil.com"),
            ("https://evil.com/github.com", "evil.com"),
            ("https://evil.com?u=https://github.com", "evil.com"),
            ("https://.github.com/a", ".github.com"),
        ] {
            assert_eq!(link_line(url).unwrap().caption, caption, "{url}");
        }
        let long = format!("https://docs.google.com.{}.golpe.com/x", "a".repeat(100));
        let caption = link_line(&long).unwrap().caption;
        assert!(caption.starts_with('…') && caption.ends_with(".golpe.com"));
        assert_eq!(caption.chars().count(), 60);
        assert_eq!(
            Refusal::Empty.message(),
            "Selecione um trecho para comentar."
        );
    }

    #[test]
    fn comentario_sozinho_na_linha_nao_parte_paragrafo_nem_tabela() {
        for (text, seen) in [
            ("um\n%%x%%\ndois\n", "um\ndois\n"),
            ("um\r\n%%\r\nx\r\n%%\r\ndois", "um\r\ndois"),
            ("> um\n> %%x%%\n> dois\n", "> um\n> dois\n"),
            ("| a |\n| - |\n%%x%%\n| b |\n", "| a |\n| - |\n| b |\n"),
        ] {
            assert_eq!(shown(text), seen, "{text:?}");
        }
    }

    #[test]
    fn cifrao_seguido_de_digito_nao_vira_formula() {
        let text = "==R$10==%%2026-12-30: era R$12%% hoje";
        let found = notes(text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].text, "era R$12");
        assert_eq!(shown(text), "==R$10== hoje");
    }

    #[test]
    fn comentar_nao_muda_a_formatacao_em_volta() {
        let select = |text: &str, part: &str| {
            let start = text.find(part).unwrap();
            comment_target(text, start..start + part.len()).map(|_| ())
        };
        for (text, part) in [
            ("**Im**portante", "Im"),
            ("**Importante**", "**Im"),
            ("um *ab* c", "b* c"),
            ("fim da linha ^bloco", "linha ^bloco"),
            ("veja https://a.com/pagina hoje", "pagina"),
            ("veja https://a.com/pagina hoje", "https://a.com"),
        ] {
            assert!(select(text, part).is_err(), "{text:?} {part:?}");
        }
        for (text, part) in [
            ("**Importante** aqui", "Importante"),
            ("**Importante** aqui", "**Importante**"),
            ("um **texto longo** aqui", "texto"),
            ("ver #obra hoje", "hoje"),
            ("fim da linha ^bloco", "linha"),
            ("veja https://a.com/pagina hoje", "https://a.com/pagina"),
            ("veja https://a.com. Fim", "https://a.com"),
        ] {
            assert_eq!(select(text, part), Ok(()), "{text:?} {part:?}");
        }
        let mut text = String::from("**Im**portante");
        assert!(add_comment(&mut text, 2..4, "", "x", date()).is_err());
        assert_eq!(text, "**Im**portante");
    }

    #[test]
    fn resolver_de_novo_nao_pega_o_comentario_vizinho() {
        let mut text = String::from("==a==%%2026-12-30: x%%==b==%%2026-12-30: y%%");
        let first = note_at(&text, 2).unwrap();
        assert_eq!(first.text, "x");
        assert!(resolve(&mut text, &first));
        assert!(note_at(&text, first.highlight.start).is_none());
        // O mesmo pedido outra vez: o texto ali já é outro.
        assert!(!resolve(&mut text, &first));
        assert_eq!(text, "a==b==%%2026-12-30: y%%");
    }

    #[test]
    fn o_custo_cresce_em_linha_reta_numa_nota_grande_e_maldosa() {
        let started = std::time::Instant::now();
        for text in [
            "%%\n%%\n".repeat(317_000),
            "==a==%%2026-01-01: x%% ".repeat(80_000),
            "%%a%%".repeat(380_000),
            "%%https://a ".repeat(160_000),
        ] {
            let found = comment_ranges(&text);
            assert!(found.len() >= 80_000);
            assert!(hide_comments(&text, true).is_some());
            assert!(mark_comments(&text).is_some());
            assert!(visible_tasks(&text).is_empty());
            assert!(link_paragraphs(&text).is_empty());
        }
        // Folgado para a máquina do CI; um laço dentro de outro levaria muitos minutos.
        assert!(started.elapsed().as_secs() < 90, "{:?}", started.elapsed());
    }

    fn hidden(text: &str) -> String {
        hide_comments(text, false).map_or_else(|| text.to_owned(), |hidden| hidden.text)
    }

    #[test]
    fn comentario_some_e_o_par_solto_continua_texto() {
        assert_eq!(hidden("a %%x%% b"), "a  b");
        assert_eq!(hidden("a %%x\ny%% b\nfim"), "a  b\nfim");
        assert_eq!(hidden("antes\n%%\nlinha\n%%\ndepois"), "antes\ndepois");
        assert_eq!(hidden("antes\r\n%%só%%\r\ndepois"), "antes\r\ndepois");
        assert_eq!(hidden("> a\n> %%x%%\n> b"), "> a\n> b");
        assert_eq!(hidden("%%tudo%%"), "");
        for text in [
            "um %% sem par",
            "%%",
            "%%%",
            "a `%%` b `%%`",
            "```\n%%x%%\n```\n",
            "    %%x%%\n",
            "$a %% b$",
            "$$\n%%x%%\n$$\n",
            "---\na: \"%%x%%\"\n---\n",
            "[x](a%%b) e [y](c%%d)",
            "\\%%x\\%%",
            "",
        ] {
            assert_eq!(comment_ranges(text), Vec::<Range<usize>>::new(), "{text:?}");
            assert_eq!(hidden(text), text, "{text:?}");
        }
        // O que está fora do par solto não some; o código dentro do comentário não o parte.
        assert_eq!(hidden("%%a%% meio %% resto"), " meio %% resto");
        assert_eq!(hidden("x %%\n```\n%%\n```\n%% y"), "x  y");
        assert_eq!(hidden("%% use `%%` aqui %% fim"), " fim");
        assert_eq!(hidden("coração 🎉 %%é%% ção"), "coração 🎉  ção");
    }

    #[test]
    fn so_o_formato_certo_depois_do_destaque_vira_cartao() {
        let text = "deve durar ==duas semanas==%%Bruno 2026-12-29: Confirmar o prazo.%%, e";
        let found = notes(text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].author, "Bruno");
        assert_eq!(found[0].text, "Confirmar o prazo.");
        assert_eq!(
            found[0].date,
            NaiveDate::from_ymd_opt(2026, 12, 29).unwrap()
        );
        assert_eq!(&text[found[0].highlight.clone()], "==duas semanas==");
        assert_eq!(found[0].shown_date(2026), "29/12");
        assert_eq!(found[0].shown_date(2027), "29/12/2026");

        let found = notes("==a==%%2026-01-02: sem autor%% ==b==%%Ana Lúcia 2026-01-03: dois%%");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].author, "");
        assert_eq!(found[1].author, "Ana Lúcia");
        for text in [
            "==a==%%2026-02-30: data que não existe%%",
            "==a==%%2026-13-01: x%%",
            "==a==%%recado%%",
            "==a==%% 2026-01-01: x %%",
            "==a== %%2026-01-01: x%%",
            "a%%2026-01-01: x%%",
            "==a==%%2026-01-01:x%%",
            "`==a==`%%2026-01-01: x%%",
        ] {
            assert!(notes(text).is_empty(), "{text:?}");
            // Continua sendo um comentário comum: some.
            assert!(!hidden(text).contains("2026"), "{text:?}");
        }
        // Um `==` dentro do comentário não abre destaque.
        let text = "==a==%%2026-01-01: x == y%% e ==b==%%2026-01-01: z%%";
        assert_eq!(notes(text).len(), 2);
    }

    #[test]
    fn esconder_deixa_uma_marca_no_lugar_de_cada_comentario_de_trecho() {
        let text = "==a==%%2026-01-01: x%% %%y%% ==b==%%2026-01-01: z%%";
        let found = hide_comments(text, true).unwrap();
        assert_eq!(found.notes.len(), 2);
        assert_eq!(
            pieces(&found.text),
            [
                Piece::Text("==a=="),
                Piece::Mark(0),
                Piece::Text("  ==b=="),
                Piece::Mark(1)
            ]
        );
        assert_eq!(without_marks(&found.text), "==a==  ==b==");
    }

    #[test]
    fn resolver_apaga_o_comentario_e_o_destaque_so_se_nada_mudou() {
        let text = "a ==duas ção 🎉==%%Bruno 2026-12-29: x%%, b".to_owned();
        let note = notes(&text).remove(0);
        let mut changed = text.clone();
        changed.insert(0, 'z');
        let before = changed.clone();
        assert!(!resolve(&mut changed, &note));
        assert_eq!(changed, before);
        let mut text = text;
        assert!(resolve(&mut text, &note));
        assert_eq!(text, "a duas ção 🎉, b");
        let crlf = "---\r\nk: v\r\n---\r\n==m==%%2026-01-01: x%%\r\nfim";
        let mut text = crlf.to_owned();
        assert!(resolve(&mut text, &note_at(crlf, crlf.len() - 8).unwrap()));
        assert_eq!(text, "---\r\nk: v\r\n---\r\nm\r\nfim");
    }

    fn comment(text: &str, trecho: &str) -> Result<String, Refusal> {
        let start = text.find(trecho).expect("trecho");
        let mut result = text.to_owned();
        add_comment(
            &mut result,
            start..start + trecho.len(),
            "Ana",
            "ok",
            date(),
        )
        .map(|_| result)
    }

    #[test]
    fn comentar_marca_o_trecho_ou_reaproveita_o_destaque() {
        let mark = "%%Ana 2026-12-30: ok%%";
        assert_eq!(
            comment("um dois três", "dois "),
            Ok(format!("um ==dois=={mark} três"))
        );
        assert_eq!(
            comment("- [ ] pão", "- [ ] pão"),
            Ok(format!("- [ ] ==pão=={mark}"))
        );
        assert_eq!(
            comment("## Título", "## Título"),
            Ok(format!("## ==Título=={mark}"))
        );
        assert_eq!(
            comment("> [!note] a\n> bc", "> bc"),
            Ok(format!("> [!note] a\n> ==bc=={mark}"))
        );
        assert_eq!(
            comment("a ==bcd== e", "c"),
            Ok(format!("a ==bcd=={mark} e"))
        );
        assert_eq!(
            comment("a **b** e", "**b**"),
            Ok(format!("a ==**b**=={mark} e"))
        );
        assert_eq!(
            comment("v [x](u) f", "[x](u)"),
            Ok(format!("v ==[x](u)=={mark} f"))
        );
        for (text, trecho, refusal) in [
            ("a `bc` d", "b", Refusal::Forbidden),
            ("a $bc$ d", "b", Refusal::Forbidden),
            ("```\nbc\n```\n", "bc", Refusal::Forbidden),
            ("    bc\n", "bc", Refusal::Forbidden),
            ("[rótulo](u)", "rótulo", Refusal::Forbidden),
            ("[[Nota]]", "Nota", Refusal::Forbidden),
            ("---\na: bc\n---\n", "bc", Refusal::Forbidden),
            ("a %%bc%% d", "bc", Refusal::Forbidden),
            ("a\nbc", "a\nbc", Refusal::Lines),
            ("a   b", "   ", Refusal::Empty),
            ("==ab== cd", "b== c", Refusal::Partial),
            ("==ab==%%2026-01-01: x%%", "ab", Refusal::Already),
            ("| a | b |\n|---|---|\n", "a | b", Refusal::Table),
        ] {
            assert_eq!(comment(text, trecho), Err(refusal), "{text:?} {trecho:?}");
        }
    }

    #[test]
    fn o_texto_digitado_fica_numa_linha_e_sem_marcas() {
        let mut text = "um dois".to_owned();
        add_comment(&mut text, 0..2, "", "linha\r\noutra %%%% 100%", date()).unwrap();
        assert_eq!(text, "==um==%%2026-12-30: linha outra % 100% %% dois");
        assert_eq!(notes(&text)[0].text, "linha outra % 100%");
        let mut text = "um `a`".to_owned();
        let before = text.clone();
        assert_eq!(
            add_comment(&mut text, 0..2, "", " \n ", date()),
            Err(Refusal::NoMessage)
        );
        assert_eq!(text, before);
    }

    #[test]
    fn tarefas_dentro_de_comentario_nao_contam_na_leitura() {
        let text = "- [ ] a\n\n%%\n- [ ] escondida\n%%\n\n- [x] b\n";
        assert_eq!(visible_tasks(text), [0, 2]);
        assert_eq!(task_markers(text).len(), 3);
    }

    #[test]
    fn as_tres_formas_de_link_sozinho_viram_cartao() {
        let sheet = "https://docs.google.com/spreadsheets/d/1";
        let card = link_line(&format!("[Orçamento **da** obra]({sheet})")).unwrap();
        assert_eq!(card.title, "Orçamento da obra");
        assert_eq!(card.caption, "Google Drive · planilha");
        assert_eq!(card.url, sheet);
        assert_eq!(link_line(sheet).unwrap().title, &sheet[8..]);
        assert_eq!(link_line(&format!(" <{sheet}>\r")).unwrap().url, sheet);
        assert_eq!(
            link_line("http://exemplo.com").unwrap().title,
            "http://exemplo.com"
        );
        for line in [
            "veja https://a.com",
            "https://a.com agora",
            "[x](https://a.com) e",
            "[x](https://a.com) [y](https://b.com)",
            "![x](https://a.com/i.png)",
            "[![x](https://a.com/i.png)](https://b.com)",
            "[x](nota.md)",
            "[x](mailto:a@b.com)",
            "[[Nota]]",
            "https://",
            "ftp://a.com",
            "",
        ] {
            assert_eq!(link_line(line), None, "{line:?}");
        }
    }

    #[test]
    fn o_servico_e_o_do_servidor_verdadeiro() {
        let caption = |url: &str| link_line(url).unwrap().caption;
        assert_eq!(caption("https://github.com/a/b"), "GitHub · repositório");
        assert_eq!(caption("https://GIST.GitHub.com/a"), "GitHub · gist");
        assert_eq!(
            caption("https://www.google.com/maps/place/x"),
            "Google Maps · lugar"
        );
        assert_eq!(
            caption("https://pt.wikipedia.org/wiki/x"),
            "Wikipédia · artigo"
        );
        assert_eq!(caption("https://u:s@trello.com:443/b/x"), "Trello · quadro");
        for url in [
            "https://docs.google.com.golpe.com/spreadsheets",
            "https://golpegithub.com/a/b",
            "https://docs.google.com@golpe.com/x",
            "https://golpe.com\\@docs.google.com/x",
            "https://golpe.com/?u=https://github.com",
            "https://golpe.com#github.com",
            "https://youtu.be/dQw4w9WgXcQ",
        ] {
            let found = caption(url);
            assert!(!found.contains(' '), "{url}: {found}");
        }
        assert_eq!(caption("https://docs.google.com@golpe.com/x"), "golpe.com");
    }

    #[test]
    fn so_o_paragrafo_so_de_links_fora_de_lista_citacao_e_tabela() {
        let text = "https://a.com\n[b](https://b.com)\n\ntexto\nhttps://c.com\n\n- https://d.com\n\n> https://e.com\n\n| https://f.com |\n|---|\n\n```\nhttps://g.com\n```\n\n<https://h.com>\r\n\r\n%%\n\nhttps://i.com\n\n%%\n";
        let found = link_paragraphs(text);
        let urls: Vec<_> = found
            .iter()
            .flat_map(|(_, cards)| cards.iter().map(|card| card.url.as_str()))
            .collect();
        assert_eq!(urls, ["https://a.com", "https://b.com", "https://h.com"]);
        assert_eq!(
            &text[found[0].0.clone()],
            "https://a.com\n[b](https://b.com)"
        );
        assert_eq!(&text[found[1].0.clone()], "<https://h.com>");
        assert!(!may_have_link_lines("um [x](u) e texto https://a.com"));
    }

    #[test]
    fn colunas_pedem_um_callout_filho_direto() {
        let (block, caret) = columns_template(2, "", "\n");
        assert_eq!(
            block,
            "> [!multi-column]\n>\n> > [!note] Coluna 1\n> > \n>\n> > [!note] Coluna 2\n> > "
        );
        assert_eq!(
            &block[..caret],
            "> [!multi-column]\n>\n> > [!note] Coluna 1\n> > "
        );
        assert!(has_column_children(&block));
        assert!(has_column_children("> [!Multi-Column]\r\n> > [!todo]\r\n"));
        assert!(!has_column_children("> [!multi-column]\n> só texto\n"));
        assert!(!has_column_children("> [!multi-column]\n> > citação\n"));
        let text = format!("a\n\n{block}\n\n> > [!multi-column]\n> > > [!note]\n");
        let parsed = Markdown::parse(&text);
        assert_eq!(column_blocks(&text, &parsed.callouts).len(), 1);
    }
}
