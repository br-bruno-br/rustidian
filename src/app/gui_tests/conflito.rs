//! Item 7 dos conceitos: o arquivo da nota aberta muda fora do app enquanto há edição não salva
//! (sync, Obsidian, outro editor). O usuário nunca perde nenhuma das duas versões e escolhe entre
//! "Manter as duas", "Usar a minha" e "Usar a do disco". O autosave não grava por cima enquanto o
//! aviso está aberto, e o Ctrl+S manual também detecta o disco mudado.
//!
//! Os testes só usam o que o usuário vê (rótulos e botões) e o que está no disco, de propósito:
//! assim valem antes e depois da mudança, e falham antes pelo motivo certo.
//!
//! As capturas (`#[ignore]`): `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian
//! conflito_telas -- --ignored` grava `conflito-claro.png` e `conflito-escuro.png` na pasta.

use super::*;
use std::sync::OnceLock;

const FORA: &str = "# Second\n\nESCRITO_FORA_DO_APP\n";
const MINHA: &str = "MINHA_EDICAO";

/// Abre a Second no Source, com o cursor no fim, e digita a edição que ainda não foi salva.
fn suja(session: &mut Session) -> String {
    session.open_note("Second");
    session.command("Source editing");
    session.settle();
    session.key(CTRL, egui::Key::End);
    session.type_text(MINHA);
    let minha = format!("{SECOND}{MINHA}");
    assert_eq!(session.active_text(), minha, "a edição entrou na aba");
    minha
}

