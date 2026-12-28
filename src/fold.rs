//! Case folding for searches. Every function answers exactly what `to_lowercase` would, without
//! building a lower-case copy of each path, alias and file name of the vault for every search.

use std::path::Path;

/// `text.to_lowercase()`, copying each run of ASCII at once: the standard library goes letter by
/// letter from the first non-ASCII one to the end of the note.
pub(crate) fn lowercase(text: &str) -> String {
    lowercase_with_room(text, 0)
}

/// `lowercase`, with `room` spare bytes to append to the result.
pub(crate) fn lowercase_with_room(text: &str, room: usize) -> String {
    // The one rule that reads the neighbours (a `Σ` that ends a word is `ς`) stays with `str`.
    if text.contains('Σ') {
        let mut folded = text.to_lowercase();
        folded.reserve_exact(room);
        return folded;
    }
    let mut folded = String::with_capacity(text.len() + room);
    let mut rest = text;
    while !rest.is_empty() {
        let run = rest
            .bytes()
            .position(|byte| !byte.is_ascii())
            .unwrap_or(rest.len());
        let start = folded.len();
        folded.push_str(&rest[..run]);
        folded[start..].make_ascii_lowercase();
        let mut letters = rest[run..].chars();
        if let Some(letter) = letters.next() {
            folded.extend(letter.to_lowercase());
        }
        rest = letters.as_str();
    }
    folded
}

/// `text.to_lowercase().contains(needle)`, for a `needle` already in lower case.
pub(crate) fn contains(text: &str, needle: &str) -> bool {
    if text.is_ascii() {
        ascii_contains(text.as_bytes(), needle.as_bytes(), u8::to_ascii_lowercase)
    } else {
        text.to_lowercase().contains(needle)
    }
}

/// Appends `crate::paths::slashed(path).to_lowercase()` to `folded`, without building it apart
/// for the usual ASCII path.
pub(crate) fn push_path(folded: &mut String, path: &Path) {
    match path.to_str() {
        Some(text) if text.is_ascii() => folded.extend(text.chars().map(|letter| {
            if cfg!(windows) && letter == '\\' {
                '/'
            } else {
                letter.to_ascii_lowercase()
            }
        })),
        _ => folded.push_str(&crate::paths::slashed(path).to_lowercase()),
    }
}

fn ascii_contains(text: &[u8], needle: &[u8], fold: impl Fn(&u8) -> u8) -> bool {
    let Some((first, rest)) = needle.split_first() else {
        return true;
    };
    let Some(last_start) = text.len().checked_sub(needle.len()) else {
        return false;
    };
    (0..=last_start).any(|start| {
        fold(&text[start]) == *first
            && text[start + 1..start + needle.len()]
                .iter()
                .zip(rest)
                .all(|(byte, wanted)| fold(byte) == *wanted)
    })
}

/// Whether the file name of `path` ends in `suffix`, ignoring ASCII case.
pub(crate) fn name_ends_with(path: &Path, suffix: &str) -> bool {
    path.file_name()
        .is_some_and(|name| ends_with(name.as_encoded_bytes(), suffix))
}

