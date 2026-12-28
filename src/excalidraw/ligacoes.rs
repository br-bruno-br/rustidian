//! A geometria das setas presas: onde a ponta encosta na forma e onde fica o rótulo.
//!
//! O arquivo guarda `{elementId, focus, gap}` (ou `fixedPoint`/`mode` nas versões novas). A ponta
//! fica a `gap` do contorno, na reta que vem do ponto anterior da seta e mira o **ponto de foco**:
//! o centro da forma (`focus` 0) ou um ponto deslocado dele, para o lado, na proporção de `focus`.
//! Com `focus` 0 é a regra do Excalidraw; com outro valor é uma aproximação nossa.

use super::cena::{Geometria, Ligacao, Tipo};
use super::desenho::{Ponto, girar};

/// Uma seta pode se prender nela.
pub fn ligavel(tipo: &Tipo) -> bool {
    matches!(
        tipo,
        Tipo::Retangulo
            | Tipo::Losango
            | Tipo::Elipse
            | Tipo::Imagem
            | Tipo::Texto
            | Tipo::Embutivel
            | Tipo::Iframe
    )
}

fn centro(g: &Geometria) -> Ponto {
    [g.x + g.largura / 2.0, g.y + g.altura / 2.0]
}

/// O ponto que a reta da seta mira, visto de `adjacente`.
pub fn foco(g: &Geometria, ligacao: &Ligacao, adjacente: Ponto) -> Ponto {
    let c = centro(g);
    if ligacao.focus.is_none()
        && let Some((fx, fy)) = ligacao.ponto_fixo
    {
        return girar([g.x + fx * g.largura, g.y + fy * g.altura], c, g.angulo);
    }
    let desvio = ligacao.focus.unwrap_or(0.0).clamp(-1.0, 1.0);
    let (dx, dy) = (adjacente[0] - c[0], adjacente[1] - c[1]);
    let tamanho = dx.hypot(dy);
    if desvio == 0.0 || tamanho < 1e-9 {
        return c;
    }
    let normal = [-dy / tamanho, dx / tamanho];
    // Até onde a forma vai nessa direção.
    let local = girar(normal, [0.0, 0.0], -g.angulo);
    let alcance = local[0].abs() * g.largura / 2.0 + local[1].abs() * g.altura / 2.0;
    [
        c[0] + normal[0] * desvio * alcance,
        c[1] + normal[1] * desvio * alcance,
    ]
}

/// Onde a reta de `de` até `para` entra no contorno da forma afastado de `folga`. `None` se `de`
/// já está dentro ou a reta não passa por ela.
pub fn entrada(g: &Geometria, de: Ponto, para: Ponto, folga: f64) -> Option<Ponto> {
    let c = centro(g);
    // No referencial da forma: centro na origem, sem rotação.
    let local = |p: Ponto| {
        let p = girar(p, c, -g.angulo);
        [p[0] - c[0], p[1] - c[1]]
    };
    let (o, alvo) = (local(de), local(para));
    let d = [alvo[0] - o[0], alvo[1] - o[1]];
    if d[0].hypot(d[1]) < 1e-9 {
        return None;
    }
    let (a, b) = ((g.largura / 2.0).max(0.5), (g.altura / 2.0).max(0.5));
    let folga = folga.max(0.0);
    let s = match g.tipo {
        Tipo::Elipse => {
            let (a, b) = (a + folga, b + folga);
            let qa = (d[0] / a).powi(2) + (d[1] / b).powi(2);
            let qb = 2.0 * (o[0] * d[0] / (a * a) + o[1] * d[1] / (b * b));
            let qc = (o[0] / a).powi(2) + (o[1] / b).powi(2) - 1.0;
            let delta = qb * qb - 4.0 * qa * qc;
            if qc <= 0.0 || delta < 0.0 {
                return None;
            }
            (-qb - delta.sqrt()) / (2.0 * qa)
        }
        Tipo::Losango => {
            // A borda se afasta `folga`: o losango cresce na mesma proporção dos dois lados.
            let k = 1.0 + folga * (a * a + b * b).sqrt() / (a * b);
            let (a, b) = (a * k, b * k);
            let planos = [
                [1.0 / a, 1.0 / b],
                [-1.0 / a, 1.0 / b],
                [1.0 / a, -1.0 / b],
                [-1.0 / a, -1.0 / b],
            ];
            recortar(&planos.map(|n| (n, 1.0)), o, d)?
        }
        _ => {
            let planos = [
                ([1.0, 0.0], a + folga),
                ([-1.0, 0.0], a + folga),
                ([0.0, 1.0], b + folga),
                ([0.0, -1.0], b + folga),
            ];
            recortar(&planos, o, d)?
        }
    };
    if s < 0.0 {
        return None;
    }
    let p = [c[0] + o[0] + s * d[0], c[1] + o[1] + s * d[1]];
    Some(girar(p, c, g.angulo))
}

