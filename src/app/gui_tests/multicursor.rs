//! R17: vários cursores no editor (Alt+clique, Ctrl+D, Ctrl+Alt+↑/↓), com o app inteiro dentro
//! do harness do `egui_kittest` (ver mod.rs). O clique cai no ponto exato do caractere: o editor
//! guarda o layout do último quadro numa chave do `Context` só nos testes
//! (`multicursor_ui::MultiCursor::after_show`).

use super::edicao::{NONE, SHIFT};
use super::*;
use std::sync::Arc;

const ALT: egui::Modifiers = egui::Modifiers::ALT;
const MODES: [&str; 2] = ["Source editing", "Live preview"];

impl Session {
    /// Onde o caractere `index` está na tela, pelo layout do último quadro do editor.
    fn char_pos(&self, index: usize) -> egui::Pos2 {
        let (galley, origin): (Arc<egui::Galley>, egui::Pos2) = self
            .harness
            .ctx
            .data(|data| data.get_temp(egui::Id::unique("multicursor-probe")))
            .expect("o editor ainda não desenhou um quadro");
        let caret = galley.pos_from_cursor(egui::text::CCursor::new(index));
        origin + caret.center().to_vec2() + egui::vec2(0.5, 0.0)
    }

    fn click_at(&mut self, index: usize, modifiers: egui::Modifiers) {
        let pos = self.char_pos(index);
        self.harness.event(egui::Event::PointerMoved(pos));
        self.harness.step();
        if modifiers != NONE {
            self.harness.event(egui::Event::ModifiersChanged(modifiers));
        }
        for pressed in [true, false] {
            self.harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            });
            self.harness.step();
        }
        if modifiers != NONE {
            self.harness.event(egui::Event::ModifiersChanged(NONE));
        }
        self.settle();
    }

    fn alt_click(&mut self, index: usize) {
        self.click_at(index, ALT);
    }

    /// Quantos cursores o editor tem agora (o principal mais os extras).
    fn cursors(&self) -> usize {
        self.app().editor.multi_cursor_count()
    }

    /// A nota `name` no modo pedido, com o texto trocado por `text` e o cursor no fim.
    fn multi_note(name: &str, text: &str, mode: &str) -> Session {
        let file = format!("{name}.md");
        let mut session = Session::open_with(&[(file.as_str(), text.as_bytes())]);
        session.edit(name, mode);
        session
    }
}

const LINHAS: &str = "- a\n- b\n- c";

#[test]
fn alt_clique_em_tres_linhas_e_digitar_muda_as_tres() {
    for mode in MODES {
        let mut session = Session::multi_note("Multi", LINHAS, mode);
        // O cursor está no fim da última linha: Home leva ao começo dela.
        session.key(NONE, egui::Key::Home);
        session.alt_click(0);
        session.alt_click(4);
        assert_eq!(
            session.cursors(),
            3,
            "{mode}: o principal e dois Alt+cliques"
        );
        session.type_text("✅ ");
        assert_eq!(
            session.active_text(),
            "✅ - a\n✅ - b\n✅ - c",
            "{mode}: as três linhas mudam"
        );
        // O texto da aba é a fonte: Ctrl+S grava o que se vê.
        session.assert_saved(
            "Multi.md",
            "✅ - a\n✅ - b\n✅ - c".as_bytes(),
            &format!("{mode}: salvou"),
        );
        assert_eq!(
            session.cursors(),
            3,
            "{mode}: os cursores seguem depois de digitar"
        );
    }
}

#[test]
fn ctrl_d_seleciona_a_palavra_e_cada_ocorrencia_e_digitar_troca_todas() {
    let text = "foo bar foo baz foo";
    let mut session = Session::multi_note("Multi", text, "Source editing");
    session.key(CTRL, egui::Key::Home);
    session.key(NONE, egui::Key::ArrowRight);
    // Primeiro Ctrl+D: a palavra sob o cursor (ainda um cursor só). Depois, uma ocorrência por vez.
    session.key(CTRL, egui::Key::D);
    assert_eq!(session.cursors(), 1);
    session.key(CTRL, egui::Key::D);
    assert_eq!(session.cursors(), 2);
    session.key(CTRL, egui::Key::D);
    assert_eq!(session.cursors(), 3);
    // Uma quarta vez não acha mais nada: segue com 3.
    session.key(CTRL, egui::Key::D);
    assert_eq!(session.cursors(), 3);
    session.type_text("X");
    assert_eq!(session.active_text(), "X bar X baz X");
}

