//! O aviso das tarefas do dia no Windows: um balão de bandeja (`Shell_NotifyIconW` com
//! `NIIF_INFO`), que o Windows 10 e 11 mostram como notificação. Só usa o `windows-sys` que o
//! projeto já tem (mais features dele), sem crate novo. Fora do Windows não faz nada.

/// Mostra o aviso e volta na hora: o ícone da bandeja vive numa linha própria por alguns
/// segundos e é tirado ao fim. Falha em silêncio: um aviso que não saiu não pode derrubar o app.
#[cfg(windows)]
pub fn show(title: &str, body: &str) {
    let (title, body) = (title.to_owned(), body.to_owned());
    let _ = std::thread::Builder::new()
        .name("aviso-do-windows".into())
        .spawn(move || balloon(&title, &body));
}

#[cfg(not(windows))]
pub fn show(_title: &str, _body: &str) {}

/// O texto em UTF-16 que cabe num campo fixo do Windows, com o zero final.
#[cfg(windows)]
fn fill<const N: usize>(text: &str, field: &mut [u16; N]) {
    for (slot, unit) in field
        .iter_mut()
        .take(N - 1)
        .zip(text.encode_utf16().chain(std::iter::repeat(0)))
    {
        *slot = unit;
    }
}

#[cfg(windows)]
fn balloon(title: &str, body: &str) {
    use std::{mem, ptr, time::Duration};
    use windows_sys::Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_INFO, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, IDI_APPLICATION, LoadIconW, MSG,
                PM_REMOVE, PeekMessageW, TranslateMessage, WS_POPUP,
            },
        },
    };
    // SAFETY: chamadas diretas da API do Windows com estruturas zeradas e preenchidas aqui; a janela
    // escondida é criada e destruída nesta mesma linha, e o ícone é tirado antes dela.
    unsafe {
        // "STATIC" é uma classe que o sistema já registra: não precisa de procedimento de janela.
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            ptr::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            GetModuleHandleW(ptr::null()),
            ptr::null(),
        );
        if window.is_null() {
            return;
        }
        let mut data: NOTIFYICONDATAW = mem::zeroed();
        data.cbSize = mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = window;
        data.uID = 1;
        data.uFlags = NIF_ICON | NIF_TIP | NIF_INFO;
        data.hIcon = LoadIconW(ptr::null_mut(), IDI_APPLICATION);
        fill("Rustidian", &mut data.szTip);
        fill(body, &mut data.szInfo);
        fill(title, &mut data.szInfoTitle);
        data.dwInfoFlags = NIIF_INFO;
        if Shell_NotifyIconW(NIM_ADD, &data) != 0 {
            // O balão precisa do ícone vivo enquanto aparece.
            let mut message: MSG = mem::zeroed();
            for _ in 0..80 {
                while PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Shell_NotifyIconW(NIM_DELETE, &data);
        }
        DestroyWindow(window);
    }
}
