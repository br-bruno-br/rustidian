//! Source-preserving Markdown decorations and character-indexed editing commands.
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

pub fn link_at(text: &str, caret: usize) -> Option<String> {
    let byte = text
        .char_indices()
        .nth(caret)
        .map_or(text.len(), |(i, _)| i);
    if let Some((_, target)) = crate::vault::wiki_spans(text)
        .into_iter()
        .find(|(range, _)| range.contains(&byte) || range.end == byte)
    {
        return Some(target);
    }
    Parser::new(text)
        .into_offset_iter()
        .find_map(|(event, range)| {
            if let Event::Start(Tag::Link { dest_url, .. }) = event
                && (range.contains(&byte) || range.end == byte)
            {
                Some(dest_url.into_string())
            } else {
                None
            }
        })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub heading: u8,
    pub strong: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub math: bool,
    pub link: bool,
    pub hidden: bool,
    pub quote: bool,
    pub bullet: bool,
    /// O número de um item de lista numerada (`1.`): recebe o mesmo recuo do marcador.
    pub list_number: bool,
    pub task_marker: bool,
    pub task_checked: bool,
    pub highlight: Option<crate::highlight::Rgba>,
    pub native_highlight: Option<crate::highlight::NativeColor>,
    pub html: crate::inline_style::Style,
    pub property: bool,
    pub image: bool,
    pub marker: bool,
    pub quote_marker: bool,
    pub block_code: bool,
    pub fence: bool,
    pub callout_header: bool,
    pub html_break: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: Style,
}

#[derive(Default)]
pub struct Markdown {
    pub spans: Vec<Span>,
    pub heading_starts: Vec<usize>,
    pub item_starts: Vec<usize>,
    pub quotes: Vec<QuotePrefix>,
    pub setext_markers: Vec<Range<usize>>,
    pub code_blocks: Vec<CodeBlock>,
    pub tables: Vec<crate::tables::Table>,
    pub callouts: Vec<crate::callouts::Callout>,
    pub tasks: Vec<Task>,
    pub highlights: Vec<Range<usize>>,
    pub maths: Vec<crate::math::Span>,
    /// Byte ranges inside `align="center"` HTML.
    pub html_centered: Vec<Range<usize>>,
    /// Lines made only of HTML wrapper tags, each with its newline.
    pub html_tag_lines: Vec<Range<usize>>,
}

#[derive(Clone, Debug)]
pub struct Task {
    pub prefix: Range<usize>,
    pub character: usize,
    pub checked: bool,
}

#[derive(Clone, Debug)]
pub struct CodeBlock {
    pub range: Range<usize>,
    pub opening: Range<usize>,
    pub closing: Option<Range<usize>>,
    pub language: String,
}

impl CodeBlock {
    /// The caller supplies a fenced-block range from the Markdown parser.
    pub fn fenced(text: &str, range: Range<usize>, language: String) -> Self {
        let opening_end = text[range.clone()]
            .find('\n')
            .map_or(range.end, |end| range.start + end);
        let opening = range.start..opening_end;
        let fence = text.as_bytes()[range.start];
        let fence_len = text[opening.clone()]
            .bytes()
            .take_while(|byte| *byte == fence)
            .count();
        let trimmed = text[range.clone()].trim_end_matches(['\r', '\n']);
        let closing = trimmed.rfind('\n').and_then(|line| {
            let last = &trimmed[line + 1..];
            let marker = last.trim_start_matches(' ');
            let count = marker.bytes().take_while(|byte| *byte == fence).count();
            (last.len() - marker.len() <= 3
                && count >= fence_len
                && marker[count..].trim_matches([' ', '\t']).is_empty())
            .then_some(range.start + line + 1..range.start + trimmed.len())
        });
        Self {
            range,
            opening,
            closing,
            language,
        }
    }

    /// Copy the original code bytes, excluding only its Markdown fences.
    pub fn content<'a>(&self, source: &'a str) -> Option<&'a str> {
        source.get(self.content_range(source)?)
    }

    pub fn content_range(&self, source: &str) -> Option<Range<usize>> {
        let start =
            self.opening.end + usize::from(source.as_bytes().get(self.opening.end) == Some(&b'\n'));
        let end = self
            .closing
            .as_ref()
            .map_or(self.range.end, |closing| closing.start);
        source.get(start..end)?;
        Some(start..end)
    }
}

#[derive(Clone, Debug)]
pub struct QuotePrefix {
    pub range: Range<usize>,
    pub depth: usize,
}

#[derive(Clone, Debug)]
pub struct LinkCompletion {
    pub query: String,
    pub range: Range<usize>,
}

pub fn link_completion(text: &str, caret: usize) -> Option<LinkCompletion> {
    link_completion_with(text, caret, || None)
}

/// [`link_completion`] com a análise do mesmo texto já pronta, para o editor não analisar a nota
/// de novo a cada quadro. `parsed` tem de devolver a de `text` (ou nada) e só é chamada quando há
/// um `[[` aberto: saber se a análise é a deste texto custa percorrer a nota.
pub fn link_completion_with<'a>(
    text: &str,
    caret: usize,
    parsed: impl FnOnce() -> Option<&'a Markdown>,
) -> Option<LinkCompletion> {
    let caret = char_byte(text, caret).unwrap_or(text.len());
    let line_start = text[..caret].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[line_start..caret];
    let start = line_start + line.rfind("[[")?;
    let query = &text[start + 2..caret];
    if query.contains("]]")
        || query.contains('|')
        || text[..start]
            .chars()
            .rev()
            .take_while(|c| *c == '\\')
            .count()
            % 2
            == 1
    {
        return None;
    }
    if line[..start - line_start]
        .bytes()
        .filter(|b| *b == b'`')
        .count()
        % 2
        == 1
    {
        return None;
    }
    let owned;
    let parsed = match parsed() {
        Some(parsed) => parsed,
        None => {
            owned = Markdown::parse(text);
            &owned
        }
    };
    if parsed
        .spans
        .iter()
        .any(|span| span.range.contains(&start) && span.style.code)
    {
        return None;
    }
    // Completing in the middle of a closed link replaces it up to its `]]` on this line.
    // A `[[` before that `]]` means it closes another link.
    let rest = &text[caret..];
    let rest = &rest[..rest.find('\n').unwrap_or(rest.len())];
    let end = caret
        + rest
            .find("]]")
            .filter(|&close| !rest[..close].contains("[["))
            .map_or(0, |close| close + 2);
    Some(LinkCompletion {
        query: query.into(),
        range: start..end,
    })
}

pub fn complete_link(text: &mut String, completion: &LinkCompletion, target: &str) -> usize {
    let Some(source) = text
        .get(completion.range.clone())
        .filter(|source| source.starts_with("[["))
    else {
        return text.chars().count();
    };
    let prefix = text[..completion.range.start].chars().count();
    // The `#heading` and `|alias` the link already had stay.
    let heading_chosen = target.contains('#') || completion.query.contains('#');
    let kept = source
        .strip_suffix("]]")
        .and_then(|link| {
            let link = &link[2..];
            let mut from = if heading_chosen {
                link.find('|')?
            } else {
                link.find(['#', '|'])?
            };
            // In a table cell the alias pipe is written `\|`.
            if link[..from].ends_with('\\') {
                from -= 1;
            }
            Some(&link[from..])
        })
        .unwrap_or("");
    let replacement = format!("[[{target}{kept}]]");
    let caret = prefix + replacement.chars().count();
    text.replace_range(completion.range.clone(), &replacement);
    caret
}

#[cfg(test)]
thread_local! {
    /// Quantas vezes este fio analisou uma nota inteira (teste de custo).
    static PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A posição, em caracteres, de cada byte de `bytes` (em ordem crescente), numa passada só.
fn characters_at(text: &str, bytes: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut counted = (0, 0);
    bytes
        .map(|byte| {
            counted = (byte, counted.1 + text[counted.0..byte].chars().count());
            counted.1
        })
        .collect()
}

impl Markdown {
    /// A análise como o modo ao vivo a mostra: `parse` e, num link para um título da própria nota
    /// (`[[#Título]]`), o `#` escondido. Fica fora de `parse` para a análise não mudar.
    pub fn shown(text: &str) -> Self {
        let mut parsed = Self::parse(text);
        let hashes: Vec<usize> = text
            .match_indices("[[#")
            .map(|(at, _)| at + 2)
            .filter(|&hash| !text[hash + 1..].starts_with(['^', '|', ']']))
            .collect();
        if hashes.is_empty() {
            return parsed;
        }
        // Uma passada só pelos trechos, na ordem dos `#`.
        let mut next = 0;
        let mut spans = Vec::with_capacity(parsed.spans.len() + 2 * hashes.len());
        for span in parsed.spans.drain(..) {
            let Span { range, style } = span;
            let mut start = range.start;
            while let Some(&hash) = hashes.get(next)
                && hash < range.end
            {
                next += 1;
                // Só o que a análise tratou como o título visível de um link: dentro de código não
                // há link, e com apelido o `#` já está escondido.
                if hash < start || !style.link || style.hidden || style.code || style.property {
                    continue;
                }
                let mut mark = style;
                (mark.hidden, mark.marker) = (true, true);
                if start < hash {
                    spans.push(Span {
                        range: start..hash,
                        style,
                    });
                }
                spans.push(Span {
                    range: hash..hash + 1,
                    style: mark,
                });
                start = hash + 1;
            }
            if start < range.end {
                spans.push(Span {
                    range: start..range.end,
                    style,
                });
            }
        }
        parsed.spans = spans;
        parsed
    }

    pub fn parse(text: &str) -> Self {
        #[cfg(test)]
        PARSES.with(|parses| parses.set(parses.get() + 1));
        let mut all_maths = Vec::new();
        // Where the code is, from the same pass, so the wiki links need no second parse.
        let mut code = Vec::new();
        let mut styles = Styles::new(text.len());
        let mut heading_starts = Vec::new();
        let mut item_starts = Vec::new();
        let mut setext_markers = Vec::new();
        let mut code_blocks = Vec::new();
        let mut tables = Vec::new();
        let mut callouts = Vec::new();
        let mut tasks = Vec::new();
        let mut mark_stack = Vec::new();
        let mut marks = Vec::new();
        let mut current_item = 0;
        let mut task_positions = text.char_indices().enumerate().peekable();
        let mut table = None;
        for (event, range) in Parser::new_ext(
            text,
            Options::ENABLE_STRIKETHROUGH
                | Options::ENABLE_TABLES
                | Options::ENABLE_TASKLISTS
                | Options::ENABLE_MATH,
        )
        .into_offset_iter()
        {
            all_maths.extend(crate::math::span(text, &event, range.clone()));
            if matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_))) {
                code.push(range.clone());
            }
            match event {
                Event::Start(Tag::Table(alignments)) => {
                    table = Some((range, alignments, Vec::new()));
                }
                Event::Start(Tag::TableHead | Tag::TableRow) => {
                    if let Some((_, _, rows)) = &mut table {
                        rows.push(range);
                    }
                }
                Event::End(TagEnd::Table) => {
                    if let Some((range, alignments, rows)) = table.take()
                        && let Some(table) =
                            crate::tables::Table::from_ranges(text, range, alignments, rows)
                    {
                        tables.push(table);
                    }
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    heading_starts.push(text[..range.start].rfind('\n').map_or(0, |i| i + 1));
                    styles.patch(range.clone(), |s| {
                        s.heading = level as u8;
                        s.strong = true;
                    });
                    let heading = &text[range.clone()];
                    if heading.starts_with('#') {
                        let prefix = heading.bytes().take_while(|b| *b == b'#').count();
                        let space = usize::from(heading.as_bytes().get(prefix) == Some(&b' '));
                        let markers = range.start..range.start + prefix + space;
                        styles.hide(markers.clone());
                        styles.patch(markers, |style| style.marker = true);
                    } else {
                        let trimmed = heading.trim_end();
                        if let Some(underline) = trimmed.rfind('\n') {
                            let markers = range.start + underline + 1..range.start + trimmed.len();
                            setext_markers.push(markers.clone());
                            styles.patch(markers, |style| {
                                *style = Style {
                                    marker: true,
                                    ..Default::default()
                                };
                            });
                        }
                    }
                }
                Event::Start(Tag::Strong) => {
                    styles.patch(range.clone(), |s| s.strong = true);
                    styles.delimit(range, 2);
                }
                Event::Start(Tag::Emphasis) => {
                    styles.patch(range.clone(), |s| s.italic = true);
                    styles.delimit(range, 1);
                }
                Event::Start(Tag::Strikethrough) => {
                    styles.patch(range.clone(), |s| s.strike = true);
                    styles.delimit(range, 2);
                }
                Event::Start(Tag::Link { .. }) => {
                    styles.patch(range.clone(), |s| s.link = true);
                    if let Some(end_label) = text[range.clone()].find("](") {
                        styles.hide(range.start..range.start + 1);
                        styles.hide(range.start + end_label..range.end);
                    }
                }
                Event::Code(_) => {
                    styles.patch(range.clone(), |s| s.code = true);
                    let ticks = text[range.clone()]
                        .bytes()
                        .take_while(|b| *b == b'`')
                        .count();
                    styles.delimit(range, ticks);
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    let line_start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
                    let root = text[line_start..range.start].trim().is_empty()
                        && !styles[range.start].quote;
                    styles.patch(range.clone(), |s| {
                        *s = Style {
                            code: true,
                            block_code: true,
                            quote: s.quote,
                            ..Style::default()
                        };
                    });
                    if let CodeBlockKind::Fenced(language) = kind
                        && root
                    {
                        let block = CodeBlock::fenced(text, range, language.into_string());
                        styles.patch(block.opening.clone(), |style| style.fence = true);
                        if let Some(closing) = &block.closing {
                            styles.patch(closing.clone(), |style| style.fence = true);
                        }
                        code_blocks.push(block);
                    }
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    if let Some(callout) = crate::callouts::Callout::from_range(text, range.clone())
                    {
                        callouts.push(callout);
                    }
                    styles.patch(range, |s| s.quote = true);
                }
                Event::TaskListMarker(checked) => {
                    let start = current_item;
                    let prefix = start..range.end;
                    styles.patch(prefix.clone(), |style| style.task_marker = true);
                    if checked {
                        let end = text[range.end..]
                            .find('\n')
                            .map_or(text.len(), |offset| range.end + offset);
                        // O risco começa na primeira letra, não no espaço depois do `[x]`.
                        let first = end - text[range.end..end].trim_start().len();
                        styles.patch(first..end, |style| style.task_checked = true);
                    }
                    while task_positions
                        .peek()
                        .is_some_and(|(_, (byte, _))| *byte < start)
                    {
                        task_positions.next();
                    }
                    let character = task_positions.peek().unwrap().0;
                    tasks.push(Task {
                        prefix,
                        character,
                        checked,
                    });
                }
                Event::Start(Tag::Item) => {
                    current_item = range.start;
                    item_starts.push(text[..range.start].rfind('\n').map_or(0, |i| i + 1));
                    let item = &text[range.clone()];
                    if item.starts_with("- ") || item.starts_with("* ") || item.starts_with("+ ") {
                        styles.patch(range.start..range.start + 1, |s| {
                            s.bullet = true;
                            s.marker = true;
                        });
                    } else if starts_numbered(item) {
                        styles.patch(range.start..range.start + 1, |s| s.list_number = true);
                    }
                }
                Event::InlineHtml(tag) | Event::Html(tag)
                    if crate::inline_style::is_line_break(&tag) =>
                {
                    let start = range.start + tag.find('<').unwrap();
                    let end = range.start + tag.rfind('>').unwrap() + 1;
                    let end = if text[end..].starts_with('\n') {
                        end + 1
                    } else {
                        end
                    };
                    styles.patch(start..end, |style| {
                        style.hidden = true;
                        style.marker = true;
                        style.html_break = true;
                    });
                }
                Event::InlineHtml(tag) => match crate::inline_style::parse(&tag) {
                    Some(crate::inline_style::Tag::Open(element, style)) => {
                        mark_stack.push((element, range, style));
                    }
                    Some(crate::inline_style::Tag::Close(element)) => {
                        // `<u>` se casa à parte de `<mark>` e `<span>`: cruzados, como em
                        // `<mark>a <u>b</mark> c</u>`, cada um fecha o seu.
                        let underline = crate::inline_style::Element::Underline;
                        if let Some(index) = mark_stack.iter().rposition(|(open, _, _)| {
                            (*open == underline) == (element == underline)
                        }) && mark_stack[index].0 == element
                        {
                            let (_, opening, style) = mark_stack.remove(index);
                            marks.push((opening, range, style));
                        }
                    }
                    None => {}
                },
                _ => {}
            }
        }
        let mut maths = all_maths.clone();
        let mut has_properties = false;
        if let Ok(Some(properties)) = crate::metadata::frontmatter(text) {
            has_properties = true;
            maths.retain(|math| !properties.range.contains(&math.range.start));
            heading_starts.retain(|start| !properties.range.contains(start));
            item_starts.retain(|start| !properties.range.contains(start));
            setext_markers.retain(|range| !properties.range.contains(&range.start));
            code_blocks.retain(|block| !properties.range.contains(&block.range.start));
            tables.retain(|table| !properties.range.contains(&table.range.start));
            callouts.retain(|callout| !properties.range.contains(&callout.range.start));
            tasks.retain(|task| !properties.range.contains(&task.prefix.start));
            styles.patch(properties.range, |style| {
                *style = Style {
                    property: true,
                    ..Default::default()
                }
            });
        }
        let mut highlights = Vec::new();
        let mut opening = None;
        let mut next = 0;
        while let Some(found) = text[next..].find("==") {
            let run = next + found;
            let count = text.as_bytes()[run..]
                .iter()
                .take_while(|byte| **byte == b'=')
                .count();
            next = run + count;
            let escaped = text.as_bytes()[..run]
                .iter()
                .rev()
                .take_while(|byte| **byte == b'\\')
                .count()
                % 2
                == 1;
            if escaped || !matches!(count, 2 | 4) || (count == 4 && opening.is_none()) {
                continue;
            }
            for index in (run..next).step_by(2) {
                if styles[index].code
                    || styles[index].hidden
                    || styles[index].property
                    || maths.iter().any(|math| math.range.contains(&index))
                {
                    continue;
                }
                if let Some(start) = opening.take() {
                    let content = &text[start + 2..index];
                    let native = crate::highlight::NativeColor::prefix(content);
                    let marker_end = start + 2 + native.map_or(0, |(_, size)| size);
                    let content = &text[marker_end..index];
                    if (native.is_some() || !content.trim().is_empty())
                        && !content.contains("\n\n")
                        && !content.contains("\r\n\r\n")
                    {
                        styles.patch(marker_end..index, |style| {
                            style.native_highlight = native.map(|(color, _)| color);
                            style.highlight = native
                                .is_none()
                                .then_some(crate::highlight::Color::Yellow.rgba());
                        });
                        for marker in [start..marker_end, index..index + 2] {
                            styles.hide(marker.clone());
                            styles.patch(marker, |style| style.marker = true);
                        }
                        highlights.push(start..index + 2);
                    } else {
                        opening = Some(index);
                    }
                } else {
                    opening = Some(index);
                }
            }
        }
        marks.sort_by_key(|(opening, _, _)| opening.start);
        for (opening, closing, html) in marks {
            if styles[opening.start].property || styles[closing.start].property {
                continue;
            }
            styles.patch(opening.end..closing.start, |style| {
                style.html.overlay(html);
                if let Some(background) = html.background {
                    style.highlight = Some(background);
                }
            });
            for marker in [opening, closing] {
                styles.hide(marker.clone());
                styles.patch(marker, |style| style.marker = true);
            }
        }
        for callout in &callouts {
            styles.patch(callout.header.clone(), |style| {
                style.callout_header = true;
            });
        }
        // `code_ranges` leaves the properties out and reads footnotes: with neither in the
        // text, the pass above already found the same code.
        let wiki_links = if !text.contains("[[") {
            Vec::new()
        } else if has_properties || text.contains("[^") {
            crate::vault::wiki_spans_outside(text, &all_maths)
        } else {
            #[cfg(test)]
            assert_eq!(code, crate::vault::code_ranges(text), "{text:?}");
            crate::vault::wiki_spans_in(text, &code, &all_maths)
        };
        for (range, _) in wiki_links {
            if maths
                .iter()
                .any(|math| math.range.start < range.end && math.range.end > range.start)
            {
                continue;
            }
            styles.patch(range.clone(), |s| s.link = true);
            let prefix = text[range.start + 2..range.end - 2]
                .find('|')
                .map(|i| i + 3)
                .unwrap_or(2);
            styles.hide(range.start..range.start + prefix);
            styles.hide(range.end - 2..range.end);
            styles.patch(range.start..range.start + 2, |style| style.marker = true);
            styles.patch(range.end - 2..range.end, |style| style.marker = true);
        }
        if text.contains("![") || crate::html_layout::has_image_tag(text) {
            for image in crate::assets::embedded_images(text) {
                if maths.iter().any(|math| {
                    math.range.start < image.range.end && math.range.end > image.range.start
                }) {
                    continue;
                }
                styles.patch(image.range, |style| style.image = true);
            }
        }
        let html = crate::html_layout::scan(text);
        for range in &html.hidden {
            styles.patch(range.clone(), |style| {
                style.hidden = true;
                style.marker = true;
            });
        }
        for range in &html.bold {
            styles.patch(range.clone(), |style| style.strong = true);
        }
        for range in &html.italic {
            styles.patch(range.clone(), |style| style.italic = true);
        }
        let mut quotes = Vec::new();
        let mut offset = 0;
        for line in text.split_inclusive('\n') {
            let bytes = line.as_bytes();
            let mut cursor = 0;
            while bytes
                .get(cursor)
                .is_some_and(|byte| matches!(byte, b' ' | b'\t'))
            {
                cursor += 1;
            }
            let start = cursor;
            let mut depth = 0;
            while bytes.get(cursor) == Some(&b'>')
                && styles.get(offset + cursor).is_some_and(|style| style.quote)
            {
                depth += 1;
                cursor += 1;
                if bytes
                    .get(cursor)
                    .is_some_and(|byte| matches!(byte, b' ' | b'\t'))
                {
                    cursor += 1;
                }
                let mut nested = cursor;
                while bytes.get(nested) == Some(&b' ') {
                    nested += 1;
                }
                if bytes.get(nested) == Some(&b'>')
                    && styles.get(offset + nested).is_some_and(|style| !style.code)
                {
                    cursor = nested;
                } else {
                    break;
                }
            }
            if depth > 0 {
                let range = offset + start..offset + cursor;
                styles.patch(range.clone(), |style| {
                    style.quote_marker = true;
                    style.marker = true;
                    style.code = false;
                });
                quotes.push(QuotePrefix { range, depth });
            }
            offset += line.len();
        }
        heading_starts.dedup();
        item_starts.dedup();
        for math in &maths {
            styles.patch(math.range.clone(), |style| {
                style.math = true;
                style.code = false;
                style.marker = false;
                style.hidden = false;
            });
        }
        Self {
            spans: styles.spans(text, &maths),
            heading_starts,
            item_starts,
            quotes,
            setext_markers,
            code_blocks,
            tables,
            callouts,
            tasks,
            highlights,
            maths,
            html_centered: html.centered,
            html_tag_lines: html.tag_lines,
        }
    }
}

/// O item abre com número e `.` ou `)` (`1. `, `12) `): é de lista numerada.
fn starts_numbered(item: &str) -> bool {
    let digits = item.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0
        && item[digits..].starts_with(['.', ')'])
        && item[digits + 1..]
            .chars()
            .next()
            .is_none_or(|next| next.is_whitespace())
}

/// One style per byte, plus every offset where a patch began or ended: a span
/// can only change there, so building spans compares styles at those offsets
/// instead of at every character.
///
/// A byte holds the index of its style in `palette`, not the style: a style is
/// about ten times the size of the index, and a large note would take and give
/// back megabytes on every parse.
struct Styles {
    ids: Vec<u32>,
    /// May hold a style twice (`intern` only looks at the latest ones), so two
    /// bytes differ only if their styles do, not merely their indices.
    palette: Vec<Style>,
    edge: Vec<bool>,
}

impl Styles {
    fn new(len: usize) -> Self {
        Self {
            ids: vec![0; len],
            palette: vec![Style::default()],
            edge: vec![false; len + 1],
        }
    }

    fn get(&self, index: usize) -> Option<&Style> {
        self.ids.get(index).map(|&id| &self.palette[id as usize])
    }

    /// The index of `style`, looked for among the latest styles only: a note with
    /// thousands of distinct HTML colours must not search all of them each time.
    fn intern(palette: &mut Vec<Style>, style: Style) -> u32 {
        let oldest = palette.len().saturating_sub(32);
        let found = palette[oldest..].iter().rposition(|known| *known == style);
        match found {
            Some(position) => (oldest + position) as u32,
            None => {
                palette.push(style);
                (palette.len() - 1) as u32
            }
        }
    }

    /// `f` must depend only on the style it receives: it runs once for each run
    /// of bytes that share one, not once per byte.
    fn patch(&mut self, range: Range<usize>, f: impl Fn(&mut Style)) {
        self.edge[range.start] = true;
        self.edge[range.end] = true;
        let mut last = None;
        for id in &mut self.ids[range] {
            *id = match last {
                Some((old, new)) if old == *id => new,
                _ => {
                    let mut style = self.palette[*id as usize];
                    f(&mut style);
                    let new = Self::intern(&mut self.palette, style);
                    last = Some((*id, new));
                    new
                }
            };
        }
    }

    fn hide(&mut self, range: Range<usize>) {
        self.patch(range, |s| s.hidden = true);
    }

    fn delimit(&mut self, range: Range<usize>, size: usize) {
        if range.len() >= size * 2 {
            self.hide(range.start..range.start + size);
            self.hide(range.end - size..range.end);
        }
    }

    fn differ(&self, a: usize, b: usize) -> bool {
        self.ids[a] != self.ids[b] && self[a] != self[b]
    }

    /// Maximal runs of one style, also split at math boundaries. Identical to
    /// comparing every character (`spans_per_char`): between two edges no patch
    /// touched any byte, so the style is constant there.
    fn spans(&self, text: &str, maths: &[crate::math::Span]) -> Vec<Span> {
        // Every span ends at an edge, so the list is sized once instead of grown.
        let mut spans = Vec::with_capacity(self.edge.iter().filter(|edge| **edge).count() + 1);
        let mut start = 0;
        let mut math_boundaries = maths
            .iter()
            .flat_map(|math| [math.range.start, math.range.end])
            .peekable();
        let mut pending = false;
        for index in 1..text.len() {
            pending |= self.edge[index];
            if !pending || !text.is_char_boundary(index) {
                continue;
            }
            pending = false;
            while math_boundaries
                .peek()
                .is_some_and(|boundary| *boundary < index)
            {
                math_boundaries.next();
            }
            if self.differ(index, start) || math_boundaries.peek() == Some(&index) {
                spans.push(Span {
                    range: start..index,
                    style: self[start],
                });
                start = index;
            }
        }
        if start < text.len() {
            spans.push(Span {
                range: start..text.len(),
                style: self[start],
            });
        }
        #[cfg(test)]
        assert_eq!(spans, self.spans_per_char(text, maths));
        spans
    }

