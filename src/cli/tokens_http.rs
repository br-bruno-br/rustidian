//! Os tokens do HTTP (H3a): um por aparelho, em `http-tokens.json` na pasta de estado (0600 no
//! Linux).
//!
//! - `nota http-token novo --nome <aparelho>` gera um token de 32 bytes do gerador do sistema,
//!   em base64url com o prefixo `nht_`, e o imprime UMA vez. No disco ficam só o nome, a data, o
//!   SHA-256 do token e se ele escreve: com o arquivo na mão ninguém consegue usar o servidor.
//! - **Permissão (H4)**: o token nasce SOMENTE LEITURA. Com `--escrita` ele também pode usar as
//!   ferramentas `criar`, `editar` e `acrescentar` do MCP. O campo `escrita` do arquivo é
//!   opcional: um `http-tokens.json` antigo, sem o campo, vale como somente leitura.
//! - `nota http-token listar` mostra nome, data e se escreve, nunca o hash.
//! - `nota http-token revogar --nome <aparelho>` apaga o registro; o servidor relê o arquivo a
//!   cada pedido, então a revogação vale na hora.
//!
//! O token do HTTP não é o token da sync (esse vem do systemd e vai ao servidor de sync): cada
//! aparelho que lê o cofre tem o seu e pode ser revogado sem mexer nos outros.

use std::path::PathBuf;

use base64::Engine as _;
use nota_cripto::ChaveCofre;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::controle::iguais;
use super::estado::{Estado, gravar_privado};

/// O que todo token do HTTP começa por (ajuda a achá-lo num vazamento).
const PREFIXO: &str = "nht_";
const MAIOR_NOME: usize = 64;

#[derive(Clone, Serialize, Deserialize)]
struct Registro {
    nome: String,
    /// SHA-256 do token, em hexadecimal.
    hash: String,
    /// Quando foi emitido (hora local).
    criado: String,
    /// Se o token pode usar as ferramentas de escrita do MCP. Ausente (arquivo antigo): não pode.
    #[serde(default)]
    escrita: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Arquivo {
    #[serde(default)]
    tokens: Vec<Registro>,
}

/// O que `listar` mostra de cada token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InfoToken {
    pub nome: String,
    pub criado: String,
    pub escrita: bool,
}

/// De quem é um token confirmado e o que ele pode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Acesso {
    pub nome: String,
    pub escrita: bool,
}

/// O arquivo de tokens. Não guarda nada na memória: cada chamada lê o arquivo de novo.
#[derive(Clone, Debug)]
pub struct Tokens {
    arquivo: PathBuf,
}

