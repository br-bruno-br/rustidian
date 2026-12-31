//! Plano da edição completa (desktop): os blocos novos do menu "/", o sublinhado, os submenus do
//! botão direito, os comandos da paleta e "Inserir imagem". Os capturadores no fim só rodam no
//! `prints.yml` (o nome deles começa com `prints_readme`, o filtro daquele workflow).

use super::edicao::{NONE, SHIFT};
use super::prints_readme::{gravar, vestir};
use super::*;
use egui_kittest::kittest::NodeT;
use rustidian::editor::{SlashItem, insert_block};

const MODES: [&str; 2] = ["Source editing", "Live preview"];
const BASE: &str = "# Menu\n\nUm parágrafo.\n\n";
const MERMAID: &str = "```mermaid\nflowchart LR\n    A[Início] --> B[Fim]\n```";
/// Um PNG transparente de 1x1.
const PNG: [u8; 67] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

impl Session {
    /// Um clique de verdade, um evento por quadro. Passa pelo `raw_input_hook` do app (`frame`):
    /// é ele que segura o clique direito na seleção para o cursor não sair do lugar.
    fn pointer_click(&mut self, pos: egui::Pos2, button: egui::PointerButton) {
        // Direto em `input_mut`: o que vai por `harness.event` não passa pelo gancho do `frame`.
        let events = &mut self.harness.input_mut().events;
        events.push(egui::Event::PointerMoved(pos));
        self.frame();
        for pressed in [true, false] {
            let event = egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: NONE,
            };
            self.harness.input_mut().events.push(event);
            self.frame();
        }
        for _ in 0..3 {
            self.frame();
        }
        self.settle();
    }

    /// O controle mais à direita com `label` no rótulo: num submenu aberto, o item dele.
    fn mais_a_direita(&self, label: &str) -> Option<egui::Rect> {
        self.harness
            .query_all_by_label_contains(label)
            .map(|node| node.rect())
            .max_by(|a, b| a.min.x.total_cmp(&b.min.x))
    }

    /// Botão direito em cima da seleção (o retângulo que a barra registrou).
    pub(super) fn botao_direito_na_selecao(&mut self) {
        let selection = self
            .bar_rect("selection:0")
            .expect("há uma seleção para o botão direito");
        self.pointer_click(selection.center(), egui::PointerButton::Secondary);
        assert!(
            self.has_label("Selecionar tudo"),
            "o menu de contexto abriu"
        );
    }

    /// O botão do submenu `menu`: o rótulo é o nome e, no máximo, a seta. Assim "Inserir" não
    /// acha o item "Inserir link", que fica na mesma coluna.
    fn botao_de_submenu(&self, menu: &str) -> Option<egui::Rect> {
        self.harness
            .query_all_by_label_contains(menu)
            .filter(|node| {
                let label = node.accesskit_node().label().unwrap_or_default();
                label
                    .strip_prefix(menu)
                    .is_some_and(|rest| !rest.chars().any(char::is_alphabetic))
            })
            .map(|node| node.rect())
            .max_by(|a, b| a.min.x.total_cmp(&b.min.x))
    }

    /// Abre o submenu `menu` e espera o item `item` aparecer.
    fn abrir_submenu(&mut self, menu: &str, item: &str) {
        let rect = self
            .botao_de_submenu(menu)
            .unwrap_or_else(|| panic!("não há o submenu {menu}"));
        // O item tem de aparecer numa coluna ao lado, não na do botão: "Tachado", por exemplo,
        // também está no menu principal.
        let aberto = |session: &Session| {
            session
                .mais_a_direita(item)
                .is_some_and(|found| !rect.x_range().contains(found.center().x))
        };
        self.harness.event(egui::Event::PointerMoved(rect.center()));
        self.settle();
        if !aberto(self) {
            self.pointer_click(rect.center(), egui::PointerButton::Primary);
        }
        assert!(aberto(self), "o submenu {menu} não mostrou {item}");
    }

    fn escolher(&mut self, item: &str) {
        let rect = self
            .mais_a_direita(item)
            .unwrap_or_else(|| panic!("não há o item {item}"));
        self.pointer_click(rect.center(), egui::PointerButton::Primary);
    }
}

