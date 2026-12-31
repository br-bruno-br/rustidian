//! Item 15: o menu "/" de blocos. Os testes digitam e apertam teclas como o dono faria (um
//! caractere por quadro) e clicam nos itens com o ponteiro de verdade (move, aperta e solta, um
//! evento por quadro), nos retângulos que o menu registra para os testes
//! (`slash_menu_ui::test_rects`): o clique tira o foco do editor, e o menu tem de aguentar isso
//! entre o apertar e o soltar.

use super::edicao::NONE;
use super::*;
use std::collections::HashMap;

const MODES: [&str; 2] = ["Source editing", "Live preview"];
/// A nota termina numa linha vazia: o cursor (Ctrl+End) já fica onde se digita a barra.
const BASE: &str = "# Menu\n\nUm parágrafo.\n\n";
const ITENS: [&str; 19] = [
    "heading-1",
    "heading-2",
    "heading-3",
    "heading-4",
    "bulleted-list",
    "numbered-list",
    "task",
    "quote",
    "code-block",
    "table",
    "divider",
    "callout",
    "2-columns",
    "3-columns",
    "equation-block",
    "mermaid-diagram",
    "image",
    "embedded-note",
    "table-of-contents",
];

impl Session {
    /// Os retângulos que o menu registrou no último quadro (vazio se ele não foi desenhado).
    pub(super) fn menu_rects(&self) -> HashMap<String, egui::Rect> {
        crate::slash_menu_ui::test_rects(&self.harness.ctx)
    }

    pub(super) fn menu_visible(&self) -> bool {
        self.menu_rects().contains_key("slash-menu")
    }

    /// A nota `Menu` com `text` aberta no modo pedido, o cursor no fim.
    pub(super) fn menu_note(text: &str, mode: &str) -> Session {
        let mut session = Session::open_with(&[("Menu.md", text.as_bytes())]);
        session.edit("Menu", mode);
        session
    }

    /// Clica no item `key` do menu com o ponteiro, um evento por quadro. O menu tem de
    /// continuar na tela entre o apertar e o soltar.
    pub(super) fn click_item(&mut self, key: &str) {
        let rect = self
            .menu_rects()
            .get(&format!("slash-menu:{key}"))
            .copied()
            .unwrap_or_else(|| {
                let mut known: Vec<_> = self.menu_rects().into_keys().collect();
                known.sort();
                panic!("o menu não tem o item {key}; tem {known:?}")
            });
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
                    self.menu_visible(),
                    "o menu sumiu entre o apertar e o soltar do clique"
                );
            }
        }
        self.settle();
    }
}

#[test]
fn a_barra_no_comeco_da_linha_abre_o_menu_com_todos_os_blocos() {
    for mode in MODES {
        let mut session = Session::menu_note(BASE, mode);
        assert!(!session.menu_visible(), "{mode}: sem a barra não há menu");
        session.type_chars("/");
        assert!(session.menu_visible(), "{mode}: a barra abre o menu");
        let rects = session.menu_rects();
        for item in ITENS {
            assert!(
                rects.contains_key(&format!("slash-menu:{item}")),
                "{mode}: falta o item {item}"
            );
        }
        let menu = rects["slash-menu"];
        let content = session.harness.ctx.content_rect();
        assert!(
            content.contains_rect(menu),
            "{mode}: o menu {menu:?} passa da tela {content:?}"
        );
        assert_eq!(
            session.active_text(),
            format!("{BASE}/"),
            "{mode}: a barra continua no texto enquanto o menu está aberto"
        );
    }
}

#[test]
fn barra_tab_enter_vira_tabela_com_o_cursor_na_primeira_celula() {
    for mode in MODES {
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/");
        session.type_chars("tab");
        assert!(session.menu_visible(), "{mode}: o filtro mantém o menu");
        let rects = session.menu_rects();
        assert!(rects.contains_key("slash-menu:table"), "{mode}");
        assert!(
            !rects.contains_key("slash-menu:quote"),
            "{mode}: o filtro tira os outros itens"
        );
        session.key(NONE, egui::Key::Enter);
        assert!(!session.menu_visible(), "{mode}: escolher fecha o menu");
        assert_eq!(
            session.active_text(),
            format!("{BASE}|     |     |\n| --- | --- |\n|     |     |\n"),
            "{mode}: a barra e o filtro saem e a linha vira a tabela"
        );
        session.type_chars("Nome");
        // A tabela da tela alarga a célula por conta própria: o que importa é que "Nome" caiu na
        // primeira célula do cabeçalho e a segunda ficou vazia.
        let text = session.active_text();
        let header = text.lines().nth(4).unwrap_or_default();
        let cells: Vec<_> = header.split('|').map(str::trim).collect();
        assert_eq!(
            cells,
            ["", "Nome", "", ""],
            "{mode}: o texto entra na primeira célula: {text:?}"
        );
        assert_eq!(
            text.lines().nth(5),
            Some("| --- | --- |"),
            "{mode}: {text:?}"
        );
    }
}

