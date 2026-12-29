//! Revisão de 28/12, fatia F5c: cada cache mostra o mesmo que o cálculo direto, e só recalcula
//! quando algo que ele lê mudou.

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
