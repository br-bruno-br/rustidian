//! `nota`: lê um cofre de notas em pasta e o mantém em sincronia (H1 e H2), sem tela. Veja `nota --ajuda`.
//!
//! Compila com `--no-default-features`. O trabalho está em `rustidian::cli`; aqui só se escreve
//! o que ele devolveu e se sai com o código dele (0, 1 ou 2).
use std::io::Write;

fn main() {
    let Ok(args) = std::env::args_os()
        .skip(1)
        .map(std::ffi::OsString::into_string)
        .collect::<Result<Vec<_>, _>>()
    else {
        eprintln!("nota: os argumentos precisam ser texto UTF-8.");
        std::process::exit(2);
    };
    let saida = rustidian::cli::executar(&args, std::env::var_os("NOTA_COFRE").map(Into::into));
    // Um pipe fechado (`nota listar | head`) não é erro nosso: ignora a falha de escrita.
    let _ = std::io::stdout().write_all(saida.stdout.as_bytes());
    let _ = std::io::stderr().write_all(saida.stderr.as_bytes());
    std::process::exit(saida.codigo);
}