/// O parâmetro em que a semirreta `o + s·d` entra no polígono convexo dos semiplanos `n·p <= k`.
fn recortar(planos: &[([f64; 2], f64); 4], o: Ponto, d: Ponto) -> Option<f64> {
    let (mut entra, mut sai) = (f64::NEG_INFINITY, f64::INFINITY);
    for &(n, k) in planos {
        let subindo = n[0] * d[0] + n[1] * d[1];
        let folga = k - (n[0] * o[0] + n[1] * o[1]);
        if subindo.abs() < 1e-12 {
            if folga < 0.0 {
                return None;
            }
        } else if subindo < 0.0 {
            entra = entra.max(folga / subindo);
        } else {
            sai = sai.min(folga / subindo);
        }
    }
    (entra <= sai).then_some(entra)
}

/// O sentido em que a ponta de uma seta de cotovelo sai da forma: um dos quatro eixos.
pub type Rumo = [f64; 2];

/// Quanto a seta de cotovelo anda reto antes de dobrar.
const TOCO: f64 = 30.0;

/// O eixo mais próximo da direção `v`.
pub fn rumo(v: Ponto) -> Rumo {
    if v[0].abs() >= v[1].abs() {
        [if v[0] < 0.0 { -1.0 } else { 1.0 }, 0.0]
    } else {
        [0.0, if v[1] < 0.0 { -1.0 } else { 1.0 }]
    }
}

/// Onde a ponta de uma seta de cotovelo fica na forma, e para onde sai. O `fixedPoint` diz o lado
/// e a altura nele; sem ele (ou no meio da forma), vale o lado que olha para `outro`.
pub fn ancora(g: &Geometria, ligacao: &Ligacao, outro: Ponto, folga: f64) -> (Ponto, Rumo) {
    let c = centro(g);
    let (largura, altura) = (g.largura.max(1.0), g.altura.max(1.0));
    let fixo = ligacao
        .ponto_fixo
        .filter(|(fx, fy)| (fx - 0.5).abs() > 0.01 || (fy - 0.5).abs() > 0.01);
    // O lado, na forma sem rotação, e a altura dele (de 0 a 1).
    let (lado, t): (Rumo, f64) = match fixo {
        Some((fx, fy)) => {
            let lados = [
                (fx, [-1.0, 0.0], fy),
                (1.0 - fx, [1.0, 0.0], fy),
                (fy, [0.0, -1.0], fx),
                (1.0 - fy, [0.0, 1.0], fx),
            ];
            let mais_perto = lados.iter().min_by(|a, b| a.0.total_cmp(&b.0));
            mais_perto.map_or(([1.0, 0.0], 0.5), |&(_, lado, t)| (lado, t.clamp(0.0, 1.0)))
        }
        None => {
            let v = girar(outro, c, -g.angulo);
            (rumo([(v[0] - c[0]) / largura, (v[1] - c[1]) / altura]), 0.5)
        }
    };
    let local = if lado[0] != 0.0 {
        [c[0] + lado[0] * largura / 2.0, g.y + t * altura]
    } else {
        [g.x + t * largura, c[1] + lado[1] * altura / 2.0]
    };
    let ponto = girar(local, c, g.angulo);
    let fora = girar(lado, [0.0, 0.0], g.angulo);
    let saida = rumo(fora);
    if ligacao.modo.as_deref() == Some("inside")
        && let Some((fx, fy)) = ligacao.ponto_fixo
    {
        return (
            girar([g.x + fx * g.largura, g.y + fy * g.altura], c, g.angulo),
            saida,
        );
    }
    // No contorno de verdade (o losango e a elipse não vão até o canto da caixa), na reta do
    // rumo: o trecho que chega por ela não passa por dentro. Quando essa reta não toca a forma
    // (o canto de um losango, uma forma girada), vale a mais próxima dela na direção do meio.
    let longe = 2.0 * (largura + altura) + folga;
    let encosta = [0.0, 0.25, 0.5, 0.75, 1.0].into_iter().find_map(|puxa| {
        let alvo = [
            ponto[0] + (c[0] - ponto[0]) * puxa,
            ponto[1] + (c[1] - ponto[1]) * puxa,
        ];
        let de = [alvo[0] + saida[0] * longe, alvo[1] + saida[1] * longe];
        let para = [alvo[0] - saida[0] * longe, alvo[1] - saida[1] * longe];
        entrada(g, de, para, folga)
    });
    let encosta = encosta.unwrap_or([ponto[0] + fora[0] * folga, ponto[1] + fora[1] * folga]);
    (encosta, saida)
}

