use crate::editor::Markdown;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

#[derive(Clone, Debug)]
pub struct Section {
    pub key: String,
    pub level: u8,
    pub heading: Range<usize>,
    pub body: Range<usize>,
    pub heading_chars: Range<usize>,
    pub body_chars: Range<usize>,
}

/// A list item with lines under it (sub-items, continuation lines): its first line stays, those
/// lines fold away. Folded with the same `collapsed` set as the sections; keys start with `li:`,
/// which no heading key does (those start with the level digit).
#[derive(Clone, Debug)]
pub struct ListFold {
    pub key: String,
    /// Character of the item marker (`-`, `*`, `+` or the digits), after any indent.
    pub marker_chars: usize,
    /// Where the item's first line ends, before its newline: the caret goes here when it folds.
    pub line_end_chars: usize,
    pub body_chars: Range<usize>,
    pub at_eof: bool,
}

#[derive(Default, Clone)]
pub struct Sections(pub Vec<Section>, pub Vec<ListFold>);

impl Sections {
    pub fn new(source: &str, parsed: &Markdown) -> Self {
        let mut sections = Vec::new();
        let mut occurrences = HashMap::new();
        // Headings come in text order, so one forward walk converts their bytes to characters.
        let mut counted = (0, 0);
        let mut chars_at = |byte: usize| {
            if byte < counted.0 {
                counted = (0, 0);
            }
            counted = (byte, counted.1 + source[counted.0..byte].chars().count());
            counted.1
        };
        let total_chars = source.chars().count();
        for &start in &parsed.heading_starts {
            let first_end = source[start..]
                .find('\n')
                .map_or(source.len(), |i| start + i + 1);
            let line = source[start..first_end].trim_end();
            let content = line.trim_start_matches(' ');
            if line.len() - content.len() > 3
                || content.starts_with(['>', '\t'])
                || content.starts_with("- ")
                || content.starts_with("* ")
                || content.starts_with("+ ")
            {
                continue;
            }
            let content_start = start + line.len() - content.len();
            let span = parsed
                .spans
                .partition_point(|span| span.range.end <= content_start);
            let Some(level) = parsed
                .spans
                .get(span)
                .map(|span| span.style.heading)
                .filter(|&level| level > 0)
            else {
                continue;
            };
            let end = parsed
                .setext_markers
                .iter()
                .find(|marker| marker.start == first_end)
                .map_or(first_end, |marker| {
                    source[marker.end..]
                        .find('\n')
                        .map_or(source.len(), |i| marker.end + i + 1)
                });
            let title = content.trim_start_matches('#').trim();
            let occurrence = occurrences.entry((level, title)).or_insert(0);
            let key = format!("{level}:{title}:{occurrence}");
            *occurrence += 1;
            let char_start = chars_at(start);
            let char_end = chars_at(end);
            sections.push(Section {
                key,
                level,
                heading: start..end,
                body: end..source.len(),
                heading_chars: char_start..char_end,
                body_chars: char_end..total_chars,
            });
        }
        for index in 0..sections.len() {
            if let Some(next) = sections[index + 1..]
                .iter()
                .find(|next| next.level <= sections[index].level)
            {
                let (end, chars) = (next.heading.start, next.heading_chars.start);
                sections[index].body.end = end;
                sections[index].body_chars.end = chars;
            }
        }
        Self(sections, list_folds(source, parsed))
    }

    pub fn hidden(&self, collapsed: &HashSet<String>) -> Vec<Range<usize>> {
        if collapsed.is_empty() {
            return Vec::new();
        }
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for section in &self.0 {
            if collapsed.contains(&section.key)
                && !section.body_chars.is_empty()
                && !ranges
                    .last()
                    .is_some_and(|range| range.contains(&section.heading_chars.start))
            {
                ranges.push(section.body_chars.clone());
            }
        }
        let headings = ranges.len();
        ranges.extend(
            self.1
                .iter()
                .filter(|fold| collapsed.contains(&fold.key))
                .map(|fold| fold.body_chars.clone()),
        );
        if ranges.len() > headings {
            // An item's body can sit inside a heading's (or another item's): keep the union.
            ranges.sort_by_key(|range| range.start);
            let mut merged: Vec<Range<usize>> = Vec::new();
            for range in ranges {
                match merged.last_mut() {
                    Some(last) if last.end >= range.start => last.end = last.end.max(range.end),
                    _ => merged.push(range),
                }
            }
            return merged;
        }
        ranges
    }

