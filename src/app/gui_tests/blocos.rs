//! Colunas, comentários e cartões de link na tela (docs/bruno/PLANO-BLOCOS.md, frente C). Os
//! capturadores no fim só rodam no `prints.yml` (o nome deles começa com `prints_readme`).

use super::edicao::NONE;
use super::prints_readme::{abrir_tam, gravar};
use super::*;
use crate::theme::palette::Palette;

const COLUNAS: &str = "> [!multi-column]\n>\n> > [!todo] A fazer\n> > - [ ] Comprar tinta\n>\n\
                       > > [!note] Fazendo\n> > Escolher as cores.\n\nfim\n";
const COMENTADA: &str =
    "A obra dura ==duas semanas==%%Ana 2026-12-29: Confirmar o prazo.%% na sala.\n\nfim\n";
const LINKS: &str = "[Orçamento da obra](https://docs.google.com/spreadsheets/d/1)\n\
                     https://github.com/ana/reforma\n\nveja https://exemplo.com no meio\n\nfim\n";

fn nota(texto: &str, modo: &str) -> Session {
    let mut session = Session::open_with(&[("Obra.md", texto.as_bytes())]);
    session.edit("Obra", modo);
    session.settle();
    session.settle();
    session
}

impl Session {
    /// O retângulo do controle com exatamente este rótulo.
    fn do_rotulo(&self, rotulo: &str) -> egui::Rect {
        self.harness
            .query_all_by_label(rotulo)
            .next()
            .unwrap_or_else(|| panic!("não há {rotulo:?} na tela"))
            .rect()
    }

    fn do_rotulo_mais_alto(&self, rotulo: &str) -> egui::Rect {
        self.harness
            .query_all_by_label(rotulo)
            .map(|node| node.rect())
            .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
            .unwrap_or_else(|| panic!("não há {rotulo:?} na tela"))
    }

    fn clicar_rotulo(&mut self, rotulo: &str) {
        let pos = self.do_rotulo(rotulo).center();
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

    fn marcar_a_primeira_tarefa(&mut self) {
        let caixa = self
            .harness
            .query_all_by_role(egui::Role::CheckBox)
            .map(|node| node.rect())
            .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
            .expect("há uma caixa de tarefa");
        let pos = caixa.center();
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
}

#[test]
fn colunas_lado_a_lado_na_leitura_e_empilhadas_na_janela_estreita() {
    let mut session = nota(COLUNAS, "Reading view");
    session.harness.set_size(egui::vec2(1280.0, 800.0));
    session.settle();
    let (primeira, segunda) = (session.do_rotulo("A fazer"), session.do_rotulo("Fazendo"));
    assert!(
        (primeira.top() - segunda.top()).abs() < 2.0 && segunda.left() > primeira.right(),
        "as colunas não estão lado a lado: {primeira:?} {segunda:?}"
    );
    assert!(
        !session.has_label("Multi-column"),
        "a moldura não tem título"
    );
    session.marcar_a_primeira_tarefa();
    assert_eq!(session.active_text(), COLUNAS.replace("[ ]", "[x]"));
    session.harness.set_size(egui::vec2(520.0, 800.0));
    session.settle();
    session.settle();
    let (primeira, segunda) = (session.do_rotulo("A fazer"), session.do_rotulo("Fazendo"));
    assert!(
        segunda.top() > primeira.bottom(),
        "na janela estreita uma fica embaixo da outra: {primeira:?} {segunda:?}"
    );
}

#[test]
fn o_comentario_vira_cartao_e_resolver_volta_com_um_ctrl_z() {
    let mut session = nota(COMENTADA, "Reading view");
    for rotulo in ["Confirmar o prazo.", "Ana · 29/12", "Resolver"] {
        assert!(session.has_label(rotulo), "falta {rotulo:?}");
    }
    assert!(!session.has_label("%%"), "o comentário não aparece cru");
    session.clicar_rotulo("Resolver");
    let resolvida = "A obra dura duas semanas na sala.\n\nfim\n";
    assert_eq!(session.active_text(), resolvida);
    assert!(!session.has_label("Confirmar o prazo."));
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), COMENTADA, "um Ctrl+Z devolve tudo");
}

#[test]
fn o_segundo_clique_de_um_clique_duplo_nao_resolve_o_comentario_de_baixo() {
    let texto = "==um==%%2026-12-30: primeiro%% e ==dois==%%2026-12-30: segundo%%\n\nfim\n";
    let mut session = nota(texto, "Reading view");
    let pos = session.do_rotulo_mais_alto("Resolver").center();
    session.harness.event(egui::Event::PointerMoved(pos));
    session.harness.step();
    // Um clique inteiro por quadro, um logo depois do outro, como num clique duplo.
    for _ in 0..2 {
        for pressed in [true, false] {
            let event = egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: NONE,
            };
            session.harness.input_mut().events.push(event);
        }
        session.harness.step();
    }
    session.settle();
    assert_eq!(
        session.active_text(),
        "um e ==dois==%%2026-12-30: segundo%%\n\nfim\n"
    );
}

