//! O campo de busca do painel lateral: o X limpa, e as pesquisas feitas voltam como histórico.

use super::prints_readme::{gravar, vestir};
use super::recentes::reabrir;
use super::*;

const NONE: egui::Modifiers = egui::Modifiers::NONE;

/// Ctrl+Shift+F, digita e sai do campo.
fn pesquisar(session: &mut Session, text: &str) {
    session.key(CTRL | egui::Modifiers::SHIFT, egui::Key::F);
    session.key(CTRL, egui::Key::A);
    session.type_text(text);
    session.key(NONE, egui::Key::Enter);
    session.settle();
}

#[test]
fn o_x_limpa_a_busca_e_ela_fica_no_historico() {
    let mut session = Session::open();
    pesquisar(&mut session, "alpha");
    assert_eq!(session.app().search, "alpha");
    assert!(
        !session.has_label("Pesquisas recentes"),
        "há texto no campo"
    );
    session.click_label("Limpar busca");
    assert_eq!(session.app().search, "");
    assert!(session.has_label("Pesquisas recentes"));
    assert!(!session.has_label("Limpar busca"), "campo vazio não tem X");
    // O cursor ficou no campo: dá para digitar em seguida.
    session.type_text("second");
    assert_eq!(session.app().search, "second");
}

#[test]
fn sair_da_busca_pelo_explorador_guarda_a_pesquisa() {
    let mut session = Session::open();
    session.key(CTRL | egui::Modifiers::SHIFT, egui::Key::F);
    session.type_text("alpha");
    session.click_label(rustidian::i18n::t("File explorer"));
    assert_eq!(session.app().search_history, ["alpha"]);
}

#[test]
fn o_historico_refaz_a_busca_tira_um_item_e_volta_ao_reabrir() {
    let mut session = Session::open();
    pesquisar(&mut session, "second");
    pesquisar(&mut session, "alpha");
    assert_eq!(session.app().search_history, ["alpha", "second"]);
    session.app().persist_session();

    let mut session = reabrir(session);
    assert_eq!(session.app().search_history, ["alpha", "second"]);
    session.key(CTRL | egui::Modifiers::SHIFT, egui::Key::F);
    session.settle();
    session.click_label("second");
    assert_eq!(session.app().search, "second");
    session.click_label("Limpar busca");
    session.click_label("Tirar “alpha” do histórico");
    assert_eq!(session.app().search_history, ["second"]);
    assert_eq!(session.app().search, "", "o X do item não refaz a busca");
    session.click_label("Limpar histórico");
    assert!(session.app().search_history.is_empty());
    assert!(!session.has_label("Pesquisas recentes"));
}

/// Capturas para o olho: `campo-busca-*.png`.
#[test]
#[ignore = "gera imagens; roda no prints.yml"]
fn prints_readme_campo_busca() {
    for escuro in [false, true] {
        let tema = if escuro { "escuro" } else { "claro" };
        let mut session = Session::open();
        let paleta = session.app().palette;
        vestir(&mut session, paleta, escuro);
        pesquisar(&mut session, "tag:projeto");
        pesquisar(
            &mut session,
            "uma pesquisa bem comprida que não cabe no painel",
        );
        pesquisar(&mut session, "alpha");
        gravar(&mut session, &format!("campo-busca-parado-{tema}.png"));
        session.click_label("Limpar busca");
        gravar(&mut session, &format!("campo-busca-historico-{tema}.png"));
    }
}
