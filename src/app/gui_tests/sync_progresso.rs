//! O andamento da sincronização na janela: a porcentagem na barra de status, em Configurações e
//! nos detalhes. O servidor é em memória e para depois de certo número de envios, então o app
//! fica de verdade no meio de um ciclo.

use super::prints_readme::{gravar, vestir};
use super::*;
use nota_cripto::ChaveCofre;
use nota_sync::memoria::Chamada;
use nota_sync::{Opcoes, RemotoMemoria};
use rustidian::sync::gate::SaveGate;
use rustidian::sync::runner::{SyncRunner, Timing};
use rustidian::sync::status::Phase;
use std::sync::{Condvar, Mutex};

/// Quantos envios o servidor aceita antes de segurar o próximo.
#[derive(Default)]
struct Comporta {
    livres: Mutex<usize>,
    abriu: Condvar,
}

impl Comporta {
    fn passar(&self) {
        let mut livres = self.livres.lock().unwrap();
        while *livres == 0 {
            livres = self.abriu.wait(livres).unwrap();
        }
        *livres -= 1;
    }

    fn abrir(&self, mais: usize) {
        *self.livres.lock().unwrap() += mais;
        self.abriu.notify_all();
    }
}

struct Cenario {
    session: Session,
    comporta: Arc<Comporta>,
    _estado: tempfile::TempDir,
}

/// O app com 11 notas (as três de sempre e mais 8) e a sincronização parada no 4º envio.
fn no_meio_do_envio() -> Cenario {
    let nomes: Vec<String> = (1..=8).map(|i| format!("Projetos/Nota {i}.md")).collect();
    let notas: Vec<(&str, &[u8])> = nomes
        .iter()
        .map(|nome| (nome.as_str(), "# Nota\n\nTexto.\n".as_bytes()))
        .collect();
    let mut session = Session::open_with(&notas);
    let estado = tempfile::tempdir().unwrap();
    let comporta = Arc::new(Comporta::default());
    comporta.abrir(3);
    let porta = Arc::clone(&comporta);
    let remoto = RemotoMemoria::novo().com_gancho(move |chamada| {
        if matches!(chamada, Chamada::EnviarBlob) {
            porta.passar();
        }
    });
    let ctx = session.harness.ctx.clone();
    let runner = SyncRunner::start(
        Opcoes {
            cofre: session.folder.path().to_path_buf(),
            estado: estado.path().join("sync.redb"),
            aparelho: "pc".into(),
        },
        ChaveCofre::nova(),
        remoto,
        Arc::new(SaveGate::default()),
        Timing {
            interval: Duration::from_secs(3600),
            ..Timing::default()
        },
        move || ctx.request_repaint(),
    );
    session.app_mut().sync.use_runner(runner);
    session.wait_for(|app| app.sync.status().progress.enviados == 3);
    Cenario {
        session,
        comporta,
        _estado: estado,
    }
}

#[test]
fn a_porcentagem_aparece_na_barra_nas_configuracoes_e_nos_detalhes() {
    let mut c = no_meio_do_envio();
    c.session.settle();
    assert!(c.session.has_label("Sincronizando 27%"), "barra de status");

    c.session.app_mut().sync.show_details();
    c.session.settle();
    assert!(c.session.has_label("27%"));
    assert!(c.session.has_label("Enviando notas: 3 de 11"));
    assert!(c.session.has_label("8 passos restantes"));

    c.comporta.abrir(100);
    c.session
        .wait_for(|app| app.sync.status().phase == Phase::Synced);
    c.session.settle();
    assert!(c.session.has_label("11 arquivos conferidos"));
    assert!(c.session.has_label("11 enviadas, 0 recebidas"));
    assert!(!c.session.has_label("Enviando notas"));
}

#[test]
fn as_configuracoes_mostram_o_andamento() {
    let mut c = no_meio_do_envio();
    c.session.app_mut().settings_page = settings_ui::Page::Sync;
    c.session.app_mut().ask(Dialog::Settings);
    c.session.settle();
    assert!(c.session.has_label("Sincronizar agora"));
    assert!(c.session.has_label("Enviando notas: 3 de 11"));
    c.comporta.abrir(100);
}

#[test]
#[ignore = "grava PNGs: RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian prints_readme -- --ignored"]
fn prints_readme_sync_progresso() {
    for escuro in [false, true] {
        let tema = if escuro { "escuro" } else { "claro" };
        let mut c = no_meio_do_envio();
        let paleta = c.session.app().palette;
        vestir(&mut c.session, paleta, escuro);
        c.session.app_mut().sync.show_details();
        gravar(&mut c.session, &format!("sync-detalhes-{tema}.png"));

        let mut c2 = no_meio_do_envio();
        vestir(&mut c2.session, paleta, escuro);
        c2.session.app_mut().settings_page = settings_ui::Page::Sync;
        c2.session.app_mut().ask(Dialog::Settings);
        gravar(&mut c2.session, &format!("sync-config-{tema}.png"));

        c.comporta.abrir(100);
        c.session
            .wait_for(|app| app.sync.status().phase == Phase::Synced);
        gravar(&mut c.session, &format!("sync-pronto-{tema}.png"));
        c2.comporta.abrir(100);
    }
}
