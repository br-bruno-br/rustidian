//! Onde o `nota` guarda o estado do aparelho headless, sempre FORA do cofre.
//!
//! - `sync.json`: a configuração da sync (servidor, nome do aparelho), sem segredo;
//! - `sync.redb`: o banco de estado do motor `nota-sync`;
//! - `controle.json`: a porta TCP do canal de controle e o segredo local (0600), gravados
//!   pelo serviço enquanto ele roda;
//! - `http-tokens.json`: os tokens do HTTP somente leitura, só como SHA-256 (0600; `tokens_http.rs`).
//!
//! Nenhum segredo vive aqui: nem K nem o token do aparelho. O token vem do systemd (`token.rs`) e
//! fica só na memória do serviço. Um arquivo `token` que uma versão antiga deixou nesta pasta é
//! ignorado (`token_antigo_existe` serve só para avisar).
//!
//! Sem `--estado`, a pasta é a do app (`paths::state_file`, uma por cofre); com `--estado <pasta>`
//! (ou a variável `NOTA_ESTADO`), são esses nomes dentro da pasta dada.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::sync::config::SyncFiles;

#[derive(Clone, Debug)]
pub struct Estado {
    pub sync: SyncFiles,
    /// O arquivo `token` de versões antigas. NUNCA é lido; só se avisa que ele existe.
    token_antigo: PathBuf,
    pub controle: PathBuf,
    /// Os tokens do HTTP somente leitura (só hashes): `http-tokens.json`, 0600.
    pub http_tokens: PathBuf,
}

impl Estado {
    /// `pasta` é o `--estado`; sem ele, a pasta de estado do app para este cofre.
    pub fn para(cofre: Option<&Path>, pasta: Option<&Path>) -> Result<Self, String> {
        if let Some(pasta) = pasta {
            return Ok(Self::em(pasta));
        }
        let cofre = cofre.ok_or("Informe o cofre (--cofre) ou a pasta de estado (--estado).")?;
        let sem_pasta = || "O sistema não tem pasta de estado; use --estado <pasta>.".to_owned();
        Ok(Self {
            sync: SyncFiles::for_vault(cofre).ok_or_else(sem_pasta)?,
            token_antigo: crate::paths::state_file(cofre, "nota-token", "txt")
                .ok_or_else(sem_pasta)?,
            controle: crate::paths::state_file(cofre, "nota-controle", "json")
                .ok_or_else(sem_pasta)?,
            http_tokens: crate::paths::state_file(cofre, "nota-http-tokens", "json")
                .ok_or_else(sem_pasta)?,
        })
    }

    pub fn em(pasta: &Path) -> Self {
        Self {
            sync: SyncFiles {
                config: pasta.join("sync.json"),
                database: pasta.join("sync.redb"),
            },
            token_antigo: pasta.join("token"),
            controle: pasta.join("controle.json"),
            http_tokens: pasta.join("http-tokens.json"),
        }
    }

    /// Existe um arquivo `token` antigo (de antes do systemd-creds)? Ele não é lido, só avisado.
    pub fn token_antigo(&self) -> Option<&Path> {
        self.token_antigo.is_file().then_some(&*self.token_antigo)
    }
}

/// Grava `bytes` em `caminho` por um arquivo temporário (nunca meio arquivo), legível só pelo
/// dono no Linux (0600; a pasta de estado, 0700). No Windows a pasta do usuário já é privada.
pub fn gravar_privado(caminho: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let pai = caminho.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "caminho sem pasta")
    })?;
    let existia = pai.is_dir();
    std::fs::create_dir_all(pai)?;
    #[cfg(unix)]
    if !existia {
        // Só a pasta que o `nota` acabou de criar; pasta já existente não é mexida.
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(pai, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = existia;
    // `NamedTempFile` já nasce 0600 no Linux; o `set_permissions` deixa isso explícito.
    let mut temporario = tempfile::NamedTempFile::new_in(pai)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temporario
            .as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    temporario.write_all(bytes)?;
    temporario.as_file().sync_all()?;
    temporario.persist(caminho).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn um_token_antigo_so_e_avisado_nunca_lido() {
        let pasta = tempfile::tempdir().unwrap();
        let estado = Estado::em(pasta.path());
        assert_eq!(estado.token_antigo(), None);
        std::fs::write(pasta.path().join("token"), "nst_antigo").unwrap();
        assert_eq!(
            estado.token_antigo(),
            Some(pasta.path().join("token").as_path())
        );
    }

    #[cfg(unix)]
    #[test]
    fn o_arquivo_privado_so_para_o_dono() {
        use std::os::unix::fs::PermissionsExt;
        let pasta = tempfile::tempdir().unwrap();
        let caminho = pasta.path().join("estado/segredo");
        gravar_privado(&caminho, b"x").unwrap();
        let modo = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(modo(&caminho), 0o600);
        assert_eq!(modo(caminho.parent().unwrap()), 0o700);
    }

    #[test]
    fn sem_cofre_nem_pasta_e_erro_claro() {
        assert!(Estado::para(None, None).is_err());
        let pasta = tempfile::tempdir().unwrap();
        let estado = Estado::para(None, Some(pasta.path())).unwrap();
        assert_eq!(estado.sync.config, pasta.path().join("sync.json"));
    }
}
