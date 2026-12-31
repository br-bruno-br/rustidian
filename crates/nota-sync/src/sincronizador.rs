//! O executor: varre o cofre, deixa o motor decidir e aplica as ações com segurança.
//!
//! Ordem de um ciclo:
//! 1. **Retomar** o diário (intenções que ficaram no meio por queda de rede ou de processo).
//! 2. **Puxar** as mudanças do servidor para a caixa de entrada (`remoto`) e avançar o cursor.
//! 3. **Varrer** o cofre e **decifrar** o que o servidor tem de novo (a caixa de entrada
//!    menos o que a base já incorpora).
//! 4. **Decidir** com `motor::reconciliar`.
//! 5. Gravar o **plano inteiro no diário** e só então aplicar, uma intenção por vez; cada
//!    intenção termina junto com a atualização da base, numa transação.
//!
//! Regras de segurança dos efeitos:
//! - escrita atômica (temporário + rename), conferindo antes que o arquivo não mudou desde a
//!   varredura; só se sobrescreve sem cópia o que é igual à base (o que os dois lados já tinham):
//!   qualquer outra coisa precisa existir antes como cópia de conflito, senão fica como está;
//! - o que existe no disco e não foi lido (ver `Varredura::retidos`) não vira exclusão;
//! - apagar é mover para `.trash/`;
//! - todo caminho que sai de `decifrar` passa de novo por `caminho_valido` e o id tem de bater;
//! - nenhum componente do caminho pode ser symlink.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

use chrono::NaiveDateTime;
use nota_cripto::{ChaveCofre, Erro as ErroCripto, IdArquivo, VERSAO_BLOB};

use crate::caminhos::{caminho_valido, dobrar, eh_ignorado, eh_temporario_do_app, nome_conflito};
use crate::cofre::{self, hash_de};
use crate::erro::ErroSync;
use crate::estado::{Estado, FaseEnvio, Intencao};
use crate::motor::{self, Acao, EntradaBase, EstadoBase, EstadoLocal, Hash, MudancaRemota};
use crate::protocolo::{Conflito409, ItemRemoto, hex64, sha256_hex};
use crate::remoto::Remoto;

/// Conteúdo até este tamanho fica em memória entre a decifragem e a escrita.
const CACHE_MAXIMO: usize = 1024 * 1024;
/// Limite da guarda contra exclusão em massa (cofre vazio ou desmontado).
const MASSA_MINIMA: usize = 20;

/// Por que um blob baixado do servidor não foi aceito.
enum Recusa {
    /// O blob foi gravado por uma versão MAIS NOVA do formato (outro aparelho já atualizou).
    /// Não é defeito do blob: é este programa que está velho. O item fica pendente e nada
    /// é feito com ele (nem baixar, nem enviar por cima, nem apagar) até atualizar.
    MaisNova(u8),
    /// Temporário do app que uma versão antiga publicou como nota: nunca vem para o cofre.
    Temporario(String),
    /// Adulterado, caminho perigoso, id que não bate etc.: recusa permanente deste blob.
    Outra(String),
    /// O servidor não tem o blob agora; pode voltar a ter (backup restaurado).
    Ausente(String),
}

impl Recusa {
    fn texto(self) -> String {
        match self {
            Recusa::MaisNova(f) => format!("blob gravado por uma versão mais nova (formato {f})"),
            Recusa::Temporario(c) => format!("{c}: temporário, não é baixado"),
            Recusa::Outra(m) | Recusa::Ausente(m) => m,
        }
    }
}

/// O aviso que a tela e o `nota estado` mostram. Sem conteúdo de nota: só o caminho.
fn aviso_versao_mais_nova(caminho: Option<&str>, id: &str, formato: u8) -> String {
    let quem = match caminho {
        Some(c) => format!("a nota \"{c}\""),
        None => format!("uma nota (item {})", &id[..8.min(id.len())]),
    };
    format!(
        "{quem} foi gravada por uma versão mais nova do Rustidian (formato {formato}); atualize o Rustidian. Ela fica como está e volta a sincronizar depois da atualização."
    )
}

/// Onde ficam as coisas deste aparelho.
#[derive(Debug, Clone)]
pub struct Opcoes {
    /// Pasta do cofre (tem de existir).
    pub cofre: PathBuf,
    /// Arquivo do banco de estado (redb). **Fora do cofre**: copiar o cofre não pode copiar o estado.
    pub estado: PathBuf,
    /// Nome do aparelho (entra no nome das cópias de conflito).
    pub aparelho: String,
}

/// O que um ciclo fez.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Relatorio {
    /// Intenções executadas (inclui as retomadas do diário).
    pub acoes: usize,
    pub enviados: usize,
    pub baixados: usize,
    pub conflitos: usize,
    pub apagados_local: usize,
    pub lapides: usize,
    /// O que foi recusado ou deixado para depois, e por quê (sem conteúdo de nota).
    pub recusados: Vec<String>,
    /// Caminhos (relativos ao cofre, com `/`, como estão no disco) que o ciclo gravou, copiou
    /// ou levou para a lixeira.
    pub alterados: Vec<String>,
}

/// Em que parte do ciclo ele está.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Etapa {
    /// Perguntando ao servidor o que mudou.
    #[default]
    Consultando,
    /// Lendo os arquivos do cofre.
    Lendo,
    /// Baixando e decifrando as notas novas do servidor.
    Recebendo,
    /// Enviando uma nota (ou o aviso de que ela foi apagada).
    Enviando,
    /// Gravando no cofre o que veio do servidor.
    Gravando,
}

/// O andamento de um ciclo. Um passo é uma nota baixada ou uma ação do plano; enquanto o plano
/// não existe, o total conta as notas a baixar, as gravações delas e as mudanças daqui.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progresso {
    pub etapa: Etapa,
    /// Passos prontos e o total. Total 0: ainda não se sabe, ou não há nada a fazer. A retomada
    /// de um ciclo interrompido é contada à parte, antes.
    pub feitos: usize,
    pub total: usize,
    /// Notas (e exclusões) enviadas, de quantas.
    pub enviados: usize,
    pub a_enviar: usize,
    /// Notas baixadas do servidor, de quantas.
    pub recebidos: usize,
    pub a_receber: usize,
    /// Bytes cifrados que já subiram e desceram neste ciclo.
    pub bytes_enviados: u64,
    pub bytes_recebidos: u64,
    /// Arquivos do cofre vistos pela varredura.
    pub no_cofre: usize,
    /// A nota em que o ciclo está (ao receber, a última baixada), quando se sabe o nome.
    pub caminho: Option<String>,
}