    /// The original per-character span builder, kept as the oracle for `spans`.
    #[cfg(test)]
    fn spans_per_char(&self, text: &str, maths: &[crate::math::Span]) -> Vec<Span> {
        let mut spans = Vec::new();
        let mut start = 0;
        let mut math_boundaries = maths
            .iter()
            .flat_map(|math| [math.range.start, math.range.end])
            .peekable();
        for (index, _) in text.char_indices().skip(1) {
            while math_boundaries
                .peek()
                .is_some_and(|boundary| *boundary < index)
            {
                math_boundaries.next();
            }
            if self.differ(index, start) || math_boundaries.peek() == Some(&index) {
                spans.push(Span {
                    range: start..index,
                    style: self[start],
                });
                start = index;
            }
        }
        if start < text.len() {
            spans.push(Span {
                range: start..text.len(),
                style: self[start],
            });
        }
        spans
    }
}

impl std::ops::Index<usize> for Styles {
    type Output = Style;
    fn index(&self, index: usize) -> &Style {
        &self.palette[self.ids[index] as usize]
    }
}

/// Both input and output selections use Unicode scalar indices, as egui does.
pub fn wrap(
    text: &mut String,
    selection: Range<usize>,
    opening: &str,
    closing: &str,
) -> Range<usize> {
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    let Some((&start, &end)) = offsets.get(selection.start).zip(offsets.get(selection.end)) else {
        return selection;
    };
    let size = opening.chars().count();
    if wrapped_at(text.as_str(), start, end, opening, closing) {
        text.replace_range(end..end + closing.len(), "");
        text.replace_range(start - opening.len()..start, "");
        selection.start - size..selection.end - size
    } else {
        text.insert_str(end, closing);
        text.insert_str(start, opening);
        selection.start + size..selection.end + size
    }
}

/// A regra que `wrap` usa para desenrolar: `start..end` (bytes) já está entre `opening` e
/// `closing`. Itálico (`*` sozinho) só conta com número ímpar de `*` coladas de cada lado, para
/// não confundir com o negrito.
fn wrapped_at(text: &str, start: usize, end: usize, opening: &str, closing: &str) -> bool {
    // A bold delimiter also starts and ends with `*`. Italic needs an odd
    // number of adjacent stars, so toggling it preserves any bold wrapper.
    let italic = opening == "*" && closing == "*";
    let italic_present = !italic
        || (text[..start]
            .bytes()
            .rev()
            .take_while(|b| *b == b'*')
            .count()
            % 2
            == 1
            && text[end..].bytes().take_while(|b| *b == b'*').count() % 2 == 1);
    text[..start].ends_with(opening) && text[end..].starts_with(closing) && italic_present
}

/// Characters that wrap a selection when typed over it, as in Obsidian: `*` and `_` for
/// emphasis, a backtick for code, `~` for strikethrough and `=` for highlights. Typing the
/// same character again wraps again, so `**` makes bold and `==` a highlight.
pub const WRAP_ON_TYPE: [char; 5] = ['*', '_', '`', '~', '='];

/// Put `marker` on both sides of a selection and return the selection of the same text.
/// Both selections use Unicode scalar indices, as egui does.
pub fn surround(text: &mut String, selection: Range<usize>, marker: char) -> Range<usize> {
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    let Some((&start, &end)) = offsets.get(selection.start).zip(offsets.get(selection.end)) else {
        return selection;
    };
    text.insert(end, marker);
    text.insert(start, marker);
    selection.start + 1..selection.end + 1
}

/// Toggle one parsed task marker while preserving the rest of a note.
pub fn toggle_task(text: &mut String, ordinal: usize) -> bool {
    let body = crate::metadata::frontmatter(text)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    let task = Parser::new_ext(&text[body..], Options::ENABLE_TASKLISTS)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            if let Event::TaskListMarker(checked) = event {
                Some((range, checked))
            } else {
                None
            }
        })
        .nth(ordinal);
    let Some((range, checked)) = task else {
        return false;
    };
    let position = body + range.start + 1;
    text.replace_range(position..position + 1, if checked { " " } else { "x" });
    true
}

/// Indent touched lines without replacing their contents. Selections use characters.
/// A plain caret keeps TextEdit's literal Tab, except inside a Markdown list.
pub fn markdown_indent(
    text: &mut String,
    selection: Range<usize>,
    outdent: bool,
) -> Option<Range<usize>> {
    let byte = |character| {
        text.char_indices()
            .map(|(index, _)| index)
            .chain([text.len()])
            .nth(character)
    };
    let (start, end) = (byte(selection.start)?, byte(selection.end)?);
    if start > end {
        return None;
    }
    let first = text[..start].rfind('\n').map_or(0, |index| index + 1);
    let markdown = Markdown::parse(text);
    if selection.is_empty() && !outdent && !markdown.item_starts.contains(&first) {
        return None;
    }
    // A selection ending at the next line's start does not include that line.
    let end = if end > start && text.as_bytes()[end - 1] == b'\n' {
        end - 1
    } else {
        end
    };
    let last = text[end..]
        .find('\n')
        .map_or(text.len(), |index| end + index);
    let mut edits = Vec::new();
    let mut line_start = first;
    let mut quotes = markdown.quotes.iter().peekable();
    for line in text[first..last].split_inclusive('\n') {
        // Real quote prefixes stay outside the indent; > inside code is ordinary text.
        while quotes
            .peek()
            .is_some_and(|quote| quote.range.start < line_start)
        {
            quotes.next();
        }
        let prefix = quotes
            .peek()
            .filter(|quote| quote.range.start < line_start + line.len())
            .map_or(0, |quote| quote.range.end - line_start);
        let remove = if !outdent {
            0
        } else if line.as_bytes().get(prefix) == Some(&b'\t') {
            1
        } else {
            line[prefix..]
                .bytes()
                .take(4)
                .take_while(|byte| *byte == b' ')
                .count()
        };
        if !outdent || remove > 0 {
            edits.push((line_start + prefix, remove));
        }
        line_start += line.len();
    }
    let characters = characters_at(text, edits.iter().map(|&(position, _)| position));
    let mut result = selection;
    for (&(_, remove), &character) in edits.iter().zip(&characters).rev() {
        for end in [&mut result.start, &mut result.end] {
            if *end >= character {
                *end =
                    character + (*end - character).saturating_sub(remove) + usize::from(!outdent);
            }
        }
    }
    // O texto novo numa passada: trocar linha a linha deslocava o resto da nota a cada vez.
    let mut built = String::with_capacity(text.len() + edits.len());
    let mut copied = 0;
    for &(position, remove) in &edits {
        built.push_str(&text[copied..position]);
        if !outdent {
            built.push('\t');
        }
        copied = position + remove;
    }
    built.push_str(&text[copied..]);
    *text = built;
    Some(result)
}

/// Continue Markdown structure on Enter. Character ranges match the native editor.
pub fn markdown_enter(text: &mut String, selection: Range<usize>) -> Option<Range<usize>> {
    let start = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain([text.len()])
        .nth(selection.start)?;
    let end = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain([text.len()])
        .nth(selection.end)?;
    if start > end || text[start..end].contains('\n') {
        return None;
    }
    // Entre o `\r` e o `\n` de um fim de linha CRLF não há onde escrever: vale o antes do `\r`.
    let (start_cr, end_cr) = (between_crlf(text, start), between_crlf(text, end));
    let (start, end) = (start - usize::from(start_cr), end - usize::from(end_cr));
    let selection = selection.start - usize::from(start_cr)..selection.end - usize::from(end_cr);
    let line_start = text[..start].rfind('\n').map_or(0, |byte| byte + 1);
    let line_end = text[end..].find('\n').map_or(text.len(), |byte| end + byte);
    if Markdown::parse(text)
        .spans
        .iter()
        .any(|span| span.style.code && span.range.contains(&start.saturating_sub(1)))
    {
        return None;
    }
    static PREFIX: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let prefix = PREFIX.get_or_init(|| {
        regex::Regex::new(
            r"^([ \t]*)((?:> ?)*)(?:(?:([-+*])|([0-9]+)([.)]))[ \t]+)?(\[[ xX]\][ \t]+)?",
        )
        .unwrap()
    });
    let line = &text[line_start..line_end];
    let captures = prefix.captures(line)?;
    let prefix_end = captures.get(0)?.end();
    let indent = &captures[1];
    let quote = &captures[2];
    let marker = captures.get(3).or_else(|| captures.get(4));
    if (marker.is_none() && quote.is_empty()) || start < line_start + prefix_end {
        return None;
    }
    if line[prefix_end..].trim().is_empty() {
        let mut remaining = if marker.is_some() {
            format!("{indent}{quote}")
        } else {
            format!(
                "{indent}{}",
                quote
                    .strip_suffix("> ")
                    .or_else(|| quote.strip_suffix('>'))
                    .unwrap_or("")
            )
        };
        let mut cursor = text[..line_start].chars().count() + remaining.chars().count();
        // Leaving a quote needs a blank line after it: the line right below a quote still
        // belongs to it (lazy continuation).
        let left_quote = marker.is_none()
            && !remaining.contains('>')
            && text[..line_start]
                .lines()
                .next_back()
                .is_some_and(|previous| previous.trim_start().starts_with('>'));
        if left_quote {
            let newline = if text[..line_start].ends_with("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            cursor += newline.len();
            remaining.insert_str(0, newline);
        }
        // The `\r` of a CRLF line stays where it was.
        if line.ends_with('\r') {
            remaining.push('\r');
        }
        text.replace_range(line_start..line_end, &remaining);
        return Some(cursor..cursor);
    }
    let mut continuation = format!("{}{indent}{quote}", newline_at(text, end));
    let mut renumber = None;
    if let Some(number) = captures.get(4) {
        let number: u64 = number.as_str().parse().ok()?;
        continuation.push_str(&format!("{}{} ", number.checked_add(1)?, &captures[5]));
        renumber = Some((number, format!("{indent}{quote}"), captures[5].to_owned()));
    } else if let Some(bullet) = captures.get(3) {
        continuation.push_str(bullet.as_str());
        continuation.push(' ');
    }
    if marker.is_some() && captures.get(6).is_some() {
        continuation.push_str("[ ] ");
    }
    let cursor = selection.start + continuation.chars().count();
    text.replace_range(start..end, &continuation);
    if let Some((number, lead, delimiter)) = renumber {
        let tail = line_end + continuation.len() - (end - start);
        let shifted = renumber_after(&text[tail..], &lead, &delimiter, number);
        text.replace_range(tail.., &shifted);
    }
    Some(cursor..cursor)
}

/// After an item is inserted, the items below that continued the old sequence
/// (`old + 1`, `old + 2`, ...) move up by one, so the list never shows two 13s.
/// Nested lines, headings and prose between items are left alone; the first
/// item that broke the sequence ends the shift, as does a shorter-indented item.
fn renumber_after(tail: &str, indent: &str, delimiter: &str, inserted_after: u64) -> String {
    static ITEM: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let item = ITEM.get_or_init(|| {
        regex::Regex::new(r"^([ \t]*(?:> ?)*)(?:([0-9]+)([.)])|[-+*])[ \t]").unwrap()
    });
    let mut expected = inserted_after.saturating_add(1);
    let mut in_fence = false;
    let mut shifting = true;
    let mut result = String::with_capacity(tail.len() + 8);
    for line in tail.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
        }
        if shifting
            && !in_fence
            && let Some(found) = item.captures(line)
        {
            let lead = &found[1];
            if lead == indent {
                match (found.get(2), found.get(3)) {
                    (Some(old), Some(mark))
                        if mark.as_str() == delimiter
                            && old.as_str().parse::<u64>().ok() == Some(expected) =>
                    {
                        let rest = &line[old.end()..];
                        result.push_str(lead);
                        result.push_str(&expected.saturating_add(1).to_string());
                        result.push_str(rest);
                        expected = expected.saturating_add(1);
                        continue;
                    }
                    _ => shifting = false,
                }
            } else if lead.len() < indent.len() {
                shifting = false;
            }
        }
        result.push_str(line);
    }
    result
}

pub fn find_matches(text: &str, needle: &str) -> Vec<Range<usize>> {
    if needle.is_empty() {
        return Vec::new();
    }
    // Scalar-to-byte mapping avoids Unicode lowercase expansion corrupting selections.
    let haystack: Vec<char> = text.chars().collect();
    let needle: Vec<char> = needle.chars().collect();
    if needle.len() > haystack.len() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    let mut start = 0;
    while start + needle.len() <= haystack.len() {
        let hit = haystack[start..start + needle.len()]
            .iter()
            .zip(&needle)
            .all(|(a, b)| a.to_lowercase().eq(b.to_lowercase()));
        if hit {
            matches.push(start..start + needle.len());
            start += needle.len();
        } else {
            start += 1;
        }
    }
    matches
}

/// Se a nota abre (depois das propriedades e de linhas em branco) com um título `# <nome>` igual
/// ao nome do arquivo, sem contar maiúsculas e espaços: o app então não repete o nome em cima.
pub fn opens_with_title(text: &str, title: &str) -> bool {
    let body = crate::metadata::frontmatter(text)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    let Some(first) = text[body..].lines().find(|line| !line.trim().is_empty()) else {
        return false;
    };
    let Some(heading) = first.strip_prefix("# ") else {
        return false;
    };
    let normalize = |text: &str| {
        text.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    !title.trim().is_empty() && normalize(heading.trim_end_matches('#')) == normalize(title)
}

/// Se o byte `byte` cai entre o `\r` e o `\n` de um fim de linha CRLF.
pub fn between_crlf(text: &str, byte: usize) -> bool {
    let bytes = text.as_bytes();
    byte > 0 && bytes.get(byte - 1) == Some(&b'\r') && bytes.get(byte) == Some(&b'\n')
}

/// O fim de linha da linha que contém o byte `byte`; a última, sem quebra, usa o da nota.
fn newline_at(text: &str, byte: usize) -> &'static str {
    let crlf = match text[byte..].find('\n') {
        Some(at) => text[..byte + at].ends_with('\r'),
        None => text.contains("\r\n"),
    };
    if crlf { "\r\n" } else { "\n" }
}

/// O byte de cada índice de caractere (o fim do texto conta).
/// The byte where character `character` starts; `text.len()` right after the last one, `None`
/// past it. It counts whole blocks with `chars().count()` and walks only the last one:
/// `char_indices().nth` reads a big note one character at a time, several times per frame.
pub fn char_byte(text: &str, character: usize) -> Option<usize> {
    let mut start = 0;
    let mut remaining = character;
    while text.len() - start > 1024 {
        let end = text.floor_char_boundary(start + 1024);
        let count = text[start..end].chars().count();
        if remaining < count {
            break;
        }
        remaining -= count;
        start = end;
    }
    text[start..]
        .char_indices()
        .map(|(index, _)| start + index)
        .chain([text.len()])
        .nth(remaining)
}

/// As linhas que a seleção toca, em bytes: do começo da primeira ao fim da última, sem a quebra.
/// Uma seleção que termina no começo de uma linha não inclui essa linha.
fn touched_lines(text: &str, start: usize, end: usize) -> (usize, usize) {
    let first = text[..start].rfind('\n').map_or(0, |index| index + 1);
    let end = if end > start && text.as_bytes()[end - 1] == b'\n' {
        end - 1
    } else {
        end
    };
    let last = text[end..]
        .find('\n')
        .map_or(text.len(), |index| end + index);
    (first, last)
}

/// As linhas de `text` separadas em conteúdo e fim de linha (`\r\n`, `\n` ou nada), com a linha
/// vazia que vem depois da quebra final.
fn content_and_ending(text: &str) -> Vec<(&str, &str)> {
    let mut lines: Vec<_> = text
        .split_inclusive('\n')
        .map(|line| {
            let content = line
                .strip_suffix('\n')
                .map_or(line, |rest| rest.strip_suffix('\r').unwrap_or(rest));
            (content, &line[content.len()..])
        })
        .collect();
    if text.is_empty() || text.ends_with('\n') {
        lines.push(("", ""));
    }
    lines
}

/// Alt+↑/↓: troca as linhas que a seleção toca com a linha de cima ou de baixo, e a seleção vai
/// junto. Só o conteúdo das linhas muda de lugar: cada fim de linha (CRLF, LF ou a falta dele na
/// última) fica onde estava. Nada muda (e volta `None`) na primeira linha para cima ou na última
/// para baixo. Seleções em caracteres, como no editor.
pub fn move_lines(text: &mut String, selection: Range<usize>, up: bool) -> Option<Range<usize>> {
    let (start, end) = (
        char_byte(text, selection.start)?,
        char_byte(text, selection.end)?,
    );
    if start > end {
        return None;
    }
    let (first, last) = touched_lines(text, start, end);
    let line_of = |byte: usize| text[..byte].matches('\n').count();
    let (top, bottom) = (line_of(first), line_of(last));
    let lines = content_and_ending(text);
    // A linha vazia depois da quebra final não conta: mover para ela tiraria o fim de linha
    // do arquivo.
    let written = lines.len() - usize::from(text.is_empty() || text.ends_with('\n'));
    let (from, to) = if up {
        (top.checked_sub(1)?, bottom)
    } else if bottom + 1 < written {
        (top, bottom + 1)
    } else {
        return None;
    };
    let mut order: Vec<usize> = (from..=to).collect();
    if up {
        order.rotate_left(1);
    } else {
        order.rotate_right(1);
    }
    // O começo (em caracteres) de cada linha, antes e depois da troca.
    let mut old_starts = Vec::with_capacity(lines.len());
    let mut at = 0;
    for (content, ending) in &lines {
        old_starts.push(at);
        at += content.chars().count() + ending.len();
    }
    let mut new_starts = old_starts.clone();
    let mut at = old_starts[from];
    let mut rebuilt = String::new();
    for (slot, &source) in (from..=to).zip(&order) {
        new_starts[source] = at;
        at += lines[source].0.chars().count() + lines[slot].1.len();
        rebuilt.push_str(lines[source].0);
        rebuilt.push_str(lines[slot].1);
    }
    // Um ponto anda o mesmo tanto que a sua linha; o que está no começo da linha logo depois do
    // bloco anda com a última linha dele.
    let moved = |character: usize, byte: usize| {
        let line = line_of(byte).clamp(top, bottom);
        character + new_starts[line] - old_starts[line]
    };
    let result = moved(selection.start, start)..moved(selection.end, end);
    let bytes_from: usize = lines[..from]
        .iter()
        .map(|(content, ending)| content.len() + ending.len())
        .sum();
    let length: usize = lines[from..=to]
        .iter()
        .map(|(content, ending)| content.len() + ending.len())
        .sum();
    text.replace_range(bytes_from..bytes_from + length, &rebuilt);
    Some(result)
}

/// Shift+Alt+↑/↓: copia as linhas que a seleção toca logo abaixo delas, com o mesmo fim de linha
/// do arquivo. Para baixo a seleção vai para a cópia; para cima fica na de cima (que passa a ser
/// a cópia), como no VS Code.
pub fn duplicate_lines(
    text: &mut String,
    selection: Range<usize>,
    down: bool,
) -> Option<Range<usize>> {
    let (start, end) = (
        char_byte(text, selection.start)?,
        char_byte(text, selection.end)?,
    );
    if start > end {
        return None;
    }
    let (first, last) = touched_lines(text, start, end);
    let carriage = last < text.len() && text[first..last].ends_with('\r');
    let content_end = last - usize::from(carriage);
    let newline = if carriage || last == text.len() && text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let block = text[first..content_end].to_owned();
    text.insert_str(content_end, &format!("{newline}{block}"));
    if down {
        let shift = block.chars().count() + newline.len();
        Some(selection.start + shift..selection.end + shift)
    } else {
        Some(selection)
    }
}

/// Item 19: o tipo de bloco que a alça arrasta. Título é só a linha dele (não leva a seção), e
/// item de lista leva os subitens e as linhas de continuação.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragKind {
    Paragraph,
    Heading,
    ListItem,
    Quote,
    Code,
    Table,
}

/// Item 19: um bloco que a alça arrasta. `range` são bytes, de linha inteira: do começo da
/// primeira linha ao fim da última (com a quebra dela, se há). Os subitens de um item aparecem
/// também como blocos próprios (`nested`), logo depois do pai; `indent` é o recuo em colunas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragBlock {
    pub range: Range<usize>,
    pub kind: DragKind,
    pub indent: usize,
    pub nested: bool,
}

/// Colunas e bytes do recuo de uma linha (a tabulação vai ao próximo múltiplo de 4).
fn indent_of(line: &str) -> (usize, usize) {
    let (mut columns, mut bytes) = (0, 0);
    for byte in line.bytes() {
        match byte {
            b' ' => columns += 1,
            b'\t' => columns += 4 - columns % 4,
            _ => break,
        }
        bytes += 1;
    }
    (columns, bytes)
}

/// Uma linha de item de lista: o recuo em colunas e a coluna onde o texto do item começa (as
/// linhas recuadas ao menos até ali pertencem a ele, como na dobra de itens de `folding`).
fn item_columns(line: &str) -> Option<(usize, usize)> {
    let (columns, bytes) = indent_of(line);
    let rest = &line[bytes..];
    let raw = rest.as_bytes();
    let marker = match raw.first()? {
        b'-' | b'*' | b'+' => 1,
        b'0'..=b'9' => {
            let digits = raw.iter().take_while(|byte| byte.is_ascii_digit()).count();
            if digits > 9 || !matches!(raw.get(digits), Some(b'.' | b')')) {
                return None;
            }
            digits + 1
        }
        _ => return None,
    };
    if !matches!(raw.get(marker), Some(b' ' | b'\t')) {
        return None;
    }
    let after = &rest[marker..];
    let spaces = after.bytes().take_while(|&byte| byte == b' ').count();
    let padding = if after.trim().is_empty() || spaces == 0 || spaces > 4 {
        1
    } else {
        spaces
    };
    Some((columns, columns + marker + padding))
}

/// Cerca de código: o caractere (`` ` `` ou `~`) e o tamanho.
fn fence_open(line: &str) -> Option<(u8, usize)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let mark = *trimmed.as_bytes().first()?;
    if mark != b'`' && mark != b'~' {
        return None;
    }
    let length = trimmed.bytes().take_while(|&byte| byte == mark).count();
    (length >= 3 && !(mark == b'`' && trimmed[length..].contains('`'))).then_some((mark, length))
}

fn fence_close(line: &str, mark: u8, length: usize) -> bool {
    let trimmed = line.trim_start_matches(' ');
    let count = trimmed.bytes().take_while(|&byte| byte == mark).count();
    line.len() - trimmed.len() <= 3 && count >= length && trimmed[count..].trim().is_empty()
}

fn is_quote_line(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    line.len() - trimmed.len() <= 3 && trimmed.starts_with('>')
}

fn is_heading_line(line: &str) -> bool {
    indent_of(line).0 < 4 && matches!(line_parts(line).kind, Some(BlockKind::Heading(_)))
}

/// A linha de baixo de um título "sublinhado": só `=` ou só `-`.
fn is_setext_underline(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    let body = trimmed.trim_end();
    line.len() - trimmed.len() <= 3
        && !body.is_empty()
        && (body.bytes().all(|byte| byte == b'=') || body.bytes().all(|byte| byte == b'-'))
}

/// A linha de baixo do cabeçalho de uma tabela: só `|`, `:`, `-` e espaços, com ao menos um `-`.
fn is_table_delimiter(line: &str) -> bool {
    line.contains('-')
        && line.contains('|')
        && line
            .bytes()
            .all(|byte| matches!(byte, b'|' | b':' | b'-' | b' ' | b'\t'))
}

/// Item 19: os blocos de `text` que a alça arrasta, na ordem do texto. O front matter fica de
/// fora. Parágrafo, título, citação, bloco de código cercado (linhas em branco de dentro
/// incluídas), tabela e item de lista (com tudo o que está recuado sob ele).
pub fn drag_blocks(text: &str) -> Vec<DragBlock> {
    let front = front_matter_end(text);
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut at = front;
    for line in text[front..].split_inclusive('\n') {
        spans.push((at, at + line.len()));
        at += line.len();
    }
    let body = |line: usize| text[spans[line].0..spans[line].1].trim_end_matches(['\r', '\n']);
    let blank = |line: usize| body(line).trim().is_empty();
    let count = spans.len();
    // A linha depois da última que pertence ao item da linha `first` (recuada até `offset`).
    let item_end = |first: usize, offset: usize| {
        let mut end = first + 1;
        let mut line = first + 1;
        while line < count {
            if blank(line) {
                line += 1;
            } else if indent_of(body(line)).0 >= offset {
                line += 1;
                end = line;
            } else {
                break;
            }
        }
        end
    };
    // Um item numerado só interrompe um parágrafo se começa em 1, como no CommonMark.
    let interrupts = |line: usize| {
        let row = body(line);
        let trimmed = row.trim_start();
        let numbered = trimmed.starts_with(|c: char| c.is_ascii_digit());
        fence_open(row).is_some()
            || is_heading_line(row)
            || is_quote_line(row)
            || item_columns(row).is_some_and(|(columns, _)| {
                columns < 4 && (!numbered || trimmed.starts_with("1.") || trimmed.starts_with("1)"))
            })
    };
    let mut blocks = Vec::new();
    let mut line = 0;
    while line < count {
        if blank(line) {
            line += 1;
            continue;
        }
        let first = body(line);
        let (columns, _) = indent_of(first);
        let start = spans[line].0;
        let (kind, end_line) = if let Some((mark, length)) = fence_open(first) {
            let mut end = line + 1;
            while end < count && !fence_close(body(end), mark, length) {
                end += 1;
            }
            (DragKind::Code, (end + 1).min(count))
        } else if first.contains('|') && line + 1 < count && is_table_delimiter(body(line + 1)) {
            let mut end = line + 2;
            while end < count && !blank(end) && body(end).contains('|') {
                end += 1;
            }
            (DragKind::Table, end)
        } else if let Some((item_indent, offset)) = item_columns(first).filter(|(c, _)| *c < 4) {
            let end = item_end(line, offset);
            blocks.push(DragBlock {
                range: start..spans[end - 1].1,
                kind: DragKind::ListItem,
                indent: item_indent,
                nested: false,
            });
            // Os subitens são blocos também (fora das cercas de código de dentro do item).
            let mut fence: Option<(u8, usize)> = None;
            for inner in line + 1..end {
                let text = body(inner);
                if let Some((mark, length)) = fence {
                    if fence_close(text, mark, length) {
                        fence = None;
                    }
                } else if let Some(opened) = fence_open(text) {
                    fence = Some(opened);
                } else if let Some((indent, offset)) = item_columns(text) {
                    let inner_end = item_end(inner, offset);
                    blocks.push(DragBlock {
                        range: spans[inner].0..spans[inner_end - 1].1,
                        kind: DragKind::ListItem,
                        indent,
                        nested: true,
                    });
                }
            }
            line = end;
            continue;
        } else if is_heading_line(first) {
            (DragKind::Heading, line + 1)
        } else if is_quote_line(first) {
            let mut end = line + 1;
            while end < count && is_quote_line(body(end)) {
                end += 1;
            }
            (DragKind::Quote, end)
        } else {
            let mut end = line + 1;
            while end < count && !blank(end) && !interrupts(end) {
                end += 1;
            }
            let setext = end - line >= 2 && is_setext_underline(body(end - 1));
            (
                if setext {
                    DragKind::Heading
                } else {
                    DragKind::Paragraph
                },
                end,
            )
        };
        blocks.push(DragBlock {
            range: start..spans[end_line - 1].1,
            kind,
            indent: columns,
            nested: false,
        });
        line = end_line;
    }
    blocks
}

