//! A cópia, no Rust, do que está no campo de texto da nota.
//!
//! Por que existe: o Dioxus manda cada evento da WebView num cabeçalho de um pedido síncrono,
//! montado com `String.fromCharCode.apply`, que estoura a pilha acima de ~120 KB. Com o valor
//! inteiro do campo em cada `input`, o que se digitava numa nota grande não chegava ao Rust. O
//! `ui/texto.js` segura o evento do campo e manda só o trecho que mudou, em pedaços pequenos,
//! por um campo escondido (o mesmo caminho síncrono, então a ordem com os toques é a do dono).
//! Aqui os pedaços são aplicados. As posições são em unidades UTF-16.

use serde::Deserialize;

/// Um pedaço vindo do `texto.js`: troca `a..b` por `s`.
#[derive(Debug, Clone, Deserialize)]
struct Parte {
    /// Aperto de mão: o JavaScript conferindo que o caminho funciona.
    #[serde(default)]
    pronto: bool,
    #[serde(default)]
    a: usize,
    /// `None` é até o fim.
    #[serde(default)]
    b: Option<usize>,
    #[serde(default)]
    s: String,
    /// O tamanho que o campo tinha antes (confere que os dois lados estão no mesmo texto).
    #[serde(default)]
    n: Option<usize>,
    /// Último pedaço: o texto está inteiro.
    #[serde(default)]
    f: bool,
    /// Só conferência (com `n`): o resumo do texto que o campo tem.
    #[serde(default)]
    resumo: Option<u32>,
}

