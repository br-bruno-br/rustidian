//! Avaliador da consulta `TABLE` sobre o índice do cofre. Dado do usuário nunca derruba: conta que
//! estoura vira vazio, data que não se lê é texto, e as listas e textos têm teto.

use super::parser::{Column, Expr, Field, Op, Query, Source};
use crate::{
    paths,
    vault::{Note, Vault},
};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeDelta};
use serde_yaml_ng::{Mapping, Value as Yaml};
use std::{
    cell::OnceCell,
    cmp::Ordering,
    collections::HashSet,
    path::{Path, PathBuf},
};

/// Quantas linhas a tabela mostra; o resto vira "e mais N".
pub const MAX_ROWS: usize = 200;
const MAX_ITEMS: usize = 50;
const MAX_TEXT: usize = 300;
const MAX_NESTING: usize = 4;

/// O que uma célula mostra.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Empty,
    Text(String),
    /// `target` é o destino como o de um `[[wikilink]]`.
    Link {
        target: String,
        label: String,
    },
    List(Vec<Cell>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// Sem `WITHOUT ID`, a primeira coluna é a do arquivo e não está em `headers`.
    pub with_id: bool,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
    /// Quantas notas passaram, antes do corte em [`MAX_ROWS`].
    pub total: usize,
}

#[derive(Clone, Debug)]
enum Value {
    Null,
    Bool(bool),
    Number(f64),
    Duration(TimeDelta),
    /// A data e como ela é escrita.
    Date(NaiveDateTime, String),
    Text(String),
    Link {
        target: String,
        label: String,
    },
    List(Vec<Value>),
}

fn parse_date(text: &str) -> Option<NaiveDateTime> {
    let text = text.trim();
    // Só `AAAA-MM-DD`, com ou sem hora.
    if text.len() < 10 || text.len() > 35 || text.as_bytes()[4] != b'-' {
        return None;
    }
    if let Ok(date) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return date.and_hms_opt(0, 0, 0);
    }
    for format in [
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%d %H:%M:%S",
    ] {
        if let Ok(date) = NaiveDateTime::parse_from_str(text, format) {
            return Some(date);
        }
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.naive_local())
}

/// Texto do front matter ou da consulta: `[[link]]` inteiro vira link, data vira data.
fn text_value(text: &str) -> Value {
    let trimmed = text.trim();
    if let Some(inner) = trimmed
        .strip_prefix("[[")
        .and_then(|rest| rest.strip_suffix("]]"))
        && !inner.contains("[[")
        && !inner.contains("]]")
    {
        let inner = inner.replace("\\|", "|");
        let (target, label) = inner
            .split_once('|')
            .unwrap_or((inner.as_str(), inner.as_str()));
        return Value::Link {
            target: target.to_owned(),
            label: label.to_owned(),
        };
    }
    match parse_date(trimmed) {
        Some(date) => Value::Date(date, trimmed.to_owned()),
        None => Value::Text(text.to_owned()),
    }
}

fn yaml_value(value: &Yaml, depth: usize) -> Value {
    if depth > MAX_NESTING {
        return Value::Null;
    }
    match value {
        Yaml::Null => Value::Null,
        Yaml::Bool(value) => Value::Bool(*value),
        Yaml::Number(number) => number.as_f64().map_or(Value::Null, Value::Number),
        Yaml::String(text) => text_value(text),
        Yaml::Sequence(items) => Value::List(
            items
                .iter()
                .take(MAX_ITEMS)
                .map(|item| yaml_value(item, depth + 1))
                .collect(),
        ),
        Yaml::Mapping(map) => Value::List(
            map.iter()
                .take(MAX_ITEMS)
                .filter_map(|(key, value)| {
                    let key = key.as_str()?;
                    let value = display(&yaml_value(value, depth + 1));
                    Some(Value::Text(format!("{key}: {value}")))
                })
                .collect(),
        ),
        Yaml::Tagged(tagged) => yaml_value(&tagged.value, depth + 1),
    }
}

fn number_text(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{}", number as i64)
    } else {
        number.to_string()
    }
}

/// O valor como texto, para exibir, comparar e ordenar.
fn display(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => number_text(*number),
        Value::Duration(duration) => crate::i18n::dias(duration.num_days() as f64),
        Value::Date(_, text) | Value::Text(text) => text.clone(),
        Value::Link { label, .. } => label.clone(),
        Value::List(items) => items.iter().map(display).collect::<Vec<_>>().join(", "),
    }
}

