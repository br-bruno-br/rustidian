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
    let caret = text
        .char_indices()
        .nth(caret)
        .map_or(text.len(), |(i, _)| i);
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
    if Markdown::parse(text)
        .spans
        .iter()
        .any(|span| span.range.contains(&start) && span.style.code)
    {
        return None;
    }
    let end = caret
        + if text[caret..].starts_with("]]") {
            2
        } else {
            0
        };
    Some(LinkCompletion {
        query: query.into(),
        range: start..end,
    })
}

pub fn complete_link(text: &mut String, completion: &LinkCompletion, target: &str) -> usize {
    if text
        .get(completion.range.clone())
        .is_none_or(|source| !source.starts_with("[["))
    {
        return text.chars().count();
    }
    let prefix = text[..completion.range.start].chars().count();
    let replacement = format!("[[{target}]]");
    let caret = prefix + replacement.chars().count();
    text.replace_range(completion.range.clone(), &replacement);
    caret
}

impl Markdown {
    pub fn parse(text: &str) -> Self {
        let mut all_maths = Vec::new();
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
                    Some(crate::inline_style::Tag::Close(element))
                        if mark_stack
                            .last()
                            .is_some_and(|(open, _, _)| *open == element) =>
                    {
                        let (_, opening, style) = mark_stack.pop().unwrap();
                        marks.push((opening, range, style));
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        let mut maths = all_maths.clone();
        if let Ok(Some(properties)) = crate::metadata::frontmatter(text) {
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
        for (range, _) in crate::vault::wiki_spans_outside(text, &all_maths) {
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

/// One style per byte, plus every offset where a patch began or ended: a span
/// can only change there, so building spans compares styles at those offsets
/// instead of at every character.
struct Styles {
    bytes: Vec<Style>,
    edge: Vec<bool>,
}

impl Styles {
    fn new(len: usize) -> Self {
        Self {
            bytes: vec![Style::default(); len],
            edge: vec![false; len + 1],
        }
    }

    fn get(&self, index: usize) -> Option<&Style> {
        self.bytes.get(index)
    }

    fn patch(&mut self, range: Range<usize>, mut f: impl FnMut(&mut Style)) {
        self.edge[range.start] = true;
        self.edge[range.end] = true;
        for style in &mut self.bytes[range] {
            f(style);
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

    /// Maximal runs of one style, also split at math boundaries. Identical to
    /// comparing every character (`spans_per_char`): between two edges no patch
    /// touched any byte, so the style is constant there.
    fn spans(&self, text: &str, maths: &[crate::math::Span]) -> Vec<Span> {
        let mut spans = Vec::new();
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
            if self.bytes[index] != self.bytes[start] || math_boundaries.peek() == Some(&index) {
                spans.push(Span {
                    range: start..index,
                    style: self.bytes[start],
                });
                start = index;
            }
        }
        if start < text.len() {
            spans.push(Span {
                range: start..text.len(),
                style: self.bytes[start],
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
            if self.bytes[index] != self.bytes[start] || math_boundaries.peek() == Some(&index) {
                spans.push(Span {
                    range: start..index,
                    style: self.bytes[start],
                });
                start = index;
            }
        }
        if start < text.len() {
            spans.push(Span {
                range: start..text.len(),
                style: self.bytes[start],
            });
        }
        spans
    }
}

impl std::ops::Index<usize> for Styles {
    type Output = Style;
    fn index(&self, index: usize) -> &Style {
        &self.bytes[index]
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
    if text[..start].ends_with(opening) && text[end..].starts_with(closing) && italic_present {
        text.replace_range(end..end + closing.len(), "");
        text.replace_range(start - opening.len()..start, "");
        selection.start - size..selection.end - size
    } else {
        text.insert_str(end, closing);
        text.insert_str(start, opening);
        selection.start + size..selection.end + size
    }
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
    let mut result = selection;
    for (position, remove) in edits.into_iter().rev() {
        let character = text[..position].chars().count();
        for end in [&mut result.start, &mut result.end] {
            if *end >= character {
                *end =
                    character + (*end - character).saturating_sub(remove) + usize::from(!outdent);
            }
        }
        text.replace_range(position..position + remove, if outdent { "" } else { "\t" });
    }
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
        let remaining = if marker.is_some() {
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
        let cursor = text[..line_start].chars().count() + remaining.chars().count();
        text.replace_range(line_start..line_end, &remaining);
        return Some(cursor..cursor);
    }
    let mut continuation = format!("\n{indent}{quote}");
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

/// O byte de cada índice de caractere (o fim do texto conta).
fn char_byte(text: &str, character: usize) -> Option<usize> {
    text.char_indices()
        .map(|(index, _)| index)
        .chain([text.len()])
        .nth(character)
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

/// Alt+↑/↓: troca as linhas que a seleção toca com a linha de cima ou de baixo, e a seleção vai
/// junto. Nada muda (e volta `None`) na primeira linha para cima ou na última para baixo.
/// Seleções em caracteres, como no editor.
pub fn move_lines(text: &mut String, selection: Range<usize>, up: bool) -> Option<Range<usize>> {
    let (start, end) = (
        char_byte(text, selection.start)?,
        char_byte(text, selection.end)?,
    );
    if start > end {
        return None;
    }
    let (first, last) = touched_lines(text, start, end);
    let block = text[first..last].to_owned();
    if up {
        if first == 0 {
            return None;
        }
        let above = text[..first - 1].rfind('\n').map_or(0, |index| index + 1);
        let previous = text[above..first - 1].to_owned();
        text.replace_range(above..last, &format!("{block}\n{previous}"));
        let shift = previous.chars().count() + 1;
        Some(selection.start - shift..selection.end - shift)
    } else {
        // A linha vazia depois da quebra final não conta: mover para ela tiraria o fim de linha
        // do arquivo.
        if last == text.len() || last + 1 == text.len() {
            return None;
        }
        let below = text[last + 1..]
            .find('\n')
            .map_or(text.len(), |index| last + 1 + index);
        let next = text[last + 1..below].to_owned();
        text.replace_range(first..below, &format!("{next}\n{block}"));
        let shift = next.chars().count() + 1;
        Some(selection.start + shift..selection.end + shift)
    }
}

/// Shift+Alt+↑/↓: copia as linhas que a seleção toca logo abaixo delas. Para baixo a seleção vai
/// para a cópia; para cima fica na de cima (que passa a ser a cópia), como no VS Code.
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
    let block = text[first..last].to_owned();
    text.insert_str(last, &format!("\n{block}"));
    if down {
        let shift = block.chars().count() + 1;
        Some(selection.start + shift..selection.end + shift)
    } else {
        Some(selection)
    }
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
    // (byte, texto inserido, byte trocado): da última linha para a primeira.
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
    let mut result = selection;
    for (position, inserted, replace) in edits.into_iter().rev() {
        if replace {
            text.replace_range(position..position + 1, inserted);
            continue;
        }
        let character = text[..position].chars().count();
        let length = inserted.chars().count();
        // O cursor no começo da linha passa para depois do marcador; uma seleção que começa ali
        // continua pegando a linha inteira.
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
