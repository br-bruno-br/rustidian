//! A cena virada em **primitivas** (áreas, traços, textos e imagens) em coordenadas do desenho.
//! É a geometria única da tela (`vista`) e da exportação em SVG (`svg`): as duas pintam a mesma
//! lista, então o que se vê é o que se exporta. Sem egui e sem acesso a disco, para testar direto.
//!
//! O traço é limpo (sem o "tremido" do Excalidraw): a `roughness` e a `seed` ficam no arquivo,
//! que aqui nunca é reescrito.

use super::ModoTexto;
use super::cena::{
    Alinhamento, AlinhamentoVertical, Arredondamento, Cena, Elemento, EstiloTraco, Geometria,
    Preenchimento, Tipo,
};
use super::secoes::ArquivoEmbutido;
use serde_json::Value;

/// Um ponto em coordenadas do desenho (y para baixo).
pub type Ponto = [f64; 2];

/// Cor sRGB com alfa direto (não pré-multiplicado).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Cor {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Cor {
        Cor { r, g, b, a: 255 }
    }

    /// A cor com o alfa multiplicado por `fator` (0 a 1).
    pub fn com_alfa(self, fator: f64) -> Cor {
        Cor {
            a: (f64::from(self.a) * fator.clamp(0.0, 1.0)).round() as u8,
            ..self
        }
    }
}

/// O traço padrão do Excalidraw, para a cor que não der para entender.
const TRACO_PADRAO: Cor = Cor::rgb(0x1e, 0x1e, 0x1e);
/// A borda das molduras e das caixas sem cor própria.
const CINZA: Cor = Cor::rgb(0x86, 0x8e, 0x96);

/// Limite de segmentos de um tracejado; acima disso o traço sai contínuo.
const MAX_TRACOS: f64 = 4000.0;
/// Limite de linhas de uma hachura.
const MAX_HACHURAS: f64 = 1500.0;

/// Uma caixa alinhada aos eixos.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Caixa {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Caixa {
    fn de_ponto(p: Ponto) -> Caixa {
        Caixa {
            x0: p[0],
            y0: p[1],
            x1: p[0],
            y1: p[1],
        }
    }

    fn incluir(&mut self, p: Ponto) {
        self.x0 = self.x0.min(p[0]);
        self.y0 = self.y0.min(p[1]);
        self.x1 = self.x1.max(p[0]);
        self.y1 = self.y1.max(p[1]);
    }

    pub fn unir(&mut self, outra: Caixa) {
        self.incluir([outra.x0, outra.y0]);
        self.incluir([outra.x1, outra.y1]);
    }

    pub fn largura(&self) -> f64 {
        self.x1 - self.x0
    }

    pub fn altura(&self) -> f64 {
        self.y1 - self.y0
    }

    pub fn contem(&self, p: Ponto) -> bool {
        p[0] >= self.x0 && p[0] <= self.x1 && p[1] >= self.y0 && p[1] <= self.y1
    }

    fn de_pontos(pontos: impl IntoIterator<Item = Ponto>) -> Option<Caixa> {
        let mut pontos = pontos.into_iter();
        let mut caixa = Caixa::de_ponto(pontos.next()?);
        for p in pontos {
            caixa.incluir(p);
        }
        Some(caixa)
    }
}

/// De onde vem uma imagem (`fileId` → `## Embedded Files` → ou `files` do JSON).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fonte {
    /// Caminho escrito em `[[...]]`, para o cofre resolver.
    Cofre(String),
    /// `data:image/...` do modo de compatibilidade (arquivos `.excalidraw` puros).
    DataUrl(String),
    /// Imagem da web: não baixamos nada, só mostramos o endereço.
    Web(String),
    /// Equação: o LaTeX.
    Equacao(String),
    Nenhuma,
}

/// Um bloco de texto. `x` é a âncora do alinhamento e `y` o topo da primeira linha, antes da
/// rotação; a rotação é em torno de `centro`.
#[derive(Debug, Clone, PartialEq)]
pub struct Texto {
    pub linhas: Vec<String>,
    pub x: f64,
    pub y: f64,
    pub alinhamento: Alinhamento,
    pub tamanho: f64,
    /// A altura de cada linha, em unidades do desenho.
    pub altura_linha: f64,
    pub mono: bool,
    pub cor: Cor,
    pub angulo: f64,
    pub centro: Ponto,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Imagem {
    pub fonte: Fonte,
    pub x: f64,
    pub y: f64,
    pub largura: f64,
    pub altura: f64,
    pub angulo: f64,
    pub espelho_x: bool,
    pub espelho_y: bool,
    /// Recorte em fração da imagem: `[u0, v0, u1, v1]`.
    pub uv: [f64; 4],
    /// De 0 a 1.
    pub opacidade: f64,
}

impl Imagem {
    pub fn centro(&self) -> Ponto {
        [self.x + self.largura / 2.0, self.y + self.altura / 2.0]
    }

