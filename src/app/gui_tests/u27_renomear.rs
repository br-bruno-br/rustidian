//! UPSTREAM-27 F-B: renomear abre com só o nome selecionado e, com "Atualizar links
//! automaticamente" desligado, pergunta antes de mexer nos links.

use super::*;

const PERGUNTA: &str = "Deseja atualizar os links internos afetados por esta mudança?";

fn pedir_renomear(session: &mut Session, caminho: &str) {
    session
        .app_mut()
        .ask_file(Dialog::RenameNote, PathBuf::from(caminho));
    session.settle();
}

fn ler(session: &Session, nome: &str) -> String {
    std::fs::read_to_string(session.path(nome)).unwrap()
}

/// Renomeia a `Second.md` (ligada pela Home) com a configuração desligada, até a pergunta.
fn renomear_ate_a_pergunta() -> Session {
    let mut session = Session::open();
    assert!(!session.app().always_update_links);
    pedir_renomear(&mut session, "Second.md");
    session.type_text("Outra");
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.wait_for(|app| app.dialog.is_none() && app.file_move.active());
    session.settle();
    assert!(session.path("Outra.md").is_file());
    assert!(!session.path("Second.md").exists());
    assert!(session.has_label(PERGUNTA));
    assert_eq!(ler(&session, "Home.md"), HOME, "nada antes da resposta");
    session
}

fn responder(session: &mut Session, botao: &str) {
    session.harness.get_by_label(botao).click();
    session.settle();
    session.settle();
    assert!(!session.app().file_move.active());
}

#[test]
fn renomear_pergunta_antes_de_atualizar_e_atualiza_quando_mandam() {
    let mut session = renomear_ate_a_pergunta();
    responder(&mut session, "Só desta vez");
    assert_eq!(
        ler(&session, "Home.md"),
        HOME.replace("[[Second]]", "[[Outra]]")
    );
    assert!(!session.app().always_update_links);
}

#[test]
fn renomear_sem_atualizar_deixa_os_links_como_estavam() {
    let mut session = renomear_ate_a_pergunta();
    responder(&mut session, "Não atualizar");
    assert_eq!(ler(&session, "Home.md"), HOME);
}

#[test]
fn renomear_com_a_atualizacao_ligada_nao_pergunta() {
    let mut session = Session::open();
    session.app_mut().always_update_links = true;
    pedir_renomear(&mut session, "Second.md");
    session.type_text("Outra");
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.wait_for(|app| app.dialog.is_none());
    session.settle();
    assert!(!session.app().file_move.active());
    assert_eq!(
        ler(&session, "Home.md"),
        HOME.replace("[[Second]]", "[[Outra]]")
    );
}

#[test]
fn o_dialogo_de_renomear_abre_com_so_o_nome_selecionado() {
    let mut session = Session::open_with(&[("Pasta/Ata.final.md", b"ata\n")]);
    pedir_renomear(&mut session, "Pasta/Ata.final.md");
    session.type_text("Resumo");
    assert_eq!(session.app().dialog_input, "Pasta/Resumo.md");
    // Seleciona uma vez só: o que se digita depois entra no cursor.
    session.type_text(" novo");
    assert_eq!(session.app().dialog_input, "Pasta/Resumo novo.md");
}

#[test]
fn o_dialogo_de_renomear_uma_pasta_abre_com_tudo_selecionado() {
    let mut session = Session::open_with(&[("Pasta.v2/Nota.md", b"nota\n")]);
    pedir_renomear(&mut session, "Pasta.v2");
    session.type_text("Outra");
    assert_eq!(session.app().dialog_input, "Outra");
}
