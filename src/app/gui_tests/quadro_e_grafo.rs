//! O quadro do diagrama (mãozinha, zoom, tela cheia) e o grafo por assunto, com os vizinhos
//! acompanhando o arrasto.
use super::prints_readme::{abrir, cofre_do_grafo, gravar, leitura};
use super::*;
use crate::theme::palette::Palette;

const NONE: egui::Modifiers = egui::Modifiers::NONE;

/// Um fluxograma alto, que não cabe no quadro.
fn fluxo() -> String {
    let mut text = "# Processo\n\nAntes.\n\n```mermaid\nflowchart TD\n".to_owned();
    for passo in 0..14 {
        text.push_str(&format!(
            "    P{passo}[Passo {passo}] --> P{}[Passo {}]\n",
            passo + 1,
            passo + 1
        ));
    }
    text.push_str("    P3 -->|não| P1\n    P8 -->|refazer| P5\n```\n\nDepois do diagrama.\n");
    text
}

fn ponteiro(session: &mut Session, pos: egui::Pos2, pressed: Option<bool>) {
    session.harness.event(egui::Event::PointerMoved(pos));
    if let Some(pressed) = pressed {
        session.harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: NONE,
        });
    }
    session.harness.step();
}

/// O que o botão do meio (a porcentagem) mostra agora.
fn zoom(session: &Session) -> i32 {
    (10..=800)
        .find(|value| {
            session
                .harness
                .query_all_by_label(&format!("{value}%"))
                .next()
                .is_some()
        })
        .expect("a porcentagem do quadro")
}

