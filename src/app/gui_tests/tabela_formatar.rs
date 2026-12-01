//! Formatar a seleção dentro da célula de tabela, sem janela (egui_kittest). O botão direito não
//! derruba a seleção da célula em foco; o menu da célula oferece as formatações do menu da nota
//! (e as cores de realce) aplicadas só ao trecho, num passo de desfazer próprio, e a seleção
//! passa a ser o trecho já formatado. Sem seleção, ou numa célula sem foco, o menu fica como era.

use super::edicao::{NONE, SHIFT};
use super::*;

const NOTA: &str =
    "# Formatar\n\n| Nome | Obs |\n| --- | --- |\n| Ana | pendente |\n| Bia | ok |\n\nDepois\n";

/// Abre `Q.md` na pré-visualização ao vivo, onde as células são editáveis.
fn abrir_ao_vivo(nota: &str) -> Session {
    let mut session = Session::open_with(&[("Q.md", nota.as_bytes())]);
    session.open_note("Q");
    session.command("Live preview");
    session.settle();
    session
}

impl Session {
    /// O retângulo da célula editável cujo texto é `valor`.
    fn retangulo_da_celula(&self, valor: &str) -> egui::Rect {
        self.harness
            .query_all_by_value(valor)
            .next()
            .unwrap_or_else(|| panic!("sem célula com o valor {valor:?}"))
            .rect()
    }

    /// Botão direito de verdade em `pos`: move, aperta e solta, um evento por quadro.
    fn botao_direito_em(&mut self, pos: egui::Pos2) {
        self.harness.event(egui::Event::PointerMoved(pos));
        self.harness.step();
        for pressed in [true, false] {
            self.harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: NONE,
            });
            self.harness.step();
        }
        self.settle();
    }

    /// Foca a célula com o valor `valor` e seleciona os `quantos` primeiros caracteres; devolve
    /// um ponto sobre o começo do texto, dentro da seleção.
    fn selecionar_inicio(&mut self, valor: &str, quantos: usize) -> egui::Pos2 {
        let rect = self.retangulo_da_celula(valor);
        self.click_value(valor);
        self.key(NONE, egui::Key::Home);
        for _ in 0..quantos {
            self.key(SHIFT, egui::Key::ArrowRight);
        }
        egui::pos2(rect.left() + 8.0, rect.center().y)
    }
}

#[test]
fn botao_direito_na_selecao_e_negrito_formatam_so_o_trecho() {
    let mut session = abrir_ao_vivo(NOTA);
    let pos = session.selecionar_inicio("pendente", 3);
    session.botao_direito_em(pos);
    assert!(
        session.has_label("Negrito"),
        "o menu da célula oferece Negrito"
    );
    session.click_label("Negrito");
    session.assert_saved(
        "Q.md",
        NOTA.replace("| Ana | pendente |", "| Ana | **pen**dente |")
            .as_bytes(),
        "só o trecho selecionado ganha os asteriscos e o resto da tabela fica igual",
    );
}

#[test]
fn ctrl_z_desfaz_a_formatacao_inteira_num_passo() {
    let mut session = abrir_ao_vivo(NOTA);
    let pos = session.selecionar_inicio("pendente", 3);
    session.botao_direito_em(pos);
    session.click_label("Negrito");
    session.key(CTRL, egui::Key::Z);
    session.assert_saved("Q.md", NOTA.as_bytes(), "um Ctrl+Z volta ao texto original");
}

#[test]
fn depois_de_formatar_digitar_troca_so_o_trecho_e_nao_a_celula_toda() {
    let mut session = abrir_ao_vivo(NOTA);
    let pos = session.selecionar_inicio("pendente", 3);
    session.botao_direito_em(pos);
    session.click_label("Negrito");
    session.type_text("X");
    session.assert_saved(
        "Q.md",
        NOTA.replace("| Ana | pendente |", "| Ana | **X**dente |")
            .as_bytes(),
        "a seleção ficou só no trecho: a letra o substitui e o resto da célula permanece",
    );
}

#[test]
fn botao_direito_numa_celula_sem_selecao_nao_oferece_formatacao() {
    let mut session = abrir_ao_vivo(NOTA);
    let rect = session.retangulo_da_celula("pendente");
    session.click_value("pendente");
    session.botao_direito_em(rect.center());
    assert!(
        session.has_label("Inserir linha acima"),
        "o menu da célula abriu"
    );
    assert!(
        !session.has_label("Negrito"),
        "sem seleção não há formatação"
    );
}

