//! Os "serviços" do app: o que as telas usam e que vive enquanto o app está aberto.
//! O cofre aberto e a sincronização (R7b-3: configuração, ciclo numa thread e o estado que a
//! tela de Sincronizar mostra). As telas leem tudo pelo mesmo contexto
//! (`use_context::<Servicos>()`).

use std::path::PathBuf;

use crate::logica::agenda::Tempos;
use crate::logica::ajustes::Arquivos;
use crate::logica::cofre::Cofre;
use crate::logica::local::{Local, amarrar_estado, local_do_cofre, pasta_de_estado};
use crate::logica::sincronia::Sincronia;

const AVISO_RECOMECOU: &str = "O controle da sincronização foi recomeçado, porque a pasta das notas \
     mudou, está sem notas ou ele é de uma versão anterior do app. O próximo ciclo junta o que há \
     aqui com o que há no servidor, sem apagar nada lá; nota apagada aqui e ainda não enviada pode \
     voltar.";

#[derive(Clone, PartialEq, Eq)]
pub struct Servicos {
    pub cofre: Cofre,
    /// Aviso sobre a pasta do cofre (reserva, notas nas duas, pasta trocada) para a lista mostrar.
    pub aviso: Option<String>,
    /// A sincronização deste cofre.
    pub sync: Sincronia,
    /// A pasta de estado do app (fora do cofre).
    pub arquivos: Arquivos,
}

impl Servicos {
    /// Abre o cofre do aparelho. O erro vem em português, pronto para a tela.
    pub fn abrir() -> Result<Self, String> {
        Self::de_local_com_estado(local_do_cofre(), pasta_de_estado())
    }

    /// Para testes e prints: o estado da sincronização fica ao lado do cofre.
    #[cfg(test)]
    pub fn de_local(local: Local) -> Result<Self, String> {
        let estado = local.raiz.with_file_name("estado-sync");
        Self::de_local_com_estado(local, estado)
    }

    pub fn de_local_com_estado(local: Local, estado: PathBuf) -> Result<Self, String> {
        let cofre = Cofre::abrir(local.raiz.clone()).map_err(|e| {
            format!(
                "Não consegui abrir a pasta do cofre ({}): {}",
                local.raiz.display(),
                crate::logica::cofre::explicar(&e)
            )
        })?;
        // Antes de a sincronização existir: controle de outra pasta, ou de uma esvaziada, apagaria
        // notas no servidor. Se não der para descartá-lo, o app abre com a sincronização impedida.
        let arquivos = Arquivos::em(estado.clone());
        let (sync, da_sync) = match amarrar_estado(&estado, &local.raiz) {
            Ok(descartou) => (
                Sincronia::nova(cofre.clone(), arquivos.clone(), Tempos::default()),
                descartou.then(|| AVISO_RECOMECOU.to_string()),
            ),
            Err(e) => {
                let motivo = format!(
                    "Sincronização desligada nesta abertura: não consegui descartar o controle \
                     antigo dela ({}). Suas notas continuam aqui e nada foi apagado. Feche e abra \
                     o app para tentar de novo.",
                    crate::logica::cofre::explicar(&e)
                );
                (
                    Sincronia::impedida(
                        cofre.clone(),
                        arquivos.clone(),
                        Tempos::default(),
                        motivo.clone(),
                    ),
                    Some(motivo),
                )
            }
        };
        let avisos: Vec<String> = local.aviso.into_iter().chain(da_sync).collect();
        let aviso = (!avisos.is_empty()).then(|| avisos.join(" "));
        Ok(Self {
            cofre,
            aviso,
            sync,
            arquivos,
        })
    }
}
