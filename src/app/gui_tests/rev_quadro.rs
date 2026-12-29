//! Revisão F3 (C1 a C6, C16): o texto digitado num quadro, num cartão ou num título não se
//! perde, e o diálogo aberto segura as abas.

use super::canvas::{click, double_click, move_to, rect_of, state};
use super::*;
use egui_kittest::kittest::NodeT;
use rustidian::tab::View;

const QUADRO: &str = r##"{
	"nodes":[
		{"id":"g1","type":"group","x":-40,"y":-60,"width":700,"height":340,"label":"Fase 1"},
		{"id":"n1","type":"text","x":0,"y":0,"width":260,"height":80,"text":"ideia"},
		{"id":"n2","type":"file","x":380,"y":0,"width":240,"height":160,"file":"Home.md"},
		{"id":"n3","type":"text","x":0,"y":400,"width":300,"height":120,"text":"outro"}
	],
	"edges":[
		{"id":"e1","fromNode":"n1","fromSide":"right","toNode":"n2","toSide":"left","label":"liga"}
	]
}"##;

/// Marcadores de conflito: não é JSON.
const ILEGIVEL: &str = "<<<<<<< este\n{}\n=======\n{\"nodes\":[]}\n>>>>>>> outro\n";

const NOTA_DO_CARTAO: &str = "corpo da nota do cartao\n";

const COM_NOTA: &str = r#"{"nodes":[
	{"id":"nota","type":"file","x":0,"y":0,"width":420,"height":320,"file":"Cartao.md"}
],"edges":[]}"#;

fn abrir(arquivos: &[(&str, &[u8])], quadro: &str) -> Session {
    let mut session = Session::open_with(arquivos);
    session.app_mut().open_note(Path::new(quadro));
    session.settle();
    session
}

fn quadro() -> Session {
    abrir(&[("Plano.canvas", QUADRO.as_bytes())], "Plano.canvas")
}

fn disco(session: &Session, nome: &str) -> String {
    std::fs::read_to_string(session.path(nome)).expect("arquivo no disco")
}

/// Duplo clique num lugar vazio e `abc` no cartão novo, ainda em edição.
fn cartao_novo_em_edicao(session: &mut Session) {
    let vazio = state(session).screen_of((600.0, 450.0));
    double_click(session, vazio);
    assert!(state(session).is_editing(), "o cartão novo está em edição");
    session.type_text("abc");
    assert!(!session.active_text().contains("abc"), "ainda só no campo");
}

fn rotulo_em_edicao(session: &mut Session) {
    let meio = {
        let canvas = state(session).canvas();
        let curva = canvas.curve(canvas.edge("e1").unwrap()).unwrap();
        state(session).screen_of(curva.at(0.5))
    };
    double_click(session, meio);
    assert!(state(session).is_editing(), "o rótulo está em edição");
    session.key(CTRL, egui::Key::A);
    session.type_text("rotulo novo");
}

#[test]
fn c1_ctrl_w_grava_o_cartao_que_estava_sendo_digitado() {
    let mut session = quadro();
    cartao_novo_em_edicao(&mut session);
    let abas = session.app().tabs.len();
    session.key(CTRL, egui::Key::W);
    session.settle();
    assert_eq!(session.app().tabs.len(), abas - 1, "a aba fechou");
    assert!(disco(&session, "Plano.canvas").contains("abc"));
}

#[test]
fn c1_ctrl_w_grava_o_rotulo_de_aresta_em_edicao() {
    let mut session = quadro();
    rotulo_em_edicao(&mut session);
    session.key(CTRL, egui::Key::W);
    session.settle();
    assert!(disco(&session, "Plano.canvas").contains("rotulo novo"));
}

#[test]
fn c1_fechar_a_janela_com_cartao_em_edicao_pergunta_e_guarda_o_texto() {
    let mut session = quadro();
    cartao_novo_em_edicao(&mut session);
    let ctx = session.app().ctx.clone();
    session.app_mut().on_close_request(&ctx);
    assert!(matches!(session.app().pending, Some(Pending::Quit)));
    assert!(session.active_text().contains("abc"));
}

