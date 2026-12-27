//! Verificação adversarial da U27B G1. Cada teste descreve o que o usuário esperaria; um teste
//! vermelho aqui é um achado, não um erro do teste.

use super::canvas::{double_click, rect_of, state};
use super::*;
use crate::file_tree::cortar_no_meio;
use std::io::Write as _;
use std::sync::mpsc::{Sender, channel};
use std::thread::{JoinHandle, sleep};

/// Segura o portão de gravação numa thread à parte: o renomear renomeia o arquivo e para na
/// primeira gravação de links, sempre no mesmo ponto. O prazo evita travar a suíte se a própria
/// tela pedir o portão.
struct Portao {
    soltar: Option<Sender<()>>,
    fio: Option<JoinHandle<()>>,
}

impl Portao {
    fn segurar() -> Self {
        let (soltar, esperar) = channel::<()>();
        let (pronto, avisou) = channel::<()>();
        let fio = std::thread::spawn(move || {
            let _portao = rustidian::sync::gate::global().hold();
            let _ = pronto.send(());
            let _ = esperar.recv_timeout(Duration::from_secs(10));
        });
        avisou.recv().expect("o portão");
        Self {
            soltar: Some(soltar),
            fio: Some(fio),
        }
    }
}

impl Drop for Portao {
    fn drop(&mut self) {
        drop(self.soltar.take());
        if let Some(fio) = self.fio.take() {
            let _ = fio.join();
        }
    }
}

fn ler(session: &Session, nome: &str) -> String {
    std::fs::read_to_string(session.path(nome)).unwrap_or_else(|erro| format!("<{erro}>"))
}

/// Espera algo no disco sem passar quadros (o resultado da thread não é recebido nesse tempo).
#[track_caller]
fn esperar_disco(condicao: impl Fn() -> bool) {
    for _ in 0..1000 {
        if condicao() {
            return;
        }
        sleep(Duration::from_millis(10));
    }
    panic!("o disco não chegou ao estado esperado em 10 s");
}

fn pedir(session: &mut Session, de: &str, para: &str) -> bool {
    let app = session.app_mut();
    app.ask_file(Dialog::RenameNote, PathBuf::from(de));
    app.dialog_input = para.to_owned();
    let aceito = app.submit_dialog(Dialog::RenameNote);
    app.dialog = None;
    aceito
}

/// Pede o renomear com ele em segundo plano, sem passar quadros.
#[track_caller]
fn pedir_em_fundo(session: &mut Session, de: &str, para: &str) {
    session.app_mut().rename_wait = Duration::ZERO;
    assert!(pedir(session, de, para), "{:?}", session.app().error);
}

fn terminar(session: &mut Session) {
    session.wait_for(|app| !app.renaming());
    session.settle();
}

fn reabrir(session: &mut Session) {
    let root = session.app().vault.as_ref().expect("cofre").root.clone();
    session.app_mut().load_vault(&root);
    session.wait_for(|app| app.loading_root.is_none());
    session.settle();
}

fn ativa(session: &Session) -> PathBuf {
    let app = session.app();
    app.tabs[app.active].document.path.clone()
}

/// "Renomear" pelo diálogo, com o Enter de verdade: o foco volta para o editor da nota.
fn renomear_pelo_dialogo_e_parar_no_meio(session: &mut Session) -> Portao {
    session.app_mut().always_update_links = true;
    session.app_mut().rename_wait = Duration::ZERO;
    session
        .app_mut()
        .ask_file(Dialog::RenameNote, PathBuf::from("Second.md"));
    session.settle();
    session.app_mut().dialog_input = "Outra.md".to_owned();
    let portao = Portao::segurar();
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    let destino = session.path("Outra.md");
    esperar_disco(|| destino.is_file());
    session.settle();
    assert!(session.app().renaming(), "o trabalho ainda está no meio");
    assert!(session.app().rename_locked(Path::new("Home.md")));
    portao
}

// ---------------------------------------------------------------------------------------------
// Renomear em segundo plano: a promessa de "só leitura" e de não perder dado
// ---------------------------------------------------------------------------------------------