/// Item 19: onde o bloco `from` pode cair, como "antes do bloco N" (`blocks.len()` é o fim da
/// nota). Fica de fora o que está dentro do próprio bloco; só item de lista cai dentro de lista
/// (entre subitens): os outros blocos só caem entre blocos do nível de cima.
pub fn drag_slots(blocks: &[DragBlock], from: usize) -> Vec<usize> {
    let Some(source) = blocks.get(from) else {
        return Vec::new();
    };
    let list = source.kind == DragKind::ListItem;
    let mut slots: Vec<usize> = (0..blocks.len())
        .filter(|&index| {
            let block = &blocks[index];
            let inside =
                block.range.start >= source.range.start && block.range.start < source.range.end;
            !inside && (list || !block.nested)
        })
        .collect();
    slots.push(blocks.len());
    slots
}

/// O recuo do item e dos filhos dele mudado de `from` para `to` colunas (só espaços). Linhas em
/// branco ficam como estão.
fn reindent(chunk: &str, from: usize, to: usize) -> String {
    if from == to {
        return chunk.to_owned();
    }
    let mut out = String::with_capacity(chunk.len() + 8);
    for line in chunk.split_inclusive('\n') {
        if line.trim().is_empty() {
            out.push_str(line);
            continue;
        }
        let (columns, bytes) = indent_of(line);
        let shifted = (columns + to).saturating_sub(from);
        out.extend(std::iter::repeat_n(' ', shifted));
        out.push_str(&line[bytes..]);
    }
    out
}

/// A última linha (com quebra) de `text` está em branco, ou `text` está vazio.
fn ends_with_blank_line(text: &str) -> bool {
    let trimmed = text.strip_suffix('\n').unwrap_or(text);
    trimmed[trimmed.rfind('\n').map_or(0, |index| index + 1)..]
        .trim()
        .is_empty()
}

/// A primeira linha de `text` está em branco, ou `text` está vazio.
fn starts_with_blank_line(text: &str) -> bool {
    text[..text.find('\n').unwrap_or(text.len())]
        .trim()
        .is_empty()
}

/// O fim das linhas em branco que começam em `at` (um começo de linha).
fn skip_blank_lines(text: &str, mut at: usize) -> usize {
    while at < text.len() {
        let end = text[at..].find('\n').map_or(text.len(), |i| at + i + 1);
        if !text[at..end].trim().is_empty() {
            break;
        }
        at = end;
    }
    at
}

/// O começo das linhas em branco que terminam em `at` (um começo de linha), sem passar de `floor`.
fn blank_lines_before(text: &str, mut at: usize, floor: usize) -> usize {
    while at > floor {
        let start = text[..at - 1].rfind('\n').map_or(0, |index| index + 1);
        if start < floor || !text[start..at].trim().is_empty() {
            break;
        }
        at = start;
    }
    at
}

/// Item 19: move o bloco `from` para antes do bloco `before` (`blocks.len()` é o fim da nota) e
/// devolve onde ele ficou, em bytes, sem a quebra final. `None` se o destino não vale ou se
/// soltar ali não muda nada. `blocks` tem de ser o `drag_blocks(text)` do mesmo texto.
///
/// Linhas em branco: o bloco sai levando as em branco que o seguiam (ou, sendo o último, as que o
/// antecediam), e chega com uma em branco de cada lado, a menos que já houvesse (o texto que não
/// se mexe fica como está) ou que os dois vizinhos sejam itens de lista, que ficam colados. Se o
/// bloco estava colado entre dois blocos que não são itens (um título entre dois parágrafos), a
/// saída deixa uma linha em branco para que eles não se fundam.
///
/// Recuo: o item chega com o recuo do item diante do qual cai (ou 0, se cai diante de outro tipo
/// de bloco ou no fim da nota); os filhos dele ganham ou perdem o mesmo tanto, então o recuo
/// relativo se mantém. Os fins de linha (`\r\n` ou `\n`) são os da nota.
pub fn move_block(
    text: &mut String,
    blocks: &[DragBlock],
    from: usize,
    before: usize,
) -> Option<Range<usize>> {
    let source = blocks.get(from)?;
    if before > blocks.len() || !drag_slots(blocks, from).contains(&before) {
        return None;
    }
    let front = front_matter_end(text);
    let (first, last) = (source.range.start, source.range.end);
    if first < front || last > text.len() {
        return None;
    }
    let eol = if text
        .find('\n')
        .is_some_and(|index| index > 0 && text.as_bytes()[index - 1] == b'\r')
    {
        "\r\n"
    } else {
        "\n"
    };
    let list = source.kind == DragKind::ListItem;
    let target_indent = if list {
        blocks
            .get(before)
            .filter(|block| block.kind == DragKind::ListItem)
            .map_or(0, |block| block.indent)
    } else {
        source.indent
    };
    let mut moved = reindent(&text[first..last], source.indent, target_indent);
    let shown = moved.trim_end_matches(['\r', '\n']).len();
    if !moved.ends_with('\n') {
        moved.push_str(eol);
    }

    // Tira o bloco e as linhas em branco que o seguiam; o último leva as de antes dele.
    let after = skip_blank_lines(text, last);
    let at_end = after >= text.len();
    let (cut_start, cut_end) = if at_end {
        (blank_lines_before(text, first, front), text.len())
    } else {
        (first, after)
    };
    let place = if before == blocks.len() {
        blocks.iter().map(|block| block.range.end).max()?
    } else {
        blocks[before].range.start
    };
    if place >= last && place <= after && target_indent == source.indent {
        return None;
    }
    let kind_before = blocks[..before]
        .iter()
        .rev()
        .find(|block| !(block.range.start >= first && block.range.start < last))
        .map(|block| block.kind);
    let kind_at = blocks.get(before).map(|block| block.kind);

    // Sem o bloco, os vizinhos que estavam colados não podem se fundir.
    let junction = if at_end || cut_start <= front {
        ""
    } else {
        let previous = blocks[..from].last().map(|block| block.kind);
        let next = blocks[from + 1..]
            .iter()
            .find(|block| block.range.start >= after)
            .map(|block| block.kind);
        let both_list_items =
            previous == Some(DragKind::ListItem) && next == Some(DragKind::ListItem);
        let glued = !(ends_with_blank_line(&text[..cut_start])
            || starts_with_blank_line(&text[cut_end..])
            || both_list_items);
        if glued { eol } else { "" }
    };
    let mut rest = String::with_capacity(text.len() + moved.len() + 8);
    rest.push_str(&text[..cut_start]);
    rest.push_str(junction);
    rest.push_str(&text[cut_end..]);
    let mapped = if place >= cut_end {
        place - (cut_end - cut_start)
    } else {
        place.min(cut_start)
    };
    let at = if mapped >= cut_start {
        mapped + junction.len()
    } else {
        mapped
    };

    let (head, tail) = rest.split_at(at);
    let terminate = if head.is_empty() || head.ends_with('\n') {
        ""
    } else {
        eol
    };
    let glued_list = list && kind_before == Some(DragKind::ListItem);
    let lead = if at <= front || (ends_with_blank_line(head) && terminate.is_empty()) || glued_list
    {
        ""
    } else {
        eol
    };
    let trail = if starts_with_blank_line(tail)
        || list && before < blocks.len() && kind_at == Some(DragKind::ListItem)
    {
        ""
    } else {
        eol
    };
    let start = head.len() + terminate.len() + lead.len();
    let mut result = String::with_capacity(rest.len() + moved.len() + 8);
    result.push_str(head);
    result.push_str(terminate);
    result.push_str(lead);
    result.push_str(&moved);
    result.push_str(trail);
    result.push_str(tail);
    // A nota que não terminava em quebra de linha continua sem ela.
    if !text.ends_with('\n') {
        if result.ends_with("\r\n") {
            result.truncate(result.len() - 2);
        } else if result.ends_with('\n') {
            result.truncate(result.len() - 1);
        }
    }
    if result == *text {
        return None;
    }
    *text = result;
    Some(start..start + shown)
}

/// Ctrl+L, como no Obsidian: em cada linha que a seleção toca, texto comum vira tarefa
/// (`- [ ] `), item de lista vira tarefa, tarefa aberta é marcada e tarefa marcada volta a
/// aberta. O recuo e a citação (`> `) do começo da linha ficam como estão.
pub fn toggle_checklist(text: &mut String, selection: Range<usize>) -> Option<Range<usize>> {
    let (start, end) = (
        char_byte(text, selection.start)?,
        char_byte(text, selection.end)?,
    );
    if start > end {
        return None;
    }
    let (first, last) = touched_lines(text, start, end);
    // (byte, texto inserido, byte trocado), em ordem.
    let mut edits: Vec<(usize, &str, bool)> = Vec::new();
    let mut line_start = first;
    for line in text[first..last].split('\n') {
        let prefix = line
            .char_indices()
            .find(|(_, c)| !matches!(c, ' ' | '\t' | '>'))
            .map_or(line.len(), |(index, _)| index);
        let rest = &line[prefix..];
        let marker = list_marker(rest);
        match marker {
            Some(marker) => {
                let after = &rest[marker..];
                let at = line_start + prefix + marker;
                if after.starts_with("[ ]") {
                    edits.push((at + 1, "x", true));
                } else if after.starts_with("[x]") || after.starts_with("[X]") {
                    edits.push((at + 1, " ", true));
                } else {
                    edits.push((at, "[ ] ", false));
                }
            }
            None => edits.push((line_start + prefix, "- [ ] ", false)),
        }
        line_start += line.len() + 1;
    }
    let caret = selection.is_empty();
    let characters = characters_at(text, edits.iter().map(|&(position, _, _)| position));
    let mut result = selection;
    for (&(_, inserted, replace), &character) in edits.iter().zip(&characters).rev() {
        if replace {
            continue;
        }
        let length = inserted.chars().count();
        // O cursor no começo da linha passa para depois do marcador; uma seleção que começa ali
        // continua pegando a linha inteira.
        if result.start > character || (caret && result.start == character) {
            result.start += length;
        }
        if result.end >= character {
            result.end += length;
        }
    }
    let mut built = String::with_capacity(text.len() + edits.len() * 6);
    let mut copied = 0;
    for &(position, inserted, replace) in &edits {
        built.push_str(&text[copied..position]);
        built.push_str(inserted);
        copied = position + usize::from(replace);
    }
    built.push_str(&text[copied..]);
    *text = built;
    Some(result)
}

/// O tamanho do marcador de lista no começo do texto (`- `, `* `, `+ `, `1. `, `1) `), espaço
/// incluído.
fn list_marker(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if matches!(bytes.first(), Some(b'-' | b'*' | b'+')) && bytes.get(1) == Some(&b' ') {
        return Some(2);
    }
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if (1..=9).contains(&digits)
        && matches!(bytes.get(digits), Some(b'.' | b')'))
        && bytes.get(digits + 1) == Some(&b' ')
    {
        return Some(digits + 2);
    }
    None
}

/// Tipo de bloco de uma linha, para a barra de formatação (Transformar em).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph,
    Heading(u8),
    Bullet,
    Numbered,
    Task,
    Quote,
    CodeBlock,
}

/// O tipo de bloco da linha que contém `character` (índice de caractere). Linha dentro de cerca
/// de código (cercas incluídas) é `CodeBlock`; linha do front matter é `Paragraph`.
pub fn block_kind_at(text: &str, character: usize) -> BlockKind {
    let byte = char_byte(text, character).unwrap_or(text.len());
    let line_start = text[..byte].rfind('\n').map_or(0, |index| index + 1);
    let front = front_matter_end(text);
    if line_start < front {
        return BlockKind::Paragraph;
    }
    let line_end = text[byte..]
        .find('\n')
        .map_or(text.len(), |index| byte + index);
    let in_code = code_blocks(text, front)
        .iter()
        .any(|&(open, close)| open <= line_start && line_start < close);
    if in_code {
        return BlockKind::CodeBlock;
    }
    line_parts(&text[line_start..line_end])
        .kind
        .unwrap_or(BlockKind::Paragraph)
}

/// Transforma cada linha tocada pela seleção em `kind`. Devolve a seleção nova (do início da
/// primeira linha tocada ao fim da última, no texto novo). `None` se nada mudou, se a seleção
/// está no front matter, ou se toca código cercado (exceto para alternar a cerca inteira).
pub fn set_block_kind(
    text: &mut String,
    selection: Range<usize>,
    kind: BlockKind,
) -> Option<Range<usize>> {
    let (start, end) = (
        char_byte(text, selection.start)?,
        char_byte(text, selection.end)?,
    );
    if start > end {
        return None;
    }
    let (first, line_end) = touched_lines(text, start, end);
    let front = front_matter_end(text);
    if first < front {
        return None;
    }
    // O `\r` do fim de linha CRLF fica onde está: só o conteúdo muda.
    let last = line_end - usize::from(text[first..line_end].ends_with('\r'));
    let blocks = code_blocks(text, front);
    let in_code = blocks
        .iter()
        .any(|&(open, close)| open <= last && close > first);
    if kind == BlockKind::CodeBlock {
        if let Some((open, close)) = fence_around(text, first, line_end, &blocks) {
            let block = text[first..last].to_owned();
            let kept = text[..open].chars().count();
            let length = block.chars().count();
            text.replace_range(open..close, &block);
            return Some(kept..kept + length);
        }
        if in_code {
            return None;
        }
        let block = text[first..last].to_owned();
        let newline = newline_at(text, first);
        // O conteúdo começa depois dos três acentos e da quebra.
        let kept = text[..first].chars().count() + 3 + newline.len();
        let length = block.chars().count();
        text.replace_range(first..last, &format!("```{newline}{block}{newline}```"));
        return Some(kept..kept + length);
    }
    if in_code {
        return None;
    }
    let mut number = 0;
    let rendered = text[first..last]
        .split('\n')
        .map(|line| {
            let (content, cr) = line
                .strip_suffix('\r')
                .map_or((line, ""), |content| (content, "\r"));
            format!("{}{cr}", render_line(content, kind, &mut number))
        })
        .collect::<Vec<_>>()
        .join("\n");
    if rendered == text[first..last] {
        return None;
    }
    let kept = text[..first].chars().count();
    let length = rendered.chars().count();
    text.replace_range(first..last, &rendered);
    Some(kept..kept + length)
}

/// Link Markdown externo: `[seleção]()` com o cursor (faixa vazia) entre os parênteses. Se a
/// seleção já parece um endereço (começa com http:// ou https://, sem espaço), vira `[](endereço)`
/// com o cursor entre os colchetes.
pub fn external_link(text: &mut String, selection: Range<usize>) -> Range<usize> {
    let (Some(start), Some(end)) = (
        char_byte(text, selection.start),
        char_byte(text, selection.end),
    ) else {
        return selection;
    };
    if start > end {
        return selection;
    }
    let selected = text[start..end].to_owned();
    let looks_like_address = (selected.starts_with("http://") || selected.starts_with("https://"))
        && !selected.contains(char::is_whitespace);
    let caret = if looks_like_address {
        text.replace_range(start..end, &format!("[]({selected})"));
        selection.start + 1
    } else {
        text.replace_range(start..end, &format!("[{selected}]()"));
        selection.start + selected.chars().count() + 3
    };
    caret..caret
}

/// Tira a formatação inline dentro da seleção e a que a envolve logo por fora. Só saem as marcas
/// que o Markdown reconhece (`inline_delimiters`). Devolve a seleção do mesmo texto, já sem elas.
pub fn clear_inline_formatting(text: &mut String, selection: Range<usize>) -> Range<usize> {
    let (Some(mut start), Some(mut end)) = (
        char_byte(text, selection.start),
        char_byte(text, selection.end),
    ) else {
        return selection;
    };
    if start > end {
        return selection;
    }
    let pairs = inline_delimiters(text);
    while let Some((opening, closing)) = pairs.iter().find(|(opening, closing)| {
        opening.end == start && closing.start == end && !closing.is_empty()
    }) {
        start = opening.start;
        end = closing.end;
    }
    let touched = |mark: &Range<usize>| mark.start < end && mark.end > start;
    let mut cut: Vec<Range<usize>> = pairs
        .iter()
        .filter(|(opening, closing)| touched(opening) || touched(closing))
        .flat_map(|(opening, closing)| [opening.clone(), closing.clone()])
        .filter(|mark| !mark.is_empty())
        .collect();
    cut.sort_by_key(|mark| mark.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for mark in cut {
        match merged.last_mut() {
            Some(last) if mark.start < last.end => last.end = last.end.max(mark.end),
            _ => merged.push(mark),
        }
    }
    let removed_before = |byte: usize| -> usize {
        merged
            .iter()
            .map(|mark| mark.end.min(byte).saturating_sub(mark.start))
            .sum()
    };
    let (new_start, new_end) = (start - removed_before(start), end - removed_before(end));
    for mark in merged.iter().rev() {
        text.replace_range(mark.clone(), "");
    }
    let kept = text[..new_start].chars().count();
    let length = text[new_start..new_end].chars().count();
    kept..kept + length
}

/// Um bloco do menu "/" (item 15): o que a linha vira ao escolher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlashItem {
    Heading(u8),
    Bullet,
    Numbered,
    Task,
    Quote,
    CodeBlock,
    Table,
    Rule,
    Callout,
    /// Um `> [!multi-column]` com este número de colunas.
    Columns(u8),
    /// `$$` em bloco.
    Equation,
    /// Um bloco Mermaid com um modelo pequeno que já desenha.
    Mermaid,
    /// `![[ ]]` para uma imagem; o app escolhe o arquivo e põe o nome dentro.
    Image,
    /// `![[ ]]` para outra nota; o completar de notas do editor assume daí.
    NoteEmbed,
    /// Sumário: uma lista de `[[#Título]]` tirada da nota na hora.
    Contents,
}

/// Uma ação de edição, a mesma para o menu `/`, a barra, o botão direito e a paleta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditTool {
    /// Envolve a seleção com as duas marcas (repetir desfaz).
    Wrap(&'static str, &'static str),
    /// `<u>…</u>`, uma marca por linha.
    Underline,
    ExternalLink,
    ClearFormatting,
    /// Transforma as linhas da seleção (ou a linha vazia do cursor).
    Turn(BlockKind),
    /// Insere um bloco novo no cursor.
    Insert(SlashItem),
    /// Comenta o trecho selecionado.
    Comment,
    /// Resolve o comentário em que o cursor está.
    ResolveComment,
}

impl SlashItem {
    /// Todos os itens, na ordem em que o menu os mostra.
    pub const ALL: [SlashItem; 19] = [
        SlashItem::Heading(1),
        SlashItem::Heading(2),
        SlashItem::Heading(3),
        SlashItem::Heading(4),
        SlashItem::Bullet,
        SlashItem::Numbered,
        SlashItem::Task,
        SlashItem::Quote,
        SlashItem::CodeBlock,
        SlashItem::Table,
        SlashItem::Rule,
        SlashItem::Callout,
        SlashItem::Columns(2),
        SlashItem::Columns(3),
        SlashItem::Equation,
        SlashItem::Mermaid,
        SlashItem::Image,
        SlashItem::NoteEmbed,
        SlashItem::Contents,
    ];

    /// O nome em inglês: a chave do `i18n::t` e a identidade do item nos testes de tela.
    pub fn english(self) -> &'static str {
        match self {
            Self::Heading(1) => "Heading 1",
            Self::Heading(2) => "Heading 2",
            Self::Heading(3) => "Heading 3",
            Self::Heading(_) => "Heading 4",
            Self::Bullet => "Bulleted list",
            Self::Numbered => "Numbered list",
            Self::Task => "Task",
            Self::Quote => "Quote",
            Self::CodeBlock => "Code block",
            Self::Table => "Table",
            Self::Rule => "Divider",
            Self::Callout => "Callout",
            Self::Columns(2) => "2 columns",
            Self::Columns(_) => "3 columns",
            Self::Equation => "Equation block",
            Self::Mermaid => "Mermaid diagram",
            Self::Image => "Image",
            Self::NoteEmbed => "Embedded note",
            Self::Contents => "Table of contents",
        }
    }

    /// O nome mostrado na tela.
    pub fn label(self) -> &'static str {
        crate::i18n::t(self.english())
    }

    /// A marca Markdown que o item escreve, em letra miúda ao lado do nome.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Heading(1) => "#",
            Self::Heading(2) => "##",
            Self::Heading(3) => "###",
            Self::Heading(_) => "####",
            Self::Bullet => "-",
            Self::Numbered => "1.",
            Self::Task => "- [ ]",
            Self::Quote => ">",
            Self::CodeBlock => "```",
            Self::Table => "| |",
            Self::Rule => "---",
            Self::Callout => "> [!note]",
            Self::Columns(_) => "> [!multi-column]",
            Self::Equation => "$$",
            Self::Mermaid => "```mermaid",
            Self::Image | Self::NoteEmbed => "![[ ]]",
            Self::Contents => "[[#]]",
        }
    }
}

/// O `/` digitado e o filtro que veio depois dele, na linha do cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlashQuery {
    /// Do `/` ao cursor, em caracteres.
    pub range: Range<usize>,
    /// O que foi digitado depois da barra.
    pub filter: String,
}

/// Minúsculas e sem acento (só o que o português usa), para casar o filtro com o nome do item.
fn fold_label(text: &str) -> String {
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

/// O menu "/" aberto no cursor: a linha só tem espaços de recuo, a barra e o filtro, o cursor está
/// no fim dela e a linha não é do front matter nem de código cercado. `cursor` em caracteres.
pub fn slash_query(text: &str, cursor: usize) -> Option<SlashQuery> {
    let byte = char_byte(text, cursor)?;
    let line_start = text[..byte].rfind('\n').map_or(0, |index| index + 1);
    let typed = text[line_start..byte].trim_start_matches([' ', '\t']);
    let filter = typed.strip_prefix('/')?;
    // Espaço logo depois da barra: a barra é só texto.
    if filter.starts_with(char::is_whitespace) {
        return None;
    }
    let line_end = text[byte..]
        .find('\n')
        .map_or(text.len(), |index| byte + index);
    if !text[byte..line_end].trim().is_empty() {
        return None;
    }
    let front = front_matter_end(text);
    if line_start < front || in_code_block(text, front, line_start) {
        return None;
    }
    let start = text[..byte - typed.len()].chars().count();
    Some(SlashQuery {
        range: start..cursor,
        filter: filter.to_owned(),
    })
}

/// Os itens que casam com o filtro, sem diferenciar maiúsculas nem acentos.
pub fn slash_items(filter: &str) -> Vec<SlashItem> {
    let wanted = fold_label(filter.trim());
    SlashItem::ALL
        .into_iter()
        .filter(|item| fold_label(item.label()).contains(&wanted))
        .collect()
}

/// Troca a barra e o filtro pelo bloco `item`. Devolve o cursor novo (em caracteres), ou `None`
/// (e o texto intacto) se `query` não bate com o texto.
pub fn apply_slash(text: &mut String, query: &SlashQuery, item: SlashItem) -> Option<usize> {
    let start = char_byte(text, query.range.start)?;
    let end = char_byte(text, query.range.end)?;
    if start >= end || text[start..end].strip_prefix('/')? != query.filter {
        return None;
    }
    let line_start = text[..start].rfind('\n').map_or(0, |index| index + 1);
    let indent = text[line_start..start].to_owned();
    if !indent.chars().all(|c| c == ' ' || c == '\t') {
        return None;
    }
    // A linha de cima, para não colar o bloco novo nela (título "setext", citação que continua).
    let previous = line_start
        .checked_sub(1)
        .map_or("", |at| text[..at].rsplit('\n').next().unwrap_or(""));
    let previous_has_text = !previous.trim().is_empty();
    let previous_is_quote = previous.trim_start().starts_with('>');
    // As linhas novas do bloco seguem o fim de linha da nota.
    let newline = newline_at(text, end);
    let original = text.clone();
    let caret = match item {
        SlashItem::Heading(_)
        | SlashItem::Bullet
        | SlashItem::Numbered
        | SlashItem::Task
        | SlashItem::Quote => {
            let kind = match item {
                SlashItem::Heading(level) => BlockKind::Heading(level),
                SlashItem::Bullet => BlockKind::Bullet,
                SlashItem::Numbered => BlockKind::Numbered,
                SlashItem::Task => BlockKind::Task,
                _ => BlockKind::Quote,
            };
            // As marcas ficam com `set_block_kind`, o mesmo da barra de formatação: a linha ganha
            // um texto provisório, vira o bloco e o texto provisório (o último caractere) sai.
            text.replace_range(start..end, "x");
            let at = text[..start].chars().count();
            let Some(range) = set_block_kind(text, at..at, kind) else {
                *text = original;
                return None;
            };
            let last = char_byte(text, range.end.checked_sub(1)?)?;
            text.replace_range(last..last + 1, "");
            return Some(range.end - 1);
        }
        SlashItem::CodeBlock => {
            text.replace_range(
                start..end,
                &format!("```{newline}{indent}{newline}{indent}```"),
            );
            start + 3 + newline.len() + indent.len()
        }
        SlashItem::Table => {
            let table = crate::tables::blank_table(2, 2)?.replace('\n', newline);
            let (before, after) = crate::tables::block_padding(text, line_start, end);
            let (before, after) = (before.replace('\n', newline), after.replace('\n', newline));
            text.replace_range(line_start..end, &format!("{before}{table}{after}"));
            // O cursor entra na primeira célula do cabeçalho.
            line_start + before.len() + 2
        }
        SlashItem::Rule => {
            // `---` na primeira linha abriria um front matter.
            let marker = if line_start == 0 { "***" } else { "---" };
            let before = if previous_has_text { newline } else { "" };
            let block = format!("{before}{marker}{newline}");
            text.replace_range(line_start..end, &block);
            line_start + block.len()
        }
        SlashItem::Callout => {
            let before = if previous_is_quote { newline } else { "" };
            let block = format!("{before}{indent}> [!note]{newline}{indent}> ");
            text.replace_range(line_start..end, &block);
            line_start + block.len()
        }
        SlashItem::Columns(count) => {
            let (before, after) = breathing(text, line_start, end, newline);
            let (block, caret) = crate::blocks::columns_template(count, &indent, newline);
            text.replace_range(line_start..end, &format!("{before}{block}{after}"));
            // O cursor entra na primeira coluna.
            line_start + before.len() + caret
        }
        SlashItem::Equation => {
            let (before, after) = breathing(text, line_start, end, newline);
            let block = format!("{before}{indent}$${newline}{indent}{newline}{indent}$${after}");
            text.replace_range(line_start..end, &block);
            line_start + before.len() + 2 * indent.len() + 2 + newline.len()
        }
        SlashItem::Mermaid => {
            let head = format!(
                "```mermaid{newline}{indent}flowchart LR{newline}{indent}    A[Início] --> B[Fim]"
            );
            text.replace_range(start..end, &format!("{head}{newline}{indent}```"));
            start + head.len()
        }
        SlashItem::Image | SlashItem::NoteEmbed => {
            text.replace_range(start..end, "![[]]");
            start + "![[".len()
        }
        SlashItem::Contents => {
            let list = table_of_contents(&original)?.replace('\n', newline);
            let (before, after) = breathing(text, line_start, end, newline);
            text.replace_range(line_start..end, &format!("{before}{list}{after}"));
            line_start + before.len() + list.len()
        }
    };
    Some(text[..caret].chars().count())
}

/// A linha que começa em `line_start` tem texto na linha de cima.
fn text_above(text: &str, line_start: usize) -> bool {
    line_start.checked_sub(1).is_some_and(|at| {
        !text[..at]
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .trim()
            .is_empty()
    })
}

/// A linha depois da que contém `byte` existe e tem texto.
fn text_below(text: &str, byte: usize) -> bool {
    text[byte..]
        .split_once('\n')
        .is_some_and(|(_, rest)| !rest.split('\n').next().unwrap_or("").trim().is_empty())
}

/// As linhas em branco que separam do texto vizinho um bloco que toma a linha toda.
fn breathing(
    text: &str,
    line_start: usize,
    end: usize,
    newline: &'static str,
) -> (&'static str, &'static str) {
    let pad = |needed| if needed { newline } else { "" };
    (
        pad(text_above(text, line_start)),
        pad(text_below(text, end)),
    )
}

/// O sumário da nota: uma lista de links para os títulos, recuada por nível. `None` sem título.
/// Os `#` de dentro de código e o front matter não contam.
pub fn table_of_contents(text: &str) -> Option<String> {
    let mut parents: Vec<usize> = Vec::new();
    let mut lines = Vec::new();
    for link in crate::structure::toc_links(text) {
        while parents.last().is_some_and(|&level| level >= link.level) {
            parents.pop();
        }
        // O recuo conta os títulos acima, não os `#`: um salto de nível não vira código.
        let indent = "  ".repeat(parents.len());
        let target = link.target;
        lines.push(match link.alias {
            Some(alias) => format!("{indent}- [[#{target}|{alias}]]"),
            None => format!("{indent}- [[#{target}]]"),
        });
        parents.push(link.level);
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Se há título para o sumário, sem montar a lista.
pub fn has_headings(text: &str) -> bool {
    crate::structure::outline(text)
        .iter()
        .any(|heading| !crate::structure::link_heading(&heading.title).is_empty())
}

/// O byte onde um bloco novo pedido por `selection` (em bytes) começa a ser procurado.
fn block_cursor(text: &str, start: usize, end: usize) -> usize {
    // Uma seleção que termina no começo da linha seguinte fica na linha de cima.
    if end > start && text.as_bytes()[end - 1] == b'\n' {
        end - 1
    } else {
        end
    }
}

/// Os blocos de código que o leitor de Markdown acha a partir de `front`, em bytes de `text`, e
/// se cada um é uma cerca que ficou sem fechamento.
fn markdown_code(text: &str, front: usize) -> Vec<(Range<usize>, bool)> {
    Parser::new_ext(&text[front..], CONTAINERS)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            let Event::Start(Tag::CodeBlock(kind)) = event else {
                return None;
            };
            let range = front + range.start..front + range.end;
            let open =
                matches!(kind, CodeBlockKind::Fenced(_)) && !fence_closed(&text[range.clone()]);
            Some((range, open))
        })
        .collect()
}

/// Se o bloco cercado `block` (da cerca de abertura em diante) termina com a de fechamento.
fn fence_closed(block: &str) -> bool {
    let mut lines = block.trim_end().lines();
    let Some((mark, length)) = lines.next().and_then(|line| fence_open(line.trim_start())) else {
        return false;
    };
    // Numa citação, as linhas seguintes ainda trazem os `>`.
    lines
        .next_back()
        .is_some_and(|line| fence_close(line.trim_start_matches([' ', '\t', '>']), mark, length))
}

/// Se a linha que começa em `line_start` é de um bloco de código. A leitura por linhas basta quase
/// sempre; uma cerca aberta na linha do marcador de lista (`- ```js`) a confunde, e só então vale a
/// pena a análise inteira (o menu "/" pergunta isto a cada quadro).
fn in_code_block(text: &str, front: usize, line_start: usize) -> bool {
    if fence_after_marker(&text[front..line_start]) {
        markdown_code(text, front)
            .iter()
            .any(|(block, _)| block.start <= line_start && line_start < block.end)
    } else {
        code_blocks(text, front)
            .iter()
            .any(|&(open, close)| open <= line_start && line_start < close)
    }
}

/// Se há em `text` uma cerca que abre na mesma linha do marcador de um item de lista.
fn fence_after_marker(text: &str) -> bool {
    text.lines().any(|line| {
        let parts = line_parts(line);
        matches!(
            parts.kind,
            Some(BlockKind::Bullet | BlockKind::Numbered | BlockKind::Task)
        ) && fence_open(parts.content).is_some()
    })
}

/// Se um bloco novo pedido em `selection` cairia dentro de uma cerca de código que não foi
/// fechada: não há "depois do código", e o bloco viraria texto dele. Só a cerca fora de citação e
/// de lista vai até o fim da nota; a de dentro acaba com a citação ou a lista, e o bloco vai depois.
pub fn inside_open_fence(text: &str, selection: Range<usize>) -> bool {
    let (Some(start), Some(end)) = (
        char_byte(text, selection.start),
        char_byte(text, selection.end),
    ) else {
        return false;
    };
    if start > end {
        return false;
    }
    let front = front_matter_end(text);
    let at = block_cursor(text, start, end).max(front);
    let line_end = text[at..].find('\n').map_or(text.len(), |index| at + index);
    let mut depth = 0usize;
    for (event, range) in Parser::new_ext(&text[front..], CONTAINERS).into_offset_iter() {
        match event {
            Event::Start(Tag::BlockQuote(_) | Tag::List(_)) => depth += 1,
            Event::End(TagEnd::BlockQuote(_) | TagEnd::List(_)) => depth -= 1,
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_)))
                if depth == 0
                    && front + range.start <= line_end
                    && !fence_closed(&text[front + range.start..front + range.end]) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// O que o leitor de Markdown precisa ligar para achar citações, listas e código como o app os vê.
const CONTAINERS: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_FOOTNOTES);

