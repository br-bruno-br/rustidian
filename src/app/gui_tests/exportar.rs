//! Conceitos, item 20: exportar a nota ativa em HTML. O comando da paleta grava um arquivo só,
//! autocontido, no caminho que o dono escolheu (aqui injetado, sem diálogo do sistema) e avisa
//! "Exportado: <caminho>"; erro de escrita aparece como erro; nada vai para dentro do cofre.
//! O PDF depende do Edge e tem os testes dele em `export` (montagem da linha de comando e a
//! escolha do executável) e um `#[ignore]` que gera o PDF de verdade.

use super::*;
use egui_kittest::Harness;

const COMANDO: &str = "Exportar nota como HTML";
const COMANDO_PDF: &str = "Exportar nota como PDF";

const COMPRAS: &str = "---\ntags: [segredo-do-front-matter]\n---\n# Compras\n\n| Item | Qtd |\n|---|---|\n| Pão | 2 |\n\n- [x] feito\n- [ ] falta\n\nVeja [[Second|a outra nota]] e ![[foto.png]].\n\n```rust\nlet a = 1 < 2;\n```\n";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfalso";

fn cofre() -> Session {
    isolate_user_state();
    let folder = tempfile::tempdir().expect("cofre temporário");
    for (name, bytes) in [
        ("Home.md", HOME.as_bytes()),
        ("Second.md", SECOND.as_bytes()),
        ("Compras.md", COMPRAS.as_bytes()),
        ("foto.png", PNG),
    ] {
        std::fs::write(folder.path().join(name), bytes).expect("arquivo do cofre");
    }
    let root = folder.path().to_path_buf();
    let harness = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
    let mut session = Session { folder, harness };
    session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
    session
}

#[test]
fn o_comando_grava_o_html_da_nota_e_avisa() {
    let mut session = cofre();
    session.open_note("Compras");
    let saida = tempfile::tempdir().expect("pasta de saída");
    let destino = saida.path().join("Compras.html");
    session.app_mut().export.forced_output = Some(destino.clone());

    session.command(COMANDO);
    session.wait_for(|app| app.status.starts_with("Exportado:"));

    let aviso = session.app().status.clone();
    assert_eq!(aviso, format!("Exportado: {}", destino.display()));
    let html = std::fs::read_to_string(&destino).expect("o HTML foi gravado");
    assert!(html.contains("<title>Compras</title>"), "{html}");
    assert!(html.contains("<h1>Compras</h1>"), "{html}");
    assert!(html.contains("<table>"), "{html}");
    assert!(html.contains("<td>Pão</td>"), "{html}");
    assert!(html.contains("disabled checked> feito"), "{html}");
    assert!(html.contains("disabled> falta"), "{html}");
    assert!(html.contains("a outra nota"), "{html}");
    assert!(!html.contains("[["), "{html}");
    assert!(
        html.contains("data:image/png;base64,"),
        "a foto vai embutida"
    );
    assert!(
        html.contains("class=\"language-rust\">let a = 1 &lt; 2;"),
        "{html}"
    );
    assert!(
        !html.contains("segredo-do-front-matter"),
        "o front matter some"
    );
    assert!(session.app().error.is_none());
    // Nada foi gravado dentro do cofre além do que já havia.
    let mut no_cofre: Vec<String> = std::fs::read_dir(session.folder.path())
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".html"))
        .collect();
    no_cofre.sort();
    assert!(no_cofre.is_empty(), "nenhum HTML no cofre: {no_cofre:?}");
}

#[test]
fn exporta_o_que_esta_na_aba_mesmo_sem_salvar() {
    let mut session = cofre();
    session.open_note("Compras");
    session.app_mut().tabs[0]
        .document
        .text
        .push_str("\nescrito-agora-na-aba\n");
    let saida = tempfile::tempdir().expect("pasta de saída");
    let destino = saida.path().join("sem-extensao");
    session.app_mut().export.forced_output = Some(destino);

    session.command(COMANDO);
    session.wait_for(|app| app.status.starts_with("Exportado:"));

    let html = std::fs::read_to_string(saida.path().join("sem-extensao.html"))
        .expect("a extensão .html entra sozinha");
    assert!(html.contains("escrito-agora-na-aba"), "{html}");
}

#[test]
fn erro_de_escrita_aparece_como_erro() {
    let mut session = cofre();
    session.open_note("Compras");
    let saida = tempfile::tempdir().expect("pasta de saída");
    let destino = saida.path().join("nao-existe").join("Compras.html");
    session.app_mut().export.forced_output = Some(destino);

    session.command(COMANDO);
    session.wait_for(|app| app.error.is_some());

    let erro = session.app().error.clone().unwrap();
    assert!(erro.starts_with("Não foi possível gravar"), "{erro}");
    assert!(!session.app().status.starts_with("Exportado:"));
}

#[test]
fn os_dois_comandos_estao_na_paleta_so_numa_nota_markdown() {
    let mut session = cofre();
    session.open_note("Compras");
    assert!(session.app().export_available());
    for comando in [COMANDO, COMANDO_PDF] {
        session.key(CTRL, egui::Key::P);
        session.type_text(comando);
        assert!(session.has_label(comando), "{comando} não está na paleta");
        session.key(egui::Modifiers::NONE, egui::Key::Escape);
    }
    // Uma aba em branco não tem o que exportar.
    session.key(CTRL, egui::Key::T);
    session.settle();
    assert!(!session.app().export_available());
}
