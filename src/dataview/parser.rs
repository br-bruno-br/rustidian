//! Analisador da consulta `TABLE`. Tudo o que não está no subconjunto vira erro com o motivo; os
//! limites de tamanho e de aninhamento impedem que um bloco colado estoure a pilha.

use crate::i18n::t;

/// Maior consulta aceita, em bytes.
pub const MAX_SOURCE: usize = 4 * 1024;
/// Quantos parênteses, funções ou `!` podem ficar uns dentro dos outros.
const MAX_DEPTH: usize = 16;
const MAX_COLUMNS: usize = 16;

#[derive(Debug, PartialEq)]
pub struct Query {
    pub(super) without_id: bool,
    pub(super) columns: Vec<Column>,
    pub(super) sources: Vec<Source>,
    /// Cada `WHERE`; todos têm de valer.
    pub(super) conditions: Vec<Expr>,
    /// Campo e se é decrescente.
    pub(super) sort: Vec<(Field, bool)>,
}

#[derive(Debug, PartialEq)]
pub(super) struct Column {
    pub field: Field,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Field {
    Name,
    Link,
    Mtime,
    Ctime,
    Folder,
    Tags,
    /// Propriedade do front matter; `a.b` entra no mapa `a`.
    Property(Vec<String>),
}

#[derive(Debug, PartialEq)]
pub(super) enum Source {
    Folder(String),
    /// As notas que apontam para esta.
    Linking(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Op {
    Equal,
    NotEqual,
    Less,
    Greater,
    LessOrEqual,
    GreaterOrEqual,
}

#[derive(Debug, PartialEq)]
pub(super) enum Expr {
    Or(Vec<Expr>),
    And(Vec<Expr>),
    Not(Box<Expr>),
    Compare(Box<Expr>, Op, Box<Expr>),
    /// O primeiro termo e os seguintes, cada um somado ou (`true`) subtraído.
    Sum(Box<Expr>, Vec<(bool, Expr)>),
    Contains(Box<Expr>, Box<Expr>),
    Field(Field),
    Text(String),
    Number(f64),
    Bool(bool),
    Null,
    Today,
    Days(i64),
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Word(String),
    Text(String),
    Number(f64),
    Link(String),
    Symbol(&'static str),
}

impl Token {
    fn shown(&self) -> String {
        match self {
            Self::Word(word) => word.clone(),
            Self::Text(text) => format!("\"{text}\""),
            Self::Number(number) => number.to_string(),
            Self::Link(target) => format!("[[{target}]]"),
            Self::Symbol(symbol) => (*symbol).to_owned(),
        }
    }
}

fn reason(key: &str, detail: &str) -> String {
    format!("{}: {detail}", t(key))
}

fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    const SYMBOLS: &[&str] = &[
        "!=", "<=", ">=", "=", "<", ">", "!", "(", ")", ",", "+", "-",
    ];
    let mut tokens = Vec::new();
    let mut rest = source.trim_start();
    while let Some(first) = rest.chars().next() {
        let used = if let Some(after) = rest.strip_prefix("[[") {
            let end = after
                .find("]]")
                .ok_or_else(|| t("dataview: unterminated").to_owned())?;
            tokens.push(Token::Link(after[..end].to_owned()));
            end + 4
        } else if first == '"' {
            let mut text = String::new();
            let mut characters = rest.char_indices().skip(1);
            let mut end = None;
            while let Some((at, character)) = characters.next() {
                match character {
                    '"' => {
                        end = Some(at + 1);
                        break;
                    }
                    '\\' => match characters.next() {
                        Some((_, escaped)) => text.push(escaped),
                        None => break,
                    },
                    other => text.push(other),
                }
            }
            let end = end.ok_or_else(|| t("dataview: unterminated").to_owned())?;
            tokens.push(Token::Text(text));
            end
        } else if first.is_ascii_digit() {
            let end = rest
                .find(|character: char| !character.is_ascii_digit() && character != '.')
                .unwrap_or(rest.len());
            let number = rest[..end]
                .parse::<f64>()
                .map_err(|_| reason("dataview: number", &rest[..end]))?;
            tokens.push(Token::Number(number));
            end
        } else if first.is_alphabetic() || first == '_' {
            let mut end = rest.len();
            let mut characters = rest.char_indices().peekable();
            while let Some((at, character)) = characters.next() {
                let part = |c: char| c.is_alphanumeric() || c == '_';
                // O hífen é parte do nome (`due-date`) só quando há letra ou número depois.
                let inside = part(character)
                    || character == '.'
                    || (character == '-' && characters.peek().is_some_and(|&(_, next)| part(next)));
                if !inside {
                    end = at;
                    break;
                }
            }
            tokens.push(Token::Word(rest[..end].to_owned()));
            end
        } else if let Some(symbol) = SYMBOLS.iter().find(|symbol| rest.starts_with(**symbol)) {
            tokens.push(Token::Symbol(*symbol));
            symbol.len()
        } else {
            return Err(reason("dataview: symbol", &first.to_string()));
        };
        rest = rest[used..].trim_start();
    }
    Ok(tokens)
}

fn is_clause(word: &str) -> bool {
    ["from", "where", "sort", "limit", "group", "flatten"]
        .iter()
        .any(|clause| word.eq_ignore_ascii_case(clause))
}

fn field(word: &str) -> Result<Field, String> {
    let lower = word.to_lowercase();
    if let Some(name) = lower.strip_prefix("file.") {
        return match name {
            "name" => Ok(Field::Name),
            "link" => Ok(Field::Link),
            "mtime" => Ok(Field::Mtime),
            "ctime" => Ok(Field::Ctime),
            "folder" => Ok(Field::Folder),
            "tags" => Ok(Field::Tags),
            _ => Err(reason("dataview: field", word)),
        };
    }
    let path: Vec<String> = word.split('.').map(str::to_owned).collect();
    if lower == "file" || lower == "this" || lower.starts_with("this.") {
        return Err(reason("dataview: field", word));
    }
    if path.iter().any(String::is_empty) {
        return Err(reason("dataview: field", word));
    }
    Ok(Field::Property(path))
}

struct Parser {
    tokens: Vec<Token>,
    position: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.position)
    }