/// Até onde vai o que um bloco novo na linha `first..last` não pode partir: a citação ou o callout
/// inteiro; fora deles, o código, a tabela, a equação ou o HTML — e, dentro de uma lista, a lista.
fn enclosing_end(text: &str, front: usize, first: usize, last: usize) -> Option<usize> {
    let (mut quotes, mut lists, mut solids) = (Vec::new(), Vec::new(), Vec::new());
    for (event, range) in Parser::new_ext(&text[front..], CONTAINERS).into_offset_iter() {
        let range = front + range.start..front + range.end;
        match event {
            Event::Start(Tag::BlockQuote(_)) => quotes.push(range),
            Event::Start(Tag::List(_)) => lists.push(range),
            Event::Start(Tag::Table(_) | Tag::HtmlBlock) => solids.push(range),
            _ => {}
        }
    }
    let parsed = Markdown::parse(text);
    solids.extend(parsed.tables.iter().map(|table| table.range.clone()));
    solids.extend(
        parsed
            .maths
            .iter()
            .filter(|math| text[math.range.clone()].starts_with("$$"))
            .map(|math| math.range.clone()),
    );
    let trimmed = |block: &Range<usize>| block.start + text[block.clone()].trim_end().len();
    let touched = |block: &&Range<usize>| block.start <= last && first < trimmed(block);
    if let Some(end) = quotes.iter().filter(touched).map(trimmed).max() {
        return Some(end);
    }
    // Numa cerca aberta, as linhas em branco do fim ainda são dela.
    let code = markdown_code(text, front)
        .into_iter()
        .filter(|(block, open)| {
            let reach = if *open { block.end } else { trimmed(block) };
            // A linha recuada logo depois de uma cerca aberta num item ainda é do código.
            block.start <= last
                && (first < reach
                    || *open && first == reach && text[first..].starts_with([' ', '\t']))
        })
        .map(|(block, _)| block);
    let solid = solids
        .iter()
        .filter(touched)
        .cloned()
        .chain(code)
        .max_by_key(|block| block.end)?;
    let list = lists
        .iter()
        .filter(|list| list.start <= solid.start && solid.start < list.end)
        .map(trimmed)
        .max();
    Some(list.unwrap_or(0).max(trimmed(&solid)))
}

/// Põe o bloco `item` numa linha própria no cursor: na própria linha, se ela está em branco, ou
/// depois dela. Nunca apaga a seleção, nunca cai dentro de código, tabela, equação ou front matter
/// e nunca parte uma citação ou um callout. Devolve o cursor novo (em caracteres); `None` (também
/// numa cerca aberta, ver `inside_open_fence`) deixa o texto como estava.
pub fn insert_block(text: &mut String, selection: Range<usize>, item: SlashItem) -> Option<usize> {
    let (start, end) = (
        char_byte(text, selection.start)?,
        char_byte(text, selection.end)?,
    );
    if start > end || inside_open_fence(text, selection) {
        return None;
    }
    let at = block_cursor(text, start, end);
    let front = front_matter_end(text);
    let in_front = at < front;
    let mut at = at.max(front);
    let line_of = |text: &str, at: usize| {
        let first = text[..at].rfind('\n').map_or(0, |index| index + 1);
        let last = text[at..].find('\n').map_or(text.len(), |index| at + index);
        (first, last)
    };
    let (first, last) = line_of(text, at);
    let enclosing = enclosing_end(text, front, first, last);
    if let Some(end) = enclosing {
        at = end;
    }
    let (line_start, line_end) = line_of(text, at);
    let content_end = line_end - usize::from(text[line_start..line_end].ends_with('\r'));
    let blank = enclosing.is_none() && !in_front && text[line_start..content_end].trim().is_empty();
    let newline = newline_at(text, at);
    let pad = |needed| if needed { newline } else { "" };
    let after = pad(text_below(text, at));
    let original = text.clone();
    // O bloco nasce pelo mesmo caminho do menu "/": uma barra numa linha própria e `apply_slash`.
    let slash = if blank {
        let before = pad(text_above(text, line_start));
        let indent = text[line_start..content_end].to_owned();
        text.replace_range(
            line_start..content_end,
            &format!("{before}{indent}/{after}"),
        );
        line_start + before.len() + indent.len()
    } else {
        text.insert_str(content_end, &format!("{newline}{newline}/{after}"));
        content_end + 2 * newline.len()
    };
    let position = text[..slash].chars().count();
    let query = SlashQuery {
        range: position..position + 1,
        filter: String::new(),
    };
    let caret = apply_slash(text, &query, item);
    if caret.is_none() {
        *text = original;
    }
    caret
}

/// Depois de `insert_block` ou `apply_slash` com [`SlashItem::Image`]: põe `link` dentro do
/// `![[ ]]` e devolve o cursor depois dele.
pub fn fill_embed(text: &mut String, caret: usize, link: &str) -> Option<usize> {
    let byte = char_byte(text, caret)?;
    if !text[..byte].ends_with("![[") || !text[byte..].starts_with("]]") {
        return None;
    }
    text.insert_str(byte, link);
    Some(caret + link.chars().count() + 2)
}

/// "Transformar em" da barra, do botão direito e da paleta: `set_block_kind`, e numa linha vazia
/// (onde não há o que transformar) a marca do bloco, como no menu "/".
pub fn turn_into(
    text: &mut String,
    selection: Range<usize>,
    kind: BlockKind,
) -> Option<Range<usize>> {
    if selection.start == selection.end
        && let Some(caret) = mark_empty_line(text, selection.start, kind)
    {
        return Some(caret..caret);
    }
    set_block_kind(text, selection, kind)
}

fn mark_empty_line(text: &mut String, cursor: usize, kind: BlockKind) -> Option<usize> {
    let item = match kind {
        BlockKind::Heading(level) => SlashItem::Heading(level),
        BlockKind::Bullet => SlashItem::Bullet,
        BlockKind::Numbered => SlashItem::Numbered,
        BlockKind::Task => SlashItem::Task,
        BlockKind::Quote => SlashItem::Quote,
        BlockKind::Paragraph | BlockKind::CodeBlock => return None,
    };
    let byte = char_byte(text, cursor)?;
    let line_start = text[..byte].rfind('\n').map_or(0, |index| index + 1);
    let line_end = text[byte..]
        .find('\n')
        .map_or(text.len(), |index| byte + index);
    let content_end = line_end - usize::from(text[line_start..line_end].ends_with('\r'));
    let line = &text[line_start..content_end];
    if !line.trim().is_empty() {
        return None;
    }
    let indent = line.len();
    let original = text.clone();
    text.insert(content_end, '/');
    let position = text[..line_start + indent].chars().count();
    // `slash_query` recusa front matter e código cercado, onde a marca seria só texto.
    let caret = slash_query(text, position + 1).and_then(|query| apply_slash(text, &query, item));
    if caret.is_none() {
        *text = original;
    }
    caret
}

/// Sublinhado: `<u>…</u>` em cada linha tocada, depois da marca do bloco (lista, título, citação)
/// e, em tabela, célula por célula. Linhas que são só marca (regra, separador, `$$`, `[ref]:`,
/// HTML) ficam como estão. Se todas já estão sublinhadas, tira. `None` (texto intacto) em código,
/// só no front matter ou sem texto para marcar. Seleções em caracteres, como no editor.
pub fn toggle_underline(text: &mut String, selection: Range<usize>) -> Option<Range<usize>> {
    const OPEN: &str = "<u>";
    const CLOSE: &str = "</u>";
    let (start, end) = (
        char_byte(text, selection.start)?,
        char_byte(text, selection.end)?,
    );
    let front = front_matter_end(text);
    // Uma seleção que começa nas propriedades e segue pelo corpo marca só o corpo.
    if start > end || start < front && end <= front {
        return None;
    }
    let start = start.max(front);
    let (first, last) = touched_lines(text, start, end);
    // Uma cerca na linha do marcador de lista engana a leitura por linhas: nesse caso quem pula o
    // código é `UnderlineBlocks`.
    if !fence_after_marker(&text[front..first])
        && code_blocks(text, front)
            .iter()
            .any(|&(open, close)| open <= last && first < close)
    {
        return None;
    }
    let in_code = crate::vault::code_ranges(text).iter().any(|code| {
        [start, end]
            .iter()
            .any(|&at| code.start < at && at < code.end)
    });
    if in_code {
        return None;
    }
    let blocks = UnderlineBlocks::of(text, front);
    if start == end {
        if text[..start].ends_with(OPEN) && text[start..].starts_with(CLOSE) {
            text.replace_range(start..start + CLOSE.len(), "");
            text.replace_range(start - OPEN.len()..start, "");
            let caret = selection.start - OPEN.len();
            return Some(caret..caret);
        }
        if blocks.skips(text, first) {
            return None;
        }
        text.insert_str(start, "<u></u>");
        let caret = selection.start + OPEN.len();
        return Some(caret..caret);
    }
    // O trecho a marcar em cada linha e se ele já está entre as marcas.
    let mut pieces: Vec<(Range<usize>, bool)> = Vec::new();
    let mut next_line = first;
    for line in text[first..last].split('\n') {
        let line_start = next_line;
        next_line += line.len() + 1;
        if blocks.skips(text, line_start) {
            continue;
        }
        let line = line.strip_suffix('\r').unwrap_or(line);
        for segment in blocks.segments(line, line_start) {
            let (mut from, mut to) = (start.max(segment.start), end.min(segment.end));
            // Só espaço: não há o que marcar.
            if from >= to || text[from..to].trim().is_empty() {
                continue;
            }
            let part = &text[from..to];
            from += part.len() - part.trim_start().len();
            to -= part.len() - part.trim_end().len();
            let part = &text[from..to];
            // Marcas que a seleção pegou junto ficam de fora do trecho.
            if part.len() >= OPEN.len() + CLOSE.len()
                && part.starts_with(OPEN)
                && part.ends_with(CLOSE)
                && balanced_underline(&part[OPEN.len()..part.len() - CLOSE.len()])
            {
                from += OPEN.len();
                to -= CLOSE.len();
            } else if part.ends_with(CLOSE) && text[..from].ends_with(OPEN) {
                to -= CLOSE.len();
            } else if part.starts_with(OPEN) && text[to..].starts_with(CLOSE) {
                from += OPEN.len();
            }
            if from >= to {
                continue;
            }
            let marked = text[..from].ends_with(OPEN) && text[to..].starts_with(CLOSE);
            pieces.push((from..to, marked));
        }
    }
    if pieces.is_empty() {
        return None;
    }
    let removing = pieces.iter().all(|(_, marked)| *marked);
    let mut result = String::with_capacity(text.len() + pieces.len() * 7);
    let (mut copied, mut selected) = (0, None::<Range<usize>>);
    for (piece, marked) in &pieces {
        let inner = &text[piece.clone()];
        let from;
        if removing {
            result.push_str(&text[copied..piece.start - OPEN.len()]);
            from = result.len();
            result.push_str(inner);
            copied = piece.end + CLOSE.len();
        } else if *marked {
            result.push_str(&text[copied..piece.start]);
            from = result.len();
            result.push_str(inner);
            copied = piece.end;
        } else {
            result.push_str(&text[copied..piece.start]);
            result.push_str(OPEN);
            from = result.len();
            // Pares menores dentro do trecho se juntam num só.
            if balanced_underline(inner) {
                result.push_str(&inner.replace(OPEN, "").replace(CLOSE, ""));
            } else {
                result.push_str(inner);
            }
            copied = piece.end;
        }
        let to = result.len();
        if !removing && !*marked {
            result.push_str(CLOSE);
        }
        selected = Some(selected.map_or(from, |range| range.start)..to);
    }
    result.push_str(&text[copied..]);
    let selected = selected?;
    let kept = result[..selected.start].chars().count();
    let length = result[selected].chars().count();
    *text = result;
    Some(kept..kept + length)
}

/// Onde o sublinhado não entra, ou entra aos pedaços.
struct UnderlineBlocks {
    /// Código, HTML em bloco e equações `$$` de várias linhas.
    closed: Vec<Range<usize>>,
    tables: Vec<Range<usize>>,
}

impl UnderlineBlocks {
    fn of(text: &str, front: usize) -> Self {
        let parsed = Markdown::parse(text);
        let mut closed: Vec<Range<usize>> = parsed
            .maths
            .iter()
            .filter(|math| {
                let written = &text[math.range.clone()];
                written.starts_with("$$") && written.contains('\n')
            })
            .map(|math| math.range.clone())
            .collect();
        // Código de qualquer jeito: cercado ou recuado, também em citação, callout e lista.
        closed.extend(
            Parser::new_ext(&text[front..], CONTAINERS)
                .into_offset_iter()
                .filter(|(event, _)| {
                    matches!(event, Event::Start(Tag::HtmlBlock | Tag::CodeBlock(_)))
                })
                .map(|(_, range)| front + range.start..front + range.end),
        );
        Self {
            closed,
            tables: parsed
                .tables
                .iter()
                .map(|table| table.range.clone())
                .collect(),
        }
    }

    /// Se a linha que começa em `line_start` é só marca.
    fn skips(&self, text: &str, line_start: usize) -> bool {
        let line = text[line_start..].split(['\r', '\n']).next().unwrap_or("");
        let end = line_start + line.len();
        if self
            .closed
            .iter()
            .any(|block| block.start < end && line_start < block.end)
        {
            return true;
        }
        let bare = line.trim_start_matches([' ', '\t', '>']).trim_end();
        // Definição de link; a de rodapé (`[^1]:`) tem texto depois.
        if bare.starts_with('[') && !bare.starts_with("[[") && !bare.starts_with("[!") {
            let label = bare.find(']').map(|close| &bare[close + 1..]);
            if !bare.starts_with("[^") && label.is_some_and(|rest| rest.starts_with(':')) {
                return true;
            }
        }
        if bare.starts_with("$$") && (bare.len() == 2 || bare.ends_with("$$")) {
            return true;
        }
        // Regra (`---`, `* * *`), sublinhado de título (`===`) e separador de tabela.
        let marks: Vec<char> = bare.chars().filter(|c| !c.is_whitespace()).collect();
        let Some(&first) = marks.first() else {
            return false;
        };
        let repeated = marks.iter().all(|&mark| mark == first);
        let rule = match first {
            '-' | '=' => repeated,
            '*' | '_' => repeated && marks.len() >= 3,
            _ => false,
        };
        rule || marks.contains(&'-') && marks.iter().all(|mark| matches!(mark, '|' | '-' | ':'))
    }

    /// Os trechos de texto da linha: sem as marcas de bloco e, em tabela, uma célula de cada vez.
    fn segments(&self, line: &str, line_start: usize) -> Vec<Range<usize>> {
        let parts = line_parts(line);
        let mut content = line.len() - parts.content.len();
        // `line_parts` para no marcador de lista; uma citação dentro do item ainda é marca.
        if !matches!(parts.kind, Some(BlockKind::Heading(_))) {
            while let Some(after) = quote_prefix(line[content..].trim_start_matches([' ', '\t'])) {
                content = line.len() - after.len();
            }
        }
        let mut end = line.len();
        let rest = &line[content..];
        // O `[!tipo]` de um callout e o `[^1]:` de um rodapé não são texto.
        if rest.starts_with("[!")
            && let Some(close) = rest.find(']')
        {
            let fold = rest[close + 1..].starts_with(['+', '-']);
            content += close + 1 + usize::from(fold);
        } else if rest.starts_with("[^")
            && let Some(close) = rest.find("]:")
        {
            content += close + 2;
        }
        // O identificador de bloco fica fora, senão a referência se perde.
        let shown = line[content..end].trim_end();
        let word = shown.rfind([' ', '\t']).map_or(0, |at| at + 1);
        let is_id = shown[word..].strip_prefix('^').is_some_and(|id| {
            !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
        if is_id {
            end = content + word;
        }
        // Os `#` que fecham um título também.
        if line.trim_start_matches([' ', '\t', '>']).starts_with('#') {
            let shown = line[content..end].trim_end();
            let title = shown.trim_end_matches('#');
            if title.len() < shown.len() && title.ends_with([' ', '\t']) {
                end = content + title.len();
            }
        }
        let table = self
            .tables
            .iter()
            .any(|table| table.start < line_start + line.len() && line_start < table.end);
        let mut segments = Vec::new();
        let mut from = content;
        if table {
            let mut escaped = false;
            for (at, mark) in line[content..end].char_indices() {
                if mark == '|' && !escaped {
                    segments.push(line_start + from..line_start + content + at);
                    from = content + at + 1;
                }
                escaped = mark == '\\' && !escaped;
            }
        }
        segments.push(line_start + from..line_start + end);
        segments
    }
}

/// Cada `</u>` de `part` fecha um `<u>` de dentro dele e nenhum fica aberto.
fn balanced_underline(part: &str) -> bool {
    let mut depth = 0i32;
    for (at, _) in part.match_indices('<') {
        if part[at..].starts_with("<u>") {
            depth += 1;
        } else if part[at..].starts_with("</u>") {
            depth -= 1;
            if depth < 0 {
                return false;
            }
        }
    }
    depth == 0
}

/// Fim do front matter YAML (depois da linha `---` de fechamento), ou `0` sem front matter.
fn front_matter_end(text: &str) -> usize {
    // O BOM de alguns editores do Windows vem antes da primeira linha `---`.
    let unmarked = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(body) = unmarked
        .strip_prefix("---\n")
        .or_else(|| unmarked.strip_prefix("---\r\n"))
    else {
        return 0;
    };
    let mut end = text.len() - body.len();
    for line in body.split_inclusive('\n') {
        end += line.len();
        if line.trim_end() == "---" {
            return end;
        }
    }
    0
}

/// Fim de um bloco de propriedades que o YAML recusou (`title: a: b`), ou `0`. Só vale com uma
/// linha `nome:` no meio: duas linhas divisórias com um título entre elas não são propriedades.
pub(crate) fn broken_properties_end(text: &str) -> usize {
    let end = front_matter_end(text);
    let keyed = text[..end].lines().skip(1).any(|line| {
        line.split_once(':').is_some_and(|(name, _)| {
            !name.is_empty() && !name.starts_with(['#', ' ', '\t', '-', '>'])
        })
    });
    if keyed { end } else { 0 }
}

/// Blocos de código cercados a partir de `from`: (início da linha de abertura, fim da linha de
/// fechamento sem a quebra). Bloco sem fechamento vai até o fim do texto.
fn code_blocks(text: &str, from: usize) -> Vec<(usize, usize)> {
    let mut blocks = Vec::new();
    let mut open = None;
    let mut line_start = from;
    for line in text[from..].split_inclusive('\n') {
        let content = line.trim_end_matches(['\r', '\n']).trim_start();
        match open {
            None => {
                open = fence_open(content).map(|(mark, length)| (line_start, mark, length));
            }
            Some((opening, mark, length)) if fence_close(content, mark, length) => {
                blocks.push((
                    opening,
                    line_start + line.trim_end_matches(['\r', '\n']).len(),
                ));
                open = None;
            }
            _ => {}
        }
        line_start += line.len();
    }
    if let Some((opening, _, _)) = open {
        blocks.push((opening, text.len()));
    }
    blocks
}

/// Se as linhas `first..last` estão exatamente entre uma cerca de abertura (linha antes) e uma de
/// fechamento (linha depois), devolve (início da linha de antes, fim da linha de depois).
fn fence_around(
    text: &str,
    first: usize,
    last: usize,
    blocks: &[(usize, usize)],
) -> Option<(usize, usize)> {
    if first == 0 || last >= text.len() {
        return None;
    }
    let before = text[..first - 1].rfind('\n').map_or(0, |index| index + 1);
    let after = text[last + 1..]
        .find('\n')
        .map_or(text.len(), |index| last + 1 + index);
    let after = after - usize::from(text[..after].ends_with('\r'));
    let (mark, length) = fence_open(text[before..first - 1].trim_start())?;
    let closes = fence_close(text[last + 1..after].trim_start(), mark, length);
    (closes && blocks.contains(&(before, after))).then_some((before, after))
}

/// Partes de uma linha: recuo, prefixo mais externo (o tipo), se há marcador de tarefa e o texto.
struct LineParts<'a> {
    indent: &'a str,
    kind: Option<BlockKind>,
    task: bool,
    content: &'a str,
}

fn line_parts(line: &str) -> LineParts<'_> {
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut rest = &line[indent_len..];
    let mut kind = None;
    let mut task = false;
    while let Some((found, is_task, after)) = take_prefix(rest) {
        if kind.is_none() {
            kind = Some(found);
        }
        task |= is_task;
        rest = after;
        // Só a citação envolve outro bloco. Depois do marcador de lista, apenas um título ainda é
        // prefixo; o que vem depois (`2024.`, `1.` de um título numerado) é texto.
        match found {
            BlockKind::Quote => {}
            BlockKind::Heading(_) => break,
            _ => {
                if let Some((_, after)) = heading_prefix(rest) {
                    rest = after;
                }
                break;
            }
        }
    }
    LineParts {
        indent: &line[..indent_len],
        kind,
        task,
        content: rest,
    }
}

/// Um prefixo de bloco no começo de `rest`: o tipo, se é tarefa, e o que sobra.
fn take_prefix(rest: &str) -> Option<(BlockKind, bool, &str)> {
    if let Some((level, after)) = heading_prefix(rest) {
        Some((BlockKind::Heading(level), false, after))
    } else if let Some(after) = quote_prefix(rest) {
        Some((BlockKind::Quote, false, after))
    } else if let Some(after) = task_prefix(rest) {
        Some((BlockKind::Task, true, after))
    } else if let Some(after) = bullet_prefix(rest) {
        Some((BlockKind::Bullet, false, after))
    } else {
        numbered_prefix(rest).map(|after| (BlockKind::Numbered, false, after))
    }
}

/// `#`×1 a 6 e espaço.
fn heading_prefix(rest: &str) -> Option<(u8, &str)> {
    let hashes = rest.bytes().take_while(|b| *b == b'#').count();
    let after = rest[hashes..].strip_prefix(' ')?;
    (1..=6).contains(&hashes).then_some((hashes as u8, after))
}

