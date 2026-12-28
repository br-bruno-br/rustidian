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
    // No contorno de verdade (o losango e a elipse não vão até o canto da caixa).
    let longe = largura + altura + folga;
    let de = [ponto[0] + fora[0] * longe, ponto[1] + fora[1] * longe];
    let para = [ponto[0] - fora[0] * longe, ponto[1] - fora[1] * longe];
    let encosta = entrada(g, de, para, folga)
        .unwrap_or([ponto[0] + fora[0] * folga, ponto[1] + fora[1] * folga]);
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
    fn o_meio_do_caminho() {
        assert_eq!(meio(&[[0.0, 0.0], [10.0, 4.0]]), Some([5.0, 2.0]));
        assert_eq!(
            meio(&[[0.0, 0.0], [3.0, 3.0], [9.0, 0.0]]),
            Some([3.0, 3.0])
        );
        assert_eq!(meio(&[]), None);
    }
}
