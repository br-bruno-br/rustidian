//! Editar um desenho e gravá-lo sem perder nada (fatia 9f do `docs/bruno/EXCALIDRAW-PLANO.md`).
//! Nada aqui toca o disco nem a tela: entra o texto do arquivo, sai o texto novo.
//!
//! # Contrato para a tela
//!
//! 1. `CenaEditavel::ler(texto)` monta a cena a partir do texto do documento. `cena()` devolve a
//!    `Cena` (a mesma que a pintura usa); cada `Elemento` tem `id`, `geo` (tipo, geometria e
//!    estilo) e `bruto` (o objeto JSON, a fonte da verdade).
//! 2. Cada gesto chama uma ou mais operações (`mover`, `redimensionar`, `apagar`, `inserir`,
//!    `alterar_texto`, `definir_link`, `embutir_arquivo`, `girar`, `espelhar`, `duplicar`,
//!    `reordenar`, `definir_tamanho_fonte`, `posicionar_texto`) e termina com `concluir_passo` (ou
//!    `cancelar_passo`, no Esc). `desfazer` e `refazer` andam por passos; cada passo guarda só o
//!    que mudou (antes e depois, por id).
//! 3. No fim do gesto, `texto_novo(texto_atual, &cena)` devolve o texto a gravar, ou `None` se
//!    não há o que gravar. `texto_atual` é o texto de onde a cena foi lida ou o último que
//!    `texto_novo` devolveu. **Se o arquivo mudou por fora, monte outra `CenaEditavel`** (o
//!    desfazer zera). Um elemento que a cena nunca viu faz `texto_novo` recusar
//!    (`ErroEscrita::ArquivoMudou`).
//!
//! # O que a gravação garante
//!
//! - Só mudam o miolo do bloco `## Drawing` e, quando preciso, as entradas que mudaram de
//!   `## Text Elements`, `## Element Links` e `## Embedded Files`. O resto é byte a byte.
//! - Dentro do bloco, o JSON não é reescrito: só os valores que mudaram são trocados no texto
//!   original. Elementos, `appState`, `files`, recuo, ordem das chaves e números que não mudaram
//!   ficam como vieram. O que veio comprimido sai comprimido.
//! - Elemento mudado: `version` do arquivo + 1, `versionNonce` novo e `updated` agora. O carimbo é
//!   posto aqui, comparando com o arquivo: ir e voltar não grava, e o desfazer depois de uma
//!   gravação continua subindo a versão.
//! - Nenhum elemento some do arquivo: o que saiu da cena vira `isDeleted: true`.
//! - Antes de devolver, o texto novo é relido e comparado; se não bater, é erro e nada se grava.
//! - `appState`, `files`, `source` e o frontmatter nunca são tocados (o modo `raw` continua `raw`).

use super::cena::{Alinhamento, AlinhamentoVertical, Cena, Elemento, Geometria, Ligacao, Tipo};
use super::desenho::{self, Ponto, sem_marcacao_de_link};
use super::envelope::{Envelope, FimDeLinha, TipoBloco};
use super::secoes::{self, ArquivoEmbutido};
use super::{ErroDesenho, ModoTexto, ligacoes, lz};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};

/// Quantos passos o desfazer guarda.
pub const LIMITE_DESFAZER: usize = 200;
/// O plugin corta o comprimido em pedaços deste tamanho, separados por linha em branco.
const TAMANHO_DO_PEDACO: usize = 256;
/// Os campos que o carimbo muda: não contam para saber se um elemento mudou.
const CARIMBOS: [&str; 3] = ["version", "versionNonce", "updated"];

/// A caixa sem rotação de um elemento, em coordenadas da cena. Em linha, seta e traço livre é a
/// caixa que envolve os pontos.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaixaNova {
    pub x: f64,
    pub y: f64,
    pub largura: f64,
    pub altura: f64,
}

/// O texto como a tela o mediu: já quebrado em linhas, com o tamanho que ocupa.
#[derive(Debug, Clone, PartialEq)]
pub struct TextoMedido {
    pub quebrado: String,
    pub largura: f64,
    pub altura: f64,
}

/// Por que uma operação ou uma gravação foi recusada. Nada é gravado quando há erro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroEscrita {
    /// O arquivo não dá para ler.
    Leitura(ErroDesenho),
    ElementoNaoEncontrado(String),
    /// O elemento veio sem `id` no arquivo: dá para ver, não para editar.
    ElementoSemId,
    ValorInvalido(&'static str),
    /// O arquivo tem um elemento que a cena não conhece: mudou por fora.
    ArquivoMudou,
    /// O texto novo, relido, não é a cena editada.
    Conferencia(&'static str),
}

impl fmt::Display for ErroEscrita {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Leitura(erro) => erro.fmt(f),
            Self::ElementoNaoEncontrado(id) => write!(f, "O elemento {id} não existe no desenho."),
            Self::ElementoSemId => {
                f.write_str("Este elemento não tem identificador e não pode ser editado.")
            }
            Self::ValorInvalido(que) => write!(f, "Valor inválido: {que}."),
            Self::ArquivoMudou => {
                f.write_str("O desenho mudou por fora. Abra de novo antes de editar.")
            }
            Self::Conferencia(motivo) => write!(
                f,
                "Não foi possível gravar o desenho com segurança ({motivo})."
            ),
        }
    }
}

impl std::error::Error for ErroEscrita {}

impl From<ErroDesenho> for ErroEscrita {
    fn from(erro: ErroDesenho) -> Self {
        Self::Leitura(erro)
    }
}

/// Um elemento num dos lados de um passo, com o que as seções diziam dele.
#[derive(Debug, Clone, PartialEq)]
struct Estado {
    posicao: usize,
    bruto: Map<String, Value>,
    /// A do `bruto`, guardada para não a reler ao repor (um arrasto repõe a cada quadro).
    geo: Geometria,
    texto_md: Option<String>,
    link_md: Option<String>,
}

/// `antes` vazio: o elemento nasceu no passo. `depois` vazio: o passo não foi concluído ou o
/// elemento saiu da cena.
#[derive(Debug, Clone)]
struct Mudanca {
    id: String,
    antes: Option<Estado>,
    depois: Option<Estado>,
}

#[derive(Debug, Clone)]
struct MudancaDeArquivo {
    file_id: String,
    antes: Option<ArquivoEmbutido>,
    depois: Option<ArquivoEmbutido>,
}

#[derive(Debug, Clone, Default)]
struct Passo {
    elementos: Vec<Mudanca>,
    arquivos: Vec<MudancaDeArquivo>,
    /// Os ids na ordem de pintura antes e depois, quando o gesto mexeu nas camadas.
    ordem: Option<(Vec<String>, Vec<String>)>,
    /// Id → lugar em `elementos`, para não procurar um a um num gesto com milhares.
    anotados: HashMap<String, usize>,
}

impl Passo {
    fn vazio(&self) -> bool {
        self.elementos.is_empty() && self.arquivos.is_empty() && self.ordem.is_none()
    }
}

/// Um desenho aberto para editar. Ver o contrato no topo do módulo.
#[derive(Debug, Clone)]
pub struct CenaEditavel {
    cena: Cena,
    modo: ModoTexto,
    /// O passo do gesto em andamento.
    aberto: Passo,
    feitos: Vec<Passo>,
    desfeitos: Vec<Passo>,
    /// Elementos que o desfazer tirou da cena (no arquivo, viram apagados).
    removidos: HashSet<String>,
}

impl CenaEditavel {
    pub fn ler(original: &str) -> Result<CenaEditavel, ErroEscrita> {
        let envelope = ler_envelope(original)?;
        Ok(CenaEditavel {
            cena: Cena::de(&envelope)?,
            modo: envelope.modo,
            aberto: Passo::default(),
            feitos: Vec::new(),
            desfeitos: Vec::new(),
            removidos: HashSet::new(),
        })
    }

    pub fn cena(&self) -> &Cena {
        &self.cena
    }

    pub fn elemento(&self, id: &str) -> Option<&Elemento> {
        self.cena.elemento(id)
    }

    pub fn modo(&self) -> ModoTexto {
        self.modo
    }

    /// Desloca os elementos, o texto preso dentro deles e, numa moldura, o que está nela. Não
    /// mexe em ligações de seta.
    pub fn mover(&mut self, ids: &[&str], dx: f64, dy: f64) -> Result<(), ErroEscrita> {
        let filhos = self.filhos_de_moldura(ids);
        let mut todos = ids.to_vec();
        todos.extend(filhos.iter().map(String::as_str));
        self.mover_sem_filhos(&todos, dx, dy)
    }

