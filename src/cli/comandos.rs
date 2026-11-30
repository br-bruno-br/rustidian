//! Os comandos do `nota`, cada um sobre a API do `Vault` que o app já usa.
//!
//! | comando     | API                                                                 |
//! |-------------|---------------------------------------------------------------------|
//! | `buscar`    | `query::Cache` (a busca do app, com a ordem dela) + `query::snippet`  |
//! | `ler`       | `Vault::resolve` (como um `[[link]]`) + `Vault::read`                 |
//! | `listar`    | `Vault::notes` (caminho, título, apelidos e tags do índice)           |
//! | `backlinks` | `Vault::backlink_mentions`                                            |
//! | `mencoes`   | `Vault::unlinked_mentions` (`unlinked::spans`)                        |
//! | `consulta`  | `Vault::query` (`query::Query`)                                       |

use super::{Comando, Falha, Opcoes};
use crate::{
    paths::slashed,
    vault::{Note, Vault},
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Uma linha do resultado: como sai em texto e como sai em JSON.
struct Item {
    texto: String,
    json: Value,
}

pub(super) fn executar(
    comando: Comando,
    texto: &str,
    opcoes: &Opcoes,
    vault: &Vault,
) -> Result<String, Falha> {
    match comando {
        Comando::Ler => ler(vault, texto, opcoes.json),
        Comando::Listar => listar(vault, opcoes),
        // Chegam no próximo commit (B): buscar, backlinks, menções e consulta.
        Comando::Buscar | Comando::Backlinks | Comando::Mencoes | Comando::Consulta => {
            Err(Falha::nada("Este comando ainda não está pronto."))
        }
    }
}

/// O caminho da nota que `pedido` nomeia, do jeito que o app resolve um `[[link]]`: caminho
/// relativo (com ou sem `.md`) ou só o nome. `so_nota` exige uma nota Markdown do índice.
fn achar_nota(vault: &Vault, pedido: &str, so_nota: bool) -> Result<PathBuf, Falha> {
    let achado = vault
        .resolve(Path::new(""), pedido)
        .filter(|caminho| !caminho.as_os_str().is_empty());
    let Some(caminho) = achado else {
        // Um nome que serve a mais de uma nota não resolve: diz quais são.
        let nome = crate::paths::markdown_name(Path::new(pedido));
        let parecidas: Vec<String> = nome
            .file_name()
            .filter(|_| nome.components().count() == 1)
            .map(|nome| {
                vault
                    .notes
                    .iter()
                    .filter(|nota| nota.path.file_name() == Some(nome))
                    .map(|nota| slashed(&nota.path))
                    .collect()
            })
            .unwrap_or_default();
        return Err(Falha::nada(if parecidas.len() > 1 {
            format!(
                "Várias notas se chamam \"{pedido}\" ({}). Use o caminho.",
                parecidas.join(", ")
            )
        } else {
            format!("A nota \"{pedido}\" não existe neste cofre.")
        }));
    };
    if so_nota && vault.note(&caminho).is_none() {
        return Err(Falha::nada(format!(
            "\"{pedido}\" não é uma nota Markdown do cofre."
        )));
    }
    Ok(caminho)
}

fn dados_da_nota(nota: &Note) -> Value {
    json!({
        "caminho": slashed(&nota.path),
        "titulo": nota.title(),
        "tags": nota.tags,
        "apelidos": nota.aliases,
    })
}

/// Junta os itens: uma linha de texto por item, ou uma lista JSON. Sem itens, `Nada`.
fn emitir(itens: Vec<Item>, json: bool, vazio: String) -> Result<String, Falha> {
    if itens.is_empty() {
        return Err(Falha::Nada {
            mensagem: vazio,
            stdout: if json { "[]\n".into() } else { String::new() },
        });
    }
    if json {
        let lista: Vec<Value> = itens.into_iter().map(|item| item.json).collect();
        return Ok(format!("{}\n", Value::Array(lista)));
    }
    Ok(itens
        .into_iter()
        .map(|item| item.texto + "\n")
        .collect::<String>())
}

fn ler(vault: &Vault, pedido: &str, json: bool) -> Result<String, Falha> {
    let caminho = achar_nota(vault, pedido, false)?;
    let documento = vault.read(&caminho).map_err(Falha::nada)?;
    if !json {
        // Os bytes da nota como estão, CRLF e sem newline final inclusive.
        return Ok(documento.text);
    }
    let mut dados = vault.note(&caminho).map_or_else(
        || json!({ "caminho": slashed(&caminho), "titulo": documento.title(), "tags": [], "apelidos": [] }),
        dados_da_nota,
    );
    dados["texto"] = Value::String(documento.text);
    Ok(format!("{dados}\n"))
}

fn listar(vault: &Vault, opcoes: &Opcoes) -> Result<String, Falha> {
    let tag = opcoes
        .tag
        .as_deref()
        .map(|tag| tag.trim().trim_start_matches('#').to_lowercase());
    let pasta = opcoes
        .pasta
        .as_deref()
        .map(|pasta| pasta.replace('\\', "/").trim_matches('/').to_owned())
        .filter(|pasta| !pasta.is_empty())
        .map(PathBuf::from);
    let itens: Vec<Item> = vault
        .notes
        .iter()
        .filter(|nota| {
            pasta
                .as_ref()
                .is_none_or(|pasta| nota.path.starts_with(pasta))
        })
        .filter(|nota| tag.as_ref().is_none_or(|tag| tem_a_tag(nota, tag)))
        .take(opcoes.limite.unwrap_or(usize::MAX))
        .map(item_da_nota)
        .collect();
    emitir(itens, opcoes.json, "Nenhuma nota encontrada.".into())
}

/// A tag da nota, ou uma filha dela (`cozinha` alcança `cozinha/doce`), sem ligar para a caixa.
fn tem_a_tag(nota: &Note, tag: &str) -> bool {
    nota.tags.iter().any(|tag_da_nota| {
        let tag_da_nota = tag_da_nota.to_lowercase();
        tag_da_nota == tag || tag_da_nota.starts_with(&format!("{tag}/"))
    })
}

fn item_da_nota(nota: &Note) -> Item {
    Item {
        texto: slashed(&nota.path),
        json: dados_da_nota(nota),
    }
}
