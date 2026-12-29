//! Revisão de 28/12, fatia F5c: cada cache mostra o mesmo que o cálculo direto, e só recalcula
//! quando algo que ele lê mudou.

use super::canvas::{double_click, rect_of, state};
use super::*;

/// Passa quadros por mais que a espera de 120 ms do grafo e até ele assentar.
fn esperar_grafo(session: &mut Session) {
    session.settle();
    std::thread::sleep(Duration::from_millis(150));
    session.wait_for(|app| app.graph.test_local_idle());
}

/// Muda o texto da aba ativa e grava.
fn mudar_e_salvar(session: &mut Session, mudar: impl FnOnce(&str) -> String) {
    let app = session.app_mut();
    let active = app.active;
    let text = mudar(&app.tabs[active].document.text);
    app.tabs[active].document.text = text;
    app.tabs[active].edited();
    assert!(app.save(active));
}

#[test]
fn c7_grafo_so_recalcula_quando_o_que_ele_mostra_muda() {
    let mut session = Session::open();
    session.open_note("Alpha");
    session.command("Source editing");
    session.app_mut().graph.local_open = true;
    esperar_grafo(&mut session);
    let calculos = session.app().graph.computed;
    let onde = [321.0, -123.0];
    session
        .app_mut()
        .graph
        .test_place(Path::new("Alpha.md"), onde);

    mudar_e_salvar(&mut session, |text| {
        format!("{text} mais palavras sem ligação")
    });
    esperar_grafo(&mut session);
    assert_eq!(session.app().graph.computed, calculos, "nada a recalcular");
    assert_eq!(
        session.app().graph.test_position(Path::new("Alpha.md")),
        Some(onde)
    );
    let app = session.app();
    assert!(app.graph.test_matches(app.vault.as_ref().unwrap()));

    mudar_e_salvar(&mut session, |text| format!("{text} [[Second]]"));
    esperar_grafo(&mut session);
    assert_eq!(session.app().graph.computed, calculos + 1, "ligação nova");
    assert_eq!(
        session.app().graph.test_position(Path::new("Alpha.md")),
        Some(onde),
        "o nó arrastado fica onde estava"
    );
    let app = session.app();
    assert!(app.graph.test_matches(app.vault.as_ref().unwrap()));
}

#[test]
fn c7_busca_por_texto_do_grafo_continua_recalculando() {
    let mut session = Session::open();
    session.open_note("Alpha");
    session.command("Source editing");
    session.app_mut().graph.local_open = true;
    session
        .app_mut()
        .graph
        .test_set_local_filter("content:zebra OR content:girafa");
    esperar_grafo(&mut session);
    let calculos = session.app().graph.computed;

    // A nota continua passando no filtro: nada muda.
    mudar_e_salvar(&mut session, |text| format!("{text} texto qualquer"));
    esperar_grafo(&mut session);
    assert_eq!(session.app().graph.computed, calculos);

    // Deixa de passar: recalcula.
    mudar_e_salvar(&mut session, |text| text.replace("zebra", "cavalo"));
    esperar_grafo(&mut session);
    assert_eq!(session.app().graph.computed, calculos + 1);
}

#[test]
fn c8_paineis_so_recalculam_quando_o_texto_ou_o_cofre_mudam() {
    let mut session = Session::open();
    session.open_note("Home");
    session.command("Source editing");
    session.app_mut().show_right = true;
    for aba in [0, 2, 1] {
        session.app_mut().right_tab = aba;
        session.settle();
    }
    let calculos = session.app().memos.runs();
    assert!(calculos.iter().all(|runs| *runs > 0), "{calculos:?}");
    for aba in [0, 2, 1] {
        session.app_mut().right_tab = aba;
        session.settle();
    }
    assert_eq!(session.app().memos.runs(), calculos, "nada mudou");

    // O que está guardado é o que o cálculo direto dá.
    let conferir = |session: &mut Session| {
        let app = session.app_mut();
        let vault = app.vault.clone().expect("cofre");
        let document = app.tabs[app.active].document.clone();
        assert_eq!(
            app.memos.outline(&document.text),
            rustidian::structure::outline(&document.text)
        );
        assert_eq!(
            app.memos.outgoing(&vault, &document),
            vault.outgoing_links(&document.path, &document.text)
        );
        let open: Vec<_> = app
            .tabs
            .iter()
            .map(|tab| (tab.document.path.clone(), tab.document.text.clone()))
            .collect();
        let open: Vec<_> = open
            .iter()
            .map(|(path, text)| (path.as_path(), text.as_str()))
            .collect();
        let direto = vault.backlink_mentions(&document.path, &open);
        let guardado = app.memos.backlinks(&vault, &document.path, &app.tabs);
        assert_eq!(format!("{guardado:?}"), format!("{direto:?}"));
    };
    conferir(&mut session);

    let active = session.app().active;
    session.app_mut().tabs[active]
        .document
        .text
        .push_str("\n## Novo\n\n[[Alpha]]\n");
    for aba in [0, 2, 1] {
        session.app_mut().right_tab = aba;
        session.settle();
    }
    let depois = session.app().memos.runs();
    assert!(
        depois
            .iter()
            .zip(calculos)
            .all(|(novo, velho)| *novo > velho),
        "{calculos:?} -> {depois:?}"
    );
    conferir(&mut session);
}

