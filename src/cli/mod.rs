//! O `nota`: um CLI sobre um cofre em pasta, sem tela (H1 e H2 do plano headless).
//!
//! `executar` recebe os argumentos e devolve o código de saída e os textos de stdout e stderr,
//! sem imprimir nada: o binário (`src/bin/nota.rs`) só escreve e sai, e o HTTP (H3a) e o MCP (H3b)
//! chamam os mesmos comandos. Os textos são em pt-BR, direto no código.
//!
//! Códigos de saída: 0 deu certo; 1 nada encontrado, nota inexistente, nota que já existe
//! (`criar`), falha do disco ou da sincronização; 2 uso errado (caminho recusado, texto grande
//! demais...); 3 conflito (`editar` com uma versão que já não é a do arquivo: nada foi gravado).
//!
//! **Leitura (H1)**: buscar, ler, listar, backlinks, menções e consulta. O índice é o do app:
//! `Vault::open_with_photo` com a foto do índice na pasta de estado (`paths::state_file`), a
//! mesma que o app usa, então o app e o CLI se aquecem um ao outro. Nada é gravado dentro do cofre.
//!
//! **Sincronização (H2)**: o aparelho headless é mais um aparelho da sync.
//! - `conectar` (`conectar.rs`): o primeiro pareamento; grava só a config, nunca K nem o token.
//!   No fim, diz como entregar o token ao serviço com `systemd-creds`.
//! - `servico` (`servico.rs`): o processo de longa duração (systemd). Sobe TRANCADO e vigia a
//!   pasta; destravado, roda o `SyncRunner` do app. Lê o token de `$CREDENTIALS_DIRECTORY/nota-token`
//!   ou do `--token-arquivo` (`token.rs`).
//! - `destravar`, `trancar`, `estado`: clientes do serviço pelo canal de controle (`controle.rs`).
//! - Em disco, fora do cofre (`estado.rs`): `sync.json`, `sync.redb` e `controle.json` (0600).
//!   Só na memória (`segredos.rs`): a chave K, o token e, por um instante, a frase.
//!
//! **Escrita (H4)** (`escrita.rs`): `nota criar|editar|acrescentar <caminho> [--texto T | stdin]`
//! gravam direto no `--cofre`, e as mesmas três operações são as ferramentas de escrita do MCP.
//! Só notas `.md` dentro do cofre (nada de `..`, caminho absoluto ou pasta oculta), até 1 MB por
//! texto, gravação atômica e o CRLF/LF do arquivo mantido. `ler --json` devolve a `versao` (SHA-256
//! dos bytes) e o `editar` só grava se ela ainda valer; senão sai com 3, diz a versão atual e NÃO
//! grava. Quem tem o conflito lê de novo, refaz a edição e manda com a versão nova. A permissão do
//! MCP é por token (`nota http-token novo --nome X --escrita`; sem `--escrita` o token só lê) e,
//! no stdio, por `nota mcp --escrita`. As rotas `/v1/*` continuam só GET.
//!
//! **HTTP somente leitura (H3a)**: `nota servico --http <IP:PORTA>` (`http.rs`) deixa os outros
//! aparelhos da Tailscale consultarem o cofre (`/v1/estado`, `buscar`, `ler`, `listar`,
//! `backlinks`), com um token por aparelho (`nota http-token novo|listar|revogar`,
//! `tokens_http.rs`). Só o IP da Tailscale ou o loopback; nunca destrava, tranca nem escreve.
//!
//! **MCP (H3b e H4)** (`mcp.rs`): o Claude de outro aparelho consulta o cofre pelas ferramentas
//! `buscar`, `ler`, `listar`, `backlinks` e `estado` (as mesmas rotas do HTTP, somente leitura) e,
//! com permissão de escrita, também `criar`, `editar` e `acrescentar`.
//! - **Pelo HTTP**: `POST /mcp` no mesmo servidor do `--http` (JSON-RPC 2.0 em `application/json`, sem
//!   SSE), com o mesmo token Bearer e o mesmo freio de 429. Qualquer `Origin` é recusado (403).
//!   Para registrar no Claude Code do outro aparelho (a Tailscale já cifra o caminho), com o IP da
//!   Tailscale do HP e um token de `nota http-token novo --nome <aparelho>`:
//!   `claude mcp add --transport http rustidian http://100.x.y.z:8081/mcp --header "Authorization: Bearer nht_..."`
//!   (o nome vem antes das opções `--header`, que aceitam vários valores).
//! - **Por stdio**: `nota mcp --cofre <pasta>` fala o mesmo protocolo, uma mensagem JSON por linha no
//!   stdin e no stdout, sobre o cofre local e sem token (é um processo local). Registro:
//!   `claude mcp add rustidian -- nota mcp --cofre /caminho/do/cofre` (só lê; com `--escrita` no fim
//!   também escreve)
//!
//! Exemplo completo de unidade do systemd (token por `LoadCredentialEncrypted`, endurecimento,
//! `Restart=on-failure`, `MemoryMax`, `--http`): `packaging/headless/nota.service`. Depois de cada início:
//! `nota destravar --cofre <cofre> --estado <pasta>`.

mod args;
mod comandos;
mod conectar;
pub mod controle;
mod copias;
pub mod entrada;
pub mod escrita;
pub mod estado;
pub mod http;
mod mcp;
pub mod segredos;
pub mod servico;
pub mod sinal;
mod sincronizacao;
pub mod token;
mod tokens_http;

