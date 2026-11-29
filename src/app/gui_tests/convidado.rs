//! Arquivo de fora do cofre aberto como aba "convidado": a aba continua salvável depois que o
//! cofre é reindexado (comando "Refresh vault", ou a releitura de fundo do vigia de pastas).

use super::*;

const GUEST: &str = "# Convidado\n\nTexto de fora do cofre.\n";

/// Espera a releitura que o app faz logo depois de abrir o cofre (vigia de pastas): ela também
/// recria o `Vault`, e o teste quer provocar a reindexação sozinho.
fn settled_session() -> Session {
    let mut session = Session::open();
    session.wait_for(|app| {
        app.loading.is_none() && app.refresh_due.is_none() && !app.refresh_required
    });
    session
}

/// Uma pasta fora do cofre com um arquivo Markdown; devolve o caminho já canonicalizado.
fn guest_file(folder: &tempfile::TempDir) -> PathBuf {
    let path = folder.path().join("Convidado.md");
    std::fs::write(&path, GUEST).expect("arquivo de fora do cofre");
    path.canonicalize().expect("caminho canônico")
}

/// Ctrl+S e os bytes que ficaram no disco no arquivo `path`.
fn save_and_read(session: &mut Session, path: &Path) -> String {
    session.key(CTRL, egui::Key::S);
    String::from_utf8(std::fs::read(path).expect("arquivo do convidado")).expect("UTF-8")
}

/// Cria uma nota nova no cofre (para provar que o cofre foi relido) e reindexa pelo comando.
fn refresh_vault(session: &mut Session, extra: &str) {
    let before = session.app().vault.as_ref().expect("cofre").notes.len();
    std::fs::write(session.path(extra), "# Nova\n").expect("nota nova");
    session.command("Refresh vault");
    session.wait_for(|app| {
        app.loading.is_none()
            && app
                .vault
                .as_ref()
                .is_some_and(|vault| vault.notes.len() > before)
    });
    session.settle();
}

#[test]
fn convidado_continua_salvavel_depois_de_reindexar_o_cofre() {
    let outside = tempfile::tempdir().expect("pasta de fora");
    let file = guest_file(&outside);
    let mut session = settled_session();
    session.app_mut().open_guest_tab(&file);
    assert_eq!(
        session.app().tabs[session.app().active].document.path,
        file,
        "a aba do convidado está ativa"
    );
    session.command("Source editing");
    session.settle();
    session.key(CTRL, egui::Key::End);
    session.type_text("ANTES");
    let on_disk = save_and_read(&mut session, &file);
    assert_eq!(
        on_disk,
        format!("{GUEST}ANTES"),
        "o convidado salva antes da reindexação (aba: {:?}, erro: {:?})",
        session.active_text(),
        session.app().error
    );

    refresh_vault(&mut session, "Nova.md");
    session.wait_for(|app| app.loading.is_none() && app.refresh_due.is_none());

    assert!(
        session.app().vault.as_ref().expect("cofre").is_guest(&file),
        "o cofre recarregado ainda conhece o convidado"
    );
    // A paleta do "Refresh vault" fica com o foco: devolve o editor à aba como na primeira vez.
    session.command("Source editing");
    session.settle();
    session.key(CTRL, egui::Key::End);
    session.type_text("DEPOIS");
    let on_disk = save_and_read(&mut session, &file);
    assert_eq!(
        on_disk,
        format!("{GUEST}ANTESDEPOIS"),
        "o convidado salva depois da reindexação (aba: {:?}, erro: {:?})",
        session.active_text(),
        session.app().error
    );
    assert!(
        session.app().error.is_none(),
        "sem erro na tela: {:?}",
        session.app().error
    );
}

#[test]
fn convidado_com_aba_fechada_nao_fica_no_cofre_recarregado() {
    let outside = tempfile::tempdir().expect("pasta de fora");
    let file = guest_file(&outside);
    let mut session = settled_session();
    session.app_mut().open_guest_tab(&file);
    session.key(CTRL, egui::Key::W);
    assert!(
        !session
            .app()
            .tabs
            .iter()
            .any(|tab| tab.document.path == file),
        "a aba do convidado foi fechada"
    );
    refresh_vault(&mut session, "Nova.md");
    session.wait_for(|app| app.loading.is_none() && app.refresh_due.is_none());
    assert!(
        !session.app().vault.as_ref().expect("cofre").is_guest(&file),
        "convidado sem aba não precisa ficar"
    );
}
