//! Link para a nota diária que falta (`[[2026-12-03]]`): o clique cria a diária daquele dia, na
//! pasta das diárias e com o modelo, e a abre; Ctrl+clique abre em aba nova. Link quebrado fora
//! do formato da diária segue como antes, e uma nota que já existe em qualquer pasta só abre.

use super::*;
use egui_kittest::Harness;

const HOME_COM_LINK: &str = "# Home\n\nA diária é [[2026-12-03]].\n";
const MODELO: &str = "Dia {{date}} ({{title}})\n";
const DIARIO: &str = r#"{"folder":"Diario","format":"YYYY-MM-DD","template":"Modelos/Modelo"}"#;

/// Abre um cofre com estes arquivos, do mesmo jeito que `Session::open` abre o cofre padrão.
fn abre_cofre(arquivos: &[(&str, &str)]) -> Session {
    isolate_user_state();
    let folder = tempfile::tempdir().expect("cofre temporário");
    for (name, text) in arquivos {
        let path = folder.path().join(name);
        std::fs::create_dir_all(path.parent().expect("pasta da nota")).expect("pasta do cofre");
        std::fs::write(path, text).expect("nota do cofre");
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

/// Cofre com a diária configurada em `.obsidian` (o caminho real de importação), a Home aberta.
fn cofre_com_diaria() -> Session {
    let mut session = abre_cofre(&[
        (".obsidian/daily-notes.json", DIARIO),
        ("Modelos/Modelo.md", MODELO),
        ("Diario/Ontem.md", "# Ontem\n"),
        ("Home.md", HOME_COM_LINK),
    ]);
    session.open_note("Home");
    session
}

/// Segue um link como o clique do editor faz (`follow_link` é o mesmo caminho).
fn segue(session: &mut Session, target: &str) {
    session.app_mut().follow_link(target);
    session.settle();
}

/// O caminho da aba ativa, relativo ao cofre, com `/` como separador em qualquer sistema.
fn ativa(session: &Session) -> String {
    session
        .app()
        .tabs
        .get(session.app().active)
        .map(|tab| tab.document.path.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

#[test]
fn clique_no_link_da_diaria_que_falta_cria_a_nota_com_o_modelo_e_abre() {
    let mut session = cofre_com_diaria();
    assert_eq!(
        session.app().note_aids.daily.folder,
        "Diario",
        "a configuração veio do .obsidian"
    );
    segue(&mut session, "2026-12-03");
    assert!(
        session.path("Diario/2026-12-03.md").is_file(),
        "a diária do dia do link fica na pasta das diárias"
    );
    assert!(
        !session.path("2026-12-03.md").exists(),
        "nada é criado na raiz"
    );
    assert_eq!(
        std::fs::read_to_string(session.path("Diario/2026-12-03.md")).unwrap(),
        "Dia 2026-12-03 (2026-12-03)\n",
        "o modelo recebe a data do link"
    );
    assert_eq!(ativa(&session), "Diario/2026-12-03.md");
    assert_eq!(
        session.app().tabs.len(),
        1,
        "sem gesto, a aba da Home troca"
    );
}

#[test]
fn ctrl_clique_no_link_da_diaria_que_falta_abre_em_aba_nova() {
    let mut session = cofre_com_diaria();
    session.app_mut().new_tab_gesture = true;
    segue(&mut session, "2026-12-03");
    assert!(session.path("Diario/2026-12-03.md").is_file());
    assert_eq!(session.app().tabs.len(), 2, "a Home continua aberta");
    assert_eq!(ativa(&session), "Diario/2026-12-03.md");
}

#[test]
fn link_quebrado_fora_do_formato_da_diaria_segue_como_hoje() {
    let mut session = cofre_com_diaria();
    segue(&mut session, "Reunião");
    assert!(
        session.path("Reunião.md").is_file(),
        "o link quebrado cria a nota na raiz, como hoje"
    );
    assert_eq!(ativa(&session), "Reunião.md");
    segue(&mut session, "2026-13-45");
    assert!(
        session.path("2026-13-45.md").is_file(),
        "data inválida não vira diária"
    );
    assert!(!session.path("Diario/2026-13-45.md").exists());
    assert_eq!(ativa(&session), "2026-13-45.md");
}

#[test]
fn link_da_diaria_que_ja_existe_noutra_pasta_so_abre() {
    let mut session = abre_cofre(&[
        (".obsidian/daily-notes.json", DIARIO),
        ("Modelos/Modelo.md", MODELO),
        ("Arquivo/2026-12-03.md", "# Antiga\n"),
        ("Diario/Ontem.md", "# Ontem\n"),
        ("Home.md", HOME_COM_LINK),
    ]);
    session.open_note("Home");
    segue(&mut session, "2026-12-03");
    assert_eq!(ativa(&session), "Arquivo/2026-12-03.md");
    assert_eq!(session.active_text(), "# Antiga\n");
    assert!(
        !session.path("Diario/2026-12-03.md").exists(),
        "nada criado na pasta das diárias"
    );
}

/// Cofre sem `daily-notes.json`: as notas diárias não estão configuradas, e o link segue o de hoje.
fn cofre_sem_diaria() -> Session {
    let mut session = abre_cofre(&[
        ("Modelos/Modelo.md", MODELO),
        ("Diario/Ontem.md", "# Ontem\n"),
        ("Home.md", HOME_COM_LINK),
    ]);
    session.open_note("Home");
    session
}

/// Os caminhos das abas de um painel, como o painel as mostra.
fn painel(session: &Session, pane: usize) -> Vec<String> {
    session
        .app()
        .panes
        .tabs_of(pane)
        .iter()
        .filter_map(|id| session.app().tabs.iter().find(|tab| tab.id() == *id))
        .map(|tab| tab.document.path.to_string_lossy().replace('\\', "/"))
        .collect()
}

#[test]
fn sem_daily_notes_json_o_clique_no_link_segue_o_link_quebrado_de_hoje() {
    let mut session = cofre_sem_diaria();
    segue(&mut session, "2026-12-03");
    assert!(
        session.path("2026-12-03.md").is_file(),
        "o link quebrado cria a nota na raiz, como hoje"
    );
    assert_eq!(
        std::fs::read_to_string(session.path("2026-12-03.md")).unwrap(),
        "# 2026-12-03\n\n",
        "o mesmo cabeçalho que o link quebrado cria hoje"
    );
    assert!(
        !session.path("Diario/2026-12-03.md").exists(),
        "sem a configuração, nada vai para a pasta das diárias"
    );
    assert_eq!(ativa(&session), "2026-12-03.md");
}

#[test]
fn sem_daily_notes_json_o_ctrl_alt_no_link_abre_no_outro_painel_como_hoje() {
    let mut session = cofre_sem_diaria();
    session.app_mut().split_gesture = true;
    segue(&mut session, "2026-12-03");
    assert!(
        session.app().panes.is_split(),
        "o gesto abre o outro painel"
    );
    assert_eq!(painel(&session, 1), ["2026-12-03.md"]);
    assert_eq!(
        std::fs::read_to_string(session.path("2026-12-03.md")).unwrap(),
        "# 2026-12-03\n\n",
        "o mesmo cabeçalho que o link quebrado cria hoje"
    );
    assert!(!session.path("Diario/2026-12-03.md").exists());
}

#[test]
fn com_daily_notes_json_o_ctrl_alt_no_link_da_diaria_abre_no_outro_painel() {
    let mut session = cofre_com_diaria();
    session.app_mut().split_gesture = true;
    segue(&mut session, "2026-12-03");
    assert!(
        session.app().panes.is_split(),
        "o gesto abre o outro painel"
    );
    assert_eq!(painel(&session, 1), ["Diario/2026-12-03.md"]);
    assert_eq!(
        std::fs::read_to_string(session.path("Diario/2026-12-03.md")).unwrap(),
        "Dia 2026-12-03 (2026-12-03)\n",
        "a diária do dia do link, com o modelo"
    );
}
