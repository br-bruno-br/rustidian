//! Calendário das notas diárias no painel direito, na tela: o ponto nos dias com diária, o clique
//! que abre ou cria a nota, as setas, o "Hoje" e o aviso de configuração. O mês vem de `ir_para`,
//! para o teste não depender da data de hoje; os dias são achados pelo nome que o acessível dá.
//!
//! Capturas (`#[ignore]`): `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian ux_calendario
//! -- --ignored`, gravam `<pasta>/conceitos/calendario-{claro,escuro}.png`.

use super::*;
use crate::calendar_ui::nome_do_mes;
use chrono::Datelike;
use egui_kittest::{Harness, kittest::Queryable};
use std::{fs, path::PathBuf};

const MODELO: &str = "Dia {{date}} ({{title}})\n";
const DIARIO: &str = r#"{"folder":"Diario","format":"YYYY-MM-DD","template":"Modelos/Modelo"}"#;
const DIA_TRES: &str = "# Terça\n\nRevisei o plano da vitrine.\n";

/// Abre um cofre com estes arquivos, do mesmo jeito que `Session::open` abre o cofre padrão.
fn abre_cofre(arquivos: &[(&str, &str)]) -> Session {
    isolate_user_state();
    let folder = tempfile::tempdir().expect("cofre temporário");
    for (name, text) in arquivos {
        let path = folder.path().join(name);
        fs::create_dir_all(path.parent().expect("pasta da nota")).expect("pasta do cofre");
        fs::write(path, text).expect("nota do cofre");
    }
    let root = folder.path().to_path_buf();
    let harness = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
    let mut session = Session { folder, harness };
    session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
    session
}

/// Cofre com a diária configurada em `.obsidian` e a do dia 3 de novembro de 2026; a Home aberta.
fn cofre_com_diaria() -> Session {
    let mut session = abre_cofre(&[
        (".obsidian/daily-notes.json", DIARIO),
        ("Modelos/Modelo.md", MODELO),
        ("Diario/2026-11-03.md", DIA_TRES),
        ("Home.md", "# Início\n"),
    ]);
    session.open_note("Home");
    session
}

/// Abre o painel direito na aba do calendário, em novembro de 2026.
fn calendario(session: &mut Session) {
    session.app_mut().show_right = true;
    session.app_mut().right_tab = CALENDAR_TAB;
    session.app_mut().calendar.ir_para(2026, 11);
    session.settle();
}

