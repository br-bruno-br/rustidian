//! Captura rápida (item 22) na tela, sem atalho real: o aperto do atalho entra pelo canal que o
//! Windows usaria (`Capture::sender`), e o harness do `egui_kittest` mostra a janelinha como
//! janela embutida (um viewport nativo só existe com eframe de verdade).
//!
//! Capturas (`#[ignore]`): `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian ux_captura
//! -- --ignored`, gravam `<pasta>/conceitos/captura-{claro,escuro}.png`.

use super::*;
use crate::quick_capture_ui::Capture;
use egui_kittest::Harness;
use rustidian::quick_capture::{DEFAULT_SHORTCUT, Destination, Shortcut};
use std::{fs, path::PathBuf};

const DIARIO: &str = r#"{"folder":"Diario","format":"YYYY-MM-DD"}"#;
const NONE: egui::Modifiers = egui::Modifiers::NONE;

/// Abre um cofre com estes arquivos, do mesmo jeito que `Session::open` abre o cofre padrão.
fn abre_cofre(arquivos: &[(&str, &str)]) -> Session {
    isolate_user_state();
    let folder = tempfile::tempdir().expect("cofre temporário");
    for (name, text) in arquivos {
        let path = folder.path().join(name);
        fs::create_dir_all(path.parent().expect("pasta da nota")).expect("pasta do cofre");
        fs::write(path, text).expect("nota do cofre");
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

fn hoje() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// O caminho da diária de hoje, relativo ao cofre.
fn diaria() -> String {
    format!("Diario/{}.md", hoje())
}

/// Cofre com as notas diárias configuradas (pasta `Diario`), sem a diária de hoje ainda.
fn cofre_com_diaria() -> Session {
    abre_cofre(&[
        (".obsidian/daily-notes.json", DIARIO),
        ("Home.md", "# Início\n"),
    ])
}

fn liga(session: &mut Session) {
    session.app_mut().editor_preferences.quick_capture = true;
    session.settle();
}

/// O que o Windows faz ao apertar o atalho: um aviso no canal.
fn aperta_o_atalho(session: &mut Session) {
    session
        .app()
        .capture
        .sender()
        .send(())
        .expect("o canal da captura");
    session.settle();
}

fn le(session: &Session, nome: &str) -> String {
    fs::read_to_string(session.path(nome)).unwrap_or_else(|_| panic!("{nome} não foi gravada"))
}

/// A linha `- HH:MM <texto>` com a hora no formato certo: devolve o texto depois da hora.
fn depois_da_hora(linha: &str) -> &str {
    let resto = linha.strip_prefix("- ").expect("item de lista");
    let (hora, texto) = resto.split_once(' ').expect("hora e texto");
    let bytes = hora.as_bytes();
    assert!(
        hora.len() == 5
            && bytes[2] == b':'
            && hora
                .chars()
                .enumerate()
                .all(|(i, c)| i == 2 || c.is_ascii_digit()),
        "hora HH:MM, não {hora:?}"
    );
    texto
}

fn campo_com_foco(session: &Session) -> bool {
    session
        .app()
        .ctx
        .memory(|memory| memory.has_focus(Capture::field_id()))
}

#[test]
fn a_captura_vem_desligada_e_o_aperto_do_atalho_e_ignorado() {
    let mut session = cofre_com_diaria();
    assert!(
        !session.app().editor_preferences.quick_capture,
        "desligada por padrão"
    );
    assert_eq!(
        session.app().editor_preferences.quick_capture_shortcut,
        DEFAULT_SHORTCUT
    );
    assert_eq!(
        session.app().editor_preferences.quick_capture_destination,
        Destination::Daily
    );
    aperta_o_atalho(&mut session);
    assert!(
        !session.app().capture.is_open(),
        "com a opção desligada o evento não abre nada"
    );
    assert!(session.app().capture.registered().is_none());
}

#[test]
fn ligar_e_desligar_registra_e_libera_o_atalho_na_hora() {
    let mut session = cofre_com_diaria();
    liga(&mut session);
    assert_eq!(
        session.app().capture.registered(),
        Some(Shortcut::parse(DEFAULT_SHORTCUT).unwrap())
    );
    session.app_mut().editor_preferences.quick_capture_shortcut = "Ctrl+Alt+K".into();
    session.settle();
    assert_eq!(
        session.app().capture.registered(),
        Shortcut::parse("Ctrl+Alt+K").ok(),
        "trocar o atalho registra o novo"
    );
    session.app_mut().editor_preferences.quick_capture_shortcut = "Ctrl+".into();
    session.settle();
    assert!(
        session.app().capture.registered().is_none(),
        "um atalho inválido não fica registrado"
    );
    session.app_mut().editor_preferences.quick_capture_shortcut = DEFAULT_SHORTCUT.into();
    session.settle();
    assert!(session.app().capture.registered().is_some());
    session.app_mut().editor_preferences.quick_capture = false;
    session.settle();
    assert!(
        session.app().capture.registered().is_none(),
        "desligar libera o atalho"
    );
}

#[test]
fn o_atalho_abre_a_janelinha_com_o_foco_no_campo() {
    let mut session = cofre_com_diaria();
    liga(&mut session);
    aperta_o_atalho(&mut session);
    assert!(session.app().capture.is_open());
    assert!(session.has_label("Captura rápida"), "a janelinha aparece");
    assert!(campo_com_foco(&session), "o campo já nasce com o foco");
}

#[test]
fn digitar_e_enter_grava_na_diaria_de_hoje_e_avisa() {
    let mut session = cofre_com_diaria();
    liga(&mut session);
    aperta_o_atalho(&mut session);
    session.type_text("ideia boa");
    session.key(NONE, egui::Key::Enter);
    assert!(!session.app().capture.is_open(), "Enter fecha a janelinha");
    let nota = le(&session, &diaria());
    let linhas: Vec<&str> = nota.lines().collect();
    assert_eq!(linhas.len(), 1, "diária nova só com o item: {nota:?}");
    assert_eq!(depois_da_hora(linhas[0]), "ideia boa");
    assert!(
        session
            .app()
            .status
            .contains(&format!("Anotado em {}", hoje())),
        "aviso discreto: {:?}",
        session.app().status
    );
}

#[test]
fn shift_enter_quebra_a_linha_e_as_seguintes_ficam_recuadas() {
    let mut session = cofre_com_diaria();
    liga(&mut session);
    aperta_o_atalho(&mut session);
    session.type_text("primeira");
    session.key(egui::Modifiers::SHIFT, egui::Key::Enter);
    assert!(session.app().capture.is_open(), "Shift+Enter não grava");
    session.type_text("segunda");
    session.key(NONE, egui::Key::Enter);
    let nota = le(&session, &diaria());
    let linhas: Vec<&str> = nota.lines().collect();
    assert_eq!(linhas.len(), 2, "{nota:?}");
    assert_eq!(depois_da_hora(linhas[0]), "primeira");
    assert_eq!(linhas[1], "  segunda");
}

#[test]
fn esc_fecha_sem_gravar() {
    let mut session = cofre_com_diaria();
    liga(&mut session);
    aperta_o_atalho(&mut session);
    session.type_text("não vale");
    session.key(NONE, egui::Key::Escape);
    assert!(!session.app().capture.is_open());
    assert!(
        !session.path(&diaria()).exists(),
        "Esc não cria nem grava nota nenhuma"
    );
    // Abrir de novo traz o campo vazio.
    aperta_o_atalho(&mut session);
    session.key(NONE, egui::Key::Enter);
    assert!(
        !session.path(&diaria()).exists(),
        "Enter sem texto não grava"
    );
}

#[test]
fn com_a_diaria_aberta_numa_aba_o_texto_entra_pela_aba_e_ctrl_z_desfaz() {
    let nome = diaria();
    let mut session = abre_cofre(&[
        (".obsidian/daily-notes.json", DIARIO),
        (&nome, "# Hoje\n"),
        ("Home.md", "# Início\n"),
    ]);
    session.open_note(&hoje());
    session.command("Source editing");
    session.settle();
    liga(&mut session);
    aperta_o_atalho(&mut session);
    session.type_text("pela aba");
    session.key(NONE, egui::Key::Enter);
    let texto = session.active_text();
    let linhas: Vec<&str> = texto.lines().collect();
    assert_eq!(linhas[0], "# Hoje", "{texto:?}");
    assert_eq!(depois_da_hora(linhas[1]), "pela aba");
    assert_eq!(session.app().tabs.len(), 1, "a nota segue na mesma aba");
    assert_eq!(le(&session, &nome), texto, "a aba também foi gravada");
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), "# Hoje\n", "Ctrl+Z desfaz a captura");
}