/// Função chamada a cada passo do ciclo, na thread dele. Tem de ser rápida e não pode mexer no
/// cofre.
pub type AoProgredir = Box<dyn FnMut(&Progresso) + Send>;

/// Função chamada logo antes de cada efeito (número da execução, intenção). Só para testes.
pub type GanchoEfeito = Box<dyn FnMut(usize, &Intencao) + Send>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Momento {
    Antes,
    Depois,
}

pub struct Sincronizador<R: Remoto> {
    opcoes: Opcoes,
    chave: ChaveCofre,
    remoto: R,
    estado: Estado,
    relogio: Box<dyn FnMut() -> NaiveDateTime + Send>,
    agora: NaiveDateTime,
    permitir_massa: bool,
    cache: HashMap<String, Vec<u8>>,
    rel: Relatorio,
    execucoes: usize,
    queda: Option<(usize, Momento)>,
    gancho_efeito: Option<GanchoEfeito>,
    progresso: Progresso,
    ao_progredir: Option<AoProgredir>,
    /// Blobs que este programa não sabe ler por serem de formato mais novo: id → (hash do
    /// blob, formato). Só na memória: evita baixar o mesmo blob a cada ciclo, e some quando
    /// o programa é atualizado e reiniciado.
    mais_novas: HashMap<String, (String, u8)>,
    /// Blobs recusados de vez (não abrem, caminho perigoso, id que não bate): id → (hash do
    /// blob, motivo). Só na memória, como `mais_novas`: o mesmo blob não é baixado de novo.
    recusas_permanentes: HashMap<String, (String, String)>,
    /// O hash de cada arquivo na última varredura: sem mudança, não é relido.
    lembrados: cofre::Lembrados,
    /// Recusas deste ciclo que vão para o log, numa transação só no fim dele.
    a_anotar: Vec<String>,
    /// As do ciclo anterior: já estão no log e não são gravadas de novo.
    anotadas: HashSet<String>,
    /// Itens que este programa não entende e que já foram para o log.
    nao_entendidos: HashSet<String>,
}

fn io(e: std::io::Error) -> ErroSync {
    ErroSync::from(e)
}

impl<R: Remoto> Sincronizador<R> {
    pub fn novo(opcoes: Opcoes, chave: ChaveCofre, remoto: R) -> Result<Self, ErroSync> {
        if !opcoes.cofre.is_dir() {
            return Err(ErroSync::Io(format!(
                "o cofre não é uma pasta: {}",
                opcoes.cofre.display()
            )));
        }
        let estado = Estado::abrir(&opcoes.estado)?;
        let mut relogio: Box<dyn FnMut() -> NaiveDateTime + Send> =
            Box::new(|| chrono::Local::now().naive_local());
        let agora = relogio();
        Ok(Self {
            opcoes,
            chave,
            remoto,
            estado,
            relogio,
            agora,
            permitir_massa: false,
            cache: HashMap::new(),
            rel: Relatorio::default(),
            execucoes: 0,
            queda: None,
            gancho_efeito: None,
            progresso: Progresso::default(),
            ao_progredir: None,
            mais_novas: HashMap::new(),
            recusas_permanentes: HashMap::new(),
            lembrados: cofre::Lembrados::default(),
            a_anotar: Vec::new(),
            anotadas: HashSet::new(),
            nao_entendidos: HashSet::new(),
        })
    }

    /// Troca o relógio (testes: tempo controlado).
    pub fn com_relogio(mut self, relogio: impl FnMut() -> NaiveDateTime + Send + 'static) -> Self {
        self.relogio = Box::new(relogio);
        self
    }

    /// Libera a guarda contra exclusão em massa (use só quando o usuário apagou de propósito).
    pub fn permitir_exclusao_em_massa(&mut self, permitir: bool) {
        self.permitir_massa = permitir;
    }

    /// O próximo ciclo relê e refaz o hash de todos os arquivos ("Sincronizar agora").
    pub fn conferir_tudo(&mut self) {
        self.lembrados.esquecer();
    }

    /// Quantos arquivos a última varredura leu.
    #[doc(hidden)]
    pub fn arquivos_lidos(&self) -> usize {
        self.lembrados.lidos()
    }

    pub fn remoto(&mut self) -> &mut R {
        &mut self.remoto
    }

    pub fn estado(&self) -> &Estado {
        &self.estado
    }

    /// Simula uma queda do processo na execução de número `n` (0, 1, ...) do próximo trecho:
    /// antes do efeito ou depois dele, mas sempre antes de a intenção terminar. Só para testes.
    #[doc(hidden)]
    pub fn injetar_queda(&mut self, n: usize, depois_do_efeito: bool) {
        self.execucoes = 0;
        self.queda = Some((
            n,
            if depois_do_efeito {
                Momento::Depois
            } else {
                Momento::Antes
            },
        ));
    }

    #[doc(hidden)]
    pub fn limpar_queda(&mut self) {
        self.queda = None;
    }

    /// Instala (ou tira) uma função chamada logo antes de cada efeito, depois da varredura:
    /// o teste mexe no cofre exatamente entre a decisão e a aplicação. Só para testes.
    #[doc(hidden)]
    pub fn definir_gancho_efeito(&mut self, gancho: Option<GanchoEfeito>) {
        self.gancho_efeito = gancho;
    }

    /// Instala (ou tira) quem acompanha o andamento dos ciclos.
    pub fn definir_ao_progredir(&mut self, ao_progredir: Option<AoProgredir>) {
        self.ao_progredir = ao_progredir;
    }

    /// `true` se este blob já foi recusado num ciclo anterior e não será baixado de novo.
    fn ja_recusado(&self, id: &str, hash_blob: &str) -> bool {
        self.mais_novas.get(id).is_some_and(|(h, _)| h == hash_blob)
            || self
                .recusas_permanentes
                .get(id)
                .is_some_and(|(h, _)| h == hash_blob)
    }

