//! Revisão 2026-12-28, seção B (editor): B1 (Alt+↑ e as propriedades escondidas), B2 (notas
//! CRLF) e B18 (desfazer da troca na barra de busca), com o app inteiro no harness (ver mod.rs).

use super::edicao::NONE;
use super::*;
use std::sync::Arc;

const MODOS: [&str; 2] = ["Source editing", "Live preview"];

impl Session {
    /// Aperta e solta o botão do mouse `dx` pontos à direita do caractere `index`.
    fn rev_clicar(&mut self, index: usize, dx: f32) {
        let (galley, origin): (Arc<egui::Galley>, egui::Pos2) = self
            .harness
            .ctx
            .data(|data| data.get_temp(egui::Id::unique("multicursor-probe")))
            .expect("o editor ainda não desenhou um quadro");
        let caret = galley.pos_from_cursor(egui::text::CCursor::new(index));
        let pos = origin + caret.center().to_vec2() + egui::vec2(dx, 0.0);
        self.harness.event(egui::Event::PointerMoved(pos));
        self.harness.step();
        for pressed in [true, false] {
            self.harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: NONE,
            });
            self.harness.step();
        }
        self.settle();
    }

    fn rev_fim_da_primeira_linha(&mut self) {
        self.key(CTRL, egui::Key::Home);
        self.key(NONE, egui::Key::End);
    }
}

#[test]
fn b1_alt_para_cima_nao_leva_a_primeira_linha_para_dentro_das_propriedades() {
    let nota = "---\na: 1\n---\nabcé\n";
    let mut session = Session::open_with(&[("Props.md", nota.as_bytes())]);
    session.edit("Props", "Live preview");
    session.key(CTRL, egui::Key::Home);
    session.key(egui::Modifiers::ALT, egui::Key::ArrowUp);
    assert_eq!(session.active_text(), nota);
    // Depois da recusa o editor segue normal.
    session.type_text("X");
    assert_eq!(session.active_text(), "---\na: 1\n---\nXabcé\n");
}

#[test]
fn b1_no_corpo_alt_move_as_linhas_como_antes() {
    let nota = "---\na: 1\n---\nabcé\nz\n";
    let trocada = "---\na: 1\n---\nz\nabcé\n";
    let mut session = Session::open_with(&[("Props.md", nota.as_bytes())]);
    session.edit("Props", "Live preview");
    session.key(CTRL, egui::Key::Home);
    session.key(egui::Modifiers::ALT, egui::Key::ArrowDown);
    assert_eq!(session.active_text(), trocada);
    session.key(egui::Modifiers::ALT, egui::Key::ArrowUp);
    assert_eq!(session.active_text(), nota);
}

#[test]
fn b2_end_em_nota_crlf_para_antes_do_r() {
    for modo in MODOS {
        let mut session = Session::open_with(&[("Crlf.md", b"abc\r\ndef")]);
        session.edit("Crlf", modo);
        session.rev_fim_da_primeira_linha();
        session.type_text("X");
        assert_eq!(session.active_text(), "abcX\r\ndef", "{modo}");
        session.rev_fim_da_primeira_linha();
        session.key(NONE, egui::Key::Backspace);
        session.key(NONE, egui::Key::Backspace);
        assert_eq!(session.active_text(), "ab\r\ndef", "{modo}");
    }
}

#[test]
fn b2_setas_backspace_e_delete_passam_pelo_crlf_como_uma_quebra() {
    for modo in MODOS {
        let mut session = Session::open_with(&[("Crlf.md", b"abc\r\ndef")]);
        session.edit("Crlf", modo);
        session.rev_fim_da_primeira_linha();
        session.key(NONE, egui::Key::ArrowRight);
        session.type_text("Y");
        assert_eq!(session.active_text(), "abc\r\nYdef", "{modo}");
        session.key(NONE, egui::Key::ArrowLeft);
        session.key(NONE, egui::Key::ArrowLeft);
        session.type_text("Z");
        assert_eq!(session.active_text(), "abcZ\r\nYdef", "{modo}");
        session.key(NONE, egui::Key::Delete);
        assert_eq!(session.active_text(), "abcZYdef", "{modo}");

        let mut session = Session::open_with(&[("Crlf.md", b"abc\r\ndef")]);
        session.edit("Crlf", modo);
        session.key(NONE, egui::Key::Home);
        session.key(NONE, egui::Key::Backspace);
        assert_eq!(session.active_text(), "abcdef", "{modo}");
    }
}

#[test]
fn b2_clique_depois_do_fim_da_linha_crlf_para_antes_do_r() {
    for modo in MODOS {
        let mut session = Session::open_with(&[("Crlf.md", b"abc\r\ndef")]);
        session.edit("Crlf", modo);
        session.rev_clicar(2, 200.0);
        session.type_text("X");
        assert_eq!(session.active_text(), "abcX\r\ndef", "{modo}");
    }
}

#[test]
fn b18_um_ctrl_z_desfaz_so_a_troca_da_barra_de_busca() {
    for botao in ["Substituir", "Substituir tudo"] {
        let mut session = Session::open_with(&[("Troca.md", b"um cliente\n")]);
        session.edit("Troca", "Source editing");
        session.type_text("outro cliente");
        let antes = session.active_text();
        assert_eq!(antes, "um cliente\noutro cliente");
        session.key(CTRL, egui::Key::F);
        session.type_text("cliente");
        session.harness.get_by_label("Substituir").click();
        session.settle();
        // O primeiro "Substituir" liga o modo; o último é o botão que troca.
        session
            .harness
            .query_all_by_label(botao)
            .last()
            .expect("o botão de trocar")
            .click();
        session.settle();
        assert_ne!(session.active_text(), antes, "{botao} troca");
        session.key(NONE, egui::Key::Escape);
        session.settle();
        session.key(CTRL, egui::Key::Z);
        assert_eq!(session.active_text(), antes, "{botao}");
    }
}