/// O caminho em trechos retos de `s` (saindo por `rs`) até `e` (saindo por `re`).
pub fn rota(s: Ponto, rs: Rumo, e: Ponto, re: Rumo) -> Vec<Ponto> {
    let troca = |p: Ponto| [p[1], p[0]];
    // Sai em pé da primeira: a mesma conta com os eixos trocados.
    if rs[0] == 0.0 {
        return rota(troca(s), troca(rs), troca(e), troca(re))
            .into_iter()
            .map(troca)
            .collect();
    }
    let caminho = if re[0] != 0.0 {
        if rs[0] != re[0] && (e[0] - s[0]) * rs[0] >= 0.0 {
            let meio = (s[0] + e[0]) / 2.0;
            vec![s, [meio, s[1]], [meio, e[1]], e]
        } else if rs[0] == re[0] {
            // Os dois para o mesmo lado: a volta passa por fora do mais avançado.
            let x = if rs[0] > 0.0 {
                s[0].max(e[0]) + TOCO
            } else {
                s[0].min(e[0]) - TOCO
            };
            vec![s, [x, s[1]], [x, e[1]], e]
        } else {
            // De costas: sai, atravessa entre os dois (ou por cima, na mesma altura) e entra.
            let (a, b) = (s[0] + rs[0] * TOCO, e[0] + re[0] * TOCO);
            let y = if (s[1] - e[1]).abs() < 2.0 * TOCO {
                s[1].min(e[1]) - 2.0 * TOCO
            } else {
                (s[1] + e[1]) / 2.0
            };
            vec![s, [a, s[1]], [a, y], [b, y], [b, e[1]], e]
        }
    } else if (e[0] - s[0]) * rs[0] > 0.0 && (s[1] - e[1]) * re[1] > 0.0 {
        vec![s, [e[0], s[1]], e]
    } else {
        let (x, y) = (s[0] + rs[0] * TOCO, e[1] + re[1] * TOCO);
        vec![s, [x, s[1]], [x, y], [e[0], y], e]
    };
    enxugar(caminho)
}

/// Tira os trechos de tamanho zero e junta os que seguem na mesma reta.
pub fn enxugar(pontos: Vec<Ponto>) -> Vec<Ponto> {
    let igual = |a: f64, b: f64| (a - b).abs() < 0.011;
    let mut saida: Vec<Ponto> = Vec::with_capacity(pontos.len());
    for p in pontos {
        if saida
            .last()
            .is_some_and(|u| igual(u[0], p[0]) && igual(u[1], p[1]))
        {
            continue;
        }
        while let [.., a, b] = saida[..] {
            if (igual(a[0], b[0]) && igual(b[0], p[0])) || (igual(a[1], b[1]) && igual(b[1], p[1]))
            {
                saida.pop();
            } else {
                break;
            }
        }
        saida.push(p);
    }
    saida
}

/// Quanto a ponta presa anda reto, no mínimo, antes de dobrar.
const MINIMO: f64 = 8.0;
/// A que distância das formas o desvio passa.
const MARGEM: f64 = 20.0;

/// A caixa de uma forma, alinhada aos eixos: esquerda, topo, direita e base.
pub type Caixa = [f64; 4];

