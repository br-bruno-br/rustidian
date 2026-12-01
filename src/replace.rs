//! Substituir no cofre inteiro (item 18): o plano por nota (o que muda, linha a linha), o texto
//! novo e a gravação protegida. Tudo aqui é puro, menos `write_if_unchanged`, que passa pelo
//! mesmo caminho de gravação do editor.

use crate::i18n::substituir as txt;
use crate::vault::{Vault, is_ignored_path, is_markdown};
use regex::{Regex, RegexBuilder};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Quantos caracteres de texto que fica a prévia mostra de cada lado de uma troca.
const CONTEXTO: usize = 40;

/// As opções da substituição. A busca do painel ignora maiúsculas; o padrão aqui é o mesmo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub case_sensitive: bool,
    pub whole_word: bool,
}

/// O que se procura: um texto literal ou uma expressão regular, com as opções já embutidas.
pub struct Matcher {
    regex: Regex,
    regex_mode: bool,
    whole_word: bool,
}

/// Uma troca: onde estava (bytes do texto antigo), o que estava e o que entrou.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub range: Range<usize>,
    pub old: String,
    pub new: String,
}

/// Um pedaço de uma linha da prévia: texto que fica ou texto trocado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Plain(String),
    Change { old: String, new: String },
}

/// Uma linha com troca, como a prévia a mostra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinePreview {
    pub number: usize,
    pub pieces: Vec<Piece>,
}

/// O que acontece numa nota.
#[derive(Clone, Debug)]
pub struct NotePlan {
    pub path: PathBuf,
    pub before: String,
    pub after: String,
    pub occurrences: usize,
    pub lines: Vec<LinePreview>,
    /// A caixa da prévia: entra na gravação.
    pub included: bool,
    /// Por que esta nota não pode ser alterada agora (a caixa fica desligada).
    pub blocked: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub notes: Vec<NotePlan>,
}

