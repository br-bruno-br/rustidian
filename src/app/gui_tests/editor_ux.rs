//! UX v1: os recursos novos do editor e da navegação, cada um com o seu teste de tela (teclas
//! de verdade no app inteiro, bytes conferidos no disco).

use super::edicao::{NONE, SHIFT};
use super::*;
use egui_kittest::kittest::Queryable;

const ALT: egui::Modifiers = egui::Modifiers::ALT;
const MODES: [&str; 2] = ["Source editing", "Live preview"];

#[test]
fn alt_setas_movem_a_linha_e_desfazer_devolve() {
    for mode in MODES {
        let mut session = Session::open_with(&[("Lista.md", b"um\ndois\ntres\n")]);
        session.edit("Lista", mode);
        session.key(CTRL, egui::Key::Home);
        session.key(ALT, egui::Key::ArrowDown);
        session.assert_saved("Lista.md", b"dois\num\ntres\n", mode);
        session.key(ALT, egui::Key::ArrowDown);
        session.assert_saved("Lista.md", b"dois\ntres\num\n", mode);
        // Na última linha, para baixo não faz nada; o cursor continua na linha movida.
        session.key(ALT, egui::Key::ArrowDown);
        session.type_chars("!");
        session.assert_saved("Lista.md", b"dois\ntres\n!um\n", mode);
        session.key(CTRL, egui::Key::Z);
        session.assert_saved("Lista.md", b"dois\ntres\num\n", mode);
        session.key(ALT, egui::Key::ArrowUp);
        session.assert_saved("Lista.md", b"dois\num\ntres\n", mode);
        session.key(CTRL, egui::Key::Z);
        session.key(CTRL, egui::Key::Z);
        session.key(CTRL, egui::Key::Z);
        session.assert_saved(
            "Lista.md",
            b"um\ndois\ntres\n",
            &format!("{mode}: tudo desfeito"),
        );
    }
}

#[test]
fn shift_alt_seta_duplica_a_linha() {
    for mode in MODES {
        let mut session = Session::open_with(&[("Dup.md", b"um\ndois\n")]);
        session.edit("Dup", mode);
        session.key(CTRL, egui::Key::Home);
        session.key(SHIFT | ALT, egui::Key::ArrowDown);
        session.type_chars("2");
        session.assert_saved("Dup.md", b"um\n2um\ndois\n", mode);
        session.key(SHIFT | ALT, egui::Key::ArrowUp);
        session.type_chars("3");
        session.assert_saved("Dup.md", b"um\n23um\n2um\ndois\n", mode);
    }
}

#[test]
fn ctrl_l_cria_marca_e_desmarca_a_tarefa() {
    for mode in MODES {
        let mut session = Session::open_with(&[("Tarefa.md", "pão\n".as_bytes())]);
        session.edit("Tarefa", mode);
        session.key(CTRL, egui::Key::Home);
        session.key(CTRL, egui::Key::L);
        session.assert_saved("Tarefa.md", "- [ ] pão\n".as_bytes(), mode);
        session.key(CTRL, egui::Key::L);
        session.assert_saved("Tarefa.md", "- [x] pão\n".as_bytes(), mode);
        session.key(CTRL, egui::Key::L);
        session.assert_saved("Tarefa.md", "- [ ] pão\n".as_bytes(), mode);
        session.key(CTRL, egui::Key::Z);
        session.assert_saved("Tarefa.md", "- [x] pão\n".as_bytes(), mode);
    }
}

#[test]
fn ctrl_l_nao_mexe_em_texto_puro() {
    let mut session = Session::open_with(&[("Puro.txt", b"linha\n")]);
    session.key(CTRL, egui::Key::O);
    session.type_text("Puro.txt");
    session.key(NONE, egui::Key::Enter);
    session.key(CTRL, egui::Key::Home);
    session.key(CTRL, egui::Key::L);
    session.assert_saved("Puro.txt", b"linha\n", "texto puro");
}

#[test]
fn ctrl_alt_clique_no_resultado_da_busca_abre_no_outro_painel() {
    let mut session = Session::open();
    session.open_note("Home");
    session.key(CTRL | SHIFT, egui::Key::F);
    session.type_text("zebra");
    session.settle();
    session
        .harness
        .get_all_by_label("Alpha")
        .last()
        .expect("o resultado da busca")
        .click_modifiers(CTRL | ALT);
    session.settle();
    session.settle();
    let app = session.app();
    assert_eq!(app.panes.len(), 2, "a tela se dividiu");
    assert_eq!(
        app.tabs[app.active].document.path,
        Path::new("Alpha.md"),
        "a Alpha abriu no outro painel"
    );
    assert!(
        app.tabs
            .iter()
            .any(|tab| tab.document.path == Path::new("Home.md")),
        "a nota de antes continua aberta"
    );
}