#[test]
fn menu_barra_insere_os_blocos_novos_e_um_ctrl_z_desfaz_inteiro() {
    for mode in MODES {
        for (filtro, esperado) in [
            ("equacao", "$$\n\n$$".to_owned()),
            ("mermaid", MERMAID.to_owned()),
            ("incorporada", "![[]]".to_owned()),
            ("sumario", "- [[#Menu]]".to_owned()),
        ] {
            let mut session = Session::menu_note(BASE, mode);
            session.type_chars(&format!("/{filtro}"));
            assert!(session.menu_visible(), "{mode}/{filtro}");
            session.key(NONE, egui::Key::Enter);
            assert_eq!(
                session.active_text(),
                format!("{BASE}{esperado}"),
                "{mode}/{filtro}"
            );
            session.key(CTRL, egui::Key::Z);
            assert_eq!(
                session.active_text(),
                format!("{BASE}/{filtro}"),
                "{mode}/{filtro}: um Ctrl+Z desfaz o bloco inteiro"
            );
        }
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/tit");
        session.click_item("heading-4");
        session.type_chars("Quatro");
        assert_eq!(
            session.active_text(),
            format!("{BASE}#### Quatro"),
            "{mode}"
        );
    }
}

#[test]
fn a_equacao_deixa_o_cursor_entre_as_marcas() {
    for mode in MODES {
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/equacao");
        session.key(NONE, egui::Key::Enter);
        session.type_chars("x");
        assert_eq!(session.active_text(), format!("{BASE}$$\nx\n$$"), "{mode}");
    }
}

#[test]
fn sumario_de_nota_sem_titulo_avisa_e_nao_insere() {
    for mode in MODES {
        let mut session = Session::menu_note("sem título\n\n", mode);
        session.type_chars("/sumario");
        session.key(NONE, egui::Key::Enter);
        assert_eq!(session.active_text(), "sem título\n\n/sumario", "{mode}");
        assert!(session.has_label("não há sumário"), "{mode}");
    }
}

#[test]
fn imagem_pelo_menu_barra_so_entra_depois_de_escolhida() {
    let fora = tempfile::tempdir().expect("pasta de fora do cofre");
    let foto = fora.path().join("foto.png");
    std::fs::write(&foto, PNG).expect("imagem");
    for mode in MODES {
        // Cancelar (pelo botão do aviso) não muda nada.
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/imagem");
        session.key(NONE, egui::Key::Enter);
        assert!(session.app().image_request.is_some(), "{mode}");
        assert!(session.has_label("Escolha uma imagem"), "{mode}");
        assert_eq!(session.active_text(), format!("{BASE}/imagem"), "{mode}");
        let cancel = session.mais_a_direita("Cancelar").expect("botão Cancelar");
        session.pointer_click(cancel.center(), egui::PointerButton::Primary);
        assert!(session.app().image_request.is_none(), "{mode}");
        assert_eq!(session.active_text(), format!("{BASE}/imagem"), "{mode}");

        // Escolher copia a imagem para o cofre e escreve o link num passo só do desfazer.
        let mut session = Session::menu_note(BASE, mode);
        session.type_chars("/imagem");
        session.key(NONE, egui::Key::Enter);
        session.app_mut().finish_image_pick(Ok(Some(foto.clone())));
        session.settle();
        assert_eq!(
            session.active_text(),
            format!("{BASE}![[foto.png]]"),
            "{mode}: {:?}",
            session.app().error
        );
        assert_eq!(
            std::fs::read(session.path("foto.png")).expect("cópia no cofre"),
            PNG,
            "{mode}"
        );
        session.key(CTRL, egui::Key::Z);
        assert_eq!(session.active_text(), format!("{BASE}/imagem"), "{mode}");
    }
}

