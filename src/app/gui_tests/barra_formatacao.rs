//! UX v1: a barra de formatação que aparece acima do texto selecionado. Os testes mexem na barra
//! com cliques de verdade (o ponteiro se move, aperta e solta, um evento por quadro) nos
//! retângulos que ela registra para os testes (`format_bar_ui::test_rects`): o defeito mais
//! provável, a barra sumir entre o apertar e o soltar porque o clique tira o foco do editor, só
//! aparece assim. A seleção é feita pelo teclado, como o dono faria.

use super::edicao::{NONE, SHIFT};
use super::*;
use std::collections::HashMap;

const MODES: [&str; 2] = ["Source editing", "Live preview"];
const TEXTO: &str = "# Barra\n\nUm texto simples para formatar.\n\nOutra linha aqui.\n";
const CONTROLES: [&str; 12] = [
    "turn-into",
    "wikilink",
    "external-link",
    "bold",
    "italic",
    "strikethrough",
    "code",
    "math",
    "highlight",
    "color",
    "clear",
    "more",
];

impl Session {
    /// Os retângulos que a barra registrou no último quadro (vazio se ela não foi desenhada).
    pub(super) fn bar_rects(&self) -> HashMap<String, egui::Rect> {
        crate::format_bar_ui::test_rects(&self.harness.ctx)
    }

    pub(super) fn bar_rect(&self, name: &str) -> Option<egui::Rect> {
        self.bar_rects().get(name).copied()
    }

    pub(super) fn bar_visible(&self) -> bool {
        self.bar_rect("format-bar").is_some()
    }

    /// Um clique de verdade no centro de `rect`: move, aperta e solta, um evento por quadro. A
    /// barra tem de continuar na tela entre o apertar e o soltar (o clique tira o foco do editor).
    pub(super) fn click_rect(&mut self, rect: egui::Rect) {
        let pos = rect.center();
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
            if pressed {
                assert!(
                    self.bar_visible(),
                    "a barra sumiu entre o apertar e o soltar do clique"
                );
            }
        }
        self.settle();
    }

    /// Clica no controle `name` da barra (`bold`, `turn-into:heading-2`, `color:blue`...).
    pub(super) fn click_bar(&mut self, name: &str) {
        let rect = self
            .bar_rect(&format!("format-bar:{name}"))
            .unwrap_or_else(|| {
                let mut known: Vec<_> = self.bar_rects().into_keys().collect();
                known.sort();
                panic!("a barra não tem o controle {name}; tem {known:?}")
            });
        self.click_rect(rect);
    }

    /// Seleciona `len` caracteres da linha `line` (a primeira é 0) a partir da coluna `col`, só
    /// com o teclado: Ctrl+Home, setas para baixo, Home, setas para a direita e Shift+direita.
    pub(super) fn select_chars(&mut self, line: usize, col: usize, len: usize) {
        self.key(CTRL, egui::Key::Home);
        for _ in 0..line {
            self.key(NONE, egui::Key::ArrowDown);
        }
        self.key(NONE, egui::Key::Home);
        for _ in 0..col {
            self.key(NONE, egui::Key::ArrowRight);
        }
        for _ in 0..len {
            self.key(SHIFT, egui::Key::ArrowRight);
        }
    }

    /// A nota `name` aberta no modo pedido, com `text` no lugar do conteúdo.
    pub(super) fn bar_note(name: &str, text: &str, mode: &str) -> Session {
        let file = format!("{name}.md");
        let mut session = Session::open_with(&[(file.as_str(), text.as_bytes())]);
        session.edit(name, mode);
        session
    }
}

/// A barra fica dentro da área do editor e não cobre nenhum retângulo da seleção.
fn assert_geometry(session: &Session, what: &str) {
    let rects = session.bar_rects();
    let bar = rects["format-bar"];
    let area = rects["area"];
    assert!(
        area.expand(0.5).contains_rect(bar),
        "{what}: a barra {bar:?} passa da área do editor {area:?}"
    );
    let selection: Vec<_> = rects
        .iter()
        .filter(|(name, _)| name.starts_with("selection:"))
        .collect();
    assert!(!selection.is_empty(), "{what}: sem retângulo de seleção");
    for (name, rect) in selection {
        assert!(
            !bar.intersects(*rect),
            "{what}: a barra {bar:?} cobre {name} {rect:?}"
        );
    }
}

