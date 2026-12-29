//! Estado local do sincronizador, num banco redb (fora do cofre).
//!
//! - `base`: por id, o que os dois lados tinham de acordo (`EntradaBase`);
//! - `remoto`: por id, a última versão que o servidor disse que existe (a "caixa de entrada":
//!   o que ainda não entrou na base fica pendente até ser resolvido);
//! - `diario`: as intenções do plano em andamento, na ordem, gravadas **antes** de cada efeito;
//! - `meta`: o cursor `seq` das mudanças já recebidas;
//! - `log`: o que foi recusado e por quê (sem conteúdo de nota).
//!
//! Cada mudança de estado importante é uma transação: o fim de uma intenção e a atualização
//! da base entram juntos ou não entram.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use redb::{
    Database, ReadOnlyDatabase, ReadableDatabase, ReadableTable, ReadableTableMetadata,
    TableDefinition, TableError,
};
use serde::{Deserialize, Serialize};

use crate::erro::ErroSync;
use crate::motor::{EntradaBase, Hash};
use crate::protocolo::ItemRemoto;

const BASE: TableDefinition<&str, &[u8]> = TableDefinition::new("base");
const REMOTO: TableDefinition<&str, &[u8]> = TableDefinition::new("remoto");
const DIARIO: TableDefinition<u64, &[u8]> = TableDefinition::new("diario");
const META: TableDefinition<&str, u64> = TableDefinition::new("meta");
const LOG: TableDefinition<u64, &str> = TableDefinition::new("log");

const META_FORMATO: &str = "formato";
const META_SEQ: &str = "seq";
const META_DIARIO_PROX: &str = "diario_prox";
const META_LOG_PROX: &str = "log_prox";
/// Versão do formato deste banco (tabelas e JSON de cada valor). Sobe só quando uma versão
/// antiga NÃO consegue mais ler o que a nova grava; mudança aditiva (campo novo com padrão,
/// chave nova no `meta`) não sobe. Um banco sem a marca é o formato 1 (o de antes da marca).
///
/// Sobe, por exemplo, ao acrescentar uma variante a [`Intencao`] (versão antiga não lê o
/// diário e para a sincronização toda), ou ao tirar/mudar o tipo de um campo. NÃO sobe ao
/// acrescentar um campo com `#[serde(default)]` (versão antiga ignora o que não conhece).
/// Quem lê banco antigo precisa de padrão para todo campo novo: `tests/formatos_sync.rs`
/// abre fixtures dos formatos já lançados e quebra se isso for esquecido.
pub const FORMATO_ESTADO: u64 = 1;
/// Começo da mensagem de `ErroSync::Estado` quando o banco é de uma versão mais nova.
/// (Variante própria quebraria os `match` exaustivos do app Android.)
pub const AVISO_ESTADO_MAIS_NOVO: &str =
    "o estado da sincronização foi gravado por uma versão mais nova do Rustidian (formato ";
/// Quantas linhas de log ficam guardadas.
const LOG_MAXIMO: u64 = 500;

/// Em que ponto está um envio. A fase `Enviado` só existe depois que o blob já está no servidor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FaseEnvio {
    Inicio,
    Enviado { hash_blob: String, hash_texto: Hash },
}

/// A intenção de um efeito, gravada no diário antes de o efeito acontecer. Carrega tudo o que
/// é preciso para **repetir** o efeito depois de uma queda sem duplicar nem perder nada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Intencao {
    Enviar {
        id: String,
        caminho: String,
        /// Versão do servidor sobre a qual esta publicação se apoia.
        vbase: u64,
        fase: FaseEnvio,
    },
    EnviarLapide {
        id: String,
        caminho: Option<String>,
        vbase: u64,
    },
    Baixar {
        id: String,
        caminho: String,
        rv: u64,
        hash_blob: String,
        hash_remoto: Hash,
        /// Hash que o arquivo tinha na varredura (`None`: não existia).
        esperado: Option<Hash>,
    },
    ApagarLocal {
        id: String,
        caminho: String,
        /// Versão remota que a lápide incorpora (`None`: não veio do servidor).
        rv: Option<u64>,
        esperado: Hash,
        /// A cópia de conflito deste arquivo não foi gravada: ele não vai para a lixeira.
        /// (Só é escrito quando vale; uma versão antiga ignora o campo.)
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        sem_copia: bool,
    },
    GravarConflito {
        caminho: String,
        nome: String,
        esperado: Hash,
    },
    BaixarComo {
        id: String,
        caminho_remoto: String,
        nome: String,
        rv: u64,
        hash_blob: String,
        hash_remoto: Hash,
    },
}

