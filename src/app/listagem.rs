//! C9: a busca de arquivos (Ctrl+O, links) e a árvore do explorador só são refeitas quando os
//! caminhos, ou para a busca os apelidos, mudam. A chave viaja junto com o que foi montado: quem
//! monta por qualquer caminho a atualiza.
use rustidian::{search::FileMatcher, vault::Vault};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    ops::{Deref, DerefMut},
};

/// Tudo o que a busca lê do cofre.
fn key(vault: &Vault) -> u64 {
    let mut hash = DefaultHasher::new();
    vault.notes.len().hash(&mut hash);
    for note in &vault.notes {
        note.path.hash(&mut hash);
        note.aliases.hash(&mut hash);
    }
    vault.attachments.hash(&mut hash);
    hash.finish()
}

pub(super) struct Files {
    matcher: FileMatcher,
    key: u64,
}

impl Files {
    pub(super) fn empty() -> Self {
        Self {
            matcher: FileMatcher::new(Vec::new()),
            key: 0,
        }
    }

    pub(super) fn from_vault(vault: &Vault) -> Self {
        Self {
            matcher: FileMatcher::from_vault(vault),
            key: key(vault),
        }
    }

    /// A busca montada ainda é a deste cofre.
    pub(super) fn is_current(&self, vault: &Vault) -> bool {
        self.key == key(vault)
    }
}

impl Deref for Files {
    type Target = FileMatcher;

    fn deref(&self) -> &FileMatcher {
        &self.matcher
    }
}

impl DerefMut for Files {
    fn deref_mut(&mut self) -> &mut FileMatcher {
        &mut self.matcher
    }
}