    /// `mover` sem levar o conteúdo das molduras, para quem já move cada um.
    pub fn mover_sem_filhos(&mut self, ids: &[&str], dx: f64, dy: f64) -> Result<(), ErroEscrita> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err(ErroEscrita::ValorInvalido("deslocamento"));
        }
        let posicoes = self.com_textos_presos(ids)?;
        if dx == 0.0 && dy == 0.0 {
            return Ok(());
        }
        // Andar só muda `x` e `y`: reler a geometria inteira custaria caro num arrasto grande.
        for posicao in posicoes {
            self.anotar(posicao);
            let elemento = &mut self.cena.elementos[posicao];
            somar(&mut elemento.bruto, "x", dx);
            somar(&mut elemento.bruto, "y", dy);
            for (chave, valor) in [("x", &mut elemento.geo.x), ("y", &mut elemento.geo.y)] {
                if let Some(lido) = elemento.bruto.get(chave).and_then(Value::as_f64) {
                    *valor = lido;
                }
            }
            self.cena.revisao += 1;
        }
        Ok(())
    }

    /// Põe o elemento na caixa dada. Linha, seta e traço livre têm os pontos escalados. Não muda
    /// o tamanho da fonte de um texto. Largura ou altura negativa é normalizada (não espelha).
    pub fn redimensionar(&mut self, id: &str, caixa: CaixaNova) -> Result<(), ErroEscrita> {
        let CaixaNova {
            x,
            y,
            largura,
            altura,
        } = caixa;
        if ![x, y, largura, altura].iter().all(|v| v.is_finite()) {
            return Err(ErroEscrita::ValorInvalido("caixa"));
        }
        let (x, largura) = (x + largura.min(0.0), largura.abs());
        let (y, altura) = (y + altura.min(0.0), altura.abs());
        let posicao = self.posicao(id)?;
        let geo = &self.cena.elementos[posicao].geo;
        let linear = matches!(geo.tipo, Tipo::Linha | Tipo::Seta | Tipo::TracoLivre)
            && !geo.pontos.is_empty();
        if !linear {
            self.mudar(posicao, |bruto| {
                for (chave, valor) in [("x", x), ("y", y), ("width", largura), ("height", altura)] {
                    bruto.insert(chave.to_owned(), numero_json(valor));
                }
            });
            return Ok(());
        }
        let infinito = (f64::INFINITY, f64::NEG_INFINITY);
        let ((min_x, max_x), (min_y, max_y)) = geo
            .pontos
            .iter()
            .fold((infinito, infinito), |(h, v), &(px, py)| {
                ((h.0.min(px), h.1.max(px)), (v.0.min(py), v.1.max(py)))
            });
        // Sem largura (linha em pé ou deitada) não há o que escalar nessa direção.
        let fator = |novo: f64, velho: f64| if velho > 1e-9 { novo / velho } else { 1.0 };
        let fx = fator(largura, max_x - min_x);
        let fy = fator(altura, max_y - min_y);
        self.mudar(posicao, |bruto| {
            if let Some(Value::Array(pontos)) = bruto.get_mut("points") {
                for ponto in pontos {
                    let Value::Array(par) = ponto else { continue };
                    for (valor, f) in par.iter_mut().zip([fx, fy]) {
                        if let Some(n) = valor.as_f64() {
                            *valor = numero_json(n * f);
                        }
                    }
                }
            }
            bruto.insert("x".to_owned(), numero_json(x - min_x * fx));
            bruto.insert("y".to_owned(), numero_json(y - min_y * fy));
            bruto.insert("width".to_owned(), numero_json((max_x - min_x) * fx));
            bruto.insert("height".to_owned(), numero_json((max_y - min_y) * fy));
        });
        let fixos = self.ler_fixos(posicao);
        if !fixos.is_empty() {
            self.gravar_fixos(posicao, &fixos);
        }
        Ok(())
    }

    /// Apaga como o Excalidraw (`isDeleted: true`). Leva junto o texto preso, solta as setas
    /// ligadas ao que saiu e tira os apagados do `boundElements` dos outros.
    pub fn apagar(&mut self, ids: &[&str]) -> Result<(), ErroEscrita> {
        let mut posicoes = self.com_textos_presos(ids)?;
        posicoes.retain(|&p| !self.cena.elementos[p].geo.apagado);
        let apagados: HashSet<String> = posicoes
            .iter()
            .map(|&p| self.cena.elementos[p].id.clone())
            .collect();
        for posicao in posicoes {
            self.mudar(posicao, |bruto| {
                bruto.insert("isDeleted".to_owned(), Value::Bool(true));
            });
        }
        for posicao in 0..self.cena.elementos.len() {
            let elemento = &self.cena.elementos[posicao];
            if elemento.geo.apagado || elemento.id_temporario {
                continue;
            }
            let sem_moldura = elemento
                .geo
                .moldura
                .as_ref()
                .is_some_and(|m| apagados.contains(m));
            let saiu = |valor: Option<&Value>| {
                valor
                    .and_then(Value::as_str)
                    .is_some_and(|id| apagados.contains(id))
            };
            let ligada =
                |chave: &str| saiu(elemento.bruto.get(chave).and_then(|l| l.get("elementId")));
            let inicio = ligada("startBinding");
            let fim = ligada("endBinding");
            let presos = elemento
                .bruto
                .get("boundElements")
                .and_then(Value::as_array)
                .is_some_and(|lista| lista.iter().any(|item| saiu(item.get("id"))));
            if !(inicio || fim || presos || sem_moldura) {
                continue;
            }
            self.mudar(posicao, |bruto| {
                if sem_moldura {
                    bruto.insert("frameId".to_owned(), Value::Null);
                }
                if inicio {
                    bruto.insert("startBinding".to_owned(), Value::Null);
                }
                if fim {
                    bruto.insert("endBinding".to_owned(), Value::Null);
                }
                if presos && let Some(Value::Array(lista)) = bruto.get_mut("boundElements") {
                    lista.retain(|item| {
                        !item
                            .get("id")
                            .and_then(Value::as_str)
                            .is_some_and(|id| apagados.contains(id))
                    });
                }
            });
        }
        Ok(())
    }

    /// Põe um elemento novo por cima de todos. Só `type` é obrigatório (e `fileId` numa imagem);
    /// o resto que faltar ganha o padrão do Excalidraw. Devolve o id: o pedido, se estiver livre
    /// (num texto, só com 8 caracteres), ou um novo.
    pub fn inserir(&mut self, dados: Map<String, Value>) -> Result<String, ErroEscrita> {
        let tipo = dados
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if tipo.is_empty() {
            return Err(ErroEscrita::ValorInvalido("type"));
        }
        let e_texto = tipo == "text";
        let sem_arquivo = dados
            .get("fileId")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty);
        if tipo == "image" && sem_arquivo {
            return Err(ErroEscrita::ValorInvalido("fileId"));
        }
        if ["x", "y", "width", "height"]
            .iter()
            .any(|chave| dados.get(*chave).is_some_and(|v| v.as_f64().is_none()))
        {
            return Err(ErroEscrita::ValorInvalido("posição ou tamanho"));
        }
        // Texto e elemento com link `[[...]]` entram nas seções, que pedem ids de 8 caracteres.
        let curto = e_texto
            || dados
                .get("link")
                .and_then(Value::as_str)
                .is_some_and(|link| link.contains("[["));
        let pedido = dados
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty() && self.id_livre(id))
            .filter(|id| !curto || id.chars().count() == 8)
            .map(str::to_owned);
        let id = pedido.unwrap_or_else(|| self.id_novo(if curto { 8 } else { 21 }));
        let ultimo = self
            .cena
            .elementos
            .iter()
            .filter_map(|e| e.bruto.get("index").and_then(Value::as_str))
            .max();
        let indice = indice_depois(ultimo).map_or(Value::Null, Value::String);
        let mut bruto = completar(dados, &tipo, &id, indice);

        let mut texto_md = None;
        if e_texto {
            let cru = cru_do_json(&bruto);
            let mostrado = mostrar(&cru, self.modo);
            bruto.insert("text".to_owned(), Value::String(mostrado.clone()));
            bruto.insert("rawText".to_owned(), Value::String(cru.clone()));
            bruto.insert("originalText".to_owned(), Value::String(mostrado));
            texto_md = (!cru.trim().is_empty()).then_some(cru);
        }
        let link_md = bruto
            .get("link")
            .and_then(Value::as_str)
            .filter(|link| link.contains("[[") && id.chars().count() == 8)
            .map(str::to_owned);

        self.desfeitos.clear();
        self.aberto
            .anotados
            .insert(id.clone(), self.aberto.elementos.len());
        self.aberto.elementos.push(Mudanca {
            id: id.clone(),
            antes: None,
            depois: None,
        });
        repor_entrada(&mut self.cena.textos_md, &id, texto_md.as_ref());
        repor_entrada(&mut self.cena.links_md, &id, link_md.as_ref());
        self.cena.elementos.push(Elemento {
            id: id.clone(),
            id_temporario: false,
            geo: Geometria::de_bruto(&bruto),
            versao_lida: 0,
            bruto,
        });
        let posicao = self.cena.elementos.len() - 1;
        self.cena.por_id.entry(id.clone()).or_insert(posicao);
        self.cena.revisao += 1;
        Ok(id)
    }

    /// Troca o texto (com a marcação) de um elemento `text`. `medido` é o que a tela mediu; sem
    /// ele o tamanho é estimado e o texto não é quebrado. Texto vazio apaga o elemento.
    pub fn alterar_texto(
        &mut self,
        id: &str,
        cru: &str,
        medido: Option<&TextoMedido>,
    ) -> Result<(), ErroEscrita> {
        let posicao = self.posicao(id)?;
        let elemento = &self.cena.elementos[posicao];
        if elemento.geo.tipo != Tipo::Texto {
            return Err(ErroEscrita::ValorInvalido("o elemento não é um texto"));
        }
        let cru = cru.replace("\r\n", "\n");
        let atual = self
            .cena
            .textos_md
            .get(id)
            .cloned()
            .unwrap_or_else(|| cru_do_json(&elemento.bruto));
        if medido.is_none() && cru == atual {
            return Ok(());
        }
        if cru.trim().is_empty() {
            return self.apagar(&[id]);
        }
        let mostrado = mostrar(&cru, self.modo);
        let geo = &elemento.geo;
        let (quebrado, largura, altura) = match medido {
            Some(m) => (m.quebrado.clone(), m.largura, m.altura),
            None => {
                let (largura, altura) = estimar(&mostrado, geo);
                (mostrado.clone(), largura, altura)
            }
        };
        if !largura.is_finite() || !altura.is_finite() {
            return Err(ErroEscrita::ValorInvalido("medida do texto"));
        }
        // O alinhamento diz qual ponto da caixa fica parado.
        let x = geo.x
            + match geo.alinhamento {
                Alinhamento::Esquerda => 0.0,
                Alinhamento::Centro => (geo.largura - largura) / 2.0,
                Alinhamento::Direita => geo.largura - largura,
            };
        let y = geo.y
            + match geo.alinhamento_vertical {
                AlinhamentoVertical::Topo => 0.0,
                AlinhamentoVertical::Meio => (geo.altura - altura) / 2.0,
                AlinhamentoVertical::Base => geo.altura - altura,
            };
        self.anotar(posicao);
        self.cena.textos_md.insert(id.to_owned(), cru.clone());
        self.mudar(posicao, |bruto| {
            bruto.insert("text".to_owned(), Value::String(quebrado));
            bruto.insert("rawText".to_owned(), Value::String(cru));
            bruto.insert("originalText".to_owned(), Value::String(mostrado));
            for (chave, valor) in [("x", x), ("y", y), ("width", largura), ("height", altura)] {
                bruto.insert(chave.to_owned(), numero_json(valor));
            }
        });
        Ok(())
    }

    /// Põe ou tira o link de um elemento. Link `[[...]]` vai também para `## Element Links`.
    pub fn definir_link(&mut self, id: &str, link: Option<&str>) -> Result<(), ErroEscrita> {
        let posicao = self.posicao(id)?;
        let link = link.map(str::trim).filter(|l| !l.is_empty());
        if link.is_some_and(|l| l.contains(['\n', '\r'])) {
            return Err(ErroEscrita::ValorInvalido("link"));
        }
        self.anotar(posicao);
        let na_secao = link
            .filter(|l| l.contains("[[") && id.chars().count() == 8)
            .map(str::to_owned);
        repor_entrada(&mut self.cena.links_md, id, na_secao.as_ref());
        let valor = link.map_or(Value::Null, |l| Value::String(l.to_owned()));
        self.mudar(posicao, |bruto| {
            bruto.insert("link".to_owned(), valor);
        });
        Ok(())
    }

    /// Acrescenta ou troca uma linha de `## Embedded Files` (a imagem de um `fileId`).
    pub fn embutir_arquivo(
        &mut self,
        file_id: &str,
        arquivo: ArquivoEmbutido,
    ) -> Result<(), ErroEscrita> {
        if file_id.is_empty() || file_id.contains(|c: char| c == ':' || c.is_whitespace()) {
            return Err(ErroEscrita::ValorInvalido("fileId"));
        }
        self.desfeitos.clear();
        let antes = self.cena.arquivos_md.insert(file_id.to_owned(), arquivo);
        if !self.aberto.arquivos.iter().any(|a| a.file_id == file_id) {
            self.aberto.arquivos.push(MudancaDeArquivo {
                file_id: file_id.to_owned(),
                antes,
                depois: None,
            });
        }
        self.cena.revisao += 1;
        Ok(())
    }

    /// Gira o elemento para `angulo` (radianos, em torno do centro da caixa).
    pub fn girar(&mut self, id: &str, angulo: f64) -> Result<(), ErroEscrita> {
        if !angulo.is_finite() {
            return Err(ErroEscrita::ValorInvalido("ângulo"));
        }
        let posicao = self.posicao(id)?;
        if self.cena.elementos[posicao].geo.angulo != angulo {
            self.mudar(posicao, |bruto| {
                bruto.insert("angle".to_owned(), numero_json(angulo));
            });
        }
        Ok(())
    }

    /// Troca o tamanho da fonte de um texto (a caixa é com `redimensionar`).
    pub fn definir_tamanho_fonte(&mut self, id: &str, tamanho: f64) -> Result<(), ErroEscrita> {
        if !tamanho.is_finite() || tamanho <= 0.0 {
            return Err(ErroEscrita::ValorInvalido("tamanho da fonte"));
        }
        let posicao = self.posicao(id)?;
        if self.cena.elementos[posicao].geo.tipo != Tipo::Texto {
            return Err(ErroEscrita::ValorInvalido("o elemento não é um texto"));
        }
        self.mudar(posicao, |bruto| {
            bruto.insert("fontSize".to_owned(), numero_json(tamanho));
        });
        Ok(())
    }

    /// Requebra e reposiciona um texto sem mudar o que ele diz (o texto preso numa forma que
    /// mudou de tamanho).
    pub fn posicionar_texto(
        &mut self,
        id: &str,
        quebrado: &str,
        caixa: CaixaNova,
    ) -> Result<(), ErroEscrita> {
        let CaixaNova {
            x,
            y,
            largura,
            altura,
        } = caixa;
        if ![x, y, largura, altura].iter().all(|v| v.is_finite()) {
            return Err(ErroEscrita::ValorInvalido("caixa"));
        }
        let posicao = self.posicao(id)?;
        if self.cena.elementos[posicao].geo.tipo != Tipo::Texto {
            return Err(ErroEscrita::ValorInvalido("o elemento não é um texto"));
        }
        let quebrado = quebrado.to_owned();
        self.mudar(posicao, |bruto| {
            bruto.insert("text".to_owned(), Value::String(quebrado));
            for (chave, valor) in [("x", x), ("y", y), ("width", largura), ("height", altura)] {
                bruto.insert(chave.to_owned(), numero_json(valor));
            }
        });
        Ok(())
    }

    /// Espelha os elementos (e o texto preso neles) em torno do eixo vertical `x = eixo`
    /// (`horizontal`) ou do horizontal `y = eixo`. O texto muda de lugar, sem virar as letras.
    pub fn espelhar(
        &mut self,
        ids: &[&str],
        horizontal: bool,
        eixo: f64,
    ) -> Result<(), ErroEscrita> {
        if !eixo.is_finite() {
            return Err(ErroEscrita::ValorInvalido("eixo"));
        }
        for posicao in self.com_textos_presos(ids)? {
            let geo = &self.cena.elementos[posicao].geo;
            let linear = matches!(geo.tipo, Tipo::Linha | Tipo::Seta | Tipo::TracoLivre);
            let imagem = geo.tipo == Tipo::Imagem;
            let texto = geo.tipo == Tipo::Texto;
            let (escala, angulo) = (geo.escala, geo.angulo);
            let (chave, inicio, tamanho) = if horizontal {
                ("x", geo.x, geo.largura)
            } else {
                ("y", geo.y, geo.altura)
            };
            // Em linha e traço, `x` e `y` são a origem dos pontos; nos outros, o canto.
            let novo = if linear {
                2.0 * eixo - inicio
            } else {
                2.0 * eixo - inicio - tamanho
            };
            self.mudar(posicao, |bruto| {
                bruto.insert(chave.to_owned(), numero_json(novo));
                if linear && let Some(Value::Array(pontos)) = bruto.get_mut("points") {
                    let indice = usize::from(!horizontal);
                    for ponto in pontos {
                        let Value::Array(par) = ponto else { continue };
                        if let Some(valor) = par.get_mut(indice)
                            && let Some(n) = valor.as_f64()
                        {
                            *valor = numero_json(-n);
                        }
                    }
                }
                for chave in ["startBinding", "endBinding"] {
                    if linear
                        && let Some(Value::Object(ligacao)) = bruto.get_mut(chave)
                        && let Some(desvio) = ligacao.get("focus").and_then(Value::as_f64)
                        && desvio != 0.0
                    {
                        ligacao.insert("focus".to_owned(), numero_json(-desvio));
                    }
                    // O ponto da forma em que a ponta se prende também vira do outro lado.
                    if linear
                        && let Some(Value::Object(ligacao)) = bruto.get_mut(chave)
                        && let Some(Value::Array(par)) = ligacao.get_mut("fixedPoint")
                        && let Some(valor) = par.get_mut(usize::from(!horizontal))
                        && let Some(n) = valor.as_f64()
                    {
                        *valor = numero_json(1.0 - n);
                    }
                }
                if imagem {
                    let (sx, sy) = if horizontal {
                        (-escala.0, escala.1)
                    } else {
                        (escala.0, -escala.1)
                    };
                    bruto.insert(
                        "scale".to_owned(),
                        Value::Array(vec![numero_json(sx), numero_json(sy)]),
                    );
                }
                if angulo != 0.0 && !texto {
                    let volta = std::f64::consts::TAU;
                    bruto.insert(
                        "angle".to_owned(),
                        numero_json((volta - angulo).rem_euclid(volta)),
                    );
                }
            });
            let fixos = self.ler_fixos(posicao);
            if !fixos.is_empty() {
                self.gravar_fixos(posicao, &fixos);
            }
        }
        Ok(())
    }

    /// Copia os elementos (e o texto preso neles), deslocados, por cima de todos. As ligações
    /// entre os copiados são refeitas entre as cópias; as de fora ficam soltas. Devolve os ids
    /// novos dos pedidos.
    pub fn duplicar(&mut self, ids: &[&str], dx: f64, dy: f64) -> Result<Vec<String>, ErroEscrita> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err(ErroEscrita::ValorInvalido("deslocamento"));
        }
        let filhos = self.filhos_de_moldura(ids);
        let mut todos = ids.to_vec();
        todos.extend(filhos.iter().map(String::as_str));
        let mut posicoes = self.com_textos_presos(&todos)?;
        posicoes.sort_unstable();
        let originais: Vec<Original> = posicoes
            .iter()
            .map(|&p| &self.cena.elementos[p])
            .filter(|e| !e.geo.apagado)
            .map(|e| {
                (
                    e.id.clone(),
                    e.bruto.clone(),
                    self.cena.textos_md.get(&e.id).cloned(),
                )
            })
            .collect();
        let novos = self.copiar(&originais, dx, dy)?;
        Ok(ids
            .iter()
            .filter_map(|&id| novos.get(id).cloned())
            .collect())
    }

    /// Põe na cena cópias de elementos de fora (um item da biblioteca), com ids novos. Imagem não
    /// entra: o arquivo dela não vem junto. Devolve os ids novos.
    pub fn inserir_copias(
        &mut self,
        elementos: &[Map<String, Value>],
        dx: f64,
        dy: f64,
    ) -> Result<Vec<String>, ErroEscrita> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err(ErroEscrita::ValorInvalido("deslocamento"));
        }
        let originais: Vec<Original> = elementos
            .iter()
            .enumerate()
            .filter(|(_, bruto)| {
                bruto
                    .get("type")
                    .and_then(Value::as_str)
                    .is_some_and(|tipo| tipo != "image")
                    && bruto.get("isDeleted").and_then(Value::as_bool) != Some(true)
            })
            .map(|(posicao, bruto)| {
                let id = bruto
                    .get("id")
                    .and_then(Value::as_str)
                    .map_or_else(|| format!("~{posicao}"), str::to_owned);
                let mut bruto = bruto.clone();
                if bruto.contains_key("frameId") {
                    bruto.insert("frameId".to_owned(), Value::Null);
                }
                (id, bruto, None)
            })
            .collect();
        let novos = self.copiar(&originais, dx, dy)?;
        Ok(originais
            .iter()
            .filter_map(|(id, _, _)| novos.get(id).cloned())
            .collect())
    }

    /// Cópias deslocadas, com ids e grupos novos e as ligações refeitas entre elas. Devolve
    /// `id antigo` → `id novo`.
    fn copiar(
        &mut self,
        originais: &[Original],
        dx: f64,
        dy: f64,
    ) -> Result<HashMap<String, String>, ErroEscrita> {
        let mut novos: HashMap<String, String> = HashMap::new();
        let mut grupos: HashMap<String, String> = HashMap::new();
        for (antigo, bruto, cru) in originais {
            let mut dados = bruto.clone();
            for chave in [
                "id",
                "index",
                "seed",
                "version",
                "versionNonce",
                "updated",
                "isDeleted",
                "boundElements",
            ] {
                dados.shift_remove(chave);
            }
            somar(&mut dados, "x", dx);
            somar(&mut dados, "y", dy);
            if let Some(cru) = cru {
                dados.insert("rawText".to_owned(), Value::String(cru.clone()));
            }
            if let Some(Value::Array(lista)) = dados.get_mut("groupIds") {
                for grupo in lista {
                    let Value::String(nome) = grupo else { continue };
                    let outro = match grupos.get(nome.as_str()) {
                        Some(outro) => outro.clone(),
                        None => {
                            let outro = self.id_novo(21);
                            grupos.insert(nome.clone(), outro.clone());
                            outro
                        }
                    };
                    *nome = outro;
                }
            }
            let novo = self.inserir(dados)?;
            novos.insert(antigo.clone(), novo);
        }
        for (antigo, bruto, _) in originais {
            let posicao = self.posicao(&novos[antigo])?;
            let mapear = |valor: Option<&Value>| {
                valor
                    .and_then(Value::as_str)
                    .and_then(|id| novos.get(id))
                    .cloned()
            };
            let presos: Vec<Value> = bruto
                .get("boundElements")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|item| {
                    let id = mapear(item.get("id"))?;
                    let mut item = item.as_object()?.clone();
                    item.insert("id".to_owned(), Value::String(id));
                    Some(Value::Object(item))
                })
                .collect();
            let container = mapear(bruto.get("containerId"));
            let moldura = mapear(bruto.get("frameId"));
            let ligar = |chave: &str| {
                let ligacao = bruto.get(chave)?.as_object()?;
                let id = mapear(ligacao.get("elementId"))?;
                let mut ligacao = ligacao.clone();
                ligacao.insert("elementId".to_owned(), Value::String(id));
                Some(Value::Object(ligacao))
            };
            let (inicio, fim) = (ligar("startBinding"), ligar("endBinding"));
            // O texto preso mantém a quebra de linha que tinha.
            let quebrado = container
                .is_some()
                .then(|| bruto.get("text").cloned())
                .flatten();
            self.mudar(posicao, |novo| {
                if !presos.is_empty() {
                    novo.insert("boundElements".to_owned(), Value::Array(presos));
                }
                if novo.contains_key("containerId") {
                    novo.insert(
                        "containerId".to_owned(),
                        container.map_or(Value::Null, Value::String),
                    );
                }
                // A cópia de uma moldura leva as cópias do conteúdo.
                if let Some(moldura) = moldura {
                    novo.insert("frameId".to_owned(), Value::String(moldura));
                }
                for (chave, valor) in [("startBinding", inicio), ("endBinding", fim)] {
                    if novo.contains_key(chave) {
                        novo.insert(chave.to_owned(), valor.unwrap_or(Value::Null));
                    }
                }
                if let Some(quebrado) = quebrado {
                    novo.insert("text".to_owned(), quebrado);
                }
            });
        }
        Ok(novos)
    }

    /// Traz os elementos (e o texto preso neles) para a frente de todos, ou os manda para trás.
    /// Só os movidos ganham um `index` fracionário novo.
    pub fn reordenar(&mut self, ids: &[&str], para_frente: bool) -> Result<(), ErroEscrita> {
        let escolhidos: HashSet<String> = self
            .com_textos_presos(ids)?
            .into_iter()
            .map(|p| self.cena.elementos[p].id.clone())
            .collect();
        let antes = self.ids_em_ordem();
        let (movidos, resto): (Vec<String>, Vec<String>) = antes
            .iter()
            .cloned()
            .partition(|id| escolhidos.contains(id));
        let quantos = movidos.len();
        let nova: Vec<String> = if para_frente {
            resto.into_iter().chain(movidos).collect()
        } else {
            movidos.into_iter().chain(resto).collect()
        };
        if nova == antes {
            return Ok(());
        }
        self.desfeitos.clear();
        if self.aberto.ordem.is_none() {
            self.aberto.ordem = Some((antes, Vec::new()));
        }
        self.ordenar(&nova);
        let total = self.cena.elementos.len();
        let (inicio, fim) = if para_frente {
            (total - quantos, total)
        } else {
            (0, quantos)
        };
        let indice = |e: &Elemento| {
            e.bruto
                .get("index")
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let mut anterior = inicio
            .checked_sub(1)
            .and_then(|p| indice(&self.cena.elementos[p]));
        let seguinte = self.cena.elementos.get(fim).and_then(indice);
        for posicao in inicio..fim {
            // Arquivo antigo, sem `index`: a ordem da lista basta.
            if !self.cena.elementos[posicao].bruto.contains_key("index") {
                continue;
            }
            let novo = indice_entre(anterior.as_deref(), seguinte.as_deref());
            anterior.clone_from(&novo);
            self.mudar(posicao, |bruto| {
                bruto.insert("index".to_owned(), novo.map_or(Value::Null, Value::String));
            });
        }
        self.cena.revisao += 1;
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // Setas presas e rótulos
    // -----------------------------------------------------------------------------------------

    /// Se o gesto em andamento mudou o lugar, o tamanho, o caminho ou as ligações de `id`.
    fn alterado(&self, id: &str) -> bool {
        let Some(&n) = self.aberto.anotados.get(id) else {
            return false;
        };
        let Some(antes) = &self.aberto.elementos[n].antes else {
            return true;
        };
        let Some(agora) = self.cena.elemento(id) else {
            return true;
        };
        let antigo = &antes.geo;
        !mesmo_lugar(antigo, &agora.geo)
            || antigo.ligacao_inicio != agora.geo.ligacao_inicio
            || antigo.ligacao_fim != agora.geo.ligacao_fim
    }

    /// Depois de mexer nas formas ou linhas `ids`: as setas presas nelas refazem as pontas presas
    /// (por `focus` e `gap`) e os rótulos voltam para o meio do caminho. Só conta o que o gesto
    /// mudou de fato: ir e voltar não mexe em seta nenhuma. A de cotovelo refaz o caminho reto.
    pub fn acompanhar(&mut self, ids: &[&str]) -> Result<(), ErroEscrita> {
        let filhos = self.filhos_de_moldura(ids);
        let pedidos: HashSet<&str> = ids
            .iter()
            .copied()
            .chain(filhos.iter().map(String::as_str))
            .filter(|id| self.alterado(id))
            .collect();
        let alvos: Vec<usize> = self
            .cena
            .elementos
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                let g = &e.geo;
                !g.apagado
                    && matches!(g.tipo, Tipo::Linha | Tipo::Seta)
                    && (pedidos.contains(e.id.as_str())
                        || [&g.ligacao_inicio, &g.ligacao_fim]
                            .into_iter()
                            .flatten()
                            .any(|l| pedidos.contains(l.elemento_id.as_str())))
            })
            .map(|(posicao, _)| posicao)
            .collect();
        for posicao in alvos {
            self.ajustar_pontas(posicao);
            self.centrar_rotulo(posicao);
        }
        Ok(())
    }

    /// A forma em que a ponta está presa, se ela ainda existe.
    fn presa(&self, ligacao: &Option<Ligacao>) -> Option<(Ligacao, Geometria)> {
        let ligacao = ligacao.as_ref()?;
        let forma = self.cena.elemento(&ligacao.elemento_id)?;
        (!forma.geo.apagado && ligacoes::ligavel(&forma.geo.tipo))
            .then(|| (ligacao.clone(), forma.geo.clone()))
    }

    /// A geometria de antes do gesto em andamento (`None`: o elemento nasceu nele).
    fn antes_de(&self, id: &str) -> Option<&Geometria> {
        match self.aberto.anotados.get(id) {
            Some(&n) => self.aberto.elementos[n].antes.as_ref().map(|a| &a.geo),
            None => self.cena.elemento(id).map(|e| &e.geo),
        }
    }

    /// Para onde saem as pontas de uma seta de cotovelo e as caixas das formas presas.
    fn cotovelo(&self, g: &Geometria, s: Ponto, e: Ponto) -> ligacoes::Cotovelo {
        let pontos = desenho::pontos_absolutos(g);
        let n = pontos.len();
        let centro = |ligacao: &Option<Ligacao>, ou: Ponto| {
            self.presa(ligacao)
                .map_or(ou, |(_, f)| [f.x + f.largura / 2.0, f.y + f.altura / 2.0])
        };
        let ponta = |ligacao: &Option<Ligacao>, p: Ponto, vizinho: Ponto, outra: Ponto| {
            let reto = ligacoes::rumo([vizinho[0] - p[0], vizinho[1] - p[1]]);
            let Some((l, forma)) = self.presa(ligacao) else {
                return (reto, None);
            };
            let caixa = ligacoes::caixa(&forma);
            let folga = l.gap.unwrap_or(5.0).clamp(0.0, 32.0);
            let (ancora, da_ancora) = ligacoes::ancora(&forma, &l, outra, folga);
            // Na âncora, vale o rumo dela; fora dali, o lado em que a ponta está.
            let saida = if junto(ancora, p) {
                da_ancora
            } else {
                ligacoes::lado_de(caixa, p).unwrap_or(da_ancora)
            };
            (saida, Some(caixa))
        };
        let (saida, de) = ponta(&g.ligacao_inicio, s, pontos[1], centro(&g.ligacao_fim, e));
        let (chegada, ate) = ponta(
            &g.ligacao_fim,
            e,
            pontos[n - 2],
            centro(&g.ligacao_inicio, s),
        );
        ligacoes::Cotovelo {
            inicio: s,
            saida,
            de,
            fim: e,
            chegada,
            ate,
        }
    }

    /// Refaz o caminho de uma seta de cotovelo cuja forma presa mudou em relação a ela. A ponta
    /// que não mudou fica onde está; com trechos fixados pela pessoa, só as pontas se ajeitam.
    fn ajustar_cotovelo(&mut self, posicao: usize) {
        let elemento = &self.cena.elementos[posicao];
        let (id, g) = (elemento.id.clone(), elemento.geo.clone());
        let n = g.pontos.len();
        if n < 2 {
            return;
        }
        let mut pontos = desenho::pontos_absolutos(&g);
        let (inicio, fim) = (self.presa(&g.ligacao_inicio), self.presa(&g.ligacao_fim));
        let mudou = |ponta: &Option<(Ligacao, Geometria)>, no_inicio: bool| {
            let Some((ligacao, forma)) = ponta else {
                return false;
            };
            let (Some(seta), Some(antiga)) =
                (self.antes_de(&id), self.antes_de(&ligacao.elemento_id))
            else {
                return true;
            };
            let era = if no_inicio {
                &seta.ligacao_inicio
            } else {
                &seta.ligacao_fim
            };
            let lugar = |s: &Geometria, f: &Geometria| {
                [f.x - s.x, f.y - s.y, f.largura, f.altura, f.angulo]
            };
            era.as_ref() != Some(ligacao)
                || lugar(seta, antiga)
                    .iter()
                    .zip(lugar(&g, forma))
                    .any(|(a, b)| (a - b).abs() > 0.011)
        };
        let (mudou_inicio, mudou_fim) = (mudou(&inicio, true), mudou(&fim, false));
        if !mudou_inicio && !mudou_fim {
            return;
        }
        let meio = |ponta: &Option<(Ligacao, Geometria)>, ou: Ponto| {
            ponta
                .as_ref()
                .map_or(ou, |(_, f)| [f.x + f.largura / 2.0, f.y + f.altura / 2.0])
        };
        let nova = |ponta: &Option<(Ligacao, Geometria)>, outro: Ponto| {
            ponta.as_ref().map(|(l, f)| {
                let folga = l.gap.unwrap_or(5.0).clamp(0.0, 32.0);
                ligacoes::ancora(f, l, outro, folga)
            })
        };
        // A ponta que não mudou também é refeita quando o lado em que ficou já não é o da
        // âncora: dali o trecho passaria por dentro da própria forma.
        let troca_de_lado = |ponta: &Option<(Ligacao, Geometria)>,
                             (ancora, saida): (Ponto, ligacoes::Rumo),
                             p: Ponto| {
            !junto(ancora, p)
                && ponta
                    .as_ref()
                    .is_some_and(|(_, f)| ligacoes::lado_de(ligacoes::caixa(f), p) != Some(saida))
        };
        let novo_inicio = nova(&inicio, meio(&fim, pontos[n - 1]))
            .filter(|&a| mudou_inicio || troca_de_lado(&inicio, a, pontos[0]));
        let novo_fim = nova(&fim, meio(&inicio, pontos[0]))
            .filter(|&a| mudou_fim || troca_de_lado(&fim, a, pontos[n - 1]));
        let s = novo_inicio.map_or(pontos[0], |(s, _)| s);
        let e = novo_fim.map_or(pontos[n - 1], |(e, _)| e);
        let mut cotovelo = self.cotovelo(&g, s, e);
        // Uma ponta refeita sai pelo lado que a âncora diz.
        if let Some((_, saida)) = novo_inicio {
            cotovelo.saida = saida;
        }
        if let Some((_, chegada)) = novo_fim {
            cotovelo.chegada = chegada;
        }
        let fixos = self.trechos_fixos(posicao);
        let indices = if fixos.is_empty() {
            pontos = ligacoes::rota_livre(&cotovelo);
            Vec::new()
        } else {
            // Os trechos das pontas continuam retos: o vizinho acompanha a ponta.
            for (ponta, vizinho, novo) in [(0, 1, s), (n - 1, n - 2, e)] {
                let eixo = usize::from(ligacoes::deitado(pontos[ponta], pontos[vizinho]));
                pontos[vizinho][eixo] = novo[eixo];
                pontos[ponta] = novo;
            }
            let (ajeitados, indices) = ligacoes::ajeitar(&cotovelo, pontos, fixos);
            pontos = ajeitados;
            indices
        };
        if pontos.len() < 2 {
            return;
        }
        self.escrever_pontos(posicao, &pontos);
        self.gravar_fixos(posicao, &indices);
    }

    /// Os trechos que a pessoa fixou numa seta de cotovelo, pelo número do ponto em que acabam.
    fn ler_fixos(&self, posicao: usize) -> Vec<usize> {
        let n = self.cena.elementos[posicao].geo.pontos.len();
        self.cena.elementos[posicao]
            .bruto
            .get("fixedSegments")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| t.get("index").and_then(Value::as_u64))
            .map(|i| i as usize)
            // O primeiro e o último trecho nunca são fixos.
            .filter(|&i| i >= 2 && i + 1 < n)
            .collect()
    }

    /// Os trechos fixados, pelas pontas de cada um.
    fn trechos_fixos(&self, posicao: usize) -> Vec<ligacoes::Trecho> {
        let pontos = desenho::pontos_absolutos(&self.cena.elementos[posicao].geo);
        self.ler_fixos(posicao)
            .into_iter()
            .map(|i| (pontos[i - 1], pontos[i]))
            .collect()
    }

    /// Escreve `fixedSegments` com as posições atuais dos pontos.
    fn gravar_fixos(&mut self, posicao: usize, indices: &[usize]) {
        let pontos = &self.cena.elementos[posicao].geo.pontos;
        let par = |p: (f64, f64)| Value::Array(vec![numero_json(p.0), numero_json(p.1)]);
        let mut indices: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&i| i >= 2 && i + 1 < pontos.len())
            .collect();
        indices.sort_unstable();
        indices.dedup();
        let lista: Vec<Value> = indices
            .iter()
            .map(|&i| json!({"index": i, "start": par(pontos[i - 1]), "end": par(pontos[i])}))
            .collect();
        let valor = if lista.is_empty() {
            Value::Null
        } else {
            Value::Array(lista)
        };
        let atual = self.cena.elementos[posicao].bruto.get("fixedSegments");
        // Sem nada fixado antes nem agora, a chave fica como estava.
        let vazio = |v: &Value| v.is_null() || v.as_array().is_some_and(Vec::is_empty);
        let atual = atual.unwrap_or(&Value::Null);
        if atual != &valor && !(vazio(atual) && vazio(&valor)) {
            self.mudar(posicao, |bruto| {
                bruto.insert("fixedSegments".to_owned(), valor);
            });
        }
    }

    /// Leva o trecho que acaba no ponto `indice` de uma seta de cotovelo até `valor` (o `y` de um
    /// trecho deitado, o `x` de um em pé) e o deixa fixado. As pontas não saem do lugar.
    pub fn mover_trecho(&mut self, id: &str, indice: usize, valor: f64) -> Result<(), ErroEscrita> {
        let posicao = self.posicao(id)?;
        let g = &self.cena.elementos[posicao].geo;
        if !matches!(g.tipo, Tipo::Linha | Tipo::Seta) || !g.cotovelo {
            return Err(ErroEscrita::ValorInvalido("sem trechos editáveis"));
        }
        if !valor.is_finite() || indice == 0 || indice >= g.pontos.len() {
            return Err(ErroEscrita::ValorInvalido("trecho"));
        }
        let mut pontos = desenho::pontos_absolutos(g);
        let eixo = usize::from(ligacoes::deitado(pontos[indice - 1], pontos[indice]));
        if (pontos[indice][eixo] - valor).abs() < 0.011 {
            return Ok(());
        }
        let mut fixos: Vec<ligacoes::Trecho> = self
            .ler_fixos(posicao)
            .into_iter()
            .filter(|&i| i != indice)
            .map(|i| (pontos[i - 1], pontos[i]))
            .collect();
        let n = pontos.len();
        let cotovelo = self.cotovelo(g, pontos[0], pontos[n - 1]);
        // Onde acaba o pedaço reto que continua saindo da forma quando se leva o trecho da ponta.
        let toco = |ponta: Ponto, vizinho: Ponto| {
            let (dx, dy) = (vizinho[0] - ponta[0], vizinho[1] - ponta[1]);
            let tamanho = dx.hypot(dy);
            let anda = (tamanho / 2.0).clamp(8.0, 30.0) / tamanho.max(1e-9);
            [ponta[0] + dx * anda, ponta[1] + dy * anda]
        };
        let mut i = indice;
        // Na ponta, o toco fica; o trecho levado começa depois dele, ligado por um atravessado.
        if indice == n - 1 {
            let q = toco(pontos[n - 1], pontos[n - 2]);
            pontos.splice(n - 1..n - 1, [q, q]);
        }
        if indice == 1 {
            let q = toco(pontos[0], pontos[1]);
            pontos.splice(1..1, [q, q]);
            i += 2;
        }
        pontos[i - 1][eixo] = valor;
        pontos[i][eixo] = valor;
        fixos.push((pontos[i - 1], pontos[i]));
        let (pontos, indices) = ligacoes::ajeitar(&cotovelo, pontos, fixos);
        if pontos.len() < 2 {
            return Ok(());
        }
        self.escrever_pontos(posicao, &pontos);
        self.gravar_fixos(posicao, &indices);
        self.centrar_rotulo(posicao);
        Ok(())
    }

    fn ajustar_pontas(&mut self, posicao: usize) {
        let g = self.cena.elementos[posicao].geo.clone();
        if g.cotovelo {
            self.ajustar_cotovelo(posicao);
            return;
        }
        if g.pontos.len() < 2 {
            return;
        }
        let (inicio, fim) = (self.presa(&g.ligacao_inicio), self.presa(&g.ligacao_fim));
        if inicio.is_none() && fim.is_none() {
            return;
        }
        let mut pontos = desenho::pontos_absolutos(&g);
        let n = pontos.len();
        let (segundo, penultimo) = (pontos[1], pontos[n - 2]);
        let centro = |f: &Geometria| [f.x + f.largura / 2.0, f.y + f.altura / 2.0];
        // Numa seta de dois pontos, cada ponta olha para o alvo da outra.
        let foco_inicio = inicio.as_ref().map(|(l, f)| {
            let de_la = match &fim {
                Some((_, outra)) if n == 2 => centro(outra),
                _ => segundo,
            };
            ligacoes::foco(f, l, de_la)
        });
        let foco_fim = fim.as_ref().map(|(l, f)| {
            let de_la = match &inicio {
                Some((_, outra)) if n == 2 => centro(outra),
                _ => penultimo,
            };
            ligacoes::foco(f, l, de_la)
        });
        let ponta = |l: &Ligacao, f: &Geometria, de: Ponto, alvo: Ponto| {
            if l.modo.as_deref() == Some("inside") {
                return alvo;
            }
            ligacoes::entrada(f, de, alvo, l.gap.unwrap_or(1.0)).unwrap_or(alvo)
        };
        if let Some((l, f)) = &inicio
            && let Some(alvo) = foco_inicio
        {
            let de = foco_fim.filter(|_| n == 2).unwrap_or(segundo);
            pontos[0] = ponta(l, f, de, alvo);
        }
        if let Some((l, f)) = &fim
            && let Some(alvo) = foco_fim
        {
            let de = foco_inicio.filter(|_| n == 2).unwrap_or(penultimo);
            pontos[n - 1] = ponta(l, f, de, alvo);
        }
        self.escrever_pontos(posicao, &pontos);
    }

    /// Grava os pontos (em coordenadas do desenho) de uma linha ou seta, sem ângulo: os pontos já
    /// saem girados. Não muda nada se o caminho é o mesmo.
    fn escrever_pontos(&mut self, posicao: usize, pontos: &[Ponto]) {
        let g = self.cena.elementos[posicao].geo.clone();
        let origem = [duas_casas(pontos[0][0]), duas_casas(pontos[0][1])];
        let relativos: Vec<Ponto> = pontos
            .iter()
            .map(|p| [duas_casas(p[0] - origem[0]), duas_casas(p[1] - origem[1])])
            .collect();
        let perto = |a: f64, b: f64| (a - b).abs() < 0.011;
        let igual = perto(g.x, origem[0])
            && perto(g.y, origem[1])
            && g.angulo == 0.0
            && g.pontos.len() == relativos.len()
            && g.pontos
                .iter()
                .zip(&relativos)
                .all(|(a, b)| perto(a.0, b[0]) && perto(a.1, b[1]));
        if igual {
            return;
        }
        let faixa = |eixo: usize| {
            let (mut menor, mut maior) = (0.0f64, 0.0f64);
            for p in &relativos {
                menor = menor.min(p[eixo]);
                maior = maior.max(p[eixo]);
            }
            duas_casas(maior - menor)
        };
        let (largura, altura) = (faixa(0), faixa(1));
        let lista: Vec<Value> = relativos
            .iter()
            .map(|p| Value::Array(vec![numero_json(p[0]), numero_json(p[1])]))
            .collect();
        self.mudar(posicao, |bruto| {
            for (chave, valor) in [
                ("x", origem[0]),
                ("y", origem[1]),
                ("width", largura),
                ("height", altura),
                ("angle", 0.0),
            ] {
                bruto.insert(chave.to_owned(), numero_json(valor));
            }
            bruto.insert("points".to_owned(), Value::Array(lista));
        });
    }

    /// Troca o caminho de uma linha ou seta (em coordenadas do desenho). Não mexe nas ligações.
    pub fn definir_pontos(&mut self, id: &str, pontos: &[Ponto]) -> Result<(), ErroEscrita> {
        let posicao = self.posicao(id)?;
        let g = &self.cena.elementos[posicao].geo;
        if !matches!(g.tipo, Tipo::Linha | Tipo::Seta) || g.cotovelo {
            return Err(ErroEscrita::ValorInvalido("sem pontos editáveis"));
        }
        if pontos.len() < 2 || pontos.iter().flatten().any(|v| !v.is_finite()) {
            return Err(ErroEscrita::ValorInvalido("pontos"));
        }
        self.escrever_pontos(posicao, pontos);
        Ok(())
    }

    /// Prende uma ponta da seta em `forma`, ou a solta (`None`). Se já está presa nela, fica
    /// como está.
    pub fn ligar_ponta(
        &mut self,
        seta: &str,
        no_inicio: bool,
        forma: Option<&str>,
    ) -> Result<(), ErroEscrita> {
        let posicao = self.posicao(seta)?;
        let g = &self.cena.elementos[posicao].geo;
        let presa = |l: &Option<Ligacao>| l.as_ref().map(|l| l.elemento_id.clone());
        let (inicio, fim) = (presa(&g.ligacao_inicio), presa(&g.ligacao_fim));
        let (atual, outra) = if no_inicio {
            (inicio, fim)
        } else {
            (fim, inicio)
        };
        if atual.as_deref() == forma {
            return Ok(());
        }
        if let Some(antiga) = atual {
            let chave = if no_inicio {
                "startBinding"
            } else {
                "endBinding"
            };
            self.mudar(posicao, |bruto| {
                bruto.insert(chave.to_owned(), Value::Null);
            });
            if outra.as_ref() != Some(&antiga) {
                self.despregar(&antiga, seta);
            }
        }
        match forma {
            Some(forma) => self.ligar_seta(seta, no_inicio, forma),
            None => Ok(()),
        }
    }

    /// Põe um link num elemento, como o menu faz: um `[[...]]` precisa do id de 8 caracteres
    /// para entrar em `## Element Links`, então o elemento ganha um. Devolve o id que ficou.
    pub fn dar_link(&mut self, id: &str, link: &str) -> Result<String, ErroEscrita> {
        let id = if link.contains("[[") && id.chars().count() != 8 {
            self.renomear(id)?
        } else {
            id.to_owned()
        };
        self.definir_link(&id, Some(link))?;
        Ok(id)
    }

    /// Troca o id de um elemento, com todas as referências a ele. Para o arquivo, o antigo é
    /// apagado e um igual nasce no lugar.
    fn renomear(&mut self, id: &str) -> Result<String, ErroEscrita> {
        let posicao = self.posicao(id)?;
        let novo = self.id_novo(8);
        for outra in 0..self.cena.elementos.len() {
            if outra == posicao {
                continue;
            }
            let mut bruto = self.cena.elementos[outra].bruto.clone();
            if trocar_referencias(&mut bruto, id, &novo) {
                self.mudar(outra, |atual| *atual = bruto);
            }
        }
        self.anotar(posicao);
        self.removidos.insert(id.to_owned());
        let elemento = &mut self.cena.elementos[posicao];
        elemento.id.clone_from(&novo);
        elemento
            .bruto
            .insert("id".to_owned(), Value::String(novo.clone()));
        elemento.reler_geometria();
        if let Some(texto) = self.cena.textos_md.remove(id) {
            self.cena.textos_md.insert(novo.clone(), texto);
        }
        if let Some(link) = self.cena.links_md.remove(id) {
            self.cena.links_md.insert(novo.clone(), link);
        }
        self.aberto
            .anotados
            .insert(novo.clone(), self.aberto.elementos.len());
        self.aberto.elementos.push(Mudanca {
            id: novo.clone(),
            antes: None,
            depois: None,
        });
        self.reindexar();
        self.cena.revisao += 1;
        Ok(novo)
    }

    /// O rótulo de uma linha ou seta fica no meio do caminho, sem girar.
    fn centrar_rotulo(&mut self, posicao: usize) {
        let linha = &self.cena.elementos[posicao];
        let Some(meio) = ligacoes::meio(&desenho::pontos_absolutos(&linha.geo)) else {
            return;
        };
        let id = linha.id.clone();
        let rotulos: Vec<(usize, f64, f64)> = self
            .cena
            .elementos
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                !t.geo.apagado
                    && t.geo.tipo == Tipo::Texto
                    && t.geo.container.as_deref() == Some(id.as_str())
            })
            .filter_map(|(p, t)| {
                let x = duas_casas(meio[0] - t.geo.largura / 2.0);
                let y = duas_casas(meio[1] - t.geo.altura / 2.0);
                let mudou = (t.geo.x - x).abs() >= 0.011
                    || (t.geo.y - y).abs() >= 0.011
                    || t.geo.angulo != 0.0;
                mudou.then_some((p, x, y))
            })
            .collect();
        for (p, x, y) in rotulos {
            self.mudar(p, |bruto| {
                for (chave, valor) in [("x", x), ("y", y), ("angle", 0.0)] {
                    bruto.insert(chave.to_owned(), numero_json(valor));
                }
            });
        }
    }

    /// Prende uma ponta da seta numa forma, na forma de ligação que o arquivo já usa.
    pub fn ligar_seta(
        &mut self,
        seta: &str,
        no_inicio: bool,
        forma: &str,
    ) -> Result<(), ErroEscrita> {
        let posicao = self.posicao(seta)?;
        let alvo = self.posicao(forma)?;
        if self.cena.elementos[posicao].geo.tipo != Tipo::Seta {
            return Err(ErroEscrita::ValorInvalido("só uma seta se prende"));
        }
        if !ligacoes::ligavel(&self.cena.elementos[alvo].geo.tipo) {
            return Err(ErroEscrita::ValorInvalido("a seta não se prende nisso"));
        }
        let forma_nova = self
            .cena
            .elementos
            .iter()
            .flat_map(|e| [&e.geo.ligacao_inicio, &e.geo.ligacao_fim])
            .flatten()
            .any(|l| l.focus.is_none() && l.ponto_fixo.is_some());
        let ligacao = if forma_nova {
            json!({"elementId": forma, "fixedPoint": [0.5001, 0.5001], "mode": "orbit"})
        } else {
            json!({"elementId": forma, "focus": 0, "gap": 4})
        };
        let chave = if no_inicio {
            "startBinding"
        } else {
            "endBinding"
        };
        self.mudar(posicao, |bruto| {
            bruto.insert(chave.to_owned(), ligacao);
        });
        self.prender(alvo, seta, "arrow");
        Ok(())
    }

    /// As linhas entre `ids` que se moveram soltam as pontas presas em quem ficou parado.
    pub fn soltar_pontas(&mut self, ids: &[&str]) -> Result<(), ErroEscrita> {
        let filhos = self.filhos_de_moldura(ids);
        let pedidos: HashSet<&str> = ids
            .iter()
            .copied()
            .chain(filhos.iter().map(String::as_str))
            .collect();
        for &id in ids {
            let posicao = self.posicao(id)?;
            // Só a seta que andou se solta.
            if !self.alterado(id) {
                continue;
            }
            let g = &self.cena.elementos[posicao].geo;
            if !matches!(g.tipo, Tipo::Linha | Tipo::Seta) {
                continue;
            }
            let pontas = [
                ("startBinding", &g.ligacao_inicio),
                ("endBinding", &g.ligacao_fim),
            ];
            let soltas: Vec<(&str, String)> = pontas
                .iter()
                .filter_map(|&(chave, ligacao)| {
                    let forma = &ligacao.as_ref()?.elemento_id;
                    (!pedidos.contains(forma.as_str())).then(|| (chave, forma.clone()))
                })
                .collect();
            let ficam: Vec<String> = pontas
                .iter()
                .filter_map(|&(_, ligacao)| {
                    let forma = &ligacao.as_ref()?.elemento_id;
                    pedidos.contains(forma.as_str()).then(|| forma.clone())
                })
                .collect();
            for (chave, forma) in soltas {
                self.mudar(posicao, |bruto| {
                    bruto.insert(chave.to_owned(), Value::Null);
                });
                if !ficam.contains(&forma) {
                    self.despregar(&forma, id);
                }
            }
        }
        Ok(())
    }

    /// Acrescenta `{id, type}` ao `boundElements` do elemento.
    fn prender(&mut self, posicao: usize, id: &str, tipo: &str) {
        let ja = self.cena.elementos[posicao]
            .bruto
            .get("boundElements")
            .and_then(Value::as_array)
            .is_some_and(|lista| lista.iter().any(|item| item["id"] == id));
        if ja {
            return;
        }
        let item = json!({"id": id, "type": tipo});
        self.mudar(posicao, |bruto| match bruto.get_mut("boundElements") {
            Some(Value::Array(lista)) => lista.push(item),
            _ => {
                bruto.insert("boundElements".to_owned(), Value::Array(vec![item]));
            }
        });
    }

    fn despregar(&mut self, forma: &str, id: &str) {
        let Ok(posicao) = self.posicao(forma) else {
            return;
        };
        let preso = self.cena.elementos[posicao]
            .bruto
            .get("boundElements")
            .and_then(Value::as_array)
            .is_some_and(|lista| lista.iter().any(|item| item["id"] == id));
        if preso {
            self.mudar(posicao, |bruto| {
                if let Some(Value::Array(lista)) = bruto.get_mut("boundElements") {
                    lista.retain(|item| item["id"] != id);
                }
            });
        }
    }

    /// Cria o texto preso numa forma ou o rótulo de uma linha, centrado. Devolve o id do texto.
    pub fn inserir_texto_em(
        &mut self,
        forma: &str,
        cru: &str,
        medido: &TextoMedido,
    ) -> Result<String, ErroEscrita> {
        let posicao = self.posicao(forma)?;
        let g = self.cena.elementos[posicao].geo.clone();
        let linha = matches!(g.tipo, Tipo::Linha | Tipo::Seta);
        let centro = if linha {
            ligacoes::meio(&desenho::pontos_absolutos(&g)).unwrap_or([g.x, g.y])
        } else {
            [g.x + g.largura / 2.0, g.y + g.altura / 2.0]
        };
        let cor = if g.traco.is_empty() || g.traco == "transparent" {
            "#1e1e1e"
        } else {
            g.traco.as_str()
        };
        let Value::Object(dados) = json!({
            "type": "text",
            "x": numero_json(duas_casas(centro[0] - medido.largura / 2.0)),
            "y": numero_json(duas_casas(centro[1] - medido.altura / 2.0)),
            "width": numero_json(duas_casas(medido.largura)),
            "height": numero_json(duas_casas(medido.altura)),
            "angle": numero_json(if linha { 0.0 } else { g.angulo }),
            "strokeColor": cor,
            "groupIds": g.grupos,
            "frameId": g.moldura,
            "text": cru,
            "textAlign": "center",
            "verticalAlign": "middle",
            "containerId": forma,
        }) else {
            return Err(ErroEscrita::ValorInvalido("texto"));
        };
        let id = self.inserir(dados)?;
        let novo = self.posicao(&id)?;
        let quebrado = medido.quebrado.clone();
        self.mudar(novo, |bruto| {
            bruto.insert("text".to_owned(), Value::String(quebrado));
        });
        self.prender(posicao, &id, "text");
        Ok(id)
    }

    // -----------------------------------------------------------------------------------------
    // Grupos e estilo
    // -----------------------------------------------------------------------------------------

    /// Junta os elementos (e o texto preso neles) num grupo novo, por fora dos que já têm.
    pub fn agrupar(&mut self, ids: &[&str]) -> Result<(), ErroEscrita> {
        let posicoes = self.com_textos_presos(ids)?;
        if ids.len() < 2 {
            return Ok(());
        }
        let primeiro = posicoes
            .first()
            .and_then(|&p| self.cena.elementos[p].geo.grupos.last());
        // Já são um grupo só.
        if primeiro.is_some()
            && posicoes
                .iter()
                .all(|&p| self.cena.elementos[p].geo.grupos.last() == primeiro)
        {
            return Ok(());
        }
        let grupo = self.id_novo(21);
        for posicao in posicoes {
            let grupo = Value::String(grupo.clone());
            self.mudar(posicao, |bruto| match bruto.get_mut("groupIds") {
                Some(Value::Array(lista)) => lista.push(grupo),
                _ => {
                    bruto.insert("groupIds".to_owned(), Value::Array(vec![grupo]));
                }
            });
        }
        Ok(())
    }

    /// Desfaz o grupo de fora dos elementos dados.
    pub fn desagrupar(&mut self, ids: &[&str]) -> Result<(), ErroEscrita> {
        let mut fora: HashSet<String> = HashSet::new();
        for &id in ids {
            let posicao = self.posicao(id)?;
            fora.extend(self.cena.elementos[posicao].geo.grupos.last().cloned());
        }
        for posicao in 0..self.cena.elementos.len() {
            let g = &self.cena.elementos[posicao].geo;
            if g.apagado || !g.grupos.iter().any(|grupo| fora.contains(grupo)) {
                continue;
            }
            self.mudar(posicao, |bruto| {
                if let Some(Value::Array(lista)) = bruto.get_mut("groupIds") {
                    lista.retain(|grupo| grupo.as_str().is_none_or(|g| !fora.contains(g)));
                }
            });
        }
        Ok(())
    }

    /// Troca uma chave de estilo. A cor do traço e a opacidade valem também para o texto preso.
    pub fn definir_estilo(
        &mut self,
        ids: &[&str],
        chave: &str,
        valor: Value,
    ) -> Result<(), ErroEscrita> {
        const ESTILOS: [&str; 8] = [
            "startArrowhead",
            "endArrowhead",
            "strokeColor",
            "backgroundColor",
            "fillStyle",
            "strokeWidth",
            "strokeStyle",
            "opacity",
        ];
        if !ESTILOS.contains(&chave) {
            return Err(ErroEscrita::ValorInvalido("estilo"));
        }
        let posicoes = if matches!(chave, "strokeColor" | "opacity") {
            self.com_textos_presos(ids)?
        } else {
            let mut posicoes = ids
                .iter()
                .map(|id| self.posicao(id))
                .collect::<Result<Vec<usize>, _>>()?;
            // Só linha e seta têm ponta.
            if chave.ends_with("Arrowhead") {
                posicoes.retain(|&p| {
                    matches!(self.cena.elementos[p].geo.tipo, Tipo::Linha | Tipo::Seta)
                });
            }
            posicoes
        };
        for posicao in posicoes {
            if !ja_vale(&self.cena.elementos[posicao], chave, &valor) {
                let valor = valor.clone();
                self.mudar(posicao, |bruto| {
                    bruto.insert(chave.to_owned(), valor);
                });
            }
        }
        Ok(())
    }

    /// Liga ou desliga os cantos arredondados (`roundness`), com o tipo que cada forma usa.
    pub fn arredondar(&mut self, ids: &[&str], redondo: bool) -> Result<(), ErroEscrita> {
        for id in ids {
            let posicao = self.posicao(id)?;
            let g = &self.cena.elementos[posicao].geo;
            let tipo = match g.tipo {
                Tipo::Retangulo | Tipo::Imagem => 3,
                Tipo::Losango | Tipo::Linha | Tipo::Seta => 2,
                _ => continue,
            };
            if g.arredondamento.is_some() == redondo {
                continue;
            }
            let valor = if redondo {
                json!({ "type": tipo })
            } else {
                Value::Null
            };
            self.mudar(posicao, |bruto| {
                bruto.insert("roundness".to_owned(), valor);
            });
        }
        Ok(())
    }

    fn ids_em_ordem(&self) -> Vec<String> {
        self.cena.elementos.iter().map(|e| e.id.clone()).collect()
    }

    /// Põe os elementos na ordem dos ids dados (quem não está na lista vai para o fim).
    fn ordenar(&mut self, ordem: &[String]) {
        let lugar: HashMap<&str, usize> = ordem
            .iter()
            .enumerate()
            .rev()
            .map(|(posicao, id)| (id.as_str(), posicao))
            .collect();
        self.cena
            .elementos
            .sort_by_key(|e| lugar.get(e.id.as_str()).copied().unwrap_or(usize::MAX));
        self.reindexar();
    }

    /// Fecha o gesto: vira um passo do desfazer. `false` se nada mudou.
    pub fn concluir_passo(&mut self) -> bool {
        self.ajustar_molduras();
        let mut passo = std::mem::take(&mut self.aberto);
        for mudanca in &mut passo.elementos {
            mudanca.depois = self.cena.por_id.get(&mudanca.id).map(|&p| self.estado(p));
        }
        passo.elementos.retain(|m| m.antes != m.depois);
        for mudanca in &mut passo.arquivos {
            mudanca.depois = self.cena.arquivos_md.get(&mudanca.file_id).cloned();
        }
        passo.arquivos.retain(|m| m.antes != m.depois);
        if let Some((antes, _)) = passo.ordem.take() {
            let depois = self.ids_em_ordem();
            if antes != depois {
                passo.ordem = Some((antes, depois));
            }
        }
        if passo.vazio() {
            return false;
        }
        self.feitos.push(passo);
        if self.feitos.len() > LIMITE_DESFAZER {
            self.feitos.remove(0);
        }
        true
    }

    /// Abandona o gesto em andamento (Esc): a cena volta ao que era.
    pub fn cancelar_passo(&mut self) {
        let passo = std::mem::take(&mut self.aberto);
        self.aplicar(&passo, true);
    }

    pub fn desfazer(&mut self) -> bool {
        self.concluir_passo();
        let Some(passo) = self.feitos.pop() else {
            return false;
        };
        self.aplicar(&passo, true);
        self.desfeitos.push(passo);
        true
    }

    pub fn refazer(&mut self) -> bool {
        self.concluir_passo();
        let Some(passo) = self.desfeitos.pop() else {
            return false;
        };
        self.aplicar(&passo, false);
        self.feitos.push(passo);
        true
    }

    fn posicao(&self, id: &str) -> Result<usize, ErroEscrita> {
        let &posicao = self
            .cena
            .por_id
            .get(id)
            .ok_or_else(|| ErroEscrita::ElementoNaoEncontrado(id.to_owned()))?;
        if self.cena.elementos[posicao].id_temporario {
            return Err(ErroEscrita::ElementoSemId);
        }
        Ok(posicao)
    }

    /// Os ids do que está dentro das molduras entre `ids` (sem repetir os pedidos).
    fn filhos_de_moldura(&self, ids: &[&str]) -> Vec<String> {
        let molduras: HashSet<&str> = ids
            .iter()
            .filter(|id| self.cena.elemento(id).is_some_and(|e| e_moldura(&e.geo)))
            .copied()
            .collect();
        if molduras.is_empty() {
            return Vec::new();
        }
        let pedidos: HashSet<&str> = ids.iter().copied().collect();
        self.cena
            .vivos()
            .filter(|e| {
                !e.id_temporario
                    && !pedidos.contains(e.id.as_str())
                    && e.geo
                        .moldura
                        .as_deref()
                        .is_some_and(|m| molduras.contains(m))
            })
            .map(|e| e.id.clone())
            .collect()
    }

    /// Quem o gesto moveu passa a ser da moldura que contém o seu centro, ou de nenhuma. O texto
    /// preso segue a forma.
    fn ajustar_molduras(&mut self) {
        let molduras: Vec<(String, Geometria)> = self
            .cena
            .vivos()
            .filter(|e| !e.id_temporario && e_moldura(&e.geo))
            .map(|e| (e.id.clone(), e.geo.clone()))
            .collect();
        if molduras.is_empty() {
            return;
        }
        let dentro = |g: &Geometria, ponto: Ponto| {
            ponto[0] >= g.x
                && ponto[0] <= g.x + g.largura
                && ponto[1] >= g.y
                && ponto[1] <= g.y + g.altura
        };
        let mut movidos: Vec<usize> = self
            .aberto
            .elementos
            .iter()
            .filter(|m| {
                let Some(agora) = self.cena.elemento(&m.id) else {
                    return false;
                };
                !agora.geo.apagado
                    && !e_moldura(&agora.geo)
                    && m.antes
                        .as_ref()
                        .is_none_or(|a| !mesmo_lugar(&a.geo, &agora.geo))
            })
            .filter_map(|m| self.cena.por_id.get(&m.id).copied())
            .collect();
        // Uma moldura que mudou de tamanho reavalia quem está nela e quem passou a caber.
        let redimensionadas: Vec<&(String, Geometria)> = molduras
            .iter()
            .filter(|(id, m)| {
                self.antes_de(id).is_some_and(|a| {
                    (a.largura - m.largura).abs() > 0.011 || (a.altura - m.altura).abs() > 0.011
                })
            })
            .collect();
        // Os que só entraram na conta porque a moldura mudou, sem sair do lugar.
        let mut parados: HashSet<usize> = HashSet::new();
        if !redimensionadas.is_empty() {
            let mudou_de_lado = |e: &&Elemento| {
                redimensionadas.iter().any(|(id, m)| {
                    e.geo.moldura.as_ref() == Some(id) || dentro(m, centro_de(&e.geo))
                })
            };
            let formas: HashSet<&str> = self
                .cena
                .vivos()
                .filter(|e| !e.id_temporario && !e_moldura(&e.geo) && e.geo.container.is_none())
                .filter(mudou_de_lado)
                .map(|e| e.id.as_str())
                .collect();
            let reavaliados: Vec<usize> = self
                .cena
                .vivos()
                .filter(|e| !e.id_temporario && !e_moldura(&e.geo))
                .filter(|e| match e.geo.container.as_deref() {
                    Some(forma) => formas.contains(forma),
                    None => formas.contains(e.id.as_str()),
                })
                .filter_map(|e| self.cena.por_id.get(&e.id).copied())
                .collect();
            parados.extend(reavaliados.iter().filter(|p| !movidos.contains(p)));
            movidos.extend(reavaliados);
            movidos.sort_unstable();
            movidos.dedup();
        }
        // As formas antes dos textos presos nelas.
        movidos.sort_by_key(|&p| self.cena.elementos[p].geo.container.is_some());
        for posicao in movidos {
            let g = &self.cena.elementos[posicao].geo;
            let forma = g.container.as_deref().and_then(|c| self.cena.elemento(c));
            let nova = match forma {
                Some(forma) => forma.geo.moldura.clone(),
                None => {
                    let centro = centro_de(g);
                    // Quem já estava e não saiu do lugar só deixa a moldura redimensionada
                    // quando deixa de cruzá-la.
                    let atual = g.moldura.as_ref().filter(|atual| {
                        molduras.iter().any(|(id, m)| {
                            id == *atual
                                && (dentro(m, centro)
                                    || (parados.contains(&posicao)
                                        && redimensionadas.iter().any(|(r, _)| r == id)
                                        && cruzam(g, m)))
                        })
                    });
                    atual.cloned().or_else(|| {
                        molduras
                            .iter()
                            .rev()
                            .find(|(_, m)| dentro(m, centro))
                            .map(|(id, _)| id.clone())
                    })
                }
            };
            if nova != g.moldura {
                self.mudar(posicao, |bruto| {
                    bruto.insert(
                        "frameId".to_owned(),
                        nova.map_or(Value::Null, Value::String),
                    );
                });
            }
        }
    }

    /// As posições dos elementos pedidos e dos textos presos dentro deles. Confere todos os ids
    /// antes de qualquer mudança.
    fn com_textos_presos(&self, ids: &[&str]) -> Result<Vec<usize>, ErroEscrita> {
        let mut posicoes = Vec::with_capacity(ids.len());
        let mut vistas = HashSet::with_capacity(ids.len());
        for id in ids {
            let posicao = self.posicao(id)?;
            if vistas.insert(posicao) {
                posicoes.push(posicao);
            }
        }
        let escolhidos: HashSet<&str> = posicoes
            .iter()
            .map(|&p| self.cena.elementos[p].id.as_str())
            .collect();
        let presos: Vec<usize> = self
            .cena
            .elementos
            .iter()
            .enumerate()
            .filter(|(p, e)| {
                !vistas.contains(p)
                    && !e.geo.apagado
                    && !e.id_temporario
                    && e.geo.tipo == Tipo::Texto
                    && e.geo
                        .container
                        .as_deref()
                        .is_some_and(|c| escolhidos.contains(c))
            })
            .map(|(p, _)| p)
            .collect();
        posicoes.extend(presos);
        Ok(posicoes)
    }

    fn estado(&self, posicao: usize) -> Estado {
        let elemento = &self.cena.elementos[posicao];
        Estado {
            posicao,
            bruto: elemento.bruto.clone(),
            geo: elemento.geo.clone(),
            texto_md: self.cena.textos_md.get(&elemento.id).cloned(),
            link_md: self.cena.links_md.get(&elemento.id).cloned(),
        }
    }

    /// Guarda o "antes" do elemento na primeira vez que o gesto o toca.
    fn anotar(&mut self, posicao: usize) {
        self.desfeitos.clear();
        let id = &self.cena.elementos[posicao].id;
        if self.aberto.anotados.contains_key(id) {
            return;
        }
        let mudanca = Mudanca {
            id: id.clone(),
            antes: Some(self.estado(posicao)),
            depois: None,
        };
        self.aberto
            .anotados
            .insert(mudanca.id.clone(), self.aberto.elementos.len());
        self.aberto.elementos.push(mudanca);
    }

    fn mudar(&mut self, posicao: usize, mudanca: impl FnOnce(&mut Map<String, Value>)) {
        self.anotar(posicao);
        let elemento = &mut self.cena.elementos[posicao];
        mudanca(&mut elemento.bruto);
        elemento.reler_geometria();
        self.cena.revisao += 1;
    }

    /// Repõe um lado do passo. Os lugares mudam de uma vez só no fim: repor um a um, refazendo o
    /// índice, custaria o quadrado do número de elementos.
    fn aplicar(&mut self, passo: &Passo, desfazendo: bool) {
        let mut mudancas: Vec<&Mudanca> = passo.elementos.iter().collect();
        if desfazendo {
            mudancas.reverse();
        }
        let mut tirar: HashSet<&str> = HashSet::new();
        let mut por: Vec<(&str, &Estado)> = Vec::new();
        for mudanca in mudancas {
            let id = mudanca.id.as_str();
            let alvo = if desfazendo {
                &mudanca.antes
            } else {
                &mudanca.depois
            };
            let Some(estado) = alvo else {
                tirar.insert(id);
                self.removidos.insert(id.to_owned());
                self.cena.textos_md.remove(id);
                self.cena.links_md.remove(id);
                continue;
            };
            self.removidos.remove(id);
            repor_entrada(&mut self.cena.textos_md, id, estado.texto_md.as_ref());
            repor_entrada(&mut self.cena.links_md, id, estado.link_md.as_ref());
            match self.cena.por_id.get(id) {
                Some(&posicao) => {
                    let elemento = &mut self.cena.elementos[posicao];
                    elemento.bruto = estado.bruto.clone();
                    elemento.geo = estado.geo.clone();
                }
                None => por.push((id, estado)),
            }
        }
        if !tirar.is_empty() || !por.is_empty() {
            if !tirar.is_empty() {
                self.cena
                    .elementos
                    .retain(|e| !tirar.contains(e.id.as_str()));
            }
            if !por.is_empty() {
                por.sort_by_key(|(_, estado)| estado.posicao);
                let antigos = std::mem::take(&mut self.cena.elementos);
                let mut novos = Vec::with_capacity(antigos.len() + por.len());
                let mut antigos = antigos.into_iter();
                for (id, estado) in por {
                    while novos.len() < estado.posicao {
                        let Some(elemento) = antigos.next() else {
                            break;
                        };
                        novos.push(elemento);
                    }
                    novos.push(Elemento {
                        id: id.to_owned(),
                        id_temporario: false,
                        bruto: estado.bruto.clone(),
                        geo: estado.geo.clone(),
                        versao_lida: 0,
                    });
                }
                novos.extend(antigos);
                self.cena.elementos = novos;
            }
            self.reindexar();
        }
        for mudanca in &passo.arquivos {
            let alvo = if desfazendo {
                &mudanca.antes
            } else {
                &mudanca.depois
            };
            repor_entrada(&mut self.cena.arquivos_md, &mudanca.file_id, alvo.as_ref());
        }
        if let Some((antes, depois)) = &passo.ordem {
            let alvo = if desfazendo { antes } else { depois };
            // Num gesto cancelado o "depois" ainda não foi guardado.
            if !alvo.is_empty() {
                self.ordenar(alvo);
            }
        }
        self.cena.revisao += 1;
    }

    fn reindexar(&mut self) {
        self.cena.por_id.clear();
        for (posicao, elemento) in self.cena.elementos.iter().enumerate() {
            self.cena
                .por_id
                .entry(elemento.id.clone())
                .or_insert(posicao);
        }
    }

    fn id_livre(&self, id: &str) -> bool {
        !self.cena.por_id.contains_key(id)
            && !self.removidos.contains(id)
            && !self.cena.textos_md.contains_key(id)
            && !self.cena.links_md.contains_key(id)
    }

    fn id_novo(&self, tamanho: usize) -> String {
        const LETRAS: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";
        loop {
            let id: String = (0..tamanho)
                .map(|_| char::from(LETRAS[fastrand::usize(..LETRAS.len())]))
                .collect();
            if self.id_livre(&id) {
                return id;
            }
        }
    }
}