#[test]
fn ctrl_d_duas_vezes_troca_duas_ocorrencias() {
    let mut session = Session::multi_note("Multi", "foo bar foo baz foo", "Source editing");
    session.key(CTRL, egui::Key::Home);
    session.key(CTRL, egui::Key::D);
    session.key(CTRL, egui::Key::D);
    session.type_text("Z");
    assert_eq!(session.active_text(), "Z bar Z baz foo");
}

#[test]
fn backspace_em_tres_cursores_apaga_um_caractere_em_cada() {
    let mut session = Session::multi_note("Multi", "ab\ncd\nef", "Source editing");
    session.alt_click(2);
    session.alt_click(5);
    assert_eq!(session.cursors(), 3);
    session.key(NONE, egui::Key::Backspace);
    assert_eq!(session.active_text(), "a\nc\ne");
    // Ctrl+Backspace apaga a palavra em cada um.
    session.type_text("xy z");
    assert_eq!(session.active_text(), "axy z\ncxy z\nexy z");
    session.key(CTRL, egui::Key::Backspace);
    assert_eq!(session.active_text(), "axy \ncxy \nexy ");
}

#[test]
fn delete_apaga_o_caractere_seguinte_em_cada_cursor() {
    let mut session = Session::multi_note("Multi", "abc\nabc", "Source editing");
    session.key(CTRL, egui::Key::Home);
    session.alt_click(4);
    assert_eq!(session.cursors(), 2);
    session.key(NONE, egui::Key::Delete);
    assert_eq!(session.active_text(), "bc\nbc");
    // Delete no fim das linhas junta a quebra de linha, em cada cursor.
    session.key(NONE, egui::Key::End);
    session.key(NONE, egui::Key::Delete);
    assert_eq!(session.active_text(), "bcbc");
}

#[test]
fn ctrl_z_desfaz_a_edicao_multipla_inteira_e_ctrl_y_refaz() {
    let mut session = Session::multi_note("Multi", LINHAS, "Source editing");
    session.key(NONE, egui::Key::Home);
    session.alt_click(0);
    session.alt_click(4);
    session.type_text("✅ ");
    assert_eq!(session.active_text(), "✅ - a\n✅ - b\n✅ - c");
    session.key(CTRL, egui::Key::Z);
    assert_eq!(
        session.active_text(),
        LINHAS,
        "um Ctrl+Z desfaz as três linhas"
    );
    assert_eq!(session.cursors(), 1, "o desfazer volta a um cursor só");
    session.key(CTRL, egui::Key::Y);
    assert_eq!(session.active_text(), "✅ - a\n✅ - b\n✅ - c");
}

#[test]
fn apagar_varias_vezes_tambem_desfaz_de_uma_vez() {
    let mut session = Session::multi_note("Multi", "ab\ncd\nef", "Source editing");
    session.alt_click(2);
    session.alt_click(5);
    session.key(NONE, egui::Key::Backspace);
    assert_eq!(session.active_text(), "a\nc\ne");
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), "ab\ncd\nef");
}

#[test]
fn esc_e_clique_simples_voltam_a_um_cursor() {
    let mut session = Session::multi_note("Multi", LINHAS, "Source editing");
    session.key(NONE, egui::Key::Home);
    session.alt_click(0);
    session.alt_click(4);
    assert_eq!(session.cursors(), 3);
    session.key(NONE, egui::Key::Escape);
    assert_eq!(session.cursors(), 1);
    session.type_text("Q");
    // Fica o principal, o do último Alt+clique (a linha 2): só ele recebe o texto.
    assert_eq!(session.active_text().matches('Q').count(), 1);
    // Clique simples: também volta a um cursor.
    session.alt_click(0);
    session.alt_click(4);
    assert!(session.cursors() >= 3);
    session.click_at(0, NONE);
    assert_eq!(session.cursors(), 1);
    let before = session.active_text();
    session.type_text("W");
    assert_eq!(session.active_text().matches('W').count(), 1);
    assert_eq!(session.active_text().len(), before.len() + 1);
}

