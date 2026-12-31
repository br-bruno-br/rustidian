//! Notas recentes: o Ctrl+O com a busca vazia traz as últimas notas abertas (a ativa fica de fora),
//! a lista volta ao reabrir o app e acompanha a renomeação. Teclas e diálogos de verdade.

use super::edicao::NONE;
use super::*;

/// O caminho da nota ativa, com `/`.
fn ativa(session: &Session) -> String {
    let app = session.app();
    app.tabs
        .get(app.active)
        .map(|tab| tab.document.path.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

/// Um cofre com Home, Second e Alpha abertas nessa ordem: a Alpha fica ativa.
fn abertas_em_ordem() -> Session {
    let mut session = Session::open();
    session.open_note("Home");
    session.open_note("Second");
    session.open_note("Alpha");
    session
}

/// Ctrl+O com a busca vazia, desce `descer` vezes e aperta Enter.
fn abre_recente(session: &mut Session, descer: usize) {
    session.key(CTRL, egui::Key::O);
    for _ in 0..descer {
        session.key(NONE, egui::Key::ArrowDown);
    }
    session.key(NONE, egui::Key::Enter);
    session.settle();
}

/// Fecha o app e abre outro no mesmo cofre, como quem fecha e abre o programa.
pub(super) fn reabrir(session: Session) -> Session {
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
fn ctrl_o_com_a_busca_vazia_traz_as_recentes_sem_a_ativa() {
    // Alpha é a ativa: o topo é a Second (a última antes dela), depois a Home.
    let mut session = abertas_em_ordem();
    abre_recente(&mut session, 0);
    assert_eq!(
        ativa(&session),
        "Second.md",
        "Enter na busca vazia abre a mais recente que não é a ativa"
    );

    let mut session = abertas_em_ordem();
    abre_recente(&mut session, 1);
    assert_eq!(
        ativa(&session),
        "Home.md",
        "a segunda linha é a mais recente depois da Second"
    );
}

#[test]
fn a_lista_de_recentes_volta_ao_reabrir_o_app() {
    let mut session = abertas_em_ordem();
    session.app_mut().persist_session();
    let mut session = reabrir(session);
    assert_eq!(ativa(&session), "Alpha.md", "a aba ativa volta, como antes");
    abre_recente(&mut session, 0);
    assert_eq!(
        ativa(&session),
        "Second.md",
        "a lista de recentes voltou junto com as abas"
    );
}

#[test]
fn renomear_uma_recente_leva_o_nome_novo_para_a_lista() {
    let mut session = Session::open_with(&[("Bravo.md", "# Bravo\n\nTexto.\n".as_bytes())]);
    session.open_note("Home");
    session.open_note("Bravo");
    session.open_note("Alpha");
    // A ativa é a Alpha; a Bravo é a mais recente depois dela. Renomeia a Bravo para Delta.
    session
        .app_mut()
        .ask_file(Dialog::RenameNote, PathBuf::from("Bravo.md"));
    session.settle();
    session.key(CTRL, egui::Key::A);
    session.type_text("Delta.md");
    session.key(NONE, egui::Key::Enter);
    session.settle();
    assert!(session.path("Delta.md").is_file(), "a nota foi renomeada");
    abre_recente(&mut session, 0);
    assert_eq!(
        ativa(&session),
        "Delta.md",
        "a nota renomeada continua no topo da lista"
    );
}

#[test]
fn o_comando_abrir_nota_recente_lista_so_as_recentes_e_abre_a_digitada() {
    // A Bravo existe no cofre, mas nunca foi aberta: não é recente e não aparece.
    let mut session = Session::open_with(&[("Bravo.md", "# Bravo\n\nTexto.\n".as_bytes())]);
    session.open_note("Home");
    session.open_note("Second");
    session.open_note("Alpha");
    session.command("Abrir nota recente");
    session.settle();
    assert!(
        session.app().dialog == Some(Dialog::QuickOpen),
        "o comando abriu o seletor de notas"
    );
    session.type_text("Bravo");
    session.settle();
    assert!(
        session.has_label("Nenhuma nota recente"),
        "a Bravo nunca foi aberta, então não entra na lista"
    );
    session.key(CTRL, egui::Key::A);
    session.type_text("Home");
    session.key(NONE, egui::Key::Enter);
    session.settle();
    assert_eq!(
        ativa(&session),
        "Home.md",
        "Enter abre a recente que casou com a busca"
    );
}

#[test]
fn o_comando_abrir_nota_recente_abre_a_mais_recente_sem_a_ativa() {
    let mut session = abertas_em_ordem();
    session.command("Abrir nota recente");
    session.settle();
    session.key(NONE, egui::Key::Enter);
    session.settle();
    assert_eq!(
        ativa(&session),
        "Second.md",
        "sem digitar, abre a mais recente que não é a ativa"
    );
    assert!(session.app().dialog.is_none(), "o seletor fechou");
}

#[test]
fn sem_notas_recentes_o_comando_diz_nenhuma_nota_recente() {
    let mut session = Session::open();
    session.command("Abrir nota recente");
    session.settle();
    assert!(
        session.has_label("Nenhuma nota recente"),
        "a lista vazia diz isso, sem criar nota"
    );
}

#[test]
fn apagar_uma_nota_tira_ela_das_recentes() {
    // Usa a lixeira do cofre (`.trash/`), nunca a do Windows: o app só manda para a do sistema
    // com a sincronização ligada, e este teste roda sem ela. Por isso chama direto o ramo que
    // tira a nota da lista, o mesmo que a exclusão usa depois de mover o arquivo.
    let mut session = Session::open_with(&[("Bravo.md", "# Bravo\n\nTexto.\n".as_bytes())]);
    session.open_note("Bravo");
    session.open_note("Home");
    session
        .app_mut()
        .vault
        .as_mut()
        .expect("cofre aberto")
        .trash_entry_in_vault(Path::new("Bravo.md"))
        .expect("lixeira do cofre");
    session.app_mut().forget_recent_notes(Path::new("Bravo.md"));
    assert!(!session.path("Bravo.md").exists(), "a Bravo saiu da pasta");
    assert!(
        !session
            .app()
            .recent_notes
            .iter()
            .any(|path| path == Path::new("Bravo.md")),
        "a Bravo saiu da lista de recentes"
    );
    session.command("Abrir nota recente");
    session.settle();
    assert!(
        session.has_label("Nenhuma nota recente"),
        "sem a Bravo, a Home é a ativa e não sobra nenhuma recente"
    );
}