/// FNV-1a das unidades UTF-16: a mesma conta do `texto.js`.
fn resumo(texto: &str) -> u32 {
    texto.encode_utf16().fold(0x811c_9dc5, |h, u| {
        (h ^ u32::from(u)).wrapping_mul(0x0100_0193)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recebido {
    Pronto,
    /// Aplicado, mas ainda falta pedaço: nada disto vai para o rascunho.
    Parcial,
    /// Aplicado e completo.
    Completo,
    /// A conferência bateu: o texto daqui é o do campo.
    Confere,
    /// Não bate com o que há aqui: o JavaScript manda o texto inteiro de novo.
    Recusado,
}

#[derive(Debug, Clone, Default)]
pub struct Espelho {
    texto: String,
}

/// O `value` de um `<textarea>` só tem `\n`.
fn como_no_campo(texto: &str) -> String {
    texto.replace("\r\n", "\n").replace('\r', "\n")
}

/// O byte da posição UTF-16 `unidade`; `None` além do fim ou no meio de um par substituto.
fn byte_exato(texto: &str, unidade: usize) -> Option<usize> {
    let mut visto = 0;
    for (byte, c) in texto.char_indices() {
        if visto >= unidade {
            return (visto == unidade).then_some(byte);
        }
        visto += c.len_utf16();
    }
    (visto == unidade).then_some(texto.len())
}

impl Espelho {
    pub fn novo(texto: &str) -> Self {
        Self {
            texto: como_no_campo(texto),
        }
    }

    pub fn texto(&self) -> &str {
        &self.texto
    }

    /// O campo inteiro chegou pelo caminho comum do Dioxus.
    pub fn trocar_tudo(&mut self, texto: &str) {
        self.texto = como_no_campo(texto);
    }

    pub fn receber(&mut self, mensagem: &str) -> Recebido {
        let Ok(p) = serde_json::from_str::<Parte>(mensagem) else {
            return Recebido::Recusado;
        };
        if p.pronto {
            return Recebido::Pronto;
        }
        if p.n.is_some_and(|n| n != self.texto.encode_utf16().count()) {
            return Recebido::Recusado;
        }
        if let Some(r) = p.resumo {
            return if r == resumo(&self.texto) {
                Recebido::Confere
            } else {
                Recebido::Recusado
            };
        }
        let Some(a) = byte_exato(&self.texto, p.a) else {
            return Recebido::Recusado;
        };
        let b = match p.b {
            Some(b) => byte_exato(&self.texto, b),
            None => Some(self.texto.len()),
        };
        match b {
            Some(b) if a <= b => self.texto.replace_range(a..b, &p.s),
            _ => return Recebido::Recusado,
        }
        if p.f {
            Recebido::Completo
        } else {
            Recebido::Parcial
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::{Value, json};

    fn manda(e: &mut Espelho, v: Value) -> Recebido {
        e.receber(&v.to_string())
    }

    /// Os mesmos casos que o `android/testes/js.mjs` confere contra o `texto.js`.
    #[test]
    fn os_pedacos_do_javascript_dao_o_texto_dele() {
        let casos: Vec<Value> = serde_json::from_str(include_str!("casos_espelho.json")).unwrap();
        assert!(casos.len() >= 10);
        for caso in casos {
            let antes = caso["antes"].as_str().unwrap();
            let depois = caso["depois"].as_str().unwrap();
            let mut e = Espelho::novo(antes);
            let partes = caso["partes"].as_array().unwrap();
            for (i, p) in partes.iter().enumerate() {
                let esperado = if i + 1 == partes.len() {
                    Recebido::Completo
                } else {
                    Recebido::Parcial
                };
                assert_eq!(manda(&mut e, p.clone()), esperado, "{antes:?} {p}");
            }
            assert_eq!(e.texto(), depois, "de {antes:?}");
            // O resumo calculado pelo JavaScript bate com o daqui.
            let n = depois.encode_utf16().count();
            assert_eq!(
                manda(&mut e, json!({"resumo": caso["resumo"], "n": n})),
                Recebido::Confere,
                "de {antes:?}"
            );
        }
    }

    #[test]
    fn a_conferencia_pega_texto_diferente_do_mesmo_tamanho() {
        let mut e = Espelho::novo("abcd 🦀");
        // FNV-1a de "a", conferido à parte.
        assert_eq!(resumo("a"), 0xe40c_292c);
        let certo = resumo("abcd 🦀");
        assert_eq!(
            manda(&mut e, json!({"resumo": certo, "n": 7})),
            Recebido::Confere
        );
        for errado in [
            json!({"resumo": resumo("abce 🦀"), "n": 7}),
            json!({"resumo": certo, "n": 6}),
        ] {
            assert_eq!(manda(&mut e, errado), Recebido::Recusado);
        }
        assert_eq!(e.texto(), "abcd 🦀");
    }

    #[test]
    fn nota_grande_de_varios_tamanhos_ate_o_limite() {
        let linha = "coração 🦀 ação — linha de teste\n";
        for kb in [100, 130, 500, 2048] {
            let base = linha.repeat(kb * 1024 / linha.len());
            let mut e = Espelho::novo(&base);
            let n = base.encode_utf16().count();
            // Digita no fim, no começo e apaga um emoji.
            assert_eq!(
                manda(
                    &mut e,
                    json!({"a": n, "b": n, "s": "é🦀", "n": n, "f": true})
                ),
                Recebido::Completo
            );
            assert_eq!(
                manda(
                    &mut e,
                    json!({"a": 0, "b": 0, "s": "X", "n": n + 3, "f": true})
                ),
                Recebido::Completo
            );
            assert_eq!(e.texto(), format!("X{base}é🦀"));
            assert_eq!(
                manda(&mut e, json!({"a": n + 2, "b": n + 4, "s": "", "f": true})),
                Recebido::Completo
            );
            assert_eq!(e.texto(), format!("X{base}é"));
            // O texto inteiro de novo, em pedaços.
            assert_eq!(
                manda(&mut e, json!({"a": 0, "b": null, "s": "um ", "f": false})),
                Recebido::Parcial
            );
            assert_eq!(
                manda(&mut e, json!({"a": 3, "b": 3, "s": "dois", "f": true})),
                Recebido::Completo
            );
            assert_eq!(e.texto(), "um dois");
        }
    }

    #[test]
    fn o_que_nao_bate_e_recusado_sem_mexer() {
        let mut e = Espelho::novo("a🦀b");
        for ruim in [
            json!({"a": 0, "b": 0, "s": "x", "n": 9, "f": true}),
            json!({"a": 2, "b": 2, "s": "x", "f": true}),
            json!({"a": 3, "b": 1, "s": "x", "f": true}),
            json!({"a": 0, "b": 99, "s": "x", "f": true}),
        ] {
            assert_eq!(manda(&mut e, ruim.clone()), Recebido::Recusado, "{ruim}");
            assert_eq!(e.texto(), "a🦀b");
        }
        assert_eq!(e.receber("não é json"), Recebido::Recusado);
        assert_eq!(manda(&mut e, json!({"pronto": true})), Recebido::Pronto);
    }

    #[test]
    fn crlf_vira_lf_como_no_campo() {
        assert_eq!(Espelho::novo("a\r\nb\rc").texto(), "a\nb\nc");
    }
}
