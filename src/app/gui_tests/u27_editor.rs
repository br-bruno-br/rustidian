//! UPSTREAM-27 F-C: editor e tabela, com o app inteiro no harness do `egui_kittest` (ver mod.rs).
//! Arrasto que aperta e anda no mesmo quadro (no texto e nas células), o cursor antes de uma
//! tabela que abre a nota, a tabela que não troca de modo com o botão apertado e a contagem da
//! seleção na barra de status.

use super::edicao::NONE;
use super::*;
use std::sync::Arc;

const TABELA: &str = "# T\n\n| A | B | C |\n| --- | --- | --- |\n| um | dois | tres |\n| quatro | cinco | seis |\n\nDepois\n";

impl Session {
    /// Onde o caractere `index` da nota está na tela, pelo layout do último quadro do editor.
    fn u27_onde(&self, index: usize) -> egui::Pos2 {
        let (galley, origin): (Arc<egui::Galley>, egui::Pos2) = self
            .harness
            .ctx
            .data(|data| data.get_temp(egui::Id::unique("multicursor-probe")))
            .expect("o editor ainda não desenhou um quadro");
        let caret = galley.pos_from_cursor(egui::text::CCursor::new(index));
        origin + caret.center().to_vec2() + egui::vec2(0.5, 0.0)
    }

    /// O centro da célula editável cujo texto é `valor`.
    fn u27_celula(&self, valor: &str) -> egui::Pos2 {
        self.harness
            .query_all_by_value(valor)
            .next()
            .unwrap_or_else(|| panic!("sem célula com o valor {valor:?}"))
            .rect()
            .center()
    }

    fn u27_mover(&mut self, pos: egui::Pos2) {
        self.harness.event(egui::Event::PointerMoved(pos));
        self.harness.step();
    }

    fn u27_botao(&mut self, pos: egui::Pos2, pressed: bool) {
        self.harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: NONE,
        });
        self.harness.step();
    }

    /// Um arrasto rápido: apertar em `de` e andar até `para` chegam no mesmo quadro.
    fn u27_arrasto_rapido(&mut self, de: egui::Pos2, para: egui::Pos2) {
        self.u27_mover(de);
        // Direto na entrada crua: `event` daria um quadro a cada evento.
        self.harness.input_mut().events.extend([
            egui::Event::PointerButton {
                pos: de,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: NONE,
            },
            egui::Event::PointerMoved(para),
        ]);
        self.harness.step();
        self.settle();
        self.u27_botao(para, false);
        self.settle();
    }
}

#[test]
fn arrasto_rapido_no_texto_seleciona_desde_o_ponto_do_aperto() {
    for modo in ["Source editing", "Live preview"] {
        let mut session = Session::open_with(&[("Arrasto.md", b"abcdef ghij\n")]);
        session.edit("Arrasto", modo);
        let (de, para) = (session.u27_onde(2), session.u27_onde(8));
        session.u27_arrasto_rapido(de, para);
        session.type_text("X");
        assert_eq!(session.active_text(), "abXhij\n", "{modo}");
    }
}

#[test]
fn arrasto_rapido_entre_celulas_comeca_na_celula_do_aperto() {
    let mut session = Session::open_with(&[("Q.md", TABELA.as_bytes())]);
    session.open_note("Q");
    session.command("Live preview");
    session.settle();
    let (de, para) = (session.u27_celula("um"), session.u27_celula("dois"));
    session.u27_arrasto_rapido(de, para);
    // Com as duas células selecionadas, Delete esvazia as duas.
    session.key(NONE, egui::Key::Delete);
    assert_eq!(
        session.active_text(),
        TABELA.replace("| um | dois | tres |", "|  |  | tres |")
    );
}

#[test]
fn cursor_antes_da_tabela_que_abre_a_nota_fica_fora_dela() {
    let nota = "| A | B |\n| --- | --- |\n| um | dois |\n\nDepois\n";
    let mut session = Session::open_with(&[("Q.md", nota.as_bytes())]);
    session.edit("Q", "Live preview");
    session.key(CTRL, egui::Key::Home);
    session.type_text("Z");
    assert_eq!(
        session.active_text(),
        format!("Z{nota}"),
        "o texto entrou antes da tabela, não na primeira célula"
    );
}

#[test]
fn a_tabela_nao_troca_de_modo_enquanto_o_botao_esta_apertado() {
    let nota = "antes\n\n| A | B |\n| --- | --- |\n| um | dois |\n\ndepois\n";
    let mut session = Session::open_with(&[("Q.md", nota.as_bytes())]);
    session.edit("Q", "Live preview");
    session.key(CTRL, egui::Key::Home);
    let de = session.u27_onde(2);
    let para = session.u27_celula("dois");
    session.u27_mover(de);
    session.u27_botao(de, true);
    for passo in 1..=4 {
        session.u27_mover(de + (para - de) * (passo as f32 / 4.0));
    }
    session.settle();
    assert!(
        session.harness.query_all_by_value("dois").next().is_some(),
        "a seleção chegou na tabela com o botão apertado: ela continua desenhada"
    );
    session.u27_botao(para, false);
    session.settle();
    assert!(
        session.harness.query_all_by_value("dois").next().is_none(),
        "solto o botão, a seleção que entra na tabela mostra o Markdown"
    );
}

#[test]
fn a_barra_de_status_conta_o_que_esta_selecionado() {
    let mut session = Session::open_with(&[("Conta.md", b"um dois tres\n")]);
    session.edit("Conta", "Source editing");
    assert!(!session.has_label("selecionados"));
    session.select_all();
    assert!(session.has_label("3 palavras, 13 caracteres selecionados"));
    session.key(NONE, egui::Key::ArrowRight);
    assert!(
        !session.has_label("selecionados"),
        "sem seleção, sem contagem"
    );
}