/// Passa quadros por `milissegundos` (o autosave espera 600 ms de silêncio).
fn passar(session: &mut Session, milissegundos: u64) {
    let fim = std::time::Instant::now() + Duration::from_millis(milissegundos);
    while std::time::Instant::now() < fim {
        session.harness.step();
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[track_caller]
fn esperar_rotulo(session: &mut Session, rotulo: &str) {
    for _ in 0..2000 {
        session.harness.step();
        if session.has_label(rotulo) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("o rótulo {rotulo:?} não apareceu em 20 s");
}

/// Passa quadros até o rótulo sumir.
#[track_caller]
fn esperar_sem_rotulo(session: &mut Session, rotulo: &str) {
    for _ in 0..2000 {
        session.harness.step();
        if !session.has_label(rotulo) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("o rótulo {rotulo:?} não saiu em 20 s");
}

fn disco(session: &Session, nome: &str) -> String {
    std::fs::read_to_string(session.path(nome)).expect("arquivo do cofre")
}

/// As cópias de conflito de `Second` ao lado dela.
fn copias(session: &Session) -> Vec<String> {
    let mut nomes: Vec<String> = std::fs::read_dir(session.folder.path())
        .expect("pasta do cofre")
        .filter_map(|entrada| entrada.ok()?.file_name().into_string().ok())
        .filter(|nome| nome.starts_with("Second (conflito ") && nome.ends_with(").md"))
        .collect();
    nomes.sort();
    nomes
}

fn aba_suja(session: &Session) -> bool {
    session
        .app()
        .tabs
        .get(session.app().active)
        .is_some_and(|tab| tab.document.dirty())
}

#[test]
fn aba_suja_e_arquivo_reescrito_fora_mostra_as_tres_escolhas_e_o_autosave_nao_grava_por_cima() {
    let mut session = Session::open();
    let minha = suja(&mut session);
    std::fs::write(session.path("Second.md"), FORA).unwrap();
    esperar_rotulo(&mut session, "Manter as duas");
    assert!(session.has_label("Usar a minha"));
    assert!(session.has_label("Usar a do disco"));
    // O autosave (600 ms de silêncio) tem tempo de sobra para tentar: não pode gravar.
    passar(&mut session, 1500);
    assert!(session.has_label("Manter as duas"), "o aviso segue aberto");
    assert_eq!(
        disco(&session, "Second.md"),
        FORA,
        "o disco ficou como veio"
    );
    assert_eq!(session.active_text(), minha, "a minha versão segue na aba");
    assert!(aba_suja(&session));
    assert!(copias(&session).is_empty(), "nada foi copiado sem pedir");
}

#[test]
fn manter_as_duas_grava_a_minha_ao_lado_e_a_aba_mostra_a_do_disco() {
    let mut session = Session::open();
    let minha = suja(&mut session);
    std::fs::write(session.path("Second.md"), FORA).unwrap();
    esperar_rotulo(&mut session, "Manter as duas");
    session.click_label("Manter as duas");
    esperar_sem_rotulo(&mut session, "Manter as duas");
    assert_eq!(
        session.active_text(),
        FORA,
        "a aba passou a mostrar o disco"
    );
    assert!(!aba_suja(&session));
    let copias = copias(&session);
    assert_eq!(copias.len(), 1, "uma cópia ao lado: {copias:?}");
    let nome = &copias[0];
    assert!(
        !nome.contains(':'),
        "o Obsidian não aceita ':' no nome: {nome}"
    );
    assert_eq!(disco(&session, nome), minha, "a cópia tem o meu texto");
    assert_eq!(disco(&session, "Second.md"), FORA, "o disco não foi tocado");
    assert!(
        session.app().tabs.iter().any(|tab| tab
            .document
            .path
            .to_string_lossy()
            .contains("(conflito ")),
        "a cópia abriu numa aba nova"
    );
    // O autosave não traz a minha versão de volta por cima do disco.
    passar(&mut session, 1200);
    assert_eq!(disco(&session, "Second.md"), FORA);
}

#[test]
fn usar_a_minha_sobrescreve_o_disco() {
    let mut session = Session::open();
    let minha = suja(&mut session);
    std::fs::write(session.path("Second.md"), FORA).unwrap();
    esperar_rotulo(&mut session, "Usar a minha");
    session.click_label("Usar a minha");
    esperar_sem_rotulo(&mut session, "Usar a minha");
    session.wait_for_file("Second.md", minha.as_bytes());
    assert_eq!(session.active_text(), minha);
    assert!(!aba_suja(&session), "a aba ficou salva");
    assert!(copias(&session).is_empty());
}

#[test]
fn usar_a_do_disco_so_descarta_a_minha_depois_de_confirmar() {
    let mut session = Session::open();
    let minha = suja(&mut session);
    std::fs::write(session.path("Second.md"), FORA).unwrap();
    esperar_rotulo(&mut session, "Usar a do disco");
    session.click_label("Usar a do disco");
    esperar_rotulo(&mut session, "Sim, descartar a minha");
    assert_eq!(session.active_text(), minha, "ainda nada foi descartado");
    // Voltar não perde nada e o aviso continua com as três escolhas.
    session.click_label("Voltar");
    esperar_rotulo(&mut session, "Manter as duas");
    assert_eq!(session.active_text(), minha);
    session.click_label("Usar a do disco");
    esperar_rotulo(&mut session, "Sim, descartar a minha");
    session.click_label("Sim, descartar a minha");
    esperar_sem_rotulo(&mut session, "Sim, descartar a minha");
    assert_eq!(
        session.active_text(),
        FORA,
        "a aba ficou com o texto do disco"
    );
    assert!(!aba_suja(&session));
    assert_eq!(disco(&session, "Second.md"), FORA);
    assert!(copias(&session).is_empty());
    // O Ctrl+Z traz de volta a minha versão (rede de segurança do descarte).
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), minha, "o Ctrl+Z devolveu a minha");
}

#[test]
fn aba_limpa_e_arquivo_reescrito_recarrega_sem_aviso() {
    let mut session = Session::open();
    session.open_note("Second");
    std::fs::write(session.path("Second.md"), FORA).unwrap();
    session.wait_for(|app| {
        app.tabs
            .get(app.active)
            .is_some_and(|tab| tab.document.text == FORA)
    });
    passar(&mut session, 400);
    assert!(!session.has_label("Manter as duas"), "sem aviso");
    assert!(!session.has_label("Usar a minha"));
    assert_eq!(session.active_text(), FORA);
}

#[test]
fn ctrl_s_com_o_disco_mudado_avisa_e_nao_sobrescreve() {
    let mut session = Session::open();
    session.app_mut().autosave_enabled = false;
    let minha = suja(&mut session);
    std::fs::write(session.path("Second.md"), FORA).unwrap();
    // Sem esperar o watcher: o Ctrl+S confere o disco por conta própria.
    session.key(CTRL, egui::Key::S);
    esperar_rotulo(&mut session, "Manter as duas");
    assert_eq!(
        disco(&session, "Second.md"),
        FORA,
        "o Ctrl+S não sobrescreveu"
    );
    assert_eq!(session.active_text(), minha);
}

#[test]
fn decidir_depois_fecha_o_aviso_mas_nada_e_gravado_e_o_ctrl_s_o_traz_de_volta() {
    let mut session = Session::open();
    let minha = suja(&mut session);
    std::fs::write(session.path("Second.md"), FORA).unwrap();
    esperar_rotulo(&mut session, "Decidir depois");
    session.click_label("Decidir depois");
    esperar_sem_rotulo(&mut session, "Manter as duas");
    passar(&mut session, 1500);
    assert_eq!(
        disco(&session, "Second.md"),
        FORA,
        "o autosave segue barrado"
    );
    assert_eq!(session.active_text(), minha);
    session.key(CTRL, egui::Key::S);
    esperar_rotulo(&mut session, "Manter as duas");
    assert_eq!(disco(&session, "Second.md"), FORA);
}

#[test]
fn com_o_conflito_adiado_o_rodape_nao_diz_salvando_e_pede_a_escolha() {
    let mut session = Session::open();
    suja(&mut session);
    // Antes do conflito, a nota suja espera a vez de gravar.
    assert!(session.has_label("Salvando…"));
    std::fs::write(session.path("Second.md"), FORA).unwrap();
    esperar_rotulo(&mut session, "Decidir depois");
    // Com o aviso aberto, o rodapé já não promete gravar.
    assert!(!session.has_label("Salvando…"), "aviso aberto");
    session.click_label("Decidir depois");
    esperar_sem_rotulo(&mut session, "Manter as duas");
    passar(&mut session, 300);
    assert!(!session.has_label("Salvando…"), "o autosave está barrado");
    assert!(session.has_label("Conflito: escolha o que fazer"));
    // Resolvido, o rodapé volta ao normal.
    session.key(CTRL, egui::Key::S);
    esperar_rotulo(&mut session, "Usar a minha");
    session.click_label("Usar a minha");
    esperar_sem_rotulo(&mut session, "Usar a minha");
    assert!(!session.has_label("Conflito: escolha o que fazer"));
}

#[test]
fn arquivo_reescrito_com_o_mesmo_texto_da_aba_nao_avisa() {
    let mut session = Session::open();
    let minha = suja(&mut session);
    std::fs::write(session.path("Second.md"), &minha).unwrap();
    passar(&mut session, 1200);
    assert!(!session.has_label("Manter as duas"));
    assert_eq!(session.active_text(), minha);
    assert_eq!(disco(&session, "Second.md"), minha);
}

#[test]
fn as_gravacoes_do_proprio_autosave_nunca_acendem_o_aviso() {
    let mut session = Session::open();
    session.open_note("Second");
    session.command("Source editing");
    session.settle();
    session.key(CTRL, egui::Key::End);
    let mut esperado = SECOND.to_owned();
    for trecho in ["a", "b", "c"] {
        session.type_text(trecho);
        esperado.push_str(trecho);
        session.wait_for_file("Second.md", esperado.as_bytes());
        // Digitar logo depois da gravação, enquanto o watcher ainda avisa dela.
        session.type_text("-");
        esperado.push('-');
        assert!(!session.has_label("Manter as duas"), "aviso falso");
    }
    session.wait_for_file("Second.md", esperado.as_bytes());
    passar(&mut session, 500);
    assert!(!session.has_label("Manter as duas"), "aviso falso no fim");
    assert!(copias(&session).is_empty());
}

// ------------------------------------------------------------------------------ capturas

fn pasta_das_capturas() -> std::path::PathBuf {
    static DIR: OnceLock<std::path::PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::path::PathBuf::from(
            std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
        );
        std::fs::create_dir_all(&dir).expect("pasta dos prints");
        dir
    })
    .clone()
}

