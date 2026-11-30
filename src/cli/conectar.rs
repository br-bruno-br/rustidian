//! `nota conectar`: o primeiro pareamento do aparelho headless.
//!
//! Lê o token do `--token-arquivo`, a frase do stdin, e faz o mesmo que o app (`connect_vault`):
//! baixa a chave embrulhada do servidor e a desembrulha com a frase, o que prova que a frase está
//! certa. Depois grava a configuração da sync e o token na pasta de estado. A chave K vai só para
//! o `ArmazemHeadless`, que é memória: some quando o comando termina. Frase errada não grava nada.

use std::path::Path;

use crate::sync::config::default_device_name;
use crate::sync::connect::{Credentials, Outcome, connect_vault};

use super::args::Opcoes;
use super::estado::Estado;
use super::segredos::ArmazemHeadless;

pub(super) fn conectar(
    opcoes: &Opcoes,
    cofre: &Path,
    estado: &Estado,
    ler_frase: &dyn Fn() -> Result<String, String>,
) -> Result<String, String> {
    let servidor = opcoes
        .servidor
        .as_deref()
        .ok_or("conectar precisa de --servidor <URL>.")?;
    let arquivo = opcoes
        .token_arquivo
        .as_deref()
        .ok_or("conectar precisa de --token-arquivo <arquivo>.")?;
    if !cofre.is_dir() {
        return Err(format!(
            "O cofre \"{}\" não é uma pasta que existe.",
            cofre.display()
        ));
    }
    let token = std::fs::read_to_string(arquivo)
        .map_err(|e| format!("Não foi possível ler o arquivo do token \"{arquivo}\": {e}"))?
        .trim()
        .to_owned();
    if token.is_empty() {
        return Err(format!("O arquivo do token \"{arquivo}\" está vazio."));
    }
    let aparelho = opcoes.aparelho.clone().unwrap_or_else(default_device_name);
    let frase = ler_frase()?;

    let armazem = ArmazemHeadless::novo(cofre, estado);
    let resultado = connect_vault(
        &estado.sync,
        &armazem,
        cofre,
        &Credentials {
            server: servidor.to_owned(),
            device: aparelho.clone(),
            token,
            passphrase: frase,
        },
    );
    // K estava só na memória do armazém; ele a zera ao sair daqui.
    drop(armazem);
    let resultado = resultado.map_err(|e| e.to_string())?;
    let chave = match resultado {
        Outcome::Created => "criada (este é o primeiro aparelho do servidor)",
        Outcome::Joined => "aberta com a frase",
    };
    Ok(format!(
        "Conectado a {servidor} como o aparelho \"{aparelho}\".\n\
         A chave do cofre foi {chave} e não foi guardada em lugar nenhum: o serviço sobe trancado.\n\
         Suba o serviço (nota servico) e destrave com a frase (nota destravar) a cada reinício.\n\
         O token do aparelho está em {}; o arquivo \"{arquivo}\" já pode ser apagado.\n",
        estado.token.display()
    ))
}