fn esperar_quadro(session: &mut Session) {
    for _ in 0..1000 {
        session.harness.step();
        if session.has_label("Aproximar") {
            session.settle();
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("o quadro do diagrama não apareceu");
}

fn botao(session: &Session, rotulo: &str) -> egui::Rect {
    session
        .harness
        .query_all_by_label(rotulo)
        .next()
        .unwrap_or_else(|| panic!("sem o botão {rotulo}"))
        .rect()
}

#[test]
fn o_quadro_na_leitura_tem_zoom_ajuste_e_tela_cheia_que_o_esc_fecha() {
    let text = fluxo();
    let mut session = abrir(&[("Fluxo.md", &text)], Palette::MidnightIce, true);
    leitura(&mut session, "Fluxo.md");
    esperar_quadro(&mut session);
    let before = zoom(&session);
    session.click_label("Aproximar");
    let closer = zoom(&session);
    assert!(closer > before, "{closer} > {before}");
    session.click_label("Afastar");
    session.click_label("Afastar");
    assert!(zoom(&session) < before);
    // A porcentagem mostra o diagrama inteiro.
    let label = format!("{}%", zoom(&session));
    session.click_label(&label);
    assert!(zoom(&session) < before, "inteiro é menor que legível");

    session.click_label("Tela cheia");
    esperar_quadro(&mut session);
    let ctx = session.app().ctx.clone();
    assert!(crate::diagram_view::is_full(&ctx));
    session.key(NONE, egui::Key::Escape);
    assert!(!crate::diagram_view::is_full(&ctx));
    // E pelo botão.
    session.click_label("Tela cheia");
    assert!(crate::diagram_view::is_full(&ctx));
    session.click_label("Fechar tela cheia");
    assert!(!crate::diagram_view::is_full(&ctx));
    assert_eq!(session.active_text(), text, "só olhar não muda a nota");
}

#[test]
fn na_edicao_ao_vivo_arrastar_anda_no_diagrama_e_o_clique_mostra_o_codigo() {
    let text = fluxo();
    let mut session = abrir(&[("Fluxo.md", &text)], Palette::MidnightIce, true);
    session.app_mut().open_note(Path::new("Fluxo.md"));
    session.settle();
    session.command("Live preview");
    esperar_quadro(&mut session);
    let frame = botao(&session, "Tela cheia").left_bottom() + egui::vec2(-200.0, 120.0);
    ponteiro(&mut session, frame, Some(true));
    for step in 1..=5 {
        ponteiro(
            &mut session,
            frame + egui::vec2(0.0, -20.0 * step as f32),
            None,
        );
    }
    ponteiro(&mut session, frame + egui::vec2(0.0, -100.0), Some(false));
    session.settle();
    assert!(session.has_label("Aproximar"), "arrastar não abre o código");
    ponteiro(&mut session, frame, Some(true));
    ponteiro(&mut session, frame, Some(false));
    session.settle();
    assert!(!session.has_label("Aproximar"), "o clique abre o código");
    assert_eq!(session.active_text(), text);
}

#[test]
fn em_tela_cheia_os_atalhos_nao_agem_atras_e_o_esc_nao_fecha_a_busca() {
    let text = fluxo();
    let mut session = abrir(&[("Fluxo.md", &text)], Palette::MidnightIce, true);
    leitura(&mut session, "Fluxo.md");
    esperar_quadro(&mut session);
    session.key(CTRL, egui::Key::F);
    session.settle();
    assert!(session.app().find.open);
    session.click_label("Tela cheia");
    let ctx = session.app().ctx.clone();
    assert!(crate::diagram_view::is_full(&ctx));
    let (tabs, view) = (session.app().tabs.len(), session.app().view());
    for key in [egui::Key::W, egui::Key::N, egui::Key::E, egui::Key::P] {
        session.key(CTRL, key);
    }
    session.key(NONE, egui::Key::F2);
    assert_eq!(session.app().tabs.len(), tabs);
    assert!(session.app().view() == view && session.app().dialog.is_none());
    session.key(NONE, egui::Key::Escape);
    assert!(!crate::diagram_view::is_full(&ctx), "um Esc basta");
    assert!(session.app().find.open, "a busca continua como estava");
}

#[test]
fn em_tela_cheia_ainda_da_para_sair_do_app() {
    let text = fluxo();
    let mut session = abrir(&[("Fluxo.md", &text)], Palette::MidnightIce, true);
    leitura(&mut session, "Fluxo.md");
    esperar_quadro(&mut session);
    session.click_label("Tela cheia");
    session.key(CTRL, egui::Key::Q);
    assert!(session.app().pending.is_some());
    // O Esc é da pergunta, que está por cima; a tela cheia continua.
    session.key(NONE, egui::Key::Escape);
    assert!(session.app().pending.is_none());
    assert!(crate::diagram_view::is_full(&session.app().ctx));
}

#[test]
fn o_zoom_de_um_diagrama_nao_muda_quando_outro_esta_em_edicao() {
    let bloco = "```mermaid\nflowchart LR\n    A[Um] --> B[Dois]\n```\n";
    let text = format!("Topo\n\n{bloco}\nMeio\n\n{bloco}");
    let mut session = abrir(&[("Dois.md", &text)], Palette::MidnightIce, true);
    session.app_mut().open_note(Path::new("Dois.md"));
    session.settle();
    session.command("Live preview");
    esperar_quadro(&mut session);
    session.wait_for(|app| !app.ctx.has_pending_images());
    let quadros = |session: &Session| {
        session
            .harness
            .query_all_by_label("Aproximar")
            .map(|node| node.rect())
            .collect::<Vec<_>>()
    };
    assert_eq!(quadros(&session).len(), 2);
    let second = quadros(&session)[1].center();
    ponteiro(&mut session, second, Some(true));
    ponteiro(&mut session, second, Some(false));
    session.settle();
    assert!(session.has_label("125%") && session.has_label("100%"));
    // O clique no primeiro abre o código dele; o segundo continua com o zoom.
    let first = quadros(&session)[0].left_bottom() + egui::vec2(-200.0, 30.0);
    ponteiro(&mut session, first, Some(true));
    ponteiro(&mut session, first, Some(false));
    session.settle();
    assert_eq!(quadros(&session).len(), 1);
    assert!(session.has_label("125%"));
}

fn grafo() -> Session {
    let notas = cofre_do_grafo();
    let cofre: Vec<(&str, &str)> = notas
        .iter()
        .map(|(nome, texto)| (nome.as_str(), texto.as_str()))
        .collect();
    let mut session = abrir(&cofre, Palette::MidnightIce, true);
    session.app_mut().open_global_graph();
    session.settle();
    session.wait_for(|app| app.graph.test_node_at("Jardim.md").is_some());
    session.settle();
    session
}

fn onde(session: &Session, nota: &str) -> egui::Pos2 {
    session.app().graph.test_node_at(nota).expect(nota)
}

/// Aperta sobre a nota e leva o ponteiro por `delta`, sem soltar.
fn arrastar(session: &mut Session, nota: &str, delta: egui::Vec2) -> egui::Pos2 {
    let from = onde(session, nota);
    ponteiro(session, from, Some(true));
    for step in 1..=8 {
        ponteiro(session, from + delta * (step as f32 / 8.0), None);
    }
    from + delta
}

#[test]
fn arrastar_uma_nota_leva_as_ligadas_e_o_esc_devolve_tudo() {
    let mut session = grafo();
    let (hub, leaf) = (onde(&session, "Jardim.md"), onde(&session, "Manjericão.md"));
    // Para dentro da tela: à esquerda fica a borda do painel lateral, que também se arrasta.
    let delta = egui::vec2(60.0, 90.0);
    let end = arrastar(&mut session, "Jardim.md", delta);
    assert!(onde(&session, "Jardim.md").distance(end) < 2.0);
    ponteiro(&mut session, end, Some(false));
    session.wait_for(|app| !app.graph.test_following());
    let moved = onde(&session, "Manjericão.md") - leaf;
    assert!(
        moved.dot(delta.normalized()) > 40.0,
        "a folha andou {moved:?}"
    );
    assert!(onde(&session, "Jardim.md").distance(end) < 2.0);

    let (hub2, leaf2) = (onde(&session, "Jardim.md"), onde(&session, "Manjericão.md"));
    let end = arrastar(&mut session, "Jardim.md", -delta);
    assert!(onde(&session, "Jardim.md").distance(end) < 2.0);
    session.key(NONE, egui::Key::Escape);
    ponteiro(&mut session, end, Some(false));
    session.settle();
    assert!(onde(&session, "Jardim.md").distance(hub2) < 0.5);
    assert!(onde(&session, "Manjericão.md").distance(leaf2) < 0.5);
    assert!(hub.distance(hub2) > 50.0);
}

#[test]
fn com_a_opcao_desligada_so_a_nota_arrastada_se_move() {
    let mut session = grafo();
    session.app_mut().graph.test_set_follow(false);
    let leaf = onde(&session, "Manjericão.md");
    let end = arrastar(&mut session, "Jardim.md", egui::vec2(-90.0, 60.0));
    ponteiro(&mut session, end, Some(false));
    session.settle();
    assert!(onde(&session, "Jardim.md").distance(end) < 2.0);
    assert!(onde(&session, "Manjericão.md").distance(leaf) < 0.5);
}

/// Capturas para o olho.
#[test]
#[ignore = "gera imagens; roda no prints.yml"]
fn prints_readme_quadro_do_diagrama() {
    let text = fluxo();
    for escuro in [false, true] {
        let tema = if escuro { "escuro" } else { "claro" };
        let mut session = abrir(&[("Fluxo.md", &text)], Palette::MidnightIce, escuro);
        leitura(&mut session, "Fluxo.md");
        esperar_quadro(&mut session);
        gravar(&mut session, &format!("diagrama-quadro-{tema}.png"));
        session.click_label("Tela cheia");
        gravar(&mut session, &format!("diagrama-tela-cheia-{tema}.png"));
    }
}

#[test]
#[ignore = "gera imagens; roda no prints.yml"]
fn prints_readme_grafo_assuntos() {
    let mut session = grafo();
    gravar(&mut session, "grafo-assuntos.png");
    let _ = arrastar(&mut session, "Jardim.md", egui::vec2(60.0, 90.0));
    let _ = session.harness.render();
    gravar(&mut session, "grafo-arrastando.png");
    super::prints_readme::vestir(&mut session, Palette::MidnightIce, false);
    gravar(&mut session, "grafo-assuntos-claro.png");
}
