//! A biblioteca de formas, no formato público `.excalidrawlib` (versão 2): itens guardados de uma
//! seleção, para pôr em qualquer desenho do cofre.
//!
//! Mora na pasta do plugin do Excalidraw, se o cofre tem uma; senão em `.rustidian`. O arquivo é
//! nosso (o `data.json` do plugin não é tocado), e um arquivo que não se entende nunca é
//! sobrescrito.

use super::cena::{Cena, Tipo};
use crate::i18n::t;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

const PASTA_DO_PLUGIN: &str = ".obsidian/plugins/obsidian-excalidraw-plugin";
/// Acima disto o arquivo não é lido.
const LIMITE: u64 = 8 * 1024 * 1024;

/// Um item guardado: o nome e os elementos como estavam no desenho.
#[derive(Debug, Clone)]
pub struct Item {
    pub nome: String,
    pub elementos: Vec<Map<String, Value>>,
}

/// Onde a biblioteca do cofre `raiz` fica.
pub fn caminho(raiz: &Path) -> PathBuf {
    let plugin = raiz.join(PASTA_DO_PLUGIN);
    if plugin.is_dir() {
        plugin.join("biblioteca.excalidrawlib")
    } else {
        raiz.join(".rustidian").join("biblioteca-excalidraw.json")
    }
}

fn recusa(detalhe: impl std::fmt::Display) -> String {
    format!("{}: {detalhe}", t("The library file could not be read"))
}

/// O arquivo inteiro como veio; um que não existe é uma biblioteca vazia.
fn abrir(caminho: &Path) -> Result<Value, String> {
    let vazia = || json!({"type": "excalidrawlib", "version": 2, "source": "rustidian", "libraryItems": []});
    match std::fs::metadata(caminho) {
        Err(erro) if erro.kind() == std::io::ErrorKind::NotFound => return Ok(vazia()),
        Err(erro) => return Err(recusa(erro)),
        Ok(dados) if dados.len() > LIMITE => return Err(recusa(caminho.display())),
        Ok(_) => {}
    }
    let texto = std::fs::read_to_string(caminho).map_err(recusa)?;
    let tudo: Value = serde_json::from_str(&texto).map_err(recusa)?;
    let conhecido =
        tudo["type"] == "excalidrawlib" && tudo.get("libraryItems").is_none_or(Value::is_array);
    if conhecido {
        Ok(tudo)
    } else {
        Err(recusa(caminho.display()))
    }
}

pub fn ler(caminho: &Path) -> Result<Vec<Item>, String> {
    let tudo = abrir(caminho)?;
    let itens = tudo["libraryItems"].as_array().into_iter().flatten();
    Ok(itens
        .enumerate()
        .filter_map(|(n, item)| {
            let elementos: Vec<Map<String, Value>> = item["elements"]
                .as_array()?
                .iter()
                .filter_map(|e| e.as_object().cloned())
                .collect();
            let nome = item["name"]
                .as_str()
                .filter(|nome| !nome.trim().is_empty())
                .map_or_else(|| format!("Item {}", n + 1), str::to_owned);
            (!elementos.is_empty()).then_some(Item { nome, elementos })
        })
        .collect())
}

/// Acrescenta um item ao fim, sem perder o que o arquivo já tem.
pub fn acrescentar(
    caminho: &Path,
    nome: &str,
    elementos: Vec<Map<String, Value>>,
) -> Result<(), String> {
    let mut tudo = abrir(caminho)?;
    let criado = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    let id: String = (0..21).map(|_| fastrand::alphanumeric()).collect();
    let item = json!({
        "id": id,
        "status": "unpublished",
        "elements": elementos,
        "created": criado,
        "name": nome,
    });
    let Some(mapa) = tudo.as_object_mut() else {
        return Err(recusa(caminho.display()));
    };
    match mapa
        .entry("libraryItems")
        .or_insert_with(|| Value::Array(Vec::new()))
    {
        Value::Array(lista) => lista.push(item),
        _ => return Err(recusa(caminho.display())),
    }
    gravar(caminho, &tudo).map_err(|erro| erro.to_string())
}