#[test]
fn a_aba_travada_nao_aceita_digitacao() {
    let mut session = Session::open();
    session.edit("Home", "Source editing");
    let portao = renomear_pelo_dialogo_e_parar_no_meio(&mut session);

    session.type_text("DIGITADO");
    let texto = session.active_text();
    drop(portao);
    terminar(&mut session);
    assert_eq!(texto, HOME, "a aba afetada deveria estar só para leitura");
}

#[test]
fn o_que_a_aba_aceitar_durante_o_renomear_chega_ao_disco_junto_com_o_link_novo() {
    let mut session = Session::open();
    session.edit("Home", "Source editing");
    let portao = renomear_pelo_dialogo_e_parar_no_meio(&mut session);

    session.type_text("DIGITADO");
    let aceitou = session.active_text().contains("DIGITADO");
    drop(portao);
    terminar(&mut session);
    session.wait_for(|app| {
        let tab = &app.tabs[app.active];
        !tab.document.dirty() || tab.autosave_failed || app.has_conflict(tab.id())
    });

    let disco = ler(&session, "Home.md");
    let app = session.app();
    let tab = &app.tabs[app.active];
    assert!(
        disco.contains("[[Outra]]") && (!aceitou || disco.contains("DIGITADO")),
        "aceitou={aceitou} conflito={} erro={:?}\ndisco: {disco:?}\naba: {:?}",
        app.has_conflict(tab.id()),
        app.error,
        tab.document.text,
    );
}

#[test]
fn adicionar_propriedade_nao_mexe_na_aba_travada() {
    let mut session = Session::open();
    session.edit("Home", "Source editing");
    let portao = renomear_pelo_dialogo_e_parar_no_meio(&mut session);

    session.key(CTRL, egui::Key::Semicolon);
    session.type_text("status");
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    let texto = session.active_text();
    drop(portao);
    terminar(&mut session);
    session.wait_for(|app| {
        let tab = &app.tabs[app.active];
        !tab.document.dirty() || tab.autosave_failed || app.has_conflict(tab.id())
    });
    let disco = ler(&session, "Home.md");
    let app = session.app();
    assert_eq!(
        texto,
        HOME,
        "Ctrl+; mudou uma aba só para leitura; depois: conflito={} erro={:?} disco={disco:?}",
        app.has_conflict(app.tabs[app.active].id()),
        app.error,
    );
}

/// Controle do teste de digitação: o editor tem o foco (o que se digita entra) e o renomear começa
/// sem diálogo, como pelo título na própria nota.
#[test]
fn o_editor_que_ja_tinha_o_foco_fica_so_leitura() {
    let mut session = Session::open();
    session.edit("Home", "Source editing");
    session.type_text("antes");
    session.key(CTRL, egui::Key::S);
    let antes = session.active_text();
    assert_eq!(antes, format!("{HOME}antes"), "o editor tem o foco");
    session.app_mut().always_update_links = true;
    session.app_mut().rename_wait = Duration::ZERO;
    let portao = Portao::segurar();
    assert!(
        session
            .app_mut()
            .start_rename(PathBuf::from("Second.md"), PathBuf::from("Outra.md"))
    );
    let destino = session.path("Outra.md");
    esperar_disco(|| destino.is_file());
    session.settle();
    assert!(session.app().rename_locked(Path::new("Home.md")));

    session.type_text("DIGITADO");
    let digitado = session.active_text();
    session.key(CTRL, egui::Key::L);
    let marcado = session.active_text();
    session.key(egui::Modifiers::ALT, egui::Key::ArrowUp);
    let movido = session.active_text();
    drop(portao);
    terminar(&mut session);
    assert_eq!(
        (digitado, marcado, movido),
        (antes.clone(), antes.clone(), antes),
        "digitar, Ctrl+L e Alt+seta numa aba só para leitura"
    );
}