#[test]
fn imagem_nao_entra_se_a_nota_mudou_e_anexo_do_cofre_nao_e_copiado() {
    let fora = tempfile::tempdir().expect("pasta de fora do cofre");
    let foto = fora.path().join("foto.png");
    std::fs::write(&foto, PNG).expect("imagem");
    let mut session = Session::menu_note(BASE, "Source editing");
    session.command("Inserir: Imagem");
    assert!(session.app().image_request.is_some());
    let active = session.app().active;
    session.app_mut().tabs[active]
        .document
        .text
        .push_str("outra");
    session.app_mut().finish_image_pick(Ok(Some(foto.clone())));
    session.settle();
    assert_eq!(session.active_text(), format!("{BASE}outra"));
    assert!(
        session
            .app()
            .error
            .as_deref()
            .is_some_and(|error| error.contains("Nada foi inserido")),
        "{:?}",
        session.app().error
    );
    assert!(!session.path("foto.png").exists(), "nada foi copiado");

    let mut session = Session::open_with(&[("Menu.md", BASE.as_bytes()), ("anexo.png", &PNG)]);
    session.edit("Menu", "Source editing");
    session.command("Inserir: Imagem");
    let anexo = session.path("anexo.png");
    session.app_mut().finish_image_pick(Ok(Some(anexo)));
    session.settle();
    assert_eq!(session.active_text(), format!("{BASE}![[anexo.png]]"));
    let vault = session.app().vault.as_ref().expect("cofre");
    assert_eq!(vault.attachments, [PathBuf::from("anexo.png")]);
}

const NOTA: &str = "# Menu\n\num texto aqui\n";

#[test]
fn botao_direito_formatar_e_inserir_agem_na_selecao() {
    for mode in MODES {
        for (menu, item, esperado) in [
            ("Formatar", "Sublinhado", "# Menu\n\num <u>texto</u> aqui\n"),
            ("Formatar", "Tachado", "# Menu\n\num ~~texto~~ aqui\n"),
            (
                "Inserir",
                "Linha divisória",
                "# Menu\n\num texto aqui\n\n---\n\n",
            ),
            (
                "Inserir",
                "Sumário",
                "# Menu\n\num texto aqui\n\n- [[#Menu]]\n",
            ),
        ] {
            let mut session = Session::bar_note("Menu", NOTA, mode);
            session.select_chars(2, 3, 5);
            session.botao_direito_na_selecao();
            assert!(session.has_label("Negrito"), "os itens de antes continuam");
            session.abrir_submenu(menu, item);
            session.escolher(item);
            assert_eq!(session.active_text(), esperado, "{mode}: {menu} > {item}");
            session.key(CTRL, egui::Key::Z);
            assert_eq!(session.active_text(), NOTA, "{mode}: {menu} > {item}");
        }
    }
}

#[test]
fn botao_direito_transforma_em_titulo_4() {
    let mut session = Session::bar_note("Menu", NOTA, "Source editing");
    session.select_chars(2, 3, 5);
    session.botao_direito_na_selecao();
    session.abrir_submenu("Formatar", "Transformar em");
    session.abrir_submenu("Transformar em", "Título 4");
    session.escolher("Título 4");
    assert_eq!(session.active_text(), "# Menu\n\n#### um texto aqui\n");
}

#[test]
fn paleta_faz_as_mesmas_acoes() {
    for mode in MODES {
        let mut session = Session::bar_note("Menu", NOTA, mode);
        session.select_chars(2, 3, 5);
        session.command("Formatar: Sublinhado");
        assert_eq!(
            session.active_text(),
            "# Menu\n\num <u>texto</u> aqui\n",
            "{mode}"
        );
        session.command("Formatar: Sublinhado");
        assert_eq!(session.active_text(), NOTA, "{mode}: repetir desfaz");
        session.command("Formatar: Código");
        assert_eq!(
            session.active_text(),
            "# Menu\n\num `texto` aqui\n",
            "{mode}"
        );
        session.key(CTRL, egui::Key::Z);
        assert_eq!(session.active_text(), NOTA, "{mode}");
        session.command("Transformar em: Título 4");
        assert_eq!(
            session.active_text(),
            "# Menu\n\n#### um texto aqui\n",
            "{mode}"
        );
        session.key(CTRL, egui::Key::Z);
        assert_eq!(session.active_text(), NOTA, "{mode}");

        for (comando, esperado) in [
            ("Inserir: Diagrama Mermaid", format!("{BASE}{MERMAID}")),
            ("Inserir: Equação em bloco", format!("{BASE}$$\n\n$$")),
            ("Inserir: Nota incorporada", format!("{BASE}![[]]")),
            ("Inserir: Sumário", format!("{BASE}- [[#Menu]]")),
        ] {
            let mut session = Session::menu_note(BASE, mode);
            session.command(comando);
            assert_eq!(session.active_text(), esperado, "{mode}: {comando}");
            session.key(CTRL, egui::Key::Z);
            assert_eq!(session.active_text(), BASE, "{mode}: {comando}");
        }
    }
}

