//! O atalho global da captura rápida no Windows: `RegisterHotKey` numa thread própria, com uma
//! janela só de mensagens e um laço de `GetMessageW`. Quando o Windows entrega o `WM_HOTKEY`, a
//! thread chama o aviso que quem registrou deu (a interface manda um item pelo canal e acorda o
//! egui com `request_repaint`). Só usa o `windows-sys` que o projeto já tem, sem crate novo.
//! Fora do Windows não faz nada: `register` dá um `Hotkey` sem efeito.
use crate::quick_capture::Shortcut;

/// Por que o atalho não foi registrado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegisterError {
    /// Outro programa já usa esta combinação (`ERROR_HOTKEY_ALREADY_REGISTERED`).
    InUse,
    /// Qualquer outra falha do sistema, com o que ele disse.
    Failed(String),
}

/// O atalho registrado. Soltar o valor libera o atalho (`UnregisterHotKey`) e encerra a thread.
pub struct Hotkey {
    #[cfg(windows)]
    thread: u32,
    #[cfg(windows)]
    join: Option<std::thread::JoinHandle<()>>,
}

/// O identificador do atalho dentro da janela de mensagens.
#[cfg(windows)]
const HOTKEY_ID: i32 = 0x5254;

/// Registra `shortcut` e volta quando o sistema já respondeu: `Err(InUse)` se outro programa o
/// tem. `on_press` roda na thread das mensagens, a cada aperto; tem de ser rápido.
#[cfg(windows)]
pub fn register(
    shortcut: &Shortcut,
    on_press: impl Fn() + Send + 'static,
) -> Result<Hotkey, RegisterError> {
    let (modifiers, key) = (shortcut.modifier_mask(), shortcut.virtual_key());
    let (reply, answer) = std::sync::mpsc::channel();
    let join = std::thread::Builder::new()
        .name("captura-rapida".into())
        .spawn(move || listen(modifiers, key, reply, on_press))
        .map_err(|error| RegisterError::Failed(error.to_string()))?;
    match answer.recv() {
        Ok(Ok(thread)) => Ok(Hotkey {
            thread,
            join: Some(join),
        }),
        Ok(Err(error)) => {
            let _ = join.join();
            Err(error)
        }
        Err(_) => {
            let _ = join.join();
            Err(RegisterError::Failed("a thread do atalho terminou".into()))
        }
    }
}

#[cfg(not(windows))]
pub fn register(
    _shortcut: &Shortcut,
    _on_press: impl Fn() + Send + 'static,
) -> Result<Hotkey, RegisterError> {
    Ok(Hotkey {})
}

#[cfg(windows)]
impl Drop for Hotkey {
    fn drop(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
        // SAFETY: só posta uma mensagem na fila da thread que `listen` criou; se ela já saiu, a
        // chamada falha e nada acontece.
        unsafe {
            PostThreadMessageW(self.thread, WM_QUIT, 0, 0);
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

#[cfg(windows)]
impl Hotkey {
    /// Só para o teste: faz o que o Windows faz ao apertar o atalho, sem apertar tecla nenhuma.
    #[cfg(test)]
    fn press(&self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_HOTKEY};
        // SAFETY: igual ao `Drop`: uma mensagem na fila da thread do atalho.
        unsafe {
            PostThreadMessageW(self.thread, WM_HOTKEY, HOTKEY_ID as usize, 0);
        }
    }
}

/// A thread do atalho: cria a janela de mensagens, registra, avisa o resultado e atende as
/// mensagens até o `WM_QUIT`.
#[cfg(windows)]
fn listen(
    modifiers: u32,
    key: u32,
    reply: std::sync::mpsc::Sender<Result<u32, RegisterError>>,
    on_press: impl Fn(),
) {
    use std::{mem, ptr};
    use windows_sys::Win32::{
        Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, GetLastError},
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{
            Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey},
            WindowsAndMessaging::{
                ASFW_ANY, AllowSetForegroundWindow, CreateWindowExW, DestroyWindow,
                DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG, TranslateMessage, WM_HOTKEY,
            },
        },
    };
    // SAFETY: chamadas diretas da API do Windows, todas nesta thread: a janela de mensagens e o
    // atalho nascem aqui e são desfeitos aqui, antes de a thread acabar.
    unsafe {
        // "STATIC" é uma classe que o sistema já registra: não precisa de procedimento de janela.
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            GetModuleHandleW(ptr::null()),
            ptr::null(),
        );
        if window.is_null() {
            let _ = reply.send(Err(RegisterError::Failed(format!(
                "janela de mensagens: erro {}",
                GetLastError()
            ))));
            return;
        }
        if RegisterHotKey(window, HOTKEY_ID, modifiers | MOD_NOREPEAT, key) == 0 {
            let code = GetLastError();
            DestroyWindow(window);
            let _ = reply.send(Err(if code == ERROR_HOTKEY_ALREADY_REGISTERED {
                RegisterError::InUse
            } else {
                RegisterError::Failed(format!("RegisterHotKey: erro {code}"))
            }));
            return;
        }
        let _ = reply.send(Ok(GetCurrentThreadId()));
        let mut message: MSG = mem::zeroed();
        while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            if message.message == WM_HOTKEY && message.wParam == HOTKEY_ID as usize {
                // O aperto do atalho dá ao programa o direito de trazer uma janela à frente:
                // sem isto a janelinha da captura abriria atrás das outras.
                AllowSetForegroundWindow(ASFW_ANY);
                on_press();
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        UnregisterHotKey(window, HOTKEY_ID);
        DestroyWindow(window);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::quick_capture::DEFAULT_SHORTCUT;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    /// Prova com o Windows de verdade (por isso `#[ignore]`): registra o atalho, vê que um
    /// segundo registro da mesma combinação é recusado como "em uso", recebe um `WM_HOTKEY`
    /// (postado na thread, sem apertar tecla), e vê que soltar o `Hotkey` libera a combinação.
    /// Rode: `cargo test --lib quick_capture_win -- --ignored --nocapture`.
    #[test]
    #[ignore = "registra um atalho global de verdade no Windows"]
    fn registra_recebe_e_libera_o_atalho_de_verdade() {
        let shortcut = Shortcut::parse(DEFAULT_SHORTCUT).unwrap();
        let presses = Arc::new(AtomicUsize::new(0));
        let counter = presses.clone();
        let hotkey = register(&shortcut, move || {
            counter.fetch_add(1, Ordering::SeqCst);
        })
        .expect("o atalho padrão deveria estar livre");
        println!("registrado: {}", shortcut.text());

        match register(&shortcut, || {}) {
            Err(RegisterError::InUse) => println!("segundo registro: recusado como em uso"),
            other => panic!("o segundo registro devia dar InUse, deu {:?}", other.err()),
        }

        hotkey.press();
        for _ in 0..100 {
            if presses.load(Ordering::SeqCst) > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(presses.load(Ordering::SeqCst), 1, "o WM_HOTKEY não chegou");
        println!("WM_HOTKEY recebido pelo laço de mensagens");

        drop(hotkey);
        let again = register(&shortcut, || {}).expect("soltar o Hotkey devia liberar a combinação");
        println!("depois de soltar: registrado de novo, a combinação foi liberada");
        drop(again);
    }
}
