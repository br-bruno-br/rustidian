use crate::vault::Note;
use regex::{Regex, RegexBuilder};
use serde_yaml_ng::Value;

enum Expression {
    And(Vec<Self>),
    Or(Vec<Self>),
    Not(Box<Self>),
    Line(Box<Self>),
    Term(Term),
}
enum Term {
    Text(String),
    Content(String),
    Path(String),
    File(String),
    Tag(String),
    Regex(Regex, String),
    Property(String, Option<String>),
}
#[derive(Clone, Debug, PartialEq)]
enum Token {
    Word(String),
    Open,
    Close,
    Or,
}
pub struct Query {
    source: String,
    expression: Expression,
}

#[derive(Default)]
pub struct Cache {
    key: Option<String>,
    pub paths: Vec<std::path::PathBuf>,
    pub error: Option<String>,
}
impl Cache {
    pub fn invalidate(&mut self) {
        self.key = None;
    }
    pub fn update(&mut self, query: &str, vault: &crate::vault::Vault) {
        if self.key.as_deref() == Some(query) {
            return;
        }
        self.key = Some(query.into());
        match vault.query(query) {
            Ok(notes) => {
                self.paths = notes.iter().map(|note| note.path.clone()).collect();
                // Quem tem os termos no nome vem antes (ordem estável: o resto segue como veio).
                let termos = terms(query);
                if !termos.is_empty() {
                    self.paths.sort_by_key(|path| {
                        let nome = path
                            .file_stem()
                            .map(|stem| stem.to_string_lossy().to_lowercase())
                            .unwrap_or_default();
                        !termos.iter().all(|termo| nome.contains(termo.as_str()))
                    });
                }
                self.error = None;
            }
            Err(error) => {
                self.paths.clear();
                self.error = Some(error);
            }
        }
    }
}

impl Query {
    pub fn parse(source: &str) -> Result<Self, String> {
        let tokens = tokenize(source)?;
        let mut parser = Parse {
            tokens,
            position: 0,
            depth: 0,
        };
        let expression = parser.or(None)?;
        if parser.position != parser.tokens.len() {
            return Err("Sobrou um parêntese de fechamento inesperado.".into());
        }
        Ok(Self {
            source: source.into(),
            expression,
        })
    }
    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn matches(&self, note: &Note) -> bool {
        // O bloco do desenho (`.excalidraw.md`) não entra na busca; o resto da nota entra.
        // A nota comum se decide pelo texto em minúsculas, que a busca vai ler de todo jeito:
        // o original nem é tocado.
        let folded = note.folded_text();
        if !crate::excalidraw::pode_ser_desenho(&note.path, folded) {
            return self.expression.matches(note, &note.text, folded);
        }
        match crate::excalidraw::texto_sem_desenho(&note.path, &note.text) {
            std::borrow::Cow::Borrowed(_) => self.expression.matches(note, &note.text, folded),
            std::borrow::Cow::Owned(texto) => {
                self.expression
                    .matches(note, &texto, &crate::fold::lowercase(&texto))
            }
        }
    }
    pub fn count(&self, notes: &[Note]) -> usize {
        notes.iter().filter(|note| self.matches(note)).count()
    }
}

impl Expression {
    fn matches(&self, note: &Note, text: &str, folded: &str) -> bool {
        match self {
            Self::And(terms) => terms.iter().all(|term| term.matches(note, text, folded)),
            Self::Or(terms) => terms.iter().any(|term| term.matches(note, text, folded)),
            Self::Not(term) => !term.matches(note, text, folded),
            Self::Line(term) => text
                .lines()
                .any(|line| term.matches(note, line, &line.to_lowercase())),
            Self::Term(term) => term.matches(note, text, folded),
        }
    }
}