pub struct Estado {
    db: Database,
    /// Quantas transações de log já foram gravadas (contador de custo, para os testes).
    commits_de_log: AtomicU64,
}

fn est(e: impl std::fmt::Display) -> ErroSync {
    ErroSync::Estado(e.to_string())
}

fn ler_json<T: for<'de> Deserialize<'de>>(b: &[u8]) -> Result<T, ErroSync> {
    serde_json::from_slice(b).map_err(est)
}

fn json<T: Serialize>(v: &T) -> Result<Vec<u8>, ErroSync> {
    serde_json::to_vec(v).map_err(est)
}

impl Estado {
    /// Abre (ou cria) o banco de estado.
    ///
    /// Banco gravado por uma versão mais nova (`formato` maior que [`FORMATO_ESTADO`]): devolve
    /// `ErroSync::Estado` e **não escreve nada no arquivo**; quem chama deixa a sincronização
    /// parada com o aviso (nunca apaga nem recria o banco por causa disso).
    pub fn abrir(arquivo: &Path) -> Result<Self, ErroSync> {
        if let Some(pai) = arquivo.parent() {
            std::fs::create_dir_all(pai).map_err(est)?;
        }
        // Abrir um redb de verdade (`Database::create`) já regrava cabeçalho e alocador ao
        // abrir e ao fechar. Por isso o formato é conferido antes, numa abertura só de
        // leitura, que não mexe em byte nenhum. Se essa abertura falhar (arquivo novo, ou
        // que precisa de reparo), segue para a abertura normal e confere de novo.
        if arquivo.is_file()
            && let Ok(somente_leitura) = ReadOnlyDatabase::open(arquivo)
        {
            Self::conferir_formato(&somente_leitura)?;
        }
        let db = Database::create(arquivo).map_err(est)?;
        Self::conferir_formato(&db)?;
        let w = db.begin_write().map_err(est)?;
        {
            w.open_table(BASE).map_err(est)?;
            w.open_table(REMOTO).map_err(est)?;
            w.open_table(DIARIO).map_err(est)?;
            let mut m = w.open_table(META).map_err(est)?;
            // Marca o formato (banco novo, ou banco de antes da marca, que é o formato 1).
            if m.get(META_FORMATO).map_err(est)?.is_none() {
                m.insert(META_FORMATO, FORMATO_ESTADO).map_err(est)?;
            }
            w.open_table(LOG).map_err(est)?;
        }
        w.commit().map_err(est)?;
        Ok(Self {
            db,
            commits_de_log: AtomicU64::new(0),
        })
    }

    /// Lê a marca `formato` sem escrever. Sem tabela `meta` ou sem a chave: formato 1.
    fn conferir_formato(db: &impl ReadableDatabase) -> Result<(), ErroSync> {
        let r = db.begin_read().map_err(est)?;
        let formato = match r.open_table(META) {
            Ok(t) => t.get(META_FORMATO).map_err(est)?.map(|v| v.value()),
            Err(TableError::TableDoesNotExist(_)) => None,
            Err(e) => return Err(est(e)),
        };
        match formato {
            Some(f) if f > FORMATO_ESTADO => Err(ErroSync::Estado(format!(
                "{AVISO_ESTADO_MAIS_NOVO}{f}); atualize o programa"
            ))),
            _ => Ok(()),
        }
    }

    pub fn seq(&self) -> Result<u64, ErroSync> {
        let r = self.db.begin_read().map_err(est)?;
        let t = r.open_table(META).map_err(est)?;
        Ok(t.get(META_SEQ).map_err(est)?.map_or(0, |v| v.value()))
    }