/// "Título do Campo" e `titulo-do-campo` são o mesmo nome, como no Dataview.
fn normal(name: &str) -> String {
    name.trim().to_lowercase().replace(' ', "-")
}

fn lookup<'a>(map: &'a Mapping, key: &str) -> Option<&'a Yaml> {
    map.iter()
        .find(|(name, _)| name.as_str() == Some(key))
        .or_else(|| {
            let wanted = normal(key);
            map.iter()
                .find(|(name, _)| name.as_str().is_some_and(|name| normal(name) == wanted))
        })
        .map(|(_, value)| value)
}

/// O caminho como destino de link: `:` `#` `|` e `%` no nome mudariam o sentido do destino.
fn link_target(path: &Path) -> String {
    let mut target = String::new();
    for character in paths::slashed(path).chars() {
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

fn file_time(path: &Path, created: bool) -> Option<NaiveDateTime> {
    let metadata = std::fs::metadata(path).ok()?;
    let time = if created {
        metadata.created().or_else(|_| metadata.modified())
    } else {
        metadata.modified()
    }
    .ok()?;
    let seconds = time.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    // Até o ano 9999; além disso a data do arquivo está estragada.
    let seconds = i64::try_from(seconds)
        .ok()
        .filter(|seconds| *seconds < 253_402_000_000)?;
    Some(
        DateTime::from_timestamp(seconds, 0)?
            .with_timezone(&Local)
            .naive_local(),
    )
}

struct Row<'a> {
    note: &'a Note,
    vault: &'a Vault,
    properties: OnceCell<Option<Mapping>>,
}

impl Row<'_> {
    fn field(&self, field: &Field) -> Value {
        let path = &self.note.path;
        match field {
            Field::Name => Value::Text(self.note.title()),
            Field::Link => Value::Link {
                target: link_target(path),
                label: self.note.title(),
            },
            Field::Folder => Value::Text(path.parent().map(paths::slashed).unwrap_or_default()),
            Field::Tags => Value::List(
                self.note
                    .tags
                    .iter()
                    .take(MAX_ITEMS)
                    .map(|tag| Value::Text(format!("#{tag}")))
                    .collect(),
            ),
            Field::Mtime | Field::Ctime => {
                file_time(&self.vault.root.join(path), *field == Field::Ctime)
                    .map_or(Value::Null, |date| {
                        Value::Date(date, date.format("%Y-%m-%d %H:%M").to_string())
                    })
            }
            Field::Property(names) => self.property(names),
        }
    }

    fn property(&self, names: &[String]) -> Value {
        let properties = self.properties.get_or_init(|| {
            crate::metadata::frontmatter(&self.note.text)
                .ok()
                .flatten()
                .map(|properties| properties.values)
        });
        let Some((first, rest)) = names.split_first() else {
            return Value::Null;
        };
        let mut found = properties.as_ref().and_then(|map| lookup(map, first));
        for name in rest {
            found = found
                .and_then(Yaml::as_mapping)
                .and_then(|map| lookup(map, name));
        }
        found.map_or(Value::Null, |value| yaml_value(value, 0))
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => *number != 0.0 && !number.is_nan(),
        Value::Duration(duration) => *duration != TimeDelta::zero(),
        Value::Text(text) => !text.is_empty(),
        Value::List(items) => !items.is_empty(),
        Value::Date(..) | Value::Link { .. } => true,
    }
}

fn equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(left), Value::Bool(right)) => left == right,
        (Value::Number(left), Value::Number(right)) => left == right,
        (Value::Duration(left), Value::Duration(right)) => left == right,
        (Value::Date(left, _), Value::Date(right, _)) => left == right,
        (Value::Text(left), Value::Text(right)) => left == right,
        (Value::Link { target: left, .. }, Value::Link { target: right, .. }) => left == right,
        (Value::Link { target, label }, Value::Text(text))
        | (Value::Text(text), Value::Link { target, label }) => text == target || text == label,
        (Value::List(left), Value::List(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(a, b)| equal(a, b))
        }
        _ => false,
    }
}

/// A ordem entre dois valores do mesmo tipo; `None` quando não se comparam.
fn order(left: &Value, right: &Value) -> Option<Ordering> {
    match (left, right) {
        (Value::Bool(left), Value::Bool(right)) => Some(left.cmp(right)),
        (Value::Number(left), Value::Number(right)) => left.partial_cmp(right),
        (Value::Duration(left), Value::Duration(right)) => Some(left.cmp(right)),
        (Value::Date(left, _), Value::Date(right, _)) => Some(left.cmp(right)),
        (Value::Text(left), Value::Text(right)) => Some(left.cmp(right)),
        _ => None,
    }
}

