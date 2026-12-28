//! A cena em memória: o JSON do desenho depois de lido. O `bruto` de cada elemento (o objeto JSON
//! inteiro, com as chaves na ordem do arquivo) é a **fonte da verdade**; a `Geometria` é só uma
//! leitura tipada dele, para a pintura e o acerto usarem. Campo ausente ou do tipo errado vira o
//! padrão do Excalidraw na `Geometria`, e o `bruto` continua como veio.

use super::ErroDesenho;
use super::envelope::Envelope;
use super::secoes::{ArquivoEmbutido, ler_arquivos, ler_links, ler_textos};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// O `id` do JSON do elemento, se for um texto não vazio.
fn id_do(bruto: &Map<String, Value>) -> Option<&str> {
    bruto
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

/// Um id para o elemento que veio sem (só existe na memória; nunca vai para o arquivo). Não
/// colide com nenhum id de verdade.
fn id_temporario(posicao: usize, reais: &HashSet<String>) -> String {
    let mut id = format!("~sem-id-{posicao}");
    while reais.contains(&id) {
        id.push('_');
    }
    id
}

/// O tipo do elemento. Um tipo que não conhecemos (de uma versão nova do Excalidraw) vira
/// `Desconhecido` e fica na cena sem ser pintado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tipo {
    Retangulo,
    Losango,
    Elipse,
    Texto,
    Linha,
    Seta,
    TracoLivre,
    Imagem,
    Moldura,
    MolduraMagica,
    Embutivel,
    Iframe,
    Desconhecido(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preenchimento {
    Hachura,
    Cruzado,
    Solido,
    ZigueZague,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstiloTraco {
    Solido,
    Tracejado,
    Pontilhado,
}

/// `roundness`: 1 legado, 2 proporcional, 3 adaptativo; `valor` é o raio fixo, se houver.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arredondamento {
    pub tipo: i64,
    pub valor: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alinhamento {
    Esquerda,
    Centro,
    Direita,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlinhamentoVertical {
    Topo,
    Meio,
    Base,
}

/// A ligação de uma ponta de seta a um elemento. Há duas formas no mundo, e as duas são lidas:
/// a antiga (`focus` e `gap`) e a nova (`fixedPoint` e `mode`). O `bruto` guarda a que veio.
#[derive(Debug, Clone, PartialEq)]
pub struct Ligacao {
    pub elemento_id: String,
    pub focus: Option<f64>,
    pub gap: Option<f64>,
    pub ponto_fixo: Option<(f64, f64)>,
    pub modo: Option<String>,
    pub bruto: Map<String, Value>,
}

/// O recorte de uma imagem, em pixels da imagem natural.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Recorte {
    pub x: f64,
    pub y: f64,
    pub largura: f64,
    pub altura: f64,
    pub largura_natural: f64,
    pub altura_natural: f64,
}

/// A leitura tipada de um elemento. Largura e altura saem sempre positivas; para os tipos que não
/// são linha nem traço livre, `x` e `y` são o canto de cima à esquerda da caixa.
#[derive(Debug, Clone, PartialEq)]
pub struct Geometria {
    pub tipo: Tipo,
    pub x: f64,
    pub y: f64,
    pub largura: f64,
    pub altura: f64,
    /// Em radianos, em torno do centro da caixa.
    pub angulo: f64,
    pub traco: String,
    /// `None` quando o fundo é `transparent` (ou falta).
    pub fundo: Option<String>,
    pub preenchimento: Preenchimento,
    pub espessura: f64,
    pub estilo_traco: EstiloTraco,
    pub aspereza: f64,
    pub arredondamento: Option<Arredondamento>,
    /// De 0 a 100.
    pub opacidade: f64,
    pub semente: i64,
    pub apagado: bool,
    pub travado: bool,
    pub grupos: Vec<String>,
    pub moldura: Option<String>,
    pub link: Option<String>,
    /// Linha, seta e traço livre: pontos relativos a `x` e `y`.
    pub pontos: Vec<(f64, f64)>,
    pub pressoes: Vec<f64>,
    pub simular_pressao: bool,
    /// O nome da ponta (`arrow`, `triangle`...), como veio; quem pinta decide o que fazer com as
    /// que não conhece.
    pub ponta_inicio: Option<String>,
    pub ponta_fim: Option<String>,
    pub ligacao_inicio: Option<Ligacao>,
    pub ligacao_fim: Option<Ligacao>,
    /// Seta de cotovelo (`elbowed`).
    pub cotovelo: bool,
    /// O texto que o Excalidraw mostra (já quebrado em linhas).
    pub texto: String,
    pub texto_original: Option<String>,
    /// O `rawText` do plugin: o texto com a marcação.
    pub texto_cru: Option<String>,
    pub tamanho_fonte: f64,
    pub familia: i64,
    pub alinhamento: Alinhamento,
    pub alinhamento_vertical: AlinhamentoVertical,
    pub altura_linha: f64,
    /// A forma que contém o texto.
    pub container: Option<String>,
    pub file_id: Option<String>,
    pub escala: (f64, f64),
    pub recorte: Option<Recorte>,
    pub status: Option<String>,
    /// O `name` de uma moldura.
    pub nome: Option<String>,
}

fn numero(objeto: &Map<String, Value>, chave: &str) -> Option<f64> {
    objeto.get(chave)?.as_f64()
}

fn texto_de(objeto: &Map<String, Value>, chave: &str) -> Option<String> {
    objeto.get(chave)?.as_str().map(str::to_owned)
}

fn verdadeiro(objeto: &Map<String, Value>, chave: &str) -> bool {
    objeto.get(chave).and_then(Value::as_bool).unwrap_or(false)
}

fn par(valor: Option<&Value>) -> Option<(f64, f64)> {
    let lista = valor?.as_array()?;
    Some((lista.first()?.as_f64()?, lista.get(1)?.as_f64()?))
}

fn ligacao(valor: Option<&Value>) -> Option<Ligacao> {
    let bruto = valor?.as_object()?;
    Some(Ligacao {
        elemento_id: texto_de(bruto, "elementId")?,
        focus: numero(bruto, "focus"),
        gap: numero(bruto, "gap"),
        ponto_fixo: par(bruto.get("fixedPoint")),
        modo: texto_de(bruto, "mode"),
        bruto: bruto.clone(),
    })
}

fn tipo_de(nome: &str) -> Tipo {
    match nome {
        "rectangle" => Tipo::Retangulo,
        "diamond" => Tipo::Losango,
        "ellipse" => Tipo::Elipse,
        "text" => Tipo::Texto,
        "line" => Tipo::Linha,
        "arrow" => Tipo::Seta,
        "freedraw" => Tipo::TracoLivre,
        "image" => Tipo::Imagem,
        "frame" => Tipo::Moldura,
        "magicframe" => Tipo::MolduraMagica,
        "embeddable" => Tipo::Embutivel,
        "iframe" => Tipo::Iframe,
        outro => Tipo::Desconhecido(outro.to_owned()),
    }
}

impl Geometria {
    /// Lê a geometria de um objeto JSON de elemento. Campo ausente ou do tipo errado vira o padrão
    /// do Excalidraw; o `bruto` não é tocado.
    pub fn de_bruto(bruto: &Map<String, Value>) -> Geometria {
        let tipo = tipo_de(
            bruto
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        let linear = matches!(tipo, Tipo::Linha | Tipo::Seta | Tipo::TracoLivre);
        let x = numero(bruto, "x").unwrap_or(0.0);
        let y = numero(bruto, "y").unwrap_or(0.0);
        let largura = numero(bruto, "width").unwrap_or(0.0);
        let altura = numero(bruto, "height").unwrap_or(0.0);
        // Largura ou altura negativa: a caixa continua cobrindo a mesma área, com o canto de cima
        // à esquerda em `x` e `y`. Em linha e traço livre, `x` e `y` são a origem dos pontos.
        let (x, y) = if linear {
            (x, y)
        } else {
            (x + largura.min(0.0), y + altura.min(0.0))
        };
        let pontos = match bruto.get("points").and_then(Value::as_array) {
            Some(lista) => lista
                .iter()
                .map(|ponto| par(Some(ponto)).unwrap_or((0.0, 0.0)))
                .collect(),
            None => Vec::new(),
        };
        let arredondamento = bruto
            .get("roundness")
            .and_then(Value::as_object)
            .and_then(|r| {
                Some(Arredondamento {
                    tipo: r.get("type")?.as_i64()?,
                    valor: numero(r, "value"),
                })
            });
        let recorte = bruto
            .get("crop")
            .and_then(Value::as_object)
            .map(|c| Recorte {
                x: numero(c, "x").unwrap_or(0.0),
                y: numero(c, "y").unwrap_or(0.0),
                largura: numero(c, "width").unwrap_or(0.0),
                altura: numero(c, "height").unwrap_or(0.0),
                largura_natural: numero(c, "naturalWidth").unwrap_or(0.0),
                altura_natural: numero(c, "naturalHeight").unwrap_or(0.0),
            });
        Geometria {
            tipo,
            x,
            y,
            largura: largura.abs(),
            altura: altura.abs(),
            angulo: numero(bruto, "angle").unwrap_or(0.0),
            traco: texto_de(bruto, "strokeColor").unwrap_or_else(|| "#1e1e1e".to_owned()),
            fundo: texto_de(bruto, "backgroundColor")
                .filter(|cor| !cor.is_empty() && cor != "transparent"),
            preenchimento: match bruto.get("fillStyle").and_then(Value::as_str) {
                Some("hachure") => Preenchimento::Hachura,
                Some("cross-hatch") => Preenchimento::Cruzado,
                Some("zigzag") => Preenchimento::ZigueZague,
                _ => Preenchimento::Solido,
            },
            espessura: numero(bruto, "strokeWidth").unwrap_or(2.0),
            estilo_traco: match bruto.get("strokeStyle").and_then(Value::as_str) {
                Some("dashed") => EstiloTraco::Tracejado,
                Some("dotted") => EstiloTraco::Pontilhado,
                _ => EstiloTraco::Solido,
            },
            aspereza: numero(bruto, "roughness").unwrap_or(1.0),
            arredondamento,
            opacidade: numero(bruto, "opacity").unwrap_or(100.0).clamp(0.0, 100.0),
            semente: bruto.get("seed").and_then(Value::as_i64).unwrap_or(0),
            apagado: verdadeiro(bruto, "isDeleted"),
            travado: verdadeiro(bruto, "locked"),
            grupos: bruto
                .get("groupIds")
                .and_then(Value::as_array)
                .map(|ids| {
                    ids.iter()
                        .filter_map(|id| id.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            moldura: texto_de(bruto, "frameId"),
            link: texto_de(bruto, "link").filter(|link| !link.is_empty()),
            pontos,
            pressoes: bruto
                .get("pressures")
                .and_then(Value::as_array)
                .map(|lista| lista.iter().filter_map(Value::as_f64).collect())
                .unwrap_or_default(),
            simular_pressao: verdadeiro(bruto, "simulatePressure"),
            ponta_inicio: texto_de(bruto, "startArrowhead"),
            ponta_fim: texto_de(bruto, "endArrowhead"),
            ligacao_inicio: ligacao(bruto.get("startBinding")),
            ligacao_fim: ligacao(bruto.get("endBinding")),
            cotovelo: verdadeiro(bruto, "elbowed"),
            texto: texto_de(bruto, "text").unwrap_or_default(),
            texto_original: texto_de(bruto, "originalText"),
            texto_cru: texto_de(bruto, "rawText"),
            tamanho_fonte: numero(bruto, "fontSize").unwrap_or(20.0),
            familia: bruto.get("fontFamily").and_then(Value::as_i64).unwrap_or(5),
            alinhamento: match bruto.get("textAlign").and_then(Value::as_str) {
                Some("center") => Alinhamento::Centro,
                Some("right") => Alinhamento::Direita,
                _ => Alinhamento::Esquerda,
            },
            alinhamento_vertical: match bruto.get("verticalAlign").and_then(Value::as_str) {
                Some("middle") => AlinhamentoVertical::Meio,
                Some("bottom") => AlinhamentoVertical::Base,
                _ => AlinhamentoVertical::Topo,
            },
            altura_linha: numero(bruto, "lineHeight").unwrap_or(1.25),
            container: texto_de(bruto, "containerId"),
            file_id: texto_de(bruto, "fileId"),
            escala: par(bruto.get("scale")).unwrap_or((1.0, 1.0)),
            recorte,
            status: texto_de(bruto, "status"),
            nome: texto_de(bruto, "name"),
        }
    }
}

/// Um elemento da cena.
#[derive(Debug, Clone, PartialEq)]
pub struct Elemento {
    /// O `id` do JSON; se o elemento não tem, um id temporário que só existe na memória.
    pub id: String,
    pub id_temporario: bool,
    /// O objeto JSON inteiro como veio, na ordem das chaves. Fonte da verdade.
    pub bruto: Map<String, Value>,
    pub geo: Geometria,
    /// O `version` ao ler, para saber se mudou.
    pub versao_lida: u64,
}

impl Elemento {
    /// Refaz a leitura tipada a partir do `bruto` (depois de uma mudança).
    pub fn reler_geometria(&mut self) {
        self.geo = Geometria::de_bruto(&self.bruto);
    }
}

/// O desenho lido.
#[derive(Debug, Clone, PartialEq)]
pub struct Cena {
    /// O objeto do topo **sem** `elements`: `type`, `version`, `source`, `appState`, `files` e as
    /// chaves futuras, na ordem do arquivo.
    pub topo: Map<String, Value>,
    /// O lugar da chave `elements` entre as do topo, para a escrita pô-la de volta no mesmo lugar.
    pub posicao_elements: usize,
    /// Na ordem de pintura do arquivo (o primeiro fica no fundo). Os apagados ficam.
    pub elementos: Vec<Elemento>,
    /// `id` → posição em `elementos` (com id repetido, vale o primeiro).
    pub por_id: HashMap<String, usize>,
    /// Da seção `## Text Elements`: `id` → texto cru.
    pub textos_md: HashMap<String, String>,
    /// Da seção `## Element Links`: `id` → link.
    pub links_md: HashMap<String, String>,
    /// Da seção `## Embedded Files`: `fileId` → o que ele aponta.
    pub arquivos_md: HashMap<String, ArquivoEmbutido>,
    /// Sobe a cada mudança; serve de chave de cache.
    pub revisao: u64,
}

impl Cena {
    /// Monta a cena a partir do envelope: descomprime se preciso, lê o JSON e as três seções.
    pub fn de(envelope: &Envelope) -> Result<Cena, ErroDesenho> {
        let json = envelope.json()?;
        let valor: Value = serde_json::from_str(&json)
            .map_err(|erro| ErroDesenho::JsonInvalido(erro.to_string()))?;
        let Value::Object(mut topo) = valor else {
            return Err(ErroDesenho::JsonInvalido(
                "o desenho não é um objeto JSON".to_owned(),
            ));
        };
        let posicao_elements = topo
            .keys()
            .position(|chave| chave == "elements")
            .unwrap_or(topo.len());
        // `shift_remove` (e não `remove`) para as chaves de depois não trocarem de lugar.
        let Some(Value::Array(lista)) = topo.shift_remove("elements") else {
            return Err(ErroDesenho::SemElementos);
        };

        let mut brutos = Vec::with_capacity(lista.len());
        for (posicao, item) in lista.into_iter().enumerate() {
            match item {
                Value::Object(bruto) => brutos.push(bruto),
                _ => {
                    return Err(ErroDesenho::JsonInvalido(format!(
                        "o elemento {} não é um objeto",
                        posicao + 1
                    )));
                }
            }
        }
        let reais: HashSet<String> = brutos
            .iter()
            .filter_map(|bruto| id_do(bruto).map(str::to_owned))
            .collect();
        let elementos: Vec<Elemento> = brutos
            .into_iter()
            .enumerate()
            .map(|(posicao, bruto)| {
                let (id, id_temporario) = match id_do(&bruto) {
                    Some(id) => (id.to_owned(), false),
                    None => (id_temporario(posicao, &reais), true),
                };
                let geo = Geometria::de_bruto(&bruto);
                let versao_lida = bruto.get("version").and_then(Value::as_u64).unwrap_or(0);
                Elemento {
                    id,
                    id_temporario,
                    bruto,
                    geo,
                    versao_lida,
                }
            })
            .collect();
        let mut por_id = HashMap::with_capacity(elementos.len());
        for (posicao, elemento) in elementos.iter().enumerate() {
            por_id.entry(elemento.id.clone()).or_insert(posicao);
        }

        let mut textos_md: HashMap<String, String> = envelope
            .corpo_textos()
            .map(|corpo| {
                ler_textos(corpo)
                    .into_iter()
                    .map(|texto| (texto.id, texto.cru))
                    .collect()
            })
            .unwrap_or_default();
        // O JSON é a fonte; a seção só manda no que foi editado nela. Se os dois diferem apenas
        // em linhas em branco no começo, vale o do JSON.
        for elemento in &elementos {
            let Some(na_secao) = textos_md.get_mut(&elemento.id) else {
                continue;
            };
            let no_json = ["rawText", "originalText", "text"]
                .into_iter()
                .find_map(|chave| elemento.bruto.get(chave).and_then(Value::as_str));
            if let Some(no_json) = no_json.map(|t| t.replace("\r\n", "\n"))
                && no_json.trim_start_matches('\n') == na_secao.trim_start_matches('\n')
            {
                *na_secao = no_json;
            }
        }
        let links_md = envelope
            .corpo_links()
            .map(|corpo| ler_links(corpo).into_iter().collect())
            .unwrap_or_default();
        let arquivos_md = envelope
            .corpo_arquivos()
            .map(|corpo| ler_arquivos(corpo).into_iter().collect())
            .unwrap_or_default();

        Ok(Cena {
            topo,
            posicao_elements,
            elementos,
            por_id,
            textos_md,
            links_md,
            arquivos_md,
            revisao: 0,
        })
    }

    /// Os elementos que não foram apagados, na ordem de pintura.
    pub fn vivos(&self) -> impl Iterator<Item = &Elemento> {
        self.elementos.iter().filter(|e| !e.geo.apagado)
    }

    pub fn elemento(&self, id: &str) -> Option<&Elemento> {
        self.por_id.get(id).map(|&i| &self.elementos[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cena_de(json: &str) -> Result<Cena, ErroDesenho> {
        Cena::de(&Envelope::ler_json_puro(json))
    }

    fn um_elemento(json: &str) -> Elemento {
        let cena = cena_de(&format!("{{\"elements\":[{json}]}}")).unwrap();
        assert_eq!(cena.elementos.len(), 1);
        cena.elementos.into_iter().next().unwrap()
    }

    fn chaves(mapa: &Map<String, Value>) -> Vec<&str> {
        mapa.keys().map(String::as_str).collect()
    }

    fn todos_os_tipos() -> Cena {
        let envelope = Envelope::ler(amostra!("todos-os-tipos.excalidraw.md")).unwrap();
        Cena::de(&envelope).unwrap()
    }

    #[test]
    fn cena_preserva_chaves_desconhecidas_e_ordem() {
        let cena = todos_os_tipos();
        // O topo, sem `elements`, na ordem do arquivo; `elements` ficou no quinto lugar.
        assert_eq!(
            chaves(&cena.topo),
            ["type", "version", "source", "futuro", "appState", "files"]
        );
        assert_eq!(cena.posicao_elements, 4);
        assert_eq!(cena.topo["futuro"], serde_json::json!({"x": [1, 2, 3]}));
        // Chave desconhecida dentro do `appState` e dos `files`.
        assert_eq!(cena.topo["appState"]["chaveFutura"], Value::Bool(true));
        assert_eq!(
            chaves(cena.topo["appState"].as_object().unwrap()),
            ["gridSize", "viewBackgroundColor", "zoom", "chaveFutura"]
        );
        assert!(cena.topo["files"]["abc123def456"]["dataURL"].is_string());
        assert_eq!(cena.elementos.len(), 16);
        // O elemento de tipo futuro: a ordem das chaves e o campo novo, aninhado, como vieram.
        let futuro = cena.elemento("Z1").unwrap();
        let ordem = chaves(&futuro.bruto);
        assert_eq!(&ordem[..4], ["id", "type", "x", "y"]);
        assert_eq!(ordem.last(), Some(&"campoNovo"));
        assert_eq!(
            futuro.bruto["campoNovo"],
            serde_json::json!({"a": [1, 2, {"b": null}]})
        );
        assert_eq!(
            futuro.geo.tipo,
            Tipo::Desconhecido("tipo-do-futuro".to_owned())
        );
        // Chave que a gente não lê (`lastCommittedPoint` do traço livre) continua no bruto.
        assert!(
            cena.elemento("F1")
                .unwrap()
                .bruto
                .contains_key("lastCommittedPoint")
        );
        // A ordem da lista é a de pintura.
        let ids: Vec<&str> = cena.elementos.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(&ids[..4], ["R1", "R2", "D1", "E1"]);
        assert_eq!(ids.last(), Some(&"Z1"));
        for (posicao, id) in ids.iter().enumerate() {
            assert_eq!(cena.por_id[*id], posicao);
        }
    }

    #[test]
    fn tipos_e_campos_de_cada_elemento() {
        let cena = todos_os_tipos();
        let tipo = |id: &str| cena.elemento(id).unwrap().geo.tipo.clone();
        assert_eq!(tipo("R1"), Tipo::Retangulo);
        assert_eq!(tipo("D1"), Tipo::Losango);
        assert_eq!(tipo("E1"), Tipo::Elipse);
        assert_eq!(tipo("T1xxxxxx"), Tipo::Texto);
        assert_eq!(tipo("L1"), Tipo::Linha);
        assert_eq!(tipo("A1"), Tipo::Seta);
        assert_eq!(tipo("F1"), Tipo::TracoLivre);
        assert_eq!(tipo("I1"), Tipo::Imagem);
        assert_eq!(tipo("FR1"), Tipo::Moldura);
        assert_eq!(tipo("MF"), Tipo::MolduraMagica);
        assert_eq!(tipo("EM"), Tipo::Embutivel);
        assert_eq!(tipo("IF"), Tipo::Iframe);

        let r1 = &cena.elemento("R1").unwrap().geo;
        assert!((r1.angulo - std::f64::consts::PI).abs() < 1e-12);
        assert_eq!(r1.opacidade, 50.0);
        assert_eq!(r1.estilo_traco, EstiloTraco::Tracejado);
        // Valor de `fillStyle` que não conhecemos: o padrão.
        assert_eq!(r1.preenchimento, Preenchimento::Solido);
        assert_eq!(
            r1.arredondamento,
            Some(Arredondamento {
                tipo: 3,
                valor: None
            })
        );
        assert_eq!(r1.fundo, None);
        assert_eq!(r1.traco, "#1e1e1e");

        let r2 = &cena.elemento("R2").unwrap().geo;
        assert_eq!(r2.preenchimento, Preenchimento::Hachura);
        assert_eq!(r2.estilo_traco, EstiloTraco::Pontilhado);
        assert_eq!(r2.fundo.as_deref(), Some("#ffc9c9"));
        assert_eq!(r2.grupos, ["G1"]);
        assert_eq!(
            r2.arredondamento,
            Some(Arredondamento {
                tipo: 2,
                valor: Some(8.0)
            })
        );
        assert_eq!(
            cena.elemento("D1").unwrap().geo.preenchimento,
            Preenchimento::Cruzado
        );
        assert_eq!(
            cena.elemento("E1").unwrap().geo.preenchimento,
            Preenchimento::ZigueZague
        );

        let texto = &cena.elemento("T1xxxxxx").unwrap().geo;
        assert_eq!(texto.texto, "Linha 1\nLinha 2");
        assert_eq!(texto.texto_cru.as_deref(), Some("Linha 1\nLinha 2"));
        assert_eq!(texto.tamanho_fonte, 20.0);
        assert_eq!(texto.familia, 5);
        assert_eq!(texto.alinhamento, Alinhamento::Esquerda);
        assert_eq!(texto.alinhamento_vertical, AlinhamentoVertical::Topo);
        assert_eq!(texto.altura_linha, 1.25);
        assert_eq!(texto.container, None);

        let linha = &cena.elemento("L1").unwrap().geo;
        assert_eq!(linha.pontos, [(0.0, 0.0), (50.0, 40.0), (100.0, 10.0)]);
        let seta = &cena.elemento("A2").unwrap().geo;
        assert!(seta.cotovelo);
        assert_eq!(seta.ponta_fim.as_deref(), Some("ponta-do-futuro"));
        assert_eq!(seta.ponta_inicio, None);
        assert_eq!(seta.pontos.len(), 3);
        let traco = &cena.elemento("F1").unwrap().geo;
        assert_eq!(traco.pressoes, [0.2, 0.5, 0.9]);
        assert!(!traco.simular_pressao);

        let imagem = &cena.elemento("I1").unwrap().geo;
        assert_eq!(imagem.file_id.as_deref(), Some("abc123def456"));
        assert_eq!(imagem.escala, (-1.0, 1.0));
        assert_eq!(imagem.status.as_deref(), Some("saved"));
        assert_eq!(
            imagem.recorte,
            Some(Recorte {
                x: 1.0,
                y: 2.0,
                largura: 30.0,
                altura: 40.0,
                largura_natural: 100.0,
                altura_natural: 80.0
            })
        );
        assert_eq!(
            cena.elemento("FR1").unwrap().geo.nome.as_deref(),
            Some("Moldura")
        );
        assert_eq!(cena.elemento("MF").unwrap().geo.nome, None);
        assert_eq!(
            cena.elemento("EM").unwrap().geo.link.as_deref(),
            Some("https://exemplo.com/video")
        );
    }

    #[test]
    fn geometria_padroes_quando_falta_campo() {
        let elemento = um_elemento("{\"type\":\"rectangle\"}");
        let geo = &elemento.geo;
        assert_eq!(geo.tipo, Tipo::Retangulo);
        assert_eq!(
            (geo.x, geo.y, geo.largura, geo.altura, geo.angulo),
            (0.0, 0.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(geo.traco, "#1e1e1e");
        assert_eq!(geo.fundo, None);
        assert_eq!(geo.preenchimento, Preenchimento::Solido);
        assert_eq!(geo.espessura, 2.0);
        assert_eq!(geo.estilo_traco, EstiloTraco::Solido);
        assert_eq!(geo.aspereza, 1.0);
        assert_eq!(geo.arredondamento, None);
        assert_eq!(geo.opacidade, 100.0);
        assert!(!geo.apagado && !geo.travado);
        assert!(geo.grupos.is_empty());
        assert_eq!((geo.moldura.clone(), geo.link.clone()), (None, None));
        assert!(geo.pontos.is_empty() && geo.pressoes.is_empty());
        assert_eq!(geo.escala, (1.0, 1.0));
        assert_eq!(geo.tamanho_fonte, 20.0);
        assert_eq!(geo.altura_linha, 1.25);
        assert_eq!(geo.alinhamento, Alinhamento::Esquerda);
        assert_eq!(geo.alinhamento_vertical, AlinhamentoVertical::Topo);
        assert_eq!(geo.texto, "");
        assert_eq!(geo.recorte, None);
        // O `bruto` continua só com o que veio, e a versão lida é 0.
        assert_eq!(chaves(&elemento.bruto), ["type"]);
        assert_eq!(elemento.versao_lida, 0);
        // O fundo "transparent" também é sem fundo; um fundo de verdade passa.
        let com_fundo =
            um_elemento("{\"type\":\"ellipse\",\"backgroundColor\":\"#a5d8ff\",\"version\":7}");
        assert_eq!(com_fundo.geo.fundo.as_deref(), Some("#a5d8ff"));
        assert_eq!(com_fundo.versao_lida, 7);
        let transparente =
            um_elemento("{\"type\":\"ellipse\",\"backgroundColor\":\"transparent\"}");
        assert_eq!(transparente.geo.fundo, None);
    }

    #[test]
    fn campo_de_tipo_errado_vira_padrao_so_na_geometria() {
        let json = "{\"id\":\"a1b2c3d4\",\"type\":\"rectangle\",\"x\":\"3\",\"y\":null,\"width\":[1],\"height\":true,\"angle\":\"a\",\"opacity\":\"100\",\"strokeColor\":7,\"strokeWidth\":\"2\",\"isDeleted\":\"true\",\"locked\":1,\"groupIds\":\"g\",\"frameId\":5,\"link\":{},\"roundness\":\"x\",\"seed\":\"abc\"}";
        let elemento = um_elemento(json);
        let geo = &elemento.geo;
        assert_eq!(
            (geo.x, geo.y, geo.largura, geo.altura, geo.angulo),
            (0.0, 0.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(geo.opacidade, 100.0);
        assert_eq!(geo.traco, "#1e1e1e");
        assert_eq!(geo.espessura, 2.0);
        assert!(!geo.apagado && !geo.travado);
        assert!(geo.grupos.is_empty());
        assert_eq!((geo.moldura.clone(), geo.link.clone()), (None, None));
        assert_eq!(geo.arredondamento, None);
        assert_eq!(geo.semente, 0);
        // O bruto guarda os valores errados como vieram.
        assert_eq!(elemento.bruto["x"], Value::String("3".to_owned()));
        assert_eq!(
            elemento.bruto["isDeleted"],
            Value::String("true".to_owned())
        );
        // Pontos malformados viram (0, 0) sem derrubar a leitura; a lista que não é lista, vazia.
        let linha = um_elemento("{\"type\":\"line\",\"points\":[[1,2],\"x\",[3],[4,5,6],null]}");
        assert_eq!(
            linha.geo.pontos,
            [(1.0, 2.0), (0.0, 0.0), (0.0, 0.0), (4.0, 5.0), (0.0, 0.0)]
        );
        let sem_lista = um_elemento("{\"type\":\"line\",\"points\":5}");
        assert!(sem_lista.geo.pontos.is_empty());
    }

    #[test]
    fn largura_negativa_normalizada_so_na_geometria() {
        let rect =
            um_elemento("{\"type\":\"rectangle\",\"x\":10,\"y\":20,\"width\":-5,\"height\":-8}");
        assert_eq!((rect.geo.x, rect.geo.y), (5.0, 12.0));
        assert_eq!((rect.geo.largura, rect.geo.altura), (5.0, 8.0));
        // O bruto não muda.
        assert_eq!(rect.bruto["width"], serde_json::json!(-5));
        assert_eq!(rect.bruto["x"], serde_json::json!(10));
        // Positivos ficam como estão.
        let normal = um_elemento("{\"type\":\"ellipse\",\"x\":1,\"y\":2,\"width\":3,\"height\":4}");
        assert_eq!(
            (
                normal.geo.x,
                normal.geo.y,
                normal.geo.largura,
                normal.geo.altura
            ),
            (1.0, 2.0, 3.0, 4.0)
        );
        // Linha e traço livre: `x` e `y` são a origem dos pontos e não se mexem.
        let linha = um_elemento(
            "{\"type\":\"arrow\",\"x\":10,\"y\":20,\"width\":-30,\"height\":-40,\"points\":[[0,0],[-30,-40]]}",
        );
        assert_eq!((linha.geo.x, linha.geo.y), (10.0, 20.0));
        assert_eq!((linha.geo.largura, linha.geo.altura), (30.0, 40.0));
        assert_eq!(linha.geo.pontos, [(0.0, 0.0), (-30.0, -40.0)]);
    }

    #[test]
    fn apagados_ficam_na_cena_mas_marcados() {
        let cena = cena_de(
            "{\"elements\":[{\"id\":\"a\",\"type\":\"rectangle\"},{\"id\":\"b\",\"type\":\"text\",\"isDeleted\":true},{\"id\":\"c\",\"type\":\"ellipse\",\"isDeleted\":false}]}",
        )
        .unwrap();
        assert_eq!(cena.elementos.len(), 3);
        assert!(cena.elemento("b").unwrap().geo.apagado);
        assert!(!cena.elemento("a").unwrap().geo.apagado);
        let vivos: Vec<&str> = cena.vivos().map(|e| e.id.as_str()).collect();
        assert_eq!(vivos, ["a", "c"]);
        // No arquivo de amostra, o elemento apagado continua na lista.
        let todos = todos_os_tipos();
        assert!(todos.elemento("X1").unwrap().geo.apagado);
        assert_eq!(todos.vivos().count(), 15);
    }

    #[test]
    fn ligacao_antiga_e_nova_lidas() {
        let cena = todos_os_tipos();
        let seta = &cena.elemento("A1").unwrap().geo;
        // Início na forma antiga.
        let inicio = seta.ligacao_inicio.as_ref().unwrap();
        assert_eq!(inicio.elemento_id, "R2");
        assert_eq!((inicio.focus, inicio.gap), (Some(0.1), Some(4.0)));
        assert_eq!((inicio.ponto_fixo, inicio.modo.clone()), (None, None));
        assert_eq!(chaves(&inicio.bruto), ["elementId", "focus", "gap"]);
        // Fim na forma nova.
        let fim = seta.ligacao_fim.as_ref().unwrap();
        assert_eq!(fim.elemento_id, "E1");
        assert_eq!(fim.ponto_fixo, Some((0.5, 1.0)));
        assert_eq!(fim.modo.as_deref(), Some("orbit"));
        assert_eq!((fim.focus, fim.gap), (None, None));
        assert_eq!(chaves(&fim.bruto), ["elementId", "fixedPoint", "mode"]);
        assert_eq!(seta.ponta_inicio.as_deref(), Some("dot"));
        assert_eq!(seta.ponta_fim.as_deref(), Some("triangle_outline"));
        // As duas formas juntas (versões de transição) e a ligação sem `elementId` (ignorada).
        let mista = um_elemento(
            "{\"type\":\"arrow\",\"startBinding\":{\"elementId\":\"x\",\"focus\":0,\"gap\":1,\"fixedPoint\":[0.25,0.75]},\"endBinding\":{\"focus\":0}}",
        );
        let inicio = mista.geo.ligacao_inicio.as_ref().unwrap();
        assert_eq!(
            (inicio.focus, inicio.gap, inicio.ponto_fixo),
            (Some(0.0), Some(1.0), Some((0.25, 0.75)))
        );
        assert_eq!(mista.geo.ligacao_fim, None);
        assert_eq!(mista.bruto["endBinding"], serde_json::json!({"focus": 0}));
    }

    #[test]
    fn elemento_sem_id_ganha_id_so_na_memoria() {
        let cena = cena_de("{\"elements\":[{\"type\":\"rectangle\"},{\"type\":\"ellipse\"},{\"id\":\"ok\",\"type\":\"line\"},{\"id\":5,\"type\":\"line\"}]}").unwrap();
        assert_eq!(cena.elementos.len(), 4);
        let ids: Vec<&str> = cena.elementos.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids[2], "ok");
        assert_ne!(ids[0], ids[1]);
        assert_ne!(ids[0], ids[3]);
        for i in [0, 1, 3] {
            assert!(cena.elementos[i].id_temporario);
            assert_eq!(cena.por_id[&cena.elementos[i].id], i);
        }
        assert!(!cena.elementos[2].id_temporario);
        // O bruto não ganha `id`, e o `id` de tipo errado fica como veio.
        assert!(!cena.elementos[0].bruto.contains_key("id"));
        assert!(!cena.elementos[1].bruto.contains_key("id"));
        assert_eq!(cena.elementos[3].bruto["id"], serde_json::json!(5));
        // Id repetido: `por_id` fica com o primeiro.
        let repetido = cena_de(
            "{\"elements\":[{\"id\":\"a\",\"type\":\"line\"},{\"id\":\"a\",\"type\":\"arrow\"}]}",
        )
        .unwrap();
        assert_eq!(repetido.elementos.len(), 2);
        assert_eq!(repetido.por_id["a"], 0);
    }

    #[test]
    fn erros_de_json_e_de_elements() {
        assert!(matches!(
            Cena::de(&Envelope::ler(amostra!("json-invalido.excalidraw.md")).unwrap()),
            Err(ErroDesenho::JsonInvalido(_))
        ));
        assert_eq!(
            Cena::de(&Envelope::ler(amostra!("sem-elements.excalidraw.md")).unwrap()),
            Err(ErroDesenho::SemElementos)
        );
        for ruim in [
            "{\"elements\":{}}",
            "{\"elements\":\"x\"}",
            "{\"elements\":null}",
            "{}",
        ] {
            assert_eq!(
                cena_de(ruim).unwrap_err(),
                ErroDesenho::SemElementos,
                "{ruim}"
            );
        }
        for ruim in [
            "",
            "   ",
            "[]",
            "[1,2]",
            "\"texto\"",
            "12",
            "{\"elements\":[}",
            "nada",
        ] {
            assert!(
                matches!(cena_de(ruim), Err(ErroDesenho::JsonInvalido(_))),
                "{ruim:?} -> {:?}",
                cena_de(ruim)
            );
        }
        // Elemento que não é objeto: recusa (a escrita nunca perderia um elemento em silêncio).
        assert!(matches!(
            cena_de("{\"elements\":[{\"type\":\"line\"},null]}"),
            Err(ErroDesenho::JsonInvalido(_))
        ));
        // Lista vazia é um desenho vazio, não erro.
        let vazia = cena_de("{\"elements\":[]}").unwrap();
        assert!(vazia.elementos.is_empty() && vazia.por_id.is_empty());
        // Aninhamento absurdo vira erro, não estouro de pilha.
        let fundo = format!("{{\"elements\":[{}]}}", "[".repeat(5000));
        assert!(matches!(cena_de(&fundo), Err(ErroDesenho::JsonInvalido(_))));
    }

    #[test]
    fn amostras_json_comprimido_e_crlf_dao_a_mesma_cena() {
        let json =
            Cena::de(&Envelope::ler(amostra!("minimo-json.excalidraw.md")).unwrap()).unwrap();
        let comprimido =
            Cena::de(&Envelope::ler(amostra!("minimo-comprimido.excalidraw.md")).unwrap()).unwrap();
        let crlf = Cena::de(&Envelope::ler(amostra!("crlf.excalidraw.md")).unwrap()).unwrap();
        let raw = Cena::de(&Envelope::ler(amostra!("raw.excalidraw.md")).unwrap()).unwrap();
        assert_eq!(json.elementos.len(), 4);
        assert_eq!(json, comprimido);
        assert_eq!(json, crlf);
        assert_eq!(json, raw);
        assert_eq!(
            chaves(&json.topo),
            ["type", "version", "source", "appState", "files"]
        );
        assert_eq!(json.posicao_elements, 3);
        assert_eq!(json.revisao, 0);
        let caixa = json.elemento("Bx81kLmZ").unwrap();
        assert_eq!(caixa.versao_lida, 3);
        assert_eq!(caixa.geo.link.as_deref(), Some("[[Lista de compras]]"));
        let texto = json.elemento("Tq7mW2xa").unwrap();
        assert_eq!(texto.geo.container.as_deref(), Some("Bx81kLmZ"));
        assert_eq!(texto.geo.alinhamento, Alinhamento::Centro);
        assert_eq!(texto.geo.alinhamento_vertical, AlinhamentoVertical::Meio);
        let seta = json.elemento("Ar9pQ0zN").unwrap();
        assert_eq!(seta.geo.ponta_fim.as_deref(), Some("arrow"));
        assert_eq!(seta.geo.ligacao_fim, None);
        assert_eq!(
            seta.geo.ligacao_inicio.as_ref().unwrap().elemento_id,
            "Bx81kLmZ"
        );
    }

    #[test]
    fn secoes_entram_na_cena() {
        let cena =
            Cena::de(&Envelope::ler(amostra!("minimo-json.excalidraw.md")).unwrap()).unwrap();
        assert_eq!(cena.textos_md["Tq7mW2xa"], "Compras da semana");
        assert_eq!(cena.links_md["Bx81kLmZ"], "[[Lista de compras]]");
        assert_eq!(
            cena.arquivos_md["9f3e0c7a51d2"],
            ArquivoEmbutido::Cofre {
                caminho: "Anexos/recibo.png".to_owned(),
                mapa_cores: None
            }
        );
        // Texto da seção diferente do JSON: a cena guarda os dois, sem escolher.
        let divergente =
            Cena::de(&Envelope::ler(amostra!("texto-divergente.excalidraw.md")).unwrap()).unwrap();
        assert_eq!(
            divergente.textos_md["Tq7mW2xa"],
            "Compras do mês [[Lista de compras|lista]]"
        );
        assert_eq!(
            divergente.elemento("Tq7mW2xa").unwrap().geo.texto,
            "Compras da semana"
        );
        // Sem seções (`.excalidraw` puro): mapas vazios.
        let puro = cena_de("{\"elements\":[]}").unwrap();
        assert!(
            puro.textos_md.is_empty() && puro.links_md.is_empty() && puro.arquivos_md.is_empty()
        );
    }

    #[test]
    fn texto_com_tres_crases_e_emoji_chega_inteiro() {
        let cena =
            Cena::de(&Envelope::ler(amostra!("tres-crases.excalidraw.md")).unwrap()).unwrap();
        let texto = &cena.elemento("Tc000001").unwrap().geo.texto;
        assert_eq!(texto, "antes ``` depois\n```js\nx```");
        assert_eq!(cena.textos_md["Tc000001"], "antes ``` depois\n```js\nx```");
        let emoji = um_elemento("{\"type\":\"text\",\"text\":\"Olá 😀 mundo — “ok”\"}");
        assert_eq!(emoji.geo.texto, "Olá 😀 mundo — “ok”");
    }
}