fn tela_do_aviso(dark: bool, arquivo: &std::path::Path) {
    isolate_user_state();
    let folder = tempfile::tempdir().expect("cofre temporário");
    let raiz = folder.path().join("Meu cofre");
    std::fs::create_dir_all(&raiz).unwrap();
    let plano = super::ux::PLANO;
    std::fs::write(raiz.join("Plano da vitrine.md"), plano).unwrap();
    std::fs::write(raiz.join("Tabela de preços.md"), "# Tabela de preços\n").unwrap();
    let root = raiz.clone();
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
    session.settle();
    session.open_note("Plano da vitrine");
    session.command("Source editing");
    session.settle();
    session.key(CTRL, egui::Key::End);
    session.type_text("\nMais um prazo: embalar na quinta.\n");
    let fora = plano.replace("Publicar: *sexta*", "Publicar: *sábado*");
    std::fs::write(raiz.join("Plano da vitrine.md"), fora).unwrap();
    esperar_rotulo(&mut session, "Manter as duas");
    passar(&mut session, 300);
    let _ = session.harness.render();
    session.settle();
    let imagem = session.harness.render().expect("renderização com wgpu");
    imagem.save(arquivo).expect("gravar o PNG");
    eprintln!("gravado: {}", arquivo.display());
}

#[test]
#[ignore = "UX: gera as capturas do aviso de conflito; precisa de RUSTIDIAN_PRINTS_DIR"]
fn conflito_telas() {
    let dir = pasta_das_capturas();
    for (dark, nome) in [(false, "conflito-claro.png"), (true, "conflito-escuro.png")] {
        tela_do_aviso(dark, &dir.join(nome));
    }
}