#[test]
fn barra_seta_para_baixo_enter_escolhe_o_segundo_item() {
    for mode in MODES {
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/");
        session.key(NONE, egui::Key::ArrowDown);
        session.key(NONE, egui::Key::Enter);
        assert_eq!(session.active_text(), format!("{BASE}## "), "{mode}");
        session.type_chars("Dois");
        assert_eq!(session.active_text(), format!("{BASE}## Dois"), "{mode}");
        // As setas não mexem no cursor do texto enquanto o menu está aberto, e ↑ volta um item.
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/");
        for _ in 0..3 {
            session.key(NONE, egui::Key::ArrowDown);
        }
        session.key(NONE, egui::Key::ArrowUp);
        session.key(NONE, egui::Key::Enter);
        assert_eq!(
            session.active_text(),
            format!("{BASE}### "),
            "{mode}: três vezes ↓ e uma ↑ param no item 3"
        );
    }
}

#[test]
fn o_filtro_acha_sem_acento_e_sem_diferenciar_maiusculas() {
    for mode in MODES {
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/");
        session.type_chars("CITAÇ");
        let rects = session.menu_rects();
        assert!(rects.contains_key("slash-menu:quote"), "{mode}");
        assert_eq!(
            rects
                .keys()
                .filter(|key| key.starts_with("slash-menu:"))
                .count(),
            1,
            "{mode}: só a citação casa com CITAÇ"
        );
        session.key(NONE, egui::Key::Enter);
        assert_eq!(session.active_text(), format!("{BASE}> "), "{mode}");
    }
}

#[test]
fn tit_acha_os_quatro_titulos() {
    for mode in MODES {
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/tit");
        let rects = session.menu_rects();
        for item in ["heading-1", "heading-2", "heading-3", "heading-4"] {
            assert!(rects.contains_key(&format!("slash-menu:{item}")), "{mode}");
        }
        assert_eq!(
            rects
                .keys()
                .filter(|key| key.starts_with("slash-menu:"))
                .count(),
            4,
            "{mode}"
        );
    }
}

#[test]
fn clicar_num_item_aplica_o_bloco_e_devolve_o_foco_ao_editor() {
    for mode in MODES {
        for (item, esperado, depois) in [
            ("quote", "> ", "> x"),
            ("bulleted-list", "- ", "- x"),
            ("task", "- [ ] ", "- [ ] x"),
            ("code-block", "```\n\n```", "```\nx\n```"),
            ("callout", "> [!note]\n> ", "> [!note]\n> x"),
        ] {
            let mut session = Session::menu_note(BASE, mode);
            session.type_chars("/");
            session.click_item(item);
            assert!(
                !session.menu_visible(),
                "{mode}/{item}: o clique fecha o menu"
            );
            assert_eq!(
                session.active_text(),
                format!("{BASE}{esperado}"),
                "{mode}/{item}"
            );
            session.type_chars("x");
            assert_eq!(
                session.active_text(),
                format!("{BASE}{depois}"),
                "{mode}/{item}: o cursor ficou onde se escreve"
            );
        }
    }
}

#[test]
fn clicar_num_item_com_filtro_tira_a_barra_e_o_filtro() {
    for mode in MODES {
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/tit");
        session.click_item("heading-3");
        assert_eq!(session.active_text(), format!("{BASE}### "), "{mode}");
    }
}

#[test]
fn esc_fecha_o_menu_e_mantem_a_barra_digitada() {
    for mode in MODES {
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/");
        assert!(session.menu_visible(), "{mode}");
        session.key(NONE, egui::Key::Escape);
        assert!(!session.menu_visible(), "{mode}: Esc fecha o menu");
        assert_eq!(session.active_text(), format!("{BASE}/"), "{mode}");
        // Continuar digitando não reabre o menu: a barra virou texto.
        session.type_chars("abc");
        assert!(!session.menu_visible(), "{mode}: o menu fechado não volta");
        assert_eq!(session.active_text(), format!("{BASE}/abc"), "{mode}");
        // Enter agora é a quebra de linha de sempre.
        session.key(NONE, egui::Key::Enter);
        assert_eq!(session.active_text(), format!("{BASE}/abc\n"), "{mode}");
    }
}

