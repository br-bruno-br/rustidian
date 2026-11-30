//! Item 18: substituir no cofre inteiro, com prévia e desfazer. O fluxo é o do usuário: Ctrl+Shift+F,
//! o termo, "Substituir", o texto novo, "Substituir tudo", a prévia, as caixas e o botão de
//! confirmar. Os bytes conferidos são os do disco.
//!
//! As capturas da prévia (`#[ignore]`): `cargo test --bin rustidian substituir_capturas --
//! --ignored` grava em `RUSTIDIAN_PRINTS_DIR` (padrão `C:/dev/_wt/prints-ux/conceitos`).

use super::*;

const NOTA_A: &str = "# A\n\nO cliente pediu um desconto.\nO cliente voltou, e o Cliente também.\n";
const NOTA_B: &str = "# B\n\nFalar com o cliente na sexta.\n";
// Esta nota usa CRLF: o fim de linha dela tem de continuar CRLF depois da troca.
const NOTA_C: &str = "# C\r\n\r\nO cliente novo chegou.\r\n";
const PARTE: &str = "# À parte\n\nNada a trocar aqui.\n";

const A_DEPOIS: &str =
    "# A\n\nO freguês pediu um desconto.\nO freguês voltou, e o freguês também.\n";
const B_DEPOIS: &str = "# B\n\nFalar com o freguês na sexta.\n";
const C_DEPOIS: &str = "# C\r\n\r\nO freguês novo chegou.\r\n";

fn cofre_de_clientes(size: egui::Vec2) -> Session {
    isolate_user_state();
    let folder = tempfile::tempdir().expect("cofre temporário");
    for (name, text) in [
        ("Nota A.md", NOTA_A),
        ("Nota B.md", NOTA_B),
        ("Nota C.md", NOTA_C),
        // Só o nome tem "cliente": a busca a lista, a troca não mexe nela.
        ("Cliente à parte.md", PARTE),
    ] {
        std::fs::write(folder.path().join(name), text).expect("nota do cofre");
    }
    let root = folder.path().to_path_buf();
    let harness = Harness::builder()
        .with_size(size)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
    let mut session = Session { folder, harness };
    session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
    session
}

fn ler(session: &Session, name: &str) -> String {
    std::fs::read_to_string(session.path(name)).expect("nota no disco")
}

fn clicar(session: &mut Session, label: &str) {
    session.harness.get_by_label(label).click();
    session.settle();
}

/// Busca o termo no painel e deixa a linha "Substituir por" pronta, sem confirmar.
fn preparar(session: &mut Session, busca: &str, por: &str) {
    session.key(CTRL | egui::Modifiers::SHIFT, egui::Key::F);
    session.type_text(busca);
    clicar(session, "Substituir");
    session.type_text(por);
}

/// Até a prévia aberta.
fn abrir_a_previa(session: &mut Session, busca: &str, por: &str) {
    preparar(session, busca, por);
    clicar(session, "Substituir tudo");
}

fn confirmar(session: &mut Session, notas: usize) {
    clicar(session, &format!("Substituir em {notas} notas"));
    session.settle();
}

#[test]
fn a_busca_ganha_o_campo_substituir_por_e_a_previa_lista_as_tres_notas() {
    let mut session = cofre_de_clientes(egui::vec2(1280.0, 800.0));
    abrir_a_previa(&mut session, "cliente", "freguês");
    // A prévia: quantas ocorrências em quantas notas, uma caixa por nota e os dois botões.
    assert!(session.has_label("5 ocorrências em 3 notas"));
    for nota in ["Nota A.md", "Nota B.md", "Nota C.md"] {
        assert!(session.has_label(nota), "a prévia não lista {nota}");
    }
    assert!(
        !session.has_label("Cliente à parte.md"),
        "nota sem ocorrência no texto fica fora da prévia"
    );
    assert!(session.has_label("Substituir em 3 notas"));
    assert!(session.has_label("Cancelar"));
    // A prévia não grava nada.
    assert_eq!(ler(&session, "Nota A.md"), NOTA_A);
    assert_eq!(ler(&session, "Nota B.md"), NOTA_B);
    assert_eq!(ler(&session, "Nota C.md"), NOTA_C);
    // Cancelar fecha sem gravar.
    clicar(&mut session, "Cancelar");
    assert!(!session.has_label("Substituir em 3 notas"));
    assert_eq!(ler(&session, "Nota A.md"), NOTA_A);
}