/// A caixa que envolve a forma, girada ou não.
pub fn caixa(g: &Geometria) -> Caixa {
    let c = centro(g);
    let (x1, y1) = (g.x + g.largura, g.y + g.altura);
    [[g.x, g.y], [x1, g.y], [g.x, y1], [x1, y1]]
        .map(|p| girar(p, c, g.angulo))
        .iter()
        .fold(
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
}

/// O lado para o qual `p` está fora da caixa (ou na borda dela), se está.
pub fn lado_de(c: Caixa, p: Ponto) -> Option<Rumo> {
    [
        ([-1.0, 0.0], c[0] - p[0]),
        ([1.0, 0.0], p[0] - c[2]),
        ([0.0, -1.0], c[1] - p[1]),
        ([0.0, 1.0], p[1] - c[3]),
    ]
    .into_iter()
    .filter(|&(_, fora)| fora > -0.02)
    .max_by(|a, b| a.1.total_cmp(&b.1))
    .map(|(lado, _)| lado)
}

/// O trecho reto de `a` a `b` passa por dentro da caixa encolhida de `folga` (negativa: crescida).
fn cruza(c: Caixa, a: Ponto, b: Ponto, folga: f64) -> bool {
    a[0].max(b[0]) > c[0] + folga
        && a[0].min(b[0]) < c[2] - folga
        && a[1].max(b[1]) > c[1] + folga
        && a[1].min(b[1]) < c[3] - folga
}

/// O trecho de `a` a `b` corre mais na horizontal que na vertical.
pub fn deitado(a: Ponto, b: Ponto) -> bool {
    (b[1] - a[1]).abs() < (b[0] - a[0]).abs()
}

/// As duas pontas de uma seta de cotovelo: onde estão, para onde saem e, se presas, a caixa da
/// forma.
pub struct Cotovelo {
    pub inicio: Ponto,
    pub saida: Rumo,
    pub de: Option<Caixa>,
    pub fim: Ponto,
    pub chegada: Rumo,
    pub ate: Option<Caixa>,
}

impl Cotovelo {
    fn caixas(&self) -> Vec<Caixa> {
        [self.de, self.ate].into_iter().flatten().collect()
    }
}

/// Só trechos retos; cada ponta presa sai da forma pelo lado de fora, com pelo menos `MINIMO`; e
/// nenhum trecho atravessa as duas formas presas.
fn serve(c: &Cotovelo, p: &[Ponto]) -> bool {
    let n = p.len();
    if n < 2 {
        return false;
    }
    let reto = |a: Ponto, b: Ponto| (a[0] - b[0]).abs() < 0.02 || (a[1] - b[1]).abs() < 0.02;
    let sai = |ponta: Ponto, vizinho: Ponto, r: Rumo| {
        let (dx, dy) = (vizinho[0] - ponta[0], vizinho[1] - ponta[1]);
        dx * r[0] + dy * r[1] >= MINIMO - 0.02 && (dx * r[1]).abs() + (dy * r[0]).abs() < 0.02
    };
    p.windows(2).all(|s| reto(s[0], s[1]))
        && c.de.is_none_or(|_| sai(p[0], p[1], c.saida))
        && c.ate.is_none_or(|_| sai(p[n - 1], p[n - 2], c.chegada))
        // O trecho da ponta só não é cobrado da própria forma: num losango ela fica dentro da
        // caixa.
        && p.windows(2).enumerate().all(|(i, s)| {
            !c.de.is_some_and(|f| i > 0 && cruza(f, s[0], s[1], 0.5))
                && !c.ate.is_some_and(|f| i + 2 < n && cruza(f, s[0], s[1], 0.5))
        })
}

fn custo(p: &[Ponto]) -> f64 {
    let comprimento: f64 = p
        .windows(2)
        .map(|s| (s[1][0] - s[0][0]).abs() + (s[1][1] - s[0][1]).abs())
        .sum();
    comprimento + p.len() as f64
}

/// Quanto andar reto de `p`, no rumo `r`, antes de poder dobrar: o bastante para sair da própria
/// forma, sem entrar na outra.
fn toco(p: Ponto, r: Rumo, propria: Option<Caixa>, outra: Option<Caixa>) -> f64 {
    let mut d = TOCO;
    if let Some(c) = propria {
        let borda = if r[0] > 0.0 {
            c[2] - p[0]
        } else if r[0] < 0.0 {
            p[0] - c[0]
        } else if r[1] > 0.0 {
            c[3] - p[1]
        } else {
            p[1] - c[1]
        };
        d = d.max(borda + MARGEM);
    }
    if let Some(c) = outra
        && cruza(c, p, [p[0] + r[0] * d, p[1] + r[1] * d], -1.0)
    {
        let perto = if r[0] > 0.0 {
            c[0] - p[0]
        } else if r[0] < 0.0 {
            p[0] - c[2]
        } else if r[1] > 0.0 {
            c[1] - p[1]
        } else {
            p[1] - c[3]
        };
        d = (perto / 2.0).max(1.0);
    }
    d
}

/// Os quatro rumos: direita, baixo, esquerda e cima. O contrário de `n` é `(n + 2) % 4`.
const RUMOS: [Rumo; 4] = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]];

fn numero(r: Rumo) -> usize {
    RUMOS
        .iter()
        .position(|&d| d[0] * r[0] + d[1] * r[1] > 0.5)
        .unwrap_or(0)
}