    pub fn expand_at(&self, character: usize, collapsed: &mut HashSet<String>) {
        let eof = self.0.last().map_or(0, |section| section.body_chars.end);
        for section in &self.0 {
            if section.body_chars.contains(&character)
                || !section.body_chars.is_empty()
                    && character == eof
                    && section.body_chars.end == eof
            {
                collapsed.remove(&section.key);
            }
        }
        for fold in &self.1 {
            if fold.body_chars.contains(&character)
                || fold.at_eof && character == fold.body_chars.end
            {
                collapsed.remove(&fold.key);
            }
        }
    }

    pub fn reveal(&self, character: usize, collapsed: &mut HashSet<String>) {
        self.expand_at(character, collapsed);
        for section in &self.0 {
            if section.heading_chars.contains(&character) {
                collapsed.remove(&section.key);
            }
        }
    }
}

/// A list item read off its first line.
struct Item<'a> {
    /// Characters of whitespace before the marker.
    indent_chars: usize,
    /// Column where the item's own text starts: lines indented at least this much belong to it.
    content_offset: usize,
    /// The text after the marker, for the key (a task's `[ ]` box is left out).
    key_text: &'a str,
}

/// The columns and bytes of whitespace that open a line (a tab goes to the next multiple of 4).
fn leading_indent(line: &str) -> (usize, usize) {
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

fn parse_item(line: &str) -> Option<Item<'_>> {
    let (indent, indent_chars) = leading_indent(line);
    let rest = &line[indent_chars..];
    let bytes = rest.as_bytes();
    let marker = match bytes.first()? {
        b'-' | b'*' | b'+' => 1,
        b'0'..=b'9' => {
            let digits = bytes
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            if digits > 9 || !matches!(bytes.get(digits), Some(b'.' | b')')) {
                return None;
            }
            digits + 1
        }
        _ => return None,
    };
    if !matches!(bytes.get(marker), Some(b' ' | b'\t')) {
        return None;
    }
    let after = &rest[marker..];
    let spaces = after.bytes().take_while(|&byte| byte == b' ').count();
    let text = after.trim();
    // CommonMark: one to four spaces after the marker are part of the item's indent.
    let padding = if text.is_empty() || spaces == 0 || spaces > 4 {
        1
    } else {
        spaces
    };
    let key_text = match text.as_bytes() {
        [b'[', _, b']'] => "",
        [b'[', _, b']', b' ', ..] => text[3..].trim_start(),
        _ => text,
    };
    Some(Item {
        indent_chars,
        content_offset: indent + marker + padding,
        key_text,
    })
}

/// The byte after the line that starts at `from` (after its newline, or the end of the text).
fn line_end(source: &str, from: usize) -> usize {
    source[from..]
        .find('\n')
        .map_or(source.len(), |at| from + at + 1)
}

