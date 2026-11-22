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
        self.expression
            .matches(note, &note.text, note.folded_text())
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
                    || crate::paths::slashed(&note.path)
                        .to_lowercase()
                        .contains(value)
                    || note
                        .aliases
                        .iter()
                        .any(|alias| alias.to_lowercase().contains(value))
            }
            Self::Content(value) => folded.contains(value),
            Self::Path(value) => crate::paths::slashed(&note.path)
                .to_lowercase()
                .contains(value),
            Self::File(value) => note.title().to_lowercase().contains(value),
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
