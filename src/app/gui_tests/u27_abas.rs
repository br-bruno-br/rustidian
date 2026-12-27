//! UPSTREAM-27 F-A: abas e cofres. Nota já aberta não vira segunda cópia, o botão do meio fecha a
//! aba depois de perguntar, a preferência da Lixeira não passa de um cofre a outro, e os links
//! `obsidian://`, `rustidian://` e de letra de unidade abrem aqui dentro.

use super::*;
use egui_kittest::kittest::NodeT;
use rustidian::tab::Tab;

const PROJETO: &str = "# Projeto\n\n## Meta\n\ntexto\n";

fn aberta(session: &Session) -> PathBuf {
    session.app().tabs[session.app().active]
        .document
        .path
        .clone()
}

fn abas_de(session: &Session, name: &str) -> usize {
    session
        .app()
        .tabs
        .iter()
        .filter(|tab| tab.document.path == Path::new(name))
        .count()
}

/// Uma segunda aba do mesmo arquivo (como Voltar/Avançar ou uma sessão antiga ainda deixam).
fn copia(session: &mut Session, name: &str) {
    let app = session.app_mut();
    let document = app
        .vault
        .as_ref()
        .unwrap()
        .open_document(Path::new(name))
        .unwrap();
    app.tabs.push(Tab::new(document));
    session.settle();
}

