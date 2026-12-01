//! Pendência A32 (decisão B3): o ponto de "não salvo" na aba e na barra de status, e o aviso de
//! falha de gravação com o caminho do arquivo e o botão "Tentar de novo". Tudo roda no harness do
//! `egui_kittest`, sem janela e sem mexer no mouse ou no teclado reais.
//!
//! Capturas (ignorado no `cargo test`):
//! `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian a32_capturas -- --ignored`

use super::*;
use egui_kittest::kittest::NodeT;

const PONTO_DA_ABA: &str = "Aba com mudanças não gravadas";
const PONTO_DA_BARRA: &str = "Nota com mudanças não gravadas";
const TENTAR: &str = "Tentar de novo";

/// Torna o arquivo da nota impossível de gravar. No Linux a gravação atômica (temporário +
/// rename) troca até um arquivo somente leitura, porque quem decide o rename é a pasta; por isso a
/// pasta também é travada.
fn somente_leitura(path: &Path, sim: bool) {
    let mut permissions = std::fs::metadata(path).expect("metadados").permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(sim);
    std::fs::set_permissions(path, permissions).expect("permissão do arquivo");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir = path.parent().expect("pasta da nota");
        let mut dir_permissions = std::fs::metadata(dir)
            .expect("metadados da pasta")
            .permissions();
        dir_permissions.set_mode(if sim { 0o555 } else { 0o755 });
        std::fs::set_permissions(dir, dir_permissions).expect("permissão da pasta");
    }
}

fn nota_em_edicao() -> Session {
    let mut session = Session::open();
    session.open_note("Second");
    session.command("Source editing");
    session.key(CTRL, egui::Key::End);
    session
}

fn suja(session: &Session) -> bool {
    session.app().tabs[session.app().active].document.dirty()
}

#[test]
fn a32_o_ponto_aparece_na_aba_e_na_barra_depois_de_digitar_e_some_depois_de_gravar() {
    let mut session = nota_em_edicao();
    // Sem o salvamento automático a nota fica suja até o Ctrl+S: o teste não corre contra o relógio.
    session.app_mut().autosave_enabled = false;
    assert!(
        !session.has_label(PONTO_DA_ABA) && !session.has_label(PONTO_DA_BARRA),
        "nota limpa: nenhum ponto"
    );
    session.type_text(" mudança");
    assert!(suja(&session));
    assert!(session.has_label(PONTO_DA_ABA), "ponto na aba");
    assert!(
        session.has_label(PONTO_DA_BARRA),
        "ponto na barra de status"
    );
    session.key(CTRL, egui::Key::S);
    assert!(!suja(&session), "o Ctrl+S gravou");
    assert!(!session.has_label(PONTO_DA_ABA), "o ponto da aba sumiu");
    assert!(!session.has_label(PONTO_DA_BARRA), "o ponto da barra sumiu");
}

#[test]
fn a32_com_o_salvamento_automatico_o_ponto_some_quando_o_arquivo_e_gravado() {
    let mut session = nota_em_edicao();
    session.type_text(" mudança");
    // O salvamento automático espera 600 ms: nos primeiros quadros a nota está suja e o ponto
    // aparece. (Numa máquina lenta a gravação pode chegar antes; então não há o que conferir.)
    if suja(&session) {
        assert!(session.has_label(PONTO_DA_ABA), "ponto na aba");
        assert!(session.has_label(PONTO_DA_BARRA), "ponto na barra");
    }
    session.wait_for(|app| !app.tabs[app.active].document.dirty());
    session.settle();
    assert!(!session.has_label(PONTO_DA_ABA));
    assert!(!session.has_label(PONTO_DA_BARRA));
}