    fn next(&mut self) -> Result<Token, String> {
        let token = self
            .tokens
            .get(self.position)
            .cloned()
            .ok_or_else(|| t("dataview: end").to_owned())?;
        self.position += 1;
        Ok(token)
    }

    fn keyword(&mut self, keyword: &str) -> bool {
        let found =
            matches!(self.peek(), Some(Token::Word(word)) if word.eq_ignore_ascii_case(keyword));
        self.position += usize::from(found);
        found
    }

    fn symbol(&mut self, symbol: &str) -> bool {
        let found = matches!(self.peek(), Some(Token::Symbol(found)) if *found == symbol);
        self.position += usize::from(found);
        found
    }

    fn expect(&mut self, symbol: &str) -> Result<(), String> {
        if self.symbol(symbol) {
            Ok(())
        } else {
            Err(reason("dataview: expected", symbol))
        }
    }

    fn enter(&mut self) -> Result<(), String> {
        if self.depth >= MAX_DEPTH {
            return Err(t("dataview: too deep").to_owned());
        }
        self.depth += 1;
        Ok(())
    }

    fn query(&mut self) -> Result<Query, String> {
        let first = self.next()?;
        if !matches!(&first, Token::Word(word) if word.eq_ignore_ascii_case("table")) {
            return Err(reason("dataview: only TABLE", &first.shown()));
        }
        let without_id = if self.keyword("without") {
            if !self.keyword("id") {
                return Err(reason("dataview: expected", "ID"));
            }
            true
        } else {
            false
        };
        let columns = self.columns()?;
        if without_id && columns.is_empty() {
            return Err(t("dataview: no columns").to_owned());
        }
        let mut sources = Vec::new();
        if self.keyword("from") {
            sources.push(self.source()?);
            while self.keyword("or") {
                sources.push(self.source()?);
            }
        }
        let mut conditions = Vec::new();
        let mut sort = Vec::new();
        while self.peek().is_some() {
            if self.keyword("where") {
                conditions.push(self.expression()?);
            } else if sort.is_empty() && self.keyword("sort") {
                sort.push(self.sort_key()?);
                while self.symbol(",") {
                    sort.push(self.sort_key()?);
                }
            } else {
                let token = self.next()?;
                return Err(reason("dataview: command", &token.shown()));
            }
        }
        Ok(Query {
            without_id,
            columns,
            sources,
            conditions,
            sort,
        })
    }

    fn columns(&mut self) -> Result<Vec<Column>, String> {
        let mut columns = Vec::new();
        match self.peek() {
            None => return Ok(columns),
            Some(Token::Word(word)) if is_clause(word) => return Ok(columns),
            _ => {}
        }
        loop {
            if columns.len() >= MAX_COLUMNS {
                return Err(reason(
                    "dataview: too many columns",
                    &MAX_COLUMNS.to_string(),
                ));
            }
            let word = self.name()?;
            let field = field(&word)?;
            let label = if self.keyword("as") {
                match self.next()? {
                    Token::Text(label) | Token::Word(label) => label,
                    other => return Err(reason("dataview: expected", &other.shown())),
                }
            } else {
                word
            };
            columns.push(Column { field, label });
            if !self.symbol(",") {
                return Ok(columns);
            }
        }
    }

    /// Um nome de campo, que não pode ser uma chamada de função.
    fn name(&mut self) -> Result<String, String> {
        match self.next()? {
            Token::Word(word) => {
                if matches!(self.peek(), Some(Token::Symbol("("))) {
                    Err(reason("dataview: function", &format!("{word}()")))
                } else {
                    Ok(word)
                }
            }
            other => Err(reason("dataview: field", &other.shown())),
        }
    }

