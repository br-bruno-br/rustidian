//! SIGTERM, SIGINT e SIGHUP pedem para o serviço sair limpo (o systemd manda SIGTERM).
//!
//! O tratador só liga uma bandeira atômica (async-signal-safe); o laço do serviço olha a
//! bandeira a cada 200 ms. Usa o `signal` da libc, que o std já linka, como o `window.rs` do app:
//! sem crate novo. No Windows não há esses sinais: Ctrl+C (e Ctrl+Break) chegam por
//! `SetConsoleCtrlHandler`, que liga a mesma bandeira, e o serviço sai limpo igual (o serviço é de
//! Linux; ali só serve para teste e desenvolvimento).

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

#[cfg(windows)]
mod windows {
    use super::{Ordering, PEDIDO};
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler,
    };

    /// Roda numa thread do sistema: só uma escrita atômica. Devolver 1 diz que o evento foi
    /// tratado (o processo não morre na hora); o laço do serviço vê a bandeira e sai.
    unsafe extern "system" fn tratar(tipo: u32) -> i32 {
        if matches!(tipo, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
            PEDIDO.store(true, Ordering::Relaxed);
            1
        } else {
            0
        }
    }

    pub fn instalar() {
        // SAFETY: `tratar` tem a assinatura de um HandlerRoutine e só faz uma escrita atômica.
        unsafe {
            SetConsoleCtrlHandler(Some(tratar), 1);
        }
    }
}

/// Liga o tratamento dos sinais: SIGTERM, SIGINT e SIGHUP no Linux; Ctrl+C e Ctrl+Break no Windows.
pub fn instalar() {
    #[cfg(unix)]
    unix::instalar();
    #[cfg(windows)]
    windows::instalar();
}