/// A ponta está na âncora, a menos do arredondamento do arquivo.
fn junto(a: Ponto, b: Ponto) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 0.05
}

/// As caixas dos dois elementos se tocam (numa linha, a dos pontos).
fn cruzam(a: &Geometria, b: &Geometria) -> bool {
    let caixa = |g: &Geometria| {
        let linear = matches!(g.tipo, Tipo::Linha | Tipo::Seta | Tipo::TracoLivre);
        if !linear || g.pontos.is_empty() {
            return ligacoes::caixa(g);
        }
        desenho::pontos_absolutos(g).iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |r, p| {
                [
                    r[0].min(p[0]),
                    r[1].min(p[1]),
                    r[2].max(p[0]),
                    r[3].max(p[1]),
                ]
            },
        )
    };
    let (a, b) = (caixa(a), caixa(b));
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

fn e_moldura(g: &Geometria) -> bool {
    matches!(g.tipo, Tipo::Moldura | Tipo::MolduraMagica)
}

/// Mesmo lugar, tamanho, giro e caminho.
fn mesmo_lugar(a: &Geometria, b: &Geometria) -> bool {
    let perto = |a: f64, b: f64| (a - b).abs() < 1e-6;
    perto(a.x, b.x)
        && perto(a.y, b.y)
        && perto(a.largura, b.largura)
        && perto(a.altura, b.altura)
        && perto(a.angulo, b.angulo)
        && a.pontos.len() == b.pontos.len()
        && a.pontos
            .iter()
            .zip(&b.pontos)
            .all(|(p, q)| perto(p.0, q.0) && perto(p.1, q.1))
}