#[test]
fn paleta_nao_oferece_formatacao_num_arquivo_de_texto_puro() {
    let mut session = Session::open_with(&[("Puro.txt", b"abc")]);
    session.key(CTRL, egui::Key::O);
    session.type_text("Puro.txt");
    session.key(NONE, egui::Key::Enter);
    session.settle();
    let found = session.app().palette_commands("Formatar: Negrito");
    assert!(
        found
            .iter()
            .all(|command| rustidian::commands::edit_tool(command.name).is_none())
    );
}

#[test]
fn barra_sublinha_oferece_titulo_4_e_limpar_tira_o_sublinhado() {
    for mode in MODES {
        let mut session = Session::bar_note("Menu", NOTA, mode);
        session.select_chars(2, 3, 5);
        session.click_bar("underline");
        assert_eq!(
            session.active_text(),
            "# Menu\n\num <u>texto</u> aqui\n",
            "{mode}"
        );
        session.click_bar("underline");
        assert_eq!(session.active_text(), NOTA, "{mode}: repetir desfaz");
        session.click_bar("underline");
        session.click_bar("clear");
        assert_eq!(session.active_text(), NOTA, "{mode}: limpar tira o <u>");
        session.click_bar("turn-into");
        session.click_bar("turn-into:heading-4");
        assert_eq!(
            session.active_text(),
            "# Menu\n\n#### um texto aqui\n",
            "{mode}"
        );
    }
}

#[test]
fn sublinhado_com_crlf_acento_emoji_e_front_matter() {
    let nota = "---\r\ntítulo: x\r\n---\r\n\r\n- ação 🎉 já\r\n";
    let mut session = Session::bar_note("Menu", nota, "Source editing");
    session.key(CTRL, egui::Key::End);
    session.key(NONE, egui::Key::ArrowUp);
    session.key(NONE, egui::Key::End);
    session.key(SHIFT, egui::Key::Home);
    session.command("Formatar: Sublinhado");
    assert_eq!(
        session.active_text(),
        "---\r\ntítulo: x\r\n---\r\n\r\n- <u>ação 🎉 já</u>\r\n"
    );
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), nota);
}

// ------------------------------------------------------------------------------ capturas

/// Uma nota com o que os itens novos escrevem, montada pelas próprias funções de inserir.
fn nota_de_vitrine() -> String {
    let mut text = String::from(
        "# Plano de edição\n\n## Texto\n\nUm texto com <u>sublinhado</u>, **negrito** e \
         ==destaque==.\n\n#### Um título 4\n\n## Ver [a fonte](http://x.y)\n\n## Diagrama\n\n",
    );
    for item in [SlashItem::Mermaid, SlashItem::Equation] {
        let end = text.chars().count();
        insert_block(&mut text, end..end, item).expect("insere");
        text = text.replace("$$\n\n$$", "$$\ne = mc^2\n$$");
    }
    let intro = "# Plano de edição\n\n".chars().count();
    insert_block(&mut text, intro - 1..intro - 1, SlashItem::Contents).expect("sumário");
    text.push('\n');
    text
}

fn vitrine(escuro: bool, texto: &str) -> Session {
    let mut session = Session::open_with(&[("Plano.md", texto.as_bytes())]);
    let paleta = session.app().palette;
    vestir(&mut session, paleta, escuro);
    session.edit("Plano", "Live preview");
    session
}

