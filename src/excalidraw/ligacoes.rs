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
