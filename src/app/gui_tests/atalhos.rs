//! Atalhos configuráveis (item 21): a página "Atalhos" das Configurações dá, tira e restaura o
//! atalho de cada comando da paleta; o atalho novo roda o comando pelo mesmo caminho da paleta;
//! os fixos do editor e os de outros comandos avisam e não se gravam.

use super::edicao::NONE;
use super::*;
use egui_kittest::kittest::NodeT;

const ALT: egui::Modifiers = egui::Modifiers::ALT;
const RECENTE: &str = "Open recent note";

fn ctrl_alt() -> egui::Modifiers {
    CTRL | ALT
}

/// Abre as Configurações na página Atalhos, já filtrada pelo texto (a busca das configurações
/// filtra também os comandos da página).
fn abrir_atalhos(session: &mut Session, filtro: &str) {
    session.command("Open settings");
    session.wait_for(|app| app.dialog == Some(Dialog::Settings));
    filtrar(session, filtro);
    session.wait_for(|app| app.settings_page == settings_ui::Page::Hotkeys);
}

fn filtrar(session: &mut Session, filtro: &str) {
    session.app_mut().dialog_input = filtro.to_owned();
    session.settle();
}

fn atalhos(session: &Session) -> std::collections::BTreeMap<String, String> {
    session.app().editor_preferences.hotkeys.clone()
}

/// Define o atalho do comando que o filtro deixou na página: clica "Definir" e aperta a combinação.
fn definir(session: &mut Session, modifiers: egui::Modifiers, key: egui::Key) {
    session.harness.get_by_label("Definir").click();
    session.settle();
    assert!(
        session.has_label("Pressione o atalho… (Esc cancela)"),
        "o clique em Definir entra no modo de captura"
    );
    session.key(modifiers, key);
}

fn fechar_configuracoes(session: &mut Session) {
    session.key(NONE, egui::Key::Escape);
    session.wait_for(|app| app.dialog.is_none());
}

fn reabrir(session: Session) -> Session {
    let Session { folder, harness } = session;
    drop(harness);
    let root = folder.path().to_path_buf();
    let harness = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
    let mut session = Session { folder, harness };
    session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
    session
}

#[test]
fn um_atalho_novo_dispara_o_comando_pelo_mesmo_caminho_da_paleta() {
    let mut session = Session::open();
    abrir_atalhos(&mut session, "nota recente");
    assert!(atalhos(&session).is_empty());
    definir(&mut session, ctrl_alt(), egui::Key::K);
    assert_eq!(
        atalhos(&session).get(RECENTE).map(String::as_str),
        Some("Ctrl+Alt+K")
    );
    assert!(
        session.has_label("Ctrl+Alt+K"),
        "a página mostra o atalho novo"
    );
    assert!(
        !session.has_label("Pressione o atalho…"),
        "a captura termina quando o atalho é aceito"
    );

    fechar_configuracoes(&mut session);
    assert!(session.app().dialog.is_none());
    session.key(ctrl_alt(), egui::Key::K);
    assert!(session.app().dialog == Some(Dialog::QuickOpen));
    assert!(
        session.app().recent_only,
        "Abrir nota recente, como na paleta"
    );
}

#[test]
fn reservado_do_editor_mostra_o_aviso_e_nao_grava() {
    let mut session = Session::open();
    abrir_atalhos(&mut session, "nota recente");
    definir(&mut session, CTRL, egui::Key::D);
    assert!(
        session.has_label("Reservado pelo editor"),
        "Ctrl+D é do editor (próxima ocorrência)"
    );
    assert!(atalhos(&session).is_empty(), "nada foi gravado");
    // A captura segue ligada: dá para tentar outra combinação.
    assert!(session.has_label("Pressione o atalho… (Esc cancela)"));
    session.key(CTRL | egui::Modifiers::SHIFT, egui::Key::B);
    assert!(session.has_label("Reservado pelo editor"));
    assert!(atalhos(&session).is_empty());
}

#[test]
fn atalho_que_exige_ctrl_ou_alt_recusa_a_tecla_solta() {
    let mut session = Session::open();
    abrir_atalhos(&mut session, "nota recente");
    definir(&mut session, NONE, egui::Key::K);
    assert!(
        session.has_label("Use Ctrl ou Alt"),
        "a tecla solta não serve"
    );
    assert!(atalhos(&session).is_empty());
    session.key(NONE, egui::Key::F7);
    assert_eq!(
        atalhos(&session).get(RECENTE).map(String::as_str),
        Some("F7")
    );
}

