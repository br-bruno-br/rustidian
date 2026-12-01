//! A frase-senha vem do stdin, nunca de um argumento (que ficaria no histórico do shell e em
//! `ps`). Se o stdin é um terminal, pede com um aviso e, no Linux, desliga o eco chamando
//! `stty -echo` (o `stty` do coreutils; sem crate nem `unsafe`). Se o `stty` não rodar, a frase
//! aparece enquanto é digitada e o `nota` avisa. No Windows o eco não é desligado (o serviço é
//! de Linux; `conectar` e `destravar` ali servem para teste e rodam com a frase por pipe).
//!
//! A frase nunca é impressa nem entra em mensagem de erro.

use std::io::{BufRead, IsTerminal, Write};

/// Lê uma linha do stdin como frase (sem o fim de linha; espaços fazem parte da frase).
pub fn frase_do_stdin() -> Result<String, String> {
    let terminal = std::io::stdin().is_terminal();
    let _eco = terminal.then(SemEco::desligar);
    if terminal {
        let mut stderr = std::io::stderr();
        let _ = write!(stderr, "Frase secreta: ");
        let _ = stderr.flush();
    }
    let mut linha = String::new();
    let lidos = std::io::stdin()
        .lock()
        .read_line(&mut linha)
        .map_err(|e| format!("Não foi possível ler a frase do stdin: {e}"))?;
    if terminal {
        eprintln!();
    }
    if lidos == 0 {
        return Err("Nenhuma frase chegou pelo stdin.".into());
    }
    while linha.ends_with(['\n', '\r']) {
        linha.pop();
    }
    if linha.is_empty() {
        return Err("A frase secreta veio vazia.".into());
    }
    Ok(linha)
}

/// Lê o stdin inteiro como o texto de uma nota (`nota criar|editar|acrescentar` sem `--texto`),
/// até `maior + 1` bytes: um byte a mais que o limite basta para quem chamou recusar o texto
/// sem a memória crescer. Num terminal avisa que espera o texto e o fim (Ctrl+D).
pub fn texto_do_stdin(maior: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    if std::io::stdin().is_terminal() {
        eprintln!("nota: digite o texto e termine com Ctrl+D (ou use --texto).");
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(maior as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Não foi possível ler o texto do stdin: {e}"))?;
    Ok(bytes)
}

/// Desliga o eco do terminal enquanto existir; religa ao ser largado.
struct SemEco(bool);

impl SemEco {
    fn desligar() -> Self {
        #[cfg(unix)]
        {
            let desligou = std::process::Command::new("stty")
                .arg("-echo")
                .status()
                .is_ok_and(|status| status.success());
            if !desligou {
                eprintln!(
                    "nota: não consegui desligar o eco do terminal; a frase aparece ao digitar."
                );
            }
            Self(desligou)
        }
        #[cfg(not(unix))]
        Self(false)
    }
}

impl Drop for SemEco {
    fn drop(&mut self) {
        #[cfg(unix)]
        if self.0 {
            let _ = std::process::Command::new("stty").arg("echo").status();
        }
        #[cfg(not(unix))]
        let _ = self.0;
    }
}

/// Sobrescreve o texto da frase antes de soltá-lo (o melhor que dá sem crate: a cópia que o
/// `nota` controla).
pub fn apagar(frase: String) {
    let mut bytes = frase.into_bytes();
    bytes.fill(0);
    std::hint::black_box(&bytes);
}