/// O centro da caixa (numa linha, o da caixa dos pontos).
fn centro_de(g: &Geometria) -> Ponto {
    let linear = matches!(g.tipo, Tipo::Linha | Tipo::Seta | Tipo::TracoLivre);
    let infinito = (f64::INFINITY, f64::NEG_INFINITY);
    let ((x0, x1), (y0, y1)) = g
        .pontos
        .iter()
        .fold((infinito, infinito), |(h, v), &(px, py)| {
            ((h.0.min(px), h.1.max(px)), (v.0.min(py), v.1.max(py)))
        });
    if linear && x0.is_finite() && y0.is_finite() {
        [g.x + (x0 + x1) / 2.0, g.y + (y0 + y1) / 2.0]
    } else {
        [g.x + g.largura / 2.0, g.y + g.altura / 2.0]
    }
}

/// Um elemento a copiar: id, JSON e o texto com a marcação (se é um texto).
type Original = (String, Map<String, Value>, Option<String>);

/// Onde `bruto` aponta para `antigo`, passa a apontar para `novo`. `true` se mudou.
fn trocar_referencias(bruto: &mut Map<String, Value>, antigo: &str, novo: &str) -> bool {
    let mut mudou = false;
    let mut trocar = |valor: &mut Value| {
        if valor.as_str() == Some(antigo) {
            *valor = Value::String(novo.to_owned());
            mudou = true;
        }
    };
    for chave in ["containerId", "frameId"] {
        if let Some(valor) = bruto.get_mut(chave) {
            trocar(valor);
        }
    }
    for chave in ["startBinding", "endBinding"] {
        if let Some(valor) = bruto.get_mut(chave).and_then(|l| l.get_mut("elementId")) {
            trocar(valor);
        }
    }
    if let Some(Value::Array(lista)) = bruto.get_mut("boundElements") {
        for item in lista {
            if let Some(valor) = item.get_mut("id") {
                trocar(valor);
            }
        }
    }
    mudou
}

