//! Verificação independente do PLANO-U27 (D1): a mesma nota nunca fica em duas abas com textos
//! diferentes, venha a segunda vista de onde vier.

use super::*;
use rustidian::panes::Orientation;

fn textos_de(session: &Session, name: &str) -> Vec<String> {
    session
        .app()
        .tabs
        .iter()
        .filter(|tab| tab.document.path == Path::new(name))
        .map(|tab| tab.document.text.clone())
        .collect()
}

fn uma_so_versao(session: &Session, name: &str) {
    let textos = textos_de(session, name);
    assert!(!textos.is_empty(), "nenhuma aba com {name}");
    assert!(
        textos.windows(2).all(|pair| pair[0] == pair[1]),
        "{name} está em abas com textos diferentes: {textos:?}"
    );
}

fn ativa(session: &Session) -> PathBuf {
    session.app().tabs[session.app().active]
        .document
        .path
        .clone()
}

fn escrever_no_fim(session: &mut Session, text: &str) {
    session.command("Source editing");
    session.key(CTRL, egui::Key::End);
    session.type_text(text);
}

#[test]
fn voltar_para_uma_nota_aberta_em_outra_aba_nao_cria_segunda_versao() {
    let mut session = Session::open();
    session.app_mut().autosave_enabled = false;
    session.open_note("Second");
    session.open_note("Alpha");
    session.key(CTRL, egui::Key::T);
    session.open_note("Second");
    assert_eq!(session.app().tabs.len(), 2);
    escrever_no_fim(&mut session, "rascunho");
    assert_eq!(session.active_text(), format!("{SECOND}rascunho"));
    session.key(CTRL, egui::Key::Tab);
    assert_eq!(session.app().active, 0);
    session.app_mut().navigate(true);
    session.settle();
    assert_eq!(ativa(&session), Path::new("Second.md"));
    uma_so_versao(&session, "Second.md");
}

#[test]
fn reabrir_aba_fechada_de_nota_ja_aberta_nao_cria_segunda_versao() {
    let mut session = Session::open();
    session.app_mut().autosave_enabled = false;
    session.open_note("Second");
    session.key(CTRL, egui::Key::T);
    session.open_note("Alpha");
    session.app_mut().request_close_tab(0);
    session.settle();
    session.key(CTRL, egui::Key::T);
    session.open_note("Second");
    session.key(CTRL | egui::Modifiers::SHIFT, egui::Key::T);
    assert_eq!(ativa(&session), Path::new("Second.md"));
    escrever_no_fim(&mut session, "rascunho");
    uma_so_versao(&session, "Second.md");
}

#[test]
fn no_painel_dividido_reabrir_a_nota_nao_clona_a_aba() {
    let mut session = Session::open();
    session.open_note("Second");
    session.app_mut().split_active(Orientation::Side);
    session.settle();
    session.open_note("Alpha");
    session.open_note("Second");
    assert_eq!(textos_de(&session, "Second.md").len(), 1);
    escrever_no_fim(&mut session, "novo");
    session.key(CTRL, egui::Key::S);
    assert_eq!(
        std::fs::read_to_string(session.path("Second.md")).unwrap(),
        format!("{SECOND}novo")
    );
    uma_so_versao(&session, "Second.md");
}