fn compare(left: &Value, op: Op, right: &Value) -> bool {
    match op {
        Op::Equal => equal(left, right),
        Op::NotEqual => !equal(left, right),
        Op::Less => order(left, right) == Some(Ordering::Less),
        Op::Greater => order(left, right) == Some(Ordering::Greater),
        Op::LessOrEqual => matches!(order(left, right), Some(Ordering::Less | Ordering::Equal)),
        Op::GreaterOrEqual => {
            matches!(
                order(left, right),
                Some(Ordering::Greater | Ordering::Equal)
            )
        }
    }
}

fn add(left: Value, right: Value, minus: bool) -> Value {
    let dated = |date: Option<NaiveDateTime>| {
        date.map_or(Value::Null, |date| {
            Value::Date(date, date.format("%Y-%m-%d").to_string())
        })
    };
    match (left, right) {
        (Value::Date(date, _), Value::Duration(duration)) => dated(if minus {
            date.checked_sub_signed(duration)
        } else {
            date.checked_add_signed(duration)
        }),
        (Value::Duration(duration), Value::Date(date, _)) if !minus => {
            dated(date.checked_add_signed(duration))
        }
        (Value::Date(left, _), Value::Date(right, _)) if minus => {
            Value::Duration(left.signed_duration_since(right))
        }
        (Value::Duration(left), Value::Duration(right)) => {
            let total = if minus {
                left.checked_sub(&right)
            } else {
                left.checked_add(&right)
            };
            total.map_or(Value::Null, Value::Duration)
        }
        (Value::Number(left), Value::Number(right)) => {
            Value::Number(if minus { left - right } else { left + right })
        }
        _ => Value::Null,
    }
}

/// Como o `contains` do Dataview: numa lista, algum item contém; num texto, o trecho aparece.
fn contains(container: &Value, value: &Value) -> bool {
    match container {
        Value::List(items) => items.iter().any(|item| contains(item, value)),
        Value::Text(text) | Value::Date(_, text) => {
            !matches!(value, Value::Null) && text.contains(&display(value))
        }
        Value::Link { target, label } => {
            let wanted = match value {
                Value::Link { target, .. } => target.clone(),
                Value::Null => return false,
                other => display(other),
            };
            target.contains(&wanted) || label.contains(&wanted)
        }
        other => equal(other, value),
    }
}

fn evaluate(expr: &Expr, row: &Row<'_>, today: NaiveDate) -> Value {
    match expr {
        Expr::Or(terms) => Value::Bool(
            terms
                .iter()
                .any(|term| truthy(&evaluate(term, row, today))),
        ),
        Expr::And(terms) => Value::Bool(
            terms
                .iter()
                .all(|term| truthy(&evaluate(term, row, today))),
        ),
        Expr::Not(term) => Value::Bool(!truthy(&evaluate(term, row, today))),
        Expr::Compare(left, op, right) => Value::Bool(compare(
            &evaluate(left, row, today),
            *op,
            &evaluate(right, row, today),
        )),
        Expr::Sum(first, rest) => rest
            .iter()
            .fold(evaluate(first, row, today), |total, (minus, term)| {
                add(total, evaluate(term, row, today), *minus)
            }),
        Expr::Contains(container, value) => Value::Bool(contains(
            &evaluate(container, row, today),
            &evaluate(value, row, today),
        )),
        Expr::Field(field) => row.field(field),
        Expr::Text(text) => text_value(text),
        Expr::Number(number) => Value::Number(*number),
        Expr::Bool(value) => Value::Bool(*value),
        Expr::Null => Value::Null,
        Expr::Today => today.and_hms_opt(0, 0, 0).map_or(Value::Null, |date| {
            Value::Date(date, today.format("%Y-%m-%d").to_string())
        }),
        Expr::Days(days) => TimeDelta::try_days(*days).map_or(Value::Null, Value::Duration),
    }
}

fn rank(value: &Value) -> u8 {
    match value {
        Value::Null => 0,
        Value::Bool(_) => 1,
        Value::Number(_) => 2,
        Value::Duration(_) => 3,
        Value::Date(..) => 4,
        Value::Text(_) | Value::Link { .. } => 5,
        Value::List(_) => 6,
    }
}