fn repor_entrada<V: Clone>(mapa: &mut HashMap<String, V>, chave: &str, valor: Option<&V>) {
    match valor {
        Some(valor) => {
            mapa.insert(chave.to_owned(), valor.clone());
        }
        None => {
            mapa.remove(chave);
        }
    }
}

/// Um número como o JavaScript o escreve: inteiro sem `.0`.
fn numero_json(valor: f64) -> Value {
    if valor.fract() == 0.0 && valor.abs() < 9_007_199_254_740_992.0 {
        Value::from(valor as i64)
    } else {
        Value::from(valor)
    }
}

/// Duas casas, como o Excalidraw grava as contas de geometria.
fn duas_casas(valor: f64) -> f64 {
    (valor * 100.0).round() / 100.0
}

fn somar(bruto: &mut Map<String, Value>, chave: &str, delta: f64) {
    if delta != 0.0 {
        let atual = bruto.get(chave).and_then(Value::as_f64).unwrap_or(0.0);
        bruto.insert(chave.to_owned(), numero_json(atual + delta));
    }
}

fn agora_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn sortear() -> u32 {
    fastrand::u32(1..i32::MAX as u32)
}

/// O elemento novo com todos os campos, na ordem em que o Excalidraw os grava; as chaves a mais
/// que vieram ficam no fim.
fn completar(
    mut dados: Map<String, Value>,
    tipo: &str,
    id: &str,
    indice: Value,
) -> Map<String, Value> {
    let largura = dados.get("width").cloned().unwrap_or_else(|| json!(0));
    let altura = dados.get("height").cloned().unwrap_or_else(|| json!(0));
    let mut padroes: Vec<(&str, Value)> = vec![
        ("id", json!(id)),
        ("type", json!(tipo)),
        ("x", json!(0)),
        ("y", json!(0)),
        ("width", json!(0)),
        ("height", json!(0)),
        ("angle", json!(0)),
        ("strokeColor", json!("#1e1e1e")),
        ("backgroundColor", json!("transparent")),
        ("fillStyle", json!("solid")),
        ("strokeWidth", json!(2)),
        ("strokeStyle", json!("solid")),
        ("roughness", json!(1)),
        ("opacity", json!(100)),
        ("groupIds", json!([])),
        ("frameId", Value::Null),
        ("index", indice),
        ("roundness", Value::Null),
        ("seed", json!(sortear())),
        ("version", json!(1)),
        ("versionNonce", json!(sortear())),
        ("isDeleted", json!(false)),
        ("boundElements", Value::Null),
        ("updated", json!(agora_ms())),
        ("link", Value::Null),
        ("locked", json!(false)),
    ];
    match tipo {
        "text" => padroes.extend([
            ("text", json!("")),
            ("fontSize", json!(20)),
            ("fontFamily", json!(5)),
            ("textAlign", json!("left")),
            ("verticalAlign", json!("top")),
            ("containerId", Value::Null),
            ("autoResize", json!(true)),
            ("lineHeight", json!(1.25)),
        ]),
        "line" | "arrow" => {
            padroes.extend([
                ("points", json!([[0, 0], [largura, altura]])),
                ("startBinding", Value::Null),
                ("endBinding", Value::Null),
                ("startArrowhead", Value::Null),
                (
                    "endArrowhead",
                    if tipo == "arrow" {
                        json!("arrow")
                    } else {
                        Value::Null
                    },
                ),
            ]);
            if tipo == "arrow" {
                padroes.push(("elbowed", json!(false)));
            }
        }
        "freedraw" => padroes.extend([
            ("points", json!([[0, 0]])),
            ("pressures", json!([])),
            ("simulatePressure", json!(true)),
        ]),
        "image" => padroes.extend([
            ("status", json!("saved")),
            ("scale", json!([1, 1])),
            ("crop", Value::Null),
        ]),
        _ => {}
    }
    let mut bruto = Map::new();
    for (chave, padrao) in padroes {
        let valor = dados.shift_remove(chave).unwrap_or(padrao);
        bruto.insert(chave.to_owned(), valor);
    }
    bruto.extend(dados);
    bruto.insert("id".to_owned(), json!(id));
    bruto.insert("isDeleted".to_owned(), json!(false));
    bruto
}

const BASE_62: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

fn algarismo(c: u8) -> Option<usize> {
    BASE_62.iter().position(|&a| a == c)
}

/// (parte inteira, fração) de um `index` fracionário.
fn partes_do_indice(indice: &str) -> Option<(&str, &str)> {
    let tamanho = match *indice.as_bytes().first()? {
        c @ b'a'..=b'z' => usize::from(c - b'a') + 2,
        c @ b'A'..=b'Z' => usize::from(b'Z' - c) + 2,
        _ => return None,
    };
    if indice.len() < tamanho || !indice.bytes().all(|b| algarismo(b).is_some()) {
        return None;
    }
    Some(indice.split_at(tamanho))
}

/// A parte inteira anterior.
fn inteiro_antes(inteiro: &str) -> Option<String> {
    let mut bytes = inteiro.bytes();
    let cabeca = bytes.next()?;
    let mut resto: Vec<u8> = bytes.collect();
    let mut empresta = true;
    for byte in resto.iter_mut().rev() {
        if !empresta {
            break;
        }
        match algarismo(*byte)? {
            0 => *byte = BASE_62[61],
            v => {
                *byte = BASE_62[v - 1];
                empresta = false;
            }
        }
    }
    let cabeca = match (empresta, cabeca) {
        (false, c) => c,
        (true, b'a') => return Some("Zz".to_owned()),
        (true, b'A') => return None,
        (true, c) => {
            let anterior = c - 1;
            if anterior < b'Z' {
                resto.push(BASE_62[61]);
            } else {
                resto.pop();
            }
            anterior
        }
    };
    Some(
        std::iter::once(char::from(cabeca))
            .chain(resto.into_iter().map(char::from))
            .collect(),
    )
}

/// Uma fração entre `a` e `b` (`None`: sem teto). Pede `a < b`.
fn fracao_entre(a: &[u8], b: Option<&[u8]>) -> Option<Vec<u8>> {
    if let Some(b) = b {
        let mut comum = 0;
        while comum < b.len() && a.get(comum).copied().unwrap_or(b'0') == b[comum] {
            comum += 1;
        }
        if comum > 0 {
            let mut saida = b[..comum].to_vec();
            saida.extend(fracao_entre(
                a.get(comum..).unwrap_or_default(),
                Some(&b[comum..]),
            )?);
            return Some(saida);
        }
    }
    let de = match a.first() {
        Some(&c) => algarismo(c)?,
        None => 0,
    };
    let ate = match b {
        Some(b) => algarismo(*b.first()?)?,
        None => BASE_62.len(),
    };
    if ate.checked_sub(de)? > 1 {
        return Some(vec![BASE_62[(de + ate).div_ceil(2)]]);
    }
    if let Some(b) = b
        && b.len() > 1
    {
        return Some(b[..1].to_vec());
    }
    let mut saida = vec![BASE_62[de]];
    saida.extend(fracao_entre(a.get(1..).unwrap_or_default(), None)?);
    Some(saida)
}

/// Um `index` fracionário entre dois (o `generateKeyBetween` do pacote `fractional-indexing`,
/// que é de domínio público). `None` quando os vizinhos não permitem.
fn indice_entre(a: Option<&str>, b: Option<&str>) -> Option<String> {
    let juntar = |inteiro: &str, fracao: Vec<u8>| {
        String::from_utf8(fracao)
            .ok()
            .map(|fracao| format!("{inteiro}{fracao}"))
    };
    match (a, b) {
        (None, None) => indice_depois(None),
        (Some(a), None) => indice_depois(Some(a)),
        (None, Some(b)) => {
            let (inteiro, fracao) = partes_do_indice(b)?;
            if fracao.is_empty() {
                inteiro_antes(inteiro)
            } else {
                Some(inteiro.to_owned())
            }
        }
        (Some(a), Some(b)) => {
            if a >= b {
                return None;
            }
            let (ia, fa) = partes_do_indice(a)?;
            let (ib, fb) = partes_do_indice(b)?;
            if ia == ib {
                return juntar(ia, fracao_entre(fa.as_bytes(), Some(fb.as_bytes()))?);
            }
            let proximo = indice_depois(Some(ia))?;
            if proximo.as_str() < b {
                Some(proximo)
            } else {
                juntar(ia, fracao_entre(fa.as_bytes(), None)?)
            }
        }
    }
}

/// O índice fracionário (o `index` do Excalidraw, base 62) logo depois do maior que existe.
/// `None` se o maior não está no formato: o Excalidraw conserta um índice nulo ao abrir.
fn indice_depois(ultimo: Option<&str>) -> Option<String> {
    const ALGARISMOS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let Some(ultimo) = ultimo else {
        return Some("a0".to_owned());
    };
    let bytes = ultimo.as_bytes();
    let mut cabeca = *bytes.first()?;
    // A primeira letra diz o tamanho da parte inteira; o que vem depois é a fração.
    let tamanho = match cabeca {
        b'a'..=b'z' => usize::from(cabeca - b'a') + 2,
        b'A'..=b'Z' => usize::from(b'Z' - cabeca) + 2,
        _ => return None,
    };
    let mut inteiro = bytes
        .get(1..tamanho)?
        .iter()
        .map(|&b| ALGARISMOS.iter().position(|&a| a == b))
        .collect::<Option<Vec<usize>>>()?;
    let mut vai_um = true;
    for algarismo in inteiro.iter_mut().rev() {
        if *algarismo < 61 {
            *algarismo += 1;
            vai_um = false;
            break;
        }
        *algarismo = 0;
    }
    if vai_um {
        cabeca = match cabeca {
            b'Z' => return Some("a0".to_owned()),
            b'z' => return None,
            outra => outra + 1,
        };
        if cabeca > b'a' {
            inteiro.push(0);
        } else {
            inteiro.pop();
        }
    }
    Some(
        std::iter::once(char::from(cabeca))
            .chain(inteiro.into_iter().map(|a| char::from(ALGARISMOS[a])))
            .collect(),
    )
}

/// O texto com a marcação, pelo JSON: `rawText`, senão `originalText`, senão `text`.
fn cru_do_json(bruto: &Map<String, Value>) -> String {
    ["rawText", "originalText", "text"]
        .iter()
        .find_map(|chave| bruto.get(*chave).and_then(Value::as_str))
        .unwrap_or_default()
        .replace("\r\n", "\n")
}

fn mostrar(cru: &str, modo: ModoTexto) -> String {
    match modo {
        ModoTexto::Interpretado => sem_marcacao_de_link(cru),
        ModoTexto::Cru => cru.to_owned(),
    }
}

/// Tamanho aproximado de um texto, para quem não tem a fonte à mão.
fn estimar(texto: &str, geo: &Geometria) -> (f64, f64) {
    let tamanho = if geo.tamanho_fonte > 0.0 {
        geo.tamanho_fonte
    } else {
        20.0
    };
    let altura_linha = if geo.altura_linha > 0.0 {
        geo.altura_linha
    } else {
        1.25
    };
    let linhas = texto.split('\n').count();
    let letras = texto
        .split('\n')
        .map(|linha| linha.chars().count())
        .max()
        .unwrap_or(0);
    (
        letras as f64 * tamanho * 0.55,
        linhas as f64 * tamanho * altura_linha,
    )
}

// ---------------------------------------------------------------------------------------------
// Desenho novo
// ---------------------------------------------------------------------------------------------

/// A linha de aviso que o plugin põe no começo do arquivo.
const AVISO_DO_PLUGIN: &str = "==⚠  Switch to EXCALIDRAW VIEW in the MORE OPTIONS menu of this document. ⚠== You can decompress Drawing data with the command palette: 'Decompress current Excalidraw file'. For more info check in plugin settings under 'Saving'";
const CENA_VAZIA: &str = "{\n\t\"type\": \"excalidraw\",\n\t\"version\": 2,\n\t\"source\": \"rustidian\",\n\t\"elements\": [],\n\t\"appState\": {\n\t\t\"theme\": \"light\",\n\t\t\"viewBackgroundColor\": \"#ffffff\",\n\t\t\"gridSize\": null\n\t},\n\t\"files\": {}\n}";

/// O texto de um `.excalidraw.md` vazio, no molde da nossa amostra (bloco `compressed-json`).
pub fn desenho_novo() -> String {
    let bloco = em_pedacos("", &lz::comprimir_base64(CENA_VAZIA), "\n");
    format!(
        "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n{AVISO_DO_PLUGIN}\n\n\n# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```compressed-json\n{bloco}\n```\n%%"
    )
}

// ---------------------------------------------------------------------------------------------
// Gravação
// ---------------------------------------------------------------------------------------------

/// O texto novo do arquivo, ou `None` se não há o que gravar. Ver o contrato no topo do módulo.
pub fn texto_novo(original: &str, cena: &CenaEditavel) -> Result<Option<String>, ErroEscrita> {
    texto_novo_com(original, cena, agora_ms(), &mut sortear)
}

/// `texto_novo` com o relógio e o sorteio de fora, para os testes.
pub(crate) fn texto_novo_com(
    original: &str,
    cena: &CenaEditavel,
    agora_ms: u64,
    sorteio: &mut dyn FnMut() -> u32,
) -> Result<Option<String>, ErroEscrita> {
    let envelope = ler_envelope(original)?;
    let disco = Cena::de(&envelope)?;
    let saida = planejar_elementos(&disco, cena, agora_ms, sorteio)?;
    let mudaram = saida.len() != disco.elementos.len()
        || saida
            .iter()
            .enumerate()
            .any(|(posicao, f)| f.mudou || f.origem != Some(posicao));
    let puro = e_json_puro(original);
    let secoes = planejar_secoes(&disco, &cena.cena, &saida);
    if puro && !secoes.arquivos.is_empty() {
        return Err(ErroEscrita::ValorInvalido(
            "um .excalidraw puro não tem a seção Embedded Files",
        ));
    }
    if !mudaram && (puro || secoes.vazias()) {
        return Ok(None);
    }

    let mut novo = original.to_owned();
    if mudaram {
        let miolo = novo_miolo(&envelope, &disco, &saida)?;
        novo.replace_range(envelope.bloco.clone(), &miolo);
    }
    if !puro {
        if !secoes.textos.is_empty() {
            novo = editar_secao(novo, Secao::Textos, |corpo| {
                editar_textos(corpo, &secoes.textos)
            })?;
        }
        if !secoes.links.is_empty() {
            let linhas: Trocas<String> = secoes
                .links
                .iter()
                .map(|(id, link)| (id.clone(), link.as_ref().map(|l| format!("{id}: {l}"))))
                .collect();
            novo = editar_secao(novo, Secao::Links, |corpo| {
                editar_linhas(corpo, &linhas, id_de_link)
            })?;
        }
        if !secoes.arquivos.is_empty() {
            let linhas: Trocas<String> = secoes
                .arquivos
                .iter()
                .map(|(id, a)| (id.clone(), a.as_ref().map(|a| linha_de_arquivo(id, a))))
                .collect();
            novo = editar_secao(novo, Secao::Arquivos, |corpo| {
                editar_linhas(corpo, &linhas, id_de_arquivo)
            })?;
        }
    }
    if novo == original {
        return Ok(None);
    }
    conferir(&envelope, puro, &disco, &novo, &saida, &secoes)?;
    Ok(Some(novo))
}

fn e_json_puro(texto: &str) -> bool {
    texto
        .strip_prefix('\u{feff}')
        .unwrap_or(texto)
        .trim_start()
        .starts_with('{')
}

fn ler_envelope(texto: &str) -> Result<Envelope, ErroDesenho> {
    if e_json_puro(texto) {
        Ok(Envelope::ler_json_puro(texto))
    } else {
        Envelope::ler(texto)
    }
}

/// Um elemento como vai para o arquivo.
struct Saida {
    bruto: Map<String, Value>,
    /// A posição no arquivo atual; `None` para um elemento novo.
    origem: Option<usize>,
    mudou: bool,
}

/// (id, quantas vezes o id já tinha aparecido): um id repetido não confunde os dois elementos.
fn chaves(elementos: &[Elemento]) -> Vec<(&str, usize)> {
    let mut vezes: HashMap<&str, usize> = HashMap::new();
    elementos
        .iter()
        .map(|e| {
            let n = vezes.entry(e.id.as_str()).or_insert(0);
            let chave = (e.id.as_str(), *n);
            *n += 1;
            chave
        })
        .collect()
}

fn versao(bruto: &Map<String, Value>) -> u64 {
    bruto
        .get("version")
        .and_then(Value::as_f64)
        .map_or(0, |v| v.max(0.0) as u64)
}

/// Marca o elemento como mudado, para o Excalidraw conciliar as versões.
fn carimbar(bruto: &mut Map<String, Value>, versao_anterior: u64, agora_ms: u64, nonce: u32) {
    bruto.insert("version".to_owned(), json!(versao_anterior + 1));
    bruto.insert("versionNonce".to_owned(), json!(nonce));
    bruto.insert("updated".to_owned(), json!(agora_ms));
}

fn planejar_elementos(
    disco: &Cena,
    cena: &CenaEditavel,
    agora_ms: u64,
    sorteio: &mut dyn FnMut() -> u32,
) -> Result<Vec<Saida>, ErroEscrita> {
    let no_disco: HashMap<(&str, usize), usize> = chaves(&disco.elementos)
        .into_iter()
        .enumerate()
        .map(|(posicao, chave)| (chave, posicao))
        .collect();
    let mut usados = vec![false; disco.elementos.len()];
    let mut saida = Vec::with_capacity(cena.cena.elementos.len());
    let editados = &cena.cena.elementos;
    for (elemento, chave) in editados.iter().zip(chaves(editados)) {
        let origem = no_disco.get(&chave).copied();
        if let Some(posicao) = origem {
            usados[posicao] = true;
        } else if elemento.geo.apagado {
            // Criado e apagado antes de gravar não chega ao arquivo.
            continue;
        }
        saida.push(Saida {
            bruto: elemento.bruto.clone(),
            origem,
            mudou: false,
        });
    }
    // O que está no arquivo e saiu da cena pelo desfazer fica, como apagado.
    for (posicao, elemento) in disco.elementos.iter().enumerate() {
        if usados[posicao] {
            continue;
        }
        if !cena.removidos.contains(&elemento.id) {
            return Err(ErroEscrita::ArquivoMudou);
        }
        let mut bruto = elemento.bruto.clone();
        if !elemento.geo.apagado {
            bruto.insert("isDeleted".to_owned(), Value::Bool(true));
        }
        let lugar = if posicao == 0 {
            0
        } else {
            saida
                .iter()
                .position(|f| f.origem == Some(posicao - 1))
                .map_or(saida.len(), |p| p + 1)
        };
        saida.insert(
            lugar,
            Saida {
                bruto,
                origem: Some(posicao),
                mudou: false,
            },
        );
    }
    let igual_ao_disco =
        |f: &Saida, posicao: usize| igual_sem_carimbo(&disco.elementos[posicao].bruto, &f.bruto);
    let editou = saida.len() != disco.elementos.len()
        || saida
            .iter()
            .enumerate()
            .any(|(p, f)| f.origem != Some(p) || !igual_ao_disco(f, p));
    // Sem edição, nada se conserta: abrir e fechar não grava um byte. E um arquivo que já veio
    // fora de ordem fica como está: o conserto é do que a edição desarrumou.
    if editou && em_ordem(&disco.elementos) {
        arrumar_indices(&mut saida);
    }
    for elemento in &mut saida {
        let Some(posicao) = elemento.origem else {
            let anterior = versao(&elemento.bruto).saturating_sub(1);
            carimbar(&mut elemento.bruto, anterior, agora_ms, sorteio());
            elemento.mudou = true;
            continue;
        };
        let antigo = &disco.elementos[posicao].bruto;
        elemento.mudou = !igual_ao_disco(elemento, posicao);
        if elemento.mudou {
            carimbar(&mut elemento.bruto, versao(antigo), agora_ms, sorteio());
        } else {
            elemento.bruto.clone_from(antigo);
        }
    }
    Ok(saida)
}

