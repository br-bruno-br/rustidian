//! UPSTREAM-27 F-H: o desenho do Excalidraw **só para ver**. Abrir mostra a figura, zoom, mover e
//! "Ajustar" funcionam, "Ver como Markdown" volta ao editor, o desenho aparece embutido na
//! Leitura e é exportado em SVG; nada disso grava o arquivo.

use super::*;
use rustidian::excalidraw::vista::Estado;

const DESENHO: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/com-imagem.excalidraw.md"
));
const RECIBO: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/Anexos/recibo.png"
));
const ARQUIVO: &str = "Desenho.excalidraw.md";
const EMBUTIDO: &str = "Desenho do Excalidraw: Desenho.excalidraw";

fn cofre() -> Session {
    Session::open_with(&[
        (ARQUIVO, DESENHO.as_bytes()),
        ("Anexos/recibo.png", RECIBO),
        (
            "Com desenho.md",
            b"# Com desenho\n\n![[Desenho.excalidraw]]\n",
        ),
    ])
}

fn abrir(session: &mut Session, nome: &str) {
    session.app_mut().open_note(Path::new(nome));
    session.settle();
}

fn visao(session: &Session) -> View {
    let app = session.app();
    app.tabs[app.active].view
}

fn mostrando_figura(session: &Session) -> bool {
    let app = session.app();
    app.tabs[app.active].is_drawing_tab()
}

fn estado(session: &Session) -> &Estado {
    let app = session.app();
    app.desenhos
        .estado(app.tabs[app.active].id())
        .expect("aba de desenho")
}

fn botao(session: &mut Session, pos: egui::Pos2, button: egui::PointerButton, pressed: bool) {
    session.harness.event(egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    });
    session.harness.step();
}

fn arrastar(session: &mut Session, de: egui::Pos2, delta: egui::Vec2, button: egui::PointerButton) {
    session.harness.event(egui::Event::PointerMoved(de));
    session.harness.step();
    botao(session, de, button, true);
    session.harness.event(egui::Event::PointerMoved(de + delta));
    session.harness.step();
    botao(session, de + delta, button, false);
    session.settle();
}