#[test]
fn o_cartao_do_quadro_de_uma_nota_afetada_nao_perde_o_que_foi_digitado() {
    const QUADRO: &str = r##"{"nodes":[{"id":"h","type":"file","x":0,"y":0,"width":420,"height":260,"file":"Home.md"}],"edges":[]}"##;
    let mut session = Session::open_with(&[("Quadro.canvas", QUADRO.as_bytes())]);
    session.app_mut().open_note(Path::new("Quadro.canvas"));
    session.settle();
    session.app_mut().always_update_links = true;

    let portao = Portao::segurar();
    pedir_em_fundo(&mut session, "Second.md", "Outra");
    let destino = session.path("Outra.md");
    esperar_disco(|| destino.is_file());
    session.settle();
    assert!(session.app().renaming());

    let rect = rect_of(&session, "h");
    double_click(
        &mut session,
        egui::pos2(rect.center().x, rect.min.y + rect.height() * 0.6),
    );
    let editando = state(&session).editing_note() == Some("h");
    session.type_text("DIGITADO");
    let aceitou = session
        .app()
        .card_tabs
        .iter()
        .any(|tab| tab.document.text.contains("DIGITADO"));
    drop(portao);
    terminar(&mut session);
    session.wait_for(|app| {
        app.card_tabs
            .iter()
            .all(|tab| !tab.document.dirty() || tab.autosave_failed)
    });
    session.settle();

    let disco = ler(&session, "Home.md");
    assert!(
        disco.contains("[[Outra]]") && (!aceitou || disco.contains("DIGITADO")),
        "editando={editando} aceitou={aceitou} erro={:?}\ndisco: {disco:?}\ncartões: {:?}",
        session.app().error,
        session
            .app()
            .card_tabs
            .iter()
            .map(|tab| (
                tab.document.text.clone(),
                tab.document.dirty(),
                tab.autosave_failed
            ))
            .collect::<Vec<_>>(),
    );
}

#[test]
fn nota_criada_com_o_nome_antigo_durante_o_renomear_continua_sendo_ela() {
    let mut session = Session::open();
    session.open_note("Home");
    session.app_mut().always_update_links = true;
    pedir_em_fundo(&mut session, "Second.md", "Outra");
    let home = session.path("Home.md");
    esperar_disco(|| std::fs::read_to_string(&home).is_ok_and(|text| text.contains("[[Outra]]")));

    // O arquivo "Second.md" já não existe: criar uma nota com esse nome no meio do renomear é
    // recusado (nada é criado durante o renomear); no fim, funciona.
    assert!(
        session.app().renaming(),
        "o renomear ainda não foi recebido"
    );
    assert!(!session.app_mut().create_quick_note("Second", true));
    assert_eq!(
        session.app().error.as_deref(),
        Some("Aguarde: os links ainda estão sendo atualizados.")
    );
    assert!(!session.path("Second.md").exists(), "nada foi criado");
    terminar(&mut session);
    assert!(session.app_mut().create_quick_note("Second", true));
    session.settle();

    let app = session.app();
    let indice: Vec<_> = app
        .vault
        .as_ref()
        .expect("cofre")
        .notes
        .iter()
        .map(|note| note.path.clone())
        .collect();
    assert!(
        session.path("Second.md").is_file() && session.path("Outra.md").is_file(),
        "os dois arquivos no disco"
    );
    assert_eq!(
        (ativa(&session), indice),
        (
            PathBuf::from("Second.md"),
            ["Alpha.md", "Home.md", "Outra.md", "Second.md"]
                .map(PathBuf::from)
                .to_vec()
        ),
        "a aba da nota nova e o índice"
    );
}

#[test]
fn mudanca_por_fora_durante_o_trabalho_nao_e_sobrescrita() {
    let mut session = Session::open();
    session.app_mut().always_update_links = true;
    let portao = Portao::segurar();
    pedir_em_fundo(&mut session, "Second.md", "Outra");
    let destino = session.path("Outra.md");
    esperar_disco(|| destino.is_file());
    let de_fora = "# Home\n\nMudou por fora, ainda cita [[Second]].\n";
    std::fs::write(session.path("Home.md"), de_fora).unwrap();
    session.settle();
    drop(portao);
    terminar(&mut session);

    assert_eq!(ler(&session, "Home.md"), de_fora);
    assert!(
        session
            .app()
            .error
            .as_deref()
            .is_some_and(|error| error.contains("revisão")),
        "{:?}",
        session.app().error
    );
    session.wait_for(|app| {
        app.vault
            .as_ref()
            .and_then(|vault| vault.note(Path::new("Home.md")))
            .is_some_and(|note| note.text == de_fora)
    });
}