fn word_char(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// O motivo de uma expressão regular ser recusada, sem as linhas de desenho do `regex`.
fn regex_error(error: &regex::Error) -> String {
    let text = error.to_string();
    let detail = text
        .lines()
        .rev()
        .find_map(|line| line.trim().strip_prefix("error: "))
        .unwrap_or(&text);
    format!("Expressão regular inválida: {detail}")
}

impl Matcher {
    fn build(pattern: &str, regex_mode: bool, options: Options) -> Result<Self, String> {
        if pattern.is_empty() {
            return Err("Digite o que procurar antes de substituir.".into());
        }
        let regex = RegexBuilder::new(pattern)
            .case_insensitive(!options.case_sensitive)
            .size_limit(8 << 20)
            .build()
            .map_err(|error| regex_error(&error))?;
        Ok(Self {
            regex,
            regex_mode,
            whole_word: options.whole_word,
        })
    }

    /// Um texto qualquer, tal e qual (sem caracteres especiais).
    pub fn literal(term: &str, options: Options) -> Result<Self, String> {
        Self::build(&regex::escape(term), false, options)
    }

    /// Uma expressão regular; no texto novo, `$1`, `$2`... usam os grupos dela.
    pub fn regex(pattern: &str, options: Options) -> Result<Self, String> {
        Self::build(pattern, true, options)
    }

    /// O termo da busca do painel. Só vale uma busca de um termo: uma palavra, uma frase entre
    /// aspas ou uma `/expressão/` (como a busca as lê); o resto (vários termos, OR, `tag:`...)
    /// não diz o que trocar.
    pub fn from_query(query: &str, options: Options) -> Result<Self, String> {
        let query = query.trim();
        if query.is_empty() {
            return Err("Digite o que procurar antes de substituir.".into());
        }
        let one_term = || Err(txt::UM_TERMO.to_owned());
        if let Some(rest) = query.strip_prefix("content:") {
            return Self::from_query(rest, options);
        }
        if query.len() >= 2 && query.starts_with('/') && query.ends_with('/') {
            // Como a busca: `\/` é uma barra; uma barra solta fecharia a expressão.
            let mut pattern = String::new();
            let mut characters = query[1..query.len() - 1].chars();
            while let Some(character) = characters.next() {
                match character {
                    '\\' => match characters.next() {
                        Some('/') => pattern.push('/'),
                        Some(next) => {
                            pattern.push('\\');
                            pattern.push(next);
                        }
                        None => pattern.push('\\'),
                    },
                    '/' => return one_term(),
                    other => pattern.push(other),
                }
            }
            return Self::regex(&pattern, options);
        }
        if query.len() >= 2 && query.starts_with('"') && query.ends_with('"') {
            let mut phrase = String::new();
            let mut characters = query[1..query.len() - 1].chars();
            while let Some(character) = characters.next() {
                match character {
                    '\\' => phrase.extend(characters.next()),
                    '"' => return one_term(),
                    other => phrase.push(other),
                }
            }
            return Self::literal(&phrase, options);
        }
        let operator = query
            .split_once(':')
            .is_some_and(|(field, _)| matches!(field, "file" | "path" | "tag" | "line"));
        if operator
            || query == "OR"
            || query.starts_with(['-', '[', '/', '"'])
            || query.contains(|character: char| {
                character.is_whitespace() || matches!(character, '(' | ')' | '"')
            })
        {
            return one_term();
        }
        Self::literal(query, options)
    }

    /// Onde o texto casa, de verdade: sem casamento vazio e, com "palavra inteira", só quando
    /// as pontas do que casou não encostam em letra, número ou `_` do texto em volta.
    fn accepts(&self, text: &str, range: Range<usize>) -> bool {
        if range.is_empty() {
            return false;
        }
        if !self.whole_word {
            return true;
        }
        let found = &text[range.clone()];
        let first = found.chars().next().is_some_and(word_char);
        let last = found.chars().next_back().is_some_and(word_char);
        let before = text[..range.start]
            .chars()
            .next_back()
            .is_some_and(word_char);
        let after = text[range.end..].chars().next().is_some_and(word_char);
        !((first && before) || (last && after))
    }
}

impl Plan {
    /// Todas as ocorrências do plano, marcadas ou não.
    pub fn occurrences(&self) -> usize {
        self.notes.iter().map(|note| note.occurrences).sum()
    }

    fn chosen(note: &NotePlan) -> bool {
        note.included && note.blocked.is_none()
    }

    /// Quantas notas estão marcadas (e podem ser gravadas).
    pub fn selected(&self) -> usize {
        self.notes.iter().filter(|note| Self::chosen(note)).count()
    }

    /// As ocorrências das notas marcadas.
    pub fn selected_occurrences(&self) -> usize {
        self.notes
            .iter()
            .filter(|note| Self::chosen(note))
            .map(|note| note.occurrences)
            .sum()
    }
}

/// O texto novo com o fim de linha da nota: uma nota CRLF continua CRLF.
fn with_note_eol(replacement: &str, crlf: bool) -> String {
    let unified = replacement.replace("\r\n", "\n");
    if crlf {
        unified.replace('\n', "\r\n")
    } else {
        unified
    }
}

/// O texto depois da troca e cada troca feita; `None` se nada casa. O texto novo entra uma vez
/// por ocorrência do texto antigo: nunca é procurado de novo, então trocar "a" por "aa" não se
/// repete.
pub fn replace_in(
    matcher: &Matcher,
    replacement: &str,
    text: &str,
) -> Option<(String, Vec<Change>)> {
    let replacement = with_note_eol(replacement, text.contains("\r\n"));
    let mut changes = Vec::new();
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for captures in matcher.regex.captures_iter(text) {
        let found = captures.get(0)?;
        if !matcher.accepts(text, found.range()) {
            continue;
        }
        let mut new = String::new();
        if matcher.regex_mode {
            captures.expand(&replacement, &mut new);
        } else {
            new.clone_from(&replacement);
        }
        out.push_str(&text[done..found.start()]);
        out.push_str(&new);
        done = found.end();
        changes.push(Change {
            range: found.range(),
            old: found.as_str().to_owned(),
            new,
        });
    }
    if changes.is_empty() {
        return None;
    }
    out.push_str(&text[done..]);
    Some((out, changes))
}

/// A linha na prévia: texto que fica e texto trocado, com uma quebra de linha dentro do que
/// casou mostrada como `↵`.
fn flat(text: &str) -> String {
    text.replace("\r\n", "↵").replace(['\r', '\n'], "↵")
}

fn tail(text: &str, keep: usize) -> String {
    let count = text.chars().count();
    if count <= keep {
        return text.to_owned();
    }
    let cut = text
        .char_indices()
        .nth(count - keep)
        .map_or(0, |(at, _)| at);
    format!("…{}", &text[cut..])
}

fn head(text: &str, keep: usize) -> String {
    let count = text.chars().count();
    if count <= keep {
        return text.to_owned();
    }
    let cut = text
        .char_indices()
        .nth(keep)
        .map_or(text.len(), |(at, _)| at);
    format!("{}…", &text[..cut])
}

/// As linhas com troca, com o texto de cada uma cortado em volta das trocas.
fn line_previews(text: &str, changes: &[Change]) -> Vec<LinePreview> {
    let start_of = |at: usize| text[..at].rfind('\n').map_or(0, |index| index + 1);
    let end_of = |at: usize| {
        let end = text[at..].find('\n').map_or(text.len(), |index| at + index);
        if text[..end].ends_with('\r') {
            end - 1
        } else {
            end
        }
    };
    let mut lines = Vec::new();
    let mut counted = (0, 1);
    let mut index = 0;
    while index < changes.len() {
        let line_start = start_of(changes[index].range.start);
        let mut line_end = end_of(changes[index].range.end).max(changes[index].range.end);
        let mut group = vec![&changes[index]];
        index += 1;
        // Uma troca que começa antes de a linha acabar é da mesma linha (e uma que atravessa
        // quebras de linha estende a linha até onde termina).
        while index < changes.len() && changes[index].range.start <= line_end {
            line_end = end_of(changes[index].range.end).max(changes[index].range.end);
            group.push(&changes[index]);
            index += 1;
        }
        counted.1 += text[counted.0..line_start].matches('\n').count();
        counted.0 = line_start;
        let mut pieces = Vec::new();
        let mut cursor = line_start;
        for change in group {
            if change.range.start > cursor {
                pieces.push(Piece::Plain(text[cursor..change.range.start].to_owned()));
            }
            pieces.push(Piece::Change {
                old: flat(&change.old),
                new: flat(&change.new),
            });
            cursor = change.range.end;
        }
        if line_end > cursor {
            pieces.push(Piece::Plain(text[cursor..line_end].to_owned()));
        }
        let last = pieces.len() - 1;
        for (position, piece) in pieces.iter_mut().enumerate() {
            if let Piece::Plain(plain) = piece {
                *plain = if position == 0 {
                    tail(plain, CONTEXTO)
                } else if position == last {
                    head(plain, CONTEXTO)
                } else if plain.chars().count() > 2 * CONTEXTO {
                    format!(
                        "{} … {}",
                        head(plain, CONTEXTO).trim_end_matches('…'),
                        tail(plain, CONTEXTO).trim_start_matches('…')
                    )
                } else {
                    plain.clone()
                };
            }
        }
        lines.push(LinePreview {
            number: counted.1,
            pieces,
        });
    }
    lines
}

/// O plano para as notas dadas (caminho e texto de agora): só entram as que têm ocorrência, e
/// só notas Markdown fora das pastas que o índice ignora (`.obsidian/`...).
pub fn plan<'a>(
    matcher: &Matcher,
    replacement: &str,
    notes: impl IntoIterator<Item = (&'a Path, &'a str)>,
) -> Plan {
    let notes = notes
        .into_iter()
        .filter(|(path, _)| is_markdown(path) && !is_ignored_path(path))
        .filter_map(|(path, text)| {
            let (after, changes) = replace_in(matcher, replacement, text)?;
            Some(NotePlan {
                path: path.to_owned(),
                before: text.to_owned(),
                after,
                occurrences: changes.len(),
                lines: line_previews(text, &changes),
                included: true,
                blocked: None,
            })
        })
        .collect();
    Plan { notes }
}