#[test]
fn espaco_logo_depois_da_barra_fecha_o_menu() {
    for mode in MODES {
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/");
        assert!(session.menu_visible(), "{mode}");
        session.type_chars(" ");
        assert!(!session.menu_visible(), "{mode}: espaço fecha o menu");
        assert_eq!(session.active_text(), format!("{BASE}/ "), "{mode}");
        session.type_chars("texto");
        assert!(!session.menu_visible(), "{mode}");
    }
}

#[test]
fn filtro_sem_item_fecha_o_menu_e_apagar_traz_de_volta() {
    for mode in MODES {
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/zzz");
        assert!(!session.menu_visible(), "{mode}: sem item o menu fecha");
        assert_eq!(session.active_text(), format!("{BASE}/zzz"), "{mode}");
        // Enter, sem menu, quebra a linha como sempre.
        for _ in 0..3 {
            session.key(NONE, egui::Key::Backspace);
        }
        assert!(session.menu_visible(), "{mode}: de volta só com a barra");
    }
}

#[test]
fn barra_no_meio_do_texto_nao_abre_o_menu() {
    for mode in MODES {
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("sim e/ou nao");
        assert!(!session.menu_visible(), "{mode}: e/ou");
        assert_eq!(
            session.active_text(),
            format!("{BASE}sim e/ou nao"),
            "{mode}"
        );
        // Um caminho no começo da linha, depois de algo antes da barra.
        session.key(NONE, egui::Key::Enter);
        session.type_chars("veja pasta/");
        assert!(!session.menu_visible(), "{mode}: caminho");
        // Item de lista: o marcador conta como texto antes da barra.
        session.key(NONE, egui::Key::Enter);
        session.type_chars("- /");
        assert!(
            !session.menu_visible(),
            "{mode}: depois do marcador de lista"
        );
    }
}

#[test]
fn barra_dentro_de_bloco_de_codigo_nao_abre_o_menu() {
    for mode in MODES {
        let mut session = Session::menu_note("# Menu\n\n```\nlinha\n", mode);
        session.type_chars("/");
        assert!(!session.menu_visible(), "{mode}: cerca aberta");
        assert_eq!(
            session.active_text(),
            "# Menu\n\n```\nlinha\n/",
            "{mode}: a barra entra como texto"
        );
        // Uma cerca já fechada deixa a barra abrir o menu de novo.
        let mut session = Session::menu_note("# Menu\n\n```\nlinha\n```\n\n", mode);
        session.type_chars("/");
        assert!(session.menu_visible(), "{mode}: depois da cerca fechada");
    }
}

#[test]
fn barra_na_linha_recuada_de_uma_lista_abre_o_menu() {
    for mode in MODES {
        let mut session = Session::menu_note("- item\n  ", mode);
        session.type_chars("/");
        assert!(session.menu_visible(), "{mode}: linha de recuo");
        session.type_chars("tar");
        session.key(NONE, egui::Key::Enter);
        assert_eq!(
            session.active_text(),
            "- item\n  - [ ] ",
            "{mode}: o recuo fica e a tarefa entra aninhada"
        );
    }
}

#[test]
fn desfazer_devolve_a_barra_digitada() {
    for mode in MODES {
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/tit");
        session.key(NONE, egui::Key::Enter);
        assert_eq!(session.active_text(), format!("{BASE}# "), "{mode}");
        session.key(CTRL, egui::Key::Z);
        assert_eq!(session.active_text(), format!("{BASE}/tit"), "{mode}");
    }
}

#[test]
fn o_arquivo_fica_em_markdown_puro() {
    let mut session = Session::menu_note(BASE, "Source editing");
    session.type_chars("/");
    session.key(NONE, egui::Key::ArrowDown);
    session.key(NONE, egui::Key::Enter);
    session.type_chars("Seção");
    session.assert_saved(
        "Menu.md",
        format!("{BASE}## Seção").as_bytes(),
        "só Markdown, sem sobra do menu",
    );
}

/// Uma nota comprida: o cursor (Ctrl+End) fica no fim visível do editor, sem lugar embaixo.
fn nota_comprida() -> String {
    let mut text = String::from("# Menu\n\n");
    for n in 1..=30 {
        text.push_str(&format!("Linha {n} da nota.\n\n"));
    }
    text
}