/// `>` seguido de um espaço opcional (`>` sozinho também vale).
fn quote_prefix(rest: &str) -> Option<&str> {
    let after = rest.strip_prefix('>')?;
    Some(after.strip_prefix(' ').unwrap_or(after))
}

/// `- [ ] `, `- [x] ` ou `- [X] ` com `-`, `*` ou `+`; o marcador pode acabar a linha.
fn task_prefix(rest: &str) -> Option<&str> {
    let bytes = rest.as_bytes();
    let marker = bytes.len() >= 5
        && matches!(bytes[0], b'-' | b'*' | b'+')
        && bytes[1] == b' '
        && bytes[2] == b'['
        && matches!(bytes[3], b' ' | b'x' | b'X')
        && bytes[4] == b']';
    if !marker {
        return None;
    }
    match bytes.get(5) {
        None => Some(""),
        Some(b' ') => Some(&rest[6..]),
        Some(_) => None,
    }
}

/// `- `, `* ` ou `+ `.
fn bullet_prefix(rest: &str) -> Option<&str> {
    let bytes = rest.as_bytes();
    if matches!(bytes.first(), Some(b'-' | b'*' | b'+')) && bytes.get(1) == Some(&b' ') {
        Some(&rest[2..])
    } else {
        None
    }
}

/// `1. ` ou `1) ` com até nove dígitos.
fn numbered_prefix(rest: &str) -> Option<&str> {
    let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if !(1..=9).contains(&digits) {
        return None;
    }
    let bytes = rest.as_bytes();
    if matches!(bytes.get(digits), Some(b'.' | b')')) && bytes.get(digits + 1) == Some(&b' ') {
        Some(&rest[digits + 2..])
    } else {
        None
    }
}

/// A linha nova para `kind`. Título sai sem recuo; linha em branco fica como está, exceto na
/// citação, que vira `>`. `number` conta as linhas numeradas (sequência por linha tocada).
fn render_line(line: &str, kind: BlockKind, number: &mut usize) -> String {
    let parts = line_parts(line);
    if line.trim().is_empty() {
        return if kind == BlockKind::Quote {
            format!("{}>{}", parts.indent, &line[parts.indent.len()..])
        } else {
            line.to_owned()
        };
    }
    let (indent, content) = (parts.indent, parts.content);
    match kind {
        BlockKind::Paragraph => format!("{indent}{content}"),
        BlockKind::Heading(level) => {
            format!("{} {content}", "#".repeat(usize::from(level.clamp(1, 6))))
        }
        BlockKind::Bullet => format!("{indent}- {content}"),
        BlockKind::Numbered => {
            *number += 1;
            format!("{indent}{}. {content}", *number)
        }
        BlockKind::Task if parts.task => line.to_owned(),
        BlockKind::Task => format!("{indent}- [ ] {content}"),
        BlockKind::Quote => format!("{indent}> {content}"),
        BlockKind::CodeBlock => line.to_owned(),
    }
}

/// Um par de marcas inline em bytes: a abertura e o fechamento. A tag `<mark>` sem par vem com o
/// fechamento vazio.
type Delimiters = (Range<usize>, Range<usize>);

/// Tamanho de uma tag `<mark ...>` ou `</mark>` no começo de `rest`.
fn mark_tag_len(rest: &str) -> Option<usize> {
    if rest.starts_with("</mark>") {
        return Some("</mark>".len());
    }
    let tag = rest.strip_prefix("<mark")?;
    let close = tag.find('>')?;
    let attributes = &tag[..close];
    let plain = attributes.is_empty() || attributes.starts_with(char::is_whitespace);
    (plain && !attributes.contains('<')).then_some("<mark".len() + close + 1)
}

/// Tamanho de um `<u>` ou `</u>` no começo de `rest`.
fn underline_tag_len(rest: &str) -> Option<usize> {
    ["<u>", "</u>"]
        .into_iter()
        .find(|tag| rest.starts_with(tag))
        .map(str::len)
}

/// As marcas inline que o Markdown reconhece em `text`: negrito, itálico, riscado, código,
/// destaque, fórmula e `<mark>`. Um `$` de preço, um `*` de conta ou de lista, `***` e marcas
/// com `\` na frente são texto e não entram.
fn inline_delimiters(text: &str) -> Vec<Delimiters> {
    let mut pairs = Vec::new();
    let mut tags: Vec<Range<usize>> = Vec::new();
    let mut underlines: Vec<Range<usize>> = Vec::new();
    let around = |range: &Range<usize>, size: usize| {
        (range.start..range.start + size, range.end - size..range.end)
    };
    for (event, range) in Parser::new_ext(
        text,
        Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TABLES
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_MATH,
    )
    .into_offset_iter()
    {
        let run = |mark: u8| {
            text[range.clone()]
                .bytes()
                .take_while(|byte| *byte == mark)
                .count()
        };
        match event {
            Event::Start(Tag::Strong) => pairs.push(around(&range, 2)),
            Event::Start(Tag::Emphasis) => pairs.push(around(&range, 1)),
            Event::Start(Tag::Strikethrough) => {
                let size = run(b'~');
                pairs.push(around(&range, size));
            }
            Event::Code(_) => {
                let size = run(b'`');
                pairs.push(around(&range, size));
            }
            Event::InlineHtml(_) | Event::Html(_) => {
                for (at, _) in text[range.clone()].match_indices('<') {
                    let at = range.start + at;
                    if let Some(length) = mark_tag_len(&text[at..]) {
                        tags.push(at..at + length);
                    } else if let Some(length) = underline_tag_len(&text[at..]) {
                        underlines.push(at..at + length);
                    }
                }
            }
            _ => {}
        }
    }
    // `<mark>` e `<u>` se casam cada um com os da própria espécie.
    for tags in [tags, underlines] {
        let mut open: Vec<Range<usize>> = Vec::new();
        for tag in tags {
            if !text[tag.clone()].starts_with("</") {
                open.push(tag);
            } else if let Some(opening) = open.pop() {
                pairs.push((opening, tag));
            } else {
                pairs.push((tag.clone(), tag.end..tag.end));
            }
        }
        pairs.extend(open.into_iter().map(|tag| (tag.clone(), tag.end..tag.end)));
    }
    let parsed = Markdown::parse(text);
    for range in &parsed.highlights {
        let color = crate::highlight::NativeColor::prefix(&text[range.start + 2..range.end - 2])
            .map_or(0, |(_, size)| size);
        pairs.push((
            range.start..range.start + 2 + color,
            range.end - 2..range.end,
        ));
    }
    for math in &parsed.maths {
        let size = if text[math.range.clone()].starts_with("$$") {
            2
        } else {
            1
        };
        pairs.push(around(&math.range, size));
    }
    let front = front_matter_end(text);
    pairs.retain(|(opening, _)| opening.start >= front);
    pairs
}

/// `true` se a seleção está envolvida por `opening`/`closing` do mesmo jeito que `wrap` usa para
/// decidir desenrolar (inclusive a regra do itálico com número ímpar de `*`).
pub fn is_wrapped(text: &str, selection: Range<usize>, opening: &str, closing: &str) -> bool {
    let (Some(start), Some(end)) = (
        char_byte(text, selection.start),
        char_byte(text, selection.end),
    ) else {
        return false;
    };
    start <= end && wrapped_at(text, start, end, opening, closing)
}

#[cfg(test)]
mod span_tests {
    use super::*;

    /// Random notes built from every construct the parser decorates, then
    /// damaged by random single-byte edits; `Styles::spans` checks itself
    /// against the per-character builder on each parse.
    #[test]
    fn edge_spans_match_per_character_spans_on_random_notes() {
        let fragments = [
            "# Heading π\n",
            "## Second **bold** _italic_ ~~gone~~\n",
            "Setext\n===\n",
            "- item [[Note|alias]] and [link](http://x.y)\n",
            "- [x] done `code` and ==mark== and ==red text==\n",
            "* [ ] open <b>html</b> <span style=\"color:#ff0000\">red</span>\n",
            "> quote > nested\n> > deeper\n",
            "> [!note]- Title\n> body\n",
            "```rust\nfn main() { let **not** = \"[[x]]\"; }\n```\n",
            "~~~\nplain\n~~~\n",
            "Inline $a^2 + ==b==$ math and $$\n\\sum_i x_i\n$$\n",
            "![alt](image.png) ![[embed.png|200]]\n",
            "| a | b |\n| - | - |\n| 1 | **2** |\n",
            "متن فارسی با *تاکید* و [[پیوند]]\n",
            "\n",
            "plain line with trailing spaces  \n",
            "line with a \\== escaped marker\n",
        ];
        let mut rng = fastrand::Rng::with_seed(20261027);
        let alphabet: Vec<char> = "ab*_`~=[]()<>|#-$\\!\n π".chars().collect();
        for round in 0..200 {
            let mut text = String::new();
            if round % 3 == 0 {
                text.push_str("---\ntitle: x\ntags: [a, b]\n---\n");
            }
            for _ in 0..rng.usize(1..12) {
                text.push_str(fragments[rng.usize(..fragments.len())]);
            }
            for _ in 0..rng.usize(0..6) {
                let offsets: Vec<_> = text.char_indices().map(|(i, _)| i).collect();
                if offsets.is_empty() {
                    break;
                }
                let at = offsets[rng.usize(..offsets.len())];
                if rng.bool() {
                    text.insert(at, alphabet[rng.usize(..alphabet.len())]);
                } else {
                    let end = text[at..].chars().next().map_or(at, |c| at + c.len_utf8());
                    text.replace_range(at..end, "");
                }
            }
            let spans = Markdown::parse(&text).spans;
            let mut expected_start = 0;
            for span in &spans {
                assert_eq!(span.range.start, expected_start, "{text:?}");
                assert!(text.is_char_boundary(span.range.end), "{text:?}");
                expected_start = span.range.end;
            }
            assert_eq!(expected_start, text.len(), "{text:?}");
        }
    }
}

#[cfg(test)]
mod math_decoration_tests {
    use super::*;

    #[test]
    fn formula_contents_do_not_become_markdown_controls_or_hidden_properties() {
        let source =
            "---\nvalue: '$private$'\n---\n\n$![x](sample.png) [[note]] a==b$\n\n==outside==";
        let parsed = Markdown::parse(source);
        assert_eq!(parsed.maths.len(), 1);
        let math = &parsed.maths[0];
        assert!(source[math.range.clone()].starts_with("$![x]"));
        for span in parsed
            .spans
            .iter()
            .filter(|span| math.range.contains(&span.range.start))
        {
            assert!(span.style.math);
            assert!(
                !span.style.image && !span.style.link && !span.style.marker && !span.style.hidden
            );
        }
        assert_eq!(parsed.highlights.len(), 1);
        assert_eq!(&source[parsed.highlights[0].clone()], "==outside==");
    }

    #[test]
    fn typing_a_marker_over_a_selection_wraps_it_and_keeps_the_selection() {
        let mut text = "a word here".to_string();
        let selection = surround(&mut text, 2..6, '*');
        assert_eq!((text.as_str(), selection.clone()), ("a *word* here", 3..7));
        // A second `*` over the kept selection makes bold; a third, bold italic.
        let selection = surround(&mut text, selection, '*');
        assert_eq!(
            (text.as_str(), selection.clone()),
            ("a **word** here", 4..8)
        );
        surround(&mut text, selection, '*');
        assert_eq!(text, "a ***word*** here");
    }

    #[test]
    fn wrapping_on_type_counts_characters_not_bytes() {
        let mut text = "π یادداشت x".to_string();
        let selection = surround(&mut text, 2..9, '`');
        assert_eq!(text, "π `یادداشت` x");
        assert_eq!(selection, 3..10);
        let mut text = "abc".to_string();
        assert_eq!(surround(&mut text, 1..1, '='), 2..2);
        assert_eq!(text, "a==bc");
    }

    #[test]
    fn only_markdown_markers_wrap_on_type() {
        for marker in ['*', '_', '`', '~', '='] {
            assert!(WRAP_ON_TYPE.contains(&marker));
        }
        assert!(!WRAP_ON_TYPE.contains(&'a') && !WRAP_ON_TYPE.contains(&'['));
    }
}

#[cfg(test)]
mod line_tests {
    use super::*;

    #[test]
    fn char_byte_matches_a_walk_over_the_characters() {
        for text in ["", "a", "π é 你好 🎉", &"ação — 🎉 x\n".repeat(300)] {
            let mut walk: Vec<usize> = text.char_indices().map(|(byte, _)| byte).collect();
            walk.push(text.len());
            for character in 0..walk.len() + 3 {
                assert_eq!(
                    char_byte(text, character),
                    walk.get(character).copied(),
                    "{character} in {text:?}"
                );
            }
        }
    }

    #[test]
    fn links_found_with_the_parser_code_ranges_match_a_second_parse() {
        // `parse` compares both sets of code ranges under `cfg(test)`.
        for text in [
            "[[a]] `[[b]]` [[c]]\n\n```\n[[d]]\n```\n\n    [[e]]\n",
            "> [!note] t\n> `x` [[a]]\n> ~~~\n> [[b]]\n> ~~~\n",
            "- item [[a]]\n\n\t[[b]]\n\n| x |\n|---|\n| `[[c]]` [[d\\|e]] |\n",
            "$`$ [[a]] `$` \\[[b]] \\\\[[c]] `]]` [[d `]]` e]]\n",
            "---\nk: v\n---\n\n`[[a]]` [[b]]\n",
            "x[^1] [[a]]\n\n[^1]: `[[b]]`\n",
        ] {
            let parsed = Markdown::parse(text);
            let linked: Vec<usize> = crate::vault::wiki_spans(text)
                .iter()
                .map(|(range, _)| range.end - 3)
                .collect();
            for byte in linked {
                assert!(
                    parsed
                        .spans
                        .iter()
                        .any(|span| span.range.contains(&byte) && span.style.link),
                    "{byte} in {text:?}"
                );
            }
        }
    }

    fn run(
        text: &str,
        selection: Range<usize>,
        edit: impl Fn(&mut String, Range<usize>) -> Option<Range<usize>>,
    ) -> (String, Option<Range<usize>>) {
        let mut text = text.to_owned();
        let result = edit(&mut text, selection);
        (text, result)
    }

    #[test]
    fn mover_linha_troca_com_a_vizinha_e_leva_a_selecao() {
        let up = |t: &mut String, s| move_lines(t, s, true);
        let down = |t: &mut String, s| move_lines(t, s, false);
        assert_eq!(run("a\nbé\nc", 3..3, up), ("bé\na\nc".into(), Some(1..1)));
        assert_eq!(run("a\nbé\nc", 3..3, down), ("a\nc\nbé".into(), Some(5..5)));
        // Duas linhas selecionadas andam juntas; a seleção que termina no começo de uma linha
        // não a leva.
        assert_eq!(
            run("1\n2\n3\n4", 2..6, down),
            ("1\n4\n2\n3".into(), Some(4..8))
        );
        assert_eq!(
            run("1\n2\n3\n", 0..4, down),
            ("3\n1\n2\n".into(), Some(2..6))
        );
        // Nas pontas nada muda.
        assert_eq!(run("a\nb", 0..0, up), ("a\nb".into(), None));
        assert_eq!(run("a\nb", 2..3, down), ("a\nb".into(), None));
        // A linha vazia depois da quebra final não é vizinha: o arquivo continua terminando nela.
        assert_eq!(run("a\nb\n", 2..2, down), ("a\nb\n".into(), None));
        // Ida e volta devolve o texto.
        let mut text = String::from("x\ny\nz\n");
        let s = move_lines(&mut text, 2..3, true).unwrap();
        move_lines(&mut text, s, false).unwrap();
        assert_eq!(text, "x\ny\nz\n");
    }

    #[test]
    fn duplicar_linha_copia_abaixo() {
        let down = |t: &mut String, s| duplicate_lines(t, s, true);
        let up = |t: &mut String, s| duplicate_lines(t, s, false);
        assert_eq!(
            run("a\nbé\nc", 3..4, down),
            ("a\nbé\nbé\nc".into(), Some(6..7))
        );
        assert_eq!(
            run("a\nbé\nc", 3..4, up),
            ("a\nbé\nbé\nc".into(), Some(3..4))
        );
        assert_eq!(run("só", 0..2, down), ("só\nsó".into(), Some(3..5)));
        assert_eq!(
            run("1\n2\n", 0..3, down),
            ("1\n2\n1\n2\n".into(), Some(4..7))
        );
    }

    #[test]
    fn mover_e_duplicar_linha_deixam_o_fim_de_linha_no_lugar() {
        let up = |t: &mut String, s| move_lines(t, s, true);
        let down = |t: &mut String, s| move_lines(t, s, false);
        let copy = |t: &mut String, s| duplicate_lines(t, s, true);
        // A última linha não tem quebra: o CRLF continua entre as duas.
        assert_eq!(run("a\r\nb", 3..3, up), ("b\r\na".into(), Some(0..0)));
        assert_eq!(run("a\r\nb", 0..0, down), ("b\r\na".into(), Some(3..3)));
        assert_eq!(
            run("um\r\ndois\r\ntres", 4..8, down),
            ("um\r\ntres\r\ndois".into(), Some(10..14))
        );
        assert_eq!(
            run("a\r\nb", 3..3, copy),
            ("a\r\nb\r\nb".into(), Some(6..6))
        );
        assert_eq!(
            run("a\r\nb\r\n", 0..0, copy),
            ("a\r\na\r\nb\r\n".into(), Some(3..3))
        );
    }

    #[test]
    fn completar_no_meio_de_um_link_troca_ate_o_fechamento() {
        for (source, caret, target, expected) in [
            ("[[Alvo|apelido]] fim", 4, "Outra", "[[Outra|apelido]] fim"),
            ("[[Alvo#Título]]", 4, "Outra", "[[Outra#Título]]"),
            ("[[Alvo#T|a]]", 4, "Outra", "[[Outra#T|a]]"),
            ("| [[Alvo\\|a]] |", 6, "Outra", "| [[Outra\\|a]] |"),
            ("[[Alvo]] e [[B]]", 4, "Outra", "[[Outra]] e [[B]]"),
            // O `]]` é do link seguinte: não é consumido.
            ("[[Al e [[B]]", 4, "Outra", "[[Outra]] e [[B]]"),
            // Nem o de outra linha.
            ("[[Al\nx]]", 4, "Outra", "[[Outra]]\nx]]"),
            // Quem completa o título escolhe o título.
            ("[[Nota#Se|a]]", 9, "Nota#Seção", "[[Nota#Seção|a]]"),
        ] {
            let mut text = source.to_owned();
            let completion = link_completion(&text, caret).unwrap();
            complete_link(&mut text, &completion, target);
            assert_eq!(text, expected, "{source:?}");
        }
    }

    #[test]
    fn enter_em_citacao_vazia_sai_dela_com_uma_linha_em_branco() {
        for (source, caret, expected, expected_caret) in [
            ("> a\n> ", 6, "> a\n\n", 5),
            ("> a\n> \ntexto", 6, "> a\n\n\ntexto", 5),
            ("> a\r\n> \r\ntexto", 7, "> a\r\n\r\n\r\ntexto", 7),
            // Um nível por vez: a citação de dentro só desce um.
            ("> > a\n> > ", 10, "> > a\n> ", 8),
        ] {
            let mut text = source.to_owned();
            let range = markdown_enter(&mut text, caret..caret).unwrap();
            assert_eq!(
                (text.as_str(), range),
                (expected, expected_caret..expected_caret),
                "{source:?}"
            );
        }
    }

    #[test]
    fn ctrl_l_cria_marca_e_desmarca_tarefas() {
        let toggle = |t: &mut String, s| toggle_checklist(t, s);
        assert_eq!(
            run("comprar pão", 3..3, toggle),
            ("- [ ] comprar pão".into(), Some(9..9))
        );
        assert_eq!(
            run("- [ ] pão", 7..7, toggle),
            ("- [x] pão".into(), Some(7..7))
        );
        assert_eq!(
            run("- [x] pão", 7..7, toggle),
            ("- [ ] pão".into(), Some(7..7))
        );
        assert_eq!(run("- pão", 3..3, toggle), ("- [ ] pão".into(), Some(7..7)));
        assert_eq!(
            run("1. pão", 3..3, toggle),
            ("1. [ ] pão".into(), Some(7..7))
        );
        assert_eq!(
            run("\t- [X] pão", 0..0, toggle),
            ("\t- [ ] pão".into(), Some(0..0))
        );
        assert_eq!(
            run("> nota", 2..2, toggle),
            ("> - [ ] nota".into(), Some(8..8))
        );
        assert_eq!(run("", 0..0, toggle), ("- [ ] ".into(), Some(6..6)));
        // Várias linhas de uma vez, cada uma no seu passo.
        assert_eq!(
            run("pão\n- [ ] leite\n- [x] café", 0..21, toggle),
            ("- [ ] pão\n- [x] leite\n- [ ] café".into(), Some(0..27))
        );
    }

    #[test]
    fn o_titulo_repetido_e_o_primeiro_h1_igual_ao_nome() {
        assert!(opens_with_title(
            "# Plano da vitrine\n\ntexto",
            "Plano da vitrine"
        ));
        assert!(opens_with_title(
            "\n\n#  plano  da Vitrine \n",
            "Plano da vitrine"
        ));
        assert!(opens_with_title("---\ntags: [a]\n---\n# Nota\n", "Nota"));
        assert!(!opens_with_title("texto\n# Nota\n", "Nota"));
        assert!(!opens_with_title("## Nota\n", "Nota"));
        assert!(!opens_with_title("# Outra\n", "Nota"));
        assert!(!opens_with_title("", "Nota"));
    }
}

#[cfg(test)]
mod format_tests {
    use super::*;

    /// Faixa em caracteres da primeira ocorrência de `needle` em `text`.
    fn sel(text: &str, needle: &str) -> Range<usize> {
        let byte = text.find(needle).unwrap();
        let start = text[..byte].chars().count();
        start..start + needle.chars().count()
    }

    fn set(text: &str, selection: Range<usize>, kind: BlockKind) -> (String, Option<Range<usize>>) {
        let mut text = text.to_owned();
        let result = set_block_kind(&mut text, selection, kind);
        (text, result)
    }

    fn clear(text: &str, selection: Range<usize>) -> (String, Range<usize>) {
        let mut text = text.to_owned();
        let result = clear_inline_formatting(&mut text, selection);
        (text, result)
    }

    #[test]
    fn barra_bloco_envolve_varias_linhas_e_guarda_o_recuo() {
        assert_eq!(
            set("a\nb\nc", 0..5, BlockKind::Bullet),
            ("- a\n- b\n- c".into(), Some(0..11))
        );
        assert_eq!(
            set("  a\n\tb", 0..6, BlockKind::Bullet),
            ("  - a\n\t- b".into(), Some(0..10))
        );
        // Seleção que termina no começo de uma linha não leva essa linha.
        assert_eq!(
            set("a\nb\nc", 0..2, BlockKind::Bullet),
            ("- a\nb\nc".into(), Some(0..3))
        );
    }

    #[test]
    fn barra_bloco_numerada_segue_a_sequencia_e_pula_linhas_em_branco() {
        assert_eq!(
            set("3) x\n9. y", 0..9, BlockKind::Numbered),
            ("1. x\n2. y".into(), Some(0..9))
        );
        assert_eq!(
            set("a\n\nb", 0..4, BlockKind::Numbered),
            ("1. a\n\n2. b".into(), Some(0..10))
        );
    }

    #[test]
    fn barra_bloco_citacao_com_linha_em_branco_continua_o_bloco() {
        assert_eq!(
            set("a\n\nb", 0..4, BlockKind::Quote),
            ("> a\n>\n> b".into(), Some(0..9))
        );
        assert_eq!(
            set("> a\n> b", 0..7, BlockKind::Quote),
            ("> a\n> b".into(), None)
        );
    }

    #[test]
    fn barra_bloco_titulo_tira_recuo_e_paragrafo_tira_prefixos() {
        assert_eq!(
            set("  - a\n- b", 0..9, BlockKind::Heading(2)),
            ("## a\n## b".into(), Some(0..9))
        );
        assert_eq!(
            set("## Oi\n- x", 0..9, BlockKind::Paragraph),
            ("Oi\nx".into(), Some(0..4))
        );
        assert_eq!(
            set("# a", 0..3, BlockKind::Heading(2)),
            ("## a".into(), Some(0..4))
        );
        assert_eq!(
            set("# a", 0..3, BlockKind::Heading(1)),
            ("# a".into(), None)
        );
    }

    #[test]
    fn barra_bloco_tarefa_marcada_fica_como_esta() {
        assert_eq!(
            set("a\n- [x] b\n* c", 0..13, BlockKind::Task),
            ("- [ ] a\n- [x] b\n- [ ] c".into(), Some(0..23))
        );
        assert_eq!(
            set("- [ ] a\n- [X] b", 0..15, BlockKind::Task),
            ("- [ ] a\n- [X] b".into(), None)
        );
        assert_eq!(
            set("1. a", 0..4, BlockKind::Task),
            ("- [ ] a".into(), Some(0..7))
        );
    }

    #[test]
    fn barra_bloco_mesmo_tipo_nao_muda_nada() {
        assert_eq!(
            set("- a\n- b", 0..7, BlockKind::Bullet),
            ("- a\n- b".into(), None)
        );
        assert_eq!(set("a", 0..1, BlockKind::Paragraph), ("a".into(), None));
        assert_eq!(set("", 0..0, BlockKind::Paragraph), ("".into(), None));
        // Seleção além do fim do texto não faz nada.
        assert_eq!(set("a", 0..5, BlockKind::Bullet), ("a".into(), None));
    }

    #[test]
    fn barra_bloco_acentos_e_emoji_contam_caracteres() {
        assert_eq!(
            set("é 🦀\nbé", 0..3, BlockKind::Bullet),
            ("- é 🦀\nbé".into(), Some(0..5))
        );
        // Cursor em "bé" (caractere 5): a linha inteira vira título, a faixa conta caracteres.
        assert_eq!(
            set("é 🦀\nbé", 5..5, BlockKind::Heading(1)),
            ("é 🦀\n# bé".into(), Some(4..8))
        );
    }

    #[test]
    fn barra_bloco_alterna_cerca_de_codigo_e_recusa_pedaco_dentro_dela() {
        assert_eq!(
            set("a\nb", 0..3, BlockKind::CodeBlock),
            ("```\na\nb\n```".into(), Some(4..7))
        );
        assert_eq!(
            set("x\ny", 2..3, BlockKind::CodeBlock),
            ("x\n```\ny\n```".into(), Some(6..7))
        );
        assert_eq!(
            set("```\na\nb\n```", 4..7, BlockKind::CodeBlock),
            ("a\nb".into(), Some(0..3))
        );
        // Só uma linha de dentro da cerca: nem alterna, nem põe cerca dentro de cerca.
        assert_eq!(
            set("```\na\nb\n```", 4..5, BlockKind::CodeBlock),
            ("```\na\nb\n```".into(), None)
        );
        assert_eq!(
            set("```\na\nb\n```", 4..5, BlockKind::Paragraph),
            ("```\na\nb\n```".into(), None)
        );
    }

    #[test]
    fn barra_bloco_nao_mexe_no_front_matter() {
        let note = "---\ntitle: x\n---\n# a";
        assert_eq!(set(note, 4..5, BlockKind::Bullet), (note.into(), None));
        // A linha de fechamento `---` também fica de fora.
        assert_eq!(set(note, 13..14, BlockKind::Bullet), (note.into(), None));
        assert_eq!(
            set(note, 17..18, BlockKind::Paragraph),
            ("---\ntitle: x\n---\na".into(), Some(17..18))
        );
    }