#[test]
fn c1_edicao_aberta_conta_como_nao_salva() {
    let mut session = quadro();
    cartao_novo_em_edicao(&mut session);
    assert!(session.app_mut().dirty());
    session.app_mut().change_vault();
    assert!(matches!(session.app().pending, Some(Pending::ChangeVault)));
}

#[test]
fn c1_ctrl_s_grava_e_o_campo_continua_aberto() {
    let mut session = quadro();
    cartao_novo_em_edicao(&mut session);
    session.key(CTRL, egui::Key::S);
    assert!(disco(&session, "Plano.canvas").contains("abc"));
    assert!(state(&session).is_editing(), "Ctrl+S não tira do cartão");
    session.type_text("def");
    session.key(egui::Modifiers::NONE, egui::Key::Escape);
    session.key(CTRL, egui::Key::S);
    assert!(disco(&session, "Plano.canvas").contains("abcdef"));
}

#[test]
fn c1_mudanca_por_fora_nao_derruba_o_que_esta_sendo_digitado() {
    let mut session = quadro();
    cartao_novo_em_edicao(&mut session);
    let ativa = session.app().active;
    let novo = session.app().tabs[ativa]
        .document
        .text
        .replace("\"outro\"", "\"veio de fora\"");
    assert!(novo.contains("veio de fora"));
    session.app_mut().tabs[ativa].document.text = novo;
    session.app_mut().tabs[ativa].edited();
    session.settle();
    assert!(state(&session).is_editing(), "o campo continua aberto");
    session.key(egui::Modifiers::NONE, egui::Key::Escape);
    let texto = session.active_text();
    assert!(texto.contains("abc"), "{texto}");
    assert!(texto.contains("veio de fora"), "{texto}");
}

#[test]
fn c1_abrir_outra_nota_na_mesma_aba_grava_o_cartao() {
    let mut session = quadro();
    cartao_novo_em_edicao(&mut session);
    session.app_mut().open_note(Path::new("Second.md"));
    session.settle();
    assert!(disco(&session, "Plano.canvas").contains("abc"));
    assert_eq!(disco(&session, "Second.md"), SECOND);
}

/// Um conflito de sincronização deixou o quadro ilegível no disco, com um cartão em edição.
fn quadro_ilegivel_com_cartao_em_edicao() -> Session {
    let mut session = quadro();
    cartao_novo_em_edicao(&mut session);
    std::fs::write(session.path("Plano.canvas"), ILEGIVEL).unwrap();
    let documento = session
        .app()
        .vault
        .as_ref()
        .unwrap()
        .open_document(Path::new("Plano.canvas"))
        .unwrap();
    let ativa = session.app().active;
    session.app_mut().tabs[ativa].replace(documento);
    session.settle();
    assert_eq!(session.active_text(), ILEGIVEL);
    session
}

fn avisou_com_o_texto(session: &Session) {
    assert_eq!(disco(session, "Plano.canvas"), ILEGIVEL, "nada por cima");
    let aviso = session.app().error.clone().unwrap_or_default();
    assert!(aviso.contains("abc"), "{aviso:?}");
}

#[test]
fn c1_quadro_ilegivel_no_disco_nao_e_sobrescrito_ao_fechar_a_aba() {
    let mut session = quadro_ilegivel_com_cartao_em_edicao();
    let abas = session.app().tabs.len();
    session.key(CTRL, egui::Key::W);
    session.settle();
    assert_eq!(session.app().tabs.len(), abas - 1, "a aba fechou");
    avisou_com_o_texto(&session);
}

#[test]
fn c1_quadro_ilegivel_no_disco_nao_e_sobrescrito_ao_abrir_outra_nota() {
    let mut session = quadro_ilegivel_com_cartao_em_edicao();
    session.app_mut().open_note(Path::new("Second.md"));
    session.settle();
    avisou_com_o_texto(&session);
}

#[test]
fn c1_salvar_e_continuar_com_quadro_ilegivel_para_e_mostra_o_texto() {
    let mut session = quadro_ilegivel_com_cartao_em_edicao();
    session.app_mut().change_vault();
    session.settle();
    session.harness.get_by_label("Salvar e continuar").click();
    session.settle();
    assert!(session.app().pending.is_none());
    assert!(session.app().dialog.is_none(), "não seguiu para a troca");
    avisou_com_o_texto(&session);
}