#[test]
fn o_nome_da_nota_nao_se_repete_quando_ela_abre_com_o_mesmo_titulo() {
    let mut session = Session::open_with(&[
        ("Plano.md", "# Plano\n\ntexto\n".as_bytes()),
        ("Outra.md", "# Diferente\n\ntexto\n".as_bytes()),
    ]);
    session.open_note("Outra");
    session.settle();
    let outra = session.harness.query_all_by_label("Outra").count();
    session.open_note("Plano");
    session.settle();
    let plano = session.harness.query_all_by_label("Plano").count();
    assert_eq!(
        plano + 1,
        outra,
        "a nota com `# Plano` mostra o nome uma vez a menos (sem o título embutido)"
    );
    // A nota nova continua mostrando o nome para ser digitado.
    session.key(CTRL, egui::Key::N);
    assert!(
        session.has_label("Sem título"),
        "a nota nova se chama Sem título"
    );
}

#[test]
fn alt_enter_segue_o_link_na_mesma_aba_e_alt_seta_volta() {
    for mode in MODES {
        let mut session = Session::open_with(&[
            ("Origem.md", b"Ver o [[Destino]]"),
            (
                "Destino.md",
                b"# Destino

Texto.
",
            ),
        ]);
        session.edit("Origem", mode);
        session.key(CTRL, egui::Key::End);
        let abas = session.app().tabs.len();
        session.key(ALT, egui::Key::Enter);
        session.wait_for(|app| app.tabs[app.active].document.path == Path::new("Destino.md"));
        assert_eq!(session.app().tabs.len(), abas, "{mode}: na mesma aba");
        session.key(ALT, egui::Key::ArrowLeft);
        session.wait_for(|app| app.tabs[app.active].document.path == Path::new("Origem.md"));
        assert_eq!(
            std::fs::read(session.path("Origem.md")).unwrap(),
            b"Ver o [[Destino]]",
            "{mode}: o Enter não entrou no texto"
        );
    }
}

#[test]
fn as_abas_do_painel_direito_cabem_numa_linha_na_largura_padrao() {
    let mut session = Session::open_with(&[("Plano.md", "# Plano\n".as_bytes())]);
    session.open_note("Plano");
    session.app_mut().show_right = true;
    session.app_mut().right_tab = 1;
    for _ in 0..10 {
        session.settle();
    }
    let topo = |rotulo: &str| session.harness.get_by_label(rotulo).rect().top();
    let sumario = topo("Sumário");
    assert_eq!(
        sumario,
        topo("Entrada"),
        "\"Entrada\" na mesma linha de \"Sumário\""
    );
    assert_eq!(
        sumario,
        topo("Saída"),
        "\"Saída\" caía sozinha na segunda linha"
    );
}

#[test]
fn criar_link_nao_cobre_o_trecho_da_mencao() {
    let mut session = Session::open_with(&[
        ("Plano.md", "# Plano\n".as_bytes()),
        (
            "Reunião.md",
            "Falamos sobre o Plano com o fornecedor e definimos o prazo de entrega da vitrine \
             nova para a próxima sexta-feira, sem falta.\n"
                .as_bytes(),
        ),
    ]);
    session.open_note("Plano");
    session.app_mut().show_right = true;
    session.app_mut().right_tab = 1;
    session.app_mut().unlinked_open = true;
    for _ in 0..10 {
        session.settle();
    }
    let botao = session.harness.get_by_label("Criar link").rect();
    let trecho = session
        .harness
        .query_all_by_label_contains("definimos o prazo")
        .map(|node| node.rect())
        .next()
        .expect("o trecho da menção no painel de links (a nota aberta não tem esse texto)");
    assert!(
        !trecho.intersects(botao),
        "o trecho {trecho:?} passa por baixo do botão {botao:?}"
    );
}

#[test]
fn a_paleta_vazia_traz_primeiro_o_ultimo_comando_usado() {
    let mut session = Session::open_with(&[("Plano.md", "# Plano\n".as_bytes())]);
    session.open_note("Plano");
    let antes = session.app().dark;
    session.command("tema");
    session.settle();
    assert_ne!(session.app().dark, antes, "a paleta trocou o tema");
    // Repetir o último comando: Ctrl+P e Enter, sem digitar nada.
    session.key(CTRL, egui::Key::P);
    session.settle();
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.settle();
    assert_eq!(
        session.app().dark,
        antes,
        "Ctrl+P, Enter repetiu a troca de tema"
    );
}