/// O caminho mais curto, só em trechos retos, de `a` (vindo no rumo `vindo`) até `b` (para seguir
/// no rumo `indo`), sem voltar sobre si e sem entrar nas caixas. Cada dobra custa 1.
fn contornar(a: Ponto, vindo: Rumo, b: Ponto, indo: Rumo, caixas: &[Caixa]) -> Option<Vec<Ponto>> {
    // A grade: as pontas, o meio entre elas, o contorno das formas e o vão entre elas.
    let linhas = |eixo: usize| {
        let mut v = vec![a[eixo], b[eixo], (a[eixo] + b[eixo]) / 2.0];
        for c in caixas {
            v.push(c[eixo] - MARGEM);
            v.push(c[eixo + 2] + MARGEM);
        }
        if let [um, outro] = caixas {
            v.push((um[eixo + 2] + outro[eixo]) / 2.0);
            v.push((outro[eixo + 2] + um[eixo]) / 2.0);
        }
        v.sort_by(f64::total_cmp);
        v.dedup();
        v
    };
    let (xs, ys) = (linhas(0), linhas(1));
    let largura = xs.len();
    let no = |p: Ponto| {
        let x = xs.iter().position(|&x| x == p[0])?;
        let y = ys.iter().position(|&y| y == p[1])?;
        Some(y * largura + x)
    };
    let ponto = |n: usize| [xs[n % largura], ys[n / largura]];
    let (partida, alvo) = (no(a)?, no(b)?);
    let total = largura * ys.len() * 4;
    let mut distancia = vec![f64::INFINITY; total];
    let mut antes = vec![usize::MAX; total];
    let mut visto = vec![false; total];
    distancia[partida * 4 + numero(vindo)] = 0.0;
    // A grade tem poucas dezenas de nós: procurar o mais próximo em fila simples basta.
    while let Some(estado) = (0..total)
        .filter(|&e| !visto[e] && distancia[e].is_finite())
        .min_by(|&i, &j| distancia[i].total_cmp(&distancia[j]))
    {
        visto[estado] = true;
        let (n, d) = (estado / 4, estado % 4);
        let (x, y) = (n % largura, n / largura);
        for novo in (0..4).filter(|&novo| novo != (d + 2) % 4) {
            let vizinho = match novo {
                0 if x + 1 < largura => n + 1,
                1 if y + 1 < ys.len() => n + largura,
                2 if x > 0 => n - 1,
                3 if y > 0 => n - largura,
                _ => continue,
            };
            let (p, q) = (ponto(n), ponto(vizinho));
            if caixas.iter().any(|&c| cruza(c, p, q, -1.0)) {
                continue;
            }
            let passo = (q[0] - p[0]).abs() + (q[1] - p[1]).abs();
            let chega = distancia[estado] + passo + if novo == d { 0.0 } else { 1.0 };
            let seguinte = vizinho * 4 + novo;
            if chega < distancia[seguinte] {
                distancia[seguinte] = chega;
                antes[seguinte] = estado;
            }
        }
    }
    let saindo = numero(indo);
    let com_dobra = |d: usize| distancia[alvo * 4 + d] + if d == saindo { 0.0 } else { 1.0 };
    let melhor = (0..4)
        .filter(|&d| d != (saindo + 2) % 4 && distancia[alvo * 4 + d].is_finite())
        .min_by(|&i, &j| com_dobra(i).total_cmp(&com_dobra(j)))?;
    let mut estado = alvo * 4 + melhor;
    let mut caminho = vec![ponto(alvo)];
    while antes[estado] != usize::MAX {
        estado = antes[estado];
        caminho.push(ponto(estado / 4));
    }
    caminho.reverse();
    Some(caminho)
}

/// O fim do toco de cada ponta.
fn tocos(c: &Cotovelo) -> (Ponto, Ponto) {
    let anda = |p: Ponto, r: Rumo, d: f64| [p[0] + r[0] * d, p[1] + r[1] * d];
    (
        anda(c.inicio, c.saida, toco(c.inicio, c.saida, c.de, c.ate)),
        anda(c.fim, c.chegada, toco(c.fim, c.chegada, c.ate, c.de)),
    )
}

/// O caminho sem trechos fixados: o de `rota`, ou o desvio mais curto quando ele atravessa uma
/// das formas presas ou dá uma volta maior que a preciso.
pub fn rota_livre(c: &Cotovelo) -> Vec<Ponto> {
    let direta = rota(c.inicio, c.saida, c.fim, c.chegada);
    let (a, b) = tocos(c);
    let entrando = [-c.chegada[0], -c.chegada[1]];
    let desvio = contornar(a, c.saida, b, entrando, &c.caixas()).map(|meio| {
        let mut p = vec![c.inicio];
        p.extend(meio);
        p.push(c.fim);
        enxugar(p)
    });
    match desvio {
        Some(d) if serve(c, &d) && (!serve(c, &direta) || custo(&d) + 0.5 < custo(&direta)) => d,
        _ => direta,
    }
}

/// Um trecho fixado pela pessoa, do começo ao fim na ordem do caminho.
pub type Trecho = (Ponto, Ponto);

/// O número (o do ponto em que acaba) do trecho de `pontos` que é o `trecho`: deitado ou em pé
/// como ele, na mesma reta e passando pelo mesmo pedaço.
fn onde(pontos: &[Ponto], (a, b): Trecho) -> Option<usize> {
    let lado = deitado(a, b);
    let (fixo, corre) = (usize::from(lado), usize::from(!lado));
    let (menor, maior) = (a[corre].min(b[corre]), a[corre].max(b[corre]));
    (1..pontos.len()).find(|&j| {
        let (c, d) = (pontos[j - 1], pontos[j]);
        deitado(c, d) == lado
            && (d[fixo] - a[fixo]).abs() < 0.02
            && c[corre].min(d[corre]) < maior
            && c[corre].max(d[corre]) > menor
    })
}

/// Onde os `fixos` ficaram em `pontos`. O primeiro e o último trecho nunca são fixos.
fn achar_fixos(pontos: &[Ponto], fixos: &[Trecho]) -> Vec<usize> {
    let ultimo = pontos.len().saturating_sub(1);
    fixos
        .iter()
        .filter_map(|&trecho| onde(pontos, trecho))
        .filter(|&i| i >= 2 && i < ultimo)
        .collect()
}