#[test]
fn trocar_de_cofre_logo_depois_de_renomear_grava_tudo() {
    let mut session = Session::open();
    session.app_mut().always_update_links = true;
    pedir_em_fundo(&mut session, "Second.md", "Outra");
    reabrir(&mut session);
    assert!(!session.app().renaming());
    assert_eq!(
        ler(&session, "Home.md"),
        HOME.replace("[[Second]]", "[[Outra]]")
    );
    assert!(session.path("Outra.md").is_file());
}

#[test]
fn fechar_o_app_logo_depois_de_renomear_grava_tudo() {
    let mut session = Session::open();
    session.app_mut().always_update_links = true;
    pedir_em_fundo(&mut session, "Second.md", "Outra");
    let ctx = session.app().ctx.clone();
    session.app_mut().on_close_request(&ctx);
    assert!(!session.app().renaming());
    assert_eq!(
        ler(&session, "Home.md"),
        HOME.replace("[[Second]]", "[[Outra]]")
    );
}

#[test]
fn fechar_a_aba_durante_o_renomear_e_reabrir_traz_o_nome_novo() {
    let mut session = Session::open();
    session.open_note("Second");
    session.app_mut().always_update_links = true;
    pedir_em_fundo(&mut session, "Second.md", "Outra");
    let index = session.app().active;
    session.app_mut().request_close_tab(index);
    terminar(&mut session);
    session.app_mut().undo_close_tab();
    session.settle();
    assert_eq!(ativa(&session), PathBuf::from("Outra.md"));
    assert_eq!(session.active_text(), SECOND);
}

#[test]
fn mover_e_apagar_sao_recusados_no_meio() {
    let mut session = Session::open();
    session.app_mut().always_update_links = true;
    pedir_em_fundo(&mut session, "Second.md", "Outra");
    let ctx = session.app().ctx.clone();
    let alpha = [PathBuf::from("Alpha.md")];
    let app = session.app_mut();
    app.move_file(&alpha[0], Path::new("Destino"), true);
    app.move_entries(&alpha, Path::new("Destino"), true);
    app.trash_entries(&ctx, &alpha);
    app.ask_file(Dialog::TrashNote, alpha[0].clone());
    assert!(app.dialog.is_none());
    assert!(!pedir(&mut session, "Alpha.md", "Beta"));
    terminar(&mut session);
    assert_eq!(ler(&session, "Alpha.md"), ALPHA);
    assert!(!session.path("Destino").exists());
    assert!(!session.path("Beta.md").exists());
}

#[test]
fn renomear_para_um_nome_que_existe_nao_mexe_em_nada() {
    let mut session = Session::open();
    session.app_mut().always_update_links = true;
    assert!(!pedir(&mut session, "Second.md", "Alpha"));
    assert!(!session.app().renaming());
    assert_eq!(ler(&session, "Second.md"), SECOND);
    assert_eq!(ler(&session, "Alpha.md"), ALPHA);
    assert_eq!(ler(&session, "Home.md"), HOME);
}

#[test]
fn renomear_so_a_caixa_da_letra_atualiza_o_link_e_o_indice() {
    let mut session = Session::open();
    session.open_note("Second");
    session.app_mut().always_update_links = true;
    pedir_em_fundo(&mut session, "Second.md", "second");
    terminar(&mut session);
    assert!(session.path("second.md").is_file());
    assert_eq!(
        ler(&session, "Home.md"),
        HOME.replace("[[Second]]", "[[second]]")
    );
    assert_eq!(ativa(&session), PathBuf::from("second.md"));
    let vault = session.app().vault.as_ref().expect("cofre");
    assert!(vault.note(Path::new("second.md")).is_some());
    assert!(vault.note(Path::new("Second.md")).is_none());
}

