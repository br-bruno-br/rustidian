//! U27B G1: selecionar a tabela inteira, ir ao título anterior e seguinte, nota de abertura e
//! renomear em segundo plano. O corte do nome longo tem o teste dele em `file_tree`.

use super::*;

const TABELA: &str = "| a | b |\n| - | - |\n| um | dois |";

fn ler(session: &Session, nome: &str) -> String {
    std::fs::read_to_string(session.path(nome)).unwrap()
}

/// Botão direito de verdade em `pos`: move, aperta e solta, um evento por quadro.
fn botao_direito(session: &mut Session, pos: egui::Pos2) {
    session.harness.event(egui::Event::PointerMoved(pos));
    session.harness.step();
    for pressed in [true, false] {
        session.harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        session.harness.step();
    }
    session.settle();
}

#[test]
fn o_menu_da_tabela_seleciona_o_texto_da_tabela_inteira() {
    let nota = format!("Antes\n\n{TABELA}\n\nDepois\n");
    let mut session = Session::open_with(&[("Tabela.md", nota.as_bytes())]);
    session.edit("Tabela", "Live preview");
    let celula = session
        .harness
        .query_all_by_value("um")
        .next()
        .expect("a tabela desenhada")
        .rect();
    botao_direito(&mut session, celula.center());
    session.click_label("Selecionar tabela inteira");
    session.settle();

    let app = session.app();
    let range = app
        .editor
        .selected_chars(&app.tabs[app.active])
        .expect("uma seleção no editor da nota");
    let escolhido: String = nota
        .chars()
        .skip(range.start)
        .take(range.end - range.start)
        .collect();
    assert_eq!(escolhido, TABELA);
}

#[test]
fn os_comandos_de_titulo_pulam_o_bloco_de_codigo() {
    let nota = "# Um\n\ntexto\n\n```\n# nao\n```\n\n## Dois\n\nfim\n";
    let mut session = Session::open_with(&[("Titulos.md", nota.as_bytes())]);
    session.edit("Titulos", "Source editing");
    // A gravação automática escreveria "salvo" por cima do aviso conferido no fim.
    session.app_mut().autosave_enabled = false;

    session.command("Go to previous heading");
    session.command("Go to previous heading");
    session.type_text("Y");
    assert_eq!(session.active_text(), nota.replacen("# Um", "Y# Um", 1));

    session.key(CTRL, egui::Key::Home);
    session.command("Go to next heading");
    session.type_text("X");
    assert!(
        session.active_text().contains("\nX## Dois\n"),
        "{}",
        session.active_text()
    );

    session.command("Go to next heading");
    assert_eq!(session.app().status, "Não há título seguinte");
}

/// Grava a sessão e abre o mesmo cofre de novo.
fn reabrir(session: &mut Session) {
    let root = session.app().vault.as_ref().expect("cofre").root.clone();
    session.app_mut().load_vault(&root);
    session.wait_for(|app| app.loading_root.is_none());
    session.settle();
}

fn ativa(session: &Session) -> PathBuf {
    let app = session.app();
    app.tabs[app.active].document.path.clone()
}

#[test]
fn a_nota_de_abertura_fica_na_frente_e_a_que_nao_existe_avisa() {
    let mut session = Session::open_with(&[("Pasta/Inicial.md", b"inicio\n")]);
    session.open_note("Second");
    session.app_mut().editor_preferences.startup_note = Some("Pasta/Inicial".to_owned());
    reabrir(&mut session);
    assert_eq!(ativa(&session), PathBuf::from("Pasta/Inicial.md"));
    assert!(
        session
            .app()
            .tabs
            .iter()
            .any(|tab| tab.document.path == std::path::Path::new("Second.md")),
        "a aba da sessão continua aberta"
    );

    session.open_note("Second");
    session.app_mut().editor_preferences.startup_note = Some("Nao/Existe".to_owned());
    reabrir(&mut session);
    assert_eq!(ativa(&session), PathBuf::from("Second.md"));
    assert!(
        session
            .app()
            .error
            .as_deref()
            .is_some_and(|error| error.contains("não foi encontrada")),
        "{:?}",
        session.app().error
    );
}

/// Pede o renomear de `de` para `para` sem passar quadros, com ele em segundo plano.
fn renomear_em_fundo(session: &mut Session, de: &str, para: &str) {
    let app = session.app_mut();
    app.rename_wait = Duration::ZERO;
    app.ask_file(Dialog::RenameNote, PathBuf::from(de));
    app.dialog_input = para.to_owned();
    assert!(app.submit_dialog(Dialog::RenameNote), "{:?}", app.error);
    app.dialog = None;
}

#[test]
fn renomear_em_segundo_plano_atualiza_os_links_e_recusa_outro_no_meio() {
    let mut session = Session::open_with(&[
        ("Um.md", b"Ver [[Second]].\n"),
        ("Pasta/Dois.md", b"E [[Second|aqui]].\n"),
    ]);
    session.app_mut().always_update_links = true;
    renomear_em_fundo(&mut session, "Second.md", "Outra");

    let app = session.app_mut();
    assert!(app.renaming());
    // Enquanto o plano não chega, toda aba fica só para leitura.
    assert!(app.rename_locked(std::path::Path::new("Home.md")));
    app.ask_file(Dialog::RenameNote, PathBuf::from("Alpha.md"));
    assert!(app.dialog.is_none());
    assert!(
        app.error
            .as_deref()
            .is_some_and(|error| error.contains("Aguarde"))
    );

    session.wait_for(|app| !app.renaming());
    session.settle();
    assert!(session.path("Outra.md").is_file());
    assert!(!session.path("Second.md").exists());
    assert!(session.path("Alpha.md").is_file());
    assert_eq!(
        ler(&session, "Home.md"),
        HOME.replace("[[Second]]", "[[Outra]]")
    );
    assert_eq!(ler(&session, "Um.md"), "Ver [[Outra]].\n");
    assert_eq!(ler(&session, "Pasta/Dois.md"), "E [[Outra|aqui]].\n");
    assert!(
        session.app().status.contains("3 notas"),
        "{}",
        session.app().status
    );
    assert!(!session.app().rename_locked(std::path::Path::new("Home.md")));
}

#[test]
fn a_resposta_a_atualizar_os_links_tambem_grava_em_segundo_plano() {
    let mut session = Session::open();
    renomear_em_fundo(&mut session, "Second.md", "Outra");
    session.wait_for(|app| !app.renaming() && app.file_move.active());
    session.settle();
    assert_eq!(ler(&session, "Home.md"), HOME, "nada antes da resposta");
    session.click_label("Só desta vez");
    session.wait_for(|app| !app.renaming() && !app.file_move.active());
    session.settle();
    assert_eq!(
        ler(&session, "Home.md"),
        HOME.replace("[[Second]]", "[[Outra]]")
    );
}
