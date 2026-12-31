//! Arrastar um nó leva junto os ligados a ele, como se as ligações fossem molas: quanto mais
//! longe na rede, menos se mexe. Só trabalha durante o arrasto e até as molas pararem.
use std::collections::{HashMap, VecDeque};

type Point = [f32; 2];

/// Até quantas ligações de distância um nó ainda acompanha.
const HOPS: usize = 4;
/// Quantos nós acompanham, no máximo: um cofre enorme não pode deixar o arrasto lento.
const LIMIT: usize = 1200;
const STEP: f32 = 1.0 / 120.0;
const SPRING: f32 = 95.0;
/// Puxa cada nó de volta ao lugar em que estava; é o que faz os distantes quase não saírem.
const HOME: f32 = 6.0;
const DAMPING: f32 = 8.0;
/// Abaixo desta velocidade (unidades por segundo) o nó conta como parado.
const CALM: f32 = 2.0;
const CALM_STEPS: usize = 12;

struct Spring {
    a: usize,
    b: usize,
    /// De `a` para `b` antes do arrasto: guardar a direção mantém a forma do grupo.
    rest: Point,
}

pub struct Follow {
    /// Índice do nó no grafo; o primeiro é o que está na mão.
    nodes: Vec<usize>,
    home: Vec<Point>,
    points: Vec<Point>,
    speed: Vec<Point>,
    degree: Vec<f32>,
    springs: Vec<Spring>,
    left: f32,
    calm: usize,
}

impl Follow {
    pub fn new(
        held: usize,
        edges: impl Iterator<Item = (usize, usize)>,
        position: impl Fn(usize) -> Point,
    ) -> Self {
        let edges: Vec<_> = edges.filter(|(a, b)| a != b).collect();
        let mut near = HashMap::<usize, Vec<usize>>::new();
        for &(a, b) in &edges {
            near.entry(a).or_default().push(b);
            near.entry(b).or_default().push(a);
        }
        let mut nodes = vec![held];
        let mut index = HashMap::from([(held, 0)]);
        let mut queue = VecDeque::from([(held, 0)]);
        while let Some((node, hops)) = queue.pop_front() {
            if hops == HOPS {
                continue;
            }
            for &other in near.get(&node).into_iter().flatten() {
                if nodes.len() < LIMIT && !index.contains_key(&other) {
                    index.insert(other, nodes.len());
                    nodes.push(other);
                    queue.push_back((other, hops + 1));
                }
            }
        }
        let home: Vec<Point> = nodes.iter().map(|&node| position(node)).collect();
        let mut degree = vec![0.0; nodes.len()];
        let mut springs = Vec::new();
        for (a, b) in edges {
            if let (Some(&a), Some(&b)) = (index.get(&a), index.get(&b)) {
                degree[a] += 1.0;
                degree[b] += 1.0;
                springs.push(Spring {
                    a,
                    b,
                    rest: [home[b][0] - home[a][0], home[b][1] - home[a][1]],
                });
            }
        }
        Self {
            points: home.clone(),
            speed: vec![[0.0; 2]; nodes.len()],
            home,
            nodes,
            degree,
            springs,
            left: 0.0,
            calm: 0,
        }
    }

    /// Põe o nó da mão em `at`.
    pub fn hold(&mut self, at: Point) {
        if self.points[0] != at {
            self.points[0] = at;
            self.calm = 0;
        }
    }

    /// Anda no tempo; `true` enquanto ainda há movimento.
    pub fn advance(&mut self, seconds: f32) -> bool {
        if seconds.is_finite() {
            self.left += seconds.clamp(0.0, 0.05);
        }
        while self.left >= STEP {
            self.left -= STEP;
            self.step();
        }
        self.calm < CALM_STEPS
    }