#[test]
fn alt_clique_no_mesmo_ponto_tira_o_cursor() {
    let mut session = Session::multi_note("Multi", LINHAS, "Source editing");
    session.key(NONE, egui::Key::Home);
    session.alt_click(0);
    assert_eq!(session.cursors(), 2);
    session.alt_click(0);
    assert_eq!(session.cursors(), 1);
}

#[test]
fn ctrl_alt_seta_para_baixo_acrescenta_cursor_na_mesma_coluna() {
    let mut session = Session::multi_note("Multi", "abc\nabc\nabc", "Source editing");
    session.key(CTRL, egui::Key::Home);
    session.key(NONE, egui::Key::ArrowRight);
    session.key(CTRL | ALT, egui::Key::ArrowDown);
    session.key(CTRL | ALT, egui::Key::ArrowDown);
    assert_eq!(session.cursors(), 3);
    session.type_text("-");
    assert_eq!(session.active_text(), "a-bc\na-bc\na-bc");
    // Para cima, a partir do mais alto: a primeira linha não tem nada acima.
    session.key(CTRL | ALT, egui::Key::ArrowUp);
    assert_eq!(session.cursors(), 3);
}

#[test]
fn setas_home_end_e_shift_andam_em_todos_os_cursores() {
    let mut session = Session::multi_note("Multi", "ab\ncd\nef", "Source editing");
    session.key(CTRL, egui::Key::Home);
    session.key(CTRL | ALT, egui::Key::ArrowDown);
    session.key(CTRL | ALT, egui::Key::ArrowDown);
    assert_eq!(session.cursors(), 3);
    session.key(NONE, egui::Key::End);
    session.type_text("!");
    assert_eq!(session.active_text(), "ab!\ncd!\nef!");
    session.key(NONE, egui::Key::Home);
    session.key(SHIFT, egui::Key::ArrowRight);
    session.type_text("_");
    assert_eq!(session.active_text(), "_b!\n_d!\n_f!");
}

#[test]
fn colar_com_tantas_linhas_quanto_cursores_vai_uma_linha_em_cada() {
    let mut session = Session::multi_note("Multi", LINHAS, "Source editing");
    session.key(NONE, egui::Key::Home);
    session.alt_click(0);
    session.alt_click(4);
    session.paste("1\n2\n3");
    assert_eq!(session.active_text(), "1- a\n2- b\n3- c");
}

#[test]
fn ime_e_acento_composto_saem_certos_em_todos_os_cursores() {
    let mut session = Session::multi_note("Multi", LINHAS, "Source editing");
    session.key(NONE, egui::Key::Home);
    session.alt_click(0);
    session.alt_click(4);
    // A pré-edição não aparece; o texto final entra em cada cursor (´ + a = á).
    session
        .harness
        .event(egui::Event::Ime(egui::ImeEvent::Preedit {
            text: "´".into(),
            active_range_chars: None,
        }));
    session.settle();
    assert_eq!(
        session.active_text(),
        LINHAS,
        "a pré-edição não escreve no texto"
    );
    session
        .harness
        .event(egui::Event::Ime(egui::ImeEvent::Commit("á".into())));
    session.settle();
    assert_eq!(session.active_text(), "á- a\ná- b\ná- c");
    // O texto digitado com acento direto (egui-winit manda `Text("é")`) também.
    session.type_text("é");
    assert_eq!(session.active_text(), "áé- a\náé- b\náé- c");
}

#[test]
fn com_varios_cursores_o_autocompletar_de_link_fica_desligado() {
    let mut session = Session::multi_note("Multi", "um\ndois", "Source editing");
    session.key(CTRL, egui::Key::Home);
    session.alt_click(7);
    session.type_text("[[Se");
    // Sem popup do autocompletar, Enter quebra a linha nos dois cursores (nada de escolher link).
    session.key(NONE, egui::Key::Enter);
    assert_eq!(session.active_text(), "[[Se\num\ndois[[Se\n");
}

#[test]
fn enter_com_varios_cursores_e_so_uma_quebra_de_linha() {
    let mut session = Session::multi_note("Multi", "- a\n- b", "Source editing");
    session.alt_click(3);
    session.key(NONE, egui::Key::Enter);
    // Um cursor só continuaria a lista (`- `); com vários é a quebra simples.
    assert_eq!(session.active_text(), "- a\n\n- b\n");
}