    /// Guarda os itens que o servidor mandou (só se forem mais novos que o que já se sabe)
    /// e avança o cursor, tudo na mesma transação.
    pub fn guardar_remoto(&self, itens: &[ItemRemoto], seq: u64) -> Result<(), ErroSync> {
        let w = self.db.begin_write().map_err(est)?;
        {
            let mut t = w.open_table(REMOTO).map_err(est)?;
            for i in itens {
                let atual: Option<ItemRemoto> = match t.get(i.id.as_str()).map_err(est)? {
                    Some(v) => Some(ler_json(v.value())?),
                    None => None,
                };
                if atual.is_none_or(|a| i.versao > a.versao) {
                    t.insert(i.id.as_str(), json(i)?.as_slice()).map_err(est)?;
                }
            }
            let mut m = w.open_table(META).map_err(est)?;
            let atual = m.get(META_SEQ).map_err(est)?.map_or(0, |v| v.value());
            if seq > atual {
                m.insert(META_SEQ, seq).map_err(est)?;
            }
        }
        w.commit().map_err(est)
    }

    /// Atualiza só a "caixa de entrada" com o estado que um 409 revelou.
    pub fn guardar_item_remoto(&self, item: &ItemRemoto) -> Result<(), ErroSync> {
        let w = self.db.begin_write().map_err(est)?;
        {
            let mut t = w.open_table(REMOTO).map_err(est)?;
            let atual: Option<ItemRemoto> = match t.get(item.id.as_str()).map_err(est)? {
                Some(v) => Some(ler_json(v.value())?),
                None => None,
            };
            if atual.is_none_or(|a| item.versao > a.versao) {
                t.insert(item.id.as_str(), json(item)?.as_slice())
                    .map_err(est)?;
            }
        }
        w.commit().map_err(est)
    }

    pub fn base(&self) -> Result<BTreeMap<String, EntradaBase>, ErroSync> {
        let r = self.db.begin_read().map_err(est)?;
        let t = r.open_table(BASE).map_err(est)?;
        let mut m = BTreeMap::new();
        for linha in t.iter().map_err(est)? {
            let (k, v) = linha.map_err(est)?;
            m.insert(k.value().to_string(), ler_json(v.value())?);
        }
        Ok(m)
    }

    /// Uma entrada da base, pelo id.
    pub fn entrada(&self, id: &str) -> Result<Option<EntradaBase>, ErroSync> {
        let r = self.db.begin_read().map_err(est)?;
        let t = r.open_table(BASE).map_err(est)?;
        match t.get(id).map_err(est)? {
            Some(v) => Ok(Some(ler_json(v.value())?)),
            None => Ok(None),
        }
    }

    pub fn remotos(&self) -> Result<BTreeMap<String, ItemRemoto>, ErroSync> {
        let r = self.db.begin_read().map_err(est)?;
        let t = r.open_table(REMOTO).map_err(est)?;
        let mut m = BTreeMap::new();
        for linha in t.iter().map_err(est)? {
            let (k, v) = linha.map_err(est)?;
            m.insert(k.value().to_string(), ler_json(v.value())?);
        }
        Ok(m)
    }

    /// Grava (ou troca) uma entrada da base e, se vier, o estado remoto correspondente.
    pub fn gravar_base(
        &self,
        entrada: &EntradaBase,
        remoto: Option<&ItemRemoto>,
    ) -> Result<(), ErroSync> {
        let w = self.db.begin_write().map_err(est)?;
        Self::aplicar(&w, Some(entrada), remoto)?;
        w.commit().map_err(est)
    }