#[test]
fn sem_diarias_configuradas_vai_para_a_inbox_e_diz_isso() {
    let mut session = abre_cofre(&[("Home.md", "# Início\n")]);
    liga(&mut session);
    aperta_o_atalho(&mut session);
    session.type_text("solta");
    session.key(NONE, egui::Key::Enter);
    let linhas = le(&session, "Inbox.md");
    assert_eq!(depois_da_hora(linhas.trim_end()), "solta");
    let status = &session.app().status;
    assert!(
        status.contains("Inbox") && status.contains("diárias não estão configuradas"),
        "o aviso diz a troca: {status:?}"
    );
}

#[test]
fn destino_inbox_acrescenta_e_preserva_o_crlf() {
    let mut session = abre_cofre(&[
        (".obsidian/daily-notes.json", DIARIO),
        ("Inbox.md", "# Inbox\r\n- velho\r\n"),
        ("Home.md", "# Início\n"),
    ]);
    session
        .app_mut()
        .editor_preferences
        .quick_capture_destination = Destination::Inbox;
    liga(&mut session);
    aperta_o_atalho(&mut session);
    session.type_text("novo");
    session.key(egui::Modifiers::SHIFT, egui::Key::Enter);
    session.type_text("continua");
    session.key(NONE, egui::Key::Enter);
    let nota = le(&session, "Inbox.md");
    assert!(nota.starts_with("# Inbox\r\n- velho\r\n- "), "{nota:?}");
    assert!(nota.ends_with("novo\r\n  continua\r\n"), "{nota:?}");
    assert_eq!(
        nota.matches('\n').count(),
        nota.matches("\r\n").count(),
        "nenhuma quebra solta: {nota:?}"
    );
    assert!(
        !session.path(&diaria()).exists(),
        "a diária não foi criada: o destino era a Inbox"
    );
    assert!(session.app().status.contains("Inbox"));
}

