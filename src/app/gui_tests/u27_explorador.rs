//! Fatia F-G: notas periódicas pela paleta e copiar, recortar e colar no explorador. O Ctrl+C, X
//! e V chegam ao app como `Copy`, `Cut` e `Paste` (é o que o winit entrega), e é isso que os
//! testes injetam.

use super::*;
use chrono::Datelike;
use egui_kittest::kittest::Queryable;
use std::{fs, path::PathBuf};

const ORIGEM: &str = "# Origem\n\nVai ser copiada.\n";

fn explorador() -> Session {
    Session::open_with(&[
        ("Origem.md", ORIGEM.as_bytes()),
        ("Destino/Outra.md", b"# Outra\n"),
    ])
}

fn evento(session: &mut Session, event: egui::Event) {
    session.harness.event(event);
    session.settle();
}

fn colar(session: &mut Session) {
    evento(session, egui::Event::Paste("Origem.md".to_owned()));
    session.wait_for(|app| app.loading.is_none());
}

fn botao_direito(session: &mut Session, label: &str) {
    {
        let node = session
            .harness
            .query_all_by_label(label)
            .next()
            .unwrap_or_else(|| panic!("sem {label:?}"));
        node.click_secondary();
    }
    session.settle();
}

/// Um clique num ponto da janela, fora de qualquer controle escolhido pelo nome.
fn clicar_em(session: &mut Session, pos: egui::Pos2) {
    session.harness.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        session.harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    session.settle();
}

fn guardado(session: &Session) -> Option<crate::file_tree::Clipboard> {
    crate::file_tree::clipboard(&session.app().ctx)
}

