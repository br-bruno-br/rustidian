//! Os tokens do HTTP somente leitura (H3a): um por aparelho, em `http-tokens.json` na pasta de
//! estado (0600 no Linux).
//!
//! - `nota http-token novo --nome <aparelho>` gera um token de 32 bytes do gerador do sistema,
//!   em base64url com o prefixo `nht_`, e o imprime UMA vez. No disco ficam só o nome, a data e o
//!   SHA-256 do token: com o arquivo na mão ninguém consegue usar o servidor.
//! - `nota http-token listar` mostra nome e data, nunca o hash.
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

    /// Emite um token para `nome` e o devolve (a única vez que ele existe em claro).
    pub fn novo(&self, nome: &str) -> Result<String, String> {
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

    /// O nome do aparelho dono de `token`, ou `None`. Compara o hash com TODOS os registros, em
    /// tempo constante, sem parar no primeiro que casa.
    pub fn conferir(&self, token: &str) -> Result<Option<String>, String> {
        let procurado = hash(token);
        let mut dono = None;
        for registro in self.ler()?.tokens {
            if iguais(&registro.hash, &procurado) && dono.is_none() {
                dono = Some(registro.nome);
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
        let token = tokens.novo("celular").unwrap();
        assert!(token.starts_with("nht_") && token.len() >= 47, "{token}");
        assert_eq!(tokens.conferir(&token).unwrap().as_deref(), Some("celular"));
        assert_eq!(tokens.conferir("nht_outro").unwrap(), None);
        assert_eq!(tokens.conferir("").unwrap(), None);
        assert_ne!(tokens.novo("tablet").unwrap(), token);
        assert_eq!(tokens.listar().unwrap().len(), 2);
        tokens.revogar("Celular").unwrap();
        assert_eq!(tokens.conferir(&token).unwrap(), None);
        assert!(tokens.revogar("celular").is_err());
    }

    #[test]
    fn nomes_ruins_e_repetidos_sao_recusados() {
        let (_pasta, tokens) = tokens();
        for ruim in ["", "   ", "a\nb", &"x".repeat(65)] {
            assert!(tokens.novo(ruim).is_err(), "{ruim:?}");
        }
        tokens.novo("celular").unwrap();
        assert!(tokens.novo(" CELULAR ").unwrap_err().contains("Já existe"));
    }

    #[test]
    fn sem_arquivo_nao_ha_tokens_e_arquivo_danificado_e_erro() {
        let (pasta, tokens) = tokens();
        assert_eq!(tokens.listar().unwrap(), vec![]);
        assert_eq!(tokens.conferir("x").unwrap(), None);
        std::fs::write(pasta.path().join("http-tokens.json"), "lixo").unwrap();
        assert!(tokens.listar().unwrap_err().contains("danificado"));
        assert!(tokens.conferir("x").is_err());
        assert!(tokens.novo("a").is_err(), "não sobrescreve um arquivo ruim");
    }
}