    fn aplicar(
        w: &redb::WriteTransaction,
        entrada: Option<&EntradaBase>,
        remoto: Option<&ItemRemoto>,
    ) -> Result<(), ErroSync> {
        if let Some(e) = entrada {
            let mut t = w.open_table(BASE).map_err(est)?;
            t.insert(e.id.as_str(), json(e)?.as_slice()).map_err(est)?;
        }
        if let Some(i) = remoto {
            let mut t = w.open_table(REMOTO).map_err(est)?;
            let atual: Option<ItemRemoto> = match t.get(i.id.as_str()).map_err(est)? {
                Some(v) => Some(ler_json(v.value())?),
                None => None,
            };
            if atual.is_none_or(|a| i.versao >= a.versao) {
                t.insert(i.id.as_str(), json(i)?.as_slice()).map_err(est)?;
            }
        }
        Ok(())
    }

    /// Grava o plano inteiro no diário, em ordem, numa transação só.
    pub fn gravar_plano(&self, plano: &[Intencao]) -> Result<(), ErroSync> {
        if plano.is_empty() {
            return Ok(());
        }
        let w = self.db.begin_write().map_err(est)?;
        {
            let mut m = w.open_table(META).map_err(est)?;
            let mut prox = m
                .get(META_DIARIO_PROX)
                .map_err(est)?
                .map_or(0, |v| v.value());
            let mut d = w.open_table(DIARIO).map_err(est)?;
            for i in plano {
                d.insert(prox, json(i)?.as_slice()).map_err(est)?;
                prox += 1;
            }
            m.insert(META_DIARIO_PROX, prox).map_err(est)?;
        }
        w.commit().map_err(est)
    }

    /// O diário pendente, na ordem em que foi gravado.
    pub fn diario(&self) -> Result<Vec<(u64, Intencao)>, ErroSync> {
        let r = self.db.begin_read().map_err(est)?;
        let t = r.open_table(DIARIO).map_err(est)?;
        let mut v = Vec::new();
        for linha in t.iter().map_err(est)? {
            let (k, val) = linha.map_err(est)?;
            v.push((k.value(), ler_json(val.value())?));
        }
        Ok(v)
    }

    pub fn diario_vazio(&self) -> Result<bool, ErroSync> {
        let r = self.db.begin_read().map_err(est)?;
        let t = r.open_table(DIARIO).map_err(est)?;
        t.is_empty().map_err(est)
    }

    /// Troca a intenção (muda de fase) sem terminá-la.
    pub fn atualizar_intencao(&self, chave: u64, i: &Intencao) -> Result<(), ErroSync> {
        let w = self.db.begin_write().map_err(est)?;
        {
            let mut d = w.open_table(DIARIO).map_err(est)?;
            d.insert(chave, json(i)?.as_slice()).map_err(est)?;
        }
        w.commit().map_err(est)
    }

    /// Termina a intenção: tira do diário e, na mesma transação, atualiza base e remoto.
    pub fn concluir(
        &self,
        chave: u64,
        base: Option<&EntradaBase>,
        remoto: Option<&ItemRemoto>,
    ) -> Result<(), ErroSync> {
        let w = self.db.begin_write().map_err(est)?;
        {
            let mut d = w.open_table(DIARIO).map_err(est)?;
            d.remove(chave).map_err(est)?;
        }
        Self::aplicar(&w, base, remoto)?;
        w.commit().map_err(est)
    }

    /// Termina uma `GravarConflito` que falhou e, na mesma transação, marca no diário as
    /// `ApagarLocal` pendentes do mesmo caminho: nem depois de uma queda o arquivo sai do lugar.
    pub fn concluir_sem_copia(&self, chave: u64, caminho: &str) -> Result<(), ErroSync> {
        let w = self.db.begin_write().map_err(est)?;
        {
            let mut d = w.open_table(DIARIO).map_err(est)?;
            d.remove(chave).map_err(est)?;
            let mut marcadas = Vec::new();
            for linha in d.iter().map_err(est)? {
                let (k, v) = linha.map_err(est)?;
                let mut intencao: Intencao = ler_json(v.value())?;
                if let Intencao::ApagarLocal {
                    caminho: c,
                    sem_copia,
                    ..
                } = &mut intencao
                    && c == caminho
                {
                    *sem_copia = true;
                    marcadas.push((k.value(), intencao));
                }
            }
            for (k, intencao) in marcadas {
                d.insert(k, json(&intencao)?.as_slice()).map_err(est)?;
            }
        }
        w.commit().map_err(est)
    }

