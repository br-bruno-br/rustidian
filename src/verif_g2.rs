//! Testes adversariais do verificador da frente G2.

use crate::{editor::Markdown, vault::Vault};
use std::path::Path;

#[test]
fn verif_fold_igual_ao_to_lowercase_nos_casos_dificeis() {
    let textos = [
        "İ",
        "xİy",
        "ẞ STRASSE",
        "ΟΔΟΣ. ΟΔΟΣ Σ Σα aΣ aΣ'b",
        "\u{212A}\u{212B}\u{2126}",
        "ﬁ ﬂ ﬀ Ǆ ǅ Ⅻ",
        "A\u{0301}C\u{0327}A\u{0303}O",
        "😀 É 👨‍👩‍👧 Z",
        "abc\u{10400}DEF",
    ];
    for texto in textos {
        assert_eq!(
            crate::fold::lowercase(texto),
            texto.to_lowercase(),
            "{texto:?}"
        );
        for agulha in [
            "i", "k", "å", "ω", "ss", "ß", "fi", "σ", "ς", "a\u{301}", "é", "z", "def",
        ] {
            assert_eq!(
                crate::fold::contains(texto, agulha),
                texto.to_lowercase().contains(agulha),
                "{texto:?} {agulha:?}"
            );
        }
    }
}

/// `Markdown::parse` compara, sob `cfg(test)`, o código achado por ele com o de `code_ranges`.
#[test]
fn verif_o_codigo_do_parse_e_o_de_code_ranges_em_texto_aleatorio() {
    const PECAS: [&str; 34] = [
        "[[", "]]", "`", "``", "```", "~~~", "\n", "\n\n", "    ", "  ", "\t", "> ", "- ", "1. ",
        "$", "$$", "\\", "|", "---", "<div>", "<!--", "-->", "x", " ", "[", "]", "(", ")", "*",
        "# ", ":", "~~", "|---|", "[!note]",
    ];
    let mut rng = fastrand::Rng::with_seed(5218);
    for _ in 0..300_000 {
        let mut texto = String::new();
        for _ in 0..rng.usize(..18) {
            texto.push_str(PECAS[rng.usize(..PECAS.len())]);
        }
        texto.push_str("[[a]]");
        if texto.contains("[^") {
            continue;
        }
        let _ = Markdown::parse(&texto);
    }
}

#[test]
fn verif_atalhos_de_tag_e_de_link_no_cofre() {
    let pasta = tempfile::tempdir().unwrap();
    let grava = |nome: &str, texto: &str| std::fs::write(pasta.path().join(nome), texto).unwrap();
    grava("a b.md", "alvo\n");
    grava("angulo.md", "[x](<a b.md>)\n");
    grava("rotulo.md", "[x][1]\n\n[1]: a%20b.md\n");
    grava("colapsado.md", "[a b][]\n\n[a b]: <a b.md>\n");
    grava("atalho.md", "[a b]\n\n[a b]:\n  a%20b.md\n");
    grava("tags.md", "---\ntags: [frente, ação]\n---\n\ntexto\n");
    grava("corpo.md", "com #ação e #\u{a0}nada\n");
    let cofre = Vault::open_with_photo(pasta.path(), crate::index_photo::IndexPhoto::Off).unwrap();
    let mut origens: Vec<String> = cofre
        .backlinks(Path::new("a b.md"))
        .iter()
        .map(|nota| nota.path.display().to_string())
        .collect();
    origens.sort();
    assert_eq!(
        origens,
        ["angulo.md", "atalho.md", "colapsado.md", "rotulo.md"]
    );
    let tags = |nome: &str| cofre.note(Path::new(nome)).unwrap().tags.clone();
    assert_eq!(tags("corpo.md"), ["ação"]);
    assert_eq!(tags("tags.md").len(), 2, "{:?}", tags("tags.md"));
}

#[test]
fn verif_arquivo_apagado_durante_a_abertura() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let pasta = tempfile::tempdir().unwrap();
    for i in 0..400 {
        std::fs::write(pasta.path().join(format!("N{i:04}.md")), format!("n{i}\n")).unwrap();
    }
    let alvo = pasta.path().join("N0399.md");
    let perguntas = AtomicUsize::new(0);
    let cofre = Vault::open_cancellable(pasta.path(), || {
        // Depois da caminhada (uma pergunta por entrada), já na leitura.
        if perguntas.fetch_add(1, Ordering::Relaxed) == 401 {
            let _ = std::fs::remove_file(&alvo);
        }
        false
    })
    .unwrap();
    let faltou = usize::from(!cofre.notes.iter().any(|n| n.path == Path::new("N0399.md")));
    assert_eq!(cofre.notes.len(), 400 - faltou);
    assert_eq!(cofre.warnings.len(), faltou, "{:?}", cofre.warnings);
    for (i, nota) in cofre.notes.iter().enumerate() {
        assert_eq!(nota.text, format!("n{i}\n"));
    }
}