/// Grava num arquivo ao lado e troca de nome: a biblioteca nunca fica pela metade.
fn gravar(caminho: &Path, tudo: &Value) -> std::io::Result<()> {
    let pasta = caminho.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(pasta)?;
    let mut novo = tempfile::NamedTempFile::new_in(pasta)?;
    serde_json::to_writer_pretty(&mut novo, tudo)?;
    novo.flush()?;
    novo.persist(caminho).map_err(|erro| erro.error)?;
    Ok(())
}

/// Os elementos da seleção (com os textos presos), prontos para virar um item: sem ligação para
/// fora dele, sem moldura e sem imagem (o arquivo dela não vai junto).
pub fn preparar(cena: &Cena, ids: &[String]) -> Vec<Map<String, Value>> {
    let escolhidos: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let entram: Vec<_> = cena
        .vivos()
        .filter(|e| {
            let preso = e.geo.tipo == Tipo::Texto
                && e.geo
                    .container
                    .as_deref()
                    .is_some_and(|c| escolhidos.contains(c));
            (escolhidos.contains(e.id.as_str()) || preso) && e.geo.tipo != Tipo::Imagem
        })
        .collect();
    let dentro: HashSet<&str> = entram.iter().map(|e| e.id.as_str()).collect();
    let fora = |valor: Option<&Value>| {
        valor
            .and_then(Value::as_str)
            .is_some_and(|id| !dentro.contains(id))
    };
    entram
        .iter()
        .map(|e| {
            let mut bruto = e.bruto.clone();
            for chave in ["startBinding", "endBinding"] {
                if fora(bruto.get(chave).and_then(|l| l.get("elementId"))) {
                    bruto.insert(chave.to_owned(), Value::Null);
                }
            }
            if fora(bruto.get("containerId")) {
                bruto.insert("containerId".to_owned(), Value::Null);
            }
            if let Some(Value::Array(lista)) = bruto.get_mut("boundElements") {
                lista.retain(|item| !fora(item.get("id")));
            }
            if bruto.contains_key("frameId") {
                bruto.insert("frameId".to_owned(), Value::Null);
            }
            // A marcação do texto está na seção, não no JSON.
            if let Some(cru) = cena.textos_md.get(&e.id) {
                bruto.insert("rawText".to_owned(), Value::String(cru.clone()));
            }
            bruto
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guarda_na_pasta_do_plugin_ou_na_nossa_e_le_de_volta() {
        let cofre = tempfile::tempdir().unwrap();
        let nossa = caminho(cofre.path());
        assert!(nossa.ends_with(".rustidian/biblioteca-excalidraw.json"));
        assert!(ler(&nossa).unwrap().is_empty());
        let caixa = json!({"id": "a", "type": "rectangle"});
        let caixa = caixa.as_object().unwrap().clone();
        acrescentar(&nossa, "Caixa", vec![caixa.clone()]).unwrap();
        acrescentar(&nossa, "", vec![caixa]).unwrap();
        let itens = ler(&nossa).unwrap();
        let nomes: Vec<&str> = itens.iter().map(|i| i.nome.as_str()).collect();
        assert_eq!(nomes, ["Caixa", "Item 2"]);

        std::fs::create_dir_all(cofre.path().join(PASTA_DO_PLUGIN)).unwrap();
        assert!(caminho(cofre.path()).ends_with("biblioteca.excalidrawlib"));
    }

    #[test]
    fn um_arquivo_estranho_nao_e_sobrescrito() {
        let cofre = tempfile::tempdir().unwrap();
        let arquivo = cofre.path().join("biblioteca.excalidrawlib");
        std::fs::write(&arquivo, "não é JSON").unwrap();
        assert!(ler(&arquivo).is_err());
        assert!(acrescentar(&arquivo, "x", Vec::new()).is_err());
        assert_eq!(std::fs::read_to_string(&arquivo).unwrap(), "não é JSON");
    }
}