/// SHA-256 em hexadecimal minúsculo.
pub fn hash(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn nome_valido(nome: &str) -> Result<String, String> {
    let nome = nome.trim();
    if nome.is_empty() {
        return Err("Informe o nome do aparelho com --nome <aparelho>.".into());
    }
    if nome.chars().count() > MAIOR_NOME || nome.chars().any(char::is_control) {
        return Err(format!(
            "O nome do aparelho tem até {MAIOR_NOME} caracteres e não leva quebras de linha."
        ));
    }
    Ok(nome.to_owned())
}

impl Tokens {
    pub fn em(estado: &Estado) -> Self {
        Self {
            arquivo: estado.http_tokens.clone(),
        }
    }

    fn ler(&self) -> Result<Arquivo, String> {
        match std::fs::read(&self.arquivo) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| {
                format!(
                    "O arquivo de tokens \"{}\" está danificado.",
                    self.arquivo.display()
                )
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Arquivo::default()),
            Err(e) => Err(format!(
                "Não foi possível ler \"{}\": {e}",
                self.arquivo.display()
            )),
        }
    }

    fn gravar(&self, arquivo: &Arquivo) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(arquivo).map_err(|e| e.to_string())?;
        gravar_privado(&self.arquivo, &bytes).map_err(|e| {
            format!(
                "Não foi possível gravar \"{}\": {e}",
                self.arquivo.display()
            )
        })
    }

    /// Emite um token para `nome` e o devolve (a única vez que ele existe em claro). Com `escrita`
    /// ele também pode escrever no cofre pelo MCP.
    pub fn novo(&self, nome: &str, escrita: bool) -> Result<String, String> {
        let nome = nome_valido(nome)?;
        let mut arquivo = self.ler()?;
        if arquivo
            .tokens
            .iter()
            .any(|registro| registro.nome.to_lowercase() == nome.to_lowercase())
        {
            return Err(format!(
                "Já existe um token para \"{nome}\". Revogue o antigo antes: nota http-token revogar --nome \"{nome}\"."
            ));
        }
        let bytes = ChaveCofre::nova().bytes();
        let token = format!(
            "{PREFIXO}{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&bytes[..])
        );
        arquivo.tokens.push(Registro {
            nome,
            hash: hash(&token),
            criado: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            escrita,
        });
        self.gravar(&arquivo)?;
        Ok(token)
    }

    pub fn listar(&self) -> Result<Vec<InfoToken>, String> {
        Ok(self
            .ler()?
            .tokens
            .into_iter()
            .map(|registro| InfoToken {
                nome: registro.nome,
                criado: registro.criado,
                escrita: registro.escrita,
            })
            .collect())
    }

    pub fn revogar(&self, nome: &str) -> Result<(), String> {
        let nome = nome_valido(nome)?;
        let mut arquivo = self.ler()?;
        let antes = arquivo.tokens.len();
        arquivo
            .tokens
            .retain(|registro| registro.nome.to_lowercase() != nome.to_lowercase());
        if arquivo.tokens.len() == antes {
            return Err(format!("Não existe token para \"{nome}\"."));
        }
        self.gravar(&arquivo)
    }

    /// O dono de `token` e a permissão dele, ou `None`. Compara o hash com TODOS os registros, em
    /// tempo constante, sem parar no primeiro que casa.
    pub fn conferir(&self, token: &str) -> Result<Option<Acesso>, String> {
        let procurado = hash(token);
        let mut dono = None;
        for registro in self.ler()?.tokens {
            if iguais(&registro.hash, &procurado) && dono.is_none() {
                dono = Some(Acesso {
                    nome: registro.nome,
                    escrita: registro.escrita,
                });
            }
        }
        Ok(dono)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn tokens() -> (tempfile::TempDir, Tokens) {
        let pasta = tempfile::tempdir().unwrap();
        let tokens = Tokens::em(&Estado::em(pasta.path()));
        (pasta, tokens)
    }

    #[test]
    fn o_hash_e_sha256_em_hexadecimal() {
        assert_eq!(
            hash("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn emitir_conferir_e_revogar() {
        let (_pasta, tokens) = tokens();
        let token = tokens.novo("celular", false).unwrap();
        assert!(token.starts_with("nht_") && token.len() >= 47, "{token}");
        assert_eq!(
            tokens.conferir(&token).unwrap(),
            Some(Acesso {
                nome: "celular".into(),
                escrita: false
            })
        );
        assert_eq!(tokens.conferir("nht_outro").unwrap(), None);
        assert_eq!(tokens.conferir("").unwrap(), None);
        assert_ne!(tokens.novo("tablet", false).unwrap(), token);
        assert_eq!(tokens.listar().unwrap().len(), 2);
        tokens.revogar("Celular").unwrap();
        assert_eq!(tokens.conferir(&token).unwrap(), None);
        assert!(tokens.revogar("celular").is_err());
    }

    #[test]
    fn a_permissao_de_escrita_fica_no_arquivo_e_o_arquivo_antigo_so_le() {
        let (pasta, tokens) = tokens();
        let antigo = "nht_antigo";
        std::fs::write(
            pasta.path().join("http-tokens.json"),
            format!(
                r#"{{"tokens":[{{"nome":"velho","hash":"{}","criado":"2026-11-01 10:00:00"}}]}}"#,
                hash(antigo)
            ),
        )
        .unwrap();
        let escritor = tokens.novo("escritor", true).unwrap();
        let leitor = tokens.novo("leitor", false).unwrap();
        let escreve = |token: &str| tokens.conferir(token).unwrap().unwrap().escrita;
        assert!(!escreve(antigo));
        assert!(!escreve(&leitor));
        assert!(escreve(&escritor));
        let lista = tokens.listar().unwrap();
        let escritas: Vec<(&str, bool)> = lista
            .iter()
            .map(|info| (info.nome.as_str(), info.escrita))
            .collect();
        assert_eq!(
            escritas,
            [("velho", false), ("escritor", true), ("leitor", false)]
        );
        // Regravar o arquivo (por um token novo ou uma revogação) não muda a permissão dos outros.
        tokens.revogar("leitor").unwrap();
        assert!(escreve(&escritor));
        assert!(!escreve(antigo));
    }

    #[test]
    fn nomes_ruins_e_repetidos_sao_recusados() {
        let (_pasta, tokens) = tokens();
        for ruim in ["", "   ", "a\nb", &"x".repeat(65)] {
            assert!(tokens.novo(ruim, false).is_err(), "{ruim:?}");
        }
        tokens.novo("celular", false).unwrap();
        assert!(
            tokens
                .novo(" CELULAR ", true)
                .unwrap_err()
                .contains("Já existe")
        );
    }

    #[test]
    fn sem_arquivo_nao_ha_tokens_e_arquivo_danificado_e_erro() {
        let (pasta, tokens) = tokens();
        assert_eq!(tokens.listar().unwrap(), vec![]);
        assert_eq!(tokens.conferir("x").unwrap(), None);
        std::fs::write(pasta.path().join("http-tokens.json"), "lixo").unwrap();
        assert!(tokens.listar().unwrap_err().contains("danificado"));
        assert!(tokens.conferir("x").is_err());
        assert!(
            tokens.novo("a", false).is_err(),
            "não sobrescreve um arquivo ruim"
        );
    }
}