#[test]
#[ignore = "grava PNGs: RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian prints_readme -- --ignored"]
fn prints_readme_edicao_completa() {
    for escuro in [false, true] {
        let tema = if escuro { "escuro" } else { "claro" };

        // Janela alta: a nota inteira numa imagem, com a equação e o diagrama desenhados.
        let mut session = vitrine(escuro, &nota_de_vitrine());
        session.harness.set_size(egui::vec2(1280.0, 1300.0));
        session.key(CTRL, egui::Key::Home);
        gravar(&mut session, &format!("edicao-blocos-{tema}.png"));
        session.command("Reading view");
        session.settle();
        gravar(&mut session, &format!("edicao-sumario-leitura-{tema}.png"));

        let mut session = vitrine(escuro, "# Plano\n\nDigite a barra.\n\n");
        session.type_chars("/");
        gravar(&mut session, &format!("edicao-menu-barra-{tema}.png"));
        for _ in 0..18 {
            session.key(NONE, egui::Key::ArrowDown);
        }
        gravar(&mut session, &format!("edicao-menu-barra-fim-{tema}.png"));
        session.harness.set_size(egui::vec2(860.0, 560.0));
        session.settle();
        // Uma seta traz o item escolhido de volta para a parte visível da lista.
        session.key(NONE, egui::Key::ArrowUp);
        gravar(
            &mut session,
            &format!("edicao-menu-barra-pequeno-{tema}.png"),
        );

        let mut session = vitrine(escuro, "# Plano\n\num texto aqui\n\noutra linha\n");
        session.select_chars(2, 3, 5);
        gravar(&mut session, &format!("edicao-barra-{tema}.png"));
        for (menu, item, nome) in [
            ("Formatar", "Sublinhado", "formatar"),
            ("Inserir", "Sumário", "inserir"),
        ] {
            session.select_chars(2, 3, 5);
            session.botao_direito_na_selecao();
            session.abrir_submenu(menu, item);
            let app = session.app();
            assert_eq!(
                app.editor
                    .selected_chars(&app.tabs[app.active])
                    .map(|range| range.len()),
                Some(5),
                "{nome}: a seleção sumiu com o menu aberto"
            );
            gravar(
                &mut session,
                &format!("edicao-botao-direito-{nome}-{tema}.png"),
            );
            session.key(NONE, egui::Key::Escape);
            session.key(NONE, egui::Key::Escape);
        }
        session.harness.set_size(egui::vec2(860.0, 560.0));
        session.select_chars(2, 3, 5);
        session.botao_direito_na_selecao();
        session.abrir_submenu("Inserir", "Sumário");
        gravar(
            &mut session,
            &format!("edicao-botao-direito-pequeno-{tema}.png"),
        );
    }
}

/// Títulos que o sumário escreve de um jeito e a Leitura mostra de outro.
const SECOES: [&str; 9] = [
    "# C",
    "# C#",
    "## Passo 1",
    "## Passo: 1",
    "## Ver [apelido](http://x.y)",
    // Cor por número: a Leitura não lê nome de cor e, com HTML que não lê, não salta.
    "## A <span style=\"color:#ff0000\">B</span>",
    "## Ver [[Alpha|outro]]",
    "## ==marca==",
    "## Último",
];

/// Uma seção por título, cada uma mais alta que a janela e com a sua marca `alvo N`.
fn nota_longa() -> String {
    use std::fmt::Write;
    let filler = "linha\n\n".repeat(40);
    let mut note = String::new();
    for (index, title) in SECOES.iter().enumerate() {
        write!(note, "{title}\n\nalvo {index}\n\n{filler}").unwrap();
    }
    note
}

impl Session {
    /// As marcas `alvo N` que estão dentro da janela.
    fn alvos_na_tela(&self) -> Vec<usize> {
        (0..SECOES.len())
            .filter(|index| {
                self.harness
                    .query_by_label(&format!("alvo {index}"))
                    .is_some_and(|node| (0.0..800.0).contains(&node.rect().top()))
            })
            .collect()
    }
}