    /// O que o último ciclo fez até parar, quando ele terminou em erro (o que terminou bem
    /// devolveu o relatório dele).
    pub fn relatorio_parcial(&self) -> &Relatorio {
        &self.rel
    }

    /// Muda o andamento e avisa quem acompanha.
    fn progredir(&mut self, muda: impl FnOnce(&mut Progresso)) {
        muda(&mut self.progresso);
        if let Some(avisar) = self.ao_progredir.as_mut() {
            avisar(&self.progresso);
        }
    }

    fn carimbo(&self) -> String {
        self.agora.format("%Y-%m-%d %H%M").to_string()
    }

    fn carimbo_lixeira(&self) -> String {
        self.agora.format("%Y-%m-%d %H%M%S").to_string()
    }

    fn recusar(&mut self, motivo: String) {
        self.a_anotar.push(motivo.clone());
        self.rel.recusados.push(motivo);
    }

    /// Grava no log, numa transação, as recusas que não vieram já no ciclo anterior. Um ciclo
    /// interrompido (`completo` falso) não diz que o que ele não chegou a ver deixou de valer.
    fn anotar_recusas(&mut self, completo: bool) {
        let linhas = std::mem::take(&mut self.a_anotar);
        let novas: Vec<&str> = linhas
            .iter()
            .filter(|l| !self.anotadas.contains(*l))
            .map(String::as_str)
            .collect();
        if self.estado.registrar_varias(&novas).is_err() {
            return;
        }
        if completo {
            self.anotadas.clear();
        }
        self.anotadas.extend(linhas);
    }

    /// Um ciclo completo. Em caso de erro de rede ou de estado, o que já foi feito está
    /// registrado e o resto fica no diário para o próximo ciclo.
    pub fn ciclo(&mut self) -> Result<Relatorio, ErroSync> {
        self.agora = (self.relogio)();
        self.rel = Relatorio::default();
        self.progresso = Progresso::default();
        self.cache.clear();
        self.a_anotar.clear();

        let fim = self.passos_do_ciclo();
        self.anotar_recusas(fim.is_ok());
        fim.map(|()| std::mem::take(&mut self.rel))
    }