/// Os `index` que existem são únicos e crescentes na ordem da lista.
fn em_ordem(elementos: &[Elemento]) -> bool {
    elementos
        .iter()
        .filter_map(|e| e.bruto.get("index").and_then(Value::as_str))
        .is_sorted_by(|a, b| a < b)
}

/// O `index` (a ordem fracionária do Excalidraw) sai único e crescente na ordem da lista, venha a
/// cena do desfazer, das camadas, de uma cópia ou de um link. Muda o mínimo: fica a maior
/// sequência crescente dos elementos vivos (o apagado é o que cede lugar), e o mesmo conteúdo dá
/// sempre o mesmo resultado. Um `index` nulo fica: o Excalidraw o conserta ao abrir.
fn arrumar_indices(saida: &mut [Saida]) {
    fn indice(elemento: &Saida) -> Option<&str> {
        elemento.bruto.get("index").and_then(Value::as_str)
    }
    let vivos: Vec<(usize, &str)> = saida
        .iter()
        .enumerate()
        .filter(|(_, e)| e.bruto.get("isDeleted").and_then(Value::as_bool) != Some(true))
        .filter_map(|(posicao, e)| indice(e).map(|i| (posicao, i)))
        .collect();
    // `pontas[n]`: o fim da sequência de tamanho `n + 1` que acaba no menor `index`.
    let mut pontas: Vec<usize> = Vec::new();
    let mut atras: Vec<Option<usize>> = Vec::with_capacity(vivos.len());
    for (k, (_, valor)) in vivos.iter().enumerate() {
        let lugar = pontas.partition_point(|&p| vivos[p].1 < *valor);
        atras.push(lugar.checked_sub(1).map(|l| pontas[l]));
        match pontas.get_mut(lugar) {
            Some(ponta) => *ponta = k,
            None => pontas.push(k),
        }
    }
    let mut fica = vec![false; saida.len()];
    let mut elo = pontas.last().copied();
    while let Some(k) = elo {
        fica[vivos[k].0] = true;
        elo = atras[k];
    }
    // O `index` do próximo que fica, depois de cada lugar.
    let mut tetos: Vec<Option<String>> = vec![None; saida.len()];
    let mut teto: Option<String> = None;
    for posicao in (0..saida.len()).rev() {
        tetos[posicao].clone_from(&teto);
        if fica[posicao] {
            teto = indice(&saida[posicao]).map(str::to_owned);
        }
    }
    let mut anterior: Option<String> = None;
    for posicao in 0..saida.len() {
        let Some(atual) = indice(&saida[posicao]) else {
            continue;
        };
        let teto = tetos[posicao].as_deref();
        let cabe = anterior.as_deref().is_none_or(|a| atual > a) && teto.is_none_or(|t| atual < t);
        if fica[posicao] || cabe {
            anterior = Some(atual.to_owned());
            continue;
        }
        let novo = teto
            .and_then(|teto| indice_entre(anterior.as_deref(), Some(teto)))
            .or_else(|| indice_depois(anterior.as_deref()));
        if let Some(novo) = novo {
            saida[posicao]
                .bruto
                .insert("index".to_owned(), Value::String(novo.clone()));
            anterior = Some(novo);
        }
    }
}

/// Escolher o que já vale não é editar, mesmo que o arquivo não o diga por extenso (o padrão de
/// uma chave ausente) ou o escreva de outro jeito (`2.0`, cor em maiúsculas).
fn ja_vale(elemento: &Elemento, chave: &str, valor: &Value) -> bool {
    if chave.ends_with("Color")
        && let Some(cor) = valor.as_str()
    {
        let atual = match chave {
            "strokeColor" => Some(elemento.geo.traco.as_str()),
            _ => elemento.geo.fundo.as_deref(),
        };
        return atual.unwrap_or("transparent").eq_ignore_ascii_case(cor);
    }
    let mut com = elemento.bruto.clone();
    com.insert(chave.to_owned(), valor.clone());
    Geometria::de_bruto(&com) == Geometria::de_bruto(&elemento.bruto)
}

/// Trocas numa seção: (id, valor novo), e `None` tira a entrada.
type Trocas<V> = Vec<(String, Option<V>)>;

#[derive(Default)]
struct Secoes {
    textos: Trocas<String>,
    links: Trocas<String>,
    arquivos: Trocas<ArquivoEmbutido>,
}

impl Secoes {
    fn vazias(&self) -> bool {
        self.textos.is_empty() && self.links.is_empty() && self.arquivos.is_empty()
    }
}

/// O que muda nas três seções. Só entra o que **a edição** mudou: um texto que o dono escreveu
/// na seção e o JSON ainda não tem continua como está.
fn planejar_secoes(disco: &Cena, editada: &Cena, saida: &[Saida]) -> Secoes {
    let mut secoes = Secoes::default();
    let mut vistos = HashSet::new();
    for elemento in saida {
        let bruto = &elemento.bruto;
        let Some(id) = bruto.get("id").and_then(Value::as_str) else {
            continue;
        };
        // As seções só entendem ids de 8 caracteres; o plugin lê os outros do JSON.
        if id.chars().count() != 8 || !vistos.insert(id) {
            continue;
        }
        let antigo = disco.elemento(id);
        let era_vivo = antigo.is_some_and(|e| !e.geo.apagado);
        let vivo = !bruto
            .get("isDeleted")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !vivo && !era_vivo {
            continue;
        }

        let link_antigo = disco.links_md.get(id);
        let link_novo = editada.links_md.get(id).filter(|_| vivo);
        if link_novo != link_antigo {
            let valor = link_novo.map(|l| l.trim().to_owned());
            secoes.links.push((id.to_owned(), valor));
        }

        if bruto.get("type").and_then(Value::as_str) != Some("text") {
            continue;
        }
        let md_antigo = disco.textos_md.get(id);
        let md_novo = editada.textos_md.get(id);
        let cru = cru_do_json(bruto);
        let mudou_o_json = antigo.is_some_and(|e| cru_do_json(&e.bruto) != cru);
        let desejado = if !vivo {
            None
        } else if !era_vivo {
            Some(md_novo.cloned().unwrap_or(cru))
        } else if md_novo != md_antigo && md_novo.is_some() {
            md_novo.cloned()
        } else if mudou_o_json {
            Some(cru)
        } else {
            continue;
        };
        // Texto vazio não é listado.
        let desejado = desejado.filter(|t| !t.trim().is_empty());
        if desejado.as_ref() != md_antigo {
            secoes.textos.push((id.to_owned(), desejado));
        }
    }
    // Uma linha de imagem nunca é tirada: sobrar não faz mal, faltar perde a imagem.
    let mut arquivos: Vec<(&String, &ArquivoEmbutido)> = editada.arquivos_md.iter().collect();
    arquivos.sort_by_key(|&(file_id, _)| file_id);
    for (file_id, arquivo) in arquivos {
        if disco.arquivos_md.get(file_id) != Some(arquivo) {
            secoes
                .arquivos
                .push((file_id.clone(), Some(arquivo.clone())));
        }
    }
    secoes
}

fn igual(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => match (a.as_i64(), b.as_i64()) {
            (Some(a), Some(b)) => a == b,
            // Folga de arredondamento: ir e voltar, ou reler um número, não é mudança.
            _ => matches!(
                (a.as_f64(), b.as_f64()),
                (Some(a), Some(b)) if (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.0)
            ),
        },
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| igual(a, b))
        }
        (Value::Object(a), Value::Object(b)) => igual_mapas(a, b),
        _ => a == b,
    }
}

fn igual_mapas(a: &Map<String, Value>, b: &Map<String, Value>) -> bool {
    a.len() == b.len()
        && a.iter()
            .all(|(chave, valor)| b.get(chave).is_some_and(|outro| igual(valor, outro)))
}

fn igual_sem_carimbo(a: &Map<String, Value>, b: &Map<String, Value>) -> bool {
    let conta = |mapa: &Map<String, Value>| {
        mapa.keys()
            .filter(|k| !CARIMBOS.contains(&k.as_str()))
            .count()
    };
    conta(a) == conta(b)
        && a.iter()
            .filter(|(k, _)| !CARIMBOS.contains(&k.as_str()))
            .all(|(k, valor)| b.get(k).is_some_and(|outro| igual(valor, outro)))
}

fn nl_de(envelope: &Envelope) -> &'static str {
    match envelope.fim_de_linha {
        FimDeLinha::Lf => "\n",
        FimDeLinha::Crlf => "\r\n",
    }
}

/// O miolo novo do bloco, no formato em que o antigo veio.
fn novo_miolo(envelope: &Envelope, disco: &Cena, saida: &[Saida]) -> Result<String, ErroEscrita> {
    let inteiro = match envelope.tipo {
        TipoBloco::Json => envelope.miolo().to_owned(),
        TipoBloco::Comprimido => lz::descomprimir_base64(envelope.miolo())?,
    };
    // O que sobra depois do último `}` (restos de sincronização) continua onde está.
    let corte = envelope.json()?.len();
    let (json, resto) = inteiro.split_at(corte);
    let mut novo = trocar_elementos(json, &disco.elementos, saida).ok_or(
        ErroEscrita::Conferencia("não achei a lista de elementos no JSON"),
    )?;
    novo.push_str(resto);
    Ok(match envelope.tipo {
        TipoBloco::Json => novo,
        TipoBloco::Comprimido => em_pedacos(
            envelope.miolo(),
            &lz::comprimir_base64(&novo),
            nl_de(envelope),
        ),
    })
}

/// O comprimido como o plugin grava, mantendo o espaço em branco em volta do miolo antigo.
fn em_pedacos(miolo_antigo: &str, base64: &str, nl: &str) -> String {
    let antes = &miolo_antigo[..miolo_antigo.len() - miolo_antigo.trim_start().len()];
    let depois = &miolo_antigo[miolo_antigo.trim_end().len()..];
    let pedacos: Vec<&str> = base64
        .as_bytes()
        .chunks(TAMANHO_DO_PEDACO)
        .filter_map(|p| std::str::from_utf8(p).ok())
        .collect();
    format!("{antes}{}{depois}", pedacos.join(&format!("{nl}{nl}")))
}

// Os três ajudantes abaixo andam por um JSON que o `serde_json` já aceitou, só para saber onde
// cada valor começa e acaba no texto.

fn pular_espaco(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r') {
        i += 1;
    }
    i
}

/// `i` na aspa de abertura; devolve o byte depois da de fechamento.
fn fim_da_string(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i) != Some(&b'"') {
        return None;
    }
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => return Some(j + 1),
            _ => j += 1,
        }
    }
    None
}

