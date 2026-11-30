//! Conceitos, item 17: tarefas com data (`- [ ] Pagar a conta 📅 2026-12-03`). O comando da paleta
//! "Mostrar tarefas com data" abre a vista com Atrasadas, Hoje e Próximos 7 dias; a caixa grava
//! `- [x]` na nota (pela aba, se ela estiver aberta); o texto abre a nota na linha. O aviso do
//! Windows nunca dispara aqui: o app só registra o que diria.
//!
//! As capturas (`#[ignore]`): `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian
//! tarefas_capturas -- --ignored`.

use super::*;
use chrono::NaiveDate;
use egui_kittest::Harness;

const COMANDO: &str = "Mostrar tarefas com data";

const CONTAS: &str = "# Contas\n\n- [ ] Pagar a conta 📅 2026-12-01\n- [ ] Ligar para o banco 📅 2026-12-03\n- [ ] Renovar o seguro ⏳ 2026-12-05\n- [x] Já paga 📅 2026-12-01 ✅ 2026-12-01\n- [ ] Planejar as férias 📅 2027-01-10\n- [ ] Sem data nenhuma\n";
const PLANO: &str = "---\ntítulo: Plano\n---\n# Plano\n\n- [ ] Enviar o relatório 📅 2026-12-02\n\n```md\n- [ ] Tarefa só de exemplo 📅 2026-12-02\n```\n";

fn hoje() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 3).unwrap()
}

/// Abre o app num cofre com estes arquivos; "hoje" fica em 2026-12-03.
fn abre_cofre(arquivos: &[(&str, &str)]) -> Session {
    isolate_user_state();
    let folder = tempfile::tempdir().expect("cofre temporário");
    for (name, text) in arquivos {
        let path = folder.path().join(name);
        std::fs::create_dir_all(path.parent().expect("pasta da nota")).expect("pasta do cofre");
        std::fs::write(path, text).expect("nota do cofre");
    }
    let root = folder.path().to_path_buf();
    let harness = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
    let mut session = Session { folder, harness };
    session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
    session.app_mut().tarefas.today_override = Some(hoje());
    session
}

/// A Home abre sozinha; Contas e Projeto/Plano ficam fechadas.
fn cofre() -> Session {
    abre_cofre(&[
        ("Home.md", HOME),
        ("Contas.md", CONTAS),
        ("Projeto/Plano.md", PLANO),
    ])
}

fn abre_vista(session: &mut Session) {
    session.command(COMANDO);
    session.wait_for(|app| app.tarefas.open);
    session.settle();
}

fn textos(lista: &[&rustidian::tasks::DatedTask]) -> Vec<String> {
    lista.iter().map(|task| task.text.clone()).collect()
}

fn no_disco(session: &Session, nome: &str) -> String {
    std::fs::read_to_string(session.path(nome)).expect("nota no disco")
}