    /// Registra uma recusa (sem conteúdo de nota). Guarda só as últimas `LOG_MAXIMO`.
    pub fn registrar(&self, linha: &str) -> Result<(), ErroSync> {
        self.registrar_varias(&[linha])
    }

    /// `registrar` de várias linhas numa transação só (um `fsync`, não um por linha).
    pub fn registrar_varias(&self, linhas: &[&str]) -> Result<(), ErroSync> {
        if linhas.is_empty() {
            return Ok(());
        }
        let w = self.db.begin_write().map_err(est)?;
        {
            let mut m = w.open_table(META).map_err(est)?;
            let mut prox = m.get(META_LOG_PROX).map_err(est)?.map_or(0, |v| v.value());
            let mut l = w.open_table(LOG).map_err(est)?;
            for linha in linhas {
                l.insert(prox, *linha).map_err(est)?;
                if prox >= LOG_MAXIMO {
                    l.remove(prox - LOG_MAXIMO).map_err(est)?;
                }
                prox += 1;
            }
            m.insert(META_LOG_PROX, prox).map_err(est)?;
        }
        w.commit().map_err(est)?;
        self.commits_de_log.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    #[doc(hidden)]
    pub fn commits_de_log(&self) -> u64 {
        self.commits_de_log.load(Ordering::Relaxed)
    }

    pub fn log(&self) -> Result<Vec<String>, ErroSync> {
        let r = self.db.begin_read().map_err(est)?;
        let t = r.open_table(LOG).map_err(est)?;
        let mut v = Vec::new();
        for linha in t.iter().map_err(est)? {
            v.push(linha.map_err(est)?.1.value().to_string());
        }
        Ok(v)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn item(id: &str, versao: u64) -> ItemRemoto {
        ItemRemoto {
            id: id.into(),
            versao,
            hash_blob: Some("h".into()),
            apagado: false,
            seq: versao,
        }
    }

    #[test]
    fn remoto_e_cursor_so_avancam() {
        let d = tempfile::tempdir().unwrap();
        let e = Estado::abrir(&d.path().join("s.redb")).unwrap();
        e.guardar_remoto(&[item("a", 3)], 3).unwrap();
        e.guardar_remoto(&[item("a", 2)], 2).unwrap();
        assert_eq!(e.remotos().unwrap()["a"].versao, 3);
        assert_eq!(e.seq().unwrap(), 3);
    }

    #[test]
    fn diario_sobrevive_a_reabrir_e_conclui_com_a_base() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.redb");
        let plano = vec![
            Intencao::EnviarLapide {
                id: "a".into(),
                caminho: None,
                vbase: 1,
            },
            Intencao::EnviarLapide {
                id: "b".into(),
                caminho: None,
                vbase: 2,
            },
        ];
        {
            let e = Estado::abrir(&p).unwrap();
            e.gravar_plano(&plano).unwrap();
        }
        let e = Estado::abrir(&p).unwrap();
        let pend = e.diario().unwrap();
        assert_eq!(pend.len(), 2);
        assert_eq!(pend[0].1, plano[0]);
        let entrada = EntradaBase {
            id: "a".into(),
            caminho: None,
            versao: 2,
            hash: None,
        };
        e.concluir(pend[0].0, Some(&entrada), None).unwrap();
        assert_eq!(e.diario().unwrap().len(), 1);
        assert_eq!(e.base().unwrap()["a"], entrada);
        assert!(!e.diario_vazio().unwrap());
    }

    fn bytes_de(p: &Path) -> Vec<u8> {
        std::fs::read(p).unwrap()
    }

    /// Grava `formato = f` no banco como uma versão futura faria.
    fn marcar_formato(p: &Path, f: u64) {
        let e = Estado::abrir(p).unwrap();
        let w = e.db.begin_write().unwrap();
        {
            let mut m = w.open_table(META).unwrap();
            m.insert(META_FORMATO, f).unwrap();
        }
        w.commit().unwrap();
    }

    #[test]
    fn banco_novo_recebe_a_marca_de_formato() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.redb");
        let e = Estado::abrir(&p).unwrap();
        let r = e.db.begin_read().unwrap();
        let t = r.open_table(META).unwrap();
        assert_eq!(
            t.get(META_FORMATO).unwrap().unwrap().value(),
            FORMATO_ESTADO
        );
    }

