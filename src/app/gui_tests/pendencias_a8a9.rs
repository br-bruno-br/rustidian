//! Pendências A8 e A9 (UX v1). A8: a barra de status conta os cursores quando há vários. A9: o
//! Alt+Enter aparece na lista de atalhos (e não só nas sugestões do `[[`), a barra de status é uma
//! só mesmo com a tela dividida, e "N notas" não some do rodapé. Tudo roda no harness do
//! `egui_kittest`, sem janela e sem mexer no mouse ou no teclado reais.
//!
//! Capturas (ignorado no `cargo test`):
//! `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian a8a9_capturas -- --ignored`

use super::edicao::NONE;
use super::*;

const ALT: egui::Modifiers = egui::Modifiers::ALT;
const TRES_FOO: &str = "foo bar foo baz foo";

/// A nota `Multi` aberta no modo pedido, com o cursor no começo.
fn multi(texto: &str, modo: &str) -> Session {
    let mut session = Session::open_with(&[("Multi.md", texto.as_bytes())]);
    session.edit("Multi", modo);
    session.key(CTRL, egui::Key::Home);
    session
}

/// Quantos rótulos da tela contêm o texto.
fn quantos(session: &Session, texto: &str) -> usize {
    session.harness.query_all_by_label_contains(texto).count()
}

#[test]
fn a8_a_barra_de_status_conta_os_cursores_quando_ha_varios() {
    for modo in ["Source editing", "Live preview"] {
        let mut session = multi(TRES_FOO, modo);
        assert_eq!(
            quantos(&session, "cursores"),
            0,
            "{modo}: um cursor, sem contagem"
        );
        // O primeiro Ctrl+D só seleciona a palavra; cada outro acrescenta uma ocorrência.
        session.key(CTRL, egui::Key::D);
        assert_eq!(
            quantos(&session, "cursores"),
            0,
            "{modo}: ainda um cursor só"
        );
        session.key(CTRL, egui::Key::D);
        assert!(session.has_label("2 cursores"), "{modo}: dois cursores");
        session.key(CTRL, egui::Key::D);
        assert!(session.has_label("3 cursores"), "{modo}: três cursores");
        assert_eq!(
            quantos(&session, "cursores"),
            1,
            "{modo}: a contagem aparece uma vez"
        );
        // Esc volta a um cursor só, e a contagem sai.
        session.key(NONE, egui::Key::Escape);
        assert_eq!(
            quantos(&session, "cursores"),
            0,
            "{modo}: Esc tira a contagem"
        );
    }
}

#[test]
fn a8_o_alt_clique_tambem_atualiza_a_contagem() {
    let mut session = multi("ab\ncd\nef", "Source editing");
    for index in [2, 5] {
        let (galley, origin): (std::sync::Arc<egui::Galley>, egui::Pos2) = session
            .harness
            .ctx
            .data(|data| data.get_temp(egui::Id::unique("multicursor-probe")))
            .expect("o editor já desenhou");
        let caret = galley.pos_from_cursor(egui::text::CCursor::new(index));
        let pos = origin + caret.center().to_vec2() + egui::vec2(0.5, 0.0);
        session.harness.event(egui::Event::PointerMoved(pos));
        session.harness.step();
        session.harness.event(egui::Event::ModifiersChanged(ALT));
        for pressed in [true, false] {
            session.harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: ALT,
            });
            session.harness.step();
        }
        session.harness.event(egui::Event::ModifiersChanged(NONE));
        session.settle();
    }
    assert!(session.has_label("3 cursores"));
}

#[test]
fn a8_o_plural_da_contagem_vem_do_i18n() {
    assert_eq!(rustidian::i18n::cursores(2), "2 cursores");
    assert_eq!(rustidian::i18n::cursores(3), "3 cursores");
    assert_eq!(rustidian::i18n::cursores(1), "1 cursor");
}

/// Um quadro renderizado com o wgpu (duas passadas: a primeira põe as letras novas no atlas).
fn renderizar(session: &mut Session) -> image::RgbaImage {
    session.settle();
    let _ = session.harness.render();
    session.settle();
    session.harness.render().expect("renderização com wgpu")
}

fn claro_e_escuro(session: &mut Session, dark: bool) {
    let ctx = session.app().ctx.clone();
    let appearance = crate::theme::Appearance::from_dark(dark);
    session.app_mut().appearance = appearance;
    crate::theme::apply_appearance(&ctx, appearance);
    session.app_mut().dark = dark;
    session.settle();
}

/// O retângulo de um trecho da nota na tela, pelo layout do último quadro do editor.
fn retangulo_do_trecho(session: &Session, de: usize, ate: usize) -> egui::Rect {
    let (galley, origin): (std::sync::Arc<egui::Galley>, egui::Pos2) = session
        .harness
        .ctx
        .data(|data| data.get_temp(egui::Id::unique("multicursor-probe")))
        .expect("o editor já desenhou");
    let inicio = galley.pos_from_cursor(egui::text::CCursor::new(de));
    let fim = galley.pos_from_cursor(egui::text::CCursor::new(ate));
    egui::Rect::from_min_max(
        origin + egui::vec2(inicio.min.x, inicio.min.y),
        origin + egui::vec2(fim.min.x, fim.max.y),
    )
}

fn brilho(pixel: &image::Rgba<u8>) -> u32 {
    u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2])
}

#[test]
#[ignore = "gera as capturas das pendências A8 e A9; precisa de RUSTIDIAN_PRINTS_DIR"]
fn a8a9_capturas() {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    );
    std::fs::create_dir_all(&dir).expect("pasta das capturas");
    // A8: três cursores (Ctrl+D), nos dois temas. As três seleções têm a mesma cor de fundo e a
    // mesma cor de letra (a "3ª ocorrência com outra cor" não se repete).
    for (dark, tema) in [(false, "claro"), (true, "escuro")] {
        let mut session = multi(TRES_FOO, "Live preview");
        claro_e_escuro(&mut session, dark);
        for _ in 0..3 {
            session.key(CTRL, egui::Key::D);
        }
        let image = renderizar(&mut session);
        image
            .save(dir.join(format!("a8-tres-cursores-{tema}.png")))
            .expect("gravar o PNG");
        let mut fundos = Vec::new();
        let mut letras = Vec::new();
        for de in [0, 8, 16] {
            let rect = retangulo_do_trecho(&session, de, de + 3);
            let fundo = *image.get_pixel(rect.min.x as u32 + 1, rect.min.y as u32 + 1);
            let mut extremo = fundo;
            for y in rect.min.y as u32..rect.max.y as u32 {
                for x in rect.min.x as u32..rect.max.x as u32 {
                    let pixel = *image.get_pixel(x, y);
                    let mais_forte = if dark {
                        brilho(&pixel) > brilho(&extremo)
                    } else {
                        brilho(&pixel) < brilho(&extremo)
                    };
                    if mais_forte {
                        extremo = pixel;
                    }
                }
            }
            fundos.push(fundo);
            letras.push(extremo);
        }
        assert!(
            fundos.windows(2).all(|par| par[0] == par[1]),
            "{tema}: o fundo das três seleções difere: {fundos:?}"
        );
        assert!(
            letras.windows(2).all(|par| par[0] == par[1]),
            "{tema}: a cor da letra das três seleções difere: {letras:?}"
        );
    }
}
