//! O `SecretStore` do `nota` headless: a chave K SÓ na memória, o token num arquivo 0600.
//!
//! - `Secret::Key` (K): fica numa área de memória do processo e é zerada ao ser apagada
//!   (`delete`, ao trancar o serviço) e ao sair (`Drop`). Nunca vai para o disco.
//! - `Secret::Token`: o arquivo `token` da pasta de estado (veja `estado`).
//!
//! É o que permite reaproveitar `connect_vault` (conectar) e `start_for_vault` (o runner da
//! sync) sem keyring: nesta máquina não há D-Bus de sessão nem chaveiro.
//!
//! "Zerar" aqui é o melhor que dá sem crate novo: sobrescreve os bytes que a gente controla. A
//! cópia de K que o `ChaveCofre` do motor segura é dele e some quando o runner é derrubado.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::sync::secrets::{Secret, SecretStore, account};

use super::estado::Estado;

pub struct ArmazemHeadless {
    cofre: PathBuf,
    estado: Estado,
    chave: Mutex<Option<Vec<u8>>>,
}

/// Sobrescreve com zeros de um jeito que o otimizador não descarta.
fn zerar(bytes: &mut [u8]) {
    for byte in bytes.iter_mut() {
        *byte = 0;
    }
    std::hint::black_box(&*bytes);
}

impl ArmazemHeadless {
    pub fn novo(cofre: &Path, estado: &Estado) -> Self {
        Self {
            cofre: cofre.to_path_buf(),
            estado: estado.clone(),
            chave: Mutex::new(None),
        }
    }

    fn chave(&self) -> MutexGuard<'_, Option<Vec<u8>>> {
        self.chave.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A chave está na memória agora?
    pub fn tem_chave(&self) -> bool {
        self.chave().is_some()
    }

    fn qual(&self, conta: &str) -> Result<Secret, String> {
        [Secret::Key, Secret::Token]
            .into_iter()
            .find(|secret| account(&self.cofre, *secret) == conta)
            .ok_or_else(|| "segredo desconhecido para este cofre".to_owned())
    }
}

impl SecretStore for ArmazemHeadless {
    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, String> {
        match self.qual(account)? {
            Secret::Key => Ok(self.chave().clone()),
            Secret::Token => Ok(self.estado.ler_token()?.map(String::into_bytes)),
        }
    }

    fn set(&self, account: &str, value: &[u8]) -> Result<(), String> {
        match self.qual(account)? {
            Secret::Key => {
                if let Some(mut antiga) = self.chave().replace(value.to_vec()) {
                    zerar(&mut antiga);
                }
                Ok(())
            }
            Secret::Token => {
                let token = std::str::from_utf8(value)
                    .map_err(|_| "O token não é texto UTF-8.".to_owned())?;
                self.estado.gravar_token(token)
            }
        }
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        match self.qual(account)? {
            Secret::Key => {
                if let Some(mut chave) = self.chave().take() {
                    zerar(&mut chave);
                }
                Ok(())
            }
            Secret::Token => self.estado.apagar_token(),
        }
    }
}

impl Drop for ArmazemHeadless {
    fn drop(&mut self) {
        if let Some(mut chave) = self.chave().take() {
            zerar(&mut chave);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_chave_fica_so_na_memoria_e_o_token_no_arquivo() {
        let pasta = tempfile::tempdir().unwrap();
        let estado = Estado::em(pasta.path());
        let cofre = Path::new("/algum/cofre");
        let armazem = ArmazemHeadless::novo(cofre, &estado);
        let chave = account(cofre, Secret::Key);
        let token = account(cofre, Secret::Token);

        assert_eq!(armazem.get(&chave).unwrap(), None);
        armazem.set(&chave, &[7; 32]).unwrap();
        armazem.set(&token, b"nst_x").unwrap();
        assert!(armazem.tem_chave());
        assert_eq!(armazem.get(&chave).unwrap(), Some(vec![7; 32]));
        assert_eq!(armazem.get(&token).unwrap(), Some(b"nst_x".to_vec()));
        for entrada in std::fs::read_dir(pasta.path()).unwrap().flatten() {
            let bytes = std::fs::read(entrada.path()).unwrap();
            assert!(!bytes.windows(32).any(|janela| janela == [7; 32]));
        }

        armazem.delete(&chave).unwrap();
        assert!(!armazem.tem_chave());
        assert_eq!(armazem.get(&chave).unwrap(), None);
        assert_eq!(armazem.get(&token).unwrap(), Some(b"nst_x".to_vec()));
        assert!(armazem.get("de outro cofre").is_err());
    }
}