#[test]
fn atalho_de_outro_comando_diz_ja_usado_por_e_nao_grava() {
    let mut session = Session::open();
    // Um padrão: Ctrl+T é da "Nova aba".
    abrir_atalhos(&mut session, "nota recente");
    definir(&mut session, CTRL, egui::Key::T);
    assert!(session.has_label("Já usado por: Nova aba"));
    assert!(atalhos(&session).is_empty());
    // Um personalizado: dá o Ctrl+Alt+K à nota recente, depois tenta o mesmo em "favoritos".
    session.key(ctrl_alt(), egui::Key::K);
    assert_eq!(atalhos(&session).len(), 1);
    filtrar(&mut session, "mostrar favoritos");
    definir(&mut session, ctrl_alt(), egui::Key::K);
    assert!(session.has_label("Já usado por: Abrir nota recente"));
    assert_eq!(atalhos(&session).len(), 1, "o conflito não gravou nada");
    assert!(!atalhos(&session).contains_key("Show bookmarks"));
}

#[test]
fn tira_de_um_e_poe_no_outro() {
    let mut session = Session::open();
    abrir_atalhos(&mut session, "nova aba");
    session.harness.get_by_label("×").click();
    session.settle();
    assert_eq!(
        atalhos(&session).get("New tab").map(String::as_str),
        Some("")
    );
    filtrar(&mut session, "nota recente");
    definir(&mut session, CTRL, egui::Key::T);
    assert_eq!(
        atalhos(&session).get(RECENTE).map(String::as_str),
        Some("Ctrl+T")
    );
    fechar_configuracoes(&mut session);
    let abas = session.app().tabs.len();
    session.key(CTRL, egui::Key::T);
    assert_eq!(
        session.app().tabs.len(),
        abas,
        "Ctrl+T já não abre uma aba nova"
    );
    assert!(session.app().dialog == Some(Dialog::QuickOpen));
}

#[test]
fn restaurar_devolve_o_atalho_padrao() {
    let mut session = Session::open();
    abrir_atalhos(&mut session, "nova aba");
    definir(&mut session, ctrl_alt(), egui::Key::T);
    assert_eq!(
        atalhos(&session).get("New tab").map(String::as_str),
        Some("Ctrl+Alt+T")
    );
    fechar_configuracoes(&mut session);
    let abas = session.app().tabs.len();
    session.key(CTRL, egui::Key::T);
    assert_eq!(
        session.app().tabs.len(),
        abas,
        "o padrão Ctrl+T foi trocado"
    );
    session.key(ctrl_alt(), egui::Key::T);
    assert_eq!(
        session.app().tabs.len(),
        abas + 1,
        "o novo atalho abre a aba"
    );

    abrir_atalhos(&mut session, "nova aba");
    session.harness.get_by_label("Restaurar").click();
    session.settle();
    assert!(
        atalhos(&session).is_empty(),
        "restaurar limpa o personalizado"
    );
    fechar_configuracoes(&mut session);
    let abas = session.app().tabs.len();
    session.key(CTRL, egui::Key::T);
    assert_eq!(session.app().tabs.len(), abas + 1, "o Ctrl+T padrão voltou");
}

#[test]
fn esc_cancela_a_captura_sem_fechar_as_configuracoes() {
    let mut session = Session::open();
    abrir_atalhos(&mut session, "nota recente");
    session.harness.get_by_label("Definir").click();
    session.settle();
    assert!(session.has_label("Pressione o atalho… (Esc cancela)"));
    session.key(NONE, egui::Key::Escape);
    assert!(
        !session.has_label("Pressione o atalho…"),
        "a captura acabou"
    );
    assert!(
        session.app().dialog == Some(Dialog::Settings),
        "o Esc foi só da captura"
    );
    assert!(atalhos(&session).is_empty());
    // O Esc seguinte, sem captura, fecha as Configurações como sempre.
    fechar_configuracoes(&mut session);
}

#[test]
fn o_atalho_sobrevive_a_fechar_e_reabrir_o_app() {
    let mut session = Session::open();
    abrir_atalhos(&mut session, "nota recente");
    definir(&mut session, ctrl_alt(), egui::Key::K);
    fechar_configuracoes(&mut session);
    session.app_mut().persist_session();

    let mut session = reabrir(session);
    session.settle();
    assert_eq!(
        atalhos(&session).get(RECENTE).map(String::as_str),
        Some("Ctrl+Alt+K")
    );
    session.key(ctrl_alt(), egui::Key::K);
    assert!(session.app().dialog == Some(Dialog::QuickOpen));
    assert!(session.app().recent_only);
}

#[test]
fn os_atalhos_padrao_dos_outros_comandos_continuam_valendo() {
    let mut session = Session::open();
    abrir_atalhos(&mut session, "nota recente");
    definir(&mut session, ctrl_alt(), egui::Key::K);
    fechar_configuracoes(&mut session);
    let abas = session.app().tabs.len();
    session.key(CTRL, egui::Key::T);
    assert_eq!(
        session.app().tabs.len(),
        abas + 1,
        "Ctrl+T segue abrindo uma aba"
    );
    session.key(CTRL, egui::Key::Comma);
    assert!(
        session.app().dialog == Some(Dialog::Settings),
        "Ctrl+, segue abrindo as configurações"
    );
}

