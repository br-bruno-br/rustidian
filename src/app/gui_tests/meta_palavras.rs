//! Meta de palavras por dia na barra de status (item 12): a contagem é do cofre inteiro, soma as
//! notas editadas e some com a meta desligada. A virada do dia é coberta pelos testes de unidade
//! de `word_goal.rs`, que recebem o dia por parâmetro; aqui o dia é o de hoje.

use super::*;

#[test]
fn com_a_meta_desligada_nada_aparece_e_nada_e_calculado() {
    let mut session = Session::open();
    session.open_note("Alpha");
    session.command("Source editing");
    session.settle();
    session.key(CTRL, egui::Key::End);
    session.type_text(" uma duas três quatro");
    assert!(
        !session.has_label("Hoje:"),
        "com a meta em 0 a barra não mostra a meta"
    );
    assert_eq!(session.app().editor_preferences.word_goal, 0);
    assert_eq!(
        session.app().editor_preferences.word_goal_day,
        crate::word_goal::Dia::default(),
        "com a meta desligada nenhuma nota é contada"
    );
}

#[test]
fn a_meta_do_dia_soma_as_palavras_de_todas_as_notas() {
    let mut session = Session::open();
    session.app_mut().editor_preferences.word_goal = 10;
    session.open_note("Alpha");
    session.command("Source editing");
    session.settle();
    // A Alpha tem 9 palavras ao abrir; a base é essa, então só o que se digita entra no total.
    session.key(CTRL, egui::Key::End);
    session.type_text(" uma duas três quatro");
    assert!(
        session.has_label("Hoje: 4 de 10"),
        "quatro palavras escritas hoje: a barra mostra 4 de 10"
    );
    session.type_text(" cinco seis sete oito nove dez");
    assert!(
        session.has_label("Hoje: 10 de 10 · Meta atingida"),
        "dez palavras fecham a meta e a barra diz que foi atingida"
    );

    // Outra nota: a contagem continua no mesmo total, não recomeça.
    session.open_note("Second");
    session.command("Source editing");
    session.settle();
    assert!(
        session.has_label("Hoje: 10 de 10"),
        "abrir outra nota não mexe no total de hoje"
    );
    session.key(CTRL, egui::Key::End);
    session.type_text(" onze doze");
    assert!(
        session.has_label("Hoje: 12 de 10 · Meta atingida"),
        "palavras da outra nota somam no mesmo total"
    );
}

/// Fecha o app e abre outro no mesmo cofre, como quem fecha e abre o programa (o mesmo jeito de
/// `recentes.rs`, que ainda não está nesta branch).
fn reabrir_o_app(session: Session) -> Session {
    let Session { folder, harness } = session;
    drop(harness);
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
fn a_meta_e_a_contagem_do_dia_sobrevivem_a_reabrir_o_app() {
    let mut session = Session::open();
    session.app_mut().editor_preferences.word_goal = 10;
    session.open_note("Alpha");
    session.command("Source editing");
    session.settle();
    session.key(CTRL, egui::Key::End);
    session.type_text(" uma duas três quatro");
    // A nota vai para o disco antes de fechar, como faz o salvamento automático.
    session.key(CTRL, egui::Key::S);
    assert!(session.has_label("Hoje: 4 de 10"));
    // Fechar grava a sessão do cofre, que leva as preferências e as contagens de hoje.
    session.app_mut().persist_session();

    let mut session = reabrir_o_app(session);
    session.settle();
    assert_eq!(
        session.app().editor_preferences.word_goal,
        10,
        "a meta volta depois de reabrir"
    );
    assert!(
        session.has_label("Hoje: 4 de 10"),
        "a barra continua com as 4 palavras de hoje depois de reabrir"
    );
    // Depois de reabrir, a contagem segue do mesmo total, não recomeça da nota.
    assert!(
        session.active_text().contains("quatro"),
        "o texto salvo volta ao reabrir"
    );
    session.command("Source editing");
    session.settle();
    session.key(CTRL, egui::Key::End);
    session.type_text(" cinco seis");
    assert!(
        session.has_label("Hoje: 6 de 10"),
        "continua contando depois de reabrir"
    );
}

/// Grava as quatro capturas da barra de status (meta em andamento e atingida, claro e escuro) em
/// `RUSTIDIAN_PRINTS_DIR`, para conferir com os próprios olhos se a barra continua alinhada.
#[test]
#[ignore = "UX: grava as capturas da meta; precisa de RUSTIDIAN_PRINTS_DIR"]
fn capturas_da_meta_de_palavras() {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    );
    std::fs::create_dir_all(&dir).expect("pasta das capturas");
    for dark in [false, true] {
        let rotulo = if dark { "escuro" } else { "claro" };
        let mut session = Session::open();
        let ctx = session.app().ctx.clone();
        let appearance = crate::theme::Appearance::from_dark(dark);
        session.app_mut().appearance = appearance;
        crate::theme::apply_appearance(&ctx, appearance);
        session.app_mut().dark = dark;
        session.app_mut().editor_preferences.word_goal = 10;
        session.open_note("Alpha");
        session.command("Source editing");
        session.settle();
        session.key(CTRL, egui::Key::End);
        session.type_text(" uma duas três quatro");
        gravar_captura(
            &mut session,
            &dir.join(format!("meta-palavras-andamento-{rotulo}.png")),
        );
        session.type_text(" cinco seis sete oito nove dez");
        gravar_captura(
            &mut session,
            &dir.join(format!("meta-palavras-atingida-{rotulo}.png")),
        );
    }
}

/// Duas renderizações, como em `prints.rs`: a primeira põe no atlas as letras recém-aparecidas.
fn gravar_captura(session: &mut Session, arquivo: &std::path::Path) {
    session.settle();
    let _ = session.harness.render();
    session.settle();
    let image = session.harness.render().expect("renderização com wgpu");
    image.save(arquivo).expect("gravar o PNG");
    eprintln!("gravado: {}", arquivo.display());
}