#[test]
fn c1_ir_para_o_codigo_fonte_leva_o_texto_digitado() {
    let mut session = quadro();
    cartao_novo_em_edicao(&mut session);
    let ativa = session.app().active;
    session.app_mut().tabs[ativa].set_view(View::Source);
    session.settle();
    assert!(session.active_text().contains("abc"));
    assert!(!state(&session).is_editing());
}

fn cartao_de_nota_em_edicao() -> Session {
    let mut session = abrir(
        &[
            ("Cartao.md", NOTA_DO_CARTAO.as_bytes()),
            ("Notas.canvas", COM_NOTA.as_bytes()),
        ],
        "Notas.canvas",
    );
    let corpo = rect_of(&session, "nota").center();
    double_click(&mut session, corpo);
    assert!(
        state(&session).is_editing(),
        "o cartão de nota está em edição"
    );
    session.type_text("XYZ");
    assert!(
        session
            .app()
            .card_tabs
            .iter()
            .any(|tab| tab.document.dirty())
    );
    assert_eq!(disco(&session, "Cartao.md"), NOTA_DO_CARTAO);
    session
}

#[test]
fn c2_salvar_e_continuar_grava_a_nota_editada_no_cartao() {
    let mut session = cartao_de_nota_em_edicao();
    session.app_mut().change_vault();
    session.settle();
    session.harness.get_by_label("Salvar e continuar").click();
    session.settle();
    assert!(session.app().pending.is_none());
    assert!(disco(&session, "Cartao.md").contains("XYZ"));
}

#[test]
fn c4_descartar_ao_carregar_espaco_tambem_descarta_o_cartao() {
    let mut session = cartao_de_nota_em_edicao();
    let layout = session.app().workspace_layout();
    let root = session.app().vault.as_ref().unwrap().root.clone();
    rustidian::workspaces::Workspaces::open(&root)
        .unwrap()
        .save("A", layout, 0)
        .unwrap();
    session.app_mut().request_workspace("A".to_owned());
    session.settle();
    session.harness.get_by_label("Descartar").click();
    session.settle();
    assert!(session.app().pending.is_none());
    assert!(
        !session
            .app()
            .card_tabs
            .iter()
            .any(|tab| tab.document.dirty())
    );
    // Passa do prazo do salvamento automático.
    for _ in 0..150 {
        session.harness.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(disco(&session, "Cartao.md"), NOTA_DO_CARTAO);
}

#[test]
fn c3_desfazer_nao_passa_de_um_quadro_para_outro_na_mesma_aba() {
    let mut session = abrir(
        &[
            ("A.canvas", QUADRO.as_bytes()),
            ("B.canvas", b"{}" as &[u8]),
        ],
        "A.canvas",
    );
    let alvo = rect_of(&session, "n3").center();
    click(&mut session, alvo);
    session.key(egui::Modifiers::NONE, egui::Key::Delete);
    let sem_n3 = session.active_text();
    assert!(!sem_n3.contains("\"outro\""));
    std::fs::write(session.path("B.canvas"), &sem_n3).unwrap();
    let aba = session.app().tabs[session.app().active].id();
    session.app_mut().open_note(Path::new("B.canvas"));
    session.settle();
    assert_eq!(
        session.app().tabs[session.app().active].id(),
        aba,
        "a mesma aba"
    );
    let meio = state(&session).screen_of((600.0, 450.0));
    move_to(&mut session, meio);
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), sem_n3);
}

#[test]
fn c5_dialogo_aberto_segura_abrir_fechar_e_reabrir_abas() {
    let mut session = Session::open();
    session.open_note("Second");
    session.app_mut().open_note_at(Path::new("Alpha.md"), true);
    session.settle();
    session.key(CTRL, egui::Key::W);
    session.command("Add property");
    assert!(session.app().dialog == Some(Dialog::AddProperty));
    let abas: Vec<u64> = session.app().tabs.iter().map(Tab::id).collect();
    let visao = session.app().view();
    for (mods, tecla) in [
        (CTRL, egui::Key::W),
        (CTRL, egui::Key::T),
        (CTRL | egui::Modifiers::SHIFT, egui::Key::T),
        (CTRL, egui::Key::E),
    ] {
        session.key(mods, tecla);
        assert_eq!(
            session.app().tabs.iter().map(Tab::id).collect::<Vec<_>>(),
            abas,
            "{tecla:?}"
        );
        assert_eq!(session.app().view(), visao, "{tecla:?}");
    }
    assert!(session.app().dialog == Some(Dialog::AddProperty));
}