#[test]
fn notas_que_se_apontam_e_link_em_codigo() {
    let home = "# Home\n\n[[Second]]\n\n```\n[[Second]]\n```\n\n`[[Second]]`\n";
    let second = "# Second\n\n[[Home]] e [[Second]].\n";
    let mut session = Session::open();
    std::fs::write(session.path("Home.md"), home).unwrap();
    std::fs::write(session.path("Second.md"), second).unwrap();
    reabrir(&mut session);
    session.app_mut().always_update_links = true;
    pedir_em_fundo(&mut session, "Second.md", "Outra");
    terminar(&mut session);

    let novo_home = "# Home\n\n[[Outra]]\n\n```\n[[Second]]\n```\n\n`[[Second]]`\n";
    let novo_second = "# Second\n\n[[Home]] e [[Outra]].\n";
    assert_eq!(ler(&session, "Home.md"), novo_home);
    assert_eq!(ler(&session, "Outra.md"), novo_second);
    let vault = session.app().vault.as_ref().expect("cofre");
    let indice = |nome: &str| vault.note(Path::new(nome)).map(|note| note.text.clone());
    assert_eq!(indice("Home.md").as_deref(), Some(novo_home));
    assert_eq!(indice("Outra.md").as_deref(), Some(novo_second));
    assert_eq!(indice("Second.md"), None);
}

#[test]
fn a_edicao_pendente_vai_ao_disco_antes_do_renomear() {
    let mut session = Session::open();
    session.app_mut().autosave_enabled = false;
    session.edit("Home", "Source editing");
    session.type_text("PENDENTE");
    session.app_mut().always_update_links = true;
    pedir_em_fundo(&mut session, "Second.md", "Outra");
    terminar(&mut session);
    let esperado = format!("{}PENDENTE", HOME.replace("[[Second]]", "[[Outra]]"));
    assert_eq!(ler(&session, "Home.md"), esperado);
    assert_eq!(session.active_text(), esperado);
}

#[test]
fn edicao_pendente_em_conflito_barra_o_renomear() {
    let mut session = Session::open();
    session.app_mut().autosave_enabled = false;
    session.edit("Home", "Source editing");
    session.type_text("PENDENTE");
    std::fs::write(session.path("Home.md"), "de fora [[Second]]\n").unwrap();
    session.app_mut().always_update_links = true;
    assert!(!pedir(&mut session, "Second.md", "Outra"));
    assert!(!session.app().renaming());
    assert_eq!(ler(&session, "Second.md"), SECOND);
    assert_eq!(ler(&session, "Home.md"), "de fora [[Second]]\n");
    assert_eq!(session.active_text(), format!("{HOME}PENDENTE"));
}

#[test]
fn renomear_pasta_em_segundo_plano_leva_abas_e_links() {
    let mut session =
        Session::open_with(&[("Pasta/Dois.md", b"dois\n"), ("Um.md", b"[[Pasta/Dois]]\n")]);
    session.open_note("Dois");
    session.app_mut().always_update_links = true;
    pedir_em_fundo(&mut session, "Pasta", "Nova");
    terminar(&mut session);
    assert_eq!(ativa(&session), PathBuf::from("Nova/Dois.md"));
    assert_eq!(ler(&session, "Um.md"), "[[Nova/Dois]]\n");
    let vault = session.app().vault.as_ref().expect("cofre");
    assert!(vault.note(Path::new("Nova/Dois.md")).is_some());
    assert!(vault.folders.contains(&PathBuf::from("Nova")));
    assert!(!vault.folders.contains(&PathBuf::from("Pasta")));
}

