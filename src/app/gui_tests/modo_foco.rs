//! Item 13: modo foco (escrever sem distração). O app inteiro roda no harness do `egui_kittest`;
//! o comando vem da paleta, como o usuário faria, e a posição do cursor na tela sai do layout
//! do último quadro do editor (a mesma sonda dos testes de vários cursores).
//!
//! As capturas (`#[ignore]`) rodam com
//! `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian modo_foco_telas -- --ignored`.

use super::edicao::NONE;
use super::*;
use std::sync::Arc;

const COMANDO: &str = "Alternar modo foco";
const MODES: [&str; 2] = ["Source editing", "Live preview"];
const AVISO: &str = "Modo foco · Esc para sair";
const ESC: egui::Key = egui::Key::Escape;

/// O que o modo foco esconde, pelo nome acessível: o botão do painel esquerdo e o da faixa de
/// ícones, o painel do explorador, a barra de abas e as abas do painel direito.
const CONTROLES: [&str; 7] = [
    "Alternar painel lateral esquerdo",
    "Nova nota",
    "Nova aba",
    "Explorador de arquivos",
    "Sumário",
    "Entrada",
    "Saída",
];

/// Uma nota longa de linhas curtas e do mesmo tamanho (10 caracteres com a quebra), para o
/// caractere do começo de cada linha ser `10 * linha`.
fn texto_longo() -> String {
    (0..400).map(|n| format!("linha {n:03}\n")).collect()
}

/// A altura do meio da área do editor, na janela de 1280x800 do harness: entre a barra de título
/// e a barra de status.
const MEIO: f32 = 405.0;
/// Quanto o cursor pode estar longe do meio e ainda contar como "perto do meio" (cerca de três
/// linhas); sem a máquina de escrever, ele fica rente à borda de baixo, a uns 350 pontos daqui.
const TOLERANCIA: f32 = 70.0;

impl Session {
    /// Em que altura da tela está o caractere `index`, pelo layout do último quadro do editor.
    fn y_do_caractere(&self, index: usize) -> f32 {
        let (galley, origin): (Arc<egui::Galley>, egui::Pos2) = self
            .harness
            .ctx
            .data(|data| data.get_temp(egui::Id::unique("multicursor-probe")))
            .expect("o editor ainda não desenhou um quadro");
        let caret = galley.pos_from_cursor(egui::text::CCursor::new(index));
        origin.y + caret.center().y
    }

    fn controles_na_tela(&self) -> Vec<&'static str> {
        CONTROLES
            .into_iter()
            .filter(|rotulo| self.has_label(rotulo))
            .collect()
    }

    /// Abre a nota longa com o cursor no começo, o painel direito aberto e o modo pedido.
    fn nota_longa(mode: &str) -> Session {
        let texto = texto_longo();
        let mut session = Session::open_with(&[("Longa.md", texto.as_bytes())]);
        session.edit("Longa", mode);
        session.key(CTRL, egui::Key::Home);
        session
    }

    fn foco(&self) -> bool {
        self.app().focus_mode
    }

    /// Desce `linhas` linhas com a seta, uma por vez, como quem digita.
    fn descer(&mut self, linhas: usize) {
        for _ in 0..linhas {
            self.key(NONE, egui::Key::ArrowDown);
        }
    }
}

#[test]
fn o_comando_esconde_paineis_abas_e_faixa_de_icones() {
    let mut session = Session::open();
    session.open_note("Home");
    session.app_mut().show_right = true;
    session.settle();
    assert_eq!(
        session.controles_na_tela(),
        CONTROLES,
        "antes do foco, tudo aparece"
    );
    assert!(!session.has_label(AVISO), "o aviso só vem com o foco");
    session.command(COMANDO);
    session.settle();
    assert!(session.foco(), "o comando liga o modo foco");
    assert_eq!(
        session.controles_na_tela(),
        Vec::<&str>::new(),
        "no foco, sem painéis, abas nem faixa de ícones"
    );
    assert!(session.has_label(AVISO), "o leitor vê que está no foco");
}

#[test]
fn esc_sai_do_foco_e_devolve_os_paineis_como_estavam() {
    let mut session = Session::open();
    session.open_note("Home");
    // Esquerdo fechado e direito aberto: o inverso do que o app abre por padrão.
    session.app_mut().show_left = false;
    session.app_mut().show_right = true;
    session.settle();
    let antes = session.controles_na_tela();
    assert!(antes.contains(&"Sumário") && !antes.contains(&"Explorador de arquivos"));
    session.command(COMANDO);
    session.settle();
    assert!(session.foco());
    session.key(NONE, ESC);
    assert!(!session.foco(), "Esc sai do modo foco");
    assert!(!session.app().show_left && session.app().show_right);
    assert_eq!(session.controles_na_tela(), antes, "tudo como estava");
    assert!(!session.has_label(AVISO));
}