#[test]
fn leitura_vai_ao_titulo_que_o_link_aponta() {
    let note = nota_longa();
    let headings = rustidian::structure::outline(&note);
    let list = rustidian::editor::table_of_contents(&note).expect("sumário");
    let mut links: Vec<String> = list
        .lines()
        .map(|line| {
            let start = line.find("[[").expect("link") + 2;
            line[start..line.len() - 2]
                .split('|')
                .next()
                .unwrap_or_default()
                .to_owned()
        })
        .collect();
    links.extend(["#C".to_owned(), "#Passo 1".to_owned(), "#Último".to_owned()]);
    let mut session = Session::open_with(&[("Longa.md", note.as_bytes())]);
    session.open_note("Longa");
    session.command("Reading view");
    session.settle();
    let mut wrong = Vec::new();
    // De trás para a frente e de novo: cada salto parte de outro lugar.
    for link in links.iter().rev().chain(&links) {
        let wanted = rustidian::structure::find_heading(&note, &headings, &link[1..])
            .unwrap_or_else(|| panic!("o modo ao vivo não acha {link}"));
        session.app_mut().jump_to_link_fragment(link);
        for _ in 0..3 {
            session.settle();
        }
        let shown = session.alvos_na_tela();
        if shown != [wanted] {
            wrong.push(format!("{link}: queria {wanted}, mostrou {shown:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn leitura_mostra_o_link_para_a_propria_nota_sem_o_jogo_da_velha() {
    let mut session = Session::open_with(&[("Menu.md", b"# Alvo\n\n- [[#Alvo]]\n")]);
    session.open_note("Menu");
    session.command("Reading view");
    session.settle();
    assert!(!session.has_label("#Alvo"));
}

#[test]
fn bloco_em_cerca_aberta_avisa_e_nao_escreve() {
    let note = "# Menu\n\n```\ncódigo";
    for comando in [
        "Inserir: Linha divisória",
        "Inserir: Imagem",
        "Inserir: Sumário",
    ] {
        let mut session = Session::menu_note(note, "Source editing");
        session.command(comando);
        assert_eq!(session.active_text(), note, "{comando}");
        assert!(session.app().image_request.is_none(), "{comando}");
        assert!(
            session.has_label("não foi fechado"),
            "{comando}: {:?}",
            session.app().error
        );
    }
}

#[test]
fn sublinhar_so_um_espaco_pela_paleta_nao_derruba_nem_avisa() {
    for mode in MODES {
        let mut session = Session::menu_note("um dois", mode);
        session.select_chars(0, 2, 1);
        session.command("Formatar: Sublinhado");
        assert_eq!(session.active_text(), "um dois", "{mode}");
        assert_eq!(session.app().error, None, "{mode}");
    }
}

#[test]
fn imagem_nao_entra_depois_de_trocar_ou_fechar_a_aba() {
    let fora = tempfile::tempdir().expect("pasta de fora do cofre");
    let foto = fora.path().join("foto.png");
    std::fs::write(&foto, PNG).expect("imagem");
    for fechar in [false, true] {
        let mut session = Session::menu_note(BASE, "Source editing");
        session.command("Inserir: Imagem");
        assert!(session.app().image_request.is_some(), "{fechar}");
        if fechar {
            let active = session.app().active;
            session.app_mut().close_tab(active);
        } else {
            session
                .app_mut()
                .open_note_at(std::path::Path::new("Home.md"), true);
        }
        session.settle();
        if !fechar {
            let app = session.app();
            assert!(app.tabs[app.active].document.path.ends_with("Home.md"));
        }
        session.app_mut().finish_image_pick(Ok(Some(foto.clone())));
        session.settle();
        assert!(
            session
                .app()
                .error
                .as_deref()
                .is_some_and(|error| error.contains("Nada foi inserido")),
            "{fechar}: {:?}",
            session.app().error
        );
        assert!(!session.path("foto.png").exists(), "{fechar}: nada copiado");
        assert!(
            session
                .app()
                .tabs
                .iter()
                .all(|tab| !tab.document.text.contains("![[")),
            "{fechar}"
        );
        assert_eq!(
            std::fs::read_to_string(session.path("Menu.md")).expect("nota"),
            BASE,
            "{fechar}"
        );
    }
}