/// Régua do plano: num cofre de 2000 notas nenhum quadro trava por mais de 50 ms. O CI compila
/// sem otimização, então o teste só reprova acima de 250 ms além do quadro parado; os números
/// saem no log.
#[test]
fn renomear_em_cofre_de_2000_notas_nao_trava_a_tela() {
    let arquivos: Vec<(String, Vec<u8>)> = (0..2000)
        .map(|n| {
            (
                format!("n{n:04}.md"),
                format!("Ver [[Second]], nota {n}.\n").into_bytes(),
            )
        })
        .collect();
    let refs: Vec<(&str, &[u8])> = arquivos
        .iter()
        .map(|(nome, bytes)| (nome.as_str(), bytes.as_slice()))
        .collect();
    let mut session = Session::open_with(&refs);
    session.settle();
    session.app_mut().always_update_links = true;

    let quadro = |session: &mut Session| {
        let inicio = Instant::now();
        session.harness.step();
        inicio.elapsed()
    };
    let mut parado = Duration::ZERO;
    for _ in 0..20 {
        parado = parado.max(quadro(&mut session));
    }

    session.app_mut().rename_wait = Duration::from_millis(15);
    let inicio = Instant::now();
    assert!(
        pedir(&mut session, "Second.md", "Outra"),
        "{:?}",
        session.app().error
    );
    let pedido = inicio.elapsed();
    let mut pior = Duration::ZERO;
    let mut quadros = 0;
    while session.app().renaming() {
        pior = pior.max(quadro(&mut session));
        quadros += 1;
        assert!(quadros < 20_000, "o renomear não terminou");
        sleep(Duration::from_millis(5));
    }
    for _ in 0..200 {
        pior = pior.max(quadro(&mut session));
        sleep(Duration::from_millis(5));
    }
    let numeros = format!(
        "U27B G1 2000 notas: quadro parado {parado:?}, pedido {pedido:?}, pior quadro {pior:?}, {quadros} quadros até terminar"
    );
    let _ = writeln!(std::io::stderr(), "{numeros}");
    assert_eq!(ler(&session, "n1999.md"), "Ver [[Outra]], nota 1999.\n");
    let limite = parado + Duration::from_millis(250);
    assert!(pedido < limite && pior < limite, "{numeros}");
}

// ---------------------------------------------------------------------------------------------
// Nota de abertura
// ---------------------------------------------------------------------------------------------

#[test]
fn a_nota_de_abertura_acompanha_o_renomear() {
    let mut session = Session::open();
    session.app_mut().always_update_links = true;
    session.app_mut().editor_preferences.startup_note = Some("Second".to_owned());
    assert!(pedir(&mut session, "Second.md", "Outra"));
    session.settle();
    session.open_note("Alpha");
    session.app_mut().error = None;
    reabrir(&mut session);
    assert_eq!(
        (ativa(&session), session.app().error.clone()),
        (PathBuf::from("Outra.md"), None),
        "preferência: {:?}",
        session.app().editor_preferences.startup_note
    );
}