    #[test]
    fn barra_block_kind_le_o_tipo_da_linha() {
        assert_eq!(block_kind_at("## Oi", 4), BlockKind::Heading(2));
        assert_eq!(block_kind_at("a\n- [ ] b", 2), BlockKind::Task);
        assert_eq!(block_kind_at("a\n- b", 4), BlockKind::Bullet);
        assert_eq!(block_kind_at("1. x", 0), BlockKind::Numbered);
        assert_eq!(block_kind_at("> x", 2), BlockKind::Quote);
        assert_eq!(block_kind_at("x", 0), BlockKind::Paragraph);
        assert_eq!(block_kind_at("x\n```\ncode\n```", 0), BlockKind::Paragraph);
        assert_eq!(block_kind_at("x\n```\ncode\n```", 7), BlockKind::CodeBlock);
        assert_eq!(block_kind_at("é\n## 🦀", 5), BlockKind::Heading(2));
        assert_eq!(
            block_kind_at("---\ntitle: x\n---\n# a", 5),
            BlockKind::Paragraph
        );
        assert_eq!(
            block_kind_at("---\ntitle: x\n---\n# a", 17),
            BlockKind::Heading(1)
        );
        assert_eq!(block_kind_at("a", 99), BlockKind::Paragraph);
    }

    #[test]
    fn barra_is_wrapped_distingue_negrito_de_italico() {
        assert!(is_wrapped("**x**", 2..3, "**", "**"));
        assert!(!is_wrapped("**x**", 2..3, "*", "*"));
        assert!(is_wrapped("*x*", 1..2, "*", "*"));
        assert!(!is_wrapped("*x*", 1..2, "**", "**"));
        assert!(is_wrapped("***x***", 3..4, "*", "*"));
        assert!(!is_wrapped("x", 0..1, "**", "**"));
        // A decisão de desenrolar de `is_wrapped` bate com a que `wrap` executa.
        for (text, selection, opening, closing) in [
            ("**x**", 2..3, "**", "**"),
            ("**x**", 2..3, "*", "*"),
            ("*x*", 1..2, "*", "*"),
            ("***x***", 3..4, "*", "*"),
            ("a *b* c", 3..4, "*", "*"),
        ] {
            let mut edited = text.to_owned();
            wrap(&mut edited, selection.clone(), opening, closing);
            assert_eq!(
                is_wrapped(text, selection, opening, closing),
                edited.len() < text.len(),
                "{text}"
            );
        }
    }

    #[test]
    fn barra_link_externo_com_texto_e_com_endereco() {
        let mut text = "veja aqui".to_owned();
        assert_eq!(external_link(&mut text, 5..9), 12..12);
        assert_eq!(text, "veja [aqui]()");
        let mut text = "veja https://x.com".to_owned();
        assert_eq!(external_link(&mut text, 5..18), 6..6);
        assert_eq!(text, "veja [](https://x.com)");
        let mut text = "🦀 é".to_owned();
        assert_eq!(external_link(&mut text, 0..1), 4..4);
        assert_eq!(text, "[🦀]() é");
        // Endereço com espaço não é endereço: vira texto do link.
        let mut text = "http://a b".to_owned();
        assert_eq!(external_link(&mut text, 0..10), 13..13);
        assert_eq!(text, "[http://a b]()");
    }

    #[test]
    fn barra_limpar_formatacao_por_dentro_e_por_fora() {
        let source = "**negrito** fim";
        assert_eq!(
            clear(source, sel(source, "negrito")),
            ("negrito fim".into(), 0..7)
        );
        assert_eq!(clear(source, 0..11), ("negrito fim".into(), 0..7));
        assert_eq!(clear("***x***", sel("***x***", "x")), ("x".into(), 0..1));
        assert_eq!(clear("a `b` $c$", 0..9), ("a b c".into(), 0..5));
        assert_eq!(clear("~~x~~ ==y==", 0..11), ("x y".into(), 0..3));
        assert_eq!(clear("*a*", 0..3), ("a".into(), 0..1));
    }

    #[test]
    fn barra_limpar_formatacao_mark_e_cor_nativa() {
        let source = "<mark style=\"background: #ff0000;\">oi</mark> ok";
        assert_eq!(
            clear(source, sel(source, "oi")),
            ("oi ok".into(), sel("oi ok", "oi"))
        );
        let source = "x <mark data-highlight=\"red\">y</mark> z";
        assert_eq!(
            clear(source, sel(source, "<mark data-highlight=\"red\">y</mark>")),
            ("x y z".into(), sel("x y z", "y"))
        );
        let source = "==🔵oi== ok";
        assert_eq!(
            clear(source, sel(source, "oi")),
            ("oi ok".into(), sel("oi ok", "oi"))
        );
        let source = "==🔵oi==";
        assert_eq!(
            clear(source, 0..source.chars().count()),
            ("oi".into(), 0..2)
        );
    }

    #[test]
    fn barra_limpar_formatacao_preserva_nome_de_arquivo_e_links() {
        let source = "use nome_de_arquivo ok";
        assert_eq!(
            clear(source, sel(source, "nome_de_arquivo")),
            (source.into(), sel(source, "nome_de_arquivo"))
        );
        let source = "_italico_ ok";
        assert_eq!(
            clear(source, sel(source, "italico")),
            ("italico ok".into(), sel("italico ok", "italico"))
        );
        let source = "[[Nota]] e **[x](https://a.com/p_q)**";
        let target = "[x](https://a.com/p_q)";
        let expected = "[[Nota]] e [x](https://a.com/p_q)";
        assert_eq!(
            clear(source, sel(source, target)),
            (expected.into(), sel(expected, target))
        );
        let target = "[x](https://a.com)";
        let source = format!("**{target}**");
        assert_eq!(
            clear(&source, sel(&source, target)),
            (target.into(), sel(target, target))
        );
    }
}

#[cfg(test)]
mod slash_tests {
    use super::*;

    /// O cursor nos textos de exemplo: `¦` (o `|` já é de tabela).
    const MARK: char = '¦';

    /// O texto de exemplo sem a marca do cursor e o cursor em caracteres.
    fn caret(marked: &str) -> (String, usize) {
        let byte = marked.find(MARK).expect("marca do cursor");
        let text = marked.replacen(MARK, "", 1);
        let cursor = marked[..byte].chars().count();
        (text, cursor)
    }

    fn query(marked: &str) -> Option<SlashQuery> {
        let (text, cursor) = caret(marked);
        slash_query(&text, cursor)
    }

    /// Aplica `item` à barra do texto de exemplo e devolve o texto com `¦` no cursor novo.
    fn apply(marked: &str, item: SlashItem) -> String {
        let (mut text, cursor) = caret(marked);
        let found = slash_query(&text, cursor).expect("a barra abre o menu");
        let at = apply_slash(&mut text, &found, item).expect("o bloco aplica");
        let byte = char_byte(&text, at).expect("cursor dentro do texto");
        text.insert(byte, MARK);
        text
    }

    #[test]
    fn a_barra_no_comeco_da_linha_vazia_abre_o_menu() {
        let found = query("/¦").unwrap();
        assert_eq!((found.range, found.filter.as_str()), (0..1, ""));
        let found = query("Texto\n\n/tit¦").unwrap();
        assert_eq!((found.range, found.filter.as_str()), (7..11, "tit"));
        // Linha de recuo (dentro de uma lista): o recuo fica de fora da faixa.
        let found = query("- item\n  /¦").unwrap();
        assert_eq!((found.range, found.filter.as_str()), (9..10, ""));
        let found = query("- item\n\t/ta¦").unwrap();
        assert_eq!((found.range, found.filter.as_str()), (8..11, "ta"));
        // Espaço no meio de um filtro já começado não fecha.
        assert_eq!(query("/lista c¦").unwrap().filter, "lista c");
        // Final de linha CRLF.
        assert!(query("a\r\n/¦\r\nb").is_some());
    }

    #[test]
    fn a_barra_fora_do_comeco_da_linha_nao_abre_o_menu() {
        for marked in [
            "e/¦ou",
            "sim /¦",
            "caminho/¦",
            "pasta/arquivo¦",
            "- /¦",
            "1. /¦",
            "> /¦",
            "# /¦",
            "¦/",
            "a/¦\n",
        ] {
            assert_eq!(query(marked), None, "{marked:?}");
        }
        // Espaço logo depois da barra, sem filtro: a barra é só texto.
        assert_eq!(query("/ ¦"), None);
        assert_eq!(query("/ x¦"), None);
        // Texto depois do cursor: não é o começo de uma linha vazia.
        assert_eq!(query("/¦abc"), None);
    }

    #[test]
    fn dentro_de_codigo_ou_do_front_matter_a_barra_nao_abre_o_menu() {
        assert_eq!(query("```\n/¦\n```\n"), None);
        assert_eq!(query("```rust\ncodigo\n/ta¦"), None);
        assert_eq!(query("---\ntitulo: x\n/¦\n---\nCorpo\n"), None);
        // Depois da cerca fechada e do front matter, abre.
        assert!(query("```\ncodigo\n```\n/¦").is_some());
        assert!(query("---\ntitulo: x\n---\n/¦").is_some());
    }

    #[test]
    fn o_filtro_ignora_maiusculas_e_acentos() {
        use SlashItem::*;
        assert_eq!(slash_items("").len(), 19);
        assert_eq!(slash_items("coluna"), [Columns(2), Columns(3)]);
        assert_eq!(
            slash_items("tit"),
            [Heading(1), Heading(2), Heading(3), Heading(4)]
        );
        assert_eq!(
            slash_items("TÍT"),
            [Heading(1), Heading(2), Heading(3), Heading(4)]
        );
        assert_eq!(slash_items("titulo 2"), [Heading(2)]);
        assert_eq!(slash_items("tab"), [Table]);
        assert_eq!(slash_items("Tabela"), [Table]);
        assert_eq!(slash_items("lista"), [Bullet, Numbered]);
        assert_eq!(slash_items("lista n"), [Numbered]);
        assert_eq!(slash_items("citacao"), [Quote]);
        assert_eq!(slash_items("CITAÇÃO"), [Quote]);
        assert_eq!(slash_items("codigo"), [CodeBlock]);
        assert_eq!(slash_items("tarefa"), [Task]);
        assert_eq!(slash_items("divisoria"), [Rule]);
        assert_eq!(slash_items("call"), [Callout]);
        assert_eq!(slash_items("zzz"), Vec::<SlashItem>::new());
    }

    #[test]
    fn titulos_e_listas_viram_o_bloco_com_o_cursor_no_fim_da_linha() {
        use SlashItem::*;
        assert_eq!(apply("/¦", Heading(1)), "# ¦");
        assert_eq!(apply("/tit¦", Heading(2)), "## ¦");
        assert_eq!(apply("antes\n\n/¦", Heading(3)), "antes\n\n### ¦");
        assert_eq!(apply("/lis¦", Bullet), "- ¦");
        assert_eq!(apply("/lis¦", Numbered), "1. ¦");
        assert_eq!(apply("/ta¦", Task), "- [ ] ¦");
        assert_eq!(apply("/ci¦", Quote), "> ¦");
        // O resto da nota fica como estava.
        assert_eq!(apply("a\n/ta¦\nb\n", Task), "a\n- [ ] ¦\nb\n");
        // O recuo de uma lista aninhada é mantido.
        assert_eq!(apply("- a\n  /¦", Bullet), "- a\n  - ¦");
        assert_eq!(apply("- a\n  /¦", Task), "- a\n  - [ ] ¦");
        assert_eq!(apply("- a\n  /¦", Quote), "- a\n  > ¦");
    }

    #[test]
    fn o_bloco_de_codigo_deixa_o_cursor_dentro_dele() {
        assert_eq!(apply("/cod¦", SlashItem::CodeBlock), "```\n¦\n```");
        assert_eq!(apply("a\n/¦\nb", SlashItem::CodeBlock), "a\n```\n¦\n```\nb");
        assert_eq!(
            apply("- a\n  /¦", SlashItem::CodeBlock),
            "- a\n  ```\n  ¦\n  ```"
        );
    }

    #[test]
    fn a_tabela_nasce_2x2_com_cabecalho_e_o_cursor_na_primeira_celula() {
        assert_eq!(
            apply("/tab¦", SlashItem::Table),
            "| ¦    |     |\n| --- | --- |\n|     |     |\n"
        );
        // Texto antes e depois: uma linha em branco separa a tabela dos dois.
        assert_eq!(
            apply("antes\n/¦\ndepois", SlashItem::Table),
            "antes\n\n| ¦    |     |\n| --- | --- |\n|     |     |\n\ndepois"
        );
        // O recuo da linha da barra não sobra antes da tabela.
        assert_eq!(
            apply("- a\n\n  /¦", SlashItem::Table),
            "- a\n\n| ¦    |     |\n| --- | --- |\n|     |     |\n"
        );
    }

    #[test]
    fn a_linha_divisoria_nao_vira_titulo_nem_front_matter() {
        // Depois de um parágrafo, uma linha em branco evita o título "setext".
        assert_eq!(apply("texto\n/¦", SlashItem::Rule), "texto\n\n---\n¦");
        assert_eq!(apply("texto\n\n/¦", SlashItem::Rule), "texto\n\n---\n¦");
        assert_eq!(apply("a\n\n/¦\nb", SlashItem::Rule), "a\n\n---\n¦\nb");
        // Na primeira linha da nota `---` abriria um front matter: usa `***`.
        assert_eq!(apply("/¦", SlashItem::Rule), "***\n¦");
    }

    #[test]
    fn o_callout_abre_a_linha_de_texto_dele() {
        assert_eq!(apply("/cal¦", SlashItem::Callout), "> [!note]\n> ¦");
        assert_eq!(
            apply("a\n/¦\nb", SlashItem::Callout),
            "a\n> [!note]\n> ¦\nb"
        );
        // Depois de uma citação, uma linha em branco para não virar parte dela.
        assert_eq!(
            apply("> x\n/¦", SlashItem::Callout),
            "> x\n\n> [!note]\n> ¦"
        );
    }

    #[test]
    fn query_que_nao_bate_com_o_texto_nao_muda_nada() {
        let mut text = "abc".to_owned();
        let query = SlashQuery {
            range: 0..2,
            filter: "x".into(),
        };
        assert_eq!(apply_slash(&mut text, &query, SlashItem::Bullet), None);
        assert_eq!(text, "abc");
    }
}

#[cfg(test)]
mod drag_tests {
    use super::*;

    const AMOSTRA: &str = "# Título\n\nPrimeiro parágrafo\ncom duas linhas.\n\n- item a\n  - sub a1\n  - sub a2\n- item b\n\n> citação\n> segunda linha\n\n```rust\nfn x() {\n\n    y();\n}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nÚltimo parágrafo.\n";

    fn blocos(text: &str) -> Vec<(DragKind, &str)> {
        drag_blocks(text)
            .into_iter()
            .map(|block| (block.kind, &text[block.range]))
            .collect()
    }

    /// Move o bloco `from` para antes do bloco `before` e devolve o texto novo e o trecho movido.
    fn mover(text: &str, from: usize, before: usize) -> Option<(String, String)> {
        let mut novo = text.to_owned();
        let blocks = drag_blocks(text);
        let range = move_block(&mut novo, &blocks, from, before)?;
        let movido = novo[range].to_owned();
        Some((novo, movido))
    }

    #[test]
    fn acha_titulo_paragrafos_lista_citacao_codigo_e_tabela() {
        let achados = blocos(AMOSTRA);
        let esperados = [
            (DragKind::Heading, "# Título\n"),
            (
                DragKind::Paragraph,
                "Primeiro parágrafo\ncom duas linhas.\n",
            ),
            (DragKind::ListItem, "- item a\n  - sub a1\n  - sub a2\n"),
            (DragKind::ListItem, "  - sub a1\n"),
            (DragKind::ListItem, "  - sub a2\n"),
            (DragKind::ListItem, "- item b\n"),
            (DragKind::Quote, "> citação\n> segunda linha\n"),
            (DragKind::Code, "```rust\nfn x() {\n\n    y();\n}\n```\n"),
            (DragKind::Table, "| a | b |\n|---|---|\n| 1 | 2 |\n"),
            (DragKind::Paragraph, "Último parágrafo.\n"),
        ];
        assert_eq!(achados, esperados);
        let blocks = drag_blocks(AMOSTRA);
        let aninhados: Vec<_> = blocks.iter().map(|block| block.nested).collect();
        assert_eq!(
            aninhados,
            [
                false, false, false, true, true, false, false, false, false, false
            ]
        );
        assert_eq!(blocks[3].indent, 2);
    }

    #[test]
    fn bloco_de_codigo_com_linha_em_branco_dentro_e_um_bloco_so() {
        let texto = "antes\n\n~~~\na\n\n\nb\n~~~\n\ndepois\n";
        let achados = blocos(texto);
        assert_eq!(achados.len(), 3);
        assert_eq!(achados[1], (DragKind::Code, "~~~\na\n\n\nb\n~~~\n"));
        // Cerca sem fechamento vai até o fim.
        let aberto = blocos("```\na\n\nb\n");
        assert_eq!(aberto, [(DragKind::Code, "```\na\n\nb\n")]);
    }

    #[test]
    fn o_front_matter_nao_e_bloco_e_nao_se_mexe() {
        let texto = "---\ntitle: x\n\ntags: [a]\n---\n\nPrimeiro\n\nSegundo\n";
        let achados = blocos(texto);
        assert_eq!(
            achados,
            [
                (DragKind::Paragraph, "Primeiro\n"),
                (DragKind::Paragraph, "Segundo\n")
            ]
        );
        let (novo, movido) = mover(texto, 1, 0).unwrap();
        assert_eq!(
            novo,
            "---\ntitle: x\n\ntags: [a]\n---\n\nSegundo\n\nPrimeiro\n"
        );
        assert_eq!(movido, "Segundo");
        // Sem linha em branco depois do front matter, o bloco chega colado nele.
        let colado = "---\na: 1\n---\nUm\n\nDois\n";
        let (novo, _) = mover(colado, 1, 0).unwrap();
        assert_eq!(novo, "---\na: 1\n---\nDois\n\nUm\n");
    }

    #[test]
    fn paragrafo_sobe_e_desce() {
        let texto = "A\n\nB\n\nC\n";
        assert_eq!(
            mover(texto, 2, 0).unwrap(),
            ("C\n\nA\n\nB\n".into(), "C".into())
        );
        assert_eq!(mover(texto, 2, 1).unwrap().0, "A\n\nC\n\nB\n");
        assert_eq!(mover(texto, 0, 2).unwrap().0, "B\n\nA\n\nC\n");
        assert_eq!(mover(texto, 0, 3).unwrap().0, "B\n\nC\n\nA\n");
        assert_eq!(mover(texto, 1, 3).unwrap().0, "A\n\nC\n\nB\n");
    }

    #[test]
    fn soltar_no_lugar_de_origem_nao_muda_nada() {
        let texto = "A\n\nB\n\nC\n";
        assert_eq!(mover(texto, 1, 1), None, "antes de si mesmo");
        assert_eq!(mover(texto, 1, 2), None, "antes do vizinho de baixo");
        assert_eq!(mover(texto, 2, 3), None, "o último para o fim");
        assert_eq!(mover(texto, 5, 0), None, "bloco que não existe");
        assert_eq!(mover(texto, 0, 9), None, "destino que não existe");
    }

    #[test]
    fn mover_para_o_fim_do_arquivo_com_e_sem_quebra_final() {
        assert_eq!(mover("A\n\nB\n", 0, 2).unwrap().0, "B\n\nA\n");
        assert_eq!(mover("A\n\nB", 0, 2).unwrap().0, "B\n\nA");
        // O último sem quebra final vai para o topo e a nota continua sem ela.
        assert_eq!(mover("A\n\nB", 1, 0).unwrap().0, "B\n\nA");
        // Linhas em branco do fim ficam onde estavam.
        assert_eq!(mover("A\n\nB\n\n", 0, 2).unwrap().0, "B\n\nA\n\n");
    }

    #[test]
    fn nao_cria_duas_linhas_em_branco_seguidas() {
        let texto = "# T\n\nA\n\nB\n\nC\n\nD\n";
        let blocks = drag_blocks(texto);
        assert_eq!(blocks.len(), 5);
        let mut movidos = 0;
        for from in 0..blocks.len() {
            for before in 0..=blocks.len() {
                if let Some((novo, _)) = mover(texto, from, before) {
                    movidos += 1;
                    assert!(!novo.contains("\n\n\n"), "{from}->{before}: {novo:?}");
                    assert!(novo.ends_with('\n') && !novo.ends_with("\n\n"), "{novo:?}");
                    assert!(!novo.starts_with('\n'), "{novo:?}");
                }
            }
        }
        assert!(movidos >= 15, "só {movidos} movimentos valeram");
    }

    #[test]
    fn titulo_colado_entre_dois_paragrafos_nao_funde_os_dois_ao_sair() {
        let texto = "um\n# H\ndois\n";
        assert_eq!(
            blocos(texto)
                .iter()
                .map(|(kind, _)| *kind)
                .collect::<Vec<_>>(),
            [DragKind::Paragraph, DragKind::Heading, DragKind::Paragraph]
        );
        assert_eq!(mover(texto, 1, 3).unwrap().0, "um\n\ndois\n\n# H\n");
    }

    #[test]
    fn item_de_lista_leva_os_subitens() {
        let texto = "- a\n  - a1\n- b\n- c\n";
        // Itens da mesma lista ficam colados, sem linha em branco.
        assert_eq!(
            mover(texto, 0, 4).unwrap().0,
            "- b\n- c\n- a\n  - a1\n",
            "para o fim"
        );
        assert_eq!(
            mover(texto, 3, 0).unwrap().0,
            "- c\n- a\n  - a1\n- b\n",
            "para o topo"
        );
        assert_eq!(
            mover(texto, 2, 0).unwrap().1,
            "- b",
            "a seleção cobre só o bloco movido"
        );
        // Não se solta um item dentro dos próprios subitens.
        assert_eq!(mover(texto, 0, 1), None);
    }

    #[test]
    fn item_solto_dentro_de_outra_lista_pega_o_recuo_do_destino_e_leva_os_subitens() {
        let texto = "- a\n  - a1\n- b\n  - b1\n";
        // Antes de `b1` (recuo 2): `a` e o `a1` dele descem um nível de recuo juntos.
        assert_eq!(
            mover(texto, 0, 3).unwrap().0,
            "- b\n  - a\n    - a1\n  - b1\n"
        );
        // De volta ao topo: o recuo do destino (0) vale para o item e os filhos acompanham.
        let aninhado = "- b\n  - a\n    - a1\n  - b1\n";
        assert_eq!(
            mover(aninhado, 1, 0).unwrap().0,
            "- a\n  - a1\n- b\n  - b1\n"
        );
        // Subitem solto no fim da nota perde o recuo: o destino é o topo.
        assert_eq!(
            mover("- a\n  - a1\n  - a2\n", 2, 3).unwrap().0,
            "- a\n  - a1\n- a2\n"
        );
    }

    #[test]
    fn paragrafo_nao_entra_na_lista_nem_cola_nela() {
        let texto = "para\n\n- x\n- y\n";
        // No meio da lista (antes de `y`): a lista se parte e o parágrafo fica separado dos dois.
        assert_eq!(mover(texto, 0, 2).unwrap().0, "- x\n\npara\n\n- y\n");
        // E o item vai para o topo separado do parágrafo.
        assert_eq!(mover(texto, 1, 0).unwrap().0, "- x\n\npara\n\n- y\n");
        // Parágrafo para depois da lista.
        assert_eq!(mover(texto, 0, 3).unwrap().0, "- x\n- y\n\npara\n");
    }

    #[test]
    fn bloco_que_nao_e_item_nao_aceita_destino_dentro_de_lista() {
        let texto = "para\n\n- x\n  - x1\n- y\n";
        let blocks = drag_blocks(texto);
        assert_eq!(blocks.len(), 4);
        // O parágrafo (0): antes de cada bloco que não é subitem, e o fim.
        assert_eq!(drag_slots(&blocks, 0), [1, 3, 4]);
        // O item `x` (1) leva o `x1`: não pode cair neles. Pode ir antes do parágrafo, de `y` e
        // ao fim.
        assert_eq!(drag_slots(&blocks, 1), [0, 3, 4]);
        // O subitem (2) aceita ficar antes de qualquer item, e antes do parágrafo.
        assert_eq!(drag_slots(&blocks, 2), [0, 1, 3, 4]);
        assert_eq!(mover(texto, 0, 2), None, "recusa o destino dentro da lista");
    }

    #[test]
    fn citacao_codigo_e_tabela_andam_inteiros() {
        let blocks = drag_blocks(AMOSTRA);
        for (from, trecho) in [
            (6, "> citação\n> segunda linha"),
            (7, "```rust\nfn x() {\n\n    y();\n}\n```"),
            (8, "| a | b |\n|---|---|\n| 1 | 2 |"),
        ] {
            let (novo, movido) = mover(AMOSTRA, from, 0).unwrap();
            assert_eq!(movido, trecho);
            assert!(novo.starts_with(trecho), "{novo:?}");
            assert!(
                novo.contains(&format!("{trecho}\n\n# Título\n")),
                "{novo:?}"
            );
            assert!(!novo.contains("\n\n\n"), "{novo:?}");
            // Só trocou de lugar: as mesmas linhas, na mesma quantidade.
            let mut antes: Vec<_> = AMOSTRA.lines().filter(|l| !l.is_empty()).collect();
            let mut depois: Vec<_> = novo.lines().filter(|l| !l.is_empty()).collect();
            antes.sort_unstable();
            depois.sort_unstable();
            assert_eq!(antes, depois);
            assert_eq!(drag_blocks(&novo).len(), blocks.len());
        }
        // O título vai para o fim, depois da tabela.
        let (novo, _) = mover(AMOSTRA, 0, blocks.len()).unwrap();
        assert!(
            novo.ends_with("Último parágrafo.\n\n# Título\n"),
            "{novo:?}"
        );
    }

    #[test]
    fn crlf_continua_crlf() {
        let texto = "A\r\n\r\nB\r\n\r\n- x\r\n  - y\r\n- z\r\n";
        let blocks = drag_blocks(texto);
        assert_eq!(blocks.len(), 5);
        let mut movidos = 0;
        for from in 0..blocks.len() {
            for before in 0..=blocks.len() {
                let Some((novo, _)) = mover(texto, from, before) else {
                    continue;
                };
                movidos += 1;
                assert_eq!(
                    novo.matches('\n').count(),
                    novo.matches("\r\n").count(),
                    "{from}->{before}: {novo:?}"
                );
                assert!(!novo.contains("\r\n\r\n\r\n"), "{novo:?}");
            }
        }
        assert!(movidos > 0);
        assert_eq!(
            mover(texto, 1, 0).unwrap().0,
            "B\r\n\r\nA\r\n\r\n- x\r\n  - y\r\n- z\r\n"
        );
        assert_eq!(
            mover(texto, 2, 5).unwrap().0,
            "A\r\n\r\nB\r\n\r\n- z\r\n- x\r\n  - y\r\n",
            "o item com o subitem vai para o fim, com os fins de linha da nota"
        );
        // Sem quebra no último: o bloco que fica por último não ganha uma.
        assert_eq!(mover("A\r\n\r\nB", 0, 2).unwrap().0, "B\r\n\r\nA");
    }