#[test]
fn desmarcar_uma_nota_grava_so_as_outras_duas_e_desfazer_devolve_as_duas() {
    let mut session = cofre_de_clientes(egui::vec2(1280.0, 800.0));
    abrir_a_previa(&mut session, "cliente", "freguês");
    clicar(&mut session, "Nota B.md");
    assert!(session.has_label("Substituir em 2 notas"));
    confirmar(&mut session, 2);
    // Os bytes do disco: só A e C, e a C continua com CRLF.
    assert_eq!(ler(&session, "Nota A.md"), A_DEPOIS);
    assert_eq!(ler(&session, "Nota B.md"), NOTA_B, "a desmarcada não muda");
    assert_eq!(ler(&session, "Nota C.md"), C_DEPOIS);
    assert_eq!(ler(&session, "Cliente à parte.md"), PARTE);
    assert!(session.has_label("Substituído em 2 notas"));
    // O índice do cofre acompanha: a busca de "cliente" não acha mais A nem C no texto.
    // Desfazer.
    clicar(&mut session, "Desfazer");
    assert_eq!(ler(&session, "Nota A.md"), NOTA_A);
    assert_eq!(ler(&session, "Nota B.md"), NOTA_B);
    assert_eq!(ler(&session, "Nota C.md"), NOTA_C);
    assert!(!session.has_label("Substituído em 2 notas"), "o aviso sai");
    assert!(session.app().error.is_none(), "{:?}", session.app().error);
}

#[test]
fn nota_aberta_e_suja_recebe_a_troca_pela_aba_e_ctrl_z_desfaz() {
    let mut session = cofre_de_clientes(egui::vec2(1280.0, 800.0));
    session.open_note("Nota A");
    session.key(CTRL, egui::Key::End);
    session.type_text("Mais um cliente sem salvar.");
    let suja = session.active_text();
    assert!(suja.ends_with("Mais um cliente sem salvar."), "{suja:?}");
    assert!(session.app().tabs[session.app().active].document.dirty());
    abrir_a_previa(&mut session, "cliente", "freguês");
    // A prévia usa o texto da aba (com o que ainda não foi salvo): 3 + 1 ocorrências em A.
    assert!(session.has_label("6 ocorrências em 3 notas"));
    confirmar(&mut session, 3);
    let trocada = session.active_text();
    assert_eq!(
        trocada,
        suja.replace("cliente", "freguês")
            .replace("Cliente", "freguês")
    );
    assert!(trocada.ends_with("Mais um freguês sem salvar."));
    assert_eq!(ler(&session, "Nota B.md"), B_DEPOIS);
    assert_eq!(ler(&session, "Nota C.md"), C_DEPOIS);
    // Ctrl+Z na aba desfaz a troca, no desfazer da própria nota.
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), suja);
}

#[test]
fn nota_aberta_e_limpa_e_gravada_pela_aba() {
    let mut session = cofre_de_clientes(egui::vec2(1280.0, 800.0));
    session.open_note("Nota B");
    abrir_a_previa(&mut session, "cliente", "freguês");
    confirmar(&mut session, 3);
    assert_eq!(session.active_text(), B_DEPOIS);
    assert_eq!(
        ler(&session, "Nota B.md"),
        B_DEPOIS,
        "a aba limpa grava na hora"
    );
    assert!(!session.app().tabs[session.app().active].document.dirty());
    // Desfazer pelo aviso devolve o texto na aba e no disco.
    clicar(&mut session, "Desfazer");
    assert_eq!(session.active_text(), NOTA_B);
    assert_eq!(ler(&session, "Nota B.md"), NOTA_B);
    assert!(!session.app().tabs[session.app().active].document.dirty());
}

#[test]
fn nota_que_mudou_fora_depois_da_previa_nao_e_sobrescrita_e_aparece_como_pulada() {
    let mut session = cofre_de_clientes(egui::vec2(1280.0, 800.0));
    abrir_a_previa(&mut session, "cliente", "freguês");
    let de_fora = "Mudou fora do app, com cliente e tudo.\n";
    std::fs::write(session.path("Nota C.md"), de_fora).unwrap();
    confirmar(&mut session, 3);
    assert_eq!(ler(&session, "Nota A.md"), A_DEPOIS);
    assert_eq!(ler(&session, "Nota B.md"), B_DEPOIS);
    assert_eq!(
        ler(&session, "Nota C.md"),
        de_fora,
        "a nota de fora fica como está"
    );
    assert!(session.has_label("Substituído em 2 notas"));
    let erro = session
        .app()
        .error
        .clone()
        .expect("a nota pulada é avisada");
    assert!(erro.contains("Nota C.md"), "{erro}");
    assert!(erro.contains("mudou"), "{erro}");
}

#[test]
fn desfazer_nao_sobrescreve_a_nota_que_mudou_depois_e_diz_qual() {
    let mut session = cofre_de_clientes(egui::vec2(1280.0, 800.0));
    abrir_a_previa(&mut session, "cliente", "freguês");
    confirmar(&mut session, 3);
    let depois = format!("{B_DEPOIS}Escrito depois da troca.\n");
    std::fs::write(session.path("Nota B.md"), &depois).unwrap();
    clicar(&mut session, "Desfazer");
    assert_eq!(ler(&session, "Nota A.md"), NOTA_A);
    assert_eq!(ler(&session, "Nota C.md"), NOTA_C);
    assert_eq!(
        ler(&session, "Nota B.md"),
        depois,
        "a que mudou depois fica"
    );
    let erro = session
        .app()
        .error
        .clone()
        .expect("a nota de fora do desfazer é avisada");
    assert!(erro.contains("Nota B.md"), "{erro}");
}