fn espaco(session: &mut Session, pressed: bool) {
    session.harness.event(egui::Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    session.harness.step();
}

fn no_disco(session: &Session, nome: &str) -> Vec<u8> {
    std::fs::read(session.path(nome)).expect("o desenho no cofre")
}

#[test]
fn abre_desenhado_navega_e_fecha_sem_gravar_nada() {
    let mut session = cofre();
    abrir(&mut session, ARQUIVO);
    assert!(mostrando_figura(&session));
    assert!(session.has_label("Ver como Markdown"));
    // A moldura, a imagem e o texto.
    assert_eq!(estado(&session).itens(), 3);
    assert!(estado(&session).erro().is_none());

    let centro = estado(&session).area().center();
    session.harness.event(egui::Event::PointerMoved(centro));
    session.settle();
    let antes = estado(&session).zoom();
    // Ctrl+roda e pinça chegam à vista como zoom.
    session.harness.event(egui::Event::Zoom(1.5));
    session.settle();
    let ampliado = estado(&session).zoom();
    assert!(ampliado > antes, "zoom {antes} → {ampliado}");

    let pan = estado(&session).pan();
    arrastar(
        &mut session,
        centro,
        egui::vec2(90.0, 45.0),
        egui::PointerButton::Middle,
    );
    let movido = estado(&session).pan();
    assert!(
        movido[0] < pan[0] && movido[1] < pan[1],
        "{pan:?} → {movido:?}"
    );

    espaco(&mut session, true);
    arrastar(
        &mut session,
        centro,
        egui::vec2(-60.0, 0.0),
        egui::PointerButton::Primary,
    );
    espaco(&mut session, false);
    assert!(estado(&session).pan()[0] > movido[0]);

    session.click_label("Ajustar");
    session.settle();
    assert_eq!(estado(&session).zoom(), antes);

    let app = session.app();
    assert!(!app.tabs[app.active].document.dirty());
    session.key(CTRL, egui::Key::W);
    assert!(
        !session
            .app()
            .tabs
            .iter()
            .any(|tab| tab.document.path.ends_with(ARQUIVO))
    );
    assert_eq!(no_disco(&session, ARQUIVO), DESENHO.as_bytes());
}

#[test]
fn ver_como_markdown_abre_o_editor_e_ctrl_e_volta_ao_desenho() {
    let mut session = cofre();
    abrir(&mut session, ARQUIVO);
    session.click_label("Ver como Markdown");
    session.settle();
    assert_eq!(visao(&session), View::Source);
    assert_eq!(session.active_text(), DESENHO);
    session.key(CTRL, egui::Key::E);
    assert!(mostrando_figura(&session));
    // Trocar de nota devolve os modos normais de uma nota.
    abrir(&mut session, "Home.md");
    assert_ne!(visao(&session), View::Read);
    assert_eq!(no_disco(&session, ARQUIVO), DESENHO.as_bytes());
}

#[test]
fn desenho_quebrado_mostra_o_erro_e_deixa_ver_como_markdown() {
    macro_rules! quebrado {
        ($nome:literal) => {
            (
                concat!($nome, ".excalidraw.md"),
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/fixtures/excalidraw/",
                    $nome,
                    ".excalidraw.md"
                )),
            )
        };
    }
    let casos = [
        quebrado!("json-invalido"),
        quebrado!("comprimido-truncado"),
        quebrado!("sem-bloco"),
        quebrado!("sem-elements"),
        quebrado!("bloco-aberto"),
    ];
    let arquivos: Vec<(&str, &[u8])> = casos
        .iter()
        .map(|(nome, texto)| (*nome, texto.as_bytes()))
        .collect();
    let mut session = Session::open_with(&arquivos);
    for (nome, texto) in casos {
        abrir(&mut session, nome);
        assert!(mostrando_figura(&session), "{nome}");
        assert!(estado(&session).erro().is_some(), "{nome}");
        assert!(
            session.has_label("Não foi possível abrir o desenho"),
            "{nome}"
        );
        session.click_label("Ver como Markdown");
        session.settle();
        assert_eq!(visao(&session), View::Source, "{nome}");
        assert_eq!(no_disco(&session, nome), texto.as_bytes(), "{nome}");
    }
}

#[test]
fn o_frontmatter_que_pede_markdown_abre_no_editor() {
    let texto = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/excalidraw/abrir-md.excalidraw.md"
    ));
    let mut session = Session::open_with(&[("Notas.excalidraw.md", texto.as_bytes())]);
    abrir(&mut session, "Notas.excalidraw.md");
    assert_eq!(visao(&session), View::Source);
}

#[test]
fn o_desenho_embutido_aparece_na_leitura_e_o_clique_abre() {
    let mut session = cofre();
    abrir(&mut session, "Com desenho.md");
    session.key(CTRL, egui::Key::E);
    assert_eq!(visao(&session), View::Read);
    assert!(session.has_label(EMBUTIDO));
    session.click_label(EMBUTIDO);
    session.wait_for(|app| {
        app.tabs
            .get(app.active)
            .is_some_and(|tab| tab.document.path.ends_with(ARQUIVO))
    });
    assert!(mostrando_figura(&session));
    assert_eq!(no_disco(&session, ARQUIVO), DESENHO.as_bytes());
}

#[test]
fn exportar_grava_o_svg_no_arquivo_escolhido_com_a_imagem_dentro() {
    let mut session = cofre();
    abrir(&mut session, ARQUIVO);
    let saida = tempfile::tempdir().expect("pasta de saída");
    let destino = saida.path().join("Desenho.svg");
    session.app_mut().desenhos.exportacao.saida_forcada = Some(destino.clone());

    session.click_label("Exportar SVG…");
    session.wait_for(|app| app.status.starts_with("Exportado:"));

    let svg = std::fs::read_to_string(&destino).expect("o SVG foi gravado");
    assert!(svg.contains("<svg "), "{svg}");
    assert!(svg.contains("Recibo do mercado"), "{svg}");
    assert!(svg.contains("data:image/png;base64,"), "{svg}");
    assert!(session.app().error.is_none());
    assert_eq!(no_disco(&session, ARQUIVO), DESENHO.as_bytes());
}