    #[test]
    fn a_selecao_devolvida_conta_bytes_do_texto_novo() {
        let texto = "ação\n\nB\n\nçedilha\n";
        let (novo, movido) = mover(texto, 2, 0).unwrap();
        assert_eq!(novo, "çedilha\n\nação\n\nB\n");
        assert_eq!(movido, "çedilha");
    }

    #[test]
    fn nenhuma_troca_perde_ou_inventa_texto() {
        let blocks = drag_blocks(AMOSTRA);
        assert!(!blocks.is_empty());
        let normalizado = |texto: &str| -> Vec<String> {
            let mut linhas: Vec<String> = texto
                .lines()
                .map(|linha| linha.trim_start().to_owned())
                .filter(|linha| !linha.is_empty())
                .collect();
            linhas.sort();
            linhas
        };
        let esperado = normalizado(AMOSTRA);
        let mut movimentos = 0;
        for from in 0..blocks.len() {
            for before in drag_slots(&blocks, from) {
                let Some((novo, _)) = mover(AMOSTRA, from, before) else {
                    continue;
                };
                movimentos += 1;
                // Linhas em branco e recuo podem mudar; o resto é o mesmo texto.
                assert_eq!(normalizado(&novo), esperado, "{from}->{before}");
                assert!(!novo.contains("\n\n\n"), "{from}->{before}: {novo:?}");
            }
        }
        assert!(movimentos > 20, "só {movimentos} movimentos valeram");
    }
}

#[cfg(test)]
mod paleta_de_estilos {
    use super::*;

    /// Mais estilos que a janela de 32 do `intern`, revisitados por faixas que se
    /// cruzam: cada byte tem de sair com o estilo calculado à parte, e não só
    /// concordar com o oráculo, que lê os mesmos índices.
    #[test]
    fn muitos_estilos_guardam_o_estilo_certo_de_cada_byte() {
        let len = 200;
        let mut styles = Styles::new(len);
        let mut esperado = vec![Style::default(); len];
        for (i, estilo) in esperado.iter_mut().enumerate() {
            let nivel = (i % 100) as u8;
            styles.patch(i..i + 1, |s| s.heading = nivel);
            estilo.heading = nivel;
        }
        for inicio in (0..len).step_by(7) {
            let fim = (inicio + 13).min(len);
            styles.patch(inicio..fim, |s| s.strong = !s.strong);
            for estilo in &mut esperado[inicio..fim] {
                estilo.strong = !estilo.strong;
            }
        }
        assert!(styles.palette.len() > 32);
        for (i, estilo) in esperado.iter().enumerate() {
            assert_eq!(&styles[i], estilo, "byte {i}");
        }
        let texto = "a".repeat(len);
        let mut refeito = vec![Style::default(); len];
        for span in styles.spans(&texto, &[]) {
            for byte in span.range {
                refeito[byte] = span.style;
            }
        }
        assert_eq!(refeito, esperado);
    }
}

#[cfg(test)]
mod revisao_b {
    use super::*;

    fn slash(source: &str, cursor: usize, item: SlashItem) -> (String, usize) {
        let mut text = source.to_owned();
        let query = slash_query(&text, cursor).expect("há barra");
        let caret = apply_slash(&mut text, &query, item).expect("o bloco aplica");
        (text, caret)
    }

    fn set(source: &str, selection: Range<usize>, kind: BlockKind) -> String {
        let mut text = source.to_owned();
        set_block_kind(&mut text, selection, kind);
        text
    }

    fn clear(source: &str) -> String {
        let mut text = source.to_owned();
        clear_inline_formatting(&mut text, 0..source.chars().count());
        text
    }

    #[test]
    fn b3_barra_em_nota_crlf_nao_deixa_o_x_nem_come_o_r() {
        for (item, expected, caret) in [
            (SlashItem::Heading(1), "# \r\nresto\r\n", 2),
            (SlashItem::Bullet, "- \r\nresto\r\n", 2),
            (SlashItem::Task, "- [ ] \r\nresto\r\n", 6),
            (SlashItem::Quote, "> \r\nresto\r\n", 2),
            (SlashItem::CodeBlock, "```\r\n\r\n```\r\nresto\r\n", 5),
            (SlashItem::Callout, "> [!note]\r\n> \r\nresto\r\n", 13),
        ] {
            assert_eq!(
                slash("/\r\nresto\r\n", 1, item),
                (expected.to_owned(), caret),
                "{item:?}"
            );
        }
        let (table, _) = slash("/\r\n", 1, SlashItem::Table);
        assert_eq!(table.matches('\n').count(), table.matches("\r\n").count());
    }

    #[test]
    fn b3_transformar_em_nota_crlf_guarda_os_fins_de_linha() {
        assert_eq!(
            set("a\r\nb\r\nc", 0..4, BlockKind::Bullet),
            "- a\r\n- b\r\nc"
        );
        let fenced = set("x\r\ny\r\nz", 3..3, BlockKind::CodeBlock);
        assert_eq!(fenced, "x\r\n```\r\ny\r\n```\r\nz");
        assert_eq!(set(&fenced, 8..8, BlockKind::CodeBlock), "x\r\ny\r\nz");
    }

    #[test]
    fn b4_limpar_formatacao_so_tira_marcas_que_o_markdown_reconhece() {
        for text in [
            "Custa R$ 50",
            "Custa R$ 50 e R$ 60",
            "2 * 3 = 6 e 4 * 5",
            "* item\n* outro",
            "a\n\n***\n\nb",
            "\\*a\\* e \\`b\\`",
            "um ` só",
            "```\n**x** $y$\n```",
        ] {
            assert_eq!(clear(text), text);
        }
        assert_eq!(clear("**a** $x$"), "a x");
        assert_eq!(clear("R$ 50 e **b**"), "R$ 50 e b");
        assert_eq!(clear("* *item* com `c` e $$d$$"), "* item com c e d");
    }

    #[test]
    fn b5_transformar_em_nao_come_numero_do_texto() {
        assert_eq!(
            set("## 1. Introdução", 0..0, BlockKind::Heading(3)),
            "### 1. Introdução"
        );
        assert_eq!(
            set("- 2024. Um bom ano", 0..0, BlockKind::Task),
            "- [ ] 2024. Um bom ano"
        );
        assert_eq!(set("> - x", 0..0, BlockKind::Paragraph), "x");
        assert_eq!(set("- ## x", 0..0, BlockKind::Paragraph), "x");
    }

    #[test]
    fn b6_cerca_de_til_e_de_quatro_crases_protege_o_codigo() {
        for source in ["~~~\n# a\n~~~", "````\n```\n````", "~~~~\n~~~\n# a\n~~~~"] {
            let at = source.find('\n').unwrap() + 1;
            assert_eq!(block_kind_at(source, at), BlockKind::CodeBlock, "{source}");
            assert_eq!(set(source, at..at, BlockKind::Bullet), source);
        }
        assert_eq!(slash_query("~~~\n/\n~~~", 5), None);
        assert_eq!(set("~~~\na\n~~~", 4..5, BlockKind::CodeBlock), "a");
    }

    #[test]
    fn b8_front_matter_depois_do_bom() {
        let note = "\u{feff}---\ntitle: x\n---\n# a";
        assert_eq!(block_kind_at(note, 6), BlockKind::Paragraph);
        assert_eq!(set(note, 6..6, BlockKind::Bullet), note);
    }

    #[test]
    fn b10_enter_em_lista_crlf_usa_crlf() {
        for (source, at, expected, cursor) in [
            ("- a\r\n- b", 3, "- a\r\n- \r\n- b", 7),
            // Com o cursor entre o `\r` e o `\n`, vale o antes do `\r`.
            ("- a\r\n- b", 4, "- a\r\n- \r\n- b", 7),
            ("1. a\r\n2. b", 4, "1. a\r\n2. \r\n3. b", 9),
            ("x\r\n- a", 6, "x\r\n- a\r\n- ", 10),
        ] {
            let mut text = source.to_owned();
            assert_eq!(
                markdown_enter(&mut text, at..at),
                Some(cursor..cursor),
                "{source:?}"
            );
            assert_eq!(text, expected);
        }
    }
}

/// B15 e B16: as versões novas contra as antigas, guardadas aqui como oráculo.
#[cfg(test)]
mod optimisation_tests {
    use super::*;

    fn indent_before(
        text: &mut String,
        selection: Range<usize>,
        outdent: bool,
    ) -> Option<Range<usize>> {
        let byte = |character| {
            text.char_indices()
                .map(|(index, _)| index)
                .chain([text.len()])
                .nth(character)
        };
        let (start, end) = (byte(selection.start)?, byte(selection.end)?);
        if start > end {
            return None;
        }
        let first = text[..start].rfind('\n').map_or(0, |index| index + 1);
        let markdown = Markdown::parse(text);
        if selection.is_empty() && !outdent && !markdown.item_starts.contains(&first) {
            return None;
        }
        let end = if end > start && text.as_bytes()[end - 1] == b'\n' {
            end - 1
        } else {
            end
        };
        let last = text[end..]
            .find('\n')
            .map_or(text.len(), |index| end + index);
        let mut edits = Vec::new();
        let mut line_start = first;
        let mut quotes = markdown.quotes.iter().peekable();
        for line in text[first..last].split_inclusive('\n') {
            while quotes
                .peek()
                .is_some_and(|quote| quote.range.start < line_start)
            {
                quotes.next();
            }
            let prefix = quotes
                .peek()
                .filter(|quote| quote.range.start < line_start + line.len())
                .map_or(0, |quote| quote.range.end - line_start);
            let remove = if !outdent {
                0
            } else if line.as_bytes().get(prefix) == Some(&b'\t') {
                1
            } else {
                line[prefix..]
                    .bytes()
                    .take(4)
                    .take_while(|byte| *byte == b' ')
                    .count()
            };
            if !outdent || remove > 0 {
                edits.push((line_start + prefix, remove));
            }
            line_start += line.len();
        }
        let mut result = selection;
        for (position, remove) in edits.into_iter().rev() {
            let character = text[..position].chars().count();
            for end in [&mut result.start, &mut result.end] {
                if *end >= character {
                    *end = character
                        + (*end - character).saturating_sub(remove)
                        + usize::from(!outdent);
                }
            }
            text.replace_range(position..position + remove, if outdent { "" } else { "\t" });
        }
        Some(result)
    }

    fn checklist_before(text: &mut String, selection: Range<usize>) -> Option<Range<usize>> {
        let (start, end) = (
            char_byte(text, selection.start)?,
            char_byte(text, selection.end)?,
        );
        if start > end {
            return None;
        }
        let (first, last) = touched_lines(text, start, end);
        let mut edits: Vec<(usize, &str, bool)> = Vec::new();
        let mut line_start = first;
        for line in text[first..last].split('\n') {
            let prefix = line
                .char_indices()
                .find(|(_, c)| !matches!(c, ' ' | '\t' | '>'))
                .map_or(line.len(), |(index, _)| index);
            let rest = &line[prefix..];
            match list_marker(rest) {
                Some(marker) => {
                    let after = &rest[marker..];
                    let at = line_start + prefix + marker;
                    if after.starts_with("[ ]") {
                        edits.push((at + 1, "x", true));
                    } else if after.starts_with("[x]") || after.starts_with("[X]") {
                        edits.push((at + 1, " ", true));
                    } else {
                        edits.push((at, "[ ] ", false));
                    }
                }
                None => edits.push((line_start + prefix, "- [ ] ", false)),
            }
            line_start += line.len() + 1;
        }
        let caret = selection.is_empty();
        let mut result = selection;
        for (position, inserted, replace) in edits.into_iter().rev() {
            if replace {
                text.replace_range(position..position + 1, inserted);
                continue;
            }
            let character = text[..position].chars().count();
            let length = inserted.chars().count();
            if result.start > character || (caret && result.start == character) {
                result.start += length;
            }
            if result.end >= character {
                result.end += length;
            }
            text.insert_str(position, inserted);
        }
        Some(result)
    }

    const NOTES: [&str; 14] = [
        "",
        "a",
        "\n\n",
        "- um\n- dois 🎉\n    - três\n",
        "- um\r\n\t- ação\r\n\r\ntexto\r\n",
        "> - citado\n> > - [ ] fundo\n>\n> fim",
        "> a\r\n> \tb\r\n>    c",
        "    código\n```\n> não é citação\n```\n",
        "---\ntitulo: é\n---\n- [x] feito\n- [ ] aberto\n",
        "\u{feff}- com BOM\nsegunda",
        "1. um\n2) dois\n\n* três\n+ quatro",
        "\t\t- fundo\n        - oito espaços\n",
        "- [X] 你好\n-sem espaço\n-\n",
        "| a |\n|---|\n| é |\n",
    ];

    #[test]
    fn indent_and_checklist_match_the_line_by_line_versions() {
        for source in NOTES {
            let length = source.chars().count();
            for start in 0..=length + 1 {
                for end in [start, start + 1, start + 7, length] {
                    for outdent in [false, true] {
                        let (mut before, mut after) = (source.to_owned(), source.to_owned());
                        let old = indent_before(&mut before, start..end, outdent);
                        let new = markdown_indent(&mut after, start..end, outdent);
                        assert_eq!(
                            (after, new),
                            (before, old),
                            "{source:?} {start}..{end} outdent={outdent}"
                        );
                    }
                    let (mut before, mut after) = (source.to_owned(), source.to_owned());
                    let old = checklist_before(&mut before, start..end);
                    let new = toggle_checklist(&mut after, start..end);
                    assert_eq!((after, new), (before, old), "{source:?} {start}..{end}");
                }
            }
        }
    }

    #[test]
    fn link_completion_with_a_ready_parse_gives_the_same_answer_without_parsing() {
        let notes = [
            "",
            "[[",
            "ação [[no",
            "um [[a]] dois [[bé|c]] [[🎉",
            "`[[código]]` [[x",
            "```\n[[cerca\n```\n[[fora",
            "    [[recuado",
            "---\na: \"[[b\n---\n[[c\r\n[[d\r\n",
            "\u{feff}\\[[escape \\\\[[não]]",
        ];
        for source in notes {
            let parsed = Markdown::parse(source);
            for caret in 0..=source.chars().count() + 1 {
                let old = link_completion(source, caret).map(|c| (c.query, c.range));
                let parses = PARSES.get();
                let new = link_completion_with(source, caret, || Some(&parsed))
                    .map(|c| (c.query, c.range));
                assert_eq!(PARSES.get(), parses, "{source:?} {caret}");
                assert_eq!(new, old, "{source:?} {caret}");
            }
        }
        // Sem `[[` aberto antes do cursor, a análise nem é pedida.
        for (source, caret) in [("", 0), ("texto [[a]] e mais", 18), ("[[a\nlinha", 8)] {
            let asked = std::cell::Cell::new(false);
            assert!(
                link_completion_with(source, caret, || {
                    asked.set(true);
                    None
                })
                .is_none()
            );
            assert!(!asked.get(), "{source:?}");
        }
        // Sem a análise pronta, dentro de um link, a nota é analisada.
        let parses = PARSES.get();
        assert!(link_completion("[[a", 3).is_some());
        assert_eq!(PARSES.get(), parses + 1);
    }
}

/// Régua da análise: um resumo de todos os campos de `Markdown` para textos fixos e gerados, um
/// valor por família. Os valores saíram do código anterior à otimização da leitura (2026-12-29):
/// uma diferença quer dizer que o resultado da análise mudou.
#[cfg(test)]
mod regua {
    use super::*;
    use std::fmt::Write;

    /// FNV-1a de 64 bits: não muda com a versão nem com a máquina, ao contrário do `DefaultHasher`.
    pub(super) struct Fnv(pub(super) u64);

    impl Write for Fnv {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            for byte in text.bytes() {
                self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
            }
            Ok(())
        }
    }

    pub(super) fn somar(fnv: &mut Fnv, text: &str) {
        // Sem `..`: um campo novo tem de entrar no resumo.
        let Markdown {
            spans,
            heading_starts,
            item_starts,
            quotes,
            setext_markers,
            code_blocks,
            tables,
            callouts,
            tasks,
            highlights,
            maths,
            html_centered,
            html_tag_lines,
        } = Markdown::parse(text);
        write!(fnv, "{text:?}{spans:?}{heading_starts:?}{item_starts:?}").unwrap();
        write!(fnv, "{quotes:?}{setext_markers:?}{code_blocks:?}{tables:?}").unwrap();
        write!(fnv, "{callouts:?}{tasks:?}{highlights:?}{maths:?}").unwrap();
        write!(fnv, "{html_centered:?}{html_tag_lines:?}").unwrap();
    }

    const PROPRIEDADES: &str = "---\ntitle: \"[[Alvo]] ==x==\"\ntags: [a, b]\n---\n";

    const FAMILIAS: &[(&str, &[&str])] = &[
        (
            "tabelas",
            &[
                "| a | b |\n| - | - |\n| 1 | **2** |\n",
                "| esq | centro | dir |\n|:----|:------:|----:|\n| [[Nota\\|apelido]] | `a|b` | $x|y$ |\n",
                "a | b\n--|--\n==m== | <br> fim\n\ndepois\n",
                "> | q | r |\n> |---|---|\n> | ~~s~~ | _t_ |\n",
                "- item\n\n  | k | v |\n  |---|---|\n  | π | 😀 |\n",
                "| só cabeçalho |\n|---|\n",
                "| quebrada |\n| sem separador |\n",
                "| a\\|b | c |\n|---|---|\n|| ![[img.png\\|200]] |\n",
            ],
        ),
        (
            "callouts",
            &[
                "> [!note]\n> corpo\n",
                "> [!warning]- Título **forte** [[Nota]]\n> corpo `code`\n> mais\n",
                "> [!tip]+ Aberto\n>\n> - [ ] tarefa\n> - [x] feita\n",
                "> [!inventado] outro\n> > [!quote] dentro\n> > fundo\n",
                "> [!]\n> vazio\n",
                "> [!example]\n> ```js\n> let a = \"[[x]] ==y==\";\n> ```\n",
                ">[!info]sem espaço\n>texto $a+b$\n",
                "> citação simples\ncontinua sem sinal\n>> aninhada\n> > > três\n",
            ],
        ),
        (
            "marca",
            &[
                "um ==realce== e ==outro== aqui\n",
                "==🔵azul== ==🟢 verde== ==🔴== ==🟡amarelo==\n",
                "==== vazio ==== e ===três=== e =====\n",
                "escapado \\==não== e \\\\==sim==\n",
                "==abre\n\nfecha em outro parágrafo==\n",
                "==linha\r\n\r\noutra==\n",
                "`==código==` e $==fórmula==$ e [==rótulo==](u==v) e <b>==html==</b>\n",
                "**==negrito==** ==**dentro**== ==[[Alvo]]==\n",
                "a == b == c\n",
                "== ==\n",
            ],
        ),
        (
            "html",
            &[
                "<span style=\"color:#ff0000\">vermelho</span> e <mark>marcado</mark>\n",
                "<mark style='background: #00ff00; font-weight: bold'>x <span style=\"font-style:italic\">y</span></mark>\n",
                "linha<br>\nquebra<br/>seguida</br>fim<BR >\n",
                "<b>forte</b> <strong>f2</strong> <i>it</i> <em>e2</em>\n",
                "<div align=\"center\">\n\n![logo](a.png)\n\n</div>\n",
                "<p align=\"center\">\n<img src=\"b.png\" width=\"100\">\n</p>\n",
                "<center>meio [[N]]</center>\n",
                "<!-- comentário ==x== -->\ntexto <!-- dentro --> depois\n",
                "<span style=\"color:red\">sem fechar\n",
                "</mark> fecha sem abrir <span>nu</span>\n",
                "<div>\n**bloco** `c`\n</div>\n",
                "<mark data-highlight=\"blue\">azul</mark>\n",
                "- [x] <br> item\n",
            ],
        ),
        (
            "dolar",
            &[
                "em linha $a^2 + b^2$ aqui\n",
                "$$\n\\sum_i x_i\n$$\n",
                "custa $5 e $10, mais $x$2 e \\$y$\n",
                "$$a$$ $$ b $$ colado$c$colado\n",
                "$==m==$ $[[n]]$ $*a*$ $`c`$\n",
                "aberto $ sem fim\n$$\nbloco aberto\n",
                "> citação $$\n> x\n> $$\n",
                "| $\\alpha$ | $a\\|b$ |\n|---|---|\n| $$1$$ | 2 |\n",
                "# Título $π$ **$y$**\n",
                "$a$$b$ π$ß$€\n",
            ],
        ),
        (
            "propriedades",
            &[
                "---\ntitle: x\n---\ncorpo [[A]]\n",
                "---\nl:\n  - \"# não título\"\n  - \"- [ ] não tarefa\"\nm: $5 $\n---\n# Título\n- item\n",
                "\u{feff}---\na: 1\n---\n==b==\n",
                "---\n: : inválido\n  [\n---\n[[B]] ==c==\n",
                "---\n- lista\n---\ntexto\n",
                "---\nsem fim: true\n",
                "texto\n\n---\nnão: propriedades\n---\n",
                "---\n---\n> q\n",
                "---\nc: |\n  ```\n  código\n  ```\nd: \"<b>x</b> ![[i.png]]\"\n...\nfim `x`\n",
            ],
        ),
        (
            "crlf",
            &[
                "# T\r\n\r\n**a** _b_\r\n",
                "- um\r\n- [x] dois [[A|b]]\r\n",
                "```rs\r\nx\r\n```\r\n",
                "> [!note] T\r\n> c\r\n",
                "Setext\r\n---\r\n",
                "a<br>\r\nb\r\n",
                "| a |\r\n|---|\r\n| 1 |\r\n",
                "---\r\nk: v\r\n---\r\n==m== $$\r\nx\r\n$$\r\n",
                "só \r retorno ==x==\r",
                "fim sem quebra\r\n\r",
            ],
        ),
        (
            "emojis",
            &[
                "# 😀 Título 👨‍👩‍👧‍👦\n",
                "**🇧🇷** _é_ ~~ç~~ ==🔥== `🚀`\n",
                "[[Nota 🌱|🌿 apelido]] e [é](ü.md)\n",
                "- 🟢 item\n1. 中文 *段落* [[页]]\n",
                "متن فارسی با *تاکید* و [[پیوند]] $π$\n",
                "- [ ] 👍🏽 tarefa\n- [x]\u{a0}espaço duro\n",
                "> 🧵 [!note] não é callout\n",
                "e\u{301} combinado **a\u{308}**\n",
            ],
        ),
        (
            "rodape",
            &[
                "texto[^1] mais[^longa]\n",
                "[^1]: nota com [[Alvo]] e `code`\n",
                "[^longa]: primeira\n    continua [[B]]\n\n    ```\n    [[C]]\n    ```\n",
                "[^ não é [[D]]\n",
                "^[inline] e [^2]\n\n[^2]:\n\n        recuado [[E]]\n",
                "`[^x]` [[F|g]] [^y]: meio\n",
            ],
        ),
        (
            "codigo",
            &[
                "`simples` e ``com ` dentro`` e ```três```\n",
                "```rust\nfn main() { let **x** = \"[[n]] ==y== $z$\"; }\n```\n",
                "~~~~\n~~~\n<b>b</b>\n~~~~\n",
                "````md\n```\n![[i.png]]\n```\n````\n",
                "    recuado [[A]]\n    **não**\n",
                "\tcom tab `x`\n",
                "> ```\n> em citação\n> ```\n",
                "- item\n  ```\n  em lista [[B]]\n  ```\n",
                "```\nsem fim\n# não título\n",
                "`não fecha [[C]] `\n`[[D`]]\n",
                "  ```py title\n  x\n  ```\n",
            ],
        ),
        (
            "listas",
            &[
                "- a\n* b\n+ c\n",
                "1. um\n12) doze\n2.sem espaço\n",
                "- [ ] aberta\n- [x] feita **forte**\n- [X] maiúscula ==m==\n",
                "- pai\n  - filho\n    - [x]   neto longe\n",
                "-[x] não é\n- [] nem\n- [/] outra\n",
                "3. [ ] numerada\n4. [x] ok\n",
                "> - [x] em citação\n> 1. num\n",
                "-\n-  \n1.\n",
                "- [x]\n",
                "Setext\n===\n\nOutro\n---\n## ATX ## fim\n#sem espaço\n######\n",
                "π - [x] meio da linha\n\n- [ ] [[tarefa]]\n",
            ],
        ),
        (
            "links",
            &[
                "[[A]] [[B|apelido]] [[C#título]] [[D^bloco]] [[ E ]]\n",
                "[[]] [[ ]] [[aberto\nfecha]] ]] [[\n",
                "\\[[escapado]] \\\\[[vale]] [[a]]]] [[[b]]]\n",
                "![[img.png]] ![[img.png|200]] ![alt](a.png \"t\") !\\[não]\n",
                "[t](u.md) [r][ref] <http://x.y> [auto][] [**forte**](v)\n",
                "[ref]: http://z.w \"título [[x]]\"\n",
                "## [[Em título]] e [link [[dentro]]](w)\n",
                "**[[forte]]** _[[it]]_ ~~[[risco]]~~\n",
                "<a href=\"x\">[[html]]</a> <img src=\"[[y]]\">\n",
                "[[mostra $x$]] $[[$]]\n",
            ],
        ),
        (
            "vazio",
            &[
                "", " ", "\n", "\n\n\n", "\t\n", "    \n", "\r\n", "\u{feff}", "-", "#",
            ],
        ),
    ];

    /// Troca um caractere ao acaso: tira ou põe um dos que mudam o sentido do Markdown.
    fn estragar(rng: &mut fastrand::Rng, text: &mut String, alphabet: &[char]) {
        let offsets: Vec<_> = text.char_indices().map(|(i, _)| i).collect();
        if offsets.is_empty() {
            return;
        }
        let at = offsets[rng.usize(..offsets.len())];
        if rng.bool() {
            text.insert(at, alphabet[rng.usize(..alphabet.len())]);
        } else {
            text.remove(at);
        }
    }

    fn resumo(fragments: &[&str], seed: u64, rounds: usize) -> u64 {
        let alphabet: Vec<char> = "ab*_`~=[]()<>|#-+.:!^$\\\"'/ \t\r\n π😀".chars().collect();
        let mut rng = fastrand::Rng::with_seed(seed);
        let mut fnv = Fnv(0xcbf2_9ce4_8422_2325);
        // Cada trecho sozinho: como está, em CRLF, depois de propriedades e com rodapé.
        for fragment in fragments {
            somar(&mut fnv, fragment);
            somar(&mut fnv, &fragment.replace('\n', "\r\n"));
            somar(&mut fnv, &format!("{PROPRIEDADES}{fragment}"));
            somar(&mut fnv, &format!("{fragment}\nx[^1]\n\n[^1]: nota\n"));
        }
        for round in 0..rounds {
            let mut text = String::new();
            if round % 5 == 1 {
                text.push_str(PROPRIEDADES);
            }
            for _ in 0..rng.usize(1..10) {
                text.push_str(fragments[rng.usize(..fragments.len())]);
                if rng.u8(..4) == 0 {
                    text.push('\n');
                }
            }
            if round % 5 == 2 {
                text = text.replace('\n', "\r\n");
            }
            if round % 2 == 0 {
                for _ in 0..rng.usize(1..6) {
                    estragar(&mut rng, &mut text, &alphabet);
                }
            }
            somar(&mut fnv, &text);
        }
        fnv.0
    }

    /// Tirados do código de antes (run 52521114340). Nunca regravar para acomodar uma otimização.
    const ESPERADOS: &[(&str, u64)] = &[
        ("tabelas", 0x1b9ac580bd7fb96d),
        ("callouts", 0x3897c812e13eeb6c),
        ("marca", 0x24dbf5b259ef237a),
        ("html", 0xd1b67c6fd24e7b2c),
        ("dolar", 0x026fa84b43c269d6),
        ("propriedades", 0x33269b84a1daed9b),
        ("crlf", 0x6a23a7f40b20f4c1),
        ("emojis", 0x50156688f447ca14),
        ("rodape", 0x917cbb59843be4a1),
        ("codigo", 0x90012dd86a395a42),
        ("listas", 0x74d5e5437e2441f3),
        ("links", 0x8ac5c7364d85305f),
        ("vazio", 0x53b6b90ac74d96f1),
        ("mistura", 0x32c73343d45e18e0),
    ];

    #[test]
    fn a_analise_da_o_mesmo_resultado_de_antes_da_otimizacao() {
        let mut obtidos = Vec::new();
        for (index, (family, fragments)) in FAMILIAS.iter().enumerate() {
            let seed = 20261229 + index as u64;
            obtidos.push((*family, resumo(fragments, seed, 60)));
        }
        let todos: Vec<&str> = FAMILIAS
            .iter()
            .flat_map(|(_, fragments)| fragments.iter().copied())
            .collect();
        obtidos.push(("mistura", resumo(&todos, 1, 600)));
        let lista: String = obtidos
            .iter()
            .map(|(family, value)| format!("        (\"{family}\", {value:#018x}),\n"))
            .collect();
        assert!(
            obtidos == ESPERADOS,
            "a análise mudou de resultado; obtidos:\n{lista}"
        );
    }
}