#[test]
fn aparece_ao_selecionar_pelo_teclado_e_some_sem_selecao() {
    for mode in MODES {
        let mut session = Session::bar_note("Barra", TEXTO, mode);
        session.key(CTRL, egui::Key::Home);
        session.key(NONE, egui::Key::ArrowDown);
        session.key(NONE, egui::Key::ArrowDown);
        assert!(!session.bar_visible(), "{mode}: sem seleção não há barra");
        session.key(SHIFT, egui::Key::ArrowRight);
        assert!(session.bar_visible(), "{mode}: Shift+seta mostra a barra");
        let rects = session.bar_rects();
        for control in CONTROLES {
            assert!(
                rects.contains_key(&format!("format-bar:{control}")),
                "{mode}: falta o controle {control}"
            );
        }
        // Recolher a seleção esconde a barra; Shift+End a traz de volta.
        session.key(NONE, egui::Key::ArrowRight);
        assert!(!session.bar_visible(), "{mode}: sem seleção a barra some");
        session.key(SHIFT, egui::Key::End);
        assert!(session.bar_visible(), "{mode}: Shift+End mostra a barra");
        // Digitar troca a seleção: sem seleção, sem barra.
        session.type_text("x");
        assert!(!session.bar_visible(), "{mode}: digitar esconde a barra");
    }
}

#[test]
fn clicar_em_negrito_envolve_e_clicar_de_novo_desenrola() {
    for mode in MODES {
        let mut session = Session::bar_note("Barra", TEXTO, mode);
        session.select_chars(2, 3, 5);
        assert!(session.bar_visible(), "{mode}: a barra apareceu");
        session.click_bar("bold");
        assert_eq!(
            session.active_text(),
            TEXTO.replace("Um texto", "Um **texto**"),
            "{mode}: o clique envolveu"
        );
        assert!(
            !session.has_label("Selecionar tudo"),
            "{mode}: clicar na barra não abre o menu de contexto"
        );
        assert!(
            session.bar_visible(),
            "{mode}: a barra segue com o texto marcado"
        );
        session.click_bar("bold");
        assert_eq!(
            session.active_text(),
            TEXTO,
            "{mode}: o segundo clique desenrolou"
        );
        session.assert_saved("Barra.md", TEXTO.as_bytes(), mode);
    }
}

#[test]
fn ctrl_z_depois_do_negrito_volta_o_texto() {
    for mode in MODES {
        let mut session = Session::bar_note("Barra", TEXTO, mode);
        session.select_chars(2, 3, 5);
        session.click_bar("bold");
        assert_ne!(session.active_text(), TEXTO, "{mode}: o negrito entrou");
        session.key(CTRL, egui::Key::Z);
        assert_eq!(
            session.active_text(),
            TEXTO,
            "{mode}: Ctrl+Z voltou o texto"
        );
    }
}

#[test]
fn transformar_em_titulo_2() {
    for mode in MODES {
        let mut session = Session::bar_note("Barra", TEXTO, mode);
        session.select_chars(2, 3, 5);
        assert!(
            session.has_label("Transformar em: Texto"),
            "{mode}: o botão mostra o tipo atual"
        );
        session.click_bar("turn-into");
        for item in [
            "paragraph",
            "heading-1",
            "heading-2",
            "heading-3",
            "bullet",
            "numbered",
            "task",
            "quote",
            "code-block",
        ] {
            assert!(
                session
                    .bar_rect(&format!("format-bar:turn-into:{item}"))
                    .is_some(),
                "{mode}: o menu não tem {item}"
            );
        }
        session.click_bar("turn-into:heading-2");
        assert_eq!(
            session.active_text(),
            TEXTO.replace("\nUm texto", "\n## Um texto"),
            "{mode}: a linha virou título 2"
        );
        assert!(
            session.has_label("Transformar em: Título 2"),
            "{mode}: o botão passa a mostrar Título 2"
        );
        assert!(
            session.bar_rect("format-bar:turn-into:heading-1").is_none(),
            "{mode}: o menu fechou depois da escolha"
        );
    }
}

#[test]
fn transformar_tres_linhas_em_lista_numerada() {
    for mode in MODES {
        let mut session = Session::bar_note("Lista", "a\nb\nc\n", mode);
        session.key(CTRL, egui::Key::Home);
        session.key(SHIFT, egui::Key::ArrowDown);
        session.key(SHIFT, egui::Key::ArrowDown);
        session.key(SHIFT, egui::Key::End);
        assert!(session.bar_visible(), "{mode}: três linhas marcadas");
        session.click_bar("turn-into");
        session.click_bar("turn-into:numbered");
        assert_eq!(
            session.active_text(),
            "1. a\n2. b\n3. c\n",
            "{mode}: lista numerada em sequência"
        );
        session.key(CTRL, egui::Key::Z);
        assert_eq!(session.active_text(), "a\nb\nc\n", "{mode}: Ctrl+Z desfaz");
    }
}