impl Term {
    fn new(value: &str, default: Option<&str>) -> Result<Self, String> {
        if value.starts_with('[') && value.ends_with(']') {
            let property = &value[1..value.len() - 1];
            let (key, value) = property
                .split_once(':')
                .map_or((property, None), |(key, value)| {
                    (key, Some(value.trim().trim_matches('"').to_owned()))
                });
            return Ok(Self::Property(key.trim().trim_matches('"').into(), value));
        }
        let (field, value) = match value.split_once(':') {
            Some((field @ ("file" | "path" | "content" | "tag" | "line"), value)) => {
                (Some(field), value)
            }
            _ => (default, value),
        };
        if value.starts_with('/') && value.ends_with('/') && value.len() >= 2 {
            return RegexBuilder::new(&value[1..value.len() - 1])
                .case_insensitive(true)
                .build()
                .map(|regex| Self::Regex(regex, field.unwrap_or("content").into()))
                .map_err(|error| format!("Expressão regular inválida: {error}"));
        }
        let value = value.to_lowercase();
        Ok(match field {
            Some("file") => Self::File(value),
            Some("path") => Self::Path(value),
            Some("content" | "line") => Self::Content(value),
            Some("tag") => Self::Tag(value.trim_start_matches('#').to_owned()),
            _ => Self::Text(value),
        })
    }
    fn matches(&self, note: &Note, text: &str, folded: &str) -> bool {
        match self {
            Self::Text(value) => {
                folded.contains(value)
                    || crate::fold::path_contains(&note.path, value)
                    || note
                        .aliases
                        .iter()
                        .any(|alias| crate::fold::contains(alias, value))
            }
            Self::Content(value) => folded.contains(value),
            Self::Path(value) => crate::fold::path_contains(&note.path, value),
            Self::File(value) => crate::fold::contains(&note.title(), value),
            Self::Tag(value) => note.tags.iter().any(|tag| {
                let tag = tag.to_lowercase();
                tag == *value || tag.starts_with(&format!("{value}/"))
            }),
            Self::Regex(regex, field) => match field.as_str() {
                "file" => regex.is_match(&note.title()),
                "path" => regex.is_match(&crate::paths::slashed(&note.path)),
                "tag" => note.tags.iter().any(|tag| regex.is_match(tag)),
                _ => regex.is_match(text),
            },
            Self::Property(key, expected) => crate::metadata::frontmatter(&note.text)
                .ok()
                .flatten()
                .is_some_and(|properties| {
                    properties.values.iter().any(|(name, value)| {
                        name.as_str()
                            .is_some_and(|name| name.eq_ignore_ascii_case(key))
                            && expected
                                .as_ref()
                                .is_none_or(|expected| property_matches(value, expected))
                    })
                }),
        }
    }
}

fn property_matches(value: &Value, expected: &str) -> bool {
    if let Some(number) = value.as_f64() {
        for operator in [">=", "<=", ">", "<", "!=", "="] {
            if let Some(expected) = expected.strip_prefix(operator)
                && let Ok(expected) = expected.trim().parse::<f64>()
            {
                return match operator {
                    ">=" => number >= expected,
                    "<=" => number <= expected,
                    ">" => number > expected,
                    "<" => number < expected,
                    "!=" => number != expected,
                    _ => number == expected,
                };
            }
        }
    }
    match value {
        Value::Sequence(values) => values.iter().any(|value| property_matches(value, expected)),
        Value::String(value) => value.to_lowercase() == expected.to_lowercase(),
        Value::Null => expected.is_empty(),
        _ => serde_yaml_ng::to_string(value)
            .is_ok_and(|value| value.trim().eq_ignore_ascii_case(expected)),
    }
}

/// How many groups may sit inside one another. A search typed (or pasted) with thousands of open
/// parentheses would otherwise recurse until the stack overflowed, and a stack overflow cannot be
/// caught: it ends the app.
const MAX_GROUP_DEPTH: usize = 32;

struct Parse {
    tokens: Vec<Token>,
    position: usize,
    depth: usize,
}
impl Parse {
    fn or(&mut self, default: Option<&str>) -> Result<Expression, String> {
        if self.tokens.is_empty() {
            return Ok(Expression::And(Vec::new()));
        }
        let mut groups = vec![self.and(default)?];
        while self.tokens.get(self.position) == Some(&Token::Or) {
            self.position += 1;
            groups.push(self.and(default)?);
        }
        Ok(if groups.len() == 1 {
            groups.remove(0)
        } else {
            Expression::Or(groups)
        })
    }
    fn and(&mut self, default: Option<&str>) -> Result<Expression, String> {
        let mut terms = Vec::new();
        while let Some(token) = self.tokens.get(self.position).cloned() {
            if matches!(token, Token::Close | Token::Or) {
                break;
            }
            self.position += 1;
            match token {
                Token::Open => terms.push(self.group(default)?),
                Token::Word(word) => {
                    let (negative, word) = word
                        .strip_prefix('-')
                        .map_or((false, word.as_str()), |word| (true, word));
                    let term = if word.is_empty()
                        && negative
                        && self.tokens.get(self.position) == Some(&Token::Open)
                    {
                        self.position += 1;
                        self.group(default)?
                    } else if word.ends_with(':')
                        && self.tokens.get(self.position) == Some(&Token::Open)
                    {
                        self.position += 1;
                        let field = &word[..word.len() - 1];
                        if field == "line" {
                            Expression::Line(Box::new(self.group(Some("content"))?))
                        } else {
                            self.group(Some(field))?
                        }
                    } else {
                        Expression::Term(Term::new(word, default)?)
                    };
                    terms.push(if negative {
                        Expression::Not(Box::new(term))
                    } else {
                        term
                    });
                }
                _ => unreachable!(),
            }
        }
        if terms.is_empty() {
            return Err("Digite um termo de busca de cada lado de OR e dentro dos grupos.".into());
        }
        Ok(Expression::And(terms))
    }
    fn group(&mut self, default: Option<&str>) -> Result<Expression, String> {
        if self.depth >= MAX_GROUP_DEPTH {
            return Err(format!(
                "A busca tem grupos demais dentro de grupos (o máximo é {MAX_GROUP_DEPTH})."
            ));
        }
        self.depth += 1;
        let group = self.or(default);
        self.depth -= 1;
        let group = group?;
        if self.tokens.get(self.position) != Some(&Token::Close) {
            return Err("Feche o grupo da busca com um parêntese.".into());
        }
        self.position += 1;
        Ok(group)
    }
}

fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut characters = source.chars().peekable();
    while let Some(character) = characters.next() {
        if character.is_whitespace() {
            continue;
        }
        if character == '(' {
            tokens.push(Token::Open);
            continue;
        }
        if character == ')' {
            tokens.push(Token::Close);
            continue;
        }
        let mut word = String::new();
        let mut quote = false;
        let mut quoted = false;
        let mut bracket = false;
        let mut regex = false;
        let mut next = Some(character);
        while let Some(character) = next {
            if character == '"' && !regex {
                quote = !quote;
                quoted = true;
            } else if character == '[' && !quote && word.is_empty() {
                bracket = true;
                word.push(character);
            } else if character == ']' && bracket && !quote {
                bracket = false;
                word.push(character);
            } else if character == '/'
                && !quote
                && !bracket
                && (regex || word.is_empty() || word.ends_with(':') || word == "-")
            {
                regex = !regex;
                word.push(character);
            } else if character == '\\' && regex {
                if let Some(next) = characters.next() {
                    if next != '/' {
                        word.push('\\');
                    }
                    word.push(next);
                }
            } else if character == '\\' && quote {
                if let Some(character) = characters.next() {
                    word.push(character);
                }
            } else {
                word.push(character);
            }
            if !quote
                && !bracket
                && !regex
                && characters.peek().is_none_or(|character| {
                    character.is_whitespace() || matches!(character, '(' | ')')
                })
            {
                break;
            }
            next = characters.next();
        }
        if quote {
            return Err("Feche a frase da busca entre aspas.".into());
        }
        if bracket {
            return Err("Feche a busca por propriedade com ].".into());
        }
        if regex {
            return Err("Feche a expressão regular com /.".into());
        }
        if word == "OR" && !quoted {
            tokens.push(Token::Or);
        } else {
            tokens.push(Token::Word(word));
        }
    }
    Ok(tokens)
}

/// As palavras procuradas, em minúsculas: sem operadores (`tag:`, `path:`...) nem termos negados.
fn terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .filter(|termo| !termo.starts_with('-') && !termo.contains(':'))
        .map(|termo| termo.trim_matches('"').to_lowercase())
        .filter(|termo| !termo.is_empty())
        .collect()
}

