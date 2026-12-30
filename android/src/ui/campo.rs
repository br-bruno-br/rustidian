//! O campo de texto da nota e o caminho do que se digita até o rascunho.
//!
//! O `texto.js` manda só o trecho mudado por um campo escondido (ver `logica/espelho.rs`); o
//! `oninput` do próprio `<textarea>` fica como reserva, para o caso de o script não ter rodado,
//! e uma nota grande só aceita escrita depois que o caminho se apresentou.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dioxus::prelude::*;

use crate::edicao::Edicao;
use crate::logica::cofre::LIMITE_NOTA;
use crate::logica::espelho::{Espelho, Recebido};
use crate::servicos::Servicos;

/// Instalado uma vez, no começo do app.
pub const SCRIPT_TEXTO: &str = include_str!("texto.js");

/// Acima disto (bytes) a nota espera o `texto.js`: o caminho comum do Dioxus falha perto de
/// 120 KB de texto já escapado.
const GRANDE: usize = 30_000;

/// Um por texto carregado: quem chama troca a `key` para recomeçar.
#[component]
pub fn Campo(texto: String, on_aviso: EventHandler<String>) -> Element {
    let edicao = use_context::<Edicao>();
    let cofre = use_context::<Servicos>().cofre;
    let espelho = use_hook(|| Rc::new(RefCell::new(Espelho::novo(&texto))));
    let avisou_limite = use_hook(|| Rc::new(Cell::new(false)));
    let mut pronto = use_signal(|| false);
    let esperando = texto.len() > GRANDE && !pronto();
    let vazia = texto.is_empty();
    let reserva = espelho.clone();

    rsx! {
        // O texto inicial entra uma vez como conteúdo do campo. Nada reescreve o valor depois:
        // o Gboard e o cursor ficam com a WebView, como numa página comum.
        textarea {
            class: "editor",
            placeholder: "Escreva aqui…",
            spellcheck: true,
            autocomplete: "on",
            autocapitalize: "sentences",
            autofocus: vazia,
            readonly: esperando,
            // Nota grande ainda em só leitura: o foco pede outra apresentação do `texto.js`.
            onfocus: move |_| {
                if esperando {
                    let _ = document::eval(SCRIPT_TEXTO);
                }
            },
            oninput: move |e| {
                reserva.borrow_mut().trocar_tudo(&e.value());
                edicao.digitou(e.value());
            },
            onblur: move |_| edicao.salvar(&cofre),
            "{texto}"
        }
        input {
            r#type: "hidden",
            class: "canal-texto",
            oninput: move |e| {
                let recebido = espelho.borrow_mut().receber(&e.value());
                match recebido {
                    Recebido::Recusado => return,
                    Recebido::Pronto => {
                        if !*pronto.peek() {
                            pronto.set(true);
                        }
                    }
                    Recebido::Parcial | Recebido::Confere => {}
                    Recebido::Completo => {
                        let novo = espelho.borrow().texto().to_string();
                        if novo.len() as u64 > LIMITE_NOTA && !avisou_limite.replace(true) {
                            on_aviso
                                .call(
                                    "A nota passou de 2 MB: está sendo salva, mas não vai reabrir no celular. Divida-a em duas."
                                        .into(),
                                );
                        }
                        edicao.digitou(novo);
                    }
                }
                // A confirmação que o `texto.js` espera.
                e.prevent_default();
            },
        }
        if esperando {
            p { class: "estado salvando", role: "status",
                "Nota grande: preparando o salvamento (só leitura até lá). Se não liberar, toque no texto para tentar de novo."
            }
        }
    }
}