#[test]
fn o_comentario_recusado_fica_na_janelinha_com_o_motivo() {
    let texto = "um dois --> fim\n\nfim\n";
    let mut session = nota(texto, "Source editing");
    session.select_chars(0, 0, 2);
    session.botao_direito_na_selecao();
    session.clicar_rotulo("Comentar");
    session.type_chars("<!--");
    session.key(NONE, egui::Key::Enter);
    session.settle();
    assert_eq!(session.active_text(), texto);
    assert!(session.has_label("Aqui não dá para comentar"), "o motivo");
    assert!(session.has_label("Cancelar"), "a janelinha continua aberta");
    // Digitar tira o aviso, e o que já estava digitado continua lá.
    session.type_chars("y");
    session.settle();
    assert!(!session.has_label("Aqui não dá para comentar"));
}

#[test]
fn colunas_com_sinal_de_menos_abrem_recolhidas() {
    let texto = "> [!multi-column]- Resumo\n> > [!note] Um\n> > dentro\n\nfim\n";
    let mut session = nota(texto, "Reading view");
    assert!(session.has_label("Resumo"));
    assert!(!session.has_label("dentro"), "recolhidas");
    session.clicar_rotulo("Resumo");
    assert!(session.has_label("dentro"), "o título abre as colunas");
}

#[test]
fn links_sozinhos_na_linha_viram_cartoes() {
    let session = nota(LINKS, "Reading view");
    for rotulo in [
        "Orçamento da obra",
        "Google Drive · planilha",
        "github.com/ana/reforma",
        "GitHub · repositório",
        "veja",
    ] {
        assert!(session.has_label(rotulo), "falta {rotulo:?}");
    }
    assert!(
        !session.has_label("exemplo.com · "),
        "o link no meio da frase fica como estava"
    );
}

#[test]
fn a_barra_do_menu_insere_as_colunas() {
    for modo in ["Source editing", "Live preview"] {
        let mut session = Session::menu_note("# Menu\n\n", modo);
        session.type_chars("/colu");
        session.click_item("2-columns");
        session.type_chars("x");
        assert_eq!(
            session.active_text(),
            "# Menu\n\n> [!multi-column]\n>\n> > [!note] Coluna 1\n> > x\n>\n\
             > > [!note] Coluna 2\n> > ",
            "{modo}"
        );
    }
}

#[test]
fn comentar_pelo_botao_direito_grava_o_nome_e_desfaz_num_passo() {
    let texto = "um texto aqui\n\nfim\n";
    for modo in ["Source editing", "Live preview"] {
        let mut session = nota(texto, modo);
        session.app_mut().editor_preferences.comment_author = "Ana".into();
        session.select_chars(0, 3, 5);
        session.botao_direito_na_selecao();
        session.clicar_rotulo("Comentar");
        assert!(session.has_label("Escreva o comentário") || session.has_label("Cancelar"));
        session.type_chars("ver isto");
        session.key(NONE, egui::Key::Enter);
        session.settle();
        let hoje = chrono::Local::now().format("%Y-%m-%d");
        assert_eq!(
            session.active_text(),
            format!("um ==texto==%%Ana {hoje}: ver isto%% aqui\n\nfim\n"),
            "{modo}"
        );
        session.key(CTRL, egui::Key::Z);
        assert_eq!(session.active_text(), texto, "{modo}: um Ctrl+Z desfaz");
    }
}

#[test]
fn comentar_pela_barra_e_sem_selecao_pela_paleta() {
    let texto = "um texto aqui\n\nfim\n";
    let mut session = nota(texto, "Live preview");
    session.command("Comment");
    session.settle();
    assert_eq!(session.active_text(), texto);
    assert!(
        session.has_label("Selecione um trecho para comentar."),
        "sem seleção, o aviso"
    );
    session.select_chars(0, 3, 5);
    session.click_bar("comment");
    session.type_chars("ok");
    session.key(NONE, egui::Key::Enter);
    session.settle();
    let hoje = chrono::Local::now().format("%Y-%m-%d");
    assert_eq!(
        session.active_text(),
        format!("um ==texto==%%{hoje}: ok%% aqui\n\nfim\n"),
        "sem nome no ajuste, sem autor"
    );
}