    fn passos_do_ciclo(&mut self) -> Result<(), ErroSync> {
        self.executar_diario()?;
        // O que ficou de um ciclo interrompido já foi; o trabalho deste começa a contar agora.
        self.progredir(|p| {
            p.feitos = 0;
            p.total = 0;
            p.etapa = Etapa::Consultando;
            p.caminho = None;
        });
        self.puxar()?;

        self.progredir(|p| p.etapa = Etapa::Lendo);
        let varredura =
            cofre::varrer_com_memoria(&self.opcoes.cofre, &mut self.lembrados).map_err(io)?;
        for r in &varredura.recusados {
            self.recusar(r.clone());
        }
        let mut locais = Vec::with_capacity(varredura.arquivos.len());
        for a in &varredura.arquivos {
            match self.chave.id_de(&a.caminho) {
                Ok(id) => locais.push(EstadoLocal {
                    caminho: a.caminho.clone(),
                    id: id.0,
                    hash: a.hash,
                }),
                Err(e) => self.recusar(format!("caminho sem id ({e}): {}", a.caminho)),
            }
        }

        let base = self.estado.base()?;
        let caixa = self.estado.remotos()?;
        // Itens em que NADA é feito neste ciclo. O que está no disco mas não foi lido (acima de
        // 50 MiB, travado, atalho) não é exclusão; o mesmo para um temporário do app que uma
        // versão antiga publicou e que ainda está aqui.
        let mut seguradas: BTreeSet<String> = BTreeSet::new();
        for caminho in &varredura.retidos {
            if let Ok(id) = self.chave.id_de(caminho) {
                seguradas.insert(id.0);
            }
        }
        for entrada in base.values().filter(|e| e.hash.is_some()) {
            let Some(c) = entrada.caminho.as_deref() else {
                continue;
            };
            if varredura.retem(c)
                || (eh_ignorado(c) && self.opcoes.cofre.join(self.real(c)).exists())
            {
                seguradas.insert(entrada.id.clone());
            }
        }
        let mut mudancas: Vec<MudancaRemota> = Vec::new();
        let mut blobs: BTreeMap<String, String> = BTreeMap::new();
        // O tamanho do trabalho, antes de o plano existir: cada nota a baixar conta duas vezes
        // (baixar e gravar); cada nota daqui que não é a da base, e cada exclusão, uma.
        let a_receber = caixa
            .values()
            .filter(|i| {
                i.versao > base.get(&i.id).map_or(0, |e| e.versao)
                    && !i.apagado
                    && !seguradas.contains(&i.id)
                    && i.hash_blob
                        .as_deref()
                        .is_some_and(|hash| !self.ja_recusado(&i.id, hash))
            })
            .count();
        let mudadas = locais
            .iter()
            .filter(|l| base.get(&l.id).and_then(|e| e.hash) != Some(l.hash))
            .count();
        let aqui: HashSet<&str> = locais.iter().map(|l| l.id.as_str()).collect();
        let nova = |id: &str, versao: u64| versao > base.get(id).map_or(0, |e| e.versao);
        let apagadas_la = caixa
            .values()
            .filter(|i| {
                i.apagado
                    && nova(&i.id, i.versao)
                    && aqui.contains(i.id.as_str())
                    && !seguradas.contains(&i.id)
            })
            .count();
        let apagadas_aqui = base
            .values()
            .filter(|e| {
                e.hash.is_some()
                    && !aqui.contains(e.id.as_str())
                    && !seguradas.contains(&e.id)
                    && !caixa.get(&e.id).is_some_and(|i| nova(&i.id, i.versao))
            })
            .count();
        let no_cofre = varredura.arquivos.len();
        self.progredir(|p| {
            p.no_cofre = no_cofre;
            p.a_receber = a_receber;
            p.total = 2 * a_receber + mudadas + apagadas_la + apagadas_aqui;
            if a_receber > 0 {
                p.etapa = Etapa::Recebendo;
            }
        });
        // Item em formato mais novo que este programa lê também é segurado: o motor não o vê
        // como mudança remota, então uma edição ou exclusão local sobre ele viraria publicação
        // por cima da versão nova.
        for item in caixa.values() {
            let versao_base = base.get(&item.id).map_or(0, |e| e.versao);
            if item.versao <= versao_base || seguradas.contains(&item.id) {
                continue;
            }
            if item.apagado {
                mudancas.push(MudancaRemota {
                    id: item.id.clone(),
                    versao: item.versao,
                    apagado: true,
                    caminho: base.get(&item.id).and_then(|e| e.caminho.clone()),
                    hash: None,
                });
                continue;
            }
            let Some(hash_blob) = item.hash_blob.clone() else {
                self.recusar(format!(
                    "item {} sem blob",
                    &item.id[..8.min(item.id.len())]
                ));
                continue;
            };
            let ja_sabida = self
                .mais_novas
                .get(&item.id)
                .filter(|(hash, _)| *hash == hash_blob)
                .map(|(_, formato)| *formato);
            let ja_recusada = self
                .recusas_permanentes
                .get(&item.id)
                .filter(|(hash, _)| *hash == hash_blob)
                .map(|(_, motivo)| motivo.clone());
            let lido = match (ja_sabida, ja_recusada) {
                (Some(formato), _) => Err(Recusa::MaisNova(formato)),
                (None, Some(motivo)) => Err(Recusa::Outra(motivo)),
                (None, None) => self.conteudo_remoto(&item.id, &hash_blob)?,
            };
            if !self.ja_recusado(&item.id, &hash_blob) {
                let nome = lido.as_ref().ok().map(|(caminho, _)| caminho.clone());
                self.progredir(|p| {
                    p.feitos += 1;
                    p.recebidos += 1;
                    p.caminho = nome;
                });
            }
            match lido {
                // Dentro de uma pasta que não deu para ler: fica pendente.
                Ok((caminho, _)) if varredura.retem(&caminho) => {
                    seguradas.insert(item.id.clone());
                }
                Ok((caminho, bytes)) => {
                    self.mais_novas.remove(&item.id);
                    mudancas.push(MudancaRemota {
                        id: item.id.clone(),
                        versao: item.versao,
                        apagado: false,
                        caminho: Some(caminho),
                        hash: Some(hash_de(&bytes)),
                    });
                    blobs.insert(item.id.clone(), hash_blob);
                    if bytes.len() <= CACHE_MAXIMO {
                        self.cache.insert(item.id.clone(), bytes);
                    }
                }
                Err(Recusa::MaisNova(formato)) => {
                    self.mais_novas
                        .insert(item.id.clone(), (hash_blob, formato));
                    let nome = base
                        .get(&item.id)
                        .and_then(|e| e.caminho.as_deref())
                        .or_else(|| {
                            locais
                                .iter()
                                .find(|l| l.id == item.id)
                                .map(|l| l.caminho.as_str())
                        })
                        .map(str::to_owned);
                    self.recusar(aviso_versao_mais_nova(nome.as_deref(), &item.id, formato));
                    seguradas.insert(item.id.clone());
                }
                Err(Recusa::Temporario(caminho)) => {
                    let entrada = EntradaBase {
                        id: item.id.clone(),
                        caminho: Some(caminho),
                        versao: item.versao,
                        hash: None,
                    };
                    self.estado.gravar_base(&entrada, None)?;
                }
                Err(Recusa::Outra(motivo)) => {
                    self.recusas_permanentes
                        .insert(item.id.clone(), (hash_blob, motivo.clone()));
                    self.recusar(motivo);
                }
                Err(Recusa::Ausente(motivo)) => self.recusar(motivo),
            }
        }

        let estado_base = EstadoBase {
            aparelho: self.opcoes.aparelho.clone(),
            carimbo: self.carimbo(),
            entradas: base.clone(),
        };
        let acoes = motor::reconciliar(&locais, &estado_base, &mudancas);
        let acoes: Vec<Acao> = acoes
            .into_iter()
            .filter(|a| {
                let do_caminho = |c: &str| {
                    locais
                        .iter()
                        .find(|l| l.caminho == c)
                        .is_some_and(|l| seguradas.contains(&l.id))
                };
                !match a {
                    Acao::Enviar { caminho }
                    | Acao::ApagarLocal { caminho }
                    | Acao::GravarConflito { caminho, .. } => do_caminho(caminho),
                    Acao::EnviarLapide { id }
                    | Acao::Baixar { id }
                    | Acao::BaixarComo { id, .. } => seguradas.contains(id),
                }
            })
            .collect();

        // Guarda: muita exclusão de uma vez costuma ser cofre vazio ou desmontado.
        let lapides = acoes
            .iter()
            .filter(|a| matches!(a, Acao::EnviarLapide { .. }))
            .count();
        let total = base.values().filter(|e| e.hash.is_some()).count();
        if !self.permitir_massa && lapides >= MASSA_MINIMA && lapides * 2 >= total {
            return Err(ErroSync::ExclusaoEmMassa { lapides, total });
        }

        let por_caminho: BTreeMap<&str, &EstadoLocal> =
            locais.iter().map(|l| (l.caminho.as_str(), l)).collect();
        let por_id: BTreeMap<&str, &EstadoLocal> =
            locais.iter().map(|l| (l.id.as_str(), l)).collect();
        let remotas: BTreeMap<&str, &MudancaRemota> =
            mudancas.iter().map(|m| (m.id.as_str(), m)).collect();
        let versao_conhecida = |id: &str| -> u64 {
            let b = base.get(id).map_or(0, |e| e.versao);
            let r = caixa.get(id).map_or(0, |i| i.versao);
            b.max(r)
        };

        let mut plano: Vec<Intencao> = Vec::new();
        let mut com_acao: BTreeSet<String> = BTreeSet::new();
        for acao in &acoes {
            match acao {
                Acao::Enviar { caminho } => {
                    let Some(l) = por_caminho.get(caminho.as_str()) else {
                        continue;
                    };
                    com_acao.insert(l.id.clone());
                    plano.push(Intencao::Enviar {
                        id: l.id.clone(),
                        caminho: caminho.clone(),
                        vbase: versao_conhecida(&l.id),
                        fase: FaseEnvio::Inicio,
                    });
                }
                Acao::EnviarLapide { id } => {
                    com_acao.insert(id.clone());
                    plano.push(Intencao::EnviarLapide {
                        id: id.clone(),
                        caminho: base.get(id).and_then(|e| e.caminho.clone()),
                        vbase: versao_conhecida(id),
                    });
                }
                Acao::Baixar { id } => {
                    let (Some(m), Some(blob)) = (remotas.get(id.as_str()), blobs.get(id)) else {
                        continue;
                    };
                    let (Some(caminho), Some(hash_remoto)) = (m.caminho.clone(), m.hash) else {
                        continue;
                    };
                    com_acao.insert(id.clone());
                    plano.push(Intencao::Baixar {
                        id: id.clone(),
                        caminho,
                        rv: m.versao,
                        hash_blob: blob.clone(),
                        hash_remoto,
                        esperado: por_id.get(id.as_str()).map(|l| l.hash),
                    });
                }
                Acao::BaixarComo { id, nome } => {
                    let (Some(m), Some(blob)) = (remotas.get(id.as_str()), blobs.get(id)) else {
                        continue;
                    };
                    let (Some(caminho_remoto), Some(hash_remoto)) = (m.caminho.clone(), m.hash)
                    else {
                        continue;
                    };
                    com_acao.insert(id.clone());
                    plano.push(Intencao::BaixarComo {
                        id: id.clone(),
                        caminho_remoto,
                        nome: nome.clone(),
                        rv: m.versao,
                        hash_blob: blob.clone(),
                        hash_remoto,
                    });
                }
                Acao::ApagarLocal { caminho } => {
                    let Some(l) = por_caminho.get(caminho.as_str()) else {
                        continue;
                    };
                    com_acao.insert(l.id.clone());
                    plano.push(Intencao::ApagarLocal {
                        id: l.id.clone(),
                        caminho: caminho.clone(),
                        rv: remotas
                            .get(l.id.as_str())
                            .filter(|m| m.apagado)
                            .map(|m| m.versao),
                        esperado: l.hash,
                        sem_copia: false,
                    });
                }
                Acao::GravarConflito {
                    caminho,
                    nome_conflito,
                } => {
                    let Some(l) = por_caminho.get(caminho.as_str()) else {
                        continue;
                    };
                    plano.push(Intencao::GravarConflito {
                        caminho: caminho.clone(),
                        nome: nome_conflito.clone(),
                        esperado: l.hash,
                    });
                }
            }
        }

        // Lápide remota que não pede ação (apagado nos dois lados, ou arquivo que nunca
        // existiu aqui): só anota a versão na base.
        for m in mudancas.iter().filter(|m| m.apagado) {
            if !com_acao.contains(&m.id) {
                let entrada = EntradaBase {
                    id: m.id.clone(),
                    caminho: m.caminho.clone(),
                    versao: m.versao,
                    hash: None,
                };
                self.estado.gravar_base(&entrada, None)?;
            }
        }

        self.estado.gravar_plano(&plano)?;
        self.executar_diario()
    }

