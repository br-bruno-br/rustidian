use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: usize,
    pub title: String,
    pub character: usize,
}

pub fn outline(text: &str) -> Vec<Heading> {
    let base = crate::metadata::frontmatter(text)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    let source = text;
    let text = &source[base..];
    // Os títulos vêm em ordem: conta-se só o trecho desde o anterior, não o começo de novo.
    let mut counted = 0;
    let mut characters = source[..base].chars().count();
    let mut headings = Vec::new();
    let mut current: Option<Heading> = None;
    for (event, range) in Parser::new(text).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                characters += text[counted..range.start].chars().count();
                counted = range.start;
                current = Some(Heading {
                    level: level as usize,
                    title: String::new(),
                    character: characters,
                })
            }
            Event::Text(value) | Event::Code(value) => {
                if let Some(current) = &mut current {
                    current.title.push_str(&value);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(current) = &mut current {
                    current.title.push(' ');
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(current) = current.take() {
                    headings.push(current);
                }
            }
            _ => {}
        }
    }
    headings
}

#[derive(Clone, Debug)]
pub struct Block {
    pub range: Range<usize>,
    pub text: String,
    pub label: String,
    pub id: Option<String>,
    insert: usize,
    inline: bool,
}

impl Block {
    pub fn id_edit(&self, id: &str) -> (usize, String) {
        (
            self.insert,
            if self.inline {
                format!(" ^{id}")
            } else {
                format!("\n\n^{id}")
            },
        )
    }
}

fn marker(text: &str) -> Option<&str> {
    let raw = text.trim_end();
    let word = raw.split_whitespace().last()?;
    let id = word.strip_prefix('^')?;
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    Some(id)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Paragraph,
    Heading,
    Item,
    List,
    Quote,
    Code,
    Table,
    Html,
}

/// How deep inside lists a block may sit and still be referenceable.
const MAX_BLOCK_DEPTH: usize = 24;

/// Referenceable blocks, with standalone IDs attached to the preceding structured block.
pub fn blocks(text: &str) -> Vec<Block> {
    let base = crate::metadata::frontmatter(text)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    let mut stack: Vec<(BlockKind, Range<usize>)> = Vec::new();
    // Quotes open on the stack, so that asking whether an item sits in one is not a walk of it.
    let mut quotes = 0_usize;
    let mut blocks: Vec<Block> = Vec::new();
    for (event, range) in Parser::new_ext(&text[base..], options).into_offset_iter() {
        let kind = match &event {
            Event::Start(Tag::Paragraph) => Some(BlockKind::Paragraph),
            Event::Start(Tag::Heading { .. }) => Some(BlockKind::Heading),
            Event::Start(Tag::Item) => Some(BlockKind::Item),
            Event::Start(Tag::List(_)) => Some(BlockKind::List),
            Event::Start(Tag::BlockQuote(_)) => Some(BlockKind::Quote),
            Event::Start(Tag::CodeBlock(_)) => Some(BlockKind::Code),
            Event::Start(Tag::Table(_)) => Some(BlockKind::Table),
            Event::Start(Tag::HtmlBlock) => Some(BlockKind::Html),
            _ => None,
        };
        if let Some(kind) = kind {
            quotes += usize::from(kind == BlockKind::Quote);
            stack.push((kind, base + range.start..base + range.end));
            continue;
        }
        if !matches!(
            event,
            Event::End(
                TagEnd::Paragraph
                    | TagEnd::Heading(_)
                    | TagEnd::Item
                    | TagEnd::List(_)
                    | TagEnd::BlockQuote(_)
                    | TagEnd::CodeBlock
                    | TagEnd::Table
                    | TagEnd::HtmlBlock
            )
        ) {
            continue;
        }
        let Some((kind, range)) = stack.pop() else {
            continue;
        };
        quotes = quotes.saturating_sub(usize::from(kind == BlockKind::Quote));
        if !stack.is_empty() && (kind != BlockKind::Item || quotes > 0) {
            continue;
        }
        // Every nested item is a block that holds all that follows it, so a list nested a
        // thousand deep (`1. 1. 1. ...`) made this quadratic: 4.8 KB took 3.6 s. Nobody
        // references an item that deep (the stack counts lists and items: 12 levels).
        if stack.len() >= MAX_BLOCK_DEPTH {
            continue;
        }
        let raw = &text[range.clone()];
        if kind == BlockKind::Paragraph
            && let Some(id) = marker(raw)
            && raw.trim() == format!("^{id}")
        {
            if let Some(previous) = blocks
                .iter_mut()
                .filter(|block| {
                    block.range.end <= range.start
                        && text[block.range.end..range.start].trim().is_empty()
                })
                .max_by_key(|block| (block.range.end, std::cmp::Reverse(block.range.start)))
            {
                previous.id = Some(id.to_owned());
            }
            continue;
        }
        if blocks.iter().any(|block| block.range == range) {
            continue;
        }
        let inline = matches!(
            kind,
            BlockKind::Paragraph | BlockKind::Heading | BlockKind::Item
        );
        let line = if kind == BlockKind::Item {
            raw.lines().next().unwrap_or_default()
        } else {
            raw
        };
        let id = if inline {
            marker(line).map(str::to_owned)
        } else {
            None
        };
        let insert = range.start + line.trim_end().len();
        let label = Parser::new_ext(raw, options)
            .filter_map(|event| match event {
                Event::Text(value) | Event::Code(value) => Some(value.into_string()),
                Event::SoftBreak
                | Event::HardBreak
                | Event::End(TagEnd::Paragraph | TagEnd::Item | TagEnd::TableRow) => {
                    Some(" ".into())
                }
                _ => None,
            })
            .collect::<String>();
        let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
        blocks.push(Block {
            range,
            text: raw.into(),
            label,
            id,
            insert,
            inline,
        });
    }
    blocks.sort_by_key(|block| (block.range.start, block.range.end));
    blocks
}