#[test]
fn resolver_pela_paleta_no_modo_ao_vivo() {
    let mut session = nota(COMENTADA, "Live preview");
    session.select_chars(0, 16, 0);
    session.command("Resolve comment");
    session.settle();
    assert_eq!(
        session.active_text(),
        "A obra dura duas semanas na sala.\n\nfim\n"
    );
}

#[test]
fn ao_vivo_as_colunas_sao_desenhadas_fora_do_cursor() {
    let mut session = nota(COLUNAS, "Live preview");
    let (primeira, segunda) = (session.do_rotulo("A fazer"), session.do_rotulo("Fazendo"));
    assert!(
        (primeira.top() - segunda.top()).abs() < 2.0 && segunda.left() > primeira.right(),
        "as colunas não estão lado a lado: {primeira:?} {segunda:?}"
    );
    assert!(!session.has_label("Multi-column"));
    session.marcar_a_primeira_tarefa();
    assert_eq!(session.active_text(), COLUNAS.replace("[ ]", "[x]"));
    // Com o cursor dentro, o Markdown com os callouts de sempre.
    session.select_chars(3, 0, 0);
    session.settle();
    assert!(session.has_label("Multi-column"), "no cursor, o bloco cru");
}

#[test]
fn ao_vivo_os_links_viram_cartoes_fora_do_cursor() {
    let mut session = nota(LINKS, "Live preview");
    assert!(session.has_label("Google Drive · planilha"));
    session.key(CTRL, egui::Key::Home);
    session.settle();
    assert!(
        !session.has_label("Google Drive · planilha"),
        "no cursor, o Markdown"
    );
    assert_eq!(session.active_text(), LINKS);
}

const VITRINE: &str = "# Reforma da sala\n\n\
> [!multi-column]\n>\n\
> > [!todo] A fazer\n> > - [ ] Comprar tinta\n> > - [ ] Medir a parede\n>\n\
> > [!warning] Fazendo\n> > - [x] Escolher as cores\n> >\n> > Orçamento com a marcenaria.\n>\n\
> > [!example] Feito\n> > - [x] Visita do pintor\n\n\
A obra deve durar ==duas semanas==%%Ana 2026-12-29: Confirmar o prazo com a equipe antes de \
avisar a família.%%, começando pela sala. %%um recado escondido%%\n\n\
[Orçamento da obra](https://docs.google.com/spreadsheets/d/1)\n\
[Projeto da reforma](https://github.com/ana/reforma)\n\
[Loja de tintas](https://maps.app.goo.gl/abc)\n\
https://exemplo.com.br/cores\n\
https://painel.interno.da-loja.um-nome-de-servidor-bem-comprido.exemplo.com.br/x\n\n\
fim\n";

#[test]
#[ignore = "grava PNGs: RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian prints_readme -- --ignored"]
fn prints_readme_blocos() {
    for escuro in [false, true] {
        let tema = if escuro { "escuro" } else { "claro" };
        let abrir = |tamanho: [f32; 2], modo: &str| {
            let mut session = abrir_tam(
                &[("Reforma.md", VITRINE)],
                Palette::default(),
                escuro,
                tamanho,
            );
            session.edit("Reforma", modo);
            session.settle();
            session
        };
        for (nome, tamanho) in [
            ("larga", [1700.0, 1000.0]),
            ("media", [1150.0, 1000.0]),
            ("estreita", [760.0, 1200.0]),
        ] {
            let mut session = abrir(tamanho, "Reading view");
            gravar(&mut session, &format!("blocos-leitura-{nome}-{tema}.png"));
            let mut session = abrir(tamanho, "Live preview");
            gravar(&mut session, &format!("blocos-aovivo-{nome}-{tema}.png"));
        }
        // O cursor dentro das colunas: o Markdown.
        let mut session = abrir([1150.0, 1000.0], "Live preview");
        session.select_chars(5, 4, 0);
        gravar(&mut session, &format!("blocos-aovivo-cursor-{tema}.png"));
        // O menu "/" nas colunas e a janelinha do comentário.
        let mut session = abrir([1150.0, 800.0], "Live preview");
        session.key(CTRL, egui::Key::End);
        session.type_chars("\n/colu");
        gravar(&mut session, &format!("blocos-menu-barra-{tema}.png"));
        session.key(NONE, egui::Key::Escape);
        session.select_chars(0, 2, 7);
        gravar(&mut session, &format!("blocos-barra-selecao-{tema}.png"));
        session.command("Comment");
        session.type_chars("Ver com a Ana");
        gravar(&mut session, &format!("blocos-comentar-{tema}.png"));
    }
}