/// `p` levado, na reta de um trecho que anda no rumo `r`, para antes da caixa.
fn recuar(p: Ponto, r: Rumo, c: Option<Caixa>) -> Ponto {
    let Some(c) = c else {
        return p;
    };
    if r[0] > 0.0 {
        [p[0].min(c[0] - MARGEM), p[1]]
    } else if r[0] < 0.0 {
        [p[0].max(c[2] + MARGEM), p[1]]
    } else if r[1] > 0.0 {
        [p[0], p[1].min(c[1] - MARGEM)]
    } else {
        [p[0], p[1].max(c[3] + MARGEM)]
    }
}

/// Refaz as pontas de `pontos` em volta dos trechos `fixos` (já na ordem do caminho). `None` se
/// não há como mantê-los e ainda sair e chegar por fora.
fn encaixar(c: &Cotovelo, pontos: &[Ponto], fixos: &[Trecho]) -> Option<Vec<Ponto>> {
    let de = onde(pontos, *fixos.first()?)?;
    let ate = onde(pontos, *fixos.last()?)?;
    if de > ate {
        return None;
    }
    let miolo = &pontos[de - 1..=ate];
    let k = miolo.len();
    let (a, b) = tocos(c);
    let caixas = c.caixas();
    let primeiro = rumo([miolo[1][0] - miolo[0][0], miolo[1][1] - miolo[0][1]]);
    let ultimo = rumo([
        miolo[k - 1][0] - miolo[k - 2][0],
        miolo[k - 1][1] - miolo[k - 2][1],
    ]);
    // Cada ponta como está, ou refeita até o trecho fixado (esticado para fora da forma, se
    // preciso).
    let mut comecos = vec![pontos[..de].to_vec()];
    for alvo in [miolo[0], recuar(miolo[0], primeiro, c.de)] {
        if let Some(meio) = contornar(a, c.saida, alvo, primeiro, &caixas) {
            comecos.push(std::iter::once(c.inicio).chain(meio).collect());
        }
    }
    let mut finais = vec![pontos[ate + 1..].to_vec()];
    let volta = [-ultimo[0], -ultimo[1]];
    for alvo in [miolo[k - 1], recuar(miolo[k - 1], volta, c.ate)] {
        let entrando = [-c.chegada[0], -c.chegada[1]];
        if let Some(meio) = contornar(alvo, ultimo, b, entrando, &caixas) {
            finais.push(meio.into_iter().chain([c.fim]).collect());
        }
    }
    for (i, comeco) in comecos.iter().enumerate() {
        for (j, final_) in finais.iter().enumerate() {
            let mut p = comeco.clone();
            // Uma ponta refeita já traz o ponto em que encontra o miolo.
            let de_dentro = usize::from(i > 0);
            let ate_dentro = k - usize::from(j > 0);
            p.extend_from_slice(&miolo[de_dentro..ate_dentro]);
            p.extend_from_slice(final_);
            let p = sem_voltas(enxugar(p));
            if serve(c, &p) && achar_fixos(&p, fixos).len() == fixos.len() {
                return Some(p);
            }
        }
    }
    None
}

/// O caminho de uma seta com trechos fixados, a partir do `proposto` (as pontas já no lugar).
/// Devolve os pontos e quais trechos continuam fixos: os que impediriam uma ponta de sair ou
/// chegar por fora são soltos.
pub fn ajeitar(
    c: &Cotovelo,
    proposto: Vec<Ponto>,
    mut fixos: Vec<Trecho>,
) -> (Vec<Ponto>, Vec<usize>) {
    let proposto = sem_voltas(enxugar(proposto));
    if serve(c, &proposto) {
        let indices = achar_fixos(&proposto, &fixos);
        return (proposto, indices);
    }
    fixos.retain(|&t| onde(&proposto, t).is_some());
    fixos.sort_by_key(|&t| onde(&proposto, t));
    // O maior grupo de trechos seguidos que dá para manter.
    for tamanho in (1..=fixos.len()).rev() {
        for grupo in fixos.windows(tamanho) {
            if let Some(p) = encaixar(c, &proposto, grupo) {
                let indices = achar_fixos(&p, &fixos);
                return (p, indices);
            }
        }
    }
    (rota_livre(c), Vec::new())
}

/// Onde o trecho de `c` a `d` torna a tocar o de `a` a `b`: a ponta de um no outro, ou um pedaço
/// em comum. Dois trechos que só se cruzam não contam.
fn toque(a: Ponto, b: Ponto, c: Ponto, d: Ponto) -> Option<Ponto> {
    let menor = |k: usize| a[k].min(b[k]).max(c[k].min(d[k]));
    let maior = |k: usize| a[k].max(b[k]).min(c[k].max(d[k]));
    if (0..2).any(|k| menor(k) > maior(k) + 0.011) {
        return None;
    }
    // O ponto em comum mais perto de `a`.
    let x = [0, 1].map(|k| a[k].clamp(menor(k), maior(k).max(menor(k))));
    let pedaco = (0..2).any(|k| maior(k) - menor(k) > 0.011);
    let ponta = [a, b, c, d]
        .iter()
        .any(|q| (q[0] - x[0]).abs() < 0.011 && (q[1] - x[1]).abs() < 0.011);
    (pedaco || ponta).then_some(x)
}