    #[test]
    fn banco_de_antes_da_marca_vira_formato_1_e_mantem_os_dados() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.redb");
        {
            let e = Estado::abrir(&p).unwrap();
            e.guardar_remoto(&[item("a", 3)], 3).unwrap();
            // Tira a marca: é como o banco gravado antes de ela existir.
            let w = e.db.begin_write().unwrap();
            {
                let mut m = w.open_table(META).unwrap();
                m.remove(META_FORMATO).unwrap();
            }
            w.commit().unwrap();
        }
        let e = Estado::abrir(&p).unwrap();
        assert_eq!(e.seq().unwrap(), 3);
        assert_eq!(e.remotos().unwrap()["a"].versao, 3);
        let r = e.db.begin_read().unwrap();
        let t = r.open_table(META).unwrap();
        assert_eq!(t.get(META_FORMATO).unwrap().unwrap().value(), 1);
    }

    #[test]
    fn formato_mais_novo_recusa_sem_escrever_nada() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.redb");
        {
            let e = Estado::abrir(&p).unwrap();
            e.guardar_remoto(&[item("a", 3)], 3).unwrap();
        }
        marcar_formato(&p, 99);
        let antes = bytes_de(&p);

        let erro = match Estado::abrir(&p) {
            Ok(_) => panic!("devia recusar um estado de formato mais novo"),
            Err(e) => e,
        };
        let ErroSync::Estado(msg) = &erro else {
            panic!("erro inesperado: {erro:?}");
        };
        assert_eq!(
            msg,
            "o estado da sincronização foi gravado por uma versão mais nova do Rustidian (formato 99); atualize o programa"
        );
        assert!(msg.starts_with(AVISO_ESTADO_MAIS_NOVO));
        assert!(
            bytes_de(&p) == antes,
            "o arquivo não pode mudar nem um byte"
        );

        // Tentar de novo (a cada ciclo) também não escreve.
        assert!(Estado::abrir(&p).is_err());
        assert!(bytes_de(&p) == antes);
    }

    #[test]
    fn formato_igual_ao_suportado_abre() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.redb");
        marcar_formato(&p, FORMATO_ESTADO);
        assert!(Estado::abrir(&p).is_ok());
    }

    /// A13, equivalência: várias linhas de uma vez deixam o log como uma a uma, também na
    /// volta do limite.
    #[test]
    fn registrar_varias_e_o_mesmo_que_uma_a_uma() {
        let d = tempfile::tempdir().unwrap();
        let uma = Estado::abrir(&d.path().join("uma.redb")).unwrap();
        let juntas = Estado::abrir(&d.path().join("juntas.redb")).unwrap();
        let linhas: Vec<String> = (0..LOG_MAXIMO + 37).map(|n| format!("l{n}")).collect();
        for l in &linhas {
            uma.registrar(l).unwrap();
        }
        let refs: Vec<&str> = linhas.iter().map(String::as_str).collect();
        for parte in refs.chunks(91) {
            juntas.registrar_varias(parte).unwrap();
        }
        juntas.registrar_varias(&[]).unwrap();
        assert_eq!(uma.log().unwrap(), juntas.log().unwrap());
        assert_eq!(juntas.commits_de_log(), refs.chunks(91).count() as u64);
    }

    #[test]
    fn log_fica_limitado() {
        let d = tempfile::tempdir().unwrap();
        let e = Estado::abrir(&d.path().join("s.redb")).unwrap();
        for n in 0..(LOG_MAXIMO + 10) {
            e.registrar(&format!("linha {n}")).unwrap();
        }
        let l = e.log().unwrap();
        assert_eq!(l.len() as u64, LOG_MAXIMO);
        assert_eq!(l.last().unwrap(), &format!("linha {}", LOG_MAXIMO + 9));
    }
}