/// One fold per list item that has lines under it. `Markdown::item_starts` says where the items
/// are (code blocks and quotes already left out); the lines under an item are the ones indented
/// at least as far as its text, blank lines between them included, those after the last not.
fn list_folds(source: &str, parsed: &Markdown) -> Vec<ListFold> {
    let mut folds = Vec::new();
    let mut occurrences: HashMap<&str, usize> = HashMap::new();
    // Items come in text order, so one forward walk converts their bytes to characters.
    let mut counted = (0, 0);
    for &start in &parsed.item_starts {
        let first_end = line_end(source, start);
        let Some(item) = parse_item(source[start..first_end].trim_end_matches(['\n', '\r'])) else {
            continue;
        };
        // The key counts every item with the same text, foldable or not, so one that gains
        // a child later does not renumber the ones after it.
        let occurrence = occurrences.entry(item.key_text).or_insert(0);
        let nth = *occurrence;
        *occurrence += 1;
        let mut body_end = first_end;
        let mut at = first_end;
        while at < source.len() {
            let next = line_end(source, at);
            let line = source[at..next].trim_end_matches(['\n', '\r']);
            if !line.trim().is_empty() {
                if leading_indent(line).0 < item.content_offset {
                    break;
                }
                body_end = next;
            }
            at = next;
        }
        if body_end == first_end {
            continue;
        }
        if start < counted.0 {
            counted = (0, 0);
        }
        let line_start = counted.1 + source[counted.0..start].chars().count();
        counted = (start, line_start);
        let body_start = line_start + source[start..first_end].chars().count();
        // O cursor fica antes da quebra inteira: nunca entre o `\r` e o `\n`.
        let ending = if source[start..first_end].ends_with("\r\n") {
            2
        } else {
            1
        };
        folds.push(ListFold {
            key: format!("li:{}:{nth}", item.key_text),
            marker_chars: line_start + item.indent_chars,
            line_end_chars: body_start - ending,
            body_chars: body_start..body_start + source[first_end..body_end].chars().count(),
            at_eof: body_end == source.len(),
        });
    }
    folds
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sections(source: &str) -> Sections {
        Sections::new(source, &Markdown::parse(source))
    }

    fn keys(keys: &[&str]) -> HashSet<String> {
        keys.iter().map(|key| (*key).to_owned()).collect()
    }

    /// The characters of lines `from..to` (zero-based, each with its newline).
    fn lines(source: &str, from: usize, to: usize) -> Range<usize> {
        let mut start = 0;
        let mut end = 0;
        let mut at = 0;
        for (index, line) in source.split_inclusive('\n').enumerate() {
            if index == from {
                start = at;
            }
            at += line.chars().count();
            if index + 1 == to {
                end = at;
            }
        }
        start..end
    }

    const NESTED: &str = "- a\n  - a1\n    - a11\n  - a2\n- [ ] task\n  continuation text\n  - [x] sub\n1. one\n   cont\n   1. nested\n2. two\n\n- last\n";

    #[test]
    fn a_nested_list_hides_everything_under_the_collapsed_item() {
        let found = sections(NESTED);
        assert_eq!(found.hidden(&keys(&["li:a:0"])), [lines(NESTED, 1, 4)]);
        assert_eq!(found.hidden(&keys(&["li:a1:0"])), [lines(NESTED, 2, 3)]);
        // The inner fold sits inside the outer one: one range, not two.
        assert_eq!(
            found.hidden(&keys(&["li:a:0", "li:a1:0"])),
            [lines(NESTED, 1, 4)]
        );
        // Deepest items and the ones with nothing under them offer no fold.
        let offered: Vec<_> = found.1.iter().map(|fold| fold.key.as_str()).collect();
        assert_eq!(
            offered,
            ["li:a:0", "li:a1:0", "li:task:0", "li:one:0"],
            "só quem tem filhos dobra"
        );
    }

    #[test]
    fn a_task_folds_with_its_continuation_and_keeps_its_key_when_checked() {
        let found = sections(NESTED);
        assert_eq!(found.hidden(&keys(&["li:task:0"])), [lines(NESTED, 5, 7)]);
        let checked = NESTED.replace("- [ ] task", "- [x] task");
        assert_eq!(
            sections(&checked).hidden(&keys(&["li:task:0"])),
            [lines(&checked, 5, 7)],
            "marcar a tarefa não solta a dobra"
        );
    }

    #[test]
    fn a_numbered_item_folds_its_indented_lines_but_not_the_next_number() {
        let found = sections(NESTED);
        assert_eq!(found.hidden(&keys(&["li:one:0"])), [lines(NESTED, 8, 10)]);
    }

    #[test]
    fn blank_lines_inside_the_item_hide_but_the_ones_after_it_stay() {
        let source = "- p\n\n  - c\n\n- q\n";
        assert_eq!(
            sections(source).hidden(&keys(&["li:p:0"])),
            [lines(source, 1, 3)]
        );
    }

    #[test]
    fn the_other_markers_fold_too() {
        for marker in ["*", "+", "1.", "7)"] {
            let source = format!("{marker} x\n   - y\n{marker} z\n");
            assert_eq!(
                sections(&source).hidden(&keys(&["li:x:0"])),
                [lines(&source, 1, 2)],
                "{marker}"
            );
        }
    }

    #[test]
    fn code_blocks_quotes_and_lone_items_offer_no_fold() {
        for source in [
            "```\n- a\n  - b\n```\n",
            "> - q\n>   - r\n",
            "- x\n- y\n",
            "- x\n\nparagraph\n",
            "text\n  indented text\n",
        ] {
            assert!(sections(source).1.is_empty(), "{source:?}");
        }
    }

    #[test]
    fn the_key_follows_the_text_not_the_position_and_counts_repeats() {
        let source = "- same\n  - c\n- same\n  - d\n";
        let found = sections(source);
        assert_eq!(found.1[0].key, "li:same:0");
        assert_eq!(found.1[1].key, "li:same:1");
        assert_eq!(
            found.hidden(&keys(&["li:same:1"])),
            [lines(source, 3, 4)],
            "a dobra é do segundo item igual"
        );
        let moved = format!("intro\n\n- new\n\n{source}");
        assert_eq!(
            sections(&moved).hidden(&keys(&["li:same:1"])),
            [lines(&moved, 7, 8)],
            "editar acima não faz a dobra pular de item"
        );
    }

    #[test]
    fn ranges_count_characters_not_bytes() {
        let source = "- π item\n  - filho π\n- depois\n";
        assert_eq!(
            sections(source).hidden(&keys(&["li:π item:0"])),
            [lines(source, 1, 2)]
        );
    }

    #[test]
    fn the_caret_entering_the_hidden_part_unfolds_only_the_items_around_it() {
        let found = sections(NESTED);
        let mut collapsed = keys(&["li:a:0", "li:a1:0", "li:one:0"]);
        // On the first line of an item the fold stays.
        found.expand_at(found.1[0].marker_chars, &mut collapsed);
        assert_eq!(collapsed.len(), 3);
        // Inside a11 (under a1, under a) both containing folds open; `one` stays.
        found.expand_at(lines(NESTED, 2, 3).start + 5, &mut collapsed);
        assert_eq!(collapsed, keys(&["li:one:0"]));
        found.reveal(lines(NESTED, 9, 10).start + 3, &mut collapsed);
        assert!(collapsed.is_empty());
    }

    #[test]
    fn a_list_ending_the_file_unfolds_when_the_caret_reaches_the_end() {
        let source = "- a\n  - b";
        let found = sections(source);
        let mut collapsed = keys(&["li:a:0"]);
        assert_eq!(found.hidden(&collapsed), [Range { start: 4, end: 9 }]);
        found.expand_at(9, &mut collapsed);
        assert!(collapsed.is_empty());
    }

    #[test]
    fn heading_and_item_folds_merge_into_ordered_ranges() {
        let source = "# T\n- a\n  - b\n# U\ntexto\n";
        let found = sections(source);
        assert_eq!(
            found.hidden(&keys(&["1:T:0", "li:a:0"])),
            [lines(source, 1, 3)]
        );
        assert_eq!(
            found.hidden(&keys(&["1:U:0", "li:a:0"])),
            [lines(source, 2, 3), lines(source, 4, 5)]
        );
    }
}

#[cfg(test)]
mod revisao_b {
    use super::*;

    #[test]
    fn b2_o_cursor_da_dobra_de_lista_fica_antes_do_r() {
        for (source, at) in [("- a\r\n  - b\r\n", 3), ("- a\n  - b\n", 3)] {
            let folds = Sections::new(source, &Markdown::parse(source)).1;
            assert_eq!(folds[0].line_end_chars, at, "{source:?}");
        }
    }
}