/// O caminho da aba ativa, relativo ao cofre, com `/` como separador em qualquer sistema.
fn ativa(session: &Session) -> String {
    session
        .app()
        .tabs
        .get(session.app().active)
        .map(|tab| tab.document.path.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

/// Quantos nós têm exatamente este rótulo (o nome de um dia contém o de outro: "5" e "15").
fn quantos(session: &Session, rotulo: &str) -> usize {
    session.harness.query_all_by_label(rotulo).count()
}

#[test]
fn o_dia_com_diaria_tem_o_ponto_e_o_mes_aparece_no_topo() {
    let mut session = cofre_com_diaria();
    calendario(&mut session);
    assert!(
        session.has_label("Novembro de 2026"),
        "o topo mostra o mês e o ano"
    );
    assert_eq!(
        quantos(&session, "3 de novembro de 2026, com nota diária"),
        1,
        "o dia 3 tem a diária e leva o ponto"
    );
    assert_eq!(
        quantos(&session, "5 de novembro de 2026, com nota diária"),
        0,
        "o dia 5 não tem diária"
    );
}

#[test]
fn clique_no_dia_com_diaria_abre_a_nota() {
    let mut session = cofre_com_diaria();
    calendario(&mut session);
    session
        .harness
        .get_by_label("3 de novembro de 2026, com nota diária")
        .click();
    session.settle();
    assert_eq!(ativa(&session), "Diario/2026-11-03.md");
    assert_eq!(session.active_text(), DIA_TRES);
    assert_eq!(
        session.app().tabs.len(),
        1,
        "sem gesto, a aba da Home troca"
    );
}

#[test]
fn clique_no_dia_vazio_cria_a_diaria_com_o_modelo_e_abre() {
    let mut session = cofre_com_diaria();
    calendario(&mut session);
    session
        .harness
        .get_by_label("5 de novembro de 2026")
        .click();
    session.settle();
    assert!(
        session.path("Diario/2026-11-05.md").is_file(),
        "a diária do dia 5 fica na pasta das diárias"
    );
    assert_eq!(
        fs::read_to_string(session.path("Diario/2026-11-05.md")).unwrap(),
        "Dia 2026-11-05 (2026-11-05)\n",
        "o modelo recebe a data do dia"
    );
    assert_eq!(ativa(&session), "Diario/2026-11-05.md");
    assert_eq!(
        quantos(&session, "5 de novembro de 2026, com nota diária"),
        1,
        "o dia criado ganha o ponto no quadro seguinte"
    );
}

#[test]
fn ctrl_clique_no_dia_com_diaria_abre_em_aba_nova() {
    let mut session = cofre_com_diaria();
    calendario(&mut session);
    session
        .harness
        .get_by_label("3 de novembro de 2026, com nota diária")
        .click_modifiers(CTRL);
    session.settle();
    assert_eq!(session.app().tabs.len(), 2, "a Home continua aberta");
    assert_eq!(ativa(&session), "Diario/2026-11-03.md");
}

#[test]
fn as_setas_trocam_o_mes_e_o_hoje_volta_ao_mes_atual() {
    let mut session = cofre_com_diaria();
    calendario(&mut session);
    session.harness.get_by_label("Mês anterior").click();
    session.settle();
    assert!(session.has_label("Outubro de 2026"), "‹ volta um mês");
    assert_eq!(
        quantos(&session, "3 de novembro de 2026, com nota diária"),
        0,
        "outubro não mostra os dias de novembro"
    );
    session.harness.get_by_label("Próximo mês").click();
    session.settle();
    assert!(session.has_label("Novembro de 2026"), "› avança um mês");
    assert_eq!(
        quantos(&session, "3 de novembro de 2026, com nota diária"),
        1,
        "o ponto volta ao dia 3"
    );
    session.harness.get_by_label("Hoje").click();
    session.settle();
    let hoje = chrono::Local::now().date_naive();
    assert_eq!(
        session.app().calendar.mes(),
        Some((hoje.year(), hoje.month())),
        "Hoje leva ao mês de hoje"
    );
    assert!(session.has_label(&format!("{} de {}", nome_do_mes(hoje.month()), hoje.year())));
}

#[test]
fn sem_configuracao_o_dia_vazio_nao_cria_nada_e_o_calendario_avisa() {
    let mut session = abre_cofre(&[
        ("Modelos/Modelo.md", MODELO),
        ("Diario/Ontem.md", "# Ontem\n"),
        ("Home.md", "# Início\n"),
    ]);
    session.open_note("Home");
    calendario(&mut session);
    assert!(
        session.has_label("Configure as notas diárias para criar pelo calendário"),
        "o calendário diz o que falta para criar pelo clique"
    );
    session
        .harness
        .get_by_label("5 de novembro de 2026")
        .click();
    session.settle();
    assert!(!session.path("Diario/2026-11-05.md").exists());
    assert!(!session.path("2026-11-05.md").exists());
    assert_eq!(session.app().tabs.len(), 1, "nenhuma aba nova");
    assert_eq!(ativa(&session), "Home.md");
}

/// O retângulo pintado do número de um dia de novembro de 2026 (o calendário o guarda só nos testes).
fn numero_do_dia(session: &Session, dia: u32) -> Option<egui::Rect> {
    let data = chrono::NaiveDate::from_ymd_opt(2026, 11, dia).expect("dia de novembro");
    session
        .app()
        .ctx
        .data(|dados| dados.get_temp::<egui::Rect>(egui::Id::unique(("calendario-numero", data))))
}

#[test]
fn o_numero_do_dia_com_ponto_fica_na_mesma_linha_dos_outros() {
    let mut session = cofre_com_diaria();
    calendario(&mut session);
    let com_ponto = numero_do_dia(&session, 3).expect("o número do dia 3 é pintado");
    let sem_ponto = numero_do_dia(&session, 4).expect("o número do dia 4 é pintado");
    assert!(
        (com_ponto.center().y - sem_ponto.center().y).abs() <= 1.0,
        "o ponto não pode empurrar o número: dia 3 em y={}, dia 4 em y={}",
        com_ponto.center().y,
        sem_ponto.center().y
    );
    let casa = session
        .harness
        .get_by_label("3 de novembro de 2026, com nota diária")
        .rect();
    assert!(
        casa.contains(com_ponto.center()),
        "o número fica dentro da casa do dia"
    );
}

#[test]
#[ignore = "item 2 pendente: as 4 abas quebram a linha no painel padrão; a decisão é do orquestrador"]
fn as_quatro_abas_do_painel_ficam_na_mesma_linha() {
    let mut session = cofre_com_diaria();
    calendario(&mut session);
    let rotulos = ["Sumário", "Entrada", "Saída", "Calendário"];
    let abas: Vec<egui::Rect> = rotulos
        .iter()
        .map(|rotulo| session.harness.get_by_label(rotulo).rect())
        .collect();
    let primeira = abas[0].center().y;
    let larguras: Vec<f32> = abas.iter().map(|aba| aba.width()).collect();
    for (rotulo, aba) in rotulos.iter().zip(&abas) {
        assert!(
            (aba.center().y - primeira).abs() <= 1.0,
            "a aba {rotulo} quebrou a linha: y={} contra y={}; larguras {:?} na ordem {:?}",
            aba.center().y,
            primeira,
            larguras,
            rotulos
        );
    }
}

/// Cofre com a diária configurada, mas sem a pasta das diárias no disco.
fn cofre_sem_pasta_das_diarias(diario: &str) -> Session {
    let mut session = abre_cofre(&[
        (".obsidian/daily-notes.json", diario),
        ("Modelos/Modelo.md", MODELO),
        ("Home.md", "# Início\n"),
    ]);
    session.open_note("Home");
    session
}

#[test]
fn clique_no_dia_vazio_cria_a_pasta_das_diarias_quando_nao_existe() {
    let mut session = cofre_sem_pasta_das_diarias(DIARIO);
    calendario(&mut session);
    assert!(
        !session.path("Diario").exists(),
        "a pasta das diárias ainda não existe"
    );
    session
        .harness
        .get_by_label("5 de novembro de 2026")
        .click();
    session.settle();
    assert!(
        session.path("Diario").is_dir(),
        "o clique cria a pasta, como o Obsidian"
    );
    assert!(
        session
            .app()
            .vault
            .as_ref()
            .is_some_and(|vault| vault.folders.contains(&PathBuf::from("Diario"))),
        "o explorador passa a mostrar a pasta criada"
    );
    assert_eq!(
        fs::read_to_string(session.path("Diario/2026-11-05.md")).unwrap(),
        "Dia 2026-11-05 (2026-11-05)\n",
        "a nota nasce com o modelo"
    );
    assert_eq!(ativa(&session), "Diario/2026-11-05.md");
}

#[test]
fn clique_no_dia_vazio_cria_as_pastas_acima_da_pasta_das_diarias() {
    let diario_aninhado =
        r#"{"folder":"Notas/Diario","format":"YYYY-MM-DD","template":"Modelos/Modelo"}"#;
    let mut session = cofre_sem_pasta_das_diarias(diario_aninhado);
    calendario(&mut session);
    session
        .harness
        .get_by_label("5 de novembro de 2026")
        .click();
    session.settle();
    assert!(
        session.path("Notas/Diario").is_dir(),
        "as pastas acima da das diárias também são criadas"
    );
    assert_eq!(ativa(&session), "Notas/Diario/2026-11-05.md");
}

#[test]
fn ctrl_clique_no_dia_vazio_cria_a_diaria_em_aba_nova() {
    let mut session = cofre_com_diaria();
    calendario(&mut session);
    session
        .harness
        .get_by_label("5 de novembro de 2026")
        .click_modifiers(CTRL);
    session.settle();
    assert!(session.path("Diario/2026-11-05.md").is_file());
    assert_eq!(session.app().tabs.len(), 2, "a Home continua aberta");
    assert_eq!(ativa(&session), "Diario/2026-11-05.md");
}

#[test]
fn o_cache_dos_dias_so_se_refaz_quando_o_cofre_ou_o_mes_mudam() {
    let mut session = cofre_com_diaria();
    calendario(&mut session);
    let abertura = session.app().calendar.reconstrucoes();
    for _ in 0..20 {
        session.harness.step();
    }
    assert_eq!(
        session.app().calendar.reconstrucoes(),
        abertura,
        "quadros sem mudança não refazem os dias"
    );
    session.harness.get_by_label("Próximo mês").click();
    session.settle();
    assert_eq!(
        session.app().calendar.reconstrucoes(),
        abertura + 1,
        "mudar de mês refaz uma vez"
    );
    session.harness.get_by_label("Mês anterior").click();
    session.settle();
    session
        .harness
        .get_by_label("5 de novembro de 2026")
        .click();
    session.settle();
    assert!(
        session.app().calendar.reconstrucoes() > abertura + 2,
        "criar a diária muda o cofre e refaz os dias"
    );
}

/// Cofre para a captura: várias diárias, a de 17 de novembro aberta, e o painel do calendário.
fn cofre_para_captura() -> Session {
    let mut session = abre_cofre(&[
        (".obsidian/daily-notes.json", DIARIO),
        ("Modelos/Modelo.md", MODELO),
        ("Diario/2026-11-03.md", DIA_TRES),
        ("Diario/2026-11-10.md", "# Dez\n"),
        ("Diario/2026-11-17.md", "# Dezessete\n\nFechei a vitrine.\n"),
        ("Diario/2026-11-22.md", "# Vinte e dois\n"),
        (
            "Home.md",
            "# Início\n\nAs diárias aparecem no calendário.\n",
        ),
    ]);
    session.open_note("Home");
    session.open_note("2026-11-17");
    session
}

/// Põe o app no tema pedido como a escolha "Claro"/"Escuro" das configurações faria.
fn tema(session: &mut Session, dark: bool) {
    let ctx = session.app().ctx.clone();
    let appearance = crate::theme::Appearance::from_dark(dark);
    session.app_mut().appearance = appearance;
    crate::theme::apply_appearance(&ctx, appearance);
    session.app_mut().dark = dark;
    session.settle();
}

/// Grava o calendário claro e o escuro em `<RUSTIDIAN_PRINTS_DIR>/conceitos/`.
#[test]
#[ignore = "UX: grava as capturas do calendário; precisa de RUSTIDIAN_PRINTS_DIR"]
fn ux_calendario() {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    )
    .join("conceitos");
    fs::create_dir_all(&dir).expect("pasta das capturas");
    for (dark, nome) in [(false, "calendario-claro"), (true, "calendario-escuro")] {
        let mut session = cofre_para_captura();
        tema(&mut session, dark);
        calendario(&mut session);
        session.settle();
        // Duas renderizações: a primeira põe no atlas as letras que acabaram de aparecer.
        let _ = session.harness.render();
        session.settle();
        let image = session.harness.render().expect("renderização com wgpu");
        let arquivo = dir.join(format!("{nome}.png"));
        image.save(&arquivo).expect("gravar o PNG");
        eprintln!("gravado: {}", arquivo.display());
    }
}
#[test]
fn o_ponto_muda_quando_a_diaria_e_renomeada_para_outra_data() {
    let mut session = cofre_com_diaria();
    calendario(&mut session);
    assert_eq!(
        quantos(&session, "3 de novembro de 2026, com nota diária"),
        1
    );
    let vault = session.app_mut().vault.as_mut().expect("cofre aberto");
    let plano = vault
        .plan_rename(
            std::path::Path::new("Diario/2026-11-03.md"),
            std::path::Path::new("Diario/2026-11-05.md"),
        )
        .expect("planejar a renomeação");
    vault.rename_note(plano).expect("renomear a diária");
    session.settle();
    assert_eq!(
        quantos(&session, "3 de novembro de 2026, com nota diária"),
        0,
        "o ponto do dia 3 ficou depois da renomeação (a contagem de notas não mudou)"
    );
    assert_eq!(
        quantos(&session, "5 de novembro de 2026, com nota diária"),
        1,
        "a diária renomeada para o dia 5 não ganhou ponto"
    );
}

#[test]
fn o_ponto_some_quando_a_diaria_e_apagada() {
    let mut session = cofre_com_diaria();
    calendario(&mut session);
    assert_eq!(
        quantos(&session, "3 de novembro de 2026, com nota diária"),
        1
    );
    session
        .app_mut()
        .vault
        .as_mut()
        .expect("cofre aberto")
        .trash_entry(std::path::Path::new("Diario/2026-11-03.md"))
        .expect("apagar a diária");
    session.settle();
    assert_eq!(
        quantos(&session, "3 de novembro de 2026, com nota diária"),
        0,
        "a diária apagada ainda tem ponto"
    );
}
