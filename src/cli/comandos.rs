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
//!
//! Estes comandos só leem. A escrita (`criar`, `editar`, `acrescentar`) mora em `escrita.rs`;
//! `ler --json` devolve a `versao` (SHA-256 dos bytes) que o `editar` pede de volta.

use super::{Comando, Falha, Opcoes};
use crate::{
    paths::slashed,
    query,
    vault::{LinkedMention, Note, Vault},
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Quantos resultados `buscar` mostra quando não há `--limite`.
const LIMITE_BUSCA: usize = 50;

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
        Comando::Buscar => buscar(vault, texto, opcoes),
        Comando::Backlinks => {
            let nota = achar_nota(vault, texto, true)?;
            lista_de_mencoes(
                vault.backlink_mentions(&nota, &[]),
                opcoes,
                format!("Nenhuma nota linka para \"{texto}\"."),
            )
        }
        Comando::Mencoes => {
            let nota = achar_nota(vault, texto, true)?;
            lista_de_mencoes(
                vault.unlinked_mentions(&nota, &[]),
                opcoes,
                format!("Nenhuma menção sem link a \"{texto}\"."),
            )
        }
        Comando::Consulta => consulta(vault, texto, opcoes),
        // Os comandos da sincronização não abrem o índice: `cli::executar` os desvia antes.
        Comando::Conectar
        | Comando::Servico
        | Comando::Destravar
        | Comando::Trancar
        | Comando::Estado
        | Comando::HttpToken
        | Comando::Mcp
        | Comando::Copias
        | Comando::Criar
        | Comando::Editar
        | Comando::Acrescentar => Err(Falha::Uso(
            "Este comando não lê o índice do cofre (é da sincronização ou da escrita).".into(),
        )),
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
    // O SHA-256 dos bytes do arquivo: o `editar` só grava se a versão ainda for esta.
    dados["versao"] = Value::String(super::escrita::versao_de(documento.text.as_bytes()));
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

fn buscar(vault: &Vault, texto: &str, opcoes: &Opcoes) -> Result<String, Falha> {
    // O mesmo `Cache` da barra de busca do app: acerta, ordena (nome com o termo primeiro).
    let mut cache = query::Cache::default();
    cache.update(texto, vault);
    if let Some(erro) = cache.error {
        return Err(Falha::Uso(erro));
    }
    let itens = cache
        .paths
        .iter()
        .take(opcoes.limite.unwrap_or(LIMITE_BUSCA))
        .filter_map(|caminho| vault.note(caminho))
        .map(|nota| {
            let caminho = slashed(&nota.path);
            // A primeira linha com um termo, como o app mostra o trecho; uma nota achada só
            // pela tag, pelo caminho ou por uma propriedade não tem linha.
            let achado = nota
                .text
                .lines()
                .enumerate()
                .find_map(|(indice, linha)| {
                    query::snippet(linha, texto).map(|(trecho, _)| (indice + 1, trecho))
                });
            match achado {
                Some((linha, trecho)) => Item {
                    texto: format!("{caminho}:{linha}: {trecho}"),
                    json: json!({ "caminho": caminho, "titulo": nota.title(), "linha": linha, "trecho": trecho }),
                },
                None => Item {
                    texto: caminho.clone(),
                    json: json!({ "caminho": caminho, "titulo": nota.title(), "linha": null, "trecho": null }),
                },
            }
        })
        .collect();
    emitir(
        itens,
        opcoes.json,
        format!("Nada encontrado para \"{texto}\"."),
    )
}

fn consulta(vault: &Vault, expressao: &str, opcoes: &Opcoes) -> Result<String, Falha> {
    let achadas = vault.query(expressao).map_err(Falha::Uso)?;
    let itens = achadas
        .into_iter()
        .take(opcoes.limite.unwrap_or(usize::MAX))
        .map(item_da_nota)
        .collect();
    emitir(
        itens,
        opcoes.json,
        format!("Nenhuma nota casa com \"{expressao}\"."),
    )
}

/// `backlinks` e `mencoes`: a nota de origem, a linha e o trecho em volta.
fn lista_de_mencoes(
    mencoes: Vec<LinkedMention>,
    opcoes: &Opcoes,
    vazio: String,
) -> Result<String, Falha> {
    let itens = mencoes
        .into_iter()
        .take(opcoes.limite.unwrap_or(usize::MAX))
        .map(|mencao| {
            let origem = slashed(&mencao.path);
            let trecho = format!("{}{}{}", mencao.before, mencao.link, mencao.after);
            Item {
                texto: format!("{origem}:{}: {trecho}", mencao.line),
                json: json!({ "origem": origem, "linha": mencao.line, "trecho": trecho, "link": mencao.link }),
            }
        })
        .collect();
    emitir(itens, opcoes.json, vazio)
}