#[test]
fn expressao_invalida_nao_abre_a_previa_nem_grava() {
    let mut session = cofre_de_clientes(egui::vec2(1280.0, 800.0));
    abrir_a_previa(&mut session, "/(cliente/", "freguês");
    assert!(
        session.has_label("Expressão regular inválida"),
        "o painel avisa"
    );
    assert!(!session.has_label("Substituir em 3 notas"));
    assert_eq!(ler(&session, "Nota A.md"), NOTA_A);
    // Uma busca de vários termos também não vira troca: o painel diz o que fazer.
    session.key(CTRL | egui::Modifiers::SHIFT, egui::Key::F);
    session.key(CTRL, egui::Key::A);
    session.type_text("cliente voltou");
    clicar(&mut session, "Substituir tudo");
    assert!(session.has_label("Para substituir, busque um só termo"));
    assert_eq!(ler(&session, "Nota A.md"), NOTA_A);
}

#[test]
fn texto_novo_que_contem_o_buscado_troca_uma_vez_so() {
    let mut session = cofre_de_clientes(egui::vec2(1280.0, 800.0));
    abrir_a_previa(&mut session, "cliente", "cliente novo");
    confirmar(&mut session, 3);
    assert_eq!(
        ler(&session, "Nota B.md"),
        "# B\n\nFalar com o cliente novo na sexta.\n"
    );
}

// ---------------------------------------------------------------------------------- capturas

fn pasta_dos_prints() -> PathBuf {
    let dir = std::env::var_os("RUSTIDIAN_PRINTS_DIR").map_or_else(
        || PathBuf::from("C:/dev/_wt/prints-ux/conceitos"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&dir).expect("pasta dos prints");
    dir
}

fn gravar(session: &mut Session, arquivo: &Path) {
    session.settle();
    // Duas renderizações: a primeira põe no atlas as letras que acabaram de aparecer.
    let _ = session.harness.render();
    session.settle();
    let image = session.harness.render().expect("renderização com wgpu");
    image.save(arquivo).expect("gravar o PNG");
    eprintln!("gravado: {}", arquivo.display());
}

#[test]
#[ignore = "UX: gera as capturas da prévia; grava em RUSTIDIAN_PRINTS_DIR"]
fn substituir_capturas() {
    let dir = pasta_dos_prints();
    for dark in [false, true] {
        let mut session = cofre_de_clientes(egui::vec2(1280.0, 800.0));
        let ctx = session.app().ctx.clone();
        let appearance = crate::theme::Appearance::from_dark(dark);
        session.app_mut().appearance = appearance;
        crate::theme::apply_appearance(&ctx, appearance);
        session.app_mut().dark = dark;
        session.settle();
        abrir_a_previa(&mut session, "cliente", "freguês");
        clicar(&mut session, "Nota B.md");
        let nome = if dark { "escuro" } else { "claro" };
        gravar(&mut session, &dir.join(format!("substituir-{nome}.png")));
        confirmar(&mut session, 2);
        gravar(
            &mut session,
            &dir.join(format!("substituir-aviso-{nome}.png")),
        );
    }
}

/// A largura da faixa dos ícones à esquerda: o painel lateral começa onde ela acaba.
const FAIXA_DE_ICONES: f32 = 48.0;

#[test]
fn as_opcoes_da_substituicao_cabem_no_painel_lateral_na_largura_padrao_e_na_minima() {
    for largura in [300.0, 180.0] {
        let mut session = cofre_de_clientes(egui::vec2(1280.0, 800.0));
        session.app_mut().sidebar_widths[0] = largura;
        session.app_mut().restore_sidebars[0] = true;
        session.settle();
        preparar(&mut session, "cliente", "freguês");
        let direita = FAIXA_DE_ICONES + largura;
        for rotulo in ["Maiúsculas", "Palavra inteira", "Substituir tudo"] {
            let rect = session.harness.get_by_label(rotulo).rect();
            assert!(
                rect.min.x >= FAIXA_DE_ICONES && rect.max.x <= direita,
                "{rotulo} ({rect:?}) sai do painel de {largura} px (até x = {direita})"
            );
        }
        // Uma opção por linha, e o botão alinhado à esquerda com o "Substituir" que abre a linha.
        let maiusculas = session.harness.get_by_label("Maiúsculas").rect();
        let palavra = session.harness.get_by_label("Palavra inteira").rect();
        assert!(
            palavra.min.y >= maiusculas.max.y,
            "as opções ficam em linhas separadas: {maiusculas:?} e {palavra:?}"
        );
        let abrir = session.harness.get_by_label("Substituir").rect();
        let tudo = session.harness.get_by_label("Substituir tudo").rect();
        assert!(
            (abrir.min.x - tudo.min.x).abs() < 1.0,
            "o botão não alinha com o que abre a linha: {abrir:?} e {tudo:?}"
        );
    }
}