fn fim_do_valor(b: &[u8], i: usize) -> Option<usize> {
    match *b.get(i)? {
        b'"' => fim_da_string(b, i),
        b'{' | b'[' => {
            let mut fundo = 0usize;
            let mut j = i;
            while j < b.len() {
                match b[j] {
                    b'"' => {
                        j = fim_da_string(b, j)?;
                        continue;
                    }
                    b'{' | b'[' => fundo += 1,
                    b'}' | b']' => {
                        fundo = fundo.checked_sub(1)?;
                        if fundo == 0 {
                            return Some(j + 1);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            None
        }
        _ => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r')
            {
                j += 1;
            }
            (j > i).then_some(j)
        }
    }
}

struct Membro {
    chave: String,
    chave_ini: usize,
    chave_fim: usize,
    valor: Range<usize>,
}

/// Os membros do objeto que começa em `abre`.
fn membros(json: &str, abre: usize) -> Option<Vec<Membro>> {
    let b = json.as_bytes();
    if b.get(abre) != Some(&b'{') {
        return None;
    }
    let mut i = pular_espaco(b, abre + 1);
    let mut lista = Vec::new();
    while b.get(i) != Some(&b'}') {
        let chave_fim = fim_da_string(b, i)?;
        let chave: String = serde_json::from_str(&json[i..chave_fim]).ok()?;
        let dois_pontos = pular_espaco(b, chave_fim);
        if b.get(dois_pontos) != Some(&b':') {
            return None;
        }
        let inicio = pular_espaco(b, dois_pontos + 1);
        let fim = fim_do_valor(b, inicio)?;
        lista.push(Membro {
            chave,
            chave_ini: i,
            chave_fim,
            valor: inicio..fim,
        });
        i = pular_espaco(b, fim);
        if b.get(i) == Some(&b',') {
            i = pular_espaco(b, i + 1);
        }
    }
    Some(lista)
}

/// Os itens da lista que começa em `abre`.
fn itens(json: &str, abre: usize) -> Option<Vec<Range<usize>>> {
    let b = json.as_bytes();
    if b.get(abre) != Some(&b'[') {
        return None;
    }
    let mut i = pular_espaco(b, abre + 1);
    let mut lista = Vec::new();
    while b.get(i) != Some(&b']') {
        let fim = fim_do_valor(b, i)?;
        lista.push(i..fim);
        i = pular_espaco(b, fim);
        if b.get(i) == Some(&b',') {
            i = pular_espaco(b, i + 1);
        }
    }
    Some(lista)
}

/// O espaço no começo da linha onde está `posicao`.
fn recuo_da_linha(texto: &str, posicao: usize) -> &str {
    let inicio = texto[..posicao].rfind('\n').map_or(0, |p| p + 1);
    let linha = &texto[inicio..posicao];
    &linha[..linha.len() - linha.trim_start_matches([' ', '\t']).len()]
}

/// Um nível de recuo do JSON, pela primeira linha recuada.
fn unidade_de_recuo(json: &str) -> &str {
    json.lines()
        .skip(1)
        .filter(|linha| !linha.trim().is_empty())
        .map(|linha| &linha[..linha.len() - linha.trim_start_matches([' ', '\t']).len()])
        .find(|recuo| !recuo.is_empty())
        .unwrap_or("  ")
}

/// Serializa um valor no jeito do trecho que ele substitui: em várias linhas só se o trecho
/// tinha várias (o mesmo formato do `JSON.stringify` com recuo).
fn serializar(valor: &Value, modelo: &str, prefixo: &str, unidade: &str, nl: &str) -> String {
    if !modelo.contains('\n') {
        return valor.to_string();
    }
    let mut saida = Vec::new();
    let formato = serde_json::ser::PrettyFormatter::with_indent(unidade.as_bytes());
    let mut serializador = serde_json::Serializer::with_formatter(&mut saida, formato);
    if valor.serialize(&mut serializador).is_err() {
        return valor.to_string();
    }
    // Quebra de linha dentro de texto sai escapada: as do resultado são só as do recuo.
    String::from_utf8(saida).map_or_else(
        |_| valor.to_string(),
        |texto| texto.replace('\n', &format!("{nl}{prefixo}")),
    )
}

/// O elemento mudado: o texto antigo com só os valores que mudaram trocados.
fn recompor(
    json: &str,
    faixa: Range<usize>,
    antigo: &Map<String, Value>,
    novo: &Map<String, Value>,
    unidade: &str,
    nl: &str,
) -> String {
    let texto = &json[faixa.clone()];
    let inteiro = || {
        let prefixo = recuo_da_linha(json, faixa.start);
        serializar(&Value::Object(novo.clone()), texto, prefixo, unidade, nl)
    };
    let Some(membros) = membros(texto, 0) else {
        return inteiro();
    };
    let (Some(primeiro), Some(ultimo)) = (membros.first(), membros.last()) else {
        return inteiro();
    };
    if antigo.keys().any(|chave| !novo.contains_key(chave)) {
        return inteiro();
    }
    let mut saida = String::with_capacity(texto.len());
    let mut copiado = 0;
    for membro in &membros {
        let (Some(velho), Some(valor)) = (antigo.get(&membro.chave), novo.get(&membro.chave))
        else {
            return inteiro();
        };
        if igual(velho, valor) {
            continue;
        }
        saida.push_str(&texto[copiado..membro.valor.start]);
        saida.push_str(&serializar(
            valor,
            &texto[membro.valor.clone()],
            recuo_da_linha(texto, membro.valor.start),
            unidade,
            nl,
        ));
        copiado = membro.valor.end;
    }
    saida.push_str(&texto[copiado..ultimo.valor.end]);
    // Chaves que o elemento não tinha entram no fim, com os mesmos separadores.
    let separador = format!(",{}", &texto[1..primeiro.chave_ini]);
    let dois_pontos = &texto[primeiro.chave_fim..primeiro.valor.start];
    for (chave, valor) in novo.iter().filter(|(k, _)| !antigo.contains_key(*k)) {
        saida.push_str(&separador);
        saida.push_str(&Value::String(chave.clone()).to_string());
        saida.push_str(dois_pontos);
        saida.push_str(&serializar(
            valor,
            texto,
            recuo_da_linha(texto, ultimo.chave_ini),
            unidade,
            nl,
        ));
    }
    saida.push_str(&texto[ultimo.valor.end..]);
    saida
}

/// O JSON com a lista `elements` atualizada; todo o resto do texto fica como está.
fn trocar_elementos(json: &str, disco: &[Elemento], saida: &[Saida]) -> Option<String> {
    let topo = membros(json, pular_espaco(json.as_bytes(), 0))?;
    let lista = topo
        .iter()
        .rev()
        .find(|m| m.chave == "elements")?
        .valor
        .clone();
    let antigos = itens(json, lista.start)?;
    if antigos.len() != disco.len() {
        return None;
    }
    let unidade = unidade_de_recuo(json);
    let nl = if json.contains("\r\n") { "\r\n" } else { "\n" };
    let textos: Vec<String> = saida
        .iter()
        .map(|elemento| match elemento.origem {
            Some(i) if !elemento.mudou => json[antigos[i].clone()].to_owned(),
            Some(i) => recompor(
                json,
                antigos[i].clone(),
                &disco[i].bruto,
                &elemento.bruto,
                unidade,
                nl,
            ),
            None => {
                let valor = Value::Object(elemento.bruto.clone());
                match antigos.last() {
                    Some(modelo) => serializar(
                        &valor,
                        &json[modelo.clone()],
                        recuo_da_linha(json, modelo.start),
                        unidade,
                        nl,
                    ),
                    None => {
                        let prefixo = format!("{}{unidade}", recuo_da_linha(json, lista.start));
                        serializar(&valor, json, &prefixo, unidade, nl)
                    }
                }
            }
        })
        .collect();

    let (antes, depois) = match (antigos.first(), antigos.last()) {
        (Some(primeiro), Some(ultimo)) => (
            json[lista.start + 1..primeiro.start].to_owned(),
            json[ultimo.end..lista.end - 1].to_owned(),
        ),
        _ if json.contains('\n') => {
            let base = recuo_da_linha(json, lista.start);
            (format!("{nl}{base}{unidade}"), format!("{nl}{base}"))
        }
        _ => (String::new(), String::new()),
    };
    // Entre dois itens, o separador que já havia naquele lugar.
    let separador = |k: usize| -> String {
        let k = k.min(antigos.len().saturating_sub(2));
        match (antigos.get(k), antigos.get(k + 1)) {
            (Some(a), Some(b)) => json[a.end..b.start].to_owned(),
            _ => format!(",{antes}"),
        }
    };
    let mut novo = String::with_capacity(json.len());
    novo.push_str(&json[..=lista.start]);
    if !textos.is_empty() {
        novo.push_str(&antes);
        for (k, texto) in textos.iter().enumerate() {
            if k > 0 {
                novo.push_str(&separador(k - 1));
            }
            novo.push_str(texto);
        }
        novo.push_str(&depois);
    }
    novo.push_str(&json[lista.end - 1..]);
    Some(novo)
}

// ---------------------------------------------------------------------------------------------
// Seções
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
enum Secao {
    Textos,
    Links,
    Arquivos,
}

/// Põe `linha` no fim do corpo, depois de uma linha em branco, seguida de outra.
fn anexar(corpo: &mut String, linha: &str) {
    if corpo.trim().is_empty() {
        corpo.clear();
    } else {
        while !corpo.ends_with("\n\n") {
            corpo.push('\n');
        }
    }
    corpo.push_str(linha);
    corpo.push_str("\n\n");
}

/// Acrescenta uma entrada de texto. Com linhas soltas (sem `^id`) no fim da seção, a entrada
/// entra antes delas: depois, seria lida junto com elas. O plugin as tolera e elas ficam.
fn anexar_texto(corpo: &mut String, linha: &str) {
    let fim = secoes::entradas_de_texto(corpo).last().map_or(0, |e| e.fim);
    if corpo[fim..].trim().is_empty() {
        return anexar(corpo, linha);
    }
    let mut nova = String::new();
    if fim > 0 && !corpo[..fim].ends_with("\n\n") {
        nova.push('\n');
    }
    nova.push_str(linha);
    nova.push_str("\n\n");
    corpo.insert_str(fim, &nova);
}

/// Troca, tira ou acrescenta só as entradas de `## Text Elements` pedidas.
fn editar_textos(corpo: &str, trocas: &[(String, Option<String>)]) -> String {
    let mut saida = corpo.to_owned();
    for (id, cru) in trocas {
        let mut entradas = secoes::entradas_de_texto(&saida);
        entradas.retain(|e| &e.id == id);
        if entradas.is_empty() {
            if let Some(cru) = cru {
                anexar_texto(&mut saida, &format!("{} ^{id}", secoes::escapar(cru)));
            }
            continue;
        }
        for entrada in entradas.into_iter().rev() {
            let antigo = &saida[entrada.cru.clone()];
            let inicio = entrada.cru.start + antigo.len() - antigo.trim_start_matches('\n').len();
            match cru {
                Some(cru) => {
                    saida.replace_range(inicio..entrada.cru.end, &secoes::escapar(cru));
                }
                None => saida.replace_range(inicio..entrada.fim, ""),
            }
        }
    }
    saida
}

fn id_de_link(linha: &str) -> Option<String> {
    secoes::ler_links(linha)
        .into_iter()
        .next()
        .map(|(id, _)| id)
}

fn id_de_arquivo(linha: &str) -> Option<String> {
    secoes::ler_arquivos(linha)
        .into_iter()
        .next()
        .map(|(id, _)| id)
}

fn linha_de_arquivo(file_id: &str, arquivo: &ArquivoEmbutido) -> String {
    match arquivo {
        ArquivoEmbutido::Cofre {
            caminho,
            mapa_cores: Some(mapa),
        } => format!("{file_id}: [[{caminho}]] {mapa}"),
        ArquivoEmbutido::Cofre {
            caminho,
            mapa_cores: None,
        } => format!("{file_id}: [[{caminho}]]"),
        ArquivoEmbutido::Web(url) => format!("{file_id}: {url}"),
        ArquivoEmbutido::Equacao(latex) => format!("{file_id}: $${latex}$$"),
    }
}

/// O mesmo para as seções de uma linha por entrada (`Element Links` e `Embedded Files`).
fn editar_linhas(
    corpo: &str,
    trocas: &[(String, Option<String>)],
    id_da_linha: fn(&str) -> Option<String>,
) -> String {
    let mut saida = corpo.to_owned();
    for (id, nova) in trocas {
        let mut resultado = String::with_capacity(saida.len());
        let mut achou = false;
        let mut pular_branco = false;
        for linha in saida.split_inclusive('\n') {
            if std::mem::take(&mut pular_branco) && linha.trim().is_empty() {
                continue;
            }
            if id_da_linha(linha.trim_end_matches('\n')).as_ref() != Some(id) {
                resultado.push_str(linha);
                continue;
            }
            achou = true;
            match nova {
                Some(nova) => {
                    resultado.push_str(nova);
                    if linha.ends_with('\n') {
                        resultado.push('\n');
                    }
                }
                None => pular_branco = true,
            }
        }
        if !achou && let Some(nova) = nova {
            anexar(&mut resultado, nova);
        }
        saida = resultado;
    }
    saida
}

/// Passa o corpo de uma seção (com fim de linha `\n`) por `editar`; cria a seção se não existe.
fn editar_secao(
    mut texto: String,
    qual: Secao,
    editar: impl FnOnce(&str) -> String,
) -> Result<String, ErroEscrita> {
    let envelope = Envelope::ler(&texto)?;
    let nl = nl_de(&envelope);
    let faixa = match qual {
        Secao::Textos => envelope.secao_textos.clone(),
        Secao::Links => envelope.secao_links.clone(),
        Secao::Arquivos => envelope.secao_arquivos.clone(),
    };
    if let Some(faixa) = faixa {
        let corpo = texto[faixa.clone()].replace("\r\n", "\n");
        let novo = editar(&corpo);
        if novo != corpo {
            texto.replace_range(faixa, &novo.replace('\n', nl));
        }
        return Ok(texto);
    }
    let corpo = editar("");
    if !corpo.is_empty() {
        criar_secao(&mut texto, &envelope, qual, &corpo);
    }
    Ok(texto)
}

/// Cria a seção no molde do plugin: antes das seções que vêm depois dela, senão antes do `%%` que
/// esconde o desenho, senão antes do `## Drawing`.
fn criar_secao(texto: &mut String, envelope: &Envelope, qual: Secao, corpo: &str) {
    let mut posicao = 0;
    let mut titulo_drawing = 0;
    let mut comentario = None;
    let mut ultima: Option<(usize, bool)> = None;
    let mut tem_dados = false;
    for linha in texto[..envelope.bloco.start].split_inclusive('\n') {
        let conteudo = linha.trim_start_matches('\u{feff}').trim_end();
        if conteudo == "## Drawing" || conteudo == "# Drawing" {
            titulo_drawing = posicao;
            comentario = ultima.filter(|u| u.1).map(|u| u.0);
        }
        tem_dados |= conteudo.eq_ignore_ascii_case("# Excalidraw Data");
        if !conteudo.is_empty() {
            ultima = Some((posicao, conteudo == "%%"));
        }
        posicao += linha.len();
    }
    let (nome, seguinte) = match qual {
        Secao::Textos => (
            "## Text Elements",
            envelope
                .secao_links
                .clone()
                .or_else(|| envelope.secao_arquivos.clone()),
        ),
        Secao::Links => ("## Element Links", envelope.secao_arquivos.clone()),
        Secao::Arquivos => ("## Embedded Files", None),
    };
    // A faixa começa depois do título: o byte anterior é o fim da linha do título.
    let mut lugar = seguinte
        .map(|f| {
            texto[..f.start.saturating_sub(1)]
                .rfind('\n')
                .map_or(0, |p| p + 1)
        })
        .or(comentario)
        .unwrap_or(titulo_drawing);
    if lugar == 0 && texto.starts_with('\u{feff}') {
        lugar = '\u{feff}'.len_utf8();
    }
    let sem_secoes = envelope.secao_textos.is_none()
        && envelope.secao_links.is_none()
        && envelope.secao_arquivos.is_none();
    let mut bloco = String::new();
    if !tem_dados && sem_secoes {
        bloco.push_str("# Excalidraw Data\n\n");
    }
    bloco.push_str(nome);
    bloco.push('\n');
    bloco.push_str(corpo);
    texto.insert_str(lugar, &bloco.replace('\n', nl_de(envelope)));
}

// ---------------------------------------------------------------------------------------------
// Conferência
// ---------------------------------------------------------------------------------------------

fn aplicadas<V: Clone>(
    mapa: &HashMap<String, V>,
    trocas: &[(String, Option<V>)],
) -> HashMap<String, V> {
    let mut esperado = mapa.clone();
    for (chave, valor) in trocas {
        repor_entrada(&mut esperado, chave, valor.as_ref());
    }
    esperado
}

/// Relê o texto novo como o app e o plugin vão ler e compara com o que se queria gravar.
fn conferir(
    envelope: &Envelope,
    puro: bool,
    disco: &Cena,
    novo: &str,
    saida: &[Saida],
    secoes: &Secoes,
) -> Result<(), ErroEscrita> {
    let ilegivel = |_: ErroDesenho| ErroEscrita::Conferencia("o texto novo não abre");
    let relido = ler_envelope(novo).map_err(ilegivel)?;
    let cena = Cena::de(&relido).map_err(ilegivel)?;
    if relido.tipo != envelope.tipo {
        return Err(ErroEscrita::Conferencia("o formato do bloco mudou"));
    }
    if cena.elementos.len() != saida.len()
        || cena
            .elementos
            .iter()
            .zip(saida)
            .any(|(a, b)| !igual_mapas(&a.bruto, &b.bruto))
    {
        return Err(ErroEscrita::Conferencia("os elementos não conferem"));
    }
    if !igual_mapas(&cena.topo, &disco.topo) {
        return Err(ErroEscrita::Conferencia("o resto do desenho mudou"));
    }
    if puro {
        return Ok(());
    }
    let aparar = |mapa: HashMap<String, String>| -> HashMap<String, String> {
        mapa.into_iter()
            .map(|(k, v)| (k, v.trim_start_matches('\n').to_owned()))
            .collect()
    };
    if aparar(cena.textos_md) != aparar(aplicadas(&disco.textos_md, &secoes.textos)) {
        return Err(ErroEscrita::Conferencia("os textos não conferem"));
    }
    if cena.links_md != aplicadas(&disco.links_md, &secoes.links) {
        return Err(ErroEscrita::Conferencia("os links não conferem"));
    }
    if cena.arquivos_md != aplicadas(&disco.arquivos_md, &secoes.arquivos) {
        return Err(ErroEscrita::Conferencia("os arquivos não conferem"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const AGORA: u64 = 1_800_000_000_000;
    const NONCE: u32 = 777;

    // A amostra completa (`AMOSTRA.md`).
    const CAIXA: &str = "cxEntradaAbc123_-XyZ9";
    const TEXTO_NA_CAIXA: &str = "Tx1caixa";
    const DESTINO: &str = "Bx2destn";
    const SETA: &str = "setaLigaCaixas_0001ab";
    const TEXTO_SOLTO: &str = "Tx2solto";
    const LAPIS: &str = "lapisTracoLivre_00001";
    const IMAGEM: &str = "imagemColada_Foto_001";
    const APAGADO: &str = "Tx3apagd";

    fn abrir(texto: &str) -> CenaEditavel {
        CenaEditavel::ler(texto).unwrap()
    }

    fn tentar(original: &str, cena: &CenaEditavel) -> Result<Option<String>, ErroEscrita> {
        texto_novo_com(original, cena, AGORA, &mut || NONCE)
    }

    fn gravar(original: &str, cena: &CenaEditavel) -> String {
        tentar(original, cena).unwrap().expect("havia o que gravar")
    }

    fn reler(texto: &str) -> Cena {
        Cena::de(&ler_envelope(texto).unwrap()).unwrap()
    }

    fn bruto<'a>(cena: &'a Cena, id: &str) -> &'a Map<String, Value> {
        &cena.elemento(id).unwrap().bruto
    }

    fn numero(cena: &Cena, id: &str, chave: &str) -> f64 {
        bruto(cena, id)[chave].as_f64().unwrap()
    }

    /// Os ids dos elementos que ficaram diferentes.
    fn diferentes(antes: &Cena, depois: &Cena) -> Vec<String> {
        assert_eq!(antes.elementos.len(), depois.elementos.len());
        antes
            .elementos
            .iter()
            .zip(&depois.elementos)
            .filter(|(a, b)| a.bruto != b.bruto)
            .map(|(a, b)| {
                assert_eq!(a.id, b.id);
                a.id.clone()
            })
            .collect()
    }

    /// Tudo o que está fora do bloco é o mesmo, byte a byte.
    fn fora_do_bloco_igual(antes: &str, depois: &str) {
        let a = ler_envelope(antes).unwrap();
        let d = ler_envelope(depois).unwrap();
        assert_eq!(&antes[..a.bloco.start], &depois[..d.bloco.start]);
        assert_eq!(&antes[a.bloco.end..], &depois[d.bloco.end..]);
    }

    fn mapa(valor: Value) -> Map<String, Value> {
        valor.as_object().unwrap().clone()
    }

    fn amostras_boas() -> Vec<(&'static str, &'static str)> {
        vec![
            ("minimo-json", amostra!("minimo-json.excalidraw.md")),
            (
                "minimo-comprimido",
                amostra!("minimo-comprimido.excalidraw.md"),
            ),
            ("crlf", amostra!("crlf.excalidraw.md")),
            ("todos-os-tipos", amostra!("todos-os-tipos.excalidraw.md")),
            ("raw", amostra!("raw.excalidraw.md")),
            ("abrir-md", amostra!("abrir-md.excalidraw.md")),
            ("tres-crases", amostra!("tres-crases.excalidraw.md")),
            (
                "texto-divergente",
                amostra!("texto-divergente.excalidraw.md"),
            ),
            ("com-imagem", amostra!("com-imagem.excalidraw.md")),
            ("completa", amostra!("amostra-completa.excalidraw.md")),
            (
                "completa-comprimida",
                amostra!("amostra-completa-comprimida.excalidraw.md"),
            ),
        ]
    }

    fn completas() -> [&'static str; 2] {
        [
            amostra!("amostra-completa.excalidraw.md"),
            amostra!("amostra-completa-comprimida.excalidraw.md"),
        ]
    }

    #[test]
    fn comprimido_continua_comprimido() {
        let original = amostra!("minimo-comprimido.excalidraw.md");
        let mut cena = abrir(original);
        cena.mover(&["Bx81kLmZ"], 10.0, 0.0).unwrap();
        let novo = gravar(original, &cena);
        assert!(novo.contains("```compressed-json\n") && !novo.contains("```json"));
        let envelope = Envelope::ler(&novo).unwrap();
        assert_eq!(envelope.tipo, TipoBloco::Comprimido);
        let pedacos: Vec<&str> = envelope.miolo().split("\n\n").collect();
        assert!(pedacos.len() > 1);
        for (posicao, pedaco) in pedacos.iter().enumerate() {
            assert!(!pedaco.contains('\n'));
            if posicao + 1 < pedacos.len() {
                assert_eq!(pedaco.len(), 256);
            } else {
                assert!((1..=256).contains(&pedaco.len()));
            }
        }
        assert_eq!(numero(&reler(&novo), "Bx81kLmZ", "x"), 10.0);
    }

    #[test]
    fn mudanca_troca_so_o_bloco_byte_a_byte() {
        for original in [
            amostra!("minimo-json.excalidraw.md"),
            amostra!("minimo-comprimido.excalidraw.md"),
            amostra!("crlf.excalidraw.md"),
        ] {
            let mut cena = abrir(original);
            cena.mover(&["Ar9pQ0zN"], 0.0, 7.5).unwrap();
            let novo = gravar(original, &cena);
            fora_do_bloco_igual(original, &novo);
            assert_eq!(numero(&reler(&novo), "Ar9pQ0zN", "y"), 52.5);
        }
        // No bloco `json`, a linha de cada elemento que não mudou é a mesma.
        let original = amostra!("minimo-json.excalidraw.md");
        let mut cena = abrir(original);
        cena.mover(&["Ar9pQ0zN"], 0.0, 7.5).unwrap();
        let novo = gravar(original, &cena);
        let mudadas: Vec<&str> = original
            .lines()
            .zip(novo.lines())
            .filter(|(a, b)| a != b)
            .map(|(a, _)| a)
            .collect();
        assert_eq!(mudadas.len(), 1);
        assert!(mudadas[0].contains("\"id\":\"Ar9pQ0zN\""));
    }

    #[test]
    fn json_continua_json_com_mesmo_recuo() {
        let original = amostra!("amostra-completa.excalidraw.md");
        let mut cena = abrir(original);
        cena.mover(&[DESTINO], 3.0, 4.0).unwrap();
        let novo = gravar(original, &cena);
        fora_do_bloco_igual(original, &novo);
        assert_eq!(original.lines().count(), novo.lines().count());
        let mudadas: Vec<&str> = original
            .lines()
            .zip(novo.lines())
            .filter(|(a, b)| a != b)
            .map(|(_, b)| b.trim_start_matches('\t'))
            .collect();
        assert_eq!(mudadas.len(), 5, "{mudadas:?}");
        for (linha, chave) in mudadas
            .iter()
            .zip(["x", "y", "version", "versionNonce", "updated"])
        {
            assert!(linha.starts_with(&format!("\"{chave}\": ")), "{linha}");
        }
    }

    #[test]
    fn sem_mudanca_nao_grava() {
        for (nome, original) in amostras_boas() {
            assert_eq!(tentar(original, &abrir(original)).unwrap(), None, "{nome}");
        }
        // Ir e voltar, mover zero e desfazer também não gravam.
        let original = amostra!("minimo-json.excalidraw.md");
        let mut cena = abrir(original);
        cena.mover(&["Bx81kLmZ"], 0.0, 0.0).unwrap();
        assert!(!cena.concluir_passo());
        cena.mover(&["Bx81kLmZ"], 0.1, 0.2).unwrap();
        cena.mover(&["Bx81kLmZ"], -0.1, -0.2).unwrap();
        assert_eq!(tentar(original, &cena).unwrap(), None);
        cena.cancelar_passo();
        cena.apagar(&["Bx81kLmZ"]).unwrap();
        assert!(cena.desfazer());
        assert_eq!(tentar(original, &cena).unwrap(), None);
        cena.alterar_texto("Tq7mW2xa", "Compras da semana", None)
            .unwrap();
        assert_eq!(tentar(original, &cena).unwrap(), None);
    }

    #[test]
    fn texto_editado_atualiza_text_elements() {
        let original = amostra!("minimo-json.excalidraw.md");
        let mut cena = abrir(original);
        cena.alterar_texto("Tq7mW2xa", "Compras do mês [[Lista|lista]]", None)
            .unwrap();
        let novo = gravar(original, &cena);
        assert!(novo.contains("## Text Elements\nCompras do mês [[Lista|lista]] ^Tq7mW2xa\n\n"));
        let envelope = Envelope::ler(&novo).unwrap();
        let antigo = Envelope::ler(original).unwrap();
        assert_eq!(envelope.corpo_links(), antigo.corpo_links());
        assert_eq!(envelope.corpo_arquivos(), antigo.corpo_arquivos());
        let relida = reler(&novo);
        let texto = bruto(&relida, "Tq7mW2xa");
        assert_eq!(texto["rawText"], json!("Compras do mês [[Lista|lista]]"));
        assert_eq!(texto["text"], json!("Compras do mês lista"));
        assert_eq!(texto["originalText"], json!("Compras do mês lista"));
        // Mudar só a posição não mexe na seção, nem quando ela diverge do JSON.
        let divergente = amostra!("texto-divergente.excalidraw.md");
        let mut cena = abrir(divergente);
        cena.mover(&["Bx81kLmZ"], 5.0, 5.0).unwrap();
        fora_do_bloco_igual(divergente, &gravar(divergente, &cena));
        // No modo `raw`, o texto mostrado é o cru, e a chave do frontmatter fica.
        let raw = amostra!("raw.excalidraw.md");
        let mut cena = abrir(raw);
        cena.alterar_texto("Tq7mW2xa", "ver [[Nota]]", None)
            .unwrap();
        let novo = gravar(raw, &cena);
        assert!(novo.contains("excalidraw-plugin: raw\n"));
        assert_eq!(
            bruto(&reler(&novo), "Tq7mW2xa")["text"],
            json!("ver [[Nota]]")
        );
    }

    #[test]
    fn versao_sobe_so_no_alterado() {
        let original = amostra!("minimo-json.excalidraw.md");
        let antes = reler(original);
        let mut cena = abrir(original);
        cena.mover(&["Ar9pQ0zN"], 1.0, 0.0).unwrap();
        cena.mover(&["Ar9pQ0zN"], 1.0, 0.0).unwrap();
        assert!(cena.concluir_passo());
        let primeiro = gravar(original, &cena);
        let depois = reler(&primeiro);
        assert_eq!(diferentes(&antes, &depois), ["Ar9pQ0zN"]);
        assert_eq!(numero(&depois, "Ar9pQ0zN", "version"), 6.0);
        assert_eq!(
            numero(&depois, "Ar9pQ0zN", "versionNonce"),
            f64::from(NONCE)
        );
        assert_eq!(numero(&depois, "Ar9pQ0zN", "updated"), AGORA as f64);
        // Gravado, sem mais mudança: nada.
        assert_eq!(tentar(&primeiro, &cena).unwrap(), None);
        // Desfazer depois de gravar volta o conteúdo e a versão continua subindo.
        assert!(cena.desfazer());
        let segundo = gravar(&primeiro, &cena);
        let desfeito = reler(&segundo);
        assert_eq!(numero(&desfeito, "Ar9pQ0zN", "x"), 220.0);
        assert_eq!(numero(&desfeito, "Ar9pQ0zN", "version"), 7.0);
        assert!(cena.refazer());
        let refeito = reler(&gravar(&segundo, &cena));
        assert_eq!(numero(&refeito, "Ar9pQ0zN", "x"), 222.0);
        assert_eq!(numero(&refeito, "Ar9pQ0zN", "version"), 8.0);
    }

    #[test]
    fn chaves_desconhecidas_sobrevivem() {
        let original = amostra!("todos-os-tipos.excalidraw.md");
        let mut cena = abrir(original);
        cena.mover(&["Z1"], 2.0, 0.0).unwrap();
        let novo = gravar(original, &cena);
        assert!(novo.contains("\"campoNovo\":{\"a\":[1,2,{\"b\":null}]}"));
        assert!(novo.contains("\"futuro\":{\"x\":[1,2,3]}"));
        assert!(novo.contains("\"chaveFutura\":true"));
        let (antes, depois) = (reler(original), reler(&novo));
        assert_eq!(antes.topo, depois.topo);
        assert_eq!(diferentes(&antes, &depois), ["Z1"]);
        let chaves = |c: &Cena| -> Vec<String> { bruto(c, "Z1").keys().cloned().collect() };
        assert_eq!(chaves(&antes), chaves(&depois));
    }

    #[test]
    fn crlf_e_bom_preservados() {
        let original = format!("\u{feff}{}", amostra!("crlf.excalidraw.md"));
        let mut cena = abrir(&original);
        cena.alterar_texto("Tq7mW2xa", "duas\nlinhas", None)
            .unwrap();
        cena.definir_link("Ar9pQ0zN", Some("[[Outra nota]]"))
            .unwrap();
        let novo = gravar(&original, &cena);
        assert!(novo.starts_with('\u{feff}'));
        assert_eq!(
            novo.matches('\n').count(),
            novo.matches("\r\n").count(),
            "sobrou um LF sozinho"
        );
        assert!(novo.contains("duas\r\nlinhas ^Tq7mW2xa\r\n"));
        assert!(novo.contains("Ar9pQ0zN: [[Outra nota]]\r\n"));
        let secao = Envelope::ler(&original)
            .unwrap()
            .secao_textos
            .unwrap()
            .start;
        assert_eq!(original[..secao], novo[..secao]);
    }

    #[test]
    #[allow(non_snake_case)]
    fn apagado_fica_com_isDeleted() {
        let original = amostra!("minimo-json.excalidraw.md");
        let mut cena = abrir(original);
        cena.apagar(&["Bx81kLmZ"]).unwrap();
        let novo = gravar(original, &cena);
        let relida = reler(&novo);
        assert_eq!(relida.elementos.len(), 4);
        // A caixa e o texto preso nela.
        for id in ["Bx81kLmZ", "Tq7mW2xa"] {
            assert_eq!(bruto(&relida, id)["isDeleted"], json!(true), "{id}");
        }
        assert_eq!(bruto(&relida, "Ar9pQ0zN")["startBinding"], Value::Null);
        assert!(!relida.textos_md.contains_key("Tq7mW2xa"));
        assert!(!relida.links_md.contains_key("Bx81kLmZ"));
        assert_eq!(relida.arquivos_md, reler(original).arquivos_md);
    }

    #[test]
    fn ida_e_volta_com_todos_os_fixtures() {
        for (nome, original) in amostras_boas() {
            let antes = reler(original);
            let alvo = antes.vivos().find(|e| !e.id_temporario).unwrap().id.clone();
            let mut cena = abrir(original);
            cena.mover(&[alvo.as_str()], 11.0, 13.0).unwrap();
            let novo = gravar(original, &cena);
            fora_do_bloco_igual(original, &novo);
            let depois = reler(&novo);
            assert_eq!(antes.topo, depois.topo, "{nome}");
            assert_eq!(antes.textos_md, depois.textos_md, "{nome}");
            assert_eq!(antes.links_md, depois.links_md, "{nome}");
            assert_eq!(antes.arquivos_md, depois.arquivos_md, "{nome}");
            let mudados = diferentes(&antes, &depois);
            assert!(mudados.contains(&alvo), "{nome}");
            for id in mudados {
                let (a, d) = (bruto(&antes, &id), bruto(&depois, &id));
                // O texto preso na forma e o que está na moldura andam junto.
                let preso = ["containerId", "frameId"]
                    .iter()
                    .any(|chave| d.get(*chave).and_then(Value::as_str) == Some(alvo.as_str()));
                assert!(id == alvo || preso, "{nome}: {id}");
                assert_eq!(a.len(), d.len(), "{nome}: {id}");
                for (chave, valor) in a {
                    let esperado =
                        ["x", "y", "version", "versionNonce", "updated"].contains(&chave.as_str());
                    assert_eq!(&d[chave] != valor, esperado, "{nome}: {id}.{chave}");
                }
            }
        }
    }

    #[test]
    fn redimensionar_escala_os_pontos() {
        let original = amostra!("todos-os-tipos.excalidraw.md");
        let mut cena = abrir(original);
        let caixa = CaixaNova {
            x: 0.0,
            y: 400.0,
            largura: 200.0,
            altura: 80.0,
        };
        cena.redimensionar("L1", caixa).unwrap();
        let relida = reler(&gravar(original, &cena));
        assert_eq!(
            bruto(&relida, "L1")["points"],
            json!([[0, 0], [100, 80], [200, 20]])
        );
        assert_eq!(numero(&relida, "L1", "width"), 200.0);
        assert_eq!(
            cena.redimensionar(
                "L1",
                CaixaNova {
                    largura: f64::NAN,
                    ..caixa
                }
            ),
            Err(ErroEscrita::ValorInvalido("caixa"))
        );
    }

    #[test]
    fn inserir_desfazer_e_apagado_no_arquivo() {
        let original = amostra!("amostra-completa.excalidraw.md");
        let mut cena = abrir(original);
        let id = cena
            .inserir(mapa(json!({"type": "ellipse", "x": 5, "width": 40})))
            .unwrap();
        assert_eq!(id.len(), 21);
        assert!(cena.concluir_passo());
        let novo = gravar(original, &cena);
        fora_do_bloco_igual(original, &novo);
        assert!(novo.contains("\n\t\t{\n\t\t\t\"id\": "));
        let relida = reler(&novo);
        assert_eq!(relida.elementos.len(), reler(original).elementos.len() + 1);
        assert_eq!(numero(&relida, &id, "version"), 1.0);
        assert_eq!(bruto(&relida, &id)["index"], json!("a8"));
        // Desfeito antes de gravar, o arquivo nem sabe; depois de gravado, fica como apagado.
        assert!(cena.desfazer());
        assert_eq!(tentar(original, &cena).unwrap(), None);
        let depois = reler(&gravar(&novo, &cena));
        assert_eq!(bruto(&depois, &id)["isDeleted"], json!(true));
        assert_eq!(numero(&depois, &id, "version"), 2.0);
    }

    #[test]
    fn cria_secao_de_textos_quando_falta() {
        let original = "## Drawing\n```json\n{\"type\":\"excalidraw\",\"elements\":[]}\n```\n%%\n";
        let mut cena = abrir(original);
        let id = cena
            .inserir(mapa(json!({"type": "text", "text": "Olá"})))
            .unwrap();
        assert_eq!(id.len(), 8);
        cena.embutir_arquivo(
            "abc123",
            ArquivoEmbutido::Cofre {
                caminho: "Anexos/foto.png".to_owned(),
                mapa_cores: None,
            },
        )
        .unwrap();
        let novo = gravar(original, &cena);
        assert!(novo.starts_with(&format!(
            "# Excalidraw Data\n\n## Text Elements\nOlá ^{id}\n\n## Embedded Files\nabc123: [[Anexos/foto.png]]\n\n## Drawing\n"
        )));
        assert_eq!(reler(&novo).textos_md[&id], "Olá");
    }

    #[test]
    fn excalidraw_puro_mantem_bom_e_recuo() {
        let original = "\u{feff}{\n  \"type\": \"excalidraw\",\n  \"elements\": [\n    {\n      \"id\": \"a\",\n      \"type\": \"rectangle\",\n      \"x\": 1,\n      \"version\": 2\n    }\n  ]\n}\n";
        let mut cena = abrir(original);
        cena.mover(&["a"], 1.0, 0.0).unwrap();
        let novo = gravar(original, &cena);
        assert!(novo.starts_with("\u{feff}{\n  \"type\""));
        assert!(novo.contains("\n      \"x\": 2,\n      \"version\": 3,\n"));
        assert!(novo.contains("\"versionNonce\": 777"));
        assert!(novo.ends_with("\n    }\n  ]\n}\n"));
    }

    #[test]
    fn arquivo_mudado_por_fora_e_recusado() {
        let original = amostra!("minimo-json.excalidraw.md");
        let mut cena = abrir(original);
        cena.mover(&["Bx81kLmZ"], 1.0, 0.0).unwrap();
        let outro = original.replace("\"id\":\"Im5cV3bn\"", "\"id\":\"Novo0001\"");
        assert_eq!(tentar(&outro, &cena), Err(ErroEscrita::ArquivoMudou));
    }

    #[test]
    fn texto_que_parece_marca_grava_e_rele_igual() {
        // Uma linha `%%` dentro do texto cortaria a seção: ela entra escapada.
        let original = amostra!("minimo-json.excalidraw.md");
        let mut cena = abrir(original);
        cena.alterar_texto("Tq7mW2xa", "antes\n%%\ndepois", None)
            .unwrap();
        let relida = reler(&gravar(original, &cena));
        assert_eq!(relida.textos_md["Tq7mW2xa"], "antes\n%%\ndepois");
        assert_eq!(bruto(&relida, "Tq7mW2xa")["rawText"], "antes\n%%\ndepois");
    }

    #[test]
    fn indice_fracionario_depois_do_ultimo() {
        for (ultimo, esperado) in [
            (None, Some("a0")),
            (Some("a0"), Some("a1")),
            (Some("a9"), Some("aA")),
            (Some("az"), Some("b00")),
            (Some("a1V"), Some("a2")),
            (Some("Zz"), Some("a0")),
            (Some("?"), None),
        ] {
            assert_eq!(indice_depois(ultimo).as_deref(), esperado, "{ultimo:?}");
        }
    }

    #[test]
    fn amostra_comprimida_bate_com_a_referencia() {
        let [legivel, comprimida] = completas();
        let a = Envelope::ler(legivel).unwrap();
        let b = Envelope::ler(comprimida).unwrap();
        assert_eq!(b.tipo, TipoBloco::Comprimido);
        assert_eq!(a.json().unwrap(), b.json().unwrap());
        // O miolo do arquivo veio da `lz-string` do Node; o nosso compressor tem de dar o mesmo.
        assert_eq!(
            em_pedacos("", &lz::comprimir_base64(&a.json().unwrap()), "\n"),
            b.miolo()
        );
    }

    /// Imagem, link, traço de lápis e o apagado continuam lá.
    fn amostra_intacta(novo: &str) {
        let antes = reler(completas()[0]);
        let depois = reler(novo);
        assert_eq!(bruto(&depois, IMAGEM), bruto(&antes, IMAGEM));
        assert_eq!(depois.arquivos_md, antes.arquivos_md);
        assert_eq!(depois.arquivos_md.len(), 1);
        assert_eq!(
            bruto(&depois, DESTINO)["link"],
            json!("[[Lista de compras]]")
        );
        assert_eq!(depois.links_md[DESTINO], "[[Lista de compras]]");
        assert_eq!(bruto(&depois, LAPIS), bruto(&antes, LAPIS));
        assert_eq!(bruto(&depois, APAGADO), bruto(&antes, APAGADO));
        assert!(!depois.textos_md.contains_key(APAGADO));
    }

    #[test]
    fn indice_fracionario_entre_dois() {
        for (a, b) in [
            (None, None),
            (None, Some("a0")),
            (None, Some("a0V")),
            (Some("a0"), Some("a1")),
            (Some("a0"), Some("a0V")),
            (Some("a0V"), Some("a1")),
            (Some("a1"), Some("a3")),
            (Some("Zz"), Some("a0")),
            (Some("az"), None),
        ] {
            let meio = indice_entre(a, b).unwrap_or_else(|| panic!("{a:?} {b:?}"));
            assert!(a.is_none_or(|a| a < meio.as_str()), "{a:?} < {meio}");
            assert!(b.is_none_or(|b| meio.as_str() < b), "{meio} < {b:?}");
        }
        assert_eq!(indice_entre(Some("a1"), Some("a1")), None);
    }

    #[test]
    fn camadas_vao_e_voltam_com_o_desfazer() {
        let original = amostra!("amostra-completa.excalidraw.md");
        let mut cena = abrir(original);
        cena.reordenar(&[CAIXA], true).unwrap();
        assert!(cena.concluir_passo());
        let novo = gravar(original, &cena);
        let depois = reler(&novo);
        let ids: Vec<&str> = depois.elementos.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(&ids[ids.len() - 2..], [CAIXA, TEXTO_NA_CAIXA]);
        let indices: Vec<&str> = depois
            .elementos
            .iter()
            .map(|e| e.bruto["index"].as_str().unwrap())
            .collect();
        assert!(indices.windows(2).all(|p| p[0] < p[1]), "{indices:?}");
        assert!(cena.desfazer());
        let volta = reler(&gravar(&novo, &cena));
        assert_eq!(volta.elementos[0].id, CAIXA);
        assert_eq!(volta.elementos[0].bruto["index"], json!("a0"));
    }

    #[test]
    fn espelhar_vira_o_fixed_point_da_ligacao() {
        let desenho = amostra!("minimo-json.excalidraw.md")
            .replace(r#""focus":0,"gap":1"#, r#""fixedPoint":[1,0.25],"gap":1"#);
        let mut cena = CenaEditavel::ler(&desenho).expect("cena");
        cena.espelhar(&["Ar9pQ0zN", "Bx81kLmZ"], true, 100.0)
            .expect("espelhar");
        let seta = cena.elemento("Ar9pQ0zN").expect("seta");
        let inicio = seta.geo.ligacao_inicio.as_ref().expect("ligação");
        assert_eq!(inicio.ponto_fixo, Some((0.0, 0.25)));
    }

    #[test]
    fn duplicar_refaz_o_texto_preso_e_espelhar_vira_os_pontos() {
        let original = amostra!("amostra-completa.excalidraw.md");
        let mut cena = abrir(original);
        let novos = cena.duplicar(&[CAIXA], 10.0, 20.0).unwrap();
        cena.espelhar(&[LAPIS], true, 0.0).unwrap();
        let depois = reler(&gravar(original, &cena));
        let copia = bruto(&depois, &novos[0]);
        assert_eq!(copia["x"], json!(50));
        let preso = copia["boundElements"][0]["id"].as_str().unwrap();
        assert_ne!(preso, TEXTO_NA_CAIXA);
        assert_eq!(bruto(&depois, preso)["containerId"], json!(novos[0]));
        assert_eq!(bruto(&depois, LAPIS)["points"][4], json!([-30.5, 18]));
    }

    #[test]
    fn desenho_novo_abre_e_aceita_o_primeiro_elemento() {
        let original = desenho_novo();
        let caminho = std::path::Path::new("Desenho 2026-12-27 10h00.excalidraw.md");
        assert!(super::super::e_desenho(caminho, &original));
        let envelope = Envelope::ler(&original).unwrap();
        assert_eq!(envelope.tipo, TipoBloco::Comprimido);
        assert!(reler(&original).elementos.is_empty());
        let mut cena = abrir(&original);
        assert_eq!(tentar(&original, &cena).unwrap(), None);
        cena.inserir(mapa(json!({"type": "text", "text": "Oi"})))
            .unwrap();
        let depois = reler(&gravar(&original, &cena));
        assert_eq!(depois.elementos.len(), 1);
        assert_eq!(depois.textos_md.len(), 1);
    }

    #[test]
    fn a_seta_presa_segue_a_forma_e_solta_quando_anda_sozinha() {
        let original = amostra!("amostra-completa.excalidraw.md");
        let mut cena = abrir(original);
        cena.mover(&[CAIXA], 0.0, 60.0).unwrap();
        cena.acompanhar(&[CAIXA]).unwrap();
        let depois = reler(&gravar(original, &cena));
        let seta = &depois.elemento(SETA).unwrap().geo;
        assert!((seta.x - 264.0).abs() < 0.05, "{}", seta.x);
        assert!((seta.y - 146.49).abs() < 0.05, "{}", seta.y);
        let fim = seta.pontos[1];
        assert!((seta.x + fim.0 - 416.0).abs() < 0.05);
        assert!((seta.y + fim.1 - 121.86).abs() < 0.05);
        assert!(cena.desfazer());

        cena.mover(&[SETA], 0.0, 30.0).unwrap();
        cena.soltar_pontas(&[SETA]).unwrap();
        let depois = reler(&gravar(original, &cena));
        assert_eq!(bruto(&depois, SETA)["startBinding"], Value::Null);
        assert_eq!(bruto(&depois, SETA)["endBinding"], Value::Null);
        assert_eq!(
            bruto(&depois, CAIXA)["boundElements"],
            json!([{"id": TEXTO_NA_CAIXA, "type": "text"}])
        );
    }

    #[test]
    fn amostra_sem_mudanca_nao_grava() {
        for original in completas() {
            assert_eq!(tentar(original, &abrir(original)).unwrap(), None);
            amostra_intacta(original);
        }
    }

    #[test]
    fn amostra_mover_a_caixa() {
        for original in completas() {
            let mut cena = abrir(original);
            cena.mover(&[CAIXA], 40.0, 25.0).unwrap();
            let novo = gravar(original, &cena);
            fora_do_bloco_igual(original, &novo);
            let (antes, depois) = (reler(original), reler(&novo));
            assert_eq!(diferentes(&antes, &depois), [CAIXA, TEXTO_NA_CAIXA]);
            assert_eq!(
                numero(&depois, CAIXA, "x"),
                numero(&antes, CAIXA, "x") + 40.0
            );
            assert_eq!(depois.textos_md, antes.textos_md);
            amostra_intacta(&novo);
        }
    }

    #[test]
    fn amostra_trocar_o_texto() {
        for original in completas() {
            let mut cena = abrir(original);
            cena.alterar_texto(TEXTO_SOLTO, "Primeira\nSegunda 😀\nTerceira", None)
                .unwrap();
            let novo = gravar(original, &cena);
            assert!(novo.contains("Caixa de entrada ^Tx1caixa\n\nPrimeira\nSegunda 😀\nTerceira ^Tx2solto\n\n## Element Links\n"));
            let (antes, depois) = (reler(original), reler(&novo));
            assert_eq!(diferentes(&antes, &depois), [TEXTO_SOLTO]);
            assert_eq!(
                depois.textos_md[TEXTO_SOLTO],
                "Primeira\nSegunda 😀\nTerceira"
            );
            assert_eq!(depois.textos_md.len(), 2);
            amostra_intacta(&novo);
        }
    }

    #[test]
    fn amostra_apagar_a_seta() {
        for original in completas() {
            let mut cena = abrir(original);
            cena.apagar(&[SETA]).unwrap();
            let novo = gravar(original, &cena);
            fora_do_bloco_igual(original, &novo);
            let (antes, depois) = (reler(original), reler(&novo));
            assert_eq!(diferentes(&antes, &depois), [CAIXA, DESTINO, SETA]);
            assert_eq!(bruto(&depois, SETA)["isDeleted"], json!(true));
            assert_eq!(
                bruto(&depois, CAIXA)["boundElements"],
                json!([{"id": TEXTO_NA_CAIXA, "type": "text"}])
            );
            assert_eq!(bruto(&depois, DESTINO)["boundElements"], json!([]));
            amostra_intacta(&novo);
        }
    }

    #[test]
    fn o_link_de_wiki_da_um_id_curto_e_o_desfazer_devolve_o_antigo() {
        let original = amostra!("amostra-completa.excalidraw.md");
        let mut cena = abrir(original);
        let novo = cena.dar_link(CAIXA, "[[Destino]]").unwrap();
        assert_eq!(novo.chars().count(), 8);
        assert!(cena.concluir_passo());
        let gravado = gravar(original, &cena);
        assert!(
            gravado.contains(&format!("{novo}: [[Destino]]")),
            "{gravado}"
        );
        let depois = reler(&gravado);
        assert_eq!(bruto(&depois, TEXTO_NA_CAIXA)["containerId"], novo.as_str());
        assert_eq!(
            bruto(&depois, SETA)["startBinding"]["elementId"],
            novo.as_str()
        );
        assert!(depois.elemento(CAIXA).unwrap().geo.apagado);

        assert!(cena.desfazer());
        assert!(cena.elemento(CAIXA).is_some());
        assert!(cena.elemento(&novo).is_none());
    }

    #[test]
    fn um_ponto_a_mais_na_seta_e_uma_copia_de_fora() {
        let original = amostra!("amostra-completa.excalidraw.md");
        let mut cena = abrir(original);
        let pontos = [[264.0, 105.0], [340.0, 160.0], [416.0, 105.0]];
        cena.definir_pontos(SETA, &pontos).unwrap();
        cena.ligar_ponta(SETA, false, None).unwrap();
        let depois = reler(&gravar(original, &cena));
        let seta = &depois.elemento(SETA).unwrap().geo;
        assert_eq!(seta.pontos, [(0.0, 0.0), (76.0, 55.0), (152.0, 0.0)]);
        assert_eq!(seta.altura, 55.0);
        assert_eq!(bruto(&depois, SETA)["endBinding"], Value::Null);
        assert_eq!(bruto(&depois, DESTINO)["boundElements"], json!([]));

        let fora = [bruto(&depois, CAIXA).clone()];
        let novos = cena.inserir_copias(&fora, 10.0, 0.0).unwrap();
        assert_eq!(novos.len(), 1);
        assert_ne!(novos[0], CAIXA);
        assert_eq!(cena.elemento(&novos[0]).unwrap().geo.x, 50.0);
    }
}