/// Grava `new_text` na nota se ela ainda tem `expected` no disco (o mesmo compare-and-swap do
/// salvar do editor); senão não toca em nada e diz por quê. Só notas Markdown de dentro do
/// cofre, fora das pastas ignoradas.
pub fn write_if_unchanged(
    vault: &mut Vault,
    path: &Path,
    expected: &str,
    new_text: &str,
) -> Result<(), String> {
    if path.is_absolute() || !is_markdown(path) || is_ignored_path(path) {
        return Err("só notas Markdown do cofre podem ser substituídas".into());
    }
    let mut document = vault.read(path)?;
    if document.text != expected {
        return Err(txt::MUDOU_NO_DISCO.into());
    }
    new_text.clone_into(&mut document.text);
    vault.save(&mut document)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn literal(term: &str, options: Options) -> Matcher {
        Matcher::literal(term, options).expect("termo")
    }

    fn pieces(plan: &Plan, note: usize, line: usize) -> Vec<Piece> {
        plan.notes[note].lines[line].pieces.clone()
    }

    fn plain(text: &str) -> Piece {
        Piece::Plain(text.into())
    }

    fn change(old: &str, new: &str) -> Piece {
        Piece::Change {
            old: old.into(),
            new: new.into(),
        }
    }

    #[test]
    fn maiusculas_so_contam_quando_pedido() {
        let text = "Cliente cliente CLIENTE";
        let solto = literal("cliente", Options::default());
        let (after, changes) = replace_in(&solto, "freguês", text).expect("acha");
        assert_eq!(after, "freguês freguês freguês");
        assert_eq!(changes.len(), 3);
        let exato = literal(
            "cliente",
            Options {
                case_sensitive: true,
                whole_word: false,
            },
        );
        let (after, changes) = replace_in(&exato, "freguês", text).expect("acha");
        assert_eq!(after, "Cliente freguês CLIENTE");
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].range, 8..15);
        assert_eq!(changes[0].old, "cliente");
    }

    #[test]
    fn palavra_inteira_nao_pega_pedaco_de_outra_palavra() {
        let text = "cliente clientes subcliente cliente-novo (cliente) cliente_x";
        let inteira = literal(
            "cliente",
            Options {
                case_sensitive: false,
                whole_word: true,
            },
        );
        let (after, changes) = replace_in(&inteira, "freguês", text).expect("acha");
        assert_eq!(
            after,
            "freguês clientes subcliente freguês-novo (freguês) cliente_x"
        );
        assert_eq!(changes.len(), 3);
        // Termo que termina em símbolo: o limite da palavra é o do que vem em volta.
        let simbolo = literal(
            "C++",
            Options {
                case_sensitive: true,
                whole_word: true,
            },
        );
        let (after, _) = replace_in(&simbolo, "Rust", "C++ e C++11 e xC++").expect("acha");
        assert_eq!(after, "Rust e Rust11 e xC++", "xC++ encosta numa letra");
    }

    #[test]
    fn varias_ocorrencias_na_mesma_linha_viram_um_trecho_so() {
        let notes = [
            (
                Path::new("A.md"),
                "O cliente pediu.\nOutro cliente, o Cliente novo.\nSem nada.\n",
            ),
            (Path::new("B.md"), "nada por aqui\n"),
        ];
        let plan = plan(&literal("cliente", Options::default()), "freguês", notes);
        assert_eq!(plan.notes.len(), 1, "só a nota com ocorrência entra");
        let nota = &plan.notes[0];
        assert_eq!(nota.path, Path::new("A.md"));
        assert_eq!(nota.occurrences, 3);
        assert_eq!(
            nota.after,
            "O freguês pediu.\nOutro freguês, o freguês novo.\nSem nada.\n"
        );
        assert!(nota.included && nota.blocked.is_none());
        assert_eq!(nota.lines.len(), 2);
        assert_eq!(nota.lines[0].number, 1);
        assert_eq!(nota.lines[1].number, 2);
        assert_eq!(
            pieces(&plan, 0, 1),
            [
                plain("Outro "),
                change("cliente", "freguês"),
                plain(", o "),
                change("Cliente", "freguês"),
                plain(" novo."),
            ]
        );
        assert_eq!(plan.occurrences(), 3);
        assert_eq!(plan.selected(), 1);
    }

    #[test]
    fn acentos_e_emoji_ficam_inteiros() {
        let text = "Ação do cliente 🙂 e do CLIENTE é ótimo 🎉\nAÇÃO de novo";
        let plan = plan(
            &literal("ação", Options::default()),
            "ação 👍",
            [(Path::new("U.md"), text)],
        );
        let nota = &plan.notes[0];
        assert_eq!(nota.occurrences, 2);
        assert_eq!(
            nota.after,
            "ação 👍 do cliente 🙂 e do CLIENTE é ótimo 🎉\nação 👍 de novo"
        );
        let (after, changes) =
            replace_in(&literal("cliente", Options::default()), "freguês", text).expect("acha");
        assert_eq!(
            after,
            "Ação do freguês 🙂 e do freguês é ótimo 🎉\nAÇÃO de novo"
        );
        // Os intervalos são em bytes do texto antigo e caem em fronteiras de caractere.
        for change in &changes {
            assert_eq!(&text[change.range.clone()], change.old);
        }
    }

    #[test]
    fn sem_ocorrencia_nao_ha_plano_nem_troca() {
        let matcher = literal("zebra", Options::default());
        assert!(replace_in(&matcher, "x", "nada de bicho aqui").is_none());
        let plan = plan(&matcher, "x", [(Path::new("A.md"), "nada de bicho aqui")]);
        assert!(plan.notes.is_empty());
        assert_eq!(plan.occurrences(), 0);
        assert_eq!(plan.selected(), 0);
    }

    #[test]
    fn trocar_por_um_texto_que_contem_o_buscado_nao_entra_em_laco() {
        let matcher = literal("cliente", Options::default());
        let (after, changes) =
            replace_in(&matcher, "cliente novo", "um cliente, outro cliente").expect("acha");
        assert_eq!(after, "um cliente novo, outro cliente novo");
        assert_eq!(changes.len(), 2);
    }

    #[test]
    fn o_fim_de_linha_de_cada_nota_continua_o_dela() {
        let matcher = literal("cliente", Options::default());
        let (after, _) =
            replace_in(&matcher, "um\nfreguês", "a\r\ncliente\r\nb\r\n").expect("acha");
        assert_eq!(after, "a\r\num\r\nfreguês\r\nb\r\n");
        let (after, _) = replace_in(&matcher, "um\r\nfreguês", "a\ncliente\nb\n").expect("acha");
        assert_eq!(after, "a\num\nfreguês\nb\n");
    }

    #[test]
    fn expressao_regular_invalida_e_um_erro_e_nao_trava() {
        for padrao in ["(", "[a-", "*x", "a{2,1}"] {
            assert!(
                Matcher::regex(padrao, Options::default()).is_err(),
                "{padrao} devia ser recusada"
            );
        }
        let erro = Matcher::from_query("/(/", Options::default())
            .err()
            .expect("erro");
        assert!(erro.contains("inválida"), "{erro}");
    }

    #[test]
    fn expressao_regular_troca_com_grupos_e_ignora_casamento_vazio() {
        let matcher = Matcher::regex(r"(\d+),(\d+)", Options::default()).expect("regex");
        let (after, _) = replace_in(&matcher, "$1.$2", "preço 49,90 e 29,90").expect("acha");
        assert_eq!(after, "preço 49.90 e 29.90");
        let vazio = Matcher::regex("x*", Options::default()).expect("regex");
        assert!(
            replace_in(&vazio, "y", "abc").is_none(),
            "casamento vazio não vale"
        );
        let (after, _) = replace_in(&vazio, "y", "abxxc").expect("acha");
        assert_eq!(after, "abyc");
    }

    #[test]
    fn texto_literal_nao_expande_cifrao() {
        let matcher = literal("preço", Options::default());
        let (after, _) = replace_in(&matcher, "$1 e ${x}", "o preço").expect("acha");
        assert_eq!(after, "o $1 e ${x}");
    }

    #[test]
    fn a_busca_do_painel_vira_um_termo_so() {
        let opcoes = Options::default();
        let um = |query: &str| {
            let matcher = Matcher::from_query(query, opcoes).expect(query);
            replace_in(&matcher, "_", "Ana Maria ana-maria cli.nte clinte").map(|(after, _)| after)
        };
        assert_eq!(um("ana").as_deref(), Some("_ Maria _-maria cli.nte clinte"));
        assert_eq!(
            um("\"ana maria\"").as_deref(),
            Some("_ ana-maria cli.nte clinte")
        );
        assert_eq!(um("/cli.?nte/").as_deref(), Some("Ana Maria ana-maria _ _"));
        assert_eq!(
            um("content:maria").as_deref(),
            Some("Ana _ ana-_ cli.nte clinte")
        );
        for recusada in [
            "",
            "   ",
            "ana maria",
            "ana OR maria",
            "-ana",
            "(ana)",
            "tag:ana",
            "path:ana",
            "[prop]",
        ] {
            assert!(
                Matcher::from_query(recusada, opcoes).is_err(),
                "{recusada:?} devia ser recusada"
            );
        }
    }

    #[test]
    fn a_previa_corta_as_linhas_muito_longas_em_volta_da_troca() {
        let longa = format!("{} cliente {}", "a ".repeat(100), "b ".repeat(100));
        let plan = plan(
            &literal("cliente", Options::default()),
            "freguês",
            [(Path::new("L.md"), longa.as_str())],
        );
        let linha = &plan.notes[0].lines[0];
        let total: usize = linha
            .pieces
            .iter()
            .map(|piece| match piece {
                Piece::Plain(text) => text.chars().count(),
                Piece::Change { old, new } => old.chars().count() + new.chars().count(),
            })
            .sum();
        assert!(total < 140, "linha de {total} caracteres na prévia");
        assert!(matches!(&linha.pieces[0], Piece::Plain(text) if text.starts_with('…')));
        assert_eq!(plan.notes[0].after.matches("freguês").count(), 1);
    }

    fn cofre(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
        let folder = tempfile::tempdir().expect("cofre temporário");
        for (name, text) in files {
            std::fs::write(folder.path().join(name), text).expect("nota");
        }
        let vault = Vault::open(folder.path()).expect("abrir o cofre");
        (folder, vault)
    }

    #[test]
    fn a_gravacao_so_vale_se_a_nota_ainda_e_a_da_previa() {
        let (folder, mut vault) = cofre(&[("A.md", "o cliente\n"), ("B.md", "o cliente\n")]);
        // Nota que não mudou: grava e o índice do cofre acompanha.
        write_if_unchanged(&mut vault, Path::new("A.md"), "o cliente\n", "o freguês\n")
            .expect("grava");
        assert_eq!(
            std::fs::read_to_string(folder.path().join("A.md")).unwrap(),
            "o freguês\n"
        );
        assert_eq!(vault.note(Path::new("A.md")).unwrap().text, "o freguês\n");
        // Nota que mudou fora depois da prévia: não é sobrescrita.
        std::fs::write(folder.path().join("B.md"), "mudou fora\n").unwrap();
        let erro = write_if_unchanged(&mut vault, Path::new("B.md"), "o cliente\n", "o freguês\n")
            .expect_err("não grava");
        assert!(erro.contains("mudou"), "{erro}");
        assert_eq!(
            std::fs::read_to_string(folder.path().join("B.md")).unwrap(),
            "mudou fora\n"
        );
        // Só notas Markdown de dentro do cofre: nada de `.obsidian/`, de outros arquivos nem de `..`.
        std::fs::create_dir_all(folder.path().join(".obsidian")).unwrap();
        std::fs::write(folder.path().join(".obsidian/app.md"), "x cliente").unwrap();
        std::fs::write(folder.path().join("C.txt"), "x cliente").unwrap();
        for recusado in [".obsidian/app.md", "C.txt", "../fora.md", "Falta.md"] {
            assert!(
                write_if_unchanged(&mut vault, Path::new(recusado), "x cliente", "x y").is_err(),
                "{recusado} devia ser recusada"
            );
        }
        assert_eq!(
            std::fs::read_to_string(folder.path().join(".obsidian/app.md")).unwrap(),
            "x cliente"
        );
    }
}