/// O aperto de uma tecla com Ctrl+Alt e, no mesmo quadro, o texto que ela escreveu: é o AltGr de um
/// teclado ABNT2 (AltGr+Q escreve "/"), não um atalho.
fn apertar_com_texto(session: &mut Session, key: egui::Key, texto: Option<&str>) {
    let evento = |pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: ctrl_alt(),
    };
    // Direto na entrada do quadro: o `step` da fila roda um quadro por evento, e o AltGr chega
    // com o aperto e o texto juntos.
    let entrada = &mut session.harness.input_mut().events;
    entrada.push(evento(true));
    if let Some(texto) = texto {
        entrada.push(egui::Event::Text(texto.to_owned()));
    }
    entrada.push(evento(false));
    session.settle();
}

#[test]
fn altgr_que_escreve_um_caractere_nao_dispara_o_atalho_e_o_texto_chega_ao_editor() {
    let mut session = Session::open();
    session.open_note("Home");
    session.command("Source editing");
    session.settle();
    session.key(CTRL, egui::Key::End);
    session
        .app_mut()
        .editor_preferences
        .hotkeys
        .insert("Toggle pin".into(), "Ctrl+Alt+Q".into());
    session.settle();
    let fixada = |session: &Session| session.app().tabs[session.app().active].pinned;
    let antes = session.active_text();

    // AltGr+Q no ABNT2: Ctrl+Alt+Q mais o "/". O comando não roda e o "/" entra na nota.
    apertar_com_texto(&mut session, egui::Key::Q, Some("/"));
    assert!(
        !fixada(&session),
        "o AltGr que escreve não dispara o atalho"
    );
    assert_eq!(
        session.active_text(),
        format!("{antes}/"),
        "o / chegou ao editor"
    );

    // Sem o texto é um atalho de verdade.
    apertar_com_texto(&mut session, egui::Key::Q, None);
    assert!(fixada(&session), "Ctrl+Alt+Q sem texto dispara");
    assert_eq!(session.active_text(), format!("{antes}/"));
}

#[test]
fn a_captura_recusa_a_combinacao_que_escreve_um_caractere() {
    let mut session = Session::open();
    abrir_atalhos(&mut session, "nota recente");
    session.harness.get_by_label("Definir").click();
    session.settle();
    apertar_com_texto(&mut session, egui::Key::Q, Some("/"));
    assert!(
        session
            .has_label("Essa combinação escreve um caractere neste teclado (AltGr); escolha outra"),
        "a captura explica a recusa"
    );
    assert!(atalhos(&session).is_empty(), "nada foi gravado");
    assert_eq!(
        session.app().dialog_input,
        "nota recente",
        "o / não foi para a busca"
    );
    assert!(
        session.has_label("Pressione o atalho… (Esc cancela)"),
        "segue capturando"
    );
    // Sem texto a mesma combinação serve.
    apertar_com_texto(&mut session, egui::Key::Q, None);
    assert_eq!(
        atalhos(&session).get(RECENTE).map(String::as_str),
        Some("Ctrl+Alt+Q")
    );
}

#[test]
fn com_texto_em_foco_so_disparam_os_atalhos_com_ctrl_ou_alt() {
    let mut session = Session::open();
    session.open_note("Home");
    session.command("Source editing");
    session.settle();
    session
        .app_mut()
        .editor_preferences
        .hotkeys
        .insert("Toggle pin".into(), "F7".into());
    session.settle();
    let ctx = session.app().ctx.clone();
    assert!(ctx.text_edit_focused(), "o editor de texto está em foco");
    let fixada = |session: &Session| session.app().tabs[session.app().active].pinned;
    assert!(!fixada(&session));
    session.key(NONE, egui::Key::F7);
    assert!(
        !fixada(&session),
        "F7 sozinho não dispara com o editor em foco"
    );

    // Com Ctrl ou Alt dispara, mesmo com o editor em foco, e uma vez só.
    session
        .app_mut()
        .editor_preferences
        .hotkeys
        .insert("Toggle pin".into(), "Ctrl+Alt+K".into());
    session.key(ctrl_alt(), egui::Key::K);
    assert!(
        fixada(&session),
        "Ctrl+Alt+K dispara com o editor em foco, uma vez"
    );

    // Fora do campo de texto a tecla de função dispara.
    session
        .app_mut()
        .editor_preferences
        .hotkeys
        .insert("Toggle pin".into(), "F7".into());
    ctx.memory_mut(|memory| {
        if let Some(id) = memory.focused() {
            memory.surrender_focus(id);
        }
    });
    session.settle();
    assert!(!ctx.text_edit_focused());
    session.key(NONE, egui::Key::F7);
    assert!(
        !fixada(&session),
        "F7 desafixou: dispara fora do campo de texto"
    );
}