pub fn block_anchors(text: &str) -> Vec<(String, usize)> {
    blocks(text)
        .into_iter()
        .filter_map(|block| {
            block
                .id
                .map(|id| (id, text[..block.range.start].chars().count()))
        })
        .collect()
}

pub fn find_anchor(text: &str, fragment: &str) -> Option<usize> {
    if let Some(block) = fragment.strip_prefix('^') {
        block_anchors(text)
            .into_iter()
            .find(|(id, _)| id == block)
            .map(|(_, character)| character)
    } else {
        let headings = outline(text);
        find_heading(text, &headings, fragment).map(|index| headings[index].character)
    }
}

/// O título de `headings` (o `outline` de `text`) que `fragment` nomeia: pelo nome, pela âncora do
/// Markdown e, por último, como um link `[[#…]]` o escreve.
pub fn find_heading(text: &str, headings: &[Heading], fragment: &str) -> Option<usize> {
    let target = fragment.trim().to_lowercase();
    if let Some(index) = headings.iter().position(|heading| {
        heading.title.to_lowercase() == target || heading_slug(&heading.title) == target
    }) {
        return Some(index);
    }
    let wanted = link_heading(fragment).to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    headings.iter().position(|heading| {
        link_heading(&heading.title).to_lowercase() == wanted
            || link_heading(heading_source(text, heading)).to_lowercase() == wanted
    })
}

/// Um título como vai dentro de `[[#…]]`: `: # | ^ \ [ ] %%` quebram o link (ou o que o Obsidian
/// acha com ele) e viram espaço.
pub fn link_heading(title: &str) -> String {
    title
        .replace("%%", " ")
        .replace([':', '#', '|', '^', '\\', '[', ']'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// O texto do link para `heading`. Com link ou HTML no título vale o que está escrito na linha
/// (é o que o Obsidian compara); senão, o título sem as marcas.
pub fn heading_link(text: &str, heading: &Heading) -> String {
    let source = heading_source(text, heading);
    if source.contains("](") || source.contains('<') {
        link_heading(source)
    } else {
        link_heading(&heading.title)
    }
}

/// A linha do título como está escrita, sem os `#` e sem o identificador de bloco.
fn heading_source<'a>(text: &'a str, heading: &Heading) -> &'a str {
    let start = crate::editor::char_byte(text, heading.character).unwrap_or(text.len());
    let line = text[start..].lines().next().unwrap_or("").trim();
    let mut line = line.trim_start_matches('#').trim();
    let closing = line.trim_end_matches('#');
    if closing.ends_with(' ') {
        line = closing.trim_end();
    }
    match line.rsplit_once(" ^") {
        Some((title, id)) if id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => {
            title.trim_end()
        }
        _ => line,
    }
}

/// The anchor a Markdown link uses for a heading: `Runtime Architecture` is
/// `runtime-architecture` (lowercase, punctuation dropped, spaces to hyphens).
fn heading_slug(title: &str) -> String {
    title
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A conta incremental dá a mesma posição que contar do começo em cada título.
    #[test]
    fn outline_positions_match_counting_from_the_start() {
        for text in [
            "",
            "# A",
            "---\ntítulo: é\n---\n\n# Ação\n\ntexto ç\n\n## Órgão `código`\n\n> # citado\n\n- # em lista\n\nSetext é\n===\n",
            "\u{feff}---\na: 1\n---\n# B\r\n\r\n# C\r\n",
            "```\n# não\n```\n# sim 😀\n### mais\n",
        ] {
            for heading in outline(text) {
                let byte = text
                    .char_indices()
                    .nth(heading.character)
                    .map(|(byte, _)| byte)
                    .expect("posição dentro do texto");
                let marks = &text[byte..];
                assert!(
                    marks.starts_with('#') || marks.starts_with("Setext"),
                    "{heading:?} em {text:?}: {marks:?}"
                );
            }
        }
    }
}