#[cfg(test)]
mod edicao_completa_tests {
    //! Plano da edição completa: os blocos novos do menu "/", o sumário e o sublinhado.
    use super::*;

    /// O texto sem as marcas `¦` e a faixa (em caracteres) que elas apontam.
    fn marked(source: &str) -> (String, Range<usize>) {
        let mut marks = Vec::new();
        let mut text = String::new();
        for c in source.chars() {
            if c == '¦' {
                marks.push(text.chars().count());
            } else {
                text.push(c);
            }
        }
        let first = marks[0];
        (text, first..*marks.last().unwrap())
    }

    fn shown(text: &str, selection: Range<usize>) -> String {
        let mut chars: Vec<char> = text.chars().collect();
        chars.insert(selection.end, '¦');
        if selection.start != selection.end {
            chars.insert(selection.start, '¦');
        }
        chars.into_iter().collect()
    }

    fn slash(source: &str, item: SlashItem) -> String {
        let (mut text, cursor) = marked(source);
        let query = slash_query(&text, cursor.end).expect("a barra abre o menu");
        let caret = apply_slash(&mut text, &query, item).expect("aplica");
        shown(&text, caret..caret)
    }

    fn insert(source: &str, item: SlashItem) -> String {
        let (mut text, selection) = marked(source);
        let caret = insert_block(&mut text, selection, item).expect("insere");
        shown(&text, caret..caret)
    }

    #[test]
    fn o_filtro_acha_os_blocos_novos_sem_acento() {
        let found = |filter: &str| slash_items(filter);
        assert_eq!(found("").len(), 19);
        assert_eq!(
            found("titulo"),
            [1, 2, 3, 4].map(SlashItem::Heading).to_vec()
        );
        assert_eq!(found("equacao"), [SlashItem::Equation]);
        assert_eq!(found("sumario"), [SlashItem::Contents]);
        assert_eq!(found("mermaid"), [SlashItem::Mermaid]);
        assert_eq!(found("imagem"), [SlashItem::Image]);
        assert_eq!(found("incorporada"), [SlashItem::NoteEmbed]);
    }

    #[test]
    fn titulo_4_equacao_mermaid_e_incorporada() {
        assert_eq!(slash("/¦", SlashItem::Heading(4)), "#### ¦");
        assert_eq!(
            slash("antes\n/¦\ndepois", SlashItem::Equation),
            "antes\n\n$$\n¦\n$$\n\ndepois"
        );
        assert_eq!(
            slash("antes\r\n/¦\r\ndepois", SlashItem::Equation),
            "antes\r\n\r\n$$\r\n¦\r\n$$\r\n\r\ndepois"
        );
        assert_eq!(slash("/¦", SlashItem::Equation), "$$\n¦\n$$");
        assert_eq!(
            slash("/¦", SlashItem::Mermaid),
            "```mermaid\nflowchart LR\n    A[Início] --> B[Fim]¦\n```"
        );
        assert_eq!(
            slash("ação 🎉\n\n/¦", SlashItem::NoteEmbed),
            "ação 🎉\n\n![[¦]]"
        );
        assert_eq!(slash("/ima¦", SlashItem::Image), "![[¦]]");
    }

    #[test]
    fn a_imagem_entra_dentro_do_embed_vazio() {
        let mut text = String::from("é\n\n![[]]");
        let caret = fill_embed(&mut text, 6, "foto ç.png").unwrap();
        assert_eq!(text, "é\n\n![[foto ç.png]]");
        assert_eq!(caret, text.chars().count());
        assert_eq!(fill_embed(&mut text, 0, "x.png"), None);
    }

    #[test]
    fn o_sumario_ignora_codigo_e_propriedades_e_recua_pelos_niveis() {
        let note = "---\ntitle: x # não\n---\n# Um\n\n```\n# código\n```\n\n\
                    ### Três: a | b\n\n## Dois [[x]] #tag\n\n## C# e [link](a.md) ^id\n";
        assert_eq!(
            table_of_contents(note).unwrap(),
            "- [[#Um]]\n  - [[#Três a b]]\n  - [[#Dois x tag]]\n  - [[#C e link (a.md)|C# e link]]"
        );
        assert_eq!(table_of_contents("sem título\n\n```\n# nada\n```\n"), None);
        let (mut text, cursor) = marked("texto\n\n/¦");
        let query = slash_query(&text, cursor.end).unwrap();
        assert_eq!(apply_slash(&mut text, &query, SlashItem::Contents), None);
        assert_eq!(text, "texto\n\n/");
    }

    #[test]
    fn cada_link_do_sumario_abre_o_titulo_certo() {
        let note = "# Um\n\n## Preço: R$ 10 | [novo]\n\n## C# na prática\n\n## `código` e **forte**\n\n\
                    ## [[Alpha|apelido]] aqui\n\n## <u>Sub</u> linhado\n\n## Ação 🎉 %%x%%\n";
        let headings = crate::structure::outline(note);
        let list = table_of_contents(note).unwrap();
        let links: Vec<&str> = list
            .lines()
            .map(|line| {
                let start = line.find("[[#").unwrap() + 3;
                let link = &line[start..line.len() - 2];
                let (target, alias) = link.split_once('|').unwrap_or((link, ""));
                assert!(!alias.contains(['|', '[', ']']), "{link}");
                target
            })
            .collect();
        assert_eq!(links.len(), headings.len(), "{list}");
        for (link, heading) in links.iter().zip(&headings) {
            assert!(!link.contains(['#', '|', '[', ']']), "{link}");
            assert_eq!(
                crate::structure::find_anchor(note, link),
                Some(heading.character),
                "{link} em {list}"
            );
        }
    }

    #[test]
    fn inserir_pelo_menu_nao_apaga_a_selecao_nem_cai_dentro_de_bloco() {
        assert_eq!(
            insert("um ¦dois¦ três", SlashItem::Rule),
            "um dois três\n\n---\n¦"
        );
        assert_eq!(
            insert("um¦\ndois", SlashItem::NoteEmbed),
            "um\n\n![[¦]]\n\ndois"
        );
        assert_eq!(insert("um\n\n¦", SlashItem::NoteEmbed), "um\n\n![[¦]]");
        // Dentro de código, o bloco vai para depois da cerca.
        assert_eq!(
            insert("```\nco¦digo\n```\nfim", SlashItem::Equation),
            "```\ncodigo\n```\n\n$$\n¦\n$$\n\nfim"
        );
        // No front matter, vai para o começo do corpo.
        assert_eq!(
            insert("---\na: ¦1\n---\ncorpo", SlashItem::NoteEmbed),
            "---\na: 1\n---\ncorpo\n\n![[¦]]"
        );
        // Uma seleção que termina no começo da linha seguinte fica na de cima.
        assert_eq!(
            insert("¦um\n¦dois", SlashItem::NoteEmbed),
            "um\n\n![[¦]]\n\ndois"
        );
        // CRLF continua CRLF.
        assert_eq!(
            insert("ação¦\r\nfim", SlashItem::NoteEmbed),
            "ação\r\n\r\n![[¦]]\r\n\r\nfim"
        );
        let (mut text, _) = marked("sem título¦");
        assert_eq!(insert_block(&mut text, 10..10, SlashItem::Contents), None);
        assert_eq!(text, "sem título");
    }

    #[test]
    fn transformar_uma_linha_vazia_poe_a_marca() {
        let turn = |source: &str, kind| {
            let (mut text, selection) = marked(source);
            let range = turn_into(&mut text, selection, kind).expect("transforma");
            shown(&text, range)
        };
        assert_eq!(turn("a\n\n¦", BlockKind::Heading(4)), "a\n\n#### ¦");
        assert_eq!(turn("¦\nb", BlockKind::Task), "- [ ] ¦\nb");
        assert_eq!(turn("ti¦tulo", BlockKind::Heading(4)), "¦#### titulo¦");
    }

    #[test]
    fn sublinhar_marca_cada_linha_e_repetir_desfaz() {
        let toggle = |source: &str| {
            let (mut text, selection) = marked(source);
            let range = toggle_underline(&mut text, selection).expect("sublinha");
            shown(&text, range)
        };
        let once = toggle("um ¦texto¦ aqui");
        assert_eq!(once, "um <u>¦texto¦</u> aqui");
        assert_eq!(toggle(&once), "um ¦texto¦ aqui");
        // As marcas selecionadas junto também saem.
        assert_eq!(toggle("um ¦<u>texto</u>¦ aqui"), "um ¦texto¦ aqui");
        // Várias linhas, uma marca por linha, depois da marca do bloco; CRLF, acento e emoji.
        let once = toggle("- ¦ação\r\n\r\n## Órgão 🎉\r\n> três¦");
        assert_eq!(
            once,
            "- <u>¦ação</u>\r\n\r\n## <u>Órgão 🎉</u>\r\n> <u>três¦</u>"
        );
        assert_eq!(toggle(&once), "- ¦ação\r\n\r\n## Órgão 🎉\r\n> três¦");
        assert_eq!(
            toggle("> [!note] ¦Aviso\n> corpo¦"),
            "> [!note] <u>¦Aviso</u>\n> <u>corpo¦</u>"
        );
        // Sem seleção, o par vazio com o cursor dentro; de novo, some.
        assert_eq!(toggle("ab¦"), "ab<u>¦</u>");
        assert_eq!(toggle("ab<u>¦</u>"), "ab¦");
    }

    #[test]
    fn sublinhar_nao_mexe_em_codigo_nem_em_propriedades() {
        for source in [
            "```\n¦a¦\n```",
            "`a ¦b¦ c`",
            "antes ¦x\n```\ny¦\n```",
            "---\na: ¦b¦\n---\n",
            "¦\n\n¦",
        ] {
            let (mut text, selection) = marked(source);
            let original = text.clone();
            assert_eq!(toggle_underline(&mut text, selection), None, "{source:?}");
            assert_eq!(text, original, "{source:?}");
        }
    }

    #[test]
    fn limpar_formatacao_tira_o_sublinhado() {
        let (mut text, selection) = marked("um <u>¦**dois**¦</u> <mark>três</mark>");
        let range = clear_inline_formatting(&mut text, selection);
        assert_eq!(shown(&text, range), "um ¦dois¦ <mark>três</mark>");
        let (mut text, selection) = marked("¦<u>a</u> e <u>b</u>¦");
        clear_inline_formatting(&mut text, selection);
        assert_eq!(text, "a e b");
    }

    #[test]
    fn sublinhar_trecho_so_de_espaco_nao_derruba() {
        for source in [
            "um¦ ¦dois",
            "-¦  ¦",
            "¦-  ¦",
            "> [!note]¦ ¦",
            "## ¦ ¦",
            "a ¦   ¦ b",
        ] {
            let (mut text, selection) = marked(source);
            let original = text.clone();
            assert_eq!(toggle_underline(&mut text, selection), None, "{source:?}");
            assert_eq!(text, original, "{source:?}");
        }
        // A primeira linha só entra com o espaço do fim: fica como estava.
        let (mut text, selection) = marked("um¦ \r\n\r\ndois¦");
        toggle_underline(&mut text, selection).expect("sublinha a segunda linha");
        assert_eq!(text, "um \r\n\r\n<u>dois</u>");
    }

    #[test]
    fn nenhuma_ferramenta_derruba_com_a_selecao_em_qualquer_lugar() {
        let notes = [
            "um dois \n três",
            "-  \n- [ ] \n1. \n> \n",
            "> [!note] \n> a \n>  b",
            "## \n#  t # \n  \n",
            "| a |  |\n|---|--|\n|  | ç |\n",
            "```\n  \n```\n  `x`  \n",
            "---\n a: 1\n---\n \n",
            "[ref]: u \n<br> \n$$\n \n$$\n",
            "==a== <u> </u> <mark> </mark> **  ** 🎉 ",
            "a\r\n \r\n\r\nb ",
        ];
        let kinds = [
            BlockKind::Paragraph,
            BlockKind::Heading(1),
            BlockKind::Heading(4),
            BlockKind::Bullet,
            BlockKind::Numbered,
            BlockKind::Task,
            BlockKind::Quote,
            BlockKind::CodeBlock,
        ];
        for note in notes {
            let end = note.chars().count();
            for from in 0..=end {
                for to in from..=end {
                    // A mensagem do pânico não diz onde: a linha abaixo diz.
                    let _context = Context(note, from, to);
                    toggle_underline(&mut note.to_owned(), from..to);
                    clear_inline_formatting(&mut note.to_owned(), from..to);
                    external_link(&mut note.to_owned(), from..to);
                    wrap(&mut note.to_owned(), from..to, "**", "**");
                    crate::highlight::toggle_native(
                        &mut note.to_owned(),
                        from..to,
                        crate::highlight::NativeColor::Yellow,
                    );
                    for item in SlashItem::ALL {
                        insert_block(&mut note.to_owned(), from..to, item);
                    }
                    for kind in kinds {
                        turn_into(&mut note.to_owned(), from..to, kind);
                    }
                }
            }
        }
    }

    /// Diz qual nota e qual seleção estavam em uso quando um teste entra em pânico.
    struct Context<'a>(&'a str, usize, usize);

    impl Drop for Context<'_> {
        fn drop(&mut self) {
            if std::thread::panicking() {
                eprintln!("nota {:?}, seleção {}..{}", self.0, self.1, self.2);
            }
        }
    }

    #[test]
    fn bloco_novo_vai_depois_da_citacao_do_callout_e_da_lista_com_codigo() {
        assert_eq!(
            insert("> [!note] T\n> a¦\n> b", SlashItem::Rule),
            "> [!note] T\n> a\n> b\n\n---\n¦"
        );
        assert_eq!(
            insert("> um¦\n> dois\n\nfim", SlashItem::NoteEmbed),
            "> um\n> dois\n\n![[¦]]\n\nfim"
        );
        assert_eq!(
            insert("> ```\n> co¦de\n> ```", SlashItem::Equation),
            "> ```\n> code\n> ```\n\n$$\n¦\n$$"
        );
        assert_eq!(
            insert("> a\n> > b¦\n> c\n\nfim", SlashItem::NoteEmbed),
            "> a\n> > b\n> c\n\n![[¦]]\n\nfim"
        );
        assert_eq!(
            insert(
                "- item\n\n  ```\n  co¦de\n  ```\n\n  mais\n- outro",
                SlashItem::NoteEmbed
            ),
            "- item\n\n  ```\n  code\n  ```\n\n  mais\n- outro\n\n![[¦]]"
        );
        // Uma lista sem código continua aceitando o bloco no meio.
        assert_eq!(
            insert("- um¦\n- dois", SlashItem::NoteEmbed),
            "- um\n\n![[¦]]\n\n- dois"
        );
    }

    #[test]
    fn cerca_sem_fechamento_recusa_o_bloco() {
        assert_eq!(
            insert("antes¦\n\nfim", SlashItem::Columns(2)),
            "antes\n\n> [!multi-column]\n>\n> > [!note] Coluna 1\n> > ¦\n>\n\
             > > [!note] Coluna 2\n> > \n\nfim"
        );
        assert_eq!(
            insert("a¦\r\nb", SlashItem::Columns(3)),
            "a\r\n\r\n> [!multi-column]\r\n>\r\n> > [!note] Coluna 1\r\n> > ¦\r\n>\r\n\
             > > [!note] Coluna 2\r\n> > \r\n>\r\n> > [!note] Coluna 3\r\n> > \r\n\r\nb"
        );
        for source in ["```\nco¦de", "```\nco¦de\n\nfim", "a\n\n~~~\n¦"] {
            let (mut text, selection) = marked(source);
            let original = text.clone();
            assert_eq!(
                insert_block(&mut text, selection, SlashItem::Rule),
                None,
                "{source:?}"
            );
            assert_eq!(text, original, "{source:?}");
        }
        // Antes da cerca aberta continua podendo.
        assert_eq!(
            insert("antes¦\n\n```\nx", SlashItem::NoteEmbed),
            "antes\n\n![[¦]]\n\n```\nx"
        );
    }

    #[test]
    fn sublinhar_pula_as_linhas_que_sao_marca() {
        let all = |note: &str| {
            let mut text = note.to_owned();
            toggle_underline(&mut text, 0..note.chars().count()).expect("sublinha");
            text
        };
        assert_eq!(
            all("| a | b c |\n| - | :-: |\n| d\\|e |  |"),
            "| <u>a</u> | <u>b c</u> |\n| - | :-: |\n| <u>d\\|e</u> |  |"
        );
        assert_eq!(
            all("> | q | r |\n> |---|---|"),
            "> | <u>q</u> | <u>r</u> |\n> |---|---|"
        );
        assert_eq!(
            all("x\n\n---\n\n* * *\n___\n\ny"),
            "<u>x</u>\n\n---\n\n* * *\n___\n\n<u>y</u>"
        );
        assert_eq!(
            all("Um\n---\n\nDois\n==="),
            "<u>Um</u>\n---\n\n<u>Dois</u>\n==="
        );
        assert_eq!(
            all("a\n$$\nx + y\n$$\nb"),
            "<u>a</u>\n$$\nx + y\n$$\n<u>b</u>"
        );
        assert_eq!(
            all("[ref]: http://x.y\n[^1]: nota\n\n<div>\nx\n</div>\n\n<br>\n\nfim ^id"),
            "[ref]: http://x.y\n[^1]: <u>nota</u>\n\n<div>\nx\n</div>\n\n<br>\n\n<u>fim</u> ^id"
        );
        assert_eq!(
            all("> > fundo\n- > citado\n## T ##"),
            "> > <u>fundo</u>\n- > <u>citado</u>\n## <u>T</u> ##"
        );
        assert_eq!(all("---\na: 1\n---\ncorpo"), "---\na: 1\n---\n<u>corpo</u>");
        // Dentro de uma célula, só o selecionado.
        let (mut text, selection) = marked("| um ¦dois¦ três |\n|---|");
        toggle_underline(&mut text, selection).expect("sublinha");
        assert_eq!(text, "| um <u>dois</u> três |\n|---|");
    }

    #[test]
    fn marca_cruzada_com_sublinhado_continua_destacada() {
        let background = |text: &str| {
            let at = text.find(">a").unwrap() + 1;
            Markdown::parse(text)
                .spans
                .iter()
                .find(|span| span.range.contains(&at))
                .and_then(|span| span.style.html.background)
        };
        let plain = background("<mark>a b</mark>");
        assert!(plain.is_some());
        assert_eq!(background("<mark>a <u>b</mark> c</u>"), plain);
        assert_eq!(background("x <u><mark>a</u> b</mark>"), plain);
    }

    #[test]
    fn o_sumario_mostra_so_o_texto_do_titulo() {
        let note = "## Ver [apelido](http://x.y)\n## A <span style=\"color:red\">B</span>\n\
                    ## Ver [[Nota|outro]]\n## Passo: 1\n";
        assert_eq!(
            table_of_contents(note).unwrap(),
            "- [[#Ver apelido (http //x.y)|Ver apelido]]\n\
             - [[#A <span style=\"color red\">B</span>|A B]]\n\
             - [[#Ver Nota outro|Ver outro]]\n\
             - [[#Passo 1]]"
        );
        // No modo ao vivo, o `#` de um link para a própria nota fica escondido.
        let visible = |text: &str| -> String {
            Markdown::shown(text)
                .spans
                .iter()
                .filter(|span| !span.style.hidden)
                .map(|span| &text[span.range.clone()])
                .collect()
        };
        assert_eq!(visible("[[#Texto]]"), "Texto");
        assert_eq!(visible("[[#Texto|apelido]]"), "apelido");
        assert_eq!(visible("[[#^bloco]]"), "#^bloco");
        assert_eq!(visible("[[Nota#Texto]]"), "Nota#Texto");
        assert_eq!(
            visible("a `[[#x]]` [[#Um]] e [[#Dois]]"),
            "a [[#x]] Um e Dois"
        );
    }

    #[test]
    fn titulos_repetidos_levam_o_pai_no_link() {
        let note = "# A\n## Exemplo\n# B\n## Exemplo\n";
        assert_eq!(
            table_of_contents(note).unwrap(),
            "- [[#A]]\n  - [[#Exemplo]]\n- [[#B]]\n  - [[#B#Exemplo|Exemplo]]"
        );
        let second = note
            .rfind("## Exemplo")
            .map(|at| note[..at].chars().count());
        assert_eq!(crate::structure::find_anchor(note, "B#Exemplo"), second);
    }

    #[test]
    fn propriedades_com_erro_nao_viram_titulo() {
        assert_eq!(
            table_of_contents("---\ntitle: a: b\n---\n# A\n").unwrap(),
            "- [[#A]]"
        );
        // Duas linhas divisórias com um título no meio não são propriedades.
        assert_eq!(
            table_of_contents("---\n\n# A\n\ntexto\n\n---\n").unwrap(),
            "- [[#A]]"
        );
    }

    #[test]
    fn sumario_de_cinco_mil_titulos_nao_trava() {
        use std::fmt::Write;
        let mut note = String::new();
        for i in 0..5000 {
            write!(note, "## Título {i}\n\ntexto ç {i}\n\n").unwrap();
        }
        let started = std::time::Instant::now();
        let list = table_of_contents(&note).unwrap();
        let spent = started.elapsed();
        eprintln!("sumário de 5000 títulos: {spent:?}");
        assert_eq!(list.lines().count(), 5000);
        assert!(spent < std::time::Duration::from_secs(2), "{spent:?}");
    }

    #[test]
    fn sublinhar_pula_codigo_dentro_de_citacao_callout_e_lista() {
        let all = |note: &str| {
            let mut text = note.to_owned();
            toggle_underline(&mut text, 0..note.chars().count()).expect("sublinha");
            text
        };
        assert_eq!(
            all("> [!note] T\n> ```\n> código\n> ```"),
            "> [!note] <u>T</u>\n> ```\n> código\n> ```"
        );
        assert_eq!(
            all("> a\n>\n>     recuado\n\nb\n\n    código\n\nc"),
            "> <u>a</u>\n>\n>     recuado\n\n<u>b</u>\n\n    código\n\n<u>c</u>"
        );
        assert_eq!(
            all("- a\n\n  > ~~~\n  > x\n  > ~~~\n\n- b\n\n          y"),
            "- <u>a</u>\n\n  > ~~~\n  > x\n  > ~~~\n\n- <u>b</u>\n\n          y"
        );
        // Depois de uma cerca aberta na linha do marcador, o texto de fora continua sendo texto.
        assert_eq!(
            all_after("- ```js\n  x\n  ```\n\n¦fim¦"),
            "- ```js\n  x\n  ```\n\n<u>fim</u>"
        );
        // Só o cursor, dentro do código de uma citação: nada.
        let (mut text, cursor) = marked("> ```\n> co¦de\n> ```");
        assert_eq!(toggle_underline(&mut text, cursor), None);
    }

    /// Sublinha a seleção marcada e devolve o texto.
    fn all_after(source: &str) -> String {
        let (mut text, selection) = marked(source);
        toggle_underline(&mut text, selection).expect("sublinha");
        text
    }

    #[test]
    fn cerca_fechada_na_linha_do_marcador_nao_e_cerca_aberta() {
        for (source, wanted) in [
            (
                "- ```js\n  x\n  ```\n\nfim¦",
                "- ```js\n  x\n  ```\n\nfim\n\n---\n¦",
            ),
            (
                "1. ```bash\n   x\n   ```\n\nfim¦",
                "1. ```bash\n   x\n   ```\n\nfim\n\n---\n¦",
            ),
            // A cerca aberta de um item de lista acaba com o item.
            ("- ```\n  x\n\nfim¦", "- ```\n  x\n\nfim\n\n---\n¦"),
        ] {
            assert_eq!(insert(source, SlashItem::Rule), wanted, "{source:?}");
        }
        // Na linha recuada que ainda é da cerca, o bloco sai da lista.
        let (mut text, cursor) = marked("- ```\n  x\n  ¦");
        insert_block(&mut text, cursor, SlashItem::Rule).expect("insere");
        assert!(text.starts_with("- ```\n  x\n\n---"), "{text:?}");
        // O "/" segue a mesma regra.
        for source in [
            "- ```js\n  x\n  ```\n\n/¦",
            "1. ```bash\n   x\n   ```\n\n/¦",
        ] {
            let (text, cursor) = marked(source);
            assert!(slash_query(&text, cursor.end).is_some(), "{source:?}");
        }
        let (text, cursor) = marked("- ```js\n  x\n  ```\n\n```\n/¦");
        assert_eq!(slash_query(&text, cursor.end), None);
    }

    /// Família da régua com `<u>`, separada das 14 de `mod regua` para não mudar os valores delas.
    #[test]
    fn a_analise_do_sublinhado_nao_muda() {
        let fragments = [
            "um <u>dois</u> três\n",
            "<u>**a**</u> **<u>b</u>** *<u>c</u>*\n",
            "<mark>a <u>b</mark> c</u>\n",
            "<u><mark>a</u> b</mark>\n",
            "<u>sem fim\n\ndepois</u>\n",
            "</u> só fecha <u></u>\n",
            "- <u>item</u>\n> <u>citado</u>\n## <u>Título</u>\n",
            "| <u>a</u> | b |\n|---|---|\n",
            "`<u>código</u>` e [[<u>x</u>]] e ==<u>y</u>==\n",
            "> [!note] <u>Aviso</u>\r\n> corpo\r\n",
        ];
        let mut fnv = crate::editor::regua::Fnv(0xcbf2_9ce4_8422_2325);
        for fragment in fragments {
            crate::editor::regua::somar(&mut fnv, fragment);
            crate::editor::regua::somar(&mut fnv, &fragment.repeat(2));
        }
        crate::editor::regua::somar(&mut fnv, &fragments.concat());
        // Tirado depois de `<mark>` e `<u>` cruzados casarem cada um com o seu (run 52660821427).
        assert_eq!(
            fnv.0, 0x21fc_b9c1_3343_09ff,
            "valor obtido: {:#018x}",
            fnv.0
        );
    }
}