    /// Recebe as mudanças do servidor para a caixa de entrada.
    ///
    /// Um item que este programa não entende (um servidor mais novo pode mudar o formato) não é
    /// esquecido: o cursor gravado nunca passa dele, e ele volta a ser pedido a cada ciclo. O
    /// resto continua sendo recebido normalmente.
    fn puxar(&mut self) -> Result<(), ErroSync> {
        let mut cursor = self.estado.seq()?;
        let mut teto = u64::MAX;
        loop {
            let m = self.remoto.mudancas(cursor)?;
            let mut itens: Vec<ItemRemoto> = Vec::with_capacity(m.itens.len());
            for i in m.itens {
                let entendido = hex64(&i.id)
                    && (i.apagado || i.hash_blob.as_deref().is_some_and(hex64))
                    && i.versao > 0;
                if entendido {
                    itens.push(i);
                } else {
                    teto = teto.min(i.seq.saturating_sub(1));
                    let curto: String = i.id.chars().take(8).collect();
                    let motivo = format!(
                        "item {curto} do servidor veio num formato que este Rustidian não entende; atualize o Rustidian (fica para depois)"
                    );
                    // No log, uma vez por item; no relatório enquanto ele estiver pendente.
                    if self.nao_entendidos.insert(i.id) {
                        self.a_anotar.push(motivo.clone());
                    }
                    self.rel.recusados.push(motivo);
                }
            }
            self.estado.guardar_remoto(&itens, m.seq.min(teto))?;
            if !m.mais || m.seq <= cursor {
                return Ok(());
            }
            cursor = m.seq;
        }
    }

    /// Baixa e abre um blob. `Err(String)` interno = recusa permanente deste blob (adulterado,
    /// caminho perigoso, id que não bate); rede e disco viram `Err(ErroSync)` externo.
    fn conteudo_remoto(
        &mut self,
        id: &str,
        hash_blob: &str,
    ) -> Result<Result<(String, Vec<u8>), Recusa>, ErroSync> {
        let curto = &id[..8.min(id.len())];
        let blob = match self.remoto.baixar_blob(hash_blob) {
            Ok(b) => b,
            // O índice cita um blob que o servidor não tem (backup antigo, disco trocado):
            // recusa só este item, o resto do cofre continua sincronizando.
            Err(crate::remoto::ErroRemoto::NaoEncontrado) => {
                return Ok(Err(Recusa::Ausente(format!(
                    "blob do item {curto} ausente no servidor"
                ))));
            }
            Err(e) => return Err(e.into()),
        };
        self.progresso.bytes_recebidos += blob.len() as u64;
        if sha256_hex(&blob) != hash_blob {
            return Err(ErroSync::Remoto(crate::remoto::ErroRemoto::Protocolo(
                "o blob recebido não bate com o hash".into(),
            )));
        }
        let (caminho, bytes) = match self.chave.decifrar(&IdArquivo(id.to_string()), &blob) {
            Ok(x) => x,
            Err(ErroCripto::FormatoDesconhecido(v)) if v > VERSAO_BLOB => {
                return Ok(Err(Recusa::MaisNova(v)));
            }
            Err(e) => {
                return Ok(Err(Recusa::Outra(format!(
                    "blob do item {curto} não abre: {e}"
                ))));
            }
        };
        let temporario = caminho.split('/').any(eh_temporario_do_app);
        if !temporario && !caminho_valido(&caminho) {
            return Ok(Err(Recusa::Outra(format!(
                "item {curto} recusado: caminho perigoso ou inválido"
            ))));
        }
        match self.chave.id_de(&caminho) {
            Ok(esperado) if esperado.0 == id => {}
            _ => {
                return Ok(Err(Recusa::Outra(format!(
                    "item {curto} recusado: o caminho não bate com o id"
                ))));
            }
        }
        if temporario {
            return Ok(Err(Recusa::Temporario(caminho)));
        }
        Ok(Ok((caminho, bytes)))
    }