fn ler(session: &Session, name: &str) -> String {
    fs::read_to_string(session.path(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// Abre `Origem` clicando na linha do explorador, que fica com o foco.
fn abrir_origem(session: &mut Session) {
    session.click_label("Origem");
    session.wait_for(|app| {
        app.tabs
            .get(app.active)
            .is_some_and(|tab| tab.document.path.ends_with("Origem.md"))
    });
    session.settle();
}

#[test]
fn copiar_e_colar_pelo_teclado_numera_e_nao_toca_na_origem() {
    let mut session = explorador();
    abrir_origem(&mut session);
    evento(&mut session, egui::Event::Copy);
    let held = guardado(&session).expect("Ctrl+C no explorador copia");
    assert_eq!(held.paths, [PathBuf::from("Origem.md")]);
    assert!(!held.cut);
    session.click_label("Destino");
    for name in ["Destino/Origem.md", "Destino/Origem 1.md"] {
        colar(&mut session);
        assert_eq!(ler(&session, name), ORIGEM, "{name}");
    }
    assert_eq!(ler(&session, "Origem.md"), ORIGEM);
}

#[test]
fn recortar_e_colar_move_e_atualiza_os_links() {
    let mut session = Session::open_with(&[
        ("Antigo/Origem.md", ORIGEM.as_bytes()),
        ("Destino/Outra.md", b"# Outra\n"),
        ("Indice.md", b"[o](Antigo/Origem.md)\n"),
    ]);
    session.app_mut().always_update_links = true;
    session.click_label("Antigo");
    abrir_origem(&mut session);
    evento(&mut session, egui::Event::Cut);
    assert!(guardado(&session).is_some_and(|held| held.cut));
    session.click_label("Destino");
    colar(&mut session);
    assert!(!session.path("Antigo/Origem.md").exists());
    assert_eq!(ler(&session, "Destino/Origem.md"), ORIGEM);
    let index = ler(&session, "Indice.md");
    assert!(!index.contains("Antigo/Origem"), "{index:?}");
    assert!(guardado(&session).is_none(), "o recorte só cola uma vez");
}

#[test]
fn uma_pasta_nao_e_colada_dentro_dela_mesma() {
    let mut session = explorador();
    session.click_label("Destino");
    evento(&mut session, egui::Event::Copy);
    colar(&mut session);
    let error = session.app().error.clone().unwrap_or_default();
    assert!(error.contains("dentro dela mesma"), "{error:?}");
    assert!(!session.path("Destino/Destino").exists());
}

#[test]
fn o_menu_copia_e_cola_na_pasta_clicada() {
    let mut session = explorador();
    botao_direito(&mut session, "Origem");
    session.click_label("Copiar");
    botao_direito(&mut session, "Destino");
    session.click_label("Colar");
    session.wait_for(|app| app.loading.is_none());
    assert_eq!(ler(&session, "Destino/Origem.md"), ORIGEM);
    assert_eq!(ler(&session, "Origem.md"), ORIGEM);
}

#[test]
fn o_ctrl_c_fora_do_explorador_nao_copia_arquivo() {
    for view in [rustidian::tab::View::Source, rustidian::tab::View::Read] {
        let mut session = explorador();
        abrir_origem(&mut session);
        let active = session.app().active;
        session.app_mut().tabs[active].set_view(view);
        session.settle();
        clicar_em(&mut session, egui::pos2(700.0, 400.0));
        evento(&mut session, egui::Event::Copy);
        assert!(guardado(&session).is_none(), "{view:?}");
    }
}

#[test]
fn o_que_foi_copiado_em_outro_cofre_nao_cola() {
    let mut session = explorador();
    crate::file_tree::set_clipboard(
        &session.app().ctx,
        crate::file_tree::Clipboard {
            root: PathBuf::from("outro cofre"),
            paths: vec![PathBuf::from("Origem.md")],
            cut: false,
        },
    );
    session.click_label("Destino");
    colar(&mut session);
    assert!(!session.path("Destino/Origem.md").exists());
    assert!(guardado(&session).is_none());
}

fn periodicas(data: &str) -> Session {
    Session::open_with(&[
        (
            ".obsidian/plugins/periodic-notes/data.json",
            data.as_bytes(),
        ),
        ("Modelos/Semana.md", b"Semana {{title}}\n"),
    ])
}

fn ativa(session: &mut Session, wanted: &str) {
    let wanted = PathBuf::from(wanted);
    session.wait_for(|app| {
        app.tabs
            .get(app.active)
            .is_some_and(|tab| tab.document.path == wanted)
    });
}

#[test]
fn a_nota_semanal_e_criada_com_o_modelo_e_depois_so_aberta() {
    let mut session =
        periodicas(r#"{"weekly":{"enabled":true,"folder":"Semanas","template":"Modelos/Semana"}}"#);
    let today = chrono::Local::now().iso_week();
    let week = format!("{}-W{:02}", today.year(), today.week());
    let name = format!("Semanas/{week}.md");
    session.command(rustidian::commands::OPEN_WEEKLY_NOTE);
    ativa(&mut session, &name);
    assert_eq!(ler(&session, &name), format!("Semana {week}\n"));
    fs::write(session.path(&name), "minha semana\n").unwrap();
    session.open_note("Home");
    session.command(rustidian::commands::OPEN_WEEKLY_NOTE);
    ativa(&mut session, &name);
    assert_eq!(ler(&session, &name), "minha semana\n");
}

#[test]
fn a_periodicidade_desligada_avisa_e_nao_cria_nada() {
    let mut session = periodicas(r#"{"monthly":{"enabled":false}}"#);
    let notes = session.app().vault.as_ref().unwrap().notes.len();
    for command in [
        rustidian::commands::OPEN_MONTHLY_NOTE,
        rustidian::commands::OPEN_YEARLY_NOTE,
    ] {
        session.app_mut().error = None;
        session.command(command);
        let error = session.app().error.clone().unwrap_or_default();
        assert!(error.contains("desligadas"), "{command}: {error:?}");
    }
    assert_eq!(session.app().vault.as_ref().unwrap().notes.len(), notes);
}