#[test]
fn o_popup_fica_dentro_do_editor_e_nao_cobre_a_linha_nem_a_aba() {
    for mode in MODES {
        for altura in [800.0, 480.0] {
            let mut session = Session::open_with(&[("Menu.md", nota_comprida().as_bytes())]);
            session.harness.set_size(egui::vec2(1280.0, altura));
            session.edit("Menu", mode);
            session.type_chars("/");
            let what = format!("{mode}, janela de {altura} px");
            assert!(session.menu_visible(), "{what}");
            let rects = session.menu_rects();
            let (popup, area, anchor) = (
                rects["slash-menu"],
                rects["slash-area"],
                rects["slash-anchor"],
            );
            assert!(
                area.expand(0.5).contains_rect(popup),
                "{what}: o popup {popup:?} passa da área do editor {area:?}"
            );
            assert!(
                !popup.intersects(anchor),
                "{what}: o popup {popup:?} cobre a linha do cursor {anchor:?}"
            );
            // Nada que está acima do editor (a aba "Menu", o título, voltar/avançar) fica coberto.
            let acima: Vec<_> = session
                .harness
                .query_all_by_label_contains("Menu")
                .map(|node| node.rect())
                .filter(|rect| rect.top() < area.top())
                .collect();
            assert!(!acima.is_empty(), "{what}: a aba da nota não foi achada");
            for rect in acima {
                assert!(
                    !popup.intersects(rect),
                    "{what}: o popup {popup:?} cobre {rect:?}, acima do editor {area:?}"
                );
            }
            let ultimo = rects["slash-menu:table-of-contents"];
            if altura < 600.0 {
                // Sem espaço para os 19 itens: a lista rola e o último fica fora da vista...
                assert!(
                    !popup.contains_rect(ultimo),
                    "{what}: com pouco espaço a lista tem de rolar"
                );
                // ...até as setas chegarem a ele: o item escolhido continua visível.
                for _ in 0..18 {
                    session.key(NONE, egui::Key::ArrowDown);
                }
                let rects = session.menu_rects();
                assert!(
                    rects["slash-menu"]
                        .expand(0.5)
                        .contains_rect(rects["slash-menu:table-of-contents"]),
                    "{what}: o item escolhido saiu da parte visível"
                );
                session.key(NONE, egui::Key::Enter);
                assert!(
                    session.active_text().ends_with("- [[#Menu]]"),
                    "{what}: {:?}",
                    session.active_text()
                );
            }
        }
    }
}

// ------------------------------------------------------------------------------ capturas

/// A nota das capturas: texto de verdade acima da linha onde se digita a barra.
const CAPTURA: &str = "# Plano da semana\n\nO que fazer antes de sexta, com calma e sem pressa.\n\n- Revisar os textos\n- Conferir os preços\n\n";

fn pasta_das_capturas() -> PathBuf {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    );
    std::fs::create_dir_all(&dir).expect("pasta dos prints");
    dir
}

/// O app no tema pedido, como a escolha "Claro"/"Escuro" das configurações faria.
fn tema_da_captura(session: &mut Session, dark: bool) {
    let ctx = session.app().ctx.clone();
    let appearance = crate::theme::Appearance::from_dark(dark);
    session.app_mut().appearance = appearance;
    crate::theme::apply_appearance(&ctx, appearance);
    session.app_mut().dark = dark;
    session.settle();
}

fn gravar_captura(session: &mut Session, arquivo: &Path) {
    for _ in 0..8 {
        session.harness.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    // Duas renderizações: a primeira põe no atlas as letras que acabaram de aparecer.
    let _ = session.harness.render();
    session.settle();
    let image = session.harness.render().expect("renderização com wgpu");
    image.save(arquivo).expect("gravar o PNG");
    eprintln!("gravado: {}", arquivo.display());
}

/// `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian menu_barra_capturas -- --ignored`
/// grava `menu-barra-{claro,escuro}.png` (a lista inteira) e `menu-barra-filtro-{claro,escuro}.png`
/// (depois de digitar "tit").
#[test]
#[ignore = "UX: gera as capturas do menu /; precisa de RUSTIDIAN_PRINTS_DIR"]
fn menu_barra_capturas() {
    let dir = pasta_das_capturas();
    for dark in [false, true] {
        let tema = if dark { "escuro" } else { "claro" };
        for (nome, filtro) in [("menu-barra", ""), ("menu-barra-filtro", "tit")] {
            let mut session = Session::menu_note(CAPTURA, "Live preview");
            tema_da_captura(&mut session, dark);
            session.type_chars("/");
            session.type_chars(filtro);
            assert!(session.menu_visible(), "o menu abre para a captura");
            gravar_captura(&mut session, &dir.join(format!("{nome}-{tema}.png")));
        }
    }
}