#[test]
fn cor_azul_marca_o_trecho() {
    for mode in MODES {
        let mut session = Session::bar_note("Barra", TEXTO, mode);
        session.select_chars(2, 3, 5);
        session.click_bar("color");
        for color in ["blue", "green", "orange", "purple", "red", "yellow"] {
            assert!(
                session
                    .bar_rect(&format!("format-bar:color:{color}"))
                    .is_some(),
                "{mode}: falta a cor {color}"
            );
        }
        session.click_bar("color:blue");
        assert_eq!(
            session.active_text(),
            TEXTO.replace("Um texto", "Um ==🔵texto=="),
            "{mode}: destaque azul do Obsidian"
        );
    }
}

#[test]
fn link_externo_poe_o_cursor_entre_os_parenteses() {
    for mode in MODES {
        let mut session = Session::bar_note("Barra", TEXTO, mode);
        session.select_chars(2, 3, 5);
        session.click_bar("external-link");
        assert_eq!(
            session.active_text(),
            TEXTO.replace("Um texto", "Um [texto]()"),
            "{mode}: o link sem endereço"
        );
        session.type_text("https://exemplo.org");
        assert_eq!(
            session.active_text(),
            TEXTO.replace("Um texto", "Um [texto](https://exemplo.org)"),
            "{mode}: o endereço digitado cai entre os parênteses"
        );
    }
}

#[test]
fn limpar_formatacao_tira_as_marcas() {
    for mode in MODES {
        let text = "um **negrito** e ==destaque== aqui\n";
        let mut session = Session::bar_note("Limpa", text, mode);
        session.select_chars(0, 5, 7);
        session.click_bar("clear");
        assert_eq!(
            session.active_text(),
            "um negrito e ==destaque== aqui\n",
            "{mode}: só o negrito saiu"
        );
        // Sem marca nenhuma, clicar de novo em Limpar formatação não muda nada.
        session.assert_saved("Limpa.md", b"um negrito e ==destaque== aqui\n", mode);
        session.click_bar("clear");
        assert_eq!(session.active_text(), "um negrito e ==destaque== aqui\n");
    }
}

#[test]
fn mais_recorta_e_busca_a_selecao() {
    let mut session = Session::bar_note("Barra", TEXTO, "Source editing");
    session.select_chars(2, 3, 5);
    session.click_bar("more");
    for item in ["copy", "cut", "search", "history"] {
        assert!(
            session
                .bar_rect(&format!("format-bar:more:{item}"))
                .is_some(),
            "o menu Mais não tem {item}"
        );
    }
    session.click_bar("more:cut");
    assert_eq!(session.active_text(), TEXTO.replace("Um texto", "Um "));
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), TEXTO);
    session.select_chars(2, 3, 5);
    session.click_bar("more");
    session.click_bar("more:search");
    assert!(session.app().searching, "a busca lateral abriu");
    assert_eq!(session.app().search, "texto");
    assert_eq!(session.active_text(), TEXTO, "buscar não muda a nota");
}