/// O trecho de uma nota que explica por que ela apareceu na busca: a primeira linha com um termo
/// da consulta, sem as marcas de Markdown do começo nem os `[[ ]]` dos links, cortada em volta do
/// termo, e onde estão todas as ocorrências dos termos (bytes do trecho) para destacá-las.
/// Operadores (`tag:`, `path:`...) e termos negados não contam.
pub fn snippet(text: &str, query: &str) -> Option<(String, Vec<std::ops::Range<usize>>)> {
    const LARGURA: usize = 60;
    let termos = terms(query);
    for linha in text.lines() {
        let sem_marca = linha.trim_start_matches(['#', '>', '-', '*', ' ', '\t']);
        // A caixa da tarefa ("[ ]", "[x]") também é marcação, não texto.
        let sem_marca = ["[ ] ", "[x] ", "[X] "]
            .iter()
            .find_map(|caixa| sem_marca.strip_prefix(caixa))
            .unwrap_or(sem_marca);
        let limpa = sem_marca.replace("[[", "").replace("]]", "");
        let dobrada = limpa.to_lowercase();
        // O minúsculo pode mudar o tamanho em bytes; só se usa a posição quando ele não muda.
        if dobrada.len() != limpa.len() {
            continue;
        }
        let Some(inicio) = termos
            .iter()
            .filter_map(|termo| dobrada.find(termo.as_str()))
            .min()
        else {
            continue;
        };
        let antes: Vec<usize> = limpa[..inicio].char_indices().map(|(at, _)| at).collect();
        let corte = if antes.len() > LARGURA / 3 {
            antes[antes.len() - LARGURA / 3]
        } else {
            0
        };
        let fim = limpa[inicio..]
            .char_indices()
            .nth(LARGURA)
            .map_or(limpa.len(), |(at, _)| inicio + at);
        let mut trecho = String::new();
        if corte > 0 {
            trecho.push('…');
        }
        let base = trecho.len();
        trecho.push_str(&limpa[corte..fim]);
        if fim < limpa.len() {
            trecho.push('…');
        }
        let corpo = &dobrada[corte..fim];
        let mut marcas: Vec<std::ops::Range<usize>> = termos
            .iter()
            .flat_map(|termo| {
                corpo
                    .match_indices(termo.as_str())
                    .map(move |(at, _)| base + at..base + at + termo.len())
            })
            .collect();
        marcas.sort_by_key(|marca| marca.start);
        // Termos que se sobrepõem viram uma marca só.
        let mut juntas: Vec<std::ops::Range<usize>> = Vec::new();
        for marca in marcas {
            match juntas.last_mut() {
                Some(ultima) if marca.start <= ultima.end => ultima.end = ultima.end.max(marca.end),
                _ => juntas.push(marca),
            }
        }
        return Some((trecho, juntas));
    }
    None
}

/// Quantas notas um bloco `query` lista na Leitura; o resto vira "e mais N".
pub const READING_LIMIT: usize = 100;

/// Uma nota achada por um bloco `query`.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadingHit {
    /// O nome da nota, sem a pasta nem o `.md`.
    pub title: String,
    /// A pasta da nota no cofre, só quando outra nota da lista tem o mesmo título; senão vazia.
    pub folder: String,
    /// O caminho relativo ao cofre, com `/`, para a dica.
    pub path: String,
    /// O destino que abre a nota pela mesma rota de um `[[wikilink]]`.
    pub target: String,
}

/// O que um bloco `query` mostra: quantas notas bateram e as primeiras (até `READING_LIMIT`).
#[derive(Clone, Debug, PartialEq)]
pub struct ReadingList {
    pub total: usize,
    pub hits: Vec<ReadingHit>,
}

/// A busca escrita dentro de um bloco `query`: as linhas viram uma só, separadas por espaço.
/// `None` quando o bloco está vazio; aí ele continua sendo um bloco de código comum.
pub fn reading_search(body: &str) -> Option<String> {
    let joined = body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!joined.is_empty()).then_some(joined)
}

/// Roda a busca do bloco com a mesma função do painel de busca. A nota que contém o bloco (`host`)
/// não entra: um `content:` sempre acharia o próprio bloco. A busca inválida volta como erro.
pub fn reading_list(
    vault: &crate::vault::Vault,
    search: &str,
    host: &std::path::Path,
) -> Result<ReadingList, String> {
    let found = vault.query(search)?;
    Ok(reading_hits(
        found.iter().map(|note| note.path.as_path()),
        host,
    ))
}

/// A lista ordenada (título sem diferenciar maiúscula, depois caminho) e cortada no limite.
pub fn reading_hits<'a>(
    paths: impl IntoIterator<Item = &'a std::path::Path>,
    host: &std::path::Path,
) -> ReadingList {
    let mut found: Vec<(String, String)> = paths
        .into_iter()
        .filter(|path| *path != host)
        .map(|path| {
            let title = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            (title, path.to_string_lossy().replace('\\', "/"))
        })
        .collect();
    found.sort_by_cached_key(|(title, path)| (title.to_lowercase(), path.clone()));
    let mut repeated = std::collections::HashMap::<String, usize>::new();
    for (title, _) in &found {
        *repeated.entry(title.to_lowercase()).or_default() += 1;
    }
    let total = found.len();
    let hits = found
        .into_iter()
        .take(READING_LIMIT)
        .map(|(title, path)| {
            let folder = if repeated[&title.to_lowercase()] > 1 {
                path.rsplit_once('/')
                    .map(|(folder, _)| folder.to_owned())
                    .unwrap_or_default()
            } else {
                String::new()
            };
            ReadingHit {
                target: link_target(&path),
                title,
                folder,
                path,
            }
        })
        .collect();
    ReadingList { total, hits }
}

