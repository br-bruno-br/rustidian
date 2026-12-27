//! Painel de propriedades: valor que é `[[link]]` vira link, e editar troca só as linhas daquela
//! propriedade.

use super::*;
use egui_kittest::kittest::NodeT;

const NOTA: &str = "---\n# comentário\nsobre: \"[[Second|a segunda]]\" # fica\n\nveja:\n  - \"[[Alpha#Alpha]]\"\n  - texto\nmisto: \"ver [[Second]]\"\n---\n\nCorpo.\n";

fn propriedades(nota: &str) -> Session {
    let mut session = Session::open_with(&[("Props.md", nota.as_bytes())]);
    session.app_mut().show_left = false;
    session.app_mut().show_right = false;
    session.open_note("Props");
    session.command("Live preview");
    session.settle();
    session
}

fn links(session: &Session) -> Vec<String> {
    let mut found: Vec<String> = session
        .harness
        .query_all_by_role(egui::Role::Link)
        .filter_map(|node| node.accesskit_node().label())
        .map(|label| label.to_string())
        .collect();
    found.sort();
    found
}

fn caminho_ativo(session: &Session) -> &Path {
    &session.app().tabs[session.app().active].document.path
}

#[test]
fn so_o_valor_que_e_um_link_vira_link_e_o_arquivo_nao_muda() {
    let mut session = propriedades(NOTA);
    assert_eq!(links(&session), ["Alpha#Alpha", "a segunda"]);
    assert_eq!(session.active_text(), NOTA);
    session.assert_saved("Props.md", NOTA.as_bytes(), "só exibir não muda o YAML");
}

#[test]
fn clicar_no_link_da_propriedade_abre_a_nota() {
    let mut session = propriedades(NOTA);
    session.harness.get_by_label("a segunda").click();
    session.settle();
    session.settle();
    assert_eq!(caminho_ativo(&session), Path::new("Second.md"));
}

#[test]
fn botao_do_meio_abre_o_link_em_nova_aba() {
    let mut session = propriedades(NOTA);
    let abas = session.app().tabs.len();
    session
        .harness
        .get_by_label("a segunda")
        .click_button(egui::PointerButton::Middle);
    session.settle();
    session.settle();
    assert_eq!(session.app().tabs.len(), abas + 1);
    assert_eq!(caminho_ativo(&session), Path::new("Second.md"));
}

#[test]
fn editar_pelo_botao_troca_so_a_linha_da_propriedade() {
    let mut session = propriedades(NOTA);
    // O primeiro botão de editar é o da primeira propriedade com link.
    session.click_label("Editar o link");
    session.settle();
    session.key(CTRL, egui::Key::A);
    session.type_text("[[Alpha|outra]]");
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.settle();
    assert_eq!(links(&session), ["Alpha#Alpha", "outra"]);
    let esperado = NOTA.replace(
        "sobre: \"[[Second|a segunda]]\" # fica",
        "sobre: '[[Alpha|outra]]' # fica",
    );
    session.assert_saved("Props.md", esperado.as_bytes(), "só a linha editada muda");
}

#[test]
fn edicao_que_mexeria_no_resto_e_recusada_com_aviso() {
    let nota = "---\nlista:\n- primeiro\n# meio\n- segundo\n---\n\nCorpo.\n";
    let mut session = propriedades(nota);
    session.click_value("primeiro");
    session.type_text("x");
    session.settle();
    assert!(session.has_label("Edite esta propriedade no modo Fonte"));
    assert_eq!(session.active_text(), nota);
}