#[test]
fn fica_dentro_do_editor_sem_cobrir_a_selecao_e_vai_para_baixo_rente_ao_topo() {
    let mut linhas = String::from("# Topo da nota\n\n");
    for n in 1..=30 {
        linhas.push_str(&format!(
            "Linha {n} com bastante texto para encher a página.\n\n"
        ));
    }
    linhas.push_str(&format!("{}\n", "abcdefghij ".repeat(14)));
    let mut session = Session::bar_note("Posicao", &linhas, "Source editing");
    // Na primeira linha da nota ainda há margem acima do texto: a barra cabe ali.
    session.select_chars(0, 2, 4);
    assert_geometry(&session, "na primeira linha");
    // No meio da nota há espaço: a barra vai para cima, começando no x do início da seleção.
    session.select_chars(8, 6, 5);
    assert_geometry(&session, "no meio");
    let bar = session.bar_rect("format-bar").unwrap();
    let selection = session.bar_rect("selection:0").unwrap();
    assert!(
        bar.bottom() <= selection.top(),
        "no meio a barra {bar:?} fica acima da seleção {selection:?}"
    );
    assert!(
        (bar.left() - selection.left()).abs() < 1.0,
        "a barra {bar:?} começa no x da seleção {selection:?}"
    );
    // Rolada até a linha ficar rente à borda de cima da área: não há espaço acima, a barra vai
    // para baixo da seleção sem sair da área.
    session.key(CTRL, egui::Key::End);
    for _ in 0..40 {
        session.key(NONE, egui::Key::ArrowUp);
    }
    for _ in 0..4 {
        session.key(SHIFT, egui::Key::ArrowRight);
    }
    assert!(session.bar_visible());
    assert_geometry(&session, "rente ao topo");
    let rects = session.bar_rects();
    let (area, bar, selection) = (rects["area"], rects["format-bar"], rects["selection:0"]);
    assert!(
        selection.top() - area.top() < bar.height() + 6.0,
        "o teste precisa da linha rente ao topo: área {area:?}, seleção {selection:?}"
    );
    assert!(
        bar.top() >= selection.bottom(),
        "sem espaço acima, a barra {bar:?} fica abaixo da seleção {selection:?}"
    );
}

#[test]
fn recua_para_a_esquerda_quando_passaria_da_borda() {
    let linha = "abcdefghij ".repeat(14);
    let mut session = Session::bar_note("Borda", &format!("{linha}\n"), "Source editing");
    session.key(CTRL, egui::Key::Home);
    session.key(NONE, egui::Key::End);
    for _ in 0..4 {
        session.key(SHIFT, egui::Key::ArrowLeft);
    }
    assert!(session.bar_visible());
    assert_geometry(&session, "na borda");
    let bar = session.bar_rect("format-bar").unwrap();
    let selection = session.bar_rect("selection:0").unwrap();
    assert!(
        selection.left() > bar.left() + 1.0,
        "a barra {bar:?} recuou para não passar da borda; a seleção começa em {selection:?}"
    );
}

#[test]
fn escondida_com_varios_cursores() {
    let mut session = Session::bar_note("Multi", "foo bar foo baz foo", "Source editing");
    session.key(CTRL, egui::Key::Home);
    session.key(NONE, egui::Key::ArrowRight);
    session.key(CTRL, egui::Key::D);
    assert_eq!(session.app().editor.multi_cursor_count(), 1);
    assert!(
        session.bar_visible(),
        "a palavra marcada, um cursor só: barra"
    );
    session.key(CTRL, egui::Key::D);
    assert_eq!(session.app().editor.multi_cursor_count(), 2);
    assert!(!session.bar_visible(), "com dois cursores a barra some");
}

#[test]
fn escondida_no_modo_leitura() {
    let mut session = Session::bar_note("Barra", TEXTO, "Source editing");
    session.select_chars(2, 3, 5);
    assert!(session.bar_visible());
    session.key(CTRL, egui::Key::E);
    let app = session.app();
    assert_eq!(
        app.tabs[app.active].view,
        rustidian::tab::View::Read,
        "Ctrl+E levou ao modo leitura"
    );
    assert!(!session.bar_visible(), "no modo leitura não há barra");
}

#[test]
fn nao_aparece_em_texto_puro() {
    let mut session = Session::open_with(&[("Puro.txt", b"linha de texto puro\n")]);
    session.key(CTRL, egui::Key::O);
    session.type_text("Puro.txt");
    session.key(NONE, egui::Key::Enter);
    session.key(CTRL, egui::Key::Home);
    for _ in 0..3 {
        session.key(SHIFT, egui::Key::ArrowRight);
    }
    assert!(
        !session.bar_visible(),
        "texto puro não tem formatação Markdown"
    );
}

#[test]
fn o_menu_de_contexto_esconde_a_barra() {
    let mut session = Session::bar_note("Barra", TEXTO, "Source editing");
    session.select_chars(2, 3, 5);
    let selection = session.bar_rect("selection:0").unwrap();
    assert!(session.bar_visible());
    let pos = selection.center();
    session.harness.event(egui::Event::PointerMoved(pos));
    session.harness.step();
    for pressed in [true, false] {
        session.harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: NONE,
        });
        session.harness.step();
    }
    session.settle();
    assert!(
        session.has_label("Selecionar tudo"),
        "o menu de contexto abriu"
    );
    assert!(!session.bar_visible(), "com o menu aberto a barra some");
}
