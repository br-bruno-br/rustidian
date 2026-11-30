//! Onde o `nota` guarda o estado do aparelho headless, sempre FORA do cofre.
//!
//! - `sync.json`: a configuração da sync (servidor, nome do aparelho), sem segredo;
//! - `sync.redb`: o banco de estado do motor `nota-sync`;
//! - `token`: o token deste aparelho (o servidor o emitiu). É o único segredo em disco. Sozinho
//!   ele não lê nada (o conteúdo é cifrado com a chave K, que NUNCA vai para o disco), mas
//!   permite mexer no que está no servidor; por isso é gravado com permissão 0600 no Linux;
//! - `controle.json`: a porta TCP do canal de controle e o segredo local (0600), gravados
//!   pelo serviço enquanto ele roda.
//!
//! Sem `--estado`, a pasta é a do app (`paths::state_file`, uma por cofre); com `--estado <pasta>`
//! (ou a variável `NOTA_ESTADO`), são esses nomes dentro da pasta dada.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::sync::config::SyncFiles;

#[derive(Clone, Debug)]
pub struct Estado {
    pub sync: SyncFiles,
    pub token: PathBuf,
    pub controle: PathBuf,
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
            token: crate::paths::state_file(cofre, "nota-token", "txt").ok_or_else(sem_pasta)?,
            controle: crate::paths::state_file(cofre, "nota-controle", "json")
                .ok_or_else(sem_pasta)?,
        })
    }

    pub fn em(pasta: &Path) -> Self {
        Self {
            sync: SyncFiles {
                config: pasta.join("sync.json"),
                database: pasta.join("sync.redb"),
            },
            token: pasta.join("token"),
            controle: pasta.join("controle.json"),
        }
    }

    /// O token gravado por `conectar`.
    pub fn ler_token(&self) -> Result<Option<String>, String> {
        match std::fs::read_to_string(&self.token) {
            Ok(texto) => Ok(Some(texto.trim().to_owned()).filter(|t| !t.is_empty())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("Não foi possível ler o token do aparelho: {e}")),
        }
    }

    pub fn gravar_token(&self, token: &str) -> Result<(), String> {
        gravar_privado(&self.token, token.as_bytes())
            .map_err(|e| format!("Não foi possível gravar o token do aparelho: {e}"))
    }

    pub fn apagar_token(&self) -> Result<(), String> {
        match std::fs::remove_file(&self.token) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Não foi possível apagar o token do aparelho: {e}")),
        }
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
    fn o_token_vai_e_volta_e_some() {
        let pasta = tempfile::tempdir().unwrap();
        let estado = Estado::em(&pasta.path().join("novo"));
        assert_eq!(estado.ler_token().unwrap(), None);
        estado.gravar_token("nst_abc\n").unwrap();
        assert_eq!(estado.ler_token().unwrap().as_deref(), Some("nst_abc"));
        estado.apagar_token().unwrap();
        estado.apagar_token().unwrap();
        assert_eq!(estado.ler_token().unwrap(), None);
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
