//! Os comandos de sincronização do `nota`: acha o cofre e a pasta de estado e chama cada um.

use std::path::PathBuf;

use super::args::{Comando, Opcoes};
use super::estado::Estado;
use super::{Contexto, Saida, conectar, uso_errado};

const CHAVE_SALVA: &str = "--chave-salva: ainda não disponível; decisão pendente do dono. Por ora a chave do cofre só fica na memória do serviço: depois de cada reinício, destrave com \"nota destravar\".";

pub(super) fn executar(
    comando: Comando,
    opcoes: &Opcoes,
    cofre_do_ambiente: Option<PathBuf>,
    contexto: &Contexto,
) -> Saida {
    if opcoes.chave_salva {
        return uso_errado(CHAVE_SALVA);
    }
    let cofre = opcoes
        .cofre
        .as_deref()
        .map(PathBuf::from)
        .or(cofre_do_ambiente)
        .filter(|cofre| !cofre.as_os_str().is_empty())
        // A mesma pasta, com o mesmo nome, em todos os comandos: a pasta de estado sai dele.
        .map(|cofre| std::fs::canonicalize(&cofre).unwrap_or(cofre));
    let pasta_de_estado = opcoes
        .estado
        .as_deref()
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("NOTA_ESTADO").map(PathBuf::from))
        .filter(|pasta| !pasta.as_os_str().is_empty());
    let estado = match Estado::para(cofre.as_deref(), pasta_de_estado.as_deref()) {
        Ok(estado) => estado,
        Err(mensagem) => return uso_errado(&mensagem),
    };
    let resultado = match comando {
        Comando::Conectar => match cofre.as_deref() {
            Some(cofre) => conectar::conectar(opcoes, cofre, &estado, contexto.ler_frase),
            None => return uso_errado("Informe o cofre com --cofre <pasta> ou com NOTA_COFRE."),
        },
        _ => Err("Este comando ainda não está pronto.".to_owned()),
    };
    saida(resultado)
}

fn saida(resultado: Result<String, String>) -> Saida {
    match resultado {
        Ok(stdout) => Saida {
            codigo: 0,
            stdout,
            stderr: String::new(),
        },
        Err(mensagem) => Saida {
            codigo: 1,
            stdout: String::new(),
            stderr: format!("nota: {mensagem}\n"),
        },
    }
}