    /// Os quatro cantos já girados: cima-esquerda, cima-direita, baixo-direita, baixo-esquerda.
    pub fn cantos(&self) -> [Ponto; 4] {
        let c = self.centro();
        let (x, y, w, h) = (self.x, self.y, self.largura, self.altura);
        [[x, y], [x + w, y], [x + w, y + h], [x, y + h]].map(|p| girar(p, c, self.angulo))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Prim {
    /// Área preenchida: polígono simples, convexo ou não.
    Area {
        pontos: Vec<Ponto>,
        cor: Cor,
    },
    /// Polilinha, fechada ou não. Tracejado e pontilhado já vêm partidos em segmentos.
    Traco {
        pontos: Vec<Ponto>,
        fechado: bool,
        espessura: f64,
        cor: Cor,
    },
    Texto(Texto),
    Imagem(Imagem),
}

/// Um elemento pronto para pintar.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// O id do elemento.
    pub id: String,
    pub prims: Vec<Prim>,
    pub caixa: Caixa,
    /// O link de um `embeddable`/`iframe`: clicar abre, como os links da nota.
    pub link: Option<String>,
}

/// O desenho inteiro pronto para pintar.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pintura {
    pub itens: Vec<Item>,
    /// A caixa de tudo (para o "Ajustar"); `None` num desenho vazio.
    pub caixa: Option<Caixa>,
}

/// A cor de fundo do desenho (`appState.viewBackgroundColor`), branco quando falta.
pub fn cor_de_fundo(cena: &Cena) -> Cor {
    cena.topo
        .get("appState")
        .and_then(|estado| estado.get("viewBackgroundColor"))
        .and_then(Value::as_str)
        .and_then(ler_cor)
        .unwrap_or(Cor::rgb(255, 255, 255))
}

/// Vira a cena em primitivas. Apagados e tipos desconhecidos ficam de fora; molduras vão por
/// cima, para a borda e o nome não sumirem atrás do conteúdo.
pub fn pintar(cena: &Cena, modo: ModoTexto, escuro: bool) -> Pintura {
    let moldura = |e: &Elemento| matches!(e.geo.tipo, Tipo::Moldura | Tipo::MolduraMagica);
    let mut itens = Vec::new();
    for elemento in cena
        .vivos()
        .filter(|e| !moldura(e))
        .chain(cena.vivos().filter(|e| moldura(e)))
    {
        let mut prims = prims_do_elemento(elemento, cena, modo);
        if prims.is_empty() {
            continue;
        }
        if escuro {
            for prim in &mut prims {
                escurecer_prim(prim);
            }
        }
        let Some(caixa) = caixa_das_prims(&prims) else {
            continue;
        };
        let link = matches!(elemento.geo.tipo, Tipo::Embutivel | Tipo::Iframe)
            .then(|| elemento.geo.link.clone())
            .flatten();
        itens.push(Item {
            id: elemento.id.clone(),
            prims,
            caixa,
            link,
        });
    }
    let mut caixa: Option<Caixa> = None;
    for item in &itens {
        match &mut caixa {
            Some(total) => total.unir(item.caixa),
            None => caixa = Some(item.caixa),
        }
    }
    Pintura { itens, caixa }
}

fn caixa_das_prims(prims: &[Prim]) -> Option<Caixa> {
    let mut pontos = Vec::new();
    for prim in prims {
        match prim {
            Prim::Area { pontos: p, .. } | Prim::Traco { pontos: p, .. } => {
                pontos.extend_from_slice(p)
            }
            Prim::Imagem(imagem) => pontos.extend_from_slice(&imagem.cantos()),
            Prim::Texto(t) => {
                let largura = t
                    .linhas
                    .iter()
                    .map(|linha| largura_estimada(linha, t.tamanho))
                    .fold(0.0, f64::max);
                let esquerda = match t.alinhamento {
                    Alinhamento::Esquerda => t.x,
                    Alinhamento::Centro => t.x - largura / 2.0,
                    Alinhamento::Direita => t.x - largura,
                };
                let altura = t.altura_linha * t.linhas.len() as f64;
                for p in [
                    [esquerda, t.y],
                    [esquerda + largura, t.y],
                    [esquerda + largura, t.y + altura],
                    [esquerda, t.y + altura],
                ] {
                    pontos.push(girar(p, t.centro, t.angulo));
                }
            }
        }
    }
    Caixa::de_pontos(
        pontos
            .into_iter()
            .filter(|p| p[0].is_finite() && p[1].is_finite()),
    )
}

/// Gira `p` em torno de `centro`; ângulo positivo é no sentido horário na tela (y para baixo).
pub fn girar(p: Ponto, centro: Ponto, angulo: f64) -> Ponto {
    if angulo == 0.0 {
        return p;
    }
    let (s, c) = angulo.sin_cos();
    let (dx, dy) = (p[0] - centro[0], p[1] - centro[1]);
    [centro[0] + dx * c - dy * s, centro[1] + dx * s + dy * c]
}

// ---------------------------------------------------------------------------------------------
// Cores
// ---------------------------------------------------------------------------------------------

/// Uma cor CSS (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` ou um nome comum).
/// `None` para `transparent`, vazio ou o que não dá para entender.
pub fn ler_cor(texto: &str) -> Option<Cor> {
    let texto = texto.trim().to_ascii_lowercase();
    if let Some(hex) = texto.strip_prefix('#') {
        return cor_hex(hex);
    }
    if let Some(resto) = texto
        .strip_prefix("rgba(")
        .or_else(|| texto.strip_prefix("rgb("))
    {
        let partes: Vec<f64> = resto
            .strip_suffix(')')?
            .split([',', '/'])
            .map(|parte| parte.trim().parse::<f64>())
            .collect::<Result<_, _>>()
            .ok()?;
        let canal = |i: usize| partes.get(i).map(|v| v.clamp(0.0, 255.0).round() as u8);
        let alfa = partes
            .get(3)
            .map_or(255, |a| (a.clamp(0.0, 1.0) * 255.0).round() as u8);
        return Some(Cor {
            r: canal(0)?,
            g: canal(1)?,
            b: canal(2)?,
            a: alfa,
        });
    }
    Some(match texto.as_str() {
        "black" => Cor::rgb(0, 0, 0),
        "white" => Cor::rgb(255, 255, 255),
        "red" => Cor::rgb(255, 0, 0),
        "green" => Cor::rgb(0, 128, 0),
        "blue" => Cor::rgb(0, 0, 255),
        "yellow" => Cor::rgb(255, 255, 0),
        "gray" | "grey" => Cor::rgb(128, 128, 128),
        _ => return None,
    })
}

/// O que o campo de cor do painel aceita: `#rgb` ou `#rrggbb` viram `#rrggbb` em minúsculas, o
/// formato do Excalidraw, e `transparent` passa. O resto é recusado.
pub fn normalizar_cor(texto: &str) -> Option<String> {
    let texto = texto.trim().to_ascii_lowercase();
    if texto == "transparent" {
        return Some(texto);
    }
    let hex = texto.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => Some(
            std::iter::once('#')
                .chain(hex.chars().flat_map(|c| [c, c]))
                .collect(),
        ),
        6 => Some(texto),
        _ => None,
    }
}

fn cor_hex(hex: &str) -> Option<Cor> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digito = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok().map(|v| v * 17);
    let par = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    match hex.len() {
        3 | 4 => Some(Cor {
            r: digito(0)?,
            g: digito(1)?,
            b: digito(2)?,
            a: if hex.len() == 4 { digito(3)? } else { 255 },
        }),
        6 | 8 => Some(Cor {
            r: par(0)?,
            g: par(2)?,
            b: par(4)?,
            a: if hex.len() == 8 { par(6)? } else { 255 },
        }),
        _ => None,
    }
}