    /// Conteúdo para uma intenção de baixar: do cache ou do servidor, conferido de novo.
    fn obter_conteudo(
        &mut self,
        id: &str,
        caminho: &str,
        hash_blob: &str,
        hash_remoto: &Hash,
    ) -> Result<Result<Vec<u8>, String>, ErroSync> {
        if let Some(b) = self.cache.get(id)
            && hash_de(b) == *hash_remoto
        {
            return Ok(Ok(b.clone()));
        }
        match self.conteudo_remoto(id, hash_blob)? {
            Ok((c, bytes)) if c == caminho && hash_de(&bytes) == *hash_remoto => Ok(Ok(bytes)),
            Ok(_) => Ok(Err(format!(
                "item {} mudou de caminho ou conteúdo no meio do ciclo",
                &id[..8.min(id.len())]
            ))),
            Err(r) => Ok(Err(r.texto())),
        }
    }

    /// Executa o diário pendente, em ordem.
    fn executar_diario(&mut self) -> Result<(), ErroSync> {
        // Caminhos cuja cópia de conflito falhou: o arquivo não sai de lá.
        let mut sem_copia: BTreeSet<String> = BTreeSet::new();
        let diario = self.estado.diario()?;
        let a_enviar = diario.iter().filter(|(_, i)| envia(i)).count();
        let passos = diario.len();
        self.progredir(|p| {
            p.total = p.feitos + passos;
            p.a_enviar = p.enviados + a_enviar;
        });
        for (chave, intencao) in diario {
            let enviando = envia(&intencao);
            self.progredir(|p| {
                p.etapa = if enviando {
                    Etapa::Enviando
                } else {
                    Etapa::Gravando
                };
                p.caminho = caminho_de(&intencao);
            });
            let n = self.execucoes;
            self.execucoes += 1;
            if self.queda == Some((n, Momento::Antes)) {
                return Err(ErroSync::Interrompido);
            }
            self.rel.acoes += 1;
            if let Some(g) = self.gancho_efeito.as_mut() {
                g(n, &intencao);
            }
            let resultado = match &intencao {
                Intencao::ApagarLocal {
                    caminho,
                    sem_copia: marcada,
                    ..
                } if *marcada || sem_copia.contains(caminho) => Err(ErroSync::Io(format!(
                    "{caminho}: sem a cópia de conflito, não vai para a lixeira"
                ))),
                _ => self.executar(chave, &intencao),
            };
            match resultado {
                Ok(()) => {}
                Err(ErroSync::Io(m)) => {
                    // Falha de disco: não trava os outros nem repete para sempre.
                    self.recusar(format!("falha de disco: {m}"));
                    if let Intencao::GravarConflito { caminho, .. } = &intencao {
                        sem_copia.insert(caminho.clone());
                        self.estado.concluir_sem_copia(chave, caminho)?;
                    } else {
                        self.estado.concluir(chave, None, None)?;
                    }
                }
                Err(e) => return Err(e),
            }
            self.progredir(|p| {
                p.feitos += 1;
                p.enviados += usize::from(enviando);
            });
            if self.queda == Some((n, Momento::Depois)) {
                return Err(ErroSync::Interrompido);
            }
        }
        Ok(())
    }

    fn real(&self, caminho: &str) -> String {
        cofre::achar_real(&self.opcoes.cofre, caminho)
    }

    /// Lê um arquivo para um efeito. O disco manda: um hash lembrado que já não bate é esquecido.
    fn ler_local(&mut self, caminho: &str) -> Result<Option<Vec<u8>>, ErroSync> {
        let real = self.real(caminho);
        let lido = cofre::ler(&self.opcoes.cofre, &real).map_err(io)?;
        if let Some(bytes) = &lido {
            self.lembrados.conferir(&real, bytes);
        }
        Ok(lido)
    }

    fn executar(&mut self, chave: u64, intencao: &Intencao) -> Result<(), ErroSync> {
        match intencao.clone() {
            Intencao::Enviar {
                id,
                caminho,
                vbase,
                fase,
            } => self.exec_enviar(chave, id, caminho, vbase, fase),
            Intencao::EnviarLapide { id, caminho, vbase } => {
                self.exec_lapide(chave, id, caminho, vbase)
            }
            Intencao::Baixar {
                id,
                caminho,
                rv,
                hash_blob,
                hash_remoto,
                esperado,
            } => self.exec_baixar(chave, id, caminho, rv, hash_blob, hash_remoto, esperado),
            Intencao::ApagarLocal {
                id,
                caminho,
                rv,
                esperado,
                sem_copia: _,
            } => self.exec_apagar(chave, id, caminho, rv, esperado),
            Intencao::GravarConflito {
                caminho,
                nome,
                esperado: _,
            } => self.exec_conflito(chave, caminho, nome),
            Intencao::BaixarComo {
                id,
                caminho_remoto,
                nome,
                rv,
                hash_blob,
                hash_remoto,
            } => self.exec_baixar_como(chave, id, caminho_remoto, nome, rv, hash_blob, hash_remoto),
        }
    }