#[test]
fn a32_falha_ao_gravar_mostra_o_caminho_e_tentar_de_novo_grava_e_fecha_o_aviso() {
    let mut session = nota_em_edicao();
    let arquivo = session.path("Second.md");
    somente_leitura(&arquivo, true);
    session.type_text(" mudança");
    session.key(CTRL, egui::Key::S);
    session.wait_for(|app| app.error.is_some());
    session.settle();
    assert!(
        session
            .harness
            .query_all_by_label_contains("Second.md")
            .next()
            .is_some(),
        "o aviso diz o caminho do arquivo"
    );
    assert!(session.has_label(TENTAR), "o aviso oferece tentar de novo");
    assert!(suja(&session), "nada foi gravado ainda");

    // Ainda sem permissão: tentar de novo falha, o aviso e o botão continuam.
    session.harness.get_by_label(TENTAR).click();
    session.settle();
    assert!(session.app().error.is_some());
    assert!(session.has_label(TENTAR));

    // Com a permissão de volta, o botão grava e o aviso some.
    somente_leitura(&arquivo, false);
    session.harness.get_by_label(TENTAR).click();
    session.settle();
    assert!(!suja(&session), "tentar de novo gravou");
    assert!(session.app().error.is_none(), "o aviso sumiu");
    assert!(!session.has_label(TENTAR));
    let gravado = std::fs::read_to_string(&arquivo).expect("a nota");
    assert!(gravado.ends_with(" mudança"), "o disco tem o texto novo");
}

#[test]
fn a32_o_ponto_fica_depois_da_falha_e_o_botao_so_vale_para_nota_suja() {
    let mut session = nota_em_edicao();
    let arquivo = session.path("Second.md");
    somente_leitura(&arquivo, true);
    session.type_text(" mudança");
    session.key(CTRL, egui::Key::S);
    session.wait_for(|app| app.error.is_some());
    session.settle();
    assert!(session.has_label(PONTO_DA_ABA));
    assert!(session.has_label(PONTO_DA_BARRA));
    // Desfazer o texto deixa a nota igual ao disco: nada mais a gravar, nenhum ponto.
    somente_leitura(&arquivo, false);
    for _ in 0..20 {
        if !suja(&session) {
            break;
        }
        session.key(CTRL, egui::Key::Z);
    }
    assert!(!suja(&session));
    assert!(!session.has_label(PONTO_DA_ABA));
    let botoes = session
        .harness
        .query_all_by_label(TENTAR)
        .filter(|node| !node.accesskit_node().is_disabled())
        .count();
    assert_eq!(botoes, 0, "sem o que gravar, o botão não é oferecido");
}

#[test]
#[ignore = "gera as capturas da A32; precisa de RUSTIDIAN_PRINTS_DIR"]
fn a32_capturas() {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    );
    std::fs::create_dir_all(&dir).expect("pasta das capturas");
    let tirar = |session: &mut Session, nome: &str| {
        session.settle();
        // Duas renderizações: a primeira põe no atlas as letras que acabaram de aparecer.
        let _ = session.harness.render();
        session.settle();
        let image = session.harness.render().expect("renderização com wgpu");
        image.save(dir.join(nome)).expect("gravar o PNG");
    };
    // 1. Mudança ainda não gravada (sem o salvamento automático, para o quadro ficar parado).
    let mut session = nota_em_edicao();
    session.app_mut().autosave_enabled = false;
    session.type_text(" Mais uma linha ainda não gravada.");
    tirar(&mut session, "1-nao-salvo.png");
    // 2. Gravada: o ponto some.
    session.key(CTRL, egui::Key::S);
    tirar(&mut session, "2-salvo.png");
    // 3. Falha ao gravar: o caminho e o botão.
    let mut session = nota_em_edicao();
    let arquivo = session.path("Second.md");
    somente_leitura(&arquivo, true);
    session.type_text(" Mais uma linha ainda não gravada.");
    session.key(CTRL, egui::Key::S);
    session.wait_for(|app| app.error.is_some());
    tirar(&mut session, "3-erro.png");
    // 4. A permissão volta e a nota é gravada: com "Tentar de novo" depois da correção, e com
    //    o Ctrl+S antes dela (que ainda não tinha o botão).
    somente_leitura(&arquivo, false);
    if session.has_label(TENTAR) {
        session.harness.get_by_label(TENTAR).click();
    } else {
        session.key(CTRL, egui::Key::S);
    }
    tirar(&mut session, "4-depois-de-tentar.png");
}