fn dois_paineis() -> Session {
    let mut session = Session::open_with(&[
        ("Um.md", b"corpo um\n" as &[u8]),
        ("Dois.md", b"corpo dois\n" as &[u8]),
    ]);
    session.app_mut().show_left = false;
    session.app_mut().show_right = false;
    session.open_note("Um");
    session
        .app_mut()
        .open_note_in_other_pane(Path::new("Dois.md"), rustidian::panes::Orientation::Side);
    session.settle();
    assert!(session.app().panes.is_split());
    session
}

/// Clica no título da nota `nome` no painel da esquerda (um rótulo, não o botão da aba).
fn clicar_no_titulo(session: &mut Session, nome: &str) {
    let limite = session.app().pane_rects[0].right();
    session
        .harness
        .query_all_by_label(nome)
        .find(|node| {
            node.accesskit_node().role() == egui::Role::Label && node.rect().center().x < limite
        })
        .unwrap_or_else(|| panic!("sem o título de {nome}"))
        .click();
    session.settle();
}

#[test]
fn c6_renomear_pelo_titulo_vale_na_tela_dividida() {
    let mut session = dois_paineis();
    clicar_no_titulo(&mut session, "Um");
    session.type_text("Novo");
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.wait_for(|app| !app.renaming() && app.error.is_none());
    session.settle();
    assert!(
        session.path("Novo.md").exists(),
        "{:?} {:?}",
        session
            .app()
            .tabs
            .iter()
            .map(Tab::title)
            .collect::<Vec<_>>(),
        session.app().panes.focus()
    );
    assert!(!session.path("Um.md").exists());
}

#[test]
fn c6_o_nome_digitado_vale_quando_o_foco_passa_ao_outro_painel() {
    let mut session = dois_paineis();
    clicar_no_titulo(&mut session, "Um");
    session.type_text("Outro");
    let direita = session.app().pane_rects[1];
    let pos = egui::pos2(direita.center().x, direita.bottom() - 60.0);
    click(&mut session, pos);
    assert_eq!(session.app().panes.focus(), 1);
    session.settle();
    session.wait_for(|app| !app.renaming());
    assert!(
        session.path("Outro.md").exists(),
        "{:?}",
        session.app().error
    );
    assert!(!session.path("Um.md").exists());
}

#[test]
fn c6_fechar_o_painel_nao_passa_o_titulo_dele_ao_que_sobra() {
    let mut session = Session::open_with(&[("Um.md", b"corpo um\n" as &[u8])]);
    session.app_mut().show_left = false;
    session.app_mut().show_right = false;
    session.open_note("Um");
    session.command("Dividir à direita");
    session.settle();
    session.command("Ir para o outro painel");
    session.settle();
    assert_eq!(session.app().panes.focus(), 0);
    clicar_no_titulo(&mut session, "Um");
    session.type_text("Rascunho");
    assert!(session.app().title.editing_for(Path::new("Um.md")));
    session.app_mut().close_pane(0);
    session.settle();
    assert!(!session.app().panes.is_split());
    assert!(!session.app().title.editing_for(Path::new("Um.md")));
    assert!(session.path("Um.md").exists());
}

#[test]
fn c16_mover_interrompido_leva_a_aba_ao_caminho_novo() {
    let mut session = Session::open();
    session.open_note("Alpha");
    std::fs::create_dir(session.path("d")).unwrap();
    std::fs::rename(session.path("Alpha.md"), session.path("d/Alpha.md")).unwrap();
    session
        .app_mut()
        .move_interrupted(rustidian::operations::MoveFailure {
            message: "interrompido".to_owned(),
            moved: vec![(PathBuf::from("Alpha.md"), PathBuf::from("d/Alpha.md"))],
        });
    let ativa = session.app().active;
    assert_eq!(
        session.app().tabs[ativa].document.path,
        PathBuf::from("d/Alpha.md")
    );
}
