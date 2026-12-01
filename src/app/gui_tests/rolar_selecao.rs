//! Conceitos dez, item 4: arrastar a seleção de texto para além da borda de cima ou de baixo do
//! documento faz a nota rolar sozinha (mais rápido quanto mais longe), com o app inteiro dentro
//! do harness do `egui_kittest`. O deslocamento lido é o que o app guarda da área de rolagem
//! (`Tab::scroll_y`); o fim da seleção sai de apagá-la com Delete e ver até onde o texto sumiu.

use super::edicao::NONE;
use super::*;
use std::sync::Arc;

fn nota_longa() -> String {
    let mut texto = String::from("# Longa\n\n");
    for linha in 1..=300 {
        texto.push_str(&format!("linha {linha:03} do texto\n"));
    }
    texto
}

impl Session {
    /// A nota longa em Fonte, no topo, o mouse parado perto do canto.
    fn longa() -> Session {
        Session::longa_em("Source editing")
    }

    fn longa_em(modo: &str) -> Session {
        let mut session = Session::open_with(&[("Longa.md", nota_longa().as_bytes())]);
        session.edit("Longa", modo);
        session.key(CTRL, egui::Key::Home);
        session
            .harness
            .event(egui::Event::PointerMoved(egui::pos2(2.0, 2.0)));
        session.settle();
        session
    }

    fn deslocamento(&self) -> f32 {
        self.app().tabs[self.app().active].scroll_y
    }

    /// Onde o caractere `index` está na tela, pelo layout do último quadro do editor.
    fn onde(&self, index: usize) -> egui::Pos2 {
        let (galley, origin): (Arc<egui::Galley>, egui::Pos2) = self
            .harness
            .ctx
            .data(|data| data.get_temp(egui::Id::unique("multicursor-probe")))
            .expect("o editor ainda não desenhou um quadro");
        let caret = galley.pos_from_cursor(egui::text::CCursor::new(index));
        origin + caret.center().to_vec2() + egui::vec2(0.5, 0.0)
    }

    fn botao_primario(&mut self, pos: egui::Pos2, pressed: bool) {
        self.harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: NONE,
        });
        self.harness.step();
    }

    /// Aperta o botão no caractere `index` e anda com o ponteiro até `alvo` em alguns quadros,
    /// sem soltar; depois deixa o ponteiro parado por `quadros` quadros.
    fn arrastar_ate(&mut self, index: usize, alvo: egui::Pos2, quadros: usize) {
        let inicio = self.onde(index);
        self.harness.event(egui::Event::PointerMoved(inicio));
        self.harness.step();
        self.botao_primario(inicio, true);
        for passo in 1..=4 {
            let t = passo as f32 / 4.0;
            self.harness
                .event(egui::Event::PointerMoved(inicio + (alvo - inicio) * t));
            self.harness.step();
        }
        for _ in 0..quadros {
            self.harness.step();
        }
    }

    fn soltar_aqui(&mut self) {
        let pos = self.harness.ctx.input(|input| input.pointer.hover_pos());
        self.botao_primario(pos.unwrap_or_default(), false);
    }

    /// A última linha numerada que a seleção cobre: apaga a seleção e vê o que sumiu.
    fn ultima_linha_selecionada(&mut self) -> usize {
        let antes = self.active_text();
        self.key(NONE, egui::Key::Delete);
        let depois = self.active_text();
        let comum = antes
            .chars()
            .zip(depois.chars())
            .take_while(|(a, b)| a == b)
            .count();
        let removido: String = antes
            .chars()
            .skip(comum)
            .take(antes.len() - depois.len())
            .collect();
        removido
            .lines()
            .filter_map(|linha| linha.strip_prefix("linha "))
            .filter_map(|resto| resto[..3].parse().ok())
            .max()
            .unwrap_or(0)
    }

    fn borda_de_baixo(&self) -> f32 {
        self.harness.ctx.content_rect().bottom()
    }
}

/// O caractere em que começa `trecho` na nota aberta.
fn indice(session: &Session, trecho: &str) -> usize {
    let texto = session.active_text();
    let byte = texto
        .find(trecho)
        .unwrap_or_else(|| panic!("{trecho:?} não está na nota"));
    texto[..byte].chars().count()
}

