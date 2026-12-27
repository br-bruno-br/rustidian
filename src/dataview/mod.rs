//! Bloco `dataview` na Leitura: um subconjunto de `TABLE` (ver [`parser`]) avaliado sobre o cofre
//! ([`eval`]). Nada é executado: `dataviewjs`, `LIST`, `TASK` e o resto aparecem como código, com o
//! motivo. O desenho na tela fica em `ui.rs`, que só o binário compila (declarado no `main.rs`).
//!
//! Aceito:
//! - `TABLE [WITHOUT ID] campo [as "Rótulo"], ...`
//! - `FROM "pasta"` ou `[[nota]]` (as notas que apontam para ela), unidas por `OR`
//! - `WHERE` com `= != < > <= >=`, `and`, `or`, `!`, `contains(a, b)`, `date(today)`,
//!   `dur(N days)` e a soma ou subtração entre datas e durações
//! - `SORT campo ASC|DESC, ...`
//! - campos do front matter e `file.name`, `file.link`, `file.mtime`, `file.ctime`,
//!   `file.folder`, `file.tags`

mod eval;
mod parser;

pub use eval::{Cell, MAX_ROWS, Table, run};
pub use parser::{Query, parse};

#[cfg(test)]
mod tests;