#[test]
fn c9_arvore_e_busca_so_sao_remontadas_quando_caminhos_ou_apelidos_mudam() {
    let mut session = Session::open();
    session.open_note("Alpha");
    session.command("Source editing");
    let antes = session.app().listings_built;
    mudar_e_salvar(&mut session, |text| format!("{text} mais texto"));
    assert_eq!(session.app().listings_built, antes, "mesmos caminhos");

    mudar_e_salvar(&mut session, |text| {
        format!("---\naliases: [Apelido]\n---\n{text}")
    });
    assert_eq!(
        session.app().listings_built,
        antes + 1,
        "apelido novo: só a busca"
    );
    let app = session.app_mut();
    let vault = app.vault.clone().expect("cofre");
    let direto = rustidian::search::FileMatcher::from_vault(&vault).rank("Apelido", 10);
    assert_eq!(app.files.rank("Apelido", 10), direto);
    assert!(app.tree.is_current(&vault) && app.files.is_current(&vault));
}

const COM_NOTA: &str = r#"{"nodes":[
	{"id":"nota","type":"file","x":0,"y":0,"width":420,"height":320,"file":"Cartao.md"}
],"edges":[]}"#;

#[test]
fn c10_cartao_em_edicao_parado_nao_repinta_sem_parar() {
    let mut session = Session::open_with(&[
        ("Cartao.md", b"corpo\n" as &[u8]),
        ("Notas.canvas", COM_NOTA.as_bytes()),
    ]);
    session.app_mut().open_note(Path::new("Notas.canvas"));
    session.settle();
    let corpo = rect_of(&session, "nota").center();
    double_click(&mut session, corpo);
    assert!(state(&session).is_editing());
    let pedidos = state(&session).edit_repaints;
    assert!(pedidos > 0, "o primeiro quadro da edição pede outro");
    for _ in 0..10 {
        session.harness.step();
    }
    assert!(state(&session).is_editing(), "o campo continua aberto");
    assert_eq!(state(&session).edit_repaints, pedidos, "parado não pede");

    session.type_text("XYZ");
    assert!(state(&session).edit_repaints > pedidos, "digitar pede");
    // O salvamento automático do cartão continua saindo sozinho.
    let nota = session.path("Cartao.md");
    session.wait_for(|_| std::fs::read_to_string(&nota).is_ok_and(|text| text.contains("XYZ")));
}

#[test]
fn c11_a_grade_do_quadro_so_e_remontada_quando_muda() {
    let mut session = Session::open_with(&[("Vazio.canvas", b"{}" as &[u8])]);
    session.app_mut().open_note(Path::new("Vazio.canvas"));
    session.settle();
    session.settle();
    let montagens = state(&session).grid_builds;
    assert!(montagens > 0);
    for _ in 0..10 {
        session.harness.step();
    }
    assert_eq!(state(&session).grid_builds, montagens, "parado não remonta");

    let meio = state(&session).area_for_tests().center();
    super::canvas::move_to(&mut session, meio);
    session.harness.event(egui::Event::Zoom(1.25));
    session.settle();
    assert!(state(&session).grid_builds > montagens, "zoom remonta");
}

#[test]
fn c13_estado_de_quadro_nao_sobra_e_a_aba_reaberta_o_reencontra() {
    let mut session = Session::open_with(&[("Vazio.canvas", b"{}" as &[u8])]);
    session
        .app_mut()
        .open_note_at(Path::new("Vazio.canvas"), true);
    session.settle();
    let aba = super::canvas::tab_id(&session);
    assert_eq!(session.app().canvases.states_len(), 1);
    // Fechada, a aba pode voltar: o estado (câmera e desfazer) espera por ela.
    session.key(CTRL, egui::Key::W);
    assert_eq!(session.app().canvases.states_len(), 1);
    session.key(CTRL | egui::Modifiers::SHIFT, egui::Key::T);
    assert_eq!(super::canvas::tab_id(&session), aba);
    assert_eq!(session.app().canvases.states_len(), 1);
    // Sem aba e sem como voltar (como ao trocar de cofre), sai.
    let app = session.app_mut();
    app.tabs.retain(|tab| tab.id() != aba);
    app.active = 0;
    app.closed_tabs.clear();
    session.settle();
    assert_eq!(session.app().canvases.states_len(), 0);
}