/// O caminho como destino de link: `:` `#` `|` e `%` no nome mudam o sentido do destino (esquema,
/// trecho, apelido), então vão escapados; o cofre desfaz o escape ao resolver.
fn link_target(path: &str) -> String {
    let mut target = String::with_capacity(path.len());
    for character in path.chars() {
        match character {
            '%' => target.push_str("%25"),
            ':' => target.push_str("%3A"),
            '#' => target.push_str("%23"),
            '|' => target.push_str("%7C"),
            other => target.push(other),
        }
    }
    target
}

#[cfg(test)]
mod reading_tests {
    use super::{READING_LIMIT, link_target, reading_hits, reading_search};
    use std::path::Path;

    fn titles(list: &super::ReadingList) -> Vec<&str> {
        list.hits.iter().map(|hit| hit.title.as_str()).collect()
    }

    #[test]
    fn as_linhas_do_bloco_viram_uma_busca_so() {
        assert_eq!(
            reading_search("file:a\n  tag:b \n"),
            Some("file:a tag:b".into())
        );
        assert_eq!(
            reading_search("file:a\r\nfile:b"),
            Some("file:a file:b".into())
        );
        assert_eq!(reading_search("  \n\t\n"), None);
        assert_eq!(reading_search(""), None);
    }

    #[test]
    fn a_lista_ordena_pelo_titulo_sem_maiuscula_e_tira_a_nota_hospedeira() {
        let paths = ["beta.md", "Host.md", "Alfa.md", "Pasta/alfa.md"].map(Path::new);
        let list = reading_hits(paths, Path::new("Host.md"));
        assert_eq!(list.total, 3);
        assert_eq!(titles(&list), ["Alfa", "alfa", "beta"]);
        assert_eq!(list.hits[0].path, "Alfa.md");
    }

    #[test]
    fn titulo_repetido_mostra_a_pasta_e_os_unicos_nao() {
        let paths = ["Um/Nota.md", "Dois/Nota.md", "Solta.md"].map(Path::new);
        let list = reading_hits(paths, Path::new("Host.md"));
        assert_eq!(titles(&list), ["Nota", "Nota", "Solta"]);
        assert_eq!(list.hits[0].folder, "Dois");
        assert_eq!(list.hits[1].folder, "Um");
        assert_eq!(list.hits[2].folder, "");
    }

    #[test]
    fn a_lista_corta_no_limite_mas_conta_tudo() {
        let names: Vec<String> = (0..READING_LIMIT + 7)
            .map(|n| format!("N{n:04}.md"))
            .collect();
        let list = reading_hits(names.iter().map(Path::new), Path::new("Host.md"));
        assert_eq!(list.total, READING_LIMIT + 7);
        assert_eq!(list.hits.len(), READING_LIMIT);
    }

    #[test]
    fn o_destino_escapa_o_que_mudaria_o_sentido_do_link() {
        assert_eq!(link_target("Pasta/Nota um.md"), "Pasta/Nota um.md");
        assert_eq!(link_target("Aviso: 50%.md"), "Aviso%3A 50%25.md");
        assert_eq!(link_target("a#b|c.md"), "a%23b%7Cc.md");
    }
}

#[cfg(test)]
mod snippet_tests {
    use super::snippet;

    #[test]
    fn o_trecho_mostra_a_linha_do_termo_e_marca_onde_ele_esta() {
        let (trecho, destaque) =
            snippet("# Título\n\n- comprar Vitrine nova\n", "vitrine").unwrap();
        assert_eq!(trecho, "comprar Vitrine nova");
        assert_eq!(&trecho[destaque[0].clone()], "Vitrine");
        assert_eq!(snippet("nada aqui", "vitrine"), None);
        assert_eq!(snippet("tag aqui", "tag:x"), None);
        let longa = format!("{} achei {}", "a ".repeat(60), "b ".repeat(60));
        let (trecho, destaque) = snippet(&longa, "achei").unwrap();
        assert!(trecho.starts_with('…') && trecho.ends_with('…'));
        assert_eq!(&trecho[destaque[0].clone()], "achei");
    }

    #[test]
    fn o_trecho_marca_todas_as_ocorrencias_e_tira_os_colchetes_do_link() {
        let (trecho, marcas) = snippet(
            "Vitrine nova, vitrine antiga e [[Vitrine de natal]]",
            "vitrine",
        )
        .unwrap();
        assert_eq!(trecho, "Vitrine nova, vitrine antiga e Vitrine de natal");
        let achados: Vec<&str> = marcas.iter().map(|m| &trecho[m.clone()]).collect();
        assert_eq!(achados, ["Vitrine", "vitrine", "Vitrine"]);
        let (trecho, _) = snippet("- [ ] Conferir os preços", "preços").unwrap();
        assert_eq!(trecho, "Conferir os preços");
    }
}