fn ativa(session: &Session) -> String {
    let app = session.app();
    app.tabs
        .get(app.active)
        .map(|tab| tab.document.path.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

#[test]
fn o_comando_abre_a_vista_com_os_grupos_certos() {
    let mut session = cofre();
    assert!(!session.app().tarefas.open, "a vista começa fechada");
    abre_vista(&mut session);

    let grupos = session.app().tarefas.groups();
    assert_eq!(
        textos(&grupos.overdue),
        ["Pagar a conta", "Enviar o relatório"]
    );
    assert_eq!(textos(&grupos.today), ["Ligar para o banco"]);
    assert_eq!(textos(&grupos.week), ["Renovar o seguro"]);

    for titulo in ["Atrasadas (2)", "Hoje (1)", "Próximos 7 dias (1)"] {
        assert!(session.has_label(titulo), "falta o grupo {titulo:?}");
    }
    for texto in [
        "Pagar a conta",
        "Enviar o relatório",
        "Ligar para o banco",
        "Renovar o seguro",
    ] {
        assert!(session.has_label(texto), "falta a tarefa {texto:?}");
    }
    for fora in [
        "Já paga",
        "Planejar as férias",
        "Sem data nenhuma",
        "Tarefa só de exemplo",
    ] {
        assert!(!session.has_label(fora), "{fora:?} não devia aparecer");
    }
}

#[test]
fn marcar_a_caixa_de_uma_nota_fechada_grava_x_no_disco_e_so_nessa_linha() {
    let mut session = cofre();
    abre_vista(&mut session);
    session.click_label("Marcar como feita: Pagar a conta");
    assert_eq!(
        no_disco(&session, "Contas.md"),
        CONTAS.replace("- [ ] Pagar a conta", "- [x] Pagar a conta"),
        "só o marcador mudou, o resto da nota ficou igual"
    );
    assert_eq!(
        no_disco(&session, "Projeto/Plano.md"),
        PLANO,
        "outra nota não é tocada"
    );
    assert!(
        session.app().tarefas.open,
        "a vista fica aberta para marcar as outras"
    );
    assert!(
        !session.has_label("Pagar a conta"),
        "a tarefa feita sai da lista"
    );
    assert!(session.has_label("Atrasadas (1)"));
}

#[test]
fn marcar_a_caixa_de_uma_nota_aberta_edita_pela_aba_e_o_desfazer_volta() {
    let mut session = cofre();
    session.open_note("Contas");
    abre_vista(&mut session);
    session.click_label("Marcar como feita: Ligar para o banco");
    let marcado = CONTAS.replace("- [ ] Ligar para o banco", "- [x] Ligar para o banco");
    assert_eq!(
        session.active_text(),
        marcado,
        "a edição entrou no texto da aba"
    );
    assert!(
        session.app().tabs[session.app().active].document.dirty(),
        "a aba ficou com a edição, para o salvamento automático"
    );
    let arquivo = session.path("Contas.md");
    session.wait_for(|_| std::fs::read_to_string(&arquivo).is_ok_and(|text| text == marcado));
    // O Ctrl+Z, de volta na nota, desmarca: a edição entrou no desfazer da aba.
    session.key(egui::Modifiers::NONE, egui::Key::Escape);
    assert!(!session.app().tarefas.open, "o Esc fecha a vista");
    session.key(CTRL, egui::Key::Z);
    assert_eq!(
        session.active_text(),
        CONTAS,
        "o desfazer da aba volta a tarefa para aberta"
    );
}

#[test]
fn clicar_no_texto_abre_a_nota_na_linha_da_tarefa() {
    let mut session = cofre();
    abre_vista(&mut session);
    session.click_label("Ligar para o banco");
    assert_eq!(ativa(&session), "Contas.md");
    assert!(!session.app().tarefas.open, "abrir a nota fecha a vista");
    session.settle();
    let app = session.app();
    let tab = &app.tabs[app.active];
    let linha = "- [ ] Ligar para o banco 📅 2026-12-03";
    let antes: usize = CONTAS
        .lines()
        .take(3)
        .map(|linha| linha.chars().count() + 1)
        .sum();
    assert_eq!(
        app.editor.selected_chars(tab),
        Some(antes..antes + linha.chars().count()),
        "a linha da tarefa fica selecionada"
    );
}

#[test]
fn a_vista_sem_tarefas_diz_que_nao_ha() {
    let mut session = abre_cofre(&[("Home.md", HOME)]);
    abre_vista(&mut session);
    assert!(session.has_label("Nenhuma tarefa aberta com data"));
}

#[test]
fn o_aviso_do_dia_sai_uma_vez_por_dia_e_so_se_a_opcao_estiver_ligada() {
    let mut session = cofre();
    session.settle();
    assert!(
        !session.app().editor_preferences.notify_tasks,
        "desligado por padrão"
    );
    assert!(
        session.app().tarefas.notices.is_empty(),
        "desligado: sem aviso"
    );

    session.app_mut().editor_preferences.notify_tasks = true;
    session.wait_for(|app| !app.tarefas.notices.is_empty());
    assert_eq!(
        session.app().tarefas.notices,
        ["1 tarefa para hoje, 2 atrasadas"]
    );
    session.settle();
    assert_eq!(
        session.app().tarefas.notices.len(),
        1,
        "no mesmo dia não avisa de novo"
    );

    session.app_mut().tarefas.today_override = Some(hoje().succ_opt().unwrap());
    session.wait_for(|app| app.tarefas.notices.len() > 1);
    assert_eq!(
        session.app().tarefas.notices,
        ["1 tarefa para hoje, 2 atrasadas", "3 tarefas atrasadas"],
        "no dia seguinte avisa outra vez, com as contas daquele dia"
    );
}

#[test]
fn a_opcao_do_aviso_esta_nas_configuracoes_do_editor() {
    let mut session = cofre();
    session.key(CTRL, egui::Key::Comma);
    session.click_label("Editor");
    assert!(
        session.has_label("Avisar tarefas do dia no Windows"),
        "a opção aparece na página do editor"
    );
}

// ------------------------------------------------------------------------------ capturas

const HOME_TAREFAS: &str = "# Home

A lista do dia está em [[Contas]].
";

fn captura(dark: bool, arquivo: &std::path::Path) {
    let mut session = abre_cofre(&[
        ("Home.md", HOME_TAREFAS),
        ("Contas.md", CONTAS),
        ("Projeto/Plano.md", PLANO),
        (
            "Estudos/Curso.md",
            "# Curso

- [ ] Entregar o trabalho final do curso, com a bibliografia revisada e o resumo em inglês 📅 2026-12-04
- [ ] Ler o capítulo 3 📅 2026-11-27
",
        ),
    ]);
    let ctx = session.app().ctx.clone();
    let appearance = crate::theme::Appearance::from_dark(dark);
    session.app_mut().appearance = appearance;
    crate::theme::apply_appearance(&ctx, appearance);
    session.app_mut().dark = dark;
    session.settle();
    abre_vista(&mut session);
    session.settle();
    let _ = session.harness.render();
    session.settle();
    let image = session.harness.render().expect("renderização com wgpu");
    std::fs::create_dir_all(arquivo.parent().expect("pasta")).expect("pasta das capturas");
    image.save(arquivo).expect("gravar o PNG");
    eprintln!("gravado: {}", arquivo.display());
}

#[test]
#[ignore = "captura: precisa de RUSTIDIAN_PRINTS_DIR"]
fn tarefas_capturas() {
    let dir = std::path::PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    );
    captura(false, &dir.join("tarefas-claro.png"));
    captura(true, &dir.join("tarefas-escuro.png"));
}