/// Tira as voltas do caminho sobre si: um trecho que torna a tocar um anterior (no mesmo ponto ou
/// correndo por cima) corta o que há entre os dois.
pub fn sem_voltas(mut pontos: Vec<Ponto>) -> Vec<Ponto> {
    loop {
        let trechos = pontos.len().saturating_sub(1);
        let volta = (0..trechos).find_map(|i| {
            (i + 2..trechos).rev().find_map(|j| {
                toque(pontos[i], pontos[i + 1], pontos[j], pontos[j + 1]).map(|x| (i, j, x))
            })
        });
        let Some((i, j, x)) = volta else {
            return pontos;
        };
        // Cada volta tirada deixa o caminho mais curto em pontos.
        let mut nova = pontos[..=i].to_vec();
        nova.push(x);
        nova.extend_from_slice(&pontos[j + 1..]);
        pontos = enxugar(nova);
    }
}

/// O meio do caminho, onde vai o rótulo de uma linha ou seta.
pub fn meio(pontos: &[Ponto]) -> Option<Ponto> {
    let n = pontos.len();
    if n == 0 {
        return None;
    }
    if n % 2 == 1 {
        return Some(pontos[n / 2]);
    }
    let (a, b) = (pontos[n / 2 - 1], pontos[n / 2]);
    Some([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn forma(tipo: &str) -> Geometria {
        let bruto = json!({"type": tipo, "x": 40, "y": 60, "width": 220, "height": 90});
        Geometria::de_bruto(bruto.as_object().expect("objeto"))
    }

    #[test]
    fn a_ponta_encosta_na_folga_de_cada_forma() {
        let longe = [520.0, 105.0];
        for tipo in ["rectangle", "ellipse"] {
            let p = entrada(&forma(tipo), longe, [150.0, 105.0], 4.0).expect("encosta");
            assert!((p[0] - 264.0).abs() < 1e-9, "{tipo}: {p:?}");
            assert!((p[1] - 105.0).abs() < 1e-9, "{tipo}: {p:?}");
        }
        let p = entrada(&forma("diamond"), longe, [150.0, 105.0], 4.0).expect("encosta");
        assert!(p[0] > 260.0 && p[0] < 272.0, "{p:?}");
        // De dentro da forma não há por onde entrar.
        assert_eq!(
            entrada(&forma("rectangle"), [150.0, 105.0], [200.0, 105.0], 4.0),
            None
        );
    }

    /// Cada trecho é reto, a saída e a chegada respeitam os rumos.
    fn conferir_rota(s: Ponto, rs: Rumo, e: Ponto, re: Rumo) -> Vec<Ponto> {
        let caminho = rota(s, rs, e, re);
        assert_eq!((caminho[0], *caminho.last().expect("fim")), (s, e));
        for par in caminho.windows(2) {
            let (dx, dy) = (par[1][0] - par[0][0], par[1][1] - par[0][1]);
            assert!(dx.abs() < 0.02 || dy.abs() < 0.02, "{caminho:?}");
        }
        let n = caminho.len();
        let para_fora = |a: Ponto, b: Ponto, r: Rumo| (b[0] - a[0]) * r[0] + (b[1] - a[1]) * r[1];
        assert!(para_fora(s, caminho[1], rs) > 0.0, "{caminho:?}");
        assert!(para_fora(e, caminho[n - 2], re) > 0.0, "{caminho:?}");
        caminho
    }

    #[test]
    fn a_rota_de_cotovelo_e_reta_e_respeita_os_lados() {
        let (direita, esquerda, cima, baixo) = ([1.0, 0.0], [-1.0, 0.0], [0.0, -1.0], [0.0, 1.0]);
        let z = conferir_rota([0.0, 0.0], direita, [200.0, 80.0], esquerda);
        assert_eq!(z.len(), 4);
        assert_eq!(
            conferir_rota([0.0, 0.0], direita, [200.0, 0.0], esquerda).len(),
            2
        );
        assert_eq!(
            conferir_rota([0.0, 0.0], direita, [200.0, 90.0], cima).len(),
            3
        );
        assert_eq!(
            conferir_rota([0.0, 0.0], baixo, [200.0, 90.0], esquerda).len(),
            3
        );
        conferir_rota([0.0, 0.0], direita, [200.0, 90.0], direita);
        conferir_rota([0.0, 0.0], esquerda, [200.0, 90.0], direita);
        conferir_rota([0.0, 0.0], direita, [-200.0, 90.0], esquerda);
        conferir_rota([0.0, 0.0], baixo, [200.0, -90.0], cima);
        conferir_rota([0.0, 0.0], direita, [-200.0, -90.0], baixo);
        conferir_rota([0.0, 0.0], cima, [10.0, 90.0], baixo);
    }

    #[test]
    fn a_ancora_de_cotovelo_fica_no_lado_que_o_fixed_point_diz() {
        let caixa = forma("rectangle");
        let ligacao = |fixo| Ligacao {
            elemento_id: "a".to_owned(),
            focus: None,
            gap: None,
            ponto_fixo: fixo,
            modo: None,
            bruto: Default::default(),
        };
        let perto = |p: Ponto, x: f64, y: f64| (p[0] - x).hypot(p[1] - y) < 1e-6;
        let (p, r) = ancora(&caixa, &ligacao(Some((1.0, 0.25))), [0.0, 0.0], 4.0);
        assert!(perto(p, 264.0, 82.5) && r == [1.0, 0.0], "{p:?} {r:?}");
        // No meio da forma, vale o lado que olha para a outra ponta.
        let meio_da_forma = ligacao(Some((0.5001, 0.5001)));
        let (p, r) = ancora(&caixa, &meio_da_forma, [150.0, 600.0], 4.0);
        assert!(perto(p, 150.0, 154.0) && r == [0.0, 1.0], "{p:?} {r:?}");
    }

    #[test]
    fn o_desvio_nao_atravessa_as_formas_presas_nem_volta_para_dentro() {
        // Lado a lado na mesma altura, saindo de costas uma para a outra.
        let de = [0.0, 0.0, 100.0, 60.0];
        let ate = [300.0, 0.0, 400.0, 200.0];
        let c = Cotovelo {
            inicio: [-4.0, 30.0],
            saida: [-1.0, 0.0],
            de: Some(de),
            fim: [404.0, 30.0],
            chegada: [1.0, 0.0],
            ate: Some(ate),
        };
        let p = rota_livre(&c);
        assert!(serve(&c, &p), "{p:?}");
        assert!(
            p.windows(2)
                .all(|s| !cruza(de, s[0], s[1], 0.5) && !cruza(ate, s[0], s[1], 0.5)),
            "{p:?}"
        );
        // Um trecho fixado atravessando a forma é solto.
        let (p, fixos) = ajeitar(
            &c,
            vec![[-4.0, 30.0], [50.0, 30.0], [50.0, 100.0], [404.0, 100.0]],
            vec![([50.0, 30.0], [50.0, 100.0])],
        );
        assert!(serve(&c, &p) && fixos.is_empty(), "{p:?} {fixos:?}");
    }

    #[test]
    fn a_volta_sobre_si_sai_e_o_cruzamento_fica() {
        let volta = vec![
            [0.0, 0.0],
            [0.0, 40.0],
            [30.0, 40.0],
            [30.0, 20.0],
            [0.0, 20.0],
            [0.0, 60.0],
        ];
        assert_eq!(sem_voltas(volta), [[0.0, 0.0], [0.0, 60.0]]);
        let cruzado = vec![
            [0.0, 10.0],
            [40.0, 10.0],
            [40.0, 40.0],
            [20.0, 40.0],
            [20.0, 0.0],
        ];
        assert_eq!(sem_voltas(cruzado.clone()), cruzado);
    }

    #[test]
    fn a_ponta_de_forma_girada_chega_por_fora() {
        let bruto = json!({"type": "ellipse", "x": -660, "y": 400, "width": 240, "height": 210,
            "angle": 0.7});
        let elipse = Geometria::de_bruto(bruto.as_object().expect("objeto"));
        let ligacao = Ligacao {
            elemento_id: "b".to_owned(),
            focus: None,
            gap: None,
            ponto_fixo: Some((1.0, 0.5)),
            modo: None,
            bruto: Default::default(),
        };
        let (p, r) = ancora(&elipse, &ligacao, [0.0, 0.0], 4.0);
        // Saindo da ponta pelo rumo, nunca se entra na forma.
        let c = centro(&elipse);
        for passo in 0..300 {
            let q = [
                p[0] + r[0] * f64::from(passo),
                p[1] + r[1] * f64::from(passo),
            ];
            let q = girar(q, c, -elipse.angulo);
            let (x, y) = ((q[0] - c[0]) / 120.0, (q[1] - c[1]) / 105.0);
            assert!(x * x + y * y > 1.0, "{p:?} {r:?} {passo}");
        }
    }

    #[test]
    fn o_meio_do_caminho() {
        assert_eq!(meio(&[[0.0, 0.0], [10.0, 4.0]]), Some([5.0, 2.0]));
        assert_eq!(
            meio(&[[0.0, 0.0], [3.0, 3.0], [9.0, 0.0]]),
            Some([3.0, 3.0])
        );
        assert_eq!(meio(&[]), None);
    }
}