    fn source(&mut self) -> Result<Source, String> {
        match self.next()? {
            Token::Text(folder) => Ok(Source::Folder(folder)),
            Token::Link(target) => Ok(Source::Linking(target)),
            _ => Err(t("dataview: source").to_owned()),
        }
    }

    fn sort_key(&mut self) -> Result<(Field, bool), String> {
        let field = field(&self.name()?)?;
        let descending = if self.keyword("desc") || self.keyword("descending") {
            true
        } else {
            let _ = self.keyword("asc") || self.keyword("ascending");
            false
        };
        Ok((field, descending))
    }

    fn expression(&mut self) -> Result<Expr, String> {
        let mut terms = vec![self.conjunction()?];
        while self.keyword("or") {
            terms.push(self.conjunction()?);
        }
        Ok(if terms.len() == 1 {
            terms.remove(0)
        } else {
            Expr::Or(terms)
        })
    }

    fn conjunction(&mut self) -> Result<Expr, String> {
        let mut terms = vec![self.comparison()?];
        while self.keyword("and") {
            terms.push(self.comparison()?);
        }
        Ok(if terms.len() == 1 {
            terms.remove(0)
        } else {
            Expr::And(terms)
        })
    }

    fn comparison(&mut self) -> Result<Expr, String> {
        let left = self.sum()?;
        let op = match self.peek() {
            Some(Token::Symbol("=")) => Op::Equal,
            Some(Token::Symbol("!=")) => Op::NotEqual,
            Some(Token::Symbol("<")) => Op::Less,
            Some(Token::Symbol(">")) => Op::Greater,
            Some(Token::Symbol("<=")) => Op::LessOrEqual,
            Some(Token::Symbol(">=")) => Op::GreaterOrEqual,
            _ => return Ok(left),
        };
        self.position += 1;
        let right = self.sum()?;
        Ok(Expr::Compare(Box::new(left), op, Box::new(right)))
    }

    fn sum(&mut self) -> Result<Expr, String> {
        let first = self.operand()?;
        let mut rest = Vec::new();
        loop {
            if self.symbol("+") {
                rest.push((false, self.operand()?));
            } else if self.symbol("-") {
                rest.push((true, self.operand()?));
            } else {
                break;
            }
        }
        Ok(if rest.is_empty() {
            first
        } else {
            Expr::Sum(Box::new(first), rest)
        })
    }

    fn operand(&mut self) -> Result<Expr, String> {
        match self.next()? {
            Token::Symbol("(") => {
                self.enter()?;
                let inside = self.expression()?;
                self.depth -= 1;
                self.expect(")")?;
                Ok(inside)
            }
            Token::Symbol("!") => {
                self.enter()?;
                let inside = self.operand()?;
                self.depth -= 1;
                Ok(Expr::Not(Box::new(inside)))
            }
            Token::Symbol("-") => match self.next()? {
                Token::Number(number) => Ok(Expr::Number(-number)),
                other => Err(reason("dataview: number", &other.shown())),
            },
            Token::Text(text) => Ok(Expr::Text(text)),
            Token::Number(number) => Ok(Expr::Number(number)),
            Token::Word(word) => self.word(word),
            other => Err(reason("dataview: symbol", &other.shown())),
        }
    }

    fn word(&mut self, word: String) -> Result<Expr, String> {
        if !self.symbol("(") {
            return Ok(match word.to_lowercase().as_str() {
                "true" => Expr::Bool(true),
                "false" => Expr::Bool(false),
                "null" => Expr::Null,
                _ => Expr::Field(field(&word)?),
            });
        }
        match word.to_lowercase().as_str() {
            "date" => {
                if !self.keyword("today") {
                    return Err(reason("dataview: function", "date(...)"));
                }
                self.expect(")")?;
                Ok(Expr::Today)
            }
            "dur" => {
                let days = match self.next()? {
                    Token::Number(days) if days.fract() == 0.0 && days <= 1_000_000.0 => {
                        days as i64
                    }
                    other => return Err(reason("dataview: number", &other.shown())),
                };
                if !(self.keyword("days") || self.keyword("day")) {
                    return Err(reason("dataview: expected", "days"));
                }
                self.expect(")")?;
                Ok(Expr::Days(days))
            }
            "contains" => {
                self.enter()?;
                let container = self.expression()?;
                self.expect(",")?;
                let value = self.expression()?;
                self.depth -= 1;
                self.expect(")")?;
                Ok(Expr::Contains(Box::new(container), Box::new(value)))
            }
            _ => Err(reason("dataview: function", &format!("{word}()"))),
        }
    }
}

/// Lê a consulta de um bloco `dataview`; o erro é o motivo, em pt-BR.
pub fn parse(source: &str) -> Result<Query, String> {
    if source.len() > MAX_SOURCE {
        return Err(t("dataview: too long").to_owned());
    }
    Parser {
        tokens: tokenize(source)?,
        position: 0,
        depth: 0,
    }
    .query()
}