    /// Termina a intenção. Na queda simulada "depois", o efeito já aconteceu mas a conclusão
    /// não é gravada: o diário fica como numa queda de verdade entre o efeito e o registro.
    fn concluir(
        &mut self,
        chave: u64,
        base: Option<&EntradaBase>,
        remoto: Option<&ItemRemoto>,
    ) -> Result<(), ErroSync> {
        if self.queda == Some((self.execucoes - 1, Momento::Depois)) {
            return Ok(()); // `executar_diario` devolve `Interrompido` em seguida
        }
        self.estado.concluir(chave, base, remoto)
    }

    fn exec_enviar(
        &mut self,
        chave: u64,
        id: String,
        caminho: String,
        vbase: u64,
        fase: FaseEnvio,
    ) -> Result<(), ErroSync> {
        let (hash_blob, hash_texto) = match fase {
            FaseEnvio::Enviado {
                hash_blob,
                hash_texto,
            } => (hash_blob, hash_texto),
            FaseEnvio::Inicio => {
                let Some(bytes) = self.ler_local(&caminho)? else {
                    self.recusar(format!("{caminho}: sumiu antes de enviar"));
                    return self.concluir(chave, None, None);
                };
                let id_ok = matches!(self.chave.id_de(&caminho), Ok(i) if i.0 == id);
                if !caminho_valido(&caminho) || !id_ok {
                    self.recusar(format!("{caminho}: caminho recusado no envio"));
                    return self.concluir(chave, None, None);
                }
                let hash_texto = hash_de(&bytes);
                let blob = match self.chave.cifrar(&caminho, &bytes) {
                    Ok(b) => b,
                    Err(e) => {
                        self.recusar(format!("{caminho}: não cifrou ({e})"));
                        return self.concluir(chave, None, None);
                    }
                };
                let hash_blob = sha256_hex(&blob);
                let devolvido = self.remoto.enviar_blob(&blob)?;
                self.progresso.bytes_enviados += blob.len() as u64;
                if devolvido != hash_blob {
                    return Err(ErroSync::Remoto(crate::remoto::ErroRemoto::Protocolo(
                        "hash do blob diferente do enviado".into(),
                    )));
                }
                let nova = Intencao::Enviar {
                    id: id.clone(),
                    caminho: caminho.clone(),
                    vbase,
                    fase: FaseEnvio::Enviado {
                        hash_blob: hash_blob.clone(),
                        hash_texto,
                    },
                };
                self.estado.atualizar_intencao(chave, &nova)?;
                (hash_blob, hash_texto)
            }
        };
        let resposta = match self.remoto.publicar(&id, vbase, &hash_blob, false) {
            Ok(r) => r,
            Err(e @ crate::remoto::ErroRemoto::Protocolo(_)) => {
                // O servidor não aceitou (por exemplo, perdeu o blob): volta ao início para
                // reenviar o blob em vez de repetir para sempre a mesma publicação.
                let volta = Intencao::Enviar {
                    id: id.clone(),
                    caminho: caminho.clone(),
                    vbase,
                    fase: FaseEnvio::Inicio,
                };
                self.estado.atualizar_intencao(chave, &volta)?;
                return Err(e.into());
            }
            Err(e) => return Err(e.into()),
        };
        let versao = match resposta {
            Ok(v) => v,
            // Nossa publicação anterior chegou e só a resposta se perdeu.
            Err(c) if !c.apagado && c.hash_blob.as_deref() == Some(hash_blob.as_str()) => {
                c.versao_atual
            }
            Err(c) => {
                // Alguém publicou antes: a caixa de entrada aprende e o próximo ciclo decide.
                self.rel.recusados.push(format!(
                    "{caminho}: o servidor já estava na versão {}; decido no próximo ciclo",
                    c.versao_atual
                ));
                let item = item_de(&id, &c);
                return self.concluir(chave, None, Some(&item));
            }
        };
        self.rel.enviados += 1;
        let entrada = EntradaBase {
            id: id.clone(),
            caminho: Some(caminho),
            versao,
            hash: Some(hash_texto),
        };
        let item = ItemRemoto {
            id,
            versao,
            hash_blob: Some(hash_blob),
            apagado: false,
            seq: 0,
        };
        self.concluir(chave, Some(&entrada), Some(&item))
    }

    fn exec_lapide(
        &mut self,
        chave: u64,
        id: String,
        caminho: Option<String>,
        vbase: u64,
    ) -> Result<(), ErroSync> {
        let resposta = self.remoto.publicar(&id, vbase, "", true)?;
        let (versao, item) = match resposta {
            Ok(v) => (
                v,
                ItemRemoto {
                    id: id.clone(),
                    versao: v,
                    hash_blob: None,
                    apagado: true,
                    seq: 0,
                },
            ),
            // Já estava apagado (por nós, antes da queda, ou por outro aparelho): serve.
            Err(c) if c.apagado => (c.versao_atual, item_de(&id, &c)),
            Err(c) => {
                self.rel.recusados.push(format!(
                    "lápide adiada: o servidor mudou (versão {})",
                    c.versao_atual
                ));
                let item = item_de(&id, &c);
                return self.concluir(chave, None, Some(&item));
            }
        };
        self.rel.lapides += 1;
        let entrada = EntradaBase {
            id,
            caminho,
            versao,
            hash: None,
        };
        self.concluir(chave, Some(&entrada), Some(&item))
    }

    #[allow(clippy::too_many_arguments)]
    fn exec_baixar(
        &mut self,
        chave: u64,
        id: String,
        caminho: String,
        rv: u64,
        hash_blob: String,
        hash_remoto: Hash,
        esperado: Option<Hash>,
    ) -> Result<(), ErroSync> {
        let bytes = match self.obter_conteudo(&id, &caminho, &hash_blob, &hash_remoto)? {
            Ok(b) => b,
            Err(m) => {
                self.recusar(m);
                return self.concluir(chave, None, None);
            }
        };
        let entrada = EntradaBase {
            id: id.clone(),
            caminho: Some(caminho.clone()),
            versao: rv,
            hash: Some(hash_remoto),
        };
        let atual = self.ler_local(&caminho)?;
        let hash_atual = atual.as_ref().map(|b| hash_de(b));
        if hash_atual == Some(hash_remoto) {
            // Já é igual (criado igual nos dois lados, ou o rename já tinha acontecido).
            return self.concluir(chave, Some(&entrada), None);
        }
        if let Some(a) = &atual {
            // Mudou entre a varredura e agora, ou já não era o que os dois lados tinham: é do
            // usuário e só se sobrescreve com a cópia de conflito garantida.
            let na_base = self.estado.entrada(&id)?.and_then(|e| e.hash);
            if hash_atual != esperado || hash_atual != na_base {
                self.garantir_copia(&caminho, a)?;
            }
        }
        let alvo = self.real(&caminho);
        cofre::escrever_atomico(&self.opcoes.cofre, &alvo, &bytes).map_err(io)?;
        self.rel.alterados.push(alvo);
        self.rel.baixados += 1;
        self.concluir(chave, Some(&entrada), None)
    }