/// Whether `text` ends in `suffix`, ignoring ASCII case.
pub(crate) fn ends_with(text: &[u8], suffix: &str) -> bool {
    text.len()
        .checked_sub(suffix.len())
        .is_some_and(|start| text[start..].eq_ignore_ascii_case(suffix.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::{contains, lowercase, name_ends_with, push_path};
    use std::path::Path;

    /// Letters whose folding differs: accents, CJK, the Turkish dotted I and the Kelvin sign
    /// (both lower-case into ASCII), Greek with its final sigma, and path separators.
    const LETTERS: [&str; 24] = [
        "a", "A", "k", "K", "i", "I", " ", "0", ".", "/", "\\", "é", "É", "ç", "Ã", "İ", "ı",
        "\u{212A}", "Σ", "σ", "ς", "你", "好", "\n",
    ];

    fn random_text(rng: &mut fastrand::Rng, letters: &[&str], most: usize) -> String {
        (0..rng.usize(..=most))
            .map(|_| letters[rng.usize(..letters.len())])
            .collect()
    }

    #[test]
    fn folding_matches_the_standard_library() {
        let mut rng = fastrand::Rng::with_seed(27);
        for text in [
            "",
            "Plain ASCII Text",
            "ÁGUA e AÇÃO",
            "ΟΔΟΣ ΣΟΦΙΑΣ Σ",
            "İSTANBUL \u{212A}ELVIN",
            "你好，世界 AND More",
        ] {
            assert_eq!(lowercase(text), text.to_lowercase(), "{text:?}");
        }
        // Without `Σ` in half of the rounds, so that the copy by runs is what runs.
        let without_sigma: Vec<&str> = LETTERS.into_iter().filter(|c| *c != "Σ").collect();
        for round in 0..20_000 {
            let letters: &[&str] = if round % 2 == 0 {
                &LETTERS
            } else {
                &without_sigma
            };
            let text = random_text(&mut rng, letters, 14);
            let needle = random_text(&mut rng, letters, 3).to_lowercase();
            assert_eq!(lowercase(&text), text.to_lowercase(), "{text:?}");
            assert_eq!(
                contains(&text, &needle),
                text.to_lowercase().contains(&needle),
                "{text:?} {needle:?}"
            );
            let path = Path::new(&text);
            let mut folded = String::from("Antes ");
            push_path(&mut folded, path);
            assert_eq!(
                folded,
                format!("Antes {}", crate::paths::slashed(path).to_lowercase()),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_drawing_block_stays_out_of_the_search_also_after_a_rename() {
        let sample = include_str!("../tests/fixtures/excalidraw/minimo-json.excalidraw.md");
        // Without the frontmatter, only the name says that this is a drawing.
        let body = &sample[sample.find("# Excalidraw Data").unwrap()..];
        let inside_the_block = crate::query::Query::parse("strokecolor").unwrap();
        let outside_the_block = crate::query::Query::parse("compras").unwrap();
        let mut note = crate::vault::Note::new("Plano.md".into(), body.to_owned());
        assert!(inside_the_block.matches(&note) && outside_the_block.matches(&note));
        let by_name = crate::query::Query::parse("path:plano.excalidraw").unwrap();
        assert!(!by_name.matches(&note));
        note.set_path("Plano.excalidraw.md".into());
        assert!(by_name.matches(&note));
        for _ in 0..2 {
            assert!(!inside_the_block.matches(&note) && outside_the_block.matches(&note));
        }
        note.set_path("Plano.md".into());
        assert!(inside_the_block.matches(&note));
        // With the frontmatter, under any name.
        let note = crate::vault::Note::new("Nota.md".into(), sample.to_owned());
        assert!(!inside_the_block.matches(&note) && outside_the_block.matches(&note));
    }

    #[test]
    fn a_name_suffix_is_found_as_in_the_lowercased_name() {
        for name in [
            "a.excalidraw",
            "A.EXCALIDRAW.MD",
            "Desenho ção.Excalidraw.md",
            "excalidraw",
            ".md",
            "pasta.excalidraw/nota.md",
            "",
        ] {
            let path = Path::new(name);
            for suffix in [".excalidraw", ".excalidraw.md"] {
                let lowered = path.file_name().is_some_and(|file| {
                    file.to_string_lossy()
                        .to_ascii_lowercase()
                        .ends_with(suffix)
                });
                assert_eq!(name_ends_with(path, suffix), lowered, "{name} {suffix}");
            }
        }
    }

    #[test]
    fn a_query_finds_the_same_notes_as_folding_every_field() {
        let mut rng = fastrand::Rng::with_seed(12);
        for _ in 0..3_000 {
            let mut note = crate::vault::Note::new(
                Path::new(&format!("{}.md", random_text(&mut rng, &LETTERS, 8))).into(),
                random_text(&mut rng, &LETTERS, 20),
            );
            note.aliases = vec![random_text(&mut rng, &LETTERS, 6)];
            // Letters only: blanks, quotes and operators would change what is searched.
            let needle = random_text(&mut rng, &["a", "K", "é", "İ", "Σ", "σ", "你", "i"], 3);
            if needle.is_empty() {
                continue;
            }
            let folded = needle.to_lowercase();
            let in_text = note.text.to_lowercase().contains(&folded);
            let in_path = crate::paths::slashed(&note.path)
                .to_lowercase()
                .contains(&folded);
            let in_alias = note.aliases[0].to_lowercase().contains(&folded);
            let in_title = note.title().to_lowercase().contains(&folded);
            for (query, expected) in [
                (needle.clone(), in_text || in_path || in_alias),
                (format!("content:{needle}"), in_text),
                (format!("path:{needle}"), in_path),
                (format!("file:{needle}"), in_title),
            ] {
                let found = crate::query::Query::parse(&query).unwrap().matches(&note);
                assert_eq!(
                    found, expected,
                    "{query:?} in {:?} {:?}",
                    note.path, note.text
                );
            }
        }
    }
}