#[test]
fn botao_direito_numa_celula_sem_foco_com_selecao_antiga_nao_oferece_formatacao() {
    let mut session = abrir_ao_vivo(NOTA);
    let pos = session.selecionar_inicio("pendente", 3);
    // O foco vai para outra célula; a seleção antiga fica escondida na primeira.
    session.click_value("ok");
    session.botao_direito_em(pos);
    assert!(
        session.has_label("Inserir linha acima"),
        "o menu da célula abriu"
    );
    assert!(
        !session.has_label("Negrito"),
        "a seleção antiga não ressuscita"
    );
}

#[test]
fn botao_direito_fora_da_selecao_move_o_cursor_e_o_menu_vem_sem_formatacao() {
    let mut session = abrir_ao_vivo(NOTA);
    let rect = session.retangulo_da_celula("pendente");
    session.selecionar_inicio("pendente", 3);
    session.botao_direito_em(egui::pos2(rect.right() - 4.0, rect.center().y));
    assert!(
        session.has_label("Inserir linha acima"),
        "o menu da célula abriu"
    );
    assert!(
        !session.has_label("Negrito"),
        "o clique fora da seleção a desfez"
    );
}

#[test]
fn escolher_uma_cor_grava_o_mesmo_realce_do_menu_da_nota() {
    let mut session = abrir_ao_vivo(NOTA);
    let pos = session.selecionar_inicio("pendente", 3);
    session.botao_direito_em(pos);
    session.click_label("Amarelo");
    let mut celula = String::from("pendente");
    rustidian::highlight::toggle_native(
        &mut celula,
        0..3,
        rustidian::highlight::NativeColor::Yellow,
    );
    session.assert_saved(
        "Q.md",
        NOTA.replace("| Ana | pendente |", &format!("| Ana | {celula} |"))
            .as_bytes(),
        "a cor grava o que o `toggle_native` grava",
    );
}

#[test]
fn a_barra_vertical_na_selecao_continua_escapada_e_a_tabela_inteira() {
    let nota = NOTA.replace("pendente", "a\\|b");
    let mut session = abrir_ao_vivo(&nota);
    session.click_value("a|b");
    session.select_all();
    let rect = session.retangulo_da_celula("a|b");
    session.botao_direito_em(rect.center());
    session.click_label("Negrito");
    session.assert_saved(
        "Q.md",
        nota.replace("a\\|b", "**a\\|b**").as_bytes(),
        "a barra continua escapada e a linha da tabela não ganha coluna",
    );
}

#[test]
fn a_selecao_de_varias_celulas_continua_com_o_menu_de_antes() {
    let mut session = abrir_ao_vivo(NOTA);
    session.click_value("Ana");
    session.select_all();
    session
        .harness
        .query_all_by_value("ok")
        .next()
        .expect("célula ok")
        .click_modifiers(SHIFT);
    session.settle();
    let rect = session.retangulo_da_celula("ok");
    session.botao_direito_em(rect.center());
    assert!(
        session.has_label("Copiar seleção"),
        "o menu da seleção em bloco abriu"
    );
    assert!(!session.has_label("Negrito"), "em bloco não há formatação");
}

#[test]
fn aplicar_o_mesmo_marcador_duas_vezes_remove_como_o_menu_da_nota() {
    let mut session = abrir_ao_vivo(NOTA);
    let pos = session.selecionar_inicio("pendente", 3);
    session.botao_direito_em(pos);
    session.click_label("Negrito");
    // A seleção segue sobre `pen`, agora entre os asteriscos: o botão direito sobre ela e
    // Negrito de novo desembrulham.
    let rect = session.retangulo_da_celula("**pen**dente");
    session.botao_direito_em(egui::pos2(rect.left() + 8.0 + 30.0, rect.center().y));
    session.click_label("Negrito");
    session.assert_saved(
        "Q.md",
        NOTA.as_bytes(),
        "o segundo Negrito remove o primeiro",
    );
}

#[test]
fn ctrl_b_e_ctrl_i_dentro_da_celula_nao_formatam_e_nao_estragam_a_tabela() {
    // Documenta o que as teclas fazem hoje na célula: nada (os atalhos do editor valem para o
    // texto da nota, e a célula é um campo à parte). A formatação da célula vem do menu.
    let mut session = abrir_ao_vivo(NOTA);
    session.selecionar_inicio("pendente", 3);
    session.key(CTRL, egui::Key::B);
    session.key(CTRL, egui::Key::I);
    session.assert_saved(
        "Q.md",
        NOTA.as_bytes(),
        "Ctrl+B e Ctrl+I não mudam a célula",
    );
}