    #[allow(clippy::too_many_arguments)]
    fn exec_baixar_como(
        &mut self,
        chave: u64,
        id: String,
        caminho_remoto: String,
        nome: String,
        rv: u64,
        hash_blob: String,
        hash_remoto: Hash,
    ) -> Result<(), ErroSync> {
        let bytes = match self.obter_conteudo(&id, &caminho_remoto, &hash_blob, &hash_remoto)? {
            Ok(b) => b,
            Err(m) => {
                self.recusar(m);
                return self.concluir(chave, None, None);
            }
        };
        let gravado = cofre::gravar_unico(&self.opcoes.cofre, &nome, &bytes).map_err(io)?;
        self.rel.alterados.push(gravado);
        self.rel.conflitos += 1;
        // O id fica registrado sem conteúdo sob este caminho: o arquivo, com outro nome,
        // entra no próximo ciclo como arquivo novo e vai para o servidor com id próprio.
        let entrada = EntradaBase {
            id,
            caminho: Some(caminho_remoto),
            versao: rv,
            hash: None,
        };
        self.concluir(chave, Some(&entrada), None)
    }

    fn exec_apagar(
        &mut self,
        chave: u64,
        id: String,
        caminho: String,
        rv: Option<u64>,
        esperado: Hash,
    ) -> Result<(), ErroSync> {
        let entrada = rv.map(|versao| EntradaBase {
            id: id.clone(),
            caminho: Some(caminho.clone()),
            versao,
            hash: None,
        });
        let Some(atual) = self.ler_local(&caminho)? else {
            return self.concluir(chave, entrada.as_ref(), None); // já não está lá
        };
        if hash_de(&atual) != esperado {
            self.recusar(format!(
                "{caminho}: mudou desde a varredura, não vai para a lixeira; decido no próximo ciclo"
            ));
            return self.concluir(chave, None, None);
        }
        let real = self.real(&caminho);
        cofre::mover_para_lixeira(&self.opcoes.cofre, &real, &self.carimbo_lixeira())
            .map_err(io)?;
        self.rel.alterados.push(real);
        self.rel.apagados_local += 1;
        self.concluir(chave, entrada.as_ref(), None)
    }

    fn exec_conflito(&mut self, chave: u64, caminho: String, nome: String) -> Result<(), ErroSync> {
        let Some(atual) = self.ler_local(&caminho)? else {
            self.recusar(format!("{caminho}: sumiu antes de virar conflito"));
            return self.concluir(chave, None, None);
        };
        self.gravar_conflito(&caminho, &nome, &atual)?;
        self.concluir(chave, None, None)
    }

    /// Grava `bytes`, o que está em `caminho`, como a cópia de conflito `nome`.
    fn gravar_conflito(&mut self, caminho: &str, nome: &str, bytes: &[u8]) -> Result<(), ErroSync> {
        let gravado = cofre::gravar_unico(&self.opcoes.cofre, nome, bytes).map_err(|e| {
            ErroSync::Io(format!(
                "{caminho}: a cópia de conflito não foi gravada, o arquivo fica como está ({e})"
            ))
        })?;
        self.rel.alterados.push(gravado);
        self.rel.conflitos += 1;
        Ok(())
    }

    /// Garante que o que está em `caminho` existe também como cópia de conflito (a que o plano
    /// gravou um instante antes, ou uma nova).
    fn garantir_copia(&mut self, caminho: &str, bytes: &[u8]) -> Result<(), ErroSync> {
        let nome = nome_conflito(caminho, &self.opcoes.aparelho, &self.carimbo());
        // Só vale uma cópia que ainda não foi sincronizada: uma já conhecida do servidor pode
        // ser sobrescrita neste mesmo plano. E nunca o próprio arquivo que vai ser trocado
        // (ele também pode ser uma cópia de conflito).
        let ja_tem = cofre::tem_copia(&self.opcoes.cofre, &nome, bytes, |copia| {
            dobrar(copia) != dobrar(caminho)
                && self.chave.id_de(copia).is_ok_and(|id| {
                    self.estado
                        .entrada(&id.0)
                        .is_ok_and(|e| e.is_none_or(|e| e.hash.is_none()))
                })
        });
        if ja_tem {
            return Ok(());
        }
        self.gravar_conflito(caminho, &nome, bytes)
    }
}

/// `true` se a ação fala com o servidor (as outras só mexem no cofre).
fn envia(i: &Intencao) -> bool {
    matches!(i, Intencao::Enviar { .. } | Intencao::EnviarLapide { .. })
}

/// A nota de que a ação trata, para mostrar o andamento.
fn caminho_de(i: &Intencao) -> Option<String> {
    match i {
        Intencao::Enviar { caminho, .. }
        | Intencao::Baixar { caminho, .. }
        | Intencao::ApagarLocal { caminho, .. }
        | Intencao::GravarConflito { caminho, .. }
        | Intencao::BaixarComo {
            caminho_remoto: caminho,
            ..
        } => Some(caminho.clone()),
        Intencao::EnviarLapide { caminho, .. } => caminho.clone(),
    }
}

fn item_de(id: &str, c: &Conflito409) -> ItemRemoto {
    ItemRemoto {
        id: id.to_string(),
        versao: c.versao_atual,
        hash_blob: c.hash_blob.clone(),
        apagado: c.apagado,
        seq: 0,
    }
}
