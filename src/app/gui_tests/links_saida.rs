//! O painel de links de saída lista também os links Markdown para notas do cofre.

use super::*;

const ORIGEM: &[u8] =
    "# Origem\n\nVeja [texto](Pasta/Alvo.md#Seção) e [fora](https://example.org/x.md).\n"
        .as_bytes();

fn painel_de_origem() -> Session {
    let mut session = Session::open_with(&[
        ("Origem.md", ORIGEM),
        ("Pasta/Alvo.md", "# Alvo\n".as_bytes()),
    ]);
    session.open_note("Origem");
    session.app_mut().show_right = true;
    session.app_mut().right_tab = 2;
    session.settle();
    session
}

#[test]
fn link_markdown_para_nota_aparece_nos_links_de_saida() {
    let session = painel_de_origem();
    assert!(
        !session.has_label("Conecte uma nota com [[links]]"),
        "o painel não pode estar vazio"
    );
    assert!(
        session.has_label("Alvo#Seção"),
        "o link Markdown, pelo nome da nota"
    );
    assert!(
        !session.has_label("example.org"),
        "URL externa não é link de saída"
    );
}

#[test]
fn clicar_no_link_markdown_de_saida_abre_a_nota() {
    let mut session = painel_de_origem();
    session.harness.get_by_label("Alvo#Seção").click();
    session.settle();
    session.settle();
    let app = session.app();
    assert_eq!(
        app.tabs[app.active].document.path,
        Path::new("Pasta/Alvo.md")
    );
}