/// Tema escuro: inverte a claridade e mantém o matiz (o `#1e1e1e` vira quase branco, o azul
/// claro vira azul escuro).
pub fn escurecer(cor: Cor) -> Cor {
    let [r, g, b] = [cor.r, cor.g, cor.b].map(|v| f64::from(v) / 255.0);
    let maior = r.max(g).max(b);
    let menor = r.min(g).min(b);
    let claridade = (maior + menor) / 2.0;
    let nova = (1.0 - claridade).clamp(0.07, 0.93);
    let delta = maior - menor;
    let (matiz, saturacao) = if delta < 1e-9 {
        (0.0, 0.0)
    } else {
        let saturacao = delta / (1.0 - (2.0 * claridade - 1.0).abs()).max(1e-9);
        let matiz = if maior == r {
            ((g - b) / delta).rem_euclid(6.0)
        } else if maior == g {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        (matiz, saturacao.min(1.0))
    };
    let croma = (1.0 - (2.0 * nova - 1.0).abs()) * saturacao;
    let x = croma * (1.0 - (matiz.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match matiz as u32 {
        0 => (croma, x, 0.0),
        1 => (x, croma, 0.0),
        2 => (0.0, croma, x),
        3 => (0.0, x, croma),
        4 => (x, 0.0, croma),
        _ => (croma, 0.0, x),
    };
    let base = nova - croma / 2.0;
    let canal = |v: f64| ((v + base).clamp(0.0, 1.0) * 255.0).round() as u8;
    Cor {
        r: canal(r),
        g: canal(g),
        b: canal(b),
        a: cor.a,
    }
}

fn escurecer_prim(prim: &mut Prim) {
    match prim {
        Prim::Area { cor, .. } | Prim::Traco { cor, .. } => *cor = escurecer(*cor),
        Prim::Texto(texto) => texto.cor = escurecer(texto.cor),
        // As imagens não são invertidas.
        Prim::Imagem(_) => {}
    }
}

// ---------------------------------------------------------------------------------------------
// Elementos
// ---------------------------------------------------------------------------------------------

fn prims_do_elemento(elemento: &Elemento, cena: &Cena, modo: ModoTexto) -> Vec<Prim> {
    let g = &elemento.geo;
    let alfa = g.opacidade / 100.0;
    let traco = if g.traco.trim().eq_ignore_ascii_case("transparent") {
        None
    } else {
        Some(ler_cor(&g.traco).unwrap_or(TRACO_PADRAO).com_alfa(alfa))
    };
    let fundo = g
        .fundo
        .as_deref()
        .and_then(ler_cor)
        .map(|cor| cor.com_alfa(alfa));
    let centro = [g.x + g.largura / 2.0, g.y + g.altura / 2.0];
    let mut prims = Vec::new();
    match &g.tipo {
        Tipo::Retangulo => {
            let raio = raio(g.arredondamento, g.largura.min(g.altura));
            let pontos = retangulo(g.x, g.y, g.largura, g.altura, raio);
            forma(
                &mut prims,
                girados(pontos, centro, g.angulo),
                g,
                fundo,
                traco,
            );
        }
        Tipo::Losango => {
            let pontos = losango(g);
            forma(
                &mut prims,
                girados(pontos, centro, g.angulo),
                g,
                fundo,
                traco,
            );
        }
        Tipo::Elipse => {
            let pontos = elipse(centro, g.largura / 2.0, g.altura / 2.0, 96);
            forma(
                &mut prims,
                girados(pontos, centro, g.angulo),
                g,
                fundo,
                traco,
            );
        }
        Tipo::Linha | Tipo::Seta => linear(&mut prims, g, fundo, traco),
        Tipo::TracoLivre => livre(&mut prims, g, fundo, traco),
        Tipo::Texto => {
            // O rótulo de uma linha ou seta tapa o traço que passa por baixo dele.
            let rotulo = g
                .container
                .as_deref()
                .and_then(|id| cena.elemento(id))
                .is_some_and(|c| matches!(c.geo.tipo, Tipo::Linha | Tipo::Seta));
            if rotulo {
                let pontos = retangulo(g.x, g.y, g.largura, g.altura, 0.0);
                prims.push(Prim::Area {
                    pontos: girados(pontos, centro, g.angulo),
                    cor: cor_de_fundo(cena),
                });
            }
            if let Some(cor) = traco {
                texto(&mut prims, elemento, cena, modo, cor);
            }
        }
        Tipo::Imagem => {
            prims.push(Prim::Imagem(Imagem {
                fonte: fonte_da_imagem(g.file_id.as_deref(), cena),
                x: g.x,
                y: g.y,
                largura: g.largura,
                altura: g.altura,
                angulo: g.angulo,
                espelho_x: g.escala.0 < 0.0,
                espelho_y: g.escala.1 < 0.0,
                uv: recorte_uv(g),
                opacidade: alfa,
            }));
        }
        Tipo::Moldura | Tipo::MolduraMagica => {
            let cor = CINZA.com_alfa(alfa);
            prims.push(Prim::Traco {
                pontos: girados(
                    retangulo(g.x, g.y, g.largura, g.altura, 0.0),
                    centro,
                    g.angulo,
                ),
                fechado: true,
                espessura: 1.0,
                cor,
            });
            prims.push(Prim::Texto(Texto {
                linhas: vec![g.nome.clone().unwrap_or_else(|| "Frame".to_owned())],
                x: g.x,
                y: g.y - 20.0,
                alinhamento: Alinhamento::Esquerda,
                tamanho: 14.0,
                altura_linha: 18.0,
                mono: false,
                cor,
                angulo: g.angulo,
                centro,
            }));
        }
        Tipo::Embutivel | Tipo::Iframe => {
            let cor = traco.unwrap_or(CINZA.com_alfa(alfa));
            let pontos = girados(
                retangulo(g.x, g.y, g.largura, g.altura, 8.0),
                centro,
                g.angulo,
            );
            if let Some(cor) = fundo {
                prims.push(Prim::Area {
                    pontos: pontos.clone(),
                    cor,
                });
            }
            prims.push(Prim::Traco {
                pontos,
                fechado: true,
                espessura: g.espessura.max(1.0),
                cor,
            });
            let rotulo = g.link.clone().unwrap_or_else(|| "embed".to_owned());
            prims.push(Prim::Texto(Texto {
                linhas: quebrar(&rotulo, (g.largura - 8.0).max(8.0), 14.0),
                x: centro[0],
                y: centro[1] - 9.0,
                alinhamento: Alinhamento::Centro,
                tamanho: 14.0,
                altura_linha: 18.0,
                mono: false,
                cor,
                angulo: g.angulo,
                centro,
            }));
        }
        Tipo::Desconhecido(_) => {}
    }
    prims
}

fn girados(pontos: Vec<Ponto>, centro: Ponto, angulo: f64) -> Vec<Ponto> {
    pontos
        .into_iter()
        .map(|p| girar(p, centro, angulo))
        .collect()
}

/// Preenchimento (sólido ou hachurado) e contorno de uma forma fechada.
fn forma(
    prims: &mut Vec<Prim>,
    pontos: Vec<Ponto>,
    g: &Geometria,
    fundo: Option<Cor>,
    traco: Option<Cor>,
) {
    if let Some(cor) = fundo {
        preencher(prims, &pontos, g, cor);
    }
    if let Some(cor) = traco {
        riscar(prims, pontos, true, g.espessura, g.estilo_traco, cor);
    }
}

fn preencher(prims: &mut Vec<Prim>, pontos: &[Ponto], g: &Geometria, cor: Cor) {
    let angulos: &[f64] = match g.preenchimento {
        Preenchimento::Solido => {
            prims.push(Prim::Area {
                pontos: pontos.to_vec(),
                cor,
            });
            return;
        }
        Preenchimento::Hachura | Preenchimento::ZigueZague => &[-41.0],
        Preenchimento::Cruzado => &[-41.0, 49.0],
    };
    let espaco = (g.espessura * 4.0).max(4.0);
    for &angulo in angulos {
        for segmento in hachurar(pontos, angulo, espaco) {
            prims.push(Prim::Traco {
                pontos: segmento.to_vec(),
                fechado: false,
                espessura: (g.espessura / 2.0).max(0.5),
                cor,
            });
        }
    }
}

/// Um contorno, contínuo, tracejado ou pontilhado.
fn riscar(
    prims: &mut Vec<Prim>,
    pontos: Vec<Ponto>,
    fechado: bool,
    espessura: f64,
    estilo: EstiloTraco,
    cor: Cor,
) {
    if espessura <= 0.0 || pontos.len() < 2 {
        return;
    }
    let (ligado, desligado) = match estilo {
        EstiloTraco::Solido => {
            prims.push(Prim::Traco {
                pontos,
                fechado,
                espessura,
                cor,
            });
            return;
        }
        EstiloTraco::Tracejado => (8.0, 8.0 + espessura),
        EstiloTraco::Pontilhado => (1.5, 6.0 + espessura),
    };
    for pedaco in tracejar(&pontos, fechado, ligado, desligado) {
        prims.push(Prim::Traco {
            pontos: pedaco,
            fechado: false,
            espessura,
            cor,
        });
    }
}

fn distancia(a: Ponto, b: Ponto) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Parte um caminho em pedaços de `ligado` separados por vãos de `desligado`.
pub fn tracejar(pontos: &[Ponto], fechado: bool, ligado: f64, desligado: f64) -> Vec<Vec<Ponto>> {
    let mut caminho = pontos.to_vec();
    if fechado && let Some(&primeiro) = pontos.first() {
        caminho.push(primeiro);
    }
    let total: f64 = caminho.windows(2).map(|p| distancia(p[0], p[1])).sum();
    let passo = ligado + desligado;
    if caminho.len() < 2 || passo.is_nan() || passo <= 0.0 || !total.is_finite() {
        return vec![caminho];
    }
    if total / passo > MAX_TRACOS {
        return vec![caminho];
    }
    let mut saida = Vec::new();
    let mut pedaco = vec![caminho[0]];
    let mut desenhando = true;
    let mut falta = ligado;
    for par in caminho.windows(2) {
        let (mut a, b) = (par[0], par[1]);
        let mut resta = distancia(a, b);
        while resta >= falta && resta > 0.0 {
            let t = falta / resta;
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if desenhando {
                pedaco.push(p);
                saida.push(std::mem::take(&mut pedaco));
            } else {
                pedaco = vec![p];
            }
            resta -= falta;
            a = p;
            desenhando = !desenhando;
            falta = if desenhando { ligado } else { desligado };
        }
        falta -= resta;
        if desenhando && resta > 0.0 {
            pedaco.push(b);
        }
    }
    if desenhando && pedaco.len() >= 2 {
        saida.push(pedaco);
    }
    saida
}

/// Linhas paralelas a `graus`, a cada `espaco`, recortadas pelo polígono (regra par-ímpar).
pub fn hachurar(poligono: &[Ponto], graus: f64, espaco: f64) -> Vec<[Ponto; 2]> {
    if poligono.len() < 3 {
        return Vec::new();
    }
    let angulo = graus.to_radians();
    let origem = [0.0, 0.0];
    let girado: Vec<Ponto> = poligono
        .iter()
        .map(|&p| girar(p, origem, -angulo))
        .collect();
    let (mut baixo, mut alto) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &girado {
        baixo = baixo.min(p[1]);
        alto = alto.max(p[1]);
    }
    if !(alto - baixo).is_finite() || alto <= baixo {
        return Vec::new();
    }
    let passo = espaco.max((alto - baixo) / MAX_HACHURAS);
    let mut saida = Vec::new();
    let mut y = baixo + passo / 2.0;
    while y < alto {
        let mut cortes = Vec::new();
        for (i, &a) in girado.iter().enumerate() {
            let b = girado[(i + 1) % girado.len()];
            if (a[1] <= y) != (b[1] <= y) {
                cortes.push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
            }
        }
        cortes.sort_by(f64::total_cmp);
        for par in cortes.chunks_exact(2) {
            saida.push([
                girar([par[0], y], origem, angulo),
                girar([par[1], y], origem, angulo),
            ]);
        }
        y += passo;
    }
    saida
}

/// O raio dos cantos: tipo 3 (adaptativo) até 32 ou o valor do arquivo; os outros, 25% do lado.
fn raio(arredondamento: Option<Arredondamento>, menor_lado: f64) -> f64 {
    let proporcional = menor_lado * 0.25;
    match arredondamento {
        None => 0.0,
        Some(a) if a.tipo == 3 => proporcional.min(a.valor.unwrap_or(32.0)).max(0.0),
        Some(_) => proporcional,
    }
}

/// Retângulo em sentido horário, com os cantos em arco se `raio` passar de meio ponto.
fn retangulo(x: f64, y: f64, w: f64, h: f64, raio: f64) -> Vec<Ponto> {
    let r = raio.min(w / 2.0).min(h / 2.0);
    if r.is_nan() || r <= 0.5 {
        return vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    }
    let cantos = [
        ([x + w - r, y + r], -90.0_f64),
        ([x + w - r, y + h - r], 0.0),
        ([x + r, y + h - r], 90.0),
        ([x + r, y + r], 180.0),
    ];
    let mut pontos = Vec::with_capacity(36);
    for (centro, inicio) in cantos {
        for passo in 0..=8 {
            let a = (inicio + f64::from(passo) * 90.0 / 8.0).to_radians();
            pontos.push([centro[0] + r * a.cos(), centro[1] + r * a.sin()]);
        }
    }
    pontos
}

fn losango(g: &Geometria) -> Vec<Ponto> {
    let (x, y, w, h) = (g.x, g.y, g.largura, g.altura);
    let vertices = [
        [x + w / 2.0, y],
        [x + w, y + h / 2.0],
        [x + w / 2.0, y + h],
        [x, y + h / 2.0],
    ];
    if g.arredondamento.is_none() {
        return vertices.to_vec();
    }
    let mut pontos = Vec::with_capacity(36);
    for (i, &v) in vertices.iter().enumerate() {
        let anterior = vertices[(i + 3) % 4];
        let proximo = vertices[(i + 1) % 4];
        let perto = |outro: Ponto| {
            [
                v[0] + (outro[0] - v[0]) * 0.2,
                v[1] + (outro[1] - v[1]) * 0.2,
            ]
        };
        let (a, b) = (perto(anterior), perto(proximo));
        for passo in 0..=8 {
            let t = f64::from(passo) / 8.0;
            let u = 1.0 - t;
            pontos.push([
                u * u * a[0] + 2.0 * u * t * v[0] + t * t * b[0],
                u * u * a[1] + 2.0 * u * t * v[1] + t * t * b[1],
            ]);
        }
    }
    pontos
}

fn elipse(centro: Ponto, rx: f64, ry: f64, lados: u32) -> Vec<Ponto> {
    (0..lados)
        .map(|i| {
            let a = f64::from(i) / f64::from(lados) * std::f64::consts::TAU;
            [centro[0] + rx * a.cos(), centro[1] + ry * a.sin()]
        })
        .collect()
}

/// Curva Catmull-Rom que passa pelos pontos.
fn suave(pontos: &[Ponto]) -> Vec<Ponto> {
    if pontos.len() < 3 {
        return pontos.to_vec();
    }
    let ultimo = pontos.len() - 1;
    let mut saida = vec![pontos[0]];
    for (i, par) in pontos.windows(2).enumerate() {
        let p0 = pontos[i.saturating_sub(1)];
        let (p1, p2) = (par[0], par[1]);
        let p3 = pontos[(i + 2).min(ultimo)];
        for passo in 1..=12 {
            let t = f64::from(passo) / 12.0;
            let (t2, t3) = (t * t, t * t * t);
            let eixo = |k: usize| {
                0.5 * (2.0 * p1[k]
                    + (p2[k] - p0[k]) * t
                    + (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]) * t2
                    + (3.0 * p1[k] - p0[k] - 3.0 * p2[k] + p3[k]) * t3)
            };
            saida.push([eixo(0), eixo(1)]);
        }
    }
    saida
}

/// Os pontos absolutos de uma linha, seta ou traço livre, já girados.
pub(super) fn pontos_absolutos(g: &Geometria) -> Vec<Ponto> {
    let absolutos: Vec<Ponto> = g.pontos.iter().map(|&(x, y)| [g.x + x, g.y + y]).collect();
    let Some(caixa) = Caixa::de_pontos(absolutos.iter().copied()) else {
        return absolutos;
    };
    let centro = [(caixa.x0 + caixa.x1) / 2.0, (caixa.y0 + caixa.y1) / 2.0];
    girados(absolutos, centro, g.angulo)
}

fn linear(prims: &mut Vec<Prim>, g: &Geometria, fundo: Option<Cor>, traco: Option<Cor>) {
    let pontos = pontos_absolutos(g);
    if pontos.len() < 2 {
        return;
    }
    let caminho = if g.arredondamento.is_some() && !g.cotovelo {
        suave(&pontos)
    } else {
        pontos.clone()
    };
    // Uma linha que fecha em si mesma pode ter preenchimento.
    let fechada = pontos.len() >= 4 && distancia(pontos[0], pontos[pontos.len() - 1]) < 1.0;
    if g.tipo == Tipo::Linha
        && fechada
        && let Some(cor) = fundo
    {
        preencher(prims, &caminho, g, cor);
    }
    let Some(cor) = traco else {
        return;
    };
    riscar(
        prims,
        caminho.clone(),
        false,
        g.espessura,
        g.estilo_traco,
        cor,
    );
    let fim = caminho.len() - 1;
    if let Some(ponta) = &g.ponta_fim
        && let Some(antes) = caminho[..fim]
            .iter()
            .rev()
            .find(|p| distancia(**p, caminho[fim]) > 0.5)
    {
        ponta_de_seta(prims, ponta, caminho[fim], *antes, &pontos, g, cor);
    }
    if let Some(ponta) = &g.ponta_inicio
        && let Some(depois) = caminho[1..]
            .iter()
            .find(|p| distancia(**p, caminho[0]) > 0.5)
    {
        ponta_de_seta(prims, ponta, caminho[0], *depois, &pontos, g, cor);
    }
}

/// A ponta de uma seta em `ponta`, apontando para longe de `antes`. Nome desconhecido: nenhuma.
fn ponta_de_seta(
    prims: &mut Vec<Prim>,
    nome: &str,
    ponta: Ponto,
    antes: Ponto,
    pontos: &[Ponto],
    g: &Geometria,
    cor: Cor,
) {
    let comprimento: f64 = pontos.windows(2).map(|p| distancia(p[0], p[1])).sum();
    let largura = g.espessura.max(1.0);
    let tamanho = (4.0 * largura + 10.0).min(30.0).min(comprimento * 0.6);
    let d = distancia(antes, ponta);
    if tamanho <= 0.0 || d <= 0.0 {
        return;
    }
    // Direção do traço (u) e a perpendicular (n).
    let u = [(ponta[0] - antes[0]) / d, (ponta[1] - antes[1]) / d];
    let n = [-u[1], u[0]];
    let em = |ao_longo: f64, de_lado: f64| -> Ponto {
        [
            ponta[0] - u[0] * ao_longo + n[0] * de_lado,
            ponta[1] - u[1] * ao_longo + n[1] * de_lado,
        ]
    };
    let contorno = |prims: &mut Vec<Prim>, pontos: Vec<Ponto>, fechado: bool| {
        prims.push(Prim::Traco {
            pontos,
            fechado,
            espessura: g.espessura,
            cor,
        });
    };
    let cheia = |prims: &mut Vec<Prim>, pontos: Vec<Ponto>| {
        prims.push(Prim::Area {
            pontos: pontos.clone(),
            cor,
        });
        contorno(prims, pontos, true);
    };
    let meio = tamanho / 2.0;
    match nome {
        "arrow" => {
            let (s, c) = 20.0_f64.to_radians().sin_cos();
            contorno(
                prims,
                vec![
                    em(tamanho * c, tamanho * s),
                    ponta,
                    em(tamanho * c, -tamanho * s),
                ],
                false,
            );
        }
        "triangle" => cheia(prims, vec![ponta, em(tamanho, meio), em(tamanho, -meio)]),
        "triangle_outline" => contorno(
            prims,
            vec![ponta, em(tamanho, meio), em(tamanho, -meio)],
            true,
        ),
        "bar" => contorno(prims, vec![em(0.0, meio), em(0.0, -meio)], false),
        "circle" | "dot" => {
            let r = tamanho / 3.0;
            cheia(prims, elipse(em(r, 0.0), r, r, 20));
        }
        "circle_outline" => {
            let r = tamanho / 3.0;
            contorno(prims, elipse(em(r, 0.0), r, r, 20), true);
        }
        "diamond" => cheia(
            prims,
            vec![
                ponta,
                em(meio, tamanho * 0.35),
                em(tamanho, 0.0),
                em(meio, -tamanho * 0.35),
            ],
        ),
        "diamond_outline" => contorno(
            prims,
            vec![
                ponta,
                em(meio, tamanho * 0.35),
                em(tamanho, 0.0),
                em(meio, -tamanho * 0.35),
            ],
            true,
        ),
        nome if nome.starts_with("cardinality") || nome.starts_with("crowfoot") => {
            if nome.contains("many") {
                for lado in [-meio, meio] {
                    contorno(prims, vec![em(tamanho, 0.0), em(0.0, lado)], false);
                }
            }
            if nome.contains("one") {
                contorno(prims, vec![em(meio, meio), em(meio, -meio)], false);
            }
        }
        _ => {}
    }
}

/// Até que distância do começo a ponta final de um traço a lápis o dá por fechado (o mesmo limiar
/// do Excalidraw).
const FOLGA_DO_LACO: f64 = 8.0;

/// A área que um traço a lápis fechado cerca, sem o último ponto se ele repete o primeiro.
fn laco_fechado(pontos: &[Ponto]) -> Option<&[Ponto]> {
    let (&primeiro, &ultimo) = (pontos.first()?, pontos.last()?);
    let sobra = distancia(primeiro, ultimo);
    if sobra > FOLGA_DO_LACO {
        return None;
    }
    let area = &pontos[..pontos.len() - usize::from(sobra < 1.0)];
    (area.len() >= 3).then_some(area)
}

fn livre(prims: &mut Vec<Prim>, g: &Geometria, fundo: Option<Cor>, traco: Option<Cor>) {
    let pontos = pontos_absolutos(g);
    // Um traço que volta ao começo cerca uma área, que o fundo preenche como no Excalidraw.
    if let Some(cor) = fundo
        && let Some(area) = laco_fechado(&pontos)
    {
        preencher(prims, area, g, cor);
    }
    let Some(cor) = traco else {
        return;
    };
    let base = (g.espessura * 1.5).max(0.5);
    match pontos.len() {
        0 => {}
        1 => prims.push(Prim::Area {
            pontos: elipse(pontos[0], base / 2.0, base / 2.0, 12),
            cor,
        }),
        _ if !g.simular_pressao && g.pressoes.len() == pontos.len() => {
            for (par, forcas) in pontos.windows(2).zip(g.pressoes.windows(2)) {
                let pressao = (forcas[0] + forcas[1]) / 2.0;
                prims.push(Prim::Traco {
                    pontos: par.to_vec(),
                    fechado: false,
                    espessura: (g.espessura * 3.0 * pressao).max(g.espessura * 0.4),
                    cor,
                });
            }
        }
        _ => prims.push(Prim::Traco {
            pontos,
            fechado: false,
            espessura: base,
            cor,
        }),
    }
}

// ---------------------------------------------------------------------------------------------
// Imagens
// ---------------------------------------------------------------------------------------------

fn fonte_da_imagem(file_id: Option<&str>, cena: &Cena) -> Fonte {
    let Some(id) = file_id else {
        return Fonte::Nenhuma;
    };
    match cena.arquivos_md.get(id) {
        Some(ArquivoEmbutido::Cofre { caminho, .. }) => Fonte::Cofre(caminho.clone()),
        Some(ArquivoEmbutido::Web(url)) => Fonte::Web(url.clone()),
        Some(ArquivoEmbutido::Equacao(latex)) => Fonte::Equacao(latex.clone()),
        None => cena
            .topo
            .get("files")
            .and_then(|files| files.get(id))
            .and_then(|arquivo| arquivo.get("dataURL"))
            .and_then(Value::as_str)
            .filter(|url| url.starts_with("data:image/"))
            .map_or(Fonte::Nenhuma, |url| Fonte::DataUrl(url.to_owned())),
    }
}

fn recorte_uv(g: &Geometria) -> [f64; 4] {
    let inteiro = [0.0, 0.0, 1.0, 1.0];
    let Some(r) = g.recorte else {
        return inteiro;
    };
    if r.largura_natural <= 0.0 || r.altura_natural <= 0.0 || r.largura <= 0.0 || r.altura <= 0.0 {
        return inteiro;
    }
    [
        (r.x / r.largura_natural).clamp(0.0, 1.0),
        (r.y / r.altura_natural).clamp(0.0, 1.0),
        ((r.x + r.largura) / r.largura_natural).clamp(0.0, 1.0),
        ((r.y + r.altura) / r.altura_natural).clamp(0.0, 1.0),
    ]
}

// ---------------------------------------------------------------------------------------------
// Texto
// ---------------------------------------------------------------------------------------------

/// Troca `[[a|b]]` por "b" e `[[a]]` por "a"; `![[nota]]` fica como está.
pub fn sem_marcacao_de_link(texto: &str) -> String {
    let mut saida = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(inicio) = resto.find("[[") {
        let Some(tamanho) = resto[inicio + 2..].find("]]") else {
            break;
        };
        let fim = inicio + 2 + tamanho + 2;
        if resto[..inicio].ends_with('!') {
            saida.push_str(&resto[..fim]);
        } else {
            let miolo = &resto[inicio + 2..fim - 2];
            saida.push_str(&resto[..inicio]);
            saida.push_str(miolo.rsplit_once('|').map_or(miolo, |(_, apelido)| apelido));
        }
        resto = &resto[fim..];
    }
    saida.push_str(resto);
    saida
}

/// A largura aproximada de uma linha na fonte do app (só para quebrar texto e medir caixas).
fn largura_estimada(linha: &str, tamanho: f64) -> f64 {
    linha.chars().count() as f64 * tamanho * 0.55
}

/// Quebra o texto em linhas que cabem em `largura`, pela estimativa acima.
fn quebrar(texto: &str, largura: f64, tamanho: f64) -> Vec<String> {
    let cabem = ((largura / (tamanho.max(1.0) * 0.55)).floor() as usize).max(1);
    let mut linhas = Vec::new();
    for paragrafo in texto.split('\n') {
        let mut linha = String::new();
        let mut usados = 0;
        for palavra in paragrafo.split(' ') {
            let mut letras: Vec<char> = palavra.chars().collect();
            if usados > 0 && usados + 1 + letras.len() > cabem {
                linhas.push(std::mem::take(&mut linha));
                usados = 0;
            }
            if usados > 0 {
                linha.push(' ');
                usados += 1;
            }
            // Palavra maior que a linha: corta no meio.
            while usados == 0 && letras.len() > cabem {
                let resto = letras.split_off(cabem);
                linhas.push(letras.iter().collect());
                letras = resto;
            }
            usados += letras.len();
            linha.extend(letras);
        }
        linhas.push(linha);
    }
    linhas
}

/// O texto a mostrar de um elemento e se ele veio da seção `## Text Elements` (o dono mexeu no
/// Markdown, e a seção tem prioridade, como no plugin).
fn texto_exibido(elemento: &Elemento, cena: &Cena, modo: ModoTexto) -> (String, bool) {
    let g = &elemento.geo;
    let original = g
        .texto_cru
        .as_deref()
        .or(g.texto_original.as_deref())
        .unwrap_or(&g.texto);
    let normal = |s: &str| s.replace("\r\n", "\n").trim_end().to_owned();
    let interpretar = |s: String| match modo {
        ModoTexto::Interpretado => sem_marcacao_de_link(&s),
        ModoTexto::Cru => s,
    };
    match cena.textos_md.get(&elemento.id) {
        Some(secao) if normal(secao) != normal(original) => (interpretar(normal(secao)), true),
        _ if !g.texto.is_empty() => (normal(&g.texto), false),
        _ => (interpretar(normal(original)), false),
    }
}

fn texto(prims: &mut Vec<Prim>, elemento: &Elemento, cena: &Cena, modo: ModoTexto, cor: Cor) {
    let g = &elemento.geo;
    let (mostrado, da_secao) = texto_exibido(elemento, cena, modo);
    if mostrado.is_empty() {
        return;
    }
    let tamanho = if g.tamanho_fonte > 0.0 {
        g.tamanho_fonte
    } else {
        20.0
    };
    let altura_linha = tamanho
        * if g.altura_linha > 0.0 {
            g.altura_linha
        } else {
            1.25
        };
    let container = g
        .container
        .as_deref()
        .and_then(|id| cena.elemento(id))
        .map(|c| &c.geo);
    let (mut x, mut y) = (
        match g.alinhamento {
            Alinhamento::Esquerda => g.x,
            Alinhamento::Centro => g.x + g.largura / 2.0,
            Alinhamento::Direita => g.x + g.largura,
        },
        g.y,
    );
    let mut linhas: Vec<String> = mostrado.split('\n').map(str::to_owned).collect();
    let mut centro = [g.x + g.largura / 2.0, g.y + g.altura / 2.0];
    // O texto da seção não vem quebrado nem posicionado: quebramos e centralizamos no contêiner.
    if da_secao
        && let Some(c) = container
        && !matches!(c.tipo, Tipo::Linha | Tipo::Seta)
        && c.largura > 10.0
    {
        linhas = quebrar(&mostrado, c.largura - 10.0, tamanho);
        let alto = altura_linha * linhas.len() as f64;
        x = match g.alinhamento {
            Alinhamento::Esquerda => c.x + 5.0,
            Alinhamento::Centro => c.x + c.largura / 2.0,
            Alinhamento::Direita => c.x + c.largura - 5.0,
        };
        y = match g.alinhamento_vertical {
            AlinhamentoVertical::Topo => c.y + 5.0,
            AlinhamentoVertical::Meio => c.y + (c.altura - alto) / 2.0,
            AlinhamentoVertical::Base => c.y + c.altura - alto - 5.0,
        };
        centro = [c.x + c.largura / 2.0, c.y + c.altura / 2.0];
    }
    prims.push(Prim::Texto(Texto {
        linhas,
        x,
        y,
        alinhamento: g.alinhamento,
        tamanho,
        altura_linha,
        mono: g.familia == 3 || g.familia == 8,
        cor,
        angulo: g.angulo,
        centro,
    }));
}

// ---------------------------------------------------------------------------------------------
// Polígonos (para a tela: o egui só preenche convexos)
// ---------------------------------------------------------------------------------------------

/// O dobro da área com sinal; positiva no sentido horário da tela (y para baixo).
pub fn area_com_sinal(pontos: &[Ponto]) -> f64 {
    (0..pontos.len())
        .map(|i| {
            let (a, b) = (pontos[i], pontos[(i + 1) % pontos.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

fn cruzado(o: Ponto, a: Ponto, b: Ponto) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// Verdadeiro se todas as curvas do polígono são para o mesmo lado.
pub fn e_convexo(pontos: &[Ponto]) -> bool {
    let n = pontos.len();
    let mut sinal = 0.0_f64;
    for (i, &p) in pontos.iter().enumerate() {
        let c = cruzado(p, pontos[(i + 1) % n], pontos[(i + 2) % n]);
        if c.abs() > 1e-9 {
            if sinal != 0.0 && c.signum() != sinal {
                return false;
            }
            sinal = c.signum();
        }
    }
    true
}

/// Corta um polígono simples em triângulos (índices em `pontos`), por orelhas.
pub fn triangular(pontos: &[Ponto]) -> Vec<[usize; 3]> {
    let mut indices: Vec<usize> = (0..pontos.len()).collect();
    if area_com_sinal(pontos) < 0.0 {
        indices.reverse();
    }
    let mut saida = Vec::new();
    while indices.len() > 3 {
        let n = indices.len();
        let orelha = (0..n).find(|&i| {
            let (a, b, c) = (indices[(i + n - 1) % n], indices[i], indices[(i + 1) % n]);
            let (pa, pb, pc) = (pontos[a], pontos[b], pontos[c]);
            if cruzado(pa, pb, pc) <= 0.0 {
                return false;
            }
            !indices.iter().any(|&j| {
                j != a
                    && j != b
                    && j != c
                    && cruzado(pa, pb, pontos[j]) >= 0.0
                    && cruzado(pb, pc, pontos[j]) >= 0.0
                    && cruzado(pc, pa, pontos[j]) >= 0.0
            })
        });
        let Some(i) = orelha else {
            // Polígono que se cruza: desiste das orelhas e fecha em leque.
            break;
        };
        saida.push([indices[(i + n - 1) % n], indices[i], indices[(i + 1) % n]]);
        indices.remove(i);
    }
    if let Some((&primeiro, resto)) = indices.split_first() {
        for par in resto.windows(2) {
            saida.push([primeiro, par[0], par[1]]);
        }
    }
    saida
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excalidraw::envelope::Envelope;

    fn cena_do_arquivo(texto: &str) -> (Cena, ModoTexto) {
        let envelope = Envelope::ler(texto).unwrap();
        (Cena::de(&envelope).unwrap(), envelope.modo)
    }

    fn textos(pintura: &Pintura) -> Vec<String> {
        pintura
            .itens
            .iter()
            .flat_map(|item| &item.prims)
            .filter_map(|prim| match prim {
                Prim::Texto(t) => Some(t.linhas.join("\n")),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn todos_os_tipos_viram_primitivas_sem_apagados_nem_desconhecidos() {
        let (cena, modo) = cena_do_arquivo(amostra!("todos-os-tipos.excalidraw.md"));
        let pintura = pintar(&cena, modo, false);
        // 16 elementos, menos o apagado (X1) e o tipo do futuro (Z1).
        assert_eq!(pintura.itens.len(), 14);
        let caixa = pintura.caixa.unwrap();
        assert!(caixa.largura() > 100.0 && caixa.altura() > 100.0);
        assert!(textos(&pintura).contains(&"Linha 1\nLinha 2".to_owned()));
        assert!(textos(&pintura).contains(&"Moldura".to_owned()));
        // O link do `embeddable` é o único clicável.
        let links: Vec<_> = pintura
            .itens
            .iter()
            .filter_map(|i| i.link.clone())
            .collect();
        assert_eq!(links, ["https://exemplo.com/video"]);
        // A imagem com recorte e espelho.
        let imagem = pintura
            .itens
            .iter()
            .flat_map(|item| &item.prims)
            .find_map(|prim| match prim {
                Prim::Imagem(imagem) => Some(imagem),
                _ => None,
            })
            .unwrap();
        assert!(imagem.espelho_x && !imagem.espelho_y);
        assert_eq!(imagem.uv, [0.01, 0.025, 0.31, 0.525]);
        assert!(matches!(imagem.fonte, Fonte::DataUrl(_)));
    }

    #[test]
    fn a_secao_de_textos_tem_prioridade_e_o_link_vira_apelido() {
        let (cena, modo) = cena_do_arquivo(amostra!("texto-divergente.excalidraw.md"));
        assert_eq!(modo, ModoTexto::Interpretado);
        let pintura = pintar(&cena, modo, false);
        let juntos = textos(&pintura).join(" ").replace('\n', " ");
        assert!(juntos.contains("Compras do mês lista"), "{juntos}");
        assert!(!juntos.contains("[["), "{juntos}");
        // No modo cru a marcação aparece.
        let cru = textos(&pintar(&cena, ModoTexto::Cru, false))
            .join(" ")
            .replace('\n', " ");
        assert!(cru.contains("[[Lista"), "{cru}");
    }

    #[test]
    fn a_imagem_embutida_aponta_para_o_cofre() {
        let (cena, modo) = cena_do_arquivo(amostra!("com-imagem.excalidraw.md"));
        let pintura = pintar(&cena, modo, false);
        let fonte = pintura
            .itens
            .iter()
            .flat_map(|item| &item.prims)
            .find_map(|prim| match prim {
                Prim::Imagem(imagem) => Some(imagem.fonte.clone()),
                _ => None,
            });
        assert_eq!(fonte, Some(Fonte::Cofre("Anexos/recibo.png".to_owned())));
    }

    #[test]
    fn o_campo_de_cor_aceita_hex_e_transparent_e_recusa_o_resto() {
        for (digitado, gravado) in [
            ("#2c2858", "#2c2858"),
            (" #FFF1d0 ", "#fff1d0"),
            ("#AbC", "#aabbcc"),
            ("Transparent", "transparent"),
        ] {
            assert_eq!(
                normalizar_cor(digitado).as_deref(),
                Some(gravado),
                "{digitado}"
            );
        }
        for recusado in [
            "",
            "#",
            "2c2858",
            "#12",
            "#12345",
            "#1234",
            "#11223344",
            "#ggg",
            "#ééé",
            "red",
            "rgb(1, 2, 3)",
        ] {
            assert_eq!(normalizar_cor(recusado), None, "{recusado}");
        }
    }

    /// As áreas preenchidas de um desenho com um só traço a lápis.
    fn areas_do_lapis(fundo: &str, pontos: &str) -> Vec<(usize, Cor)> {
        let texto = format!(
            "---\n\nexcalidraw-plugin: parsed\n\n---\n\n# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```json\n{{\"type\":\"excalidraw\",\"version\":2,\"elements\":[{{\"id\":\"a\",\"type\":\"freedraw\",\"x\":0,\"y\":0,\"width\":100,\"height\":80,\"strokeColor\":\"transparent\",\"backgroundColor\":\"{fundo}\",\"fillStyle\":\"solid\",\"points\":{pontos}}}],\"appState\":{{}},\"files\":{{}}}}\n```\n%%\n"
        );
        let (cena, modo) = cena_do_arquivo(&texto);
        pintar(&cena, modo, false)
            .itens
            .iter()
            .flat_map(|item| &item.prims)
            .filter_map(|prim| match prim {
                Prim::Area { pontos, cor } => Some((pontos.len(), *cor)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn o_lapis_fechado_preenche_como_no_excalidraw() {
        let vermelho = Cor::rgb(255, 0, 0);
        // Volta exatamente ao começo: o ponto repetido sai da área.
        let fechado = "[[0,0],[100,0],[50,80],[0,0]]";
        assert_eq!(areas_do_lapis("#ff0000", fechado), [(3, vermelho)]);
        // Perto do começo também fecha.
        let quase = "[[0,0],[100,0],[50,80],[3,4]]";
        assert_eq!(areas_do_lapis("#ff0000", quase), [(4, vermelho)]);
        let aberto = "[[0,0],[100,0],[50,80],[20,20]]";
        assert!(areas_do_lapis("#ff0000", aberto).is_empty());
        assert!(areas_do_lapis("transparent", fechado).is_empty());
        // Dois pontos não cercam nada.
        assert!(areas_do_lapis("#ff0000", "[[0,0],[1,1]]").is_empty());
    }

    #[test]
    fn cores_css_e_tema_escuro() {
        assert_eq!(ler_cor("#1e1e1e"), Some(Cor::rgb(30, 30, 30)));
        assert_eq!(ler_cor("#fff"), Some(Cor::rgb(255, 255, 255)));
        assert_eq!(
            ler_cor("#ff000080"),
            Some(Cor {
                r: 255,
                g: 0,
                b: 0,
                a: 128
            })
        );
        assert_eq!(ler_cor("rgb(1, 2, 3)"), Some(Cor::rgb(1, 2, 3)));
        assert_eq!(ler_cor("transparent"), None);
        assert_eq!(ler_cor("#ééé"), None);
        assert_eq!(ler_cor("#12345"), None);
        let claro = escurecer(Cor::rgb(30, 30, 30));
        assert!(claro.r > 200 && claro.g > 200 && claro.b > 200, "{claro:?}");
        let escuro = escurecer(Cor::rgb(255, 255, 255));
        assert!(escuro.r < 40, "{escuro:?}");
        // O matiz fica: azul claro vira azul escuro.
        let azul = escurecer(Cor::rgb(0xa5, 0xd8, 0xff));
        assert!(azul.b > azul.r && azul.b < 128, "{azul:?}");
    }

    #[test]
    fn links_trocados_pelo_apelido() {
        assert_eq!(sem_marcacao_de_link("a [[b|c]] d [[e]]"), "a c d e");
        assert_eq!(sem_marcacao_de_link("![[nota]] [[x]]"), "![[nota]] x");
        assert_eq!(sem_marcacao_de_link("aberto [[sem fim"), "aberto [[sem fim");
    }

    #[test]
    fn quebra_de_linha_e_palavra_comprida() {
        assert_eq!(
            quebrar("um dois três", 8.0 * 0.55 * 10.0 + 0.1, 10.0),
            ["um dois", "três"]
        );
        assert_eq!(
            quebrar("abcdefghij", 4.0 * 0.55 * 10.0 + 0.1, 10.0),
            ["abcd", "efgh", "ij"]
        );
        assert_eq!(quebrar("", 100.0, 10.0), [""]);
    }

    #[test]
    fn tracejado_e_hachura() {
        let reta = [[0.0, 0.0], [100.0, 0.0]];
        let pedacos = tracejar(&reta, false, 10.0, 10.0);
        assert_eq!(pedacos.len(), 5);
        assert_eq!(pedacos[0], vec![[0.0, 0.0], [10.0, 0.0]]);
        let quadrado = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let linhas = hachurar(&quadrado, -41.0, 3.0);
        assert!(!linhas.is_empty());
        for [a, b] in linhas {
            for p in [a, b] {
                assert!(
                    (-1e-6..=10.000_001).contains(&p[0]) && (-1e-6..=10.000_001).contains(&p[1]),
                    "{p:?}"
                );
            }
        }
    }

    #[test]
    fn triangulacao_de_poligono_concavo() {
        // Um "L".
        let l = [
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
        ];
        assert!(!e_convexo(&l));
        let triangulos = triangular(&l);
        assert_eq!(triangulos.len(), 4);
        let area: f64 = triangulos
            .iter()
            .map(|t| area_com_sinal(&[l[t[0]], l[t[1]], l[t[2]]]).abs() / 2.0)
            .sum();
        assert!((area - 3.0).abs() < 1e-9, "{area}");
    }
}
