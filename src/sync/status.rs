//! What the sync thread tells the window, and the words the status bar uses for it.

use chrono::NaiveDateTime;
use nota_sync::{Etapa, Progresso};

use crate::copias::tamanho_legivel;
use crate::i18n::{contagem, t};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// The thread is opening its state; no cycle has finished yet.
    #[default]
    Starting,
    Syncing,
    Synced,
    /// The server could not be reached. The app works as usual; the cycle is tried again later.
    Offline,
    /// A cycle stopped on something that retrying will not fix by itself.
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncStatus {
    pub phase: Phase,
    /// When the last cycle that reached the server finished (local time).
    pub last_sync: Option<NaiveDateTime>,
    /// Files named `... (conflito <device> <date>).md` in the vault.
    pub conflicts: Vec<String>,
    /// What the last cycle left out and why (invalid names, files over 50 MiB, ...).
    pub refused: Vec<String>,
    /// The message behind `Phase::Failed`.
    pub error: Option<String>,
    /// Why the server could not be reached, for `Phase::Offline`.
    pub offline_reason: Option<String>,
    /// `(deletions, files)` of a cycle stopped by the mass-deletion guard.
    pub mass_deletion: Option<(usize, usize)>,
    /// Cycles finished so far.
    pub cycles: u64,
    /// Counts the cycles after which the vault's files were different on disk.
    pub vault_changed: u64,
    /// How far the running cycle is (or where the last one ended).
    pub progress: Progresso,
    /// The last cycle that sent, received or removed something.
    pub last_transfer: Option<Transfer>,
}

/// What a cycle moved, for "Última transferência".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub at: NaiveDateTime,
    pub sent: usize,
    pub received: usize,
    pub removed: usize,
    /// Conflict copies written.
    pub conflicts: usize,
    pub bytes_sent: u64,
    pub bytes_received: u64,
    /// The cycle stopped half way (network): the next one goes on counting from here.
    pub partial: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Busy,
    Attention,
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub text: String,
    pub tone: Tone,
}

impl SyncStatus {
    /// One short phrase for the status bar. Priority: syncing, error, offline, conflicts, synced.
    pub fn label(&self) -> Label {
        let (text, tone) = match self.phase {
            Phase::Starting | Phase::Syncing => (
                match self.percent() {
                    Some(percent) => format!("Sincronizando {percent}%"),
                    None => "Sincronizando…".to_owned(),
                },
                Tone::Busy,
            ),
            Phase::Failed => ("Erro de sincronização".to_owned(), Tone::Bad),
            Phase::Offline => ("Sem conexão".to_owned(), Tone::Attention),
            Phase::Synced if !self.conflicts.is_empty() => (
                format!(
                    "{} conflito{}",
                    self.conflicts.len(),
                    if self.conflicts.len() == 1 { "" } else { "s" }
                ),
                Tone::Attention,
            ),
            Phase::Synced => (
                match self.last_sync {
                    Some(time) => format!("Sincronizado {}", time.format("%H:%M")),
                    None => "Sincronizado".to_owned(),
                },
                Tone::Good,
            ),
        };
        Label { text, tone }
    }

    /// How much of the running cycle's work is done. `None` when no cycle runs, or while it is not
    /// known how much there is to do. 100 is never shown before the cycle ends.
    pub fn percent(&self) -> Option<u8> {
        let p = &self.progress;
        (self.phase == Phase::Syncing && p.total > 0)
            .then(|| (p.feitos * 100 / p.total).min(99) as u8)
    }

    /// What the running cycle is doing: "Enviando notas: 45 de 176".
    pub fn stage(&self) -> String {
        let p = &self.progress;
        let counted =
            |text: &str, done: usize, all: usize| format!("{}: {done} {} {all}", t(text), t("of"));
        match p.etapa {
            Etapa::Consultando => t("Asking the server what changed…").to_owned(),
            Etapa::Lendo => t("Reading the vault…").to_owned(),
            Etapa::Recebendo => counted("Receiving notes", p.recebidos, p.a_receber),
            Etapa::Enviando => counted("Sending notes", p.enviados, p.a_enviar),
            Etapa::Gravando => t("Writing to the vault…").to_owned(),
        }
    }

    /// The line under the bar: "132 passos restantes · 1,2 MB enviados".
    pub fn stage_detail(&self) -> String {
        let p = &self.progress;
        let left = p.total.saturating_sub(p.feitos);
        let mut parts = vec![contagem(left, "passo restante", "passos restantes")];
        if p.bytes_enviados > 0 {
            parts.push(format!(
                "{} {}",
                tamanho_legivel(p.bytes_enviados),
                t("sent")
            ));
        }
        if p.bytes_recebidos > 0 {
            parts.push(format!(
                "{} {}",
                tamanho_legivel(p.bytes_recebidos),
                t("received")
            ));
        }
        parts.join(" · ")
    }

    /// After a cycle that went well: "Última sincronização 10:42:07 · 176 arquivos conferidos".
    pub fn checked_text(&self) -> Option<String> {
        let time = self.last_sync.filter(|_| self.phase == Phase::Synced)?;
        Some(format!(
            "{} {} · {}",
            t("Last sync"),
            time.format("%H:%M:%S"),
            contagem(
                self.progress.no_cofre,
                "arquivo conferido",
                "arquivos conferidos"
            )
        ))
    }