#[test]
fn arrastar_alem_da_borda_de_baixo_rola_o_documento_e_estende_a_selecao() {
    let mut session = Session::longa();
    assert_eq!(session.deslocamento(), 0.0);
    let alvo = egui::pos2(300.0, session.borda_de_baixo() - 1.0);
    let inicio = indice(&session, "linha 001");
    session.arrastar_ate(inicio + 3, alvo, 30);
    assert!(
        session.deslocamento() > 0.0,
        "o documento rolou sozinho: {}",
        session.deslocamento()
    );
    session.soltar_aqui();
    session.settle();
    let ultima = session.ultima_linha_selecionada();
    assert!(
        ultima > 25,
        "a seleção passou do que cabia na tela (última linha {ultima})"
    );
}

#[test]
fn soltar_o_botao_para_a_rolagem() {
    let mut session = Session::longa();
    let alvo = egui::pos2(300.0, session.borda_de_baixo() - 1.0);
    let inicio = indice(&session, "linha 001");
    session.arrastar_ate(inicio + 3, alvo, 10);
    session.soltar_aqui();
    session.settle();
    let parado = session.deslocamento();
    assert!(parado > 0.0, "chegou a rolar antes de soltar");
    for _ in 0..20 {
        session.harness.step();
    }
    assert_eq!(
        session.deslocamento(),
        parado,
        "depois de soltar não rola mais"
    );
}

#[test]
fn ponteiro_dentro_da_faixa_segura_nao_rola() {
    let mut session = Session::longa();
    let inicio = indice(&session, "linha 001");
    let meio = egui::pos2(300.0, session.harness.ctx.content_rect().center().y);
    session.arrastar_ate(inicio + 3, meio, 30);
    assert_eq!(session.deslocamento(), 0.0, "no meio da tela nada rola");
    session.soltar_aqui();
}

#[test]
fn arrastar_alem_da_borda_de_cima_rola_para_cima() {
    let mut session = Session::longa();
    // Ctrl+End leva o cursor (e a nota) ao fim.
    session.key(CTRL, egui::Key::End);
    let embaixo = session.deslocamento();
    assert!(embaixo > 0.0, "a nota rolou até o fim");
    let inicio = indice(&session, "linha 295");
    let alvo = egui::pos2(300.0, 2.0);
    session.arrastar_ate(inicio + 3, alvo, 30);
    assert!(
        session.deslocamento() < embaixo,
        "o deslocamento diminuiu: {} -> {}",
        embaixo,
        session.deslocamento()
    );
    session.soltar_aqui();
}

#[test]
fn arrasto_que_comecou_fora_do_editor_nao_rola() {
    let mut session = Session::longa();
    let alvo = egui::pos2(300.0, session.borda_de_baixo() - 1.0);
    // O botão desce no canto, fora do texto, e o ponteiro vai até a borda de baixo.
    let canto = egui::pos2(2.0, 2.0);
    session.botao_primario(canto, true);
    session.harness.event(egui::Event::PointerMoved(alvo));
    for _ in 0..30 {
        session.harness.step();
    }
    assert_eq!(session.deslocamento(), 0.0, "o arrasto não era do editor");
    session.soltar_aqui();
}

#[test]
fn documento_menor_que_a_janela_nao_rola() {
    let mut session = Session::open_with(&[("Curta.md", b"# Curta\n\num\ndois\ntres\n")]);
    session.edit("Curta", "Source editing");
    session.key(CTRL, egui::Key::Home);
    let alvo = egui::pos2(300.0, session.borda_de_baixo() - 1.0);
    session.arrastar_ate(9, alvo, 30);
    assert_eq!(session.deslocamento(), 0.0);
    session.soltar_aqui();
}

#[test]
fn na_pre_visualizacao_ao_vivo_tambem_rola() {
    let mut session = Session::longa_em("Live preview");
    let alvo = egui::pos2(300.0, session.borda_de_baixo() - 1.0);
    let inicio = indice(&session, "linha 001");
    session.arrastar_ate(inicio + 3, alvo, 30);
    assert!(session.deslocamento() > 0.0, "a nota rolou ao vivo também");
    session.soltar_aqui();
}