/// A pasta do cofre como se escreve num link. Sai da raiz do cofre, sem o `\\?\` do Windows: a
/// pasta temporária pode ter nome curto (`RUNNER~1`).
fn raiz(session: &Session) -> String {
    let root = session.app().vault.as_ref().unwrap().root.clone();
    let root = root.display().to_string();
    root.strip_prefix(r"\\?\").unwrap_or(&root).to_owned()
}

fn centro_da_aba(session: &Session, title: &str) -> egui::Pos2 {
    session
        .harness
        .query_all_by_role(egui::Role::Tab)
        .find(|node| node.accesskit_node().label().as_deref() == Some(title))
        .map(|node| node.rect().center())
        .unwrap_or_else(|| panic!("não há aba {title}"))
}

/// O × fica a 16 pontos da borda direita da aba.
fn xis_da_aba(session: &Session, title: &str) -> egui::Pos2 {
    session
        .harness
        .query_all_by_role(egui::Role::Tab)
        .find(|node| node.accesskit_node().label().as_deref() == Some(title))
        .map(|node| node.rect().right_center() - egui::vec2(16.0, 0.0))
        .unwrap_or_else(|| panic!("não há aba {title}"))
}

fn clique_do_meio(session: &mut Session, pos: egui::Pos2) {
    session.harness.event(egui::Event::PointerMoved(pos));
    session.harness.step();
    for pressed in [true, false] {
        session.harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        session.harness.step();
    }
    session.settle();
}

fn perguntando(session: &Session) -> bool {
    matches!(session.app().pending, Some(Pending::CloseTabByMiddle(..)))
}

fn duas_abas() -> Session {
    let mut session = Session::open();
    session.open_note("Second");
    session.key(CTRL, egui::Key::T);
    session.open_note("Alpha");
    assert_eq!(session.app().tabs.len(), 2);
    session
}

#[test]
fn abrir_uma_nota_ja_aberta_ativa_a_aba_dela_sem_clonar() {
    let mut session = Session::open();
    session.open_note("Second");
    session.key(CTRL, egui::Key::T);
    session.open_note("Second");
    assert_eq!(session.app().active, 0, "a aba que já mostrava a nota");
    assert_eq!(abas_de(&session, "Second.md"), 1);
    assert_eq!(session.app().tabs.len(), 2, "a aba em branco fica");
    assert!(session.app().tabs[1].document.is_blank());
    session.command("Source editing");
    session.key(CTRL, egui::Key::End);
    session.type_text("novo");
    session.key(CTRL, egui::Key::S);
    session.key(CTRL, egui::Key::Tab);
    session.key(CTRL, egui::Key::Tab);
    assert_eq!(session.active_text(), format!("{SECOND}novo"));
    assert_eq!(abas_de(&session, "Second.md"), 1);
}

#[test]
fn gravar_atualiza_as_copias_limpas_e_nunca_a_que_tem_edicao() {
    let mut session = Session::open();
    session.open_note("Second");
    session.command("Source editing");
    copia(&mut session, "Second.md");
    copia(&mut session, "Second.md");
    session.app_mut().tabs[2].document.text.push_str("rascunho");
    session.app_mut().active = 0;
    session.app_mut().editor.focus = true;
    session.settle();
    session.key(CTRL, egui::Key::End);
    session.type_text("gravado");
    session.key(CTRL, egui::Key::S);
    let written = format!("{SECOND}gravado");
    assert_eq!(
        std::fs::read_to_string(session.path("Second.md")).unwrap(),
        written
    );
    let tabs = &session.app().tabs;
    assert_eq!(tabs[1].document.text, written, "a cópia limpa acompanha");
    assert!(!tabs[1].document.dirty());
    assert_eq!(
        tabs[2].document.text,
        format!("{SECOND}rascunho"),
        "a edição pendente não é tocada"
    );
}

#[test]
fn o_botao_do_meio_pergunta_antes_de_fechar_a_aba() {
    let mut session = duas_abas();
    let second = centro_da_aba(&session, "Second");
    clique_do_meio(&mut session, second);
    assert!(perguntando(&session));
    assert!(session.has_label("Fechar a aba «Second»?"));
    assert_eq!(session.app().active, 1, "perguntar não troca de aba");
    session.key(egui::Modifiers::NONE, egui::Key::Escape);
    assert!(!perguntando(&session));
    assert_eq!(session.app().tabs.len(), 2);
    // Sobre o × o botão do meio também pergunta.
    let cross = xis_da_aba(&session, "Second");
    clique_do_meio(&mut session, cross);
    assert!(perguntando(&session));
    session.harness.get_by_label("Cancelar").click();
    session.settle();
    assert!(!perguntando(&session));
    assert_eq!(session.app().tabs.len(), 2);
    clique_do_meio(&mut session, second);
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    assert!(session.app().pending.is_none());
    assert_eq!(session.app().tabs.len(), 1);
    assert_eq!(aberta(&session), Path::new("Alpha.md"));
}

#[test]
fn o_botao_do_meio_ignora_a_aba_fixada_e_o_que_esta_fora_da_faixa() {
    let mut session = duas_abas();
    session.command("Toggle pin");
    let alpha = centro_da_aba(&session, "Alpha");
    clique_do_meio(&mut session, alpha);
    assert!(!perguntando(&session));
    clique_do_meio(&mut session, egui::pos2(640.0, 500.0));
    assert!(!perguntando(&session));
    assert_eq!(session.app().tabs.len(), 2);
    assert!(session.app().tabs[1].pinned);
}

#[test]
fn fechar_pelo_botao_do_meio_grava_a_edicao_como_o_xis() {
    let mut session = duas_abas();
    session.app_mut().autosave_enabled = false;
    session.command("Source editing");
    session.key(CTRL, egui::Key::End);
    session.type_text("antes");
    let alpha = centro_da_aba(&session, "Alpha");
    clique_do_meio(&mut session, alpha);
    assert_eq!(
        std::fs::read_to_string(session.path("Alpha.md")).unwrap(),
        ALPHA,
        "perguntar não grava"
    );
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    assert_eq!(
        std::fs::read_to_string(session.path("Alpha.md")).unwrap(),
        format!("{ALPHA}antes")
    );
    assert_eq!(abas_de(&session, "Alpha.md"), 0);
}

#[test]
fn nao_perguntar_antes_da_lixeira_nao_passa_para_outro_cofre() {
    let mut session = Session::open();
    session.app_mut().confirm_trash = false;
    let other = tempfile::tempdir().expect("outro cofre");
    std::fs::write(other.path().join("Outra.md"), "# Outra\n").unwrap();
    let root = other.path().canonicalize().unwrap();
    session.app_mut().request_vault(root.clone());
    session.wait_for(|app| {
        app.loading.is_none() && app.vault.as_ref().is_some_and(|vault| vault.root == root)
    });
    assert!(session.app().confirm_trash);
}

#[test]
fn links_obsidian_e_rustidian_abrem_dentro_do_app_sem_criar_nada() {
    let mut session = Session::open_with(&[("Notes/Projeto.md", PROJETO.as_bytes())]);
    session.open_note("Home");
    session
        .app_mut()
        .follow_link("obsidian://open?file=Notes%2FProjeto%23Meta");
    session.settle();
    assert_eq!(aberta(&session), Path::new("Notes/Projeto.md"));
    assert!(session.app().error.is_none(), "{:?}", session.app().error);

    session
        .app_mut()
        .follow_link("rustidian://open?file=Second.md&heading=Nada");
    session.settle();
    assert_eq!(aberta(&session), Path::new("Second.md"));
    let error = session.app().error.clone().unwrap_or_default();
    assert!(
        error.contains("Nada"),
        "o título pedido é procurado: {error}"
    );

    for uri in [
        "obsidian://open?file=Nao%20existe",
        "obsidian://open?vault=Outro%20cofre&file=Alpha",
        "obsidian://open?file=..%2Ffora",
    ] {
        session.app_mut().error = None;
        session.app_mut().follow_link(uri);
        session.settle();
        assert_eq!(aberta(&session), Path::new("Second.md"), "{uri}");
        assert!(session.app().error.is_some(), "{uri}");
    }
    assert!(
        !session.path("Nao existe.md").exists(),
        "um link nunca cria"
    );

    let absolute = format!("{}/Alpha.md", raiz(&session))
        .replace('%', "%25")
        .replace('&', "%26")
        .replace('#', "%23");
    session.app_mut().error = None;
    session
        .app_mut()
        .follow_link(&format!("obsidian://open?path={absolute}"));
    session.settle();
    assert_eq!(aberta(&session), Path::new("Alpha.md"));
    assert!(session.app().error.is_none(), "{:?}", session.app().error);
}

#[cfg(windows)]
#[test]
fn caminho_com_letra_de_unidade_dentro_do_cofre_abre_como_nota() {
    let mut session = Session::open_with(&[("Notes/Projeto.md", PROJETO.as_bytes())]);
    session.open_note("Home");
    let root = raiz(&session);
    session
        .app_mut()
        .follow_link(&format!(r"{root}\Notes\Projeto.md"));
    session.settle();
    assert_eq!(aberta(&session), Path::new("Notes/Projeto.md"));
    assert_eq!(abas_de(&session, "Notes/Projeto.md"), 1);
}

#[test]
fn a_uri_da_linha_de_comando_abre_depois_de_o_cofre_carregar() {
    isolate_user_state();
    let folder = tempfile::tempdir().expect("cofre temporário");
    std::fs::write(folder.path().join("Home.md"), HOME).unwrap();
    std::fs::write(folder.path().join("Alpha.md"), ALPHA).unwrap();
    let root = folder.path().to_path_buf();
    let harness = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| {
            let mut app = NotesApp::new(cc, &root, Instant::now(), None);
            app.startup_uri = Some("rustidian://open?file=Alpha".into());
            app
        });
    let mut session = Session { folder, harness };
    session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
    session.settle();
    assert_eq!(aberta(&session), Path::new("Alpha.md"));
    assert_eq!(abas_de(&session, "Home.md"), 1, "a nota inicial continua");
    assert!(session.app().startup_uri.is_none());
}
