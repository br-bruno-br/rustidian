//! De onde o `nota servico` tira o token deste aparelho. O token NUNCA fica num arquivo em claro
//! da pasta de estado: o serviço o lê, nesta ordem, de
//!
//! 1. `$CREDENTIALS_DIRECTORY/nota-token`: o que o systemd entrega ao serviço quando o unit tem
//!    `LoadCredentialEncrypted=nota-token:/etc/credstore.encrypted/nota-token` (o arquivo no disco
//!    está cifrado com `systemd-creds`; a cópia em claro só existe na memória do systemd e do
//!    serviço);
//! 2. o `--token-arquivo` explícito (teste e desenvolvimento).
//!
//! Sem nenhum dos dois, o serviço não sobe. Um arquivo `token` que uma versão antiga deixou na
//! pasta de estado é IGNORADO: nunca é lido.

use std::path::Path;

/// A pasta de credenciais do systemd e o nome da credencial dentro dela.
pub const NOME_DA_CREDENCIAL: &str = "nota-token";

/// De onde veio o token (o valor nunca é mostrado).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrigemToken {
    /// `$CREDENTIALS_DIRECTORY/nota-token`.
    Systemd,
    /// `--token-arquivo`.
    Arquivo,
}

impl OrigemToken {
    pub fn nome(self) -> &'static str {
        match self {
            Self::Systemd => "systemd",
            Self::Arquivo => "arquivo",
        }
    }
}

/// O token e a origem. O `Debug` não mostra o valor.
pub struct TokenServico {
    valor: String,
    pub origem: OrigemToken,
}

impl std::fmt::Debug for TokenServico {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenServico")
            .field("origem", &self.origem)
            .finish_non_exhaustive()
    }
}

impl TokenServico {
    /// `valor` sem espaços nem quebras de linha nas pontas; vazio é recusado.
    pub fn novo(valor: &str, origem: OrigemToken) -> Result<Self, String> {
        let valor = valor.trim();
        if valor.is_empty() {
            return Err("O token está vazio.".into());
        }
        Ok(Self {
            valor: valor.to_owned(),
            origem,
        })
    }

    pub fn valor(&self) -> &str {
        &self.valor
    }

    /// Procura o token: primeiro na pasta de credenciais do systemd (`$CREDENTIALS_DIRECTORY`),
    /// depois no `--token-arquivo`.
    pub fn ler(
        pasta_de_credenciais: Option<&Path>,
        token_arquivo: Option<&Path>,
    ) -> Result<Self, String> {
        if let Some(pasta) = pasta_de_credenciais.filter(|pasta| !pasta.as_os_str().is_empty()) {
            let arquivo = pasta.join(NOME_DA_CREDENCIAL);
            match std::fs::read_to_string(&arquivo) {
                Ok(texto) => {
                    return Self::novo(&texto, OrigemToken::Systemd)
                        .map_err(|e| format!("{e} (credencial \"{}\")", arquivo.display()));
                }
                // O systemd montou a pasta mas sem esta credencial: tenta o próximo.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(format!(
                        "Não foi possível ler a credencial \"{}\": {e}",
                        arquivo.display()
                    ));
                }
            }
        }
        if let Some(arquivo) = token_arquivo {
            let texto = std::fs::read_to_string(arquivo).map_err(|e| {
                format!(
                    "Não foi possível ler o arquivo do token \"{}\": {e}",
                    arquivo.display()
                )
            })?;
            return Self::novo(&texto, OrigemToken::Arquivo)
                .map_err(|e| format!("{e} (arquivo \"{}\")", arquivo.display()));
        }
        Err("Sem token: rode pelo systemd com LoadCredentialEncrypted=nota-token, ou passe --token-arquivo.".into())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn escrever(pasta: &Path, nome: &str, texto: &str) -> std::path::PathBuf {
        let caminho = pasta.join(nome);
        std::fs::write(&caminho, texto).unwrap();
        caminho
    }

    #[test]
    fn a_credencial_do_systemd_vem_primeiro_e_o_fim_de_linha_some() {
        let pasta = tempfile::tempdir().unwrap();
        escrever(pasta.path(), "nota-token", "  nst_do_systemd \r\n\n");
        let arquivo = escrever(pasta.path(), "t.txt", "nst_do_arquivo\n");
        let token = TokenServico::ler(Some(pasta.path()), Some(&arquivo)).unwrap();
        assert_eq!(token.valor(), "nst_do_systemd");
        assert_eq!(token.origem, OrigemToken::Systemd);
        assert_eq!(token.origem.nome(), "systemd");
    }

    #[test]
    fn sem_a_credencial_vale_o_token_arquivo() {
        let pasta = tempfile::tempdir().unwrap();
        let arquivo = escrever(pasta.path(), "t.txt", "nst_do_arquivo\n");
        for credenciais in [None, Some(pasta.path()), Some(Path::new(""))] {
            let token = TokenServico::ler(credenciais, Some(&arquivo)).unwrap();
            assert_eq!(token.valor(), "nst_do_arquivo");
            assert_eq!(token.origem.nome(), "arquivo");
        }
    }

    #[test]
    fn sem_nenhum_dos_dois_o_erro_e_claro() {
        let pasta = tempfile::tempdir().unwrap();
        for credenciais in [None, Some(pasta.path())] {
            let erro = TokenServico::ler(credenciais, None).unwrap_err();
            assert_eq!(
                erro,
                "Sem token: rode pelo systemd com LoadCredentialEncrypted=nota-token, ou passe --token-arquivo."
            );
        }
    }

    #[test]
    fn token_vazio_ou_arquivo_ausente_e_erro_e_o_valor_nao_aparece_no_debug() {
        let pasta = tempfile::tempdir().unwrap();
        escrever(pasta.path(), "nota-token", " \n");
        assert!(
            TokenServico::ler(Some(pasta.path()), None)
                .unwrap_err()
                .contains("vazio")
        );
        let erro = TokenServico::ler(None, Some(&pasta.path().join("nao-existe"))).unwrap_err();
        assert!(erro.contains("nao-existe"), "{erro}");
        let token = TokenServico::novo("nst_segredo", OrigemToken::Arquivo).unwrap();
        assert!(!format!("{token:?}").contains("nst_segredo"));
    }
}