#[test]
fn o_mesmo_comando_tambem_sai_e_os_dois_paineis_abertos_voltam() {
    let mut session = Session::open();
    session.open_note("Home");
    session.app_mut().show_right = true;
    session.settle();
    let antes = session.controles_na_tela();
    session.command(COMANDO);
    session.settle();
    assert!(session.foco());
    session.command(COMANDO);
    session.settle();
    assert!(!session.foco(), "o comando de novo desliga");
    assert_eq!(session.controles_na_tela(), antes);
}

#[test]
fn o_foco_nao_vai_para_o_espaco_de_trabalho_nem_muda_os_paineis_guardados() {
    let mut session = Session::open();
    session.open_note("Home");
    session.app_mut().show_right = true;
    session.command(COMANDO);
    session.settle();
    assert!(session.foco());
    let layout = session.app().workspace_layout();
    assert!(
        layout.left && layout.right,
        "o que se guarda são os painéis de antes do foco"
    );
}

#[test]
fn esc_com_varios_cursores_desfaz_so_os_cursores() {
    let mut session = Session::open_with(&[("Multi.md", "foo bar foo baz foo".as_bytes())]);
    session.edit("Multi", "Source editing");
    session.command(COMANDO);
    session.settle();
    assert!(session.foco());
    session.key(CTRL, egui::Key::Home);
    session.key(NONE, egui::Key::ArrowRight);
    session.key(CTRL, egui::Key::D);
    session.key(CTRL, egui::Key::D);
    assert_eq!(session.app().editor.multi_cursor_count(), 2);
    session.key(NONE, ESC);
    assert_eq!(
        session.app().editor.multi_cursor_count(),
        1,
        "o Esc desfez os cursores extras"
    );
    assert!(session.foco(), "e não saiu do modo foco");
    session.key(NONE, ESC);
    assert!(!session.foco(), "o Esc seguinte sai");
}

#[test]
fn esc_com_a_paleta_ou_a_busca_aberta_fecha_so_elas() {
    let mut session = Session::open();
    session.open_note("Home");
    session.command(COMANDO);
    session.settle();
    assert!(session.foco());
    // A paleta de comandos.
    session.key(CTRL, egui::Key::P);
    assert!(session.app().dialog.is_some());
    session.key(NONE, ESC);
    assert!(session.app().dialog.is_none(), "o Esc fechou a paleta");
    assert!(session.foco(), "e o foco ficou");
    // A busca na nota.
    session.key(CTRL, egui::Key::F);
    assert!(session.app().find.open);
    session.key(NONE, ESC);
    assert!(!session.app().find.open, "o Esc fechou a busca");
    assert!(session.foco(), "e o foco ficou");
    session.key(NONE, ESC);
    assert!(!session.foco(), "sem mais nada aberto, o Esc sai");
}

#[test]
fn no_foco_a_linha_do_cursor_fica_perto_do_meio() {
    for mode in MODES {
        let mut session = Session::nota_longa(mode);
        session.command(COMANDO);
        session.settle();
        assert!(session.foco(), "{mode}");
        session.descer(80);
        let y = session.y_do_caractere(80 * 10);
        assert!(
            (y - MEIO).abs() < TOLERANCIA,
            "{mode}: o cursor deveria estar perto do meio ({MEIO}), mas está em {y}"
        );
        // E segue o cursor, linha após linha, sem se afastar.
        session.descer(30);
        let y = session.y_do_caractere(110 * 10);
        assert!(
            (y - MEIO).abs() < TOLERANCIA,
            "{mode}: depois de mais 30 linhas, em {y}"
        );
        session.key(NONE, egui::Key::ArrowUp);
        let y = session.y_do_caractere(109 * 10);
        assert!((y - MEIO).abs() < TOLERANCIA, "{mode}: subindo, em {y}");
    }
}

#[test]
fn digitar_no_foco_tambem_leva_a_linha_ao_meio() {
    let mut session = Session::nota_longa("Source editing");
    session.command(COMANDO);
    session.settle();
    session.descer(60);
    session.type_text("x");
    let y = session.y_do_caractere(60 * 10 + 1);
    assert!((y - MEIO).abs() < TOLERANCIA, "digitando, em {y}");
}