    /// "Última transferência 03:50: 176 enviadas, 0 recebidas (1,2 MB)".
    pub fn transfer_text(&self) -> Option<String> {
        let last = self.last_transfer.as_ref()?;
        let mut text = format!(
            "{} {}: {}, {}",
            t("Last transfer"),
            last.at.format("%d/%m %H:%M"),
            contagem(last.sent, "enviada", "enviadas"),
            contagem(last.received, "recebida", "recebidas"),
        );
        if last.removed > 0 {
            text.push_str(&format!(
                ", {}",
                contagem(last.removed, "apagada", "apagadas")
            ));
        }
        if last.conflicts > 0 {
            text.push_str(&format!(
                ", {}",
                contagem(last.conflicts, "cópia de conflito", "cópias de conflito")
            ));
        }
        let bytes = last.bytes_sent + last.bytes_received;
        if bytes > 0 {
            text.push_str(&format!(" ({})", tamanho_legivel(bytes)));
        }
        Some(text)
    }

    /// The text of the mass-deletion stop, for the details window.
    pub fn mass_deletion_text(&self) -> Option<String> {
        self.mass_deletion.map(|(deletions, files)| {
            format!(
                "Esta sincronização apagaria {deletions} de {files} arquivos sincronizados do servidor. O cofre parece vazio ou o disco dele não está montado, então nada foi enviado. Se você apagou mesmo, permita uma vez."
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn at(hour: u32, minute: u32) -> Option<NaiveDateTime> {
        NaiveDate::from_ymd_opt(2026, 11, 15)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
    }

    #[test]
    fn labels_follow_the_priority() {
        let mut status = SyncStatus::default();
        assert_eq!(status.label().text, "Sincronizando…");
        status.phase = Phase::Synced;
        status.last_sync = at(9, 5);
        assert_eq!(status.label().text, "Sincronizado 09:05");
        assert_eq!(status.label().tone, Tone::Good);
        status.conflicts = vec!["a (conflito pc 2026-11-15 0905).md".into()];
        assert_eq!(status.label().text, "1 conflito");
        status
            .conflicts
            .push("b (conflito pc 2026-11-15 0905).md".into());
        assert_eq!(status.label().text, "2 conflitos");
        status.phase = Phase::Offline;
        assert_eq!(status.label().text, "Sem conexão");
        status.phase = Phase::Failed;
        assert_eq!(status.label().text, "Erro de sincronização");
        assert_eq!(status.label().tone, Tone::Bad);
        status.phase = Phase::Syncing;
        assert_eq!(status.label().text, "Sincronizando…");
    }

    #[test]
    fn the_percentage_counts_steps_and_never_says_100_while_running() {
        let mut status = SyncStatus {
            phase: Phase::Syncing,
            ..SyncStatus::default()
        };
        assert_eq!(status.percent(), None);
        assert_eq!(status.label().text, "Sincronizando…");
        assert_eq!(status.stage(), "Perguntando ao servidor o que mudou…");
        status.progress = Progresso {
            etapa: Etapa::Enviando,
            feitos: 45,
            total: 176,
            enviados: 45,
            a_enviar: 176,
            bytes_enviados: 340 * 1024,
            ..Progresso::default()
        };
        assert_eq!(status.percent(), Some(25));
        assert_eq!(status.label().text, "Sincronizando 25%");
        assert_eq!(status.stage(), "Enviando notas: 45 de 176");
        assert_eq!(
            status.stage_detail(),
            "131 passos restantes · 340 KB enviados"
        );
        status.progress.feitos = 176;
        assert_eq!(status.percent(), Some(99));
        assert_eq!(status.checked_text(), None);
        status.phase = Phase::Offline;
        assert_eq!(status.percent(), None);
        assert_eq!(status.label().text, "Sem conexão");
    }

    #[test]
    fn after_a_cycle_the_texts_say_what_was_checked_and_moved() {
        let status = SyncStatus {
            phase: Phase::Synced,
            last_sync: at(10, 42),
            progress: Progresso {
                no_cofre: 176,
                ..Progresso::default()
            },
            last_transfer: Some(Transfer {
                at: at(3, 50).unwrap(),
                sent: 176,
                received: 0,
                removed: 1,
                conflicts: 2,
                bytes_sent: 340 * 1024,
                bytes_received: 0,
                partial: false,
            }),
            ..SyncStatus::default()
        };
        assert_eq!(
            status.checked_text().unwrap(),
            "Última sincronização 10:42:00 · 176 arquivos conferidos"
        );
        assert_eq!(
            status.transfer_text().unwrap(),
            "Última transferência 15/11 03:50: 176 enviadas, 0 recebidas, 1 apagada, 2 cópias de conflito (340 KB)"
        );
    }

    #[test]
    fn mass_deletion_text_says_what_was_held_back() {
        let status = SyncStatus {
            mass_deletion: Some((25, 30)),
            ..SyncStatus::default()
        };
        let text = status.mass_deletion_text().unwrap();
        assert!(text.contains("25 de 30") && text.contains("nada foi enviado"));
        assert!(SyncStatus::default().mass_deletion_text().is_none());
    }
}
