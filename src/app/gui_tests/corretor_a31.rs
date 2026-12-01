//! Pendência A31 (UX v1, decisão do dono): o menu do corretor ortográfico abre embaixo da linha
//! da palavra errada e não a cobre; se não couber embaixo, abre em cima. Tudo roda no harness do
//! `egui_kittest`, sem janela e sem mexer no mouse ou no teclado reais.
//!
//! O dicionário é um de brinquedo gravado numa pasta descartável (o VERO do usuário não entra,
//! e o teste não depende de baixar nada). O retângulo do menu vem do próprio editor
//! (`spell_menu_rect`), o da palavra é onde o corretor a sublinhou (`spell_rects`).
//!
//! Capturas (ignorado no `cargo test`):
//! `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian a31_capturas -- --ignored`

use super::*;

const AFF: &str = "SET UTF-8\nTRY aeiosrntlcdmpug\nSFX S Y 1\nSFX S 0 s .\n";
const DIC: &str = "14\ncasa/S\njardim/S\nbolo/S\ncachorro/S\ncorreu\ncomeu\npelo\nda\nde\ne\no\na\nvizinha\npara\n";

/// A palavra errada de todos os textos: uma letra trocada de "jardim".
const ERRADA: &str = "jardin";

/// Uma sessão com o corretor ligado no dicionário de brinquedo, a nota `Nota` aberta no modo
/// pedido e o tema pedido.
fn sessao(size: egui::Vec2, dark: bool, texto: &str, modo: &str) -> Session {
    isolate_user_state();
    let folder = tempfile::tempdir().expect("cofre temporário");
    std::fs::write(folder.path().join("Nota.md"), texto).expect("nota");
    let root = folder.path().to_path_buf();
    let harness = Harness::builder()
        .with_size(size)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
    let mut session = Session { folder, harness };
    session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
    let ctx = session.app().ctx.clone();
    let appearance = crate::theme::Appearance::from_dark(dark);
    session.app_mut().appearance = appearance;
    crate::theme::apply_appearance(&ctx, appearance);
    session.app_mut().dark = dark;
    // O corretor com o dicionário de brinquedo (a lista pessoal também fica na pasta dele).
    let dicionario = tempfile::tempdir().expect("pasta do dicionário").keep();
    std::fs::write(dicionario.join("pt_BR.aff"), AFF).expect("pt_BR.aff");
    std::fs::write(dicionario.join("pt_BR.dic"), DIC).expect("pt_BR.dic");
    session.app_mut().editor.spelling =
        rustidian::spell::SpellService::new(Some(dicionario), &rustidian::spell::PT_BR);
    session.edit("Nota", modo);
    session.wait_for(|app| app.editor.spelling.active());
    session.settle();
    session
}