#[test]
fn fora_do_foco_o_editor_nao_centraliza() {
    let mut session = Session::nota_longa("Source editing");
    session.descer(80);
    let y = session.y_do_caractere(80 * 10);
    assert!(
        (y - MEIO).abs() > 2.0 * TOLERANCIA,
        "sem o foco o cursor fica rente à borda, em {y}"
    );
}

#[test]
fn rolar_com_a_roda_solta_a_linha_ate_a_proxima_digitacao() {
    let mut session = Session::nota_longa("Source editing");
    session.command(COMANDO);
    session.settle();
    session.descer(80);
    let meio = session.y_do_caractere(80 * 10);
    assert!((meio - MEIO).abs() < TOLERANCIA);
    session
        .harness
        .event(egui::Event::PointerMoved(egui::pos2(640.0, 400.0)));
    session.settle();
    session.harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 300.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: NONE,
    });
    for _ in 0..30 {
        session.settle();
    }
    let rolado = session.y_do_caractere(80 * 10);
    assert!(
        rolado > meio + 150.0,
        "a roda moveu o texto para baixo (de {meio} para {rolado})"
    );
    for _ in 0..30 {
        session.settle();
    }
    assert!(
        (session.y_do_caractere(80 * 10) - rolado).abs() < 1.0,
        "a máquina de escrever não puxa a linha de volta enquanto não há digitação"
    );
    session.type_text("x");
    let depois = session.y_do_caractere(80 * 10 + 1);
    assert!(
        (depois - MEIO).abs() < TOLERANCIA,
        "a digitação traz a linha de volta ao meio ({depois})"
    );
}

#[test]
fn a_coluna_do_texto_fica_centralizada_com_a_largura_de_leitura() {
    for leitura in [true, false] {
        let mut session = Session::nota_longa("Source editing");
        session.app_mut().editor_preferences.readable_line_length = leitura;
        session.command(COMANDO);
        session.settle();
        let (_, origin): (Arc<egui::Galley>, egui::Pos2) = session
            .harness
            .ctx
            .data(|data| data.get_temp(egui::Id::unique("multicursor-probe")))
            .expect("quadro do editor");
        // 1280 de janela e 920 de coluna: pouco mais de 170 de cada lado (a barra de rolagem
        // toma uns pontos da direita).
        assert!(
            (140.0..210.0).contains(&origin.x),
            "largura de leitura {leitura}: o texto começa em {}",
            origin.x
        );
    }
}

#[test]
fn o_comando_aparece_na_paleta_em_portugues() {
    assert_eq!(
        rustidian::commands::label(rustidian::commands::TOGGLE_FOCUS_MODE),
        COMANDO
    );
    assert_eq!(
        rustidian::commands::ranked("modo foco", rustidian::commands::Scope::Global)[0].name,
        rustidian::commands::TOGGLE_FOCUS_MODE
    );
}

// ------------------------------------------------------------------ capturas

/// Grava `modo-foco-<claro|escuro>.png` em `RUSTIDIAN_PRINTS_DIR`: uma nota de verdade, o painel
/// direito aberto antes do foco, o cursor no meio do texto.
#[test]
#[ignore = "UX: gera as capturas do modo foco; precisa de RUSTIDIAN_PRINTS_DIR"]
fn modo_foco_telas() {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    );
    std::fs::create_dir_all(&dir).expect("pasta dos prints");
    for dark in [false, true] {
        let folder = tempfile::tempdir().expect("cofre temporário");
        std::fs::write(
            folder.path().join("Plano da vitrine.md"),
            super::ux::PLANO.as_bytes(),
        )
        .expect("nota");
        isolate_user_state();
        let root = folder.path().to_path_buf();
        let harness = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .allow_missing_glyphs()
            .with_accessibility_check(false)
            .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
        let mut session = Session { folder, harness };
        session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
        let ctx = session.app().ctx.clone();
        let appearance = crate::theme::Appearance::from_dark(dark);
        session.app_mut().appearance = appearance;
        crate::theme::apply_appearance(&ctx, appearance);
        session.app_mut().dark = dark;
        session.edit("Plano da vitrine", "Live preview");
        session.key(CTRL, egui::Key::Home);
        session.descer(14);
        session.app_mut().show_right = true;
        session.command(COMANDO);
        session.settle();
        assert!(session.foco());
        let arquivo = dir.join(format!(
            "modo-foco-{}.png",
            if dark { "escuro" } else { "claro" }
        ));
        // Duas renderizações: a primeira põe no atlas as letras que acabaram de aparecer.
        let _ = session.harness.render();
        session.settle();
        let image = session.harness.render().expect("renderização com wgpu");
        image.save(&arquivo).expect("gravar o PNG");
        eprintln!("gravado: {}", arquivo.display());
    }
}
