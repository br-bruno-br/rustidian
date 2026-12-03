//! Os comandos de sincronização do `nota`: acha o cofre e a pasta de estado e chama cada um.
//!
//! `conectar` e `servico` trabalham sozinhos; `destravar`, `trancar` e `estado` são clientes do
//! serviço pelo canal de controle (`controle`).

use std::path::PathBuf;
use std::sync::Arc;

use crate::sync::runner::Timing;

use super::args::{Comando, Opcoes};
use super::controle::{self, Resposta};
use super::entrada::apagar;
use super::estado::Estado;
use super::servico::{EstadoServico, Servico, rodar};
use super::token::TokenServico;
use super::tokens_http::Tokens;
use super::{Contexto, Saida, conectar, sinal, uso_errado};

pub(super) fn executar(
    comando: Comando,
    texto: &str,
    opcoes: &Opcoes,
    cofre_do_ambiente: Option<PathBuf>,
    contexto: &Contexto,
) -> Saida {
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
    if comando == Comando::Servico
        && let Some(cofre) = cofre.as_deref()
    {
        // O serviço abre o sync.redb a cada início (o systemd o reinicia a cada atualização): se o
        // build mudou, copia antes. `conectar` não entra: ele só grava a config (e um `conectar`
        // que falha não deixa nada na pasta de estado).
        super::copias::copiar_ao_abrir(cofre, pasta_de_estado.as_deref());
    }
    let estado = match Estado::para(cofre.as_deref(), pasta_de_estado.as_deref()) {
        Ok(estado) => estado,
        Err(mensagem) => return uso_errado(&mensagem),
    };
    let resultado = match comando {
        Comando::Conectar | Comando::Servico => {
            let Some(cofre) = cofre.as_deref() else {
                return uso_errado("Informe o cofre com --cofre <pasta> ou com NOTA_COFRE.");
            };
            if comando == Comando::Conectar {
                conectar::conectar(opcoes, cofre, &estado, contexto.ler_frase)
            } else {
                servico(cofre, estado, opcoes, contexto)
            }
        }
        Comando::Estado => pedir(&estado, "estado", None, opcoes.json, formatar_estado),
        Comando::Trancar => pedir(&estado, "trancar", None, opcoes.json, |_| {
            "Trancado: o serviço esqueceu a chave e parou de sincronizar.\n".into()
        }),
        Comando::Destravar => destravar(&estado, opcoes.json, contexto),
        Comando::HttpToken => http_token(&estado, texto, opcoes),
        _ => Err("Este comando não é da sincronização.".to_owned()),
    };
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

fn servico(
    cofre: &std::path::Path,
    estado: Estado,
    opcoes: &Opcoes,
    contexto: &Contexto,
) -> Result<String, String> {
    // O token vem do systemd ($CREDENTIALS_DIRECTORY/nota-token) ou do --token-arquivo; um
    // `token` antigo da pasta de estado não é lido.
    let credenciais = std::env::var_os("CREDENTIALS_DIRECTORY").map(PathBuf::from);
    let token = TokenServico::ler(
        credenciais.as_deref(),
        opcoes.token_arquivo.as_deref().map(std::path::Path::new),
    )?;
    if let Some(antigo) = estado.token_antigo() {
        eprintln!(
            "nota servico: o arquivo \"{}\" é de uma versão antiga e é IGNORADO (o token vem do systemd); apague-o.",
            antigo.display()
        );
    }
    let servico = Arc::new(Servico::novo(cofre, estado, Timing::default(), token)?);
    if contexto.tratar_sinais {
        sinal::instalar();
    }
    rodar(servico, contexto.parar, opcoes.http)?;
    Ok(String::new())
}

/// `nota http-token novo|listar|revogar`: os tokens do HTTP (`tokens_http.rs`). O token novo vai
/// para o stdout (e só para lá); o aviso, para o stderr. Nasce somente leitura; `--escrita` o deixa
/// usar as ferramentas de escrita do MCP.
fn http_token(estado: &Estado, sub: &str, opcoes: &Opcoes) -> Result<String, String> {
    let tokens = Tokens::em(estado);
    let nome = opcoes.nome.as_deref().unwrap_or_default();
    match sub {
        "novo" => {
            let token = tokens.novo(nome, opcoes.escrita)?;
            eprintln!(
                "nota: token do aparelho \"{}\" criado ({}). Ele aparece só desta vez e só o hash fica em {}; entregue-o ao aparelho agora (Authorization: Bearer <token>).",
                nome.trim(),
                if opcoes.escrita {
                    "leitura e escrita: o MCP pode criar, editar e acrescentar notas"
                } else {
                    "somente leitura"
                },
                estado.http_tokens.display()
            );
            if opcoes.json {
                Ok(format!(
                    "{}\n",
                    serde_json::json!({ "nome": nome.trim(), "token": token, "escrita": opcoes.escrita })
                ))
            } else {
                Ok(format!("{token}\n"))
            }
        }
        "revogar" => {
            tokens.revogar(nome)?;
            Ok(format!("Token de \"{}\" revogado.\n", nome.trim()))
        }
        _ => {
            let lista = tokens.listar()?;
            if opcoes.json {
                let mut saida = serde_json::to_string(&lista).map_err(|e| e.to_string())?;
                saida.push('\n');
                return Ok(saida);
            }
            if lista.is_empty() {
                return Ok(
                    "Nenhum token do HTTP. Crie um: nota http-token novo --nome <aparelho>.\n"
                        .into(),
                );
            }
            Ok(lista
                .iter()
                .map(|token| {
                    format!(
                        "{}  (criado em {})  {}\n",
                        token.nome,
                        token.criado,
                        if token.escrita {
                            "leitura e escrita"
                        } else {
                            "somente leitura"
                        }
                    )
                })
                .collect())
        }
    }
}

fn destravar(estado: &Estado, json: bool, contexto: &Contexto) -> Result<String, String> {
    let frase = (contexto.ler_frase)()?;
    let resposta = controle::pedir(estado, "destravar", Some(&frase));
    apagar(frase);
    resultado(resposta?, json, |_| {
        "Destravado: o serviço guarda a chave só na memória e já está sincronizando.\n".into()
    })
}

fn pedir(
    estado: &Estado,
    comando: &str,
    frase: Option<&str>,
    json: bool,
    texto: impl Fn(&EstadoServico) -> String,
) -> Result<String, String> {
    resultado(controle::pedir(estado, comando, frase)?, json, texto)
}

fn resultado(
    resposta: Resposta,
    json: bool,
    texto: impl Fn(&EstadoServico) -> String,
) -> Result<String, String> {
    if !resposta.ok {
        return Err(resposta
            .erro
            .unwrap_or_else(|| "O serviço recusou o pedido.".to_owned()));
    }
    let estado = resposta.estado.ok_or("O serviço respondeu sem o estado.")?;
    if json {
        let mut saida = serde_json::to_string(&estado).map_err(|e| e.to_string())?;
        saida.push('\n');
        return Ok(saida);
    }
    Ok(texto(&estado))
}

/// O texto de `nota estado`.
fn formatar_estado(estado: &EstadoServico) -> String {
    let mut saida = if estado.destravado {
        format!("estado: destravado ({})\n", estado.fase)
    } else {
        "estado: trancado\n".to_owned()
    };
    match &estado.ultimo_ciclo {
        Some(hora) => saida.push_str(&format!("último ciclo: {hora}\n")),
        None => saida.push_str("último ciclo: nenhum ainda\n"),
    }
    saida.push_str(&format!(
        "ciclos: {}\nnotas: {}\n",
        estado.ciclos, estado.notas
    ));
    if !estado.token.is_empty() {
        saida.push_str(&format!("token: {}\n", estado.token));
    }
    saida.push_str(&format!("conflitos: {}\n", estado.conflitos.len()));
    for conflito in &estado.conflitos {
        saida.push_str(&format!("  {conflito}\n"));
    }
    if let Some(erro) = &estado.erro {
        saida.push_str(&format!("erro: {erro}\n"));
    }
    if let Some(motivo) = &estado.offline {
        saida.push_str(&format!("sem conexão: {motivo}\n"));
    }
    for recusado in &estado.recusados {
        saida.push_str(&format!("recusado: {recusado}\n"));
    }
    saida
}