/// Os retângulos de todas as ocorrências da palavra errada que o corretor sublinhou.
fn sublinhadas(session: &mut Session) -> Vec<egui::Rect> {
    for _ in 0..600 {
        session.harness.step();
        let app = session.app();
        let tab = &app.tabs[app.active];
        let rects: Vec<egui::Rect> = app
            .editor
            .spell_rects()
            .iter()
            .filter(|(bytes, _)| tab.document.text.get(bytes.clone()) == Some(ERRADA))
            .map(|(_, rect)| *rect)
            .collect();
        if !rects.is_empty() {
            return rects;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("o corretor não sublinhou {ERRADA}");
}

/// Botão direito no meio de `rect`.
fn botao_direito(session: &mut Session, rect: egui::Rect) {
    let pos = rect.center();
    session.harness.event(egui::Event::PointerMoved(pos));
    session.harness.step();
    for pressed in [true, false] {
        session.harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        session.harness.step();
    }
    session.settle();
}

/// O retângulo do menu aberto.
fn menu(session: &Session) -> egui::Rect {
    session
        .app()
        .editor
        .spell_menu_rect()
        .expect("o menu do corretor abriu")
}

/// O menu não toca a palavra, cabe inteiro na janela e fica `onde` dela.
#[track_caller]
fn confere(session: &Session, palavra: egui::Rect, tela: egui::Vec2, onde: Onde) {
    let menu = menu(session);
    let janela = egui::Rect::from_min_size(egui::Pos2::ZERO, tela);
    assert!(
        !menu.intersects(palavra),
        "o menu {menu:?} cobre a palavra {palavra:?}"
    );
    assert!(
        janela.contains_rect(menu),
        "o menu {menu:?} sai da janela {janela:?}"
    );
    match onde {
        Onde::Embaixo => assert!(
            menu.min.y >= palavra.max.y,
            "o menu {menu:?} começa acima do fim da linha {palavra:?}"
        ),
        Onde::EmCima => assert!(
            menu.max.y <= palavra.min.y,
            "o menu {menu:?} passa do começo da linha {palavra:?}"
        ),
    }
}

#[derive(Clone, Copy)]
enum Onde {
    Embaixo,
    EmCima,
}

const TELA: egui::Vec2 = egui::vec2(1280.0, 800.0);
/// Uma janela estreita: o menu não cabe à direita do começo da palavra.
const ESTREITA: egui::Vec2 = egui::vec2(760.0, 1000.0);

const CURTA: &str = "# Nota

O cachorro correu pelo jardin e comeu o bolo da vizinha.
";

#[test]
fn a31_o_menu_abre_embaixo_da_linha_e_nao_cobre_a_palavra_ao_vivo_e_na_fonte_nos_dois_temas() {
    for modo in ["Live preview", "Source editing"] {
        for dark in [false, true] {
            let mut session = sessao(TELA, dark, CURTA, modo);
            let palavra = sublinhadas(&mut session)[0];
            botao_direito(&mut session, palavra);
            confere(&session, palavra, TELA, Onde::Embaixo);
            // O menu é o do corretor: as sugestões vêm no alto.
            assert!(session.has_label("Sugestões"), "{modo}, escuro={dark}");
        }
    }
}

/// Tira o cursor de dentro da palavra errada (com ele ali o corretor espera a pausa da digitação,
/// que no harness não passa porque o relógio fica parado).
fn cursor_para_tras(session: &mut Session, vezes: usize) {
    for _ in 0..vezes {
        session.key(egui::Modifiers::NONE, egui::Key::ArrowLeft);
    }
}

/// Uma nota longa cuja última linha, colada no pé da janela, tem a palavra errada.
fn nota_longa() -> String {
    let mut texto = String::from(
        "# Nota

",
    );
    for _ in 0..60 {
        texto.push_str(
            "O cachorro correu pelo jardim e comeu o bolo da vizinha.

",
        );
    }
    texto.push_str("O cachorro correu pelo jardin");
    texto
}

#[test]
fn a31_na_ultima_linha_visivel_o_menu_abre_em_cima_sem_cobrir_a_palavra() {
    for modo in ["Live preview", "Source editing"] {
        for dark in [false, true] {
            let mut session = sessao(TELA, dark, &nota_longa(), modo);
            session.key(CTRL, egui::Key::End);
            cursor_para_tras(&mut session, 12);
            let palavra = *sublinhadas(&mut session)
                .last()
                .expect("a palavra errada está na tela");
            botao_direito(&mut session, palavra);
            confere(&session, palavra, TELA, Onde::EmCima);
        }
    }
}

#[test]
fn a31_perto_da_borda_direita_o_menu_continua_na_janela_e_fora_da_palavra() {
    // Uma linha por tamanho: a palavra errada cai em colunas diferentes, até a mais à direita.
    let mut texto = String::from(
        "# Nota

",
    );
    for casas in 0..16 {
        texto.push_str(&"casa ".repeat(casas));
        texto.push_str(ERRADA);
        texto.push_str(
            "

",
        );
    }
    for modo in ["Live preview", "Source editing"] {
        let mut session = sessao(ESTREITA, false, &texto, modo);
        let palavra = sublinhadas(&mut session)
            .into_iter()
            .max_by(|a, b| a.max.x.total_cmp(&b.max.x))
            .expect("alguma palavra");
        botao_direito(&mut session, palavra);
        // O cenário é mesmo o da borda: o menu não cabe à direita do começo da palavra.
        let aberto = menu(&session);
        assert!(
            palavra.min.x + aberto.width() > ESTREITA.x,
            "a palavra {palavra:?} não está perto da borda de {ESTREITA:?} ({modo})"
        );
        confere(&session, palavra, ESTREITA, Onde::Embaixo);
    }
}

#[test]
fn a31_na_leitura_nao_ha_corretor() {
    let mut session = sessao(TELA, false, CURTA, "Live preview");
    let palavra = sublinhadas(&mut session)[0];
    session.command("Reading view");
    session.settle();
    botao_direito(&mut session, palavra);
    assert!(
        !session.has_label("Sugestões"),
        "a leitura não tem menu do corretor"
    );
}

#[test]
#[ignore = "gera PNGs; precisa de RUSTIDIAN_PRINTS_DIR"]
fn a31_capturas() {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    );
    std::fs::create_dir_all(&dir).expect("pasta dos prints");
    let longa = nota_longa();
    let casos: [(&str, &str, &str, bool, bool); 4] = [
        ("meio-claro", CURTA, "Live preview", false, false),
        ("meio-escuro", CURTA, "Live preview", true, false),
        ("fonte-claro", CURTA, "Source editing", false, false),
        (
            "ultima-linha-claro",
            longa.as_str(),
            "Live preview",
            false,
            true,
        ),
    ];
    for (nome, texto, modo, dark, fim) in casos {
        let mut session = sessao(TELA, dark, texto, modo);
        if fim {
            session.key(CTRL, egui::Key::End);
            cursor_para_tras(&mut session, 12);
        }
        let palavra = *sublinhadas(&mut session).last().expect("palavra");
        botao_direito(&mut session, palavra);
        session.settle();
        let _ = session.harness.render();
        session.settle();
        let image = session.harness.render().expect("renderização com wgpu");
        image.save(dir.join(format!("{nome}.png"))).expect("PNG");
    }
}