/// Uma ordem total (o `sort_by` exige): por tipo, depois pelo valor; texto sem diferenciar
/// maiúscula. Vazio vem primeiro na ordem crescente.
fn sort_order(left: &Value, right: &Value) -> Ordering {
    match (left, right) {
        (Value::Bool(left), Value::Bool(right)) => left.cmp(right),
        (Value::Number(left), Value::Number(right)) => left.total_cmp(right),
        (Value::Duration(left), Value::Duration(right)) => left.cmp(right),
        (Value::Date(left, _), Value::Date(right, _)) => left.cmp(right),
        (Value::List(left), Value::List(right)) => left
            .iter()
            .zip(right)
            .map(|(a, b)| sort_order(a, b))
            .find(|order| order.is_ne())
            .unwrap_or_else(|| left.len().cmp(&right.len())),
        _ => rank(left).cmp(&rank(right)).then_with(|| {
            let (left, right) = (display(left), display(right));
            left.to_lowercase()
                .cmp(&right.to_lowercase())
                .then_with(|| left.cmp(&right))
        }),
    }
}

fn shorten(text: String) -> String {
    match text.char_indices().nth(MAX_TEXT) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

fn cell(value: Value) -> Cell {
    match value {
        Value::Null => Cell::Empty,
        Value::Link { target, label } => Cell::Link {
            target,
            label: shorten(label),
        },
        Value::List(items) if items.is_empty() => Cell::Empty,
        Value::List(items) => Cell::List(items.into_iter().map(cell).collect()),
        other => Cell::Text(shorten(display(&other))),
    }
}

/// As notas que o `FROM` escolhe, sem repetir, na ordem do índice.
fn sources<'a>(query: &Query, vault: &'a Vault, host: &Path) -> Vec<&'a Note> {
    if query.sources.is_empty() {
        return vault.notes.iter().collect();
    }
    let mut folders = Vec::new();
    let mut linking: HashSet<PathBuf> = HashSet::new();
    for source in &query.sources {
        match source {
            Source::Folder(folder) => {
                folders.push(folder.replace('\\', "/").trim_matches('/').to_owned());
            }
            Source::Linking(target) => {
                // `resolve` já corta `#título` e `|apelido`, e o destino vazio é a própria nota.
                if let Some(path) = vault.resolve(host, target) {
                    linking.extend(
                        vault
                            .backlinks(&path)
                            .into_iter()
                            .map(|note| note.path.clone()),
                    );
                }
            }
        }
    }
    vault
        .notes
        .iter()
        .filter(|note| {
            if linking.contains(&note.path) {
                return true;
            }
            let path = paths::slashed(&note.path);
            folders.iter().any(|folder| {
                folder.is_empty()
                    || path == *folder
                    || path.strip_suffix(".md") == Some(folder.as_str())
                    || path
                        .strip_prefix(folder.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
            })
        })
        .collect()
}

/// Roda a consulta. `host` é a nota que contém o bloco (para os `[[links]]` relativos).
pub fn run(query: &Query, vault: &Vault, host: &Path, today: NaiveDate) -> Table {
    let mut rows: Vec<(Vec<Value>, String, Row<'_>)> = sources(query, vault, host)
        .into_iter()
        .filter_map(|note| {
            let row = Row {
                note,
                vault,
                properties: OnceCell::new(),
            };
            query
                .conditions
                .iter()
                .all(|condition| truthy(&evaluate(condition, &row, today)))
                .then(|| {
                    let keys = query
                        .sort
                        .iter()
                        .map(|(field, _)| row.field(field))
                        .collect();
                    (keys, paths::slashed(&note.path).to_lowercase(), row)
                })
        })
        .collect();
    rows.sort_by(|left, right| {
        query
            .sort
            .iter()
            .enumerate()
            .map(|(index, (_, descending))| {
                let order = sort_order(&left.0[index], &right.0[index]);
                if *descending { order.reverse() } else { order }
            })
            .find(|order| order.is_ne())
            .unwrap_or_else(|| left.1.cmp(&right.1))
    });
    let total = rows.len();
    let with_id = !query.without_id;
    let rows: Vec<Vec<Cell>> = rows
        .into_iter()
        .take(MAX_ROWS)
        .map(|(_, _, row)| {
            with_id
                .then(|| cell(row.field(&Field::Link)))
                .into_iter()
                .chain(
                    query
                        .columns
                        .iter()
                        .map(|column: &Column| cell(row.field(&column.field))),
                )
                .collect()
        })
        .collect();
    Table {
        with_id,
        headers: query
            .columns
            .iter()
            .map(|column| column.label.clone())
            .collect(),
        rows,
        total,
    }
}