use crate::{index_photo::IndexPhoto, vault::Vault};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub use args::{AJUDA, Comando, Opcoes, Pedido, interpretar};

/// O resultado de uma execução: o que ir para stdout e stderr e o código de saída.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Saida {
    pub codigo: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Por que um comando não deu certo.
pub(crate) enum Falha {
    /// Uso errado (código 2).
    Uso(String),
    /// Nada encontrado (código 1): a mensagem do stderr e o que ainda vai para stdout (`[]`).
    Nada { mensagem: String, stdout: String },
}

impl Falha {
    pub(crate) fn nada(mensagem: impl Into<String>) -> Self {
        Self::Nada {
            mensagem: mensagem.into(),
            stdout: String::new(),
        }
    }
}

/// O que o `nota` pega do mundo de fora, para os testes trocarem: de onde vem a frase-senha e
/// o que pede ao serviço para sair.
pub struct Contexto<'a> {
    /// Lê a frase-senha (o stdin, por padrão). Só os comandos de sincronização chamam.
    pub ler_frase: &'a dyn Fn() -> Result<String, String>,
    /// Quando vira `true`, `nota servico` sai limpo.
    pub parar: &'a AtomicBool,
    /// `nota servico` liga o tratamento de SIGTERM e Ctrl+C (o binário sim, os testes não).
    pub tratar_sinais: bool,
}

/// Roda o `nota` com `args` (sem o nome do programa) e o cofre da variável `NOTA_COFRE`, se houver.
/// A frase vem do stdin e a parada, dos sinais do sistema.
pub fn executar(args: &[String], cofre_do_ambiente: Option<PathBuf>) -> Saida {
    executar_com(
        args,
        cofre_do_ambiente,
        &Contexto {
            ler_frase: &entrada::frase_do_stdin,
            parar: sinal::bandeira(),
            tratar_sinais: true,
        },
    )
}

pub fn executar_com(
    args: &[String],
    cofre_do_ambiente: Option<PathBuf>,
    contexto: &Contexto,
) -> Saida {
    if let [unico] = args
        && (unico == "--version" || unico == "-V")
    {
        return Saida {
            stdout: format!(
                "nota {}
",
                crate::copias::BUILD
            ),
            ..Saida::default()
        };
    }
    let (comando, texto, opcoes) = match interpretar(args) {
        Ok(Pedido::Ajuda) => {
            return Saida {
                stdout: AJUDA.into(),
                ..Saida::default()
            };
        }
        Ok(Pedido::Executar {
            comando,
            texto,
            opcoes,
        }) => (comando, texto, opcoes),
        Err(mensagem) => return uso_errado(&mensagem),
    };
    if comando == Comando::Copias {
        return copias::executar(&texto, &opcoes, cofre_do_ambiente);
    }
    if comando.e_de_sincronizacao() {
        return sincronizacao::executar(comando, &texto, &opcoes, cofre_do_ambiente, contexto);
    }
    let Some(cofre) = opcoes
        .cofre
        .as_deref()
        .map(PathBuf::from)
        .or(cofre_do_ambiente)
        .filter(|cofre| !cofre.as_os_str().is_empty())
    else {
        return uso_errado("Informe o cofre com --cofre <pasta> ou com a variável NOTA_COFRE.");
    };
    if comando == Comando::Mcp {
        // O `nota mcp` fala pelo stdin e pelo stdout, e não devolve texto no fim.
        return mcp::executar_stdio(&cofre, opcoes.sem_foto, opcoes.escrita);
    }
    if comando.e_de_escrita() {
        // Escrever não precisa do índice: vai direto ao arquivo.
        return escrita::executar_cli(comando, &texto, &opcoes, &cofre, &|| {
            entrada::texto_do_stdin(escrita::MAIOR_TEXTO)
        });
    }
    let foto = if opcoes.sem_foto {
        IndexPhoto::Off
    } else {
        IndexPhoto::Auto
    };
    let vault = match abrir(&cofre, foto) {
        Ok(vault) => vault,
        Err(mensagem) => return uso_errado(&mensagem),
    };
    let mut stderr = String::new();
    if opcoes.verboso {
        let foto = vault.photo;
        stderr = format!(
            "índice: {} notas, {} da foto, {} lidas, {} removidas, foto {} ({} ms)\n",
            vault.notes.len(),
            foto.reused,
            foto.read,
            foto.gone,
            if foto.written {
                "gravada"
            } else {
                "não gravada"
            },
            vault.index_time.as_millis(),
        );
    }
    match comandos::executar(comando, &texto, &opcoes, &vault) {
        Ok(stdout) => Saida {
            codigo: 0,
            stdout,
            stderr,
        },
        Err(Falha::Uso(mensagem)) => {
            let mut saida = uso_errado(&mensagem);
            saida.stderr.insert_str(0, &stderr);
            saida
        }
        Err(Falha::Nada { mensagem, stdout }) => Saida {
            codigo: 1,
            stdout,
            stderr: format!("{stderr}nota: {mensagem}\n"),
        },
    }
}

fn abrir(cofre: &Path, foto: IndexPhoto) -> Result<Vault, String> {
    if !cofre.is_dir() {
        return Err(format!(
            "O cofre \"{}\" não é uma pasta que existe.",
            cofre.display()
        ));
    }
    Vault::open_with_photo(cofre, foto)
}

pub(crate) fn uso_errado(mensagem: &str) -> Saida {
    Saida {
        codigo: 2,
        stdout: String::new(),
        stderr: format!("nota: {mensagem}\nUse \"nota --ajuda\" para ver os comandos.\n"),
    }
}