#[test]
fn nota_de_abertura_com_caminho_estranho_avisa_e_mantem_a_sessao() {
    let fora = tempfile::tempdir().unwrap();
    std::fs::write(fora.path().join("Fora.md"), "fora\n").unwrap();
    let absoluto = fora.path().join("Fora.md").display().to_string();
    let mut session = Session::open_with(&[("Pasta/Dentro.md", b"dentro\n")]);
    session.open_note("Alpha");
    for caminho in ["../Fora", absoluto.as_str(), "Pasta", "Pasta/", ".", ".."] {
        session.app_mut().editor_preferences.startup_note = Some(caminho.to_owned());
        session.app_mut().error = None;
        reabrir(&mut session);
        assert_eq!(ativa(&session), PathBuf::from("Alpha.md"), "{caminho}");
        assert!(
            session
                .app()
                .error
                .as_deref()
                .is_some_and(|error| error.contains("não foi encontrada")),
            "{caminho}: {:?}",
            session.app().error
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Nome cortado no meio
// ---------------------------------------------------------------------------------------------

#[test]
fn o_corte_no_meio_respeita_o_limite_com_emoji_e_limites_minimos() {
    let nomes = [
        "",
        "a",
        "ab",
        "👨‍👩‍👧‍👦 família 👨‍👩‍👧‍👦 reunida 👨‍👩‍👧‍👦.md",
        "sem extensao nenhuma num nome bem comprido",
        "1234567890123456789012345678901234567890",
        "....................",
        "Ata 2026-12-27 14.30.05 (2).png",
    ];
    for nome in nomes {
        for max in 0..45 {
            let curto = cortar_no_meio(nome, max);
            let total = nome.chars().count();
            if total <= max {
                assert_eq!(curto, nome);
            } else if nome.contains('\u{200d}') {
                // Um emoji composto não é partido: pode sobrar lugar, e o limite é o teto.
                assert!(curto.chars().count() <= max.max(1), "{max} {curto:?}");
                let (comeco, fim) = curto.split_once('…').expect("cortado");
                assert!(
                    !comeco.ends_with('\u{200d}') && !fim.starts_with('\u{200d}'),
                    "{curto:?}"
                );
                let depois = nome.chars().nth(comeco.chars().count());
                assert_ne!(depois, Some('\u{200d}'), "{curto:?}");
            } else {
                assert_eq!(
                    curto.chars().count(),
                    max.max(1),
                    "{nome:?} {max} {curto:?}"
                );
                assert!(curto.contains('…'), "{nome:?} {max} {curto:?}");
                if max >= 3 {
                    assert_eq!(curto.chars().next(), nome.chars().next(), "{curto:?}");
                    assert_eq!(curto.chars().last(), nome.chars().last(), "{curto:?}");
                }
            }
        }
    }
}

#[test]
fn o_corte_no_meio_nao_separa_o_acento_da_letra() {
    // Nome em NFD, como chega de um cofre sincronizado de um Mac: letra + acento combinante.
    let nome = "a\u{301}".repeat(20);
    let combinante = |c: char| ('\u{300}'..='\u{36f}').contains(&c);
    let mut quebrados = Vec::new();
    for max in 3..30 {
        let curto = cortar_no_meio(&nome, max);
        let (comeco, fim) = curto.split_once('…').expect("cortado");
        let depois_do_comeco = nome.chars().nth(comeco.chars().count());
        if fim.starts_with(combinante) || depois_do_comeco.is_some_and(combinante) {
            quebrados.push(max);
        }
    }
    assert!(
        quebrados.is_empty(),
        "letra sem acento nos limites {quebrados:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// Títulos e tabela
// ---------------------------------------------------------------------------------------------

#[test]
fn titulos_ignoram_cerca_de_til_e_cabecalho_yaml_e_aceitam_crlf() {
    let texto = "---\r\n# comentario\r\na: 1\r\n---\r\n\r\n~~~\r\n# nao\r\n~~~\r\n\r\n    # nem este\r\n\r\n# Sim 🎈\r\n\r\ntexto\r\n\r\n> ## Citado\r\n";
    let posicao = |trecho: &str| texto[..texto.find(trecho).expect("trecho")].chars().count();
    assert_eq!(heading_near(texto, 0, true), Some(posicao("# Sim")));
    assert_eq!(
        heading_near(texto, posicao("# Sim"), true),
        Some(posicao("## Citado"))
    );
    assert_eq!(heading_near(texto, posicao("# Sim"), false), None);
    assert_eq!(
        heading_near(texto, texto.chars().count(), false),
        Some(posicao("## Citado"))
    );
    assert_eq!(heading_near("", 0, true), None);
    assert_eq!(heading_near("sem título", 99, false), None);
}

#[test]
fn seleciona_a_segunda_tabela_no_fim_do_arquivo_com_crlf_e_emoji() {
    let primeira = "| 🎈 | b |\r\n| - | - |\r\n| um | dois |";
    let segunda = "| ç | d |\r\n| - | - |\r\n| três 🎉 | quatro |";
    let nota = format!("Antes 🎈\r\n\r\n{primeira}\r\n\r\nMeio é\r\n\r\n{segunda}");
    let mut session = Session::open_with(&[("Tabela.md", nota.as_bytes())]);
    session.edit("Tabela", "Live preview");
    session.key(CTRL, egui::Key::Home);
    let celula = session
        .harness
        .query_all_by_value("quatro")
        .next()
        .expect("a segunda tabela desenhada")
        .rect()
        .center();
    session.harness.event(egui::Event::PointerMoved(celula));
    session.harness.step();
    for pressed in [true, false] {
        session.harness.event(egui::Event::PointerButton {
            pos: celula,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        session.harness.step();
    }
    session.settle();
    session.click_label("Selecionar tabela inteira");
    session.settle();

    let texto = session.active_text();
    let app = session.app();
    let range = app
        .editor
        .selected_chars(&app.tabs[app.active])
        .expect("uma seleção no editor da nota");
    let escolhido: String = texto
        .chars()
        .skip(range.start)
        .take(range.end - range.start)
        .collect();
    assert_eq!(escolhido, segunda);
    assert_eq!(texto, nota, "selecionar não muda a nota");
}