#[test]
fn a_opcao_esta_nas_configuracoes_do_editor() {
    let mut session = cofre_com_diaria();
    session.key(CTRL, egui::Key::Comma);
    session.click_label("Editor");
    assert!(session.has_label("Captura rápida"), "a opção aparece");
    assert!(session.has_label("Atalho da captura"));
    assert!(session.has_label("Destino da captura"));
}

// ------------------------------------------------------------------------------ capturas

fn tema(session: &mut Session, dark: bool) {
    let ctx = session.app().ctx.clone();
    let appearance = crate::theme::Appearance::from_dark(dark);
    session.app_mut().appearance = appearance;
    crate::theme::apply_appearance(&ctx, appearance);
    session.app_mut().dark = dark;
    session.settle();
}

/// Grava a janelinha, clara e escura, em `<RUSTIDIAN_PRINTS_DIR>/conceitos/`. O harness mostra a
/// janelinha embutida na tela do app (não há viewport nativo); a captura recorta o retângulo dela.
#[test]
#[ignore = "UX: grava as capturas da captura rápida; precisa de RUSTIDIAN_PRINTS_DIR"]
fn ux_captura() {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    )
    .join("conceitos");
    fs::create_dir_all(&dir).expect("pasta das capturas");
    for (dark, nome) in [(false, "captura-claro"), (true, "captura-escuro")] {
        let mut session = cofre_com_diaria();
        tema(&mut session, dark);
        liga(&mut session);
        aperta_o_atalho(&mut session);
        session.type_text("Ligar para o fornecedor das caixas");
        session.key(egui::Modifiers::SHIFT, egui::Key::Enter);
        session.type_text("confirmar a entrega de quinta");
        session.settle();
        let _ = session.harness.render();
        session.settle();
        let image = session.harness.render().expect("renderização com wgpu");
        let rect = session
            .app()
            .capture
            .window_rect()
            .expect("o retângulo da janelinha");
        let ppp = session.app().ctx.pixels_per_point();
        let margem = 24.0;
        let x = ((rect.min.x - margem) * ppp).max(0.0) as u32;
        let y = ((rect.min.y - margem) * ppp).max(0.0) as u32;
        let w = (((rect.width() + 2.0 * margem) * ppp) as u32).min(image.width() - x);
        let h = (((rect.height() + 2.0 * margem) * ppp) as u32).min(image.height() - y);
        let recorte = image::imageops::crop_imm(&image, x, y, w, h).to_image();
        let arquivo = dir.join(format!("{nome}.png"));
        recorte.save(&arquivo).expect("gravar o PNG");
        eprintln!("gravado: {}", arquivo.display());
    }
}