    fn step(&mut self) {
        let mut force = vec![[0.0; 2]; self.nodes.len()];
        for spring in &self.springs {
            let (a, b) = (self.points[spring.a], self.points[spring.b]);
            let stretch = [b[0] - a[0] - spring.rest[0], b[1] - a[1] - spring.rest[1]];
            force[spring.a] = [
                force[spring.a][0] + stretch[0],
                force[spring.a][1] + stretch[1],
            ];
            force[spring.b] = [
                force[spring.b][0] - stretch[0],
                force[spring.b][1] - stretch[1],
            ];
        }
        let mut fastest = 0.0_f32;
        // O primeiro está na mão: não obedece às molas.
        for (node, force) in force.iter().enumerate().skip(1) {
            let degree = self.degree[node].max(1.0);
            let home = self.home[node];
            let (point, speed) = (&mut self.points[node], &mut self.speed[node]);
            for (axis, force) in force.iter().enumerate() {
                // Pela média das molas: o nó com muitas ligações pesa mais e a conta não estoura.
                let pull = force / degree * SPRING
                    - (point[axis] - home[axis]) * HOME
                    - speed[axis] * DAMPING;
                speed[axis] += pull * STEP;
                point[axis] += speed[axis] * STEP;
                fastest = fastest.max(speed[axis].abs());
            }
        }
        self.calm = if fastest < CALM { self.calm + 1 } else { 0 };
    }

    /// Cada nó, onde está e se saiu do lugar de antes do arrasto.
    pub fn positions(&self) -> impl Iterator<Item = (usize, Point, bool)> + '_ {
        self.nodes
            .iter()
            .zip(self.points.iter().zip(&self.home))
            .map(|(&node, (&point, home))| {
                let moved = (point[0] - home[0]).hypot(point[1] - home[1]) > 0.5;
                (node, point, moved)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(follow: &Follow, node: usize) -> f32 {
        let slot = follow.nodes.iter().position(|&own| own == node).unwrap();
        follow.points[slot][0] - follow.home[slot][0]
    }

    fn settle(follow: &mut Follow) {
        for _ in 0..600 {
            if !follow.advance(1.0 / 60.0) {
                return;
            }
        }
        panic!("as molas não pararam em 10 s");
    }

    #[test]
    fn os_vizinhos_acompanham_e_quem_esta_longe_mexe_menos() {
        // 0 - 1 - 2 - 3, e o 9 sem ligação.
        let edges = [(0, 1), (1, 2), (2, 3)];
        let mut follow = Follow::new(0, edges.into_iter(), |node| [node as f32 * 100.0, 0.0]);
        assert_eq!(follow.nodes, [0, 1, 2, 3]);
        follow.hold([300.0, 0.0]);
        assert!(
            follow.advance(1.0 / 60.0),
            "anda aos poucos, não de um salto"
        );
        assert!(moved(&follow, 1) < 100.0);
        settle(&mut follow);
        assert_eq!(
            follow.points[0],
            [300.0, 0.0],
            "o da mão fica onde foi posto"
        );
        let (one, two, three) = (moved(&follow, 1), moved(&follow, 2), moved(&follow, 3));
        assert!(one > 180.0 && one < 300.0, "{one}");
        assert!(
            one > two && two > three && three > 0.0,
            "{one} {two} {three}"
        );
    }

    #[test]
    fn a_folha_nao_arrasta_o_centro_e_o_centro_leva_as_folhas_na_mesma_forma() {
        let star = || (1..=1500).map(|leaf| (0, leaf));
        let place = |node: usize| [(node % 40) as f32 * 30.0, (node / 40) as f32 * 30.0];
        let mut leaf = Follow::new(7, star(), place);
        leaf.hold([5000.0, 0.0]);
        settle(&mut leaf);
        assert!(moved(&leaf, 0).abs() < 100.0, "{}", moved(&leaf, 0));
        let mut hub = Follow::new(0, star(), place);
        assert_eq!(hub.nodes.len(), LIMIT);
        hub.hold([400.0, 0.0]);
        settle(&mut hub);
        for node in 1..LIMIT {
            assert!((moved(&hub, node) - moved(&hub, 1)).abs() < 1.0);
        }
        assert!(moved(&hub, 1) > 340.0);
    }

    #[test]
    fn sem_vizinho_ou_com_tempo_invalido_nao_ha_o_que_animar() {
        let mut follow = Follow::new(5, [(5, 5)].into_iter(), |_| [0.0; 2]);
        follow.hold([10.0, 10.0]);
        settle(&mut follow);
        assert_eq!(
            follow.positions().collect::<Vec<_>>(),
            [(5, [10.0, 10.0], true)]
        );
        follow.advance(f32::NAN);
        assert_eq!(follow.points[0], [10.0, 10.0]);
    }
}