/// A linha da paleta (um botão) com o nome e o atalho no mesmo rótulo (a dica "Nova aba · Ctrl+T"
/// do botão da barra não conta).
fn linha_com(session: &Session, nome: &str, atalho: &str) -> bool {
    session
        .harness
        .query_all_by_label_contains(nome)
        .any(|node| {
            node.accesskit_node()
                .label()
                .is_some_and(|label| !label.contains('·') && label.contains(atalho))
        })
}

#[test]
fn a_paleta_mostra_o_atalho_que_vale() {
    let mut session = Session::open();
    // Sem mudança, "Nova aba" mostra o padrão (o rótulo exato, não a dica do botão da barra).
    session.key(CTRL, egui::Key::P);
    session.type_text("nova aba");
    assert!(linha_com(&session, "Nova aba", "Ctrl+T"));
    session.key(NONE, egui::Key::Escape);
    session.wait_for(|app| app.dialog.is_none());

    session
        .app_mut()
        .editor_preferences
        .hotkeys
        .insert(RECENTE.into(), "Ctrl+Alt+K".into());
    session
        .app_mut()
        .editor_preferences
        .hotkeys
        .insert("New tab".into(), "".into());
    session.key(CTRL, egui::Key::P);
    session.type_text("nota recente");
    assert!(
        linha_com(&session, "nota recente", "Ctrl+Alt+K"),
        "o atalho novo aparece na paleta"
    );
    session.key(NONE, egui::Key::Escape);
    session.wait_for(|app| app.dialog.is_none());
    session.key(CTRL, egui::Key::P);
    session.type_text("nova aba");
    assert!(
        session.has_label("Nova aba") && !linha_com(&session, "Nova aba", "Ctrl+T"),
        "o padrão retirado some da paleta"
    );
}

#[test]
fn preferencias_antigas_sem_atalhos_abrem_e_os_atalhos_voltam_do_disco() {
    use crate::app::settings_ui::EditorPreferences;
    let antigas: EditorPreferences =
        serde_json::from_str(r#"{"reading_view":true,"word_goal":5}"#).unwrap();
    assert!(antigas.hotkeys.is_empty());
    assert!(antigas.reading_view);
    let mut novas = EditorPreferences::default();
    novas.hotkeys.insert(RECENTE.into(), "Ctrl+Alt+K".into());
    let texto = serde_json::to_string(&novas).unwrap();
    let lidas: EditorPreferences = serde_json::from_str(&texto).unwrap();
    assert!(lidas == novas);
}

/// Grava as capturas da página com um atalho personalizado e com o aviso de conflito em
/// `RUSTIDIAN_PRINTS_DIR`, para olhar a página.
#[test]
#[ignore = "UX: grava as capturas da página de atalhos; precisa de RUSTIDIAN_PRINTS_DIR"]
fn capturas_da_pagina_de_atalhos() {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    );
    std::fs::create_dir_all(&dir).expect("pasta das capturas");
    for dark in [false, true] {
        let rotulo = if dark { "escuro" } else { "claro" };
        let mut session = Session::open();
        let ctx = session.app().ctx.clone();
        let appearance = crate::theme::Appearance::from_dark(dark);
        session.app_mut().appearance = appearance;
        crate::theme::apply_appearance(&ctx, appearance);
        session.app_mut().dark = dark;
        session.command("Open settings");
        session.wait_for(|app| app.dialog == Some(Dialog::Settings));
        filtrar(&mut session, "abrir");
        session.wait_for(|app| app.settings_page == settings_ui::Page::Hotkeys);
        // Um atalho personalizado e, na primeira linha, a captura que esbarra nele (o aviso).
        session
            .app_mut()
            .editor_preferences
            .hotkeys
            .insert(RECENTE.into(), "Ctrl+Alt+K".into());
        session.settle();
        let primeiro = session
            .harness
            .query_all_by_label("Definir")
            .next()
            .expect("um botão Definir");
        primeiro.click();
        session.settle();
        session.key(ctrl_alt(), egui::Key::K);
        gravar_captura(&mut session, &dir.join(format!("atalhos-{rotulo}.png")));
    }
}

/// Duas renderizações, como em `prints.rs`: a primeira põe no atlas as letras recém-aparecidas.
fn gravar_captura(session: &mut Session, arquivo: &std::path::Path) {
    session.settle();
    let _ = session.harness.render();
    session.settle();
    let image = session.harness.render().expect("renderização com wgpu");
    image.save(arquivo).expect("gravar o PNG");
    eprintln!("gravado: {}", arquivo.display());
}
