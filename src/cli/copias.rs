//! `nota copias`: lista as cópias dos bancos feitas ao mudar de versão e devolve uma delas.
//!
//! - `nota copias`                      lista (data, build de onde vieram, tamanho, arquivos).
//! - `nota copias restaurar <id>`       devolve os bancos dessa cópia, depois de guardar os atuais
//!   numa cópia `antes-de-restaurar`. Recusa se algum banco estiver aberto por outro processo.
//!
//! A pasta das cópias é a mesma que o app usa (ou, com `--estado <pasta>`, `<pasta>/copias`).
//! Este comando em si nunca faz a cópia automática: ele só lê e restaura.

use super::{Opcoes, Saida, uso_errado};
use crate::copias::{self, Copia, Locais};
use chrono::Utc;
use std::path::{Path, PathBuf};

/// O `texto` é o que veio depois de `copias`: vazio, ou `restaurar <id>`.
pub(super) fn executar(texto: &str, opcoes: &Opcoes, cofre_do_ambiente: Option<PathBuf>) -> Saida {
    let Some(cofre) = opcoes
        .cofre
        .as_deref()
        .map(PathBuf::from)
        .or(cofre_do_ambiente)
        .filter(|cofre| !cofre.as_os_str().is_empty())
        // A mesma pasta, com o mesmo nome, que a sincronização usa: a pasta de estado sai dele.
        .map(|cofre| std::fs::canonicalize(&cofre).unwrap_or(cofre))
    else {
        return uso_errado("Informe o cofre com --cofre <pasta> ou com a variável NOTA_COFRE.");
    };
    let pasta_de_estado = pasta_de_estado(opcoes);
    let Some(locais) = Locais::da_cli(&cofre, pasta_de_estado.as_deref()) else {
        return uso_errado("O sistema não tem pasta de estado; use --estado <pasta>.");
    };
    let mut palavras = texto.split_whitespace();
    match (palavras.next(), palavras.next(), palavras.next()) {
        (None, ..) => listar(&locais, opcoes.json),
        (Some("restaurar"), Some(id), None) => restaurar(&locais, id),
        _ => uso_errado("Use \"nota copias\" para listar ou \"nota copias restaurar <id>\"."),
    }
}

/// `--estado` ou `NOTA_ESTADO`, como nos comandos de sincronização.
pub(super) fn pasta_de_estado(opcoes: &Opcoes) -> Option<PathBuf> {
    opcoes
        .estado
        .as_deref()
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("NOTA_ESTADO").map(PathBuf::from))
        .filter(|pasta| !pasta.as_os_str().is_empty())
}

fn listar(locais: &Locais, json: bool) -> Saida {
    let lista = copias::listar(locais);
    let stdout = if json {
        let itens: Vec<serde_json::Value> = lista
            .iter()
            .map(|c| {
                serde_json::json!({
                    "id": c.id,
                    "data": c.data,
                    "build": c.build,
                    "tamanho": c.tamanho,
                    "arquivos": c.arquivos,
                })
            })
            .collect();
        format!("{}\n", serde_json::Value::Array(itens))
    } else {
        texto_da_lista(&lista)
    };
    Saida {
        codigo: 0,
        stdout,
        stderr: String::new(),
    }
}

fn texto_da_lista(lista: &[Copia]) -> String {
    if lista.is_empty() {
        return format!(
            "Nenhuma cópia dos bancos deste cofre ainda. Elas são feitas quando o programa muda de versão (ficam as {} mais novas).\n",
            copias::MANTER
        );
    }
    let mut saida = format!(
        "Cópias dos bancos deste cofre (da mais nova; datas em UTC; ficam as {} mais novas):\n",
        copias::MANTER
    );
    for c in lista {
        saida.push_str(&format!(
            "  {}\n      {}  ·  build {}  ·  {}  ·  {}\n",
            c.id,
            c.data,
            if c.build.is_empty() { "?" } else { &c.build },
            copias::tamanho_legivel(c.tamanho),
            c.arquivos.join(", ")
        ));
    }
    saida.push_str(
        "Para voltar: nota copias restaurar <id>  (o começo do id basta; feche o Rustidian e o serviço antes)\n",
    );
    saida
}

fn restaurar(locais: &Locais, id: &str) -> Saida {
    match copias::restaurar(locais, id, Utc::now()) {
        Ok(r) => {
            let mut stdout = format!("Restaurado: {}.\n", r.restaurados.join(", "));
            if let Some(pasta) = r.guardados_em {
                stdout.push_str(&format!(
                    "Os bancos que estavam em uso ficaram guardados em {} (para desfazer: nota copias restaurar {}).\n",
                    pasta.display(),
                    pasta
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ));
            }
            Saida {
                codigo: 0,
                stdout,
                stderr: String::new(),
            }
        }
        Err(mensagem) => Saida {
            codigo: 1,
            stdout: String::new(),
            stderr: format!("nota: {mensagem}\n"),
        },
    }
}

/// Antes de abrir qualquer banco do cofre (o estado da sincronização): se o build mudou, copia.
/// Só roda quando o comando já tem cofre e não é o próprio `copias`.
pub(super) fn copiar_ao_abrir(cofre: &Path, pasta_de_estado: Option<&Path>) {
    if !cofre.is_dir() {
        return;
    }
    copias::conferir_ao_abrir(Locais::da_cli(cofre, pasta_de_estado).as_ref());
}
