//! SIGTERM, SIGINT e SIGHUP pedem para o serviço sair limpo (o systemd manda SIGTERM).
//!
//! O tratador só liga uma bandeira atômica (async-signal-safe); o laço do serviço olha a
//! bandeira a cada 200 ms. Usa o `signal` da libc, que o std já linka, como o `window.rs` do app:
//! sem crate novo. No Windows não há esses sinais: Ctrl+C encerra o processo do jeito padrão,
//! sem a saída limpa (o serviço é de Linux; ali só serve para teste).

use std::sync::atomic::{AtomicBool, Ordering};

static PEDIDO: AtomicBool = AtomicBool::new(false);

/// A bandeira que os sinais ligam.
pub fn bandeira() -> &'static AtomicBool {
    &PEDIDO
}

pub fn recebido() -> bool {
    PEDIDO.load(Ordering::Relaxed)
}

#[cfg(unix)]
mod unix {
    use super::{Ordering, PEDIDO};

    unsafe extern "C" {
        /// `signal` da libc; o std já a linka.
        #[link_name = "signal"]
        fn definir(sinal: i32, tratador: usize) -> usize;
    }

    extern "C" fn tratar(_: i32) {
        // Só uma escrita atômica: segura dentro de um tratador de sinal.
        PEDIDO.store(true, Ordering::Relaxed);
    }

    pub fn instalar() {
        use rustix::process::Signal;
        let tratador = tratar as extern "C" fn(i32) as usize;
        for sinal in [Signal::TERM, Signal::INT, Signal::HUP] {
            // SAFETY: `tratar` só faz uma escrita atômica.
            unsafe {
                definir(sinal.as_raw(), tratador);
            }
        }
    }
}

/// Liga o tratamento dos sinais (no Linux; no Windows não faz nada).
pub fn instalar() {
    #[cfg(unix)]
    unix::instalar();
}