#[test]
fn c12_renomear_so_rele_as_abas_que_mudaram() {
    let mut session = Session::open();
    for name in ["Alpha.md", "Home.md", "Second.md"] {
        session.app_mut().open_note_at(Path::new(name), true);
    }
    session.settle();
    let lida = |session: &Session, name: &str| {
        let tab = session
            .app()
            .tabs
            .iter()
            .find(|tab| tab.document.path == Path::new(name))
            .expect("aba aberta");
        (tab.document.saved_revision(), tab.document.text.clone())
    };
    let alpha = lida(&session, "Alpha.md");
    let home = lida(&session, "Home.md");
    let app = session.app_mut();
    app.always_update_links = true;
    assert!(app.start_rename("Second.md".into(), "Terceira.md".into()));
    session.settle();

    assert_eq!(lida(&session, "Alpha.md"), alpha, "não relida");
    let novo = lida(&session, "Home.md");
    assert!(novo.1.contains("[[Terceira]]"), "{}", novo.1);
    assert_ne!(novo.0, home.0);
    assert!(lida(&session, "Terceira.md").1.contains("De volta"));
}

#[test]
fn c14_a_barra_de_status_so_conta_quando_o_texto_ou_a_selecao_mudam() {
    let mut session = Session::open();
    session.open_note("Alpha");
    session.command("Source editing");
    session.settle();
    let antes = session.app().memos.count_runs();
    for _ in 0..10 {
        session.harness.step();
    }
    assert_eq!(session.app().memos.count_runs(), antes, "parado não conta");
    let contado = |text: &str| {
        format!(
            "{}   {}",
            rustidian::i18n::contagem(
                crate::word_goal::contar_palavras(text),
                "palavra",
                "palavras"
            ),
            rustidian::i18n::contagem(text.chars().count(), "caractere", "caracteres")
        )
    };
    assert!(session.has_label(&contado(&session.active_text())));

    session.app_mut().focus_editor();
    session.settle();
    session.key(CTRL, egui::Key::A);
    let trecho = session.active_text();
    assert!(session.has_label(&rustidian::i18n::selecionados(
        crate::word_goal::contar_palavras(&trecho),
        trecho.chars().count(),
    )));
    session.type_text("uma duas");
    assert!(session.has_label(&contado("uma duas")));
    let depois = session.app().memos.count_runs();
    assert!(
        depois[0] > antes[0] && depois[1] > antes[1],
        "{antes:?} {depois:?}"
    );
}

#[test]
fn a11_mover_grava_os_links_em_segundo_plano() {
    let mut session = Session::open_with(&[
        ("velha/Alvo.md", b"# Alvo\n" as &[u8]),
        ("Aponta.md", b"[a](velha/Alvo.md)\n"),
    ]);
    session.open_note("Aponta");
    let app = session.app_mut();
    app.always_update_links = true;
    app.rename_wait = Duration::ZERO;
    app.move_file(Path::new("velha/Alvo.md"), Path::new("nova"), true);
    assert!(app.renaming(), "os links ficam para a outra thread");
    assert!(app.rename_locked(Path::new("Aponta.md")), "só leitura");
    session.wait_for(|app| !app.renaming());
    let texto = session.active_text();
    assert!(texto.contains("nova/Alvo.md"), "{texto}");
    assert_eq!(
        std::fs::read_to_string(session.path("Aponta.md")).unwrap(),
        texto
    );
    let status = &session.app().status;
    assert!(status.ends_with("1 arquivos atualizados"), "{status}");
    assert!(session.app().error.is_none(), "{:?}", session.app().error);
}

#[test]
fn texto_de_quadro_que_nao_gravou_fica_num_arquivo_mesmo_depois_do_aviso() {
    let mut session = Session::open_with(&[("Vazio.canvas", b"{}" as &[u8])]);
    session.app_mut().open_note(Path::new("Vazio.canvas"));
    session.settle();
    let vazio = state(&session).screen_of((0.0, 0.0));
    double_click(&mut session, vazio);
    assert!(state(&session).is_editing(), "o cartão novo está em edição");
    session.type_text("texto que não pode sumir");
    // Um conflito de sincronização deixou o quadro ilegível no disco.
    std::fs::write(session.path("Vazio.canvas"), "<<<<<<< este\n").unwrap();
    let app = session.app_mut();
    let documento = app
        .vault
        .as_ref()
        .unwrap()
        .open_document(Path::new("Vazio.canvas"))
        .unwrap();
    let ativa = app.active;
    app.tabs[ativa].replace(documento);
    session.settle();
    session.key(CTRL, egui::Key::W);
    session.settle();

    let app = session.app_mut();
    let arquivo = rustidian::paths::state_file(
        &app.vault.as_ref().unwrap().root,
        "texto-nao-gravado",
        "txt",
    )
    .unwrap();
    let aviso = app.error.take().unwrap_or_default();
    assert!(aviso.contains(&arquivo.display().to_string()), "{aviso}");
    let guardado = std::fs::read_to_string(&arquivo).unwrap();
    assert!(guardado.contains("texto que não pode sumir"), "{guardado}");
}
