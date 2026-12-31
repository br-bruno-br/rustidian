//! O arranjo "Por assunto" do grafo: acha os grupos de notas mais ligadas entre si, arruma cada
//! grupo por dentro e põe os grupos lado a lado, sem um cobrir o outro. Só contas, sem sorteio:
//! o mesmo cofre dá sempre o mesmo desenho.
use std::collections::{BTreeMap, HashMap};

/// Ângulo que espalha pontos em espiral sem formar raios.
const GOLDEN: f32 = 2.399_963_1;

type Point = [f32; 2];

#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    /// Distância entre notas vizinhas do mesmo grupo.
    pub spacing: f32,
    /// Espaço livre entre dois grupos.
    pub gap: f32,
    /// De 0 a 1: quanto uma ligação puxa.
    pub link: f32,
    /// De 0 a 1: quanto os grupos são puxados para o meio.
    pub center: f32,
}

/// O grupo de cada nó, numerado do maior para o menor; `None` para o nó sem ligação.
pub fn communities(count: usize, edges: &[(usize, usize)]) -> Vec<Option<usize>> {
    let mut weights = BTreeMap::<(usize, usize), f64>::new();
    for &(a, b) in edges {
        if a != b && a < count && b < count {
            *weights.entry((a.min(b), a.max(b))).or_default() += 1.0;
        }
    }
    let mut linked = vec![false; count];
    for &(a, b) in weights.keys() {
        linked[a] = true;
        linked[b] = true;
    }
    let mut group: Vec<usize> = (0..count).collect();
    let mut size = count;
    // Cada volta junta os nós em grupos e trata cada grupo como um nó só na volta seguinte.
    for _ in 0..12 {
        let (labels, groups) = local_moves(size, &weights);
        if groups == size {
            break;
        }
        for group in &mut group {
            *group = labels[*group];
        }
        let mut merged = BTreeMap::new();
        for (&(a, b), &weight) in &weights {
            let (a, b) = (labels[a], labels[b]);
            *merged.entry((a.min(b), a.max(b))).or_default() += weight;
        }
        weights = merged;
        size = groups;
    }
    let mut sizes = vec![0usize; size];
    for (node, &group) in group.iter().enumerate() {
        sizes[group] += usize::from(linked[node]);
    }
    let mut order: Vec<usize> = (0..size).filter(|&group| sizes[group] > 0).collect();
    order.sort_by_key(|&group| std::cmp::Reverse(sizes[group]));
    let mut rank = vec![0; size];
    for (position, &group) in order.iter().enumerate() {
        rank[group] = position;
    }
    group
        .into_iter()
        .zip(linked)
        .map(|(group, linked)| linked.then(|| rank[group]))
        .collect()
}

/// Passa cada nó para o grupo vizinho que mais aumenta a modularidade, até ninguém mudar.
fn local_moves(count: usize, weights: &BTreeMap<(usize, usize), f64>) -> (Vec<usize>, usize) {
    let mut near = vec![Vec::new(); count];
    let mut strength = vec![0.0; count];
    for (&(a, b), &weight) in weights {
        strength[a] += weight;
        strength[b] += weight;
        if a != b {
            near[a].push((b, weight));
            near[b].push((a, weight));
        }
    }
    let total: f64 = strength.iter().sum::<f64>().max(1.0);
    let mut group: Vec<usize> = (0..count).collect();
    let mut sum = strength.clone();
    let mut toward = vec![0.0; count];
    for _ in 0..24 {
        let mut moved = false;
        for node in 0..count {
            let own = group[node];
            for &(other, weight) in &near[node] {
                toward[group[other]] += weight;
            }
            sum[own] -= strength[node];
            let gain = |to: usize| toward[to] - sum[to] * strength[node] / total;
            let mut best = (own, gain(own));
            for &(other, _) in &near[node] {
                let candidate = gain(group[other]);
                if candidate > best.1 + 1e-9 {
                    best = (group[other], candidate);
                }
            }
            for &(other, _) in &near[node] {
                toward[group[other]] = 0.0;
            }
            sum[best.0] += strength[node];
            group[node] = best.0;
            moved |= best.0 != own;
        }
        if !moved {
            break;
        }
    }
    let mut names = HashMap::new();
    for group in &mut group {
        let next = names.len();
        *group = *names.entry(*group).or_insert(next);
    }
    let groups = names.len();
    (group, groups)
}

/// O tamanho do nó no desenho, em função das ligações: quem liga mais aparece mais.
pub fn node_size(degree: usize) -> f32 {
    (4.0 + 1.7 * (degree as f32).sqrt()).min(20.0)
}

/// A posição de cada nó.
pub fn arrange(
    count: usize,
    edges: &[(usize, usize)],
    groups: &[Option<usize>],
    tuning: Tuning,
) -> Vec<Point> {
    let spacing = tuning.spacing.max(1.0);
    let mut points = vec![[0.0; 2]; count];
    let mut degree = vec![0usize; count];
    for &(a, b) in edges {
        degree[a] += 1;
        degree[b] += 1;
    }
    let total = groups.iter().flatten().max().map_or(0, |last| last + 1);
    let mut members = vec![Vec::new(); total];
    let mut alone = Vec::new();
    for (node, group) in groups.iter().enumerate() {
        match group {
            Some(group) => members[*group].push(node),
            None => alone.push(node),
        }
    }
    let mut place = vec![0; count];
    for nodes in &mut members {
        // O mais ligado nasce no meio do grupo.
        nodes.sort_by_key(|&node| std::cmp::Reverse(degree[node]));
        for (position, &node) in nodes.iter().enumerate() {
            place[node] = position;
        }
    }
    let mut inside = vec![Vec::new(); total];
    let mut bridges = BTreeMap::<(usize, usize), f32>::new();
    for &(a, b) in edges {
        let (Some(from), Some(to)) = (groups[a], groups[b]) else {
            continue;
        };
        if from == to {
            if a != b {
                inside[from].push((place[a], place[b]));
            }
        } else {
            *bridges.entry((from.min(to), from.max(to))).or_default() += 1.0;
        }
    }
    let mut radius = Vec::with_capacity(total);
    for (nodes, links) in members.iter().zip(&inside) {
        let sizes: Vec<f32> = nodes.iter().map(|&node| node_size(degree[node])).collect();
        let local = relax(&sizes, links, spacing, tuning.link);
        let mut reach = 0.0_f32;
        for ((&node, point), size) in nodes.iter().zip(&local).zip(&sizes) {
            points[node] = *point;
            reach = reach.max(length(*point) + size);
        }
        radius.push(reach + spacing * 0.35);
    }
    // As notas sem ligação viram um último grupo, compacto, ao lado dos outros.
    let step = spacing * 0.8;
    if !alone.is_empty() {
        for (position, &node) in alone.iter().enumerate() {
            points[node] = spiral(position, step);
        }
        radius.push(step * ((alone.len() - 1) as f32).sqrt() + node_size(0));
        members.push(alone);
    }
    let centers = pack(&radius, &bridges, tuning);
    turn(&mut points, edges, groups, &centers);
    for (nodes, center) in members.iter().zip(&centers) {
        for &node in nodes {
            points[node] = add(points[node], *center);
        }
    }
    points
}

fn spiral(position: usize, step: f32) -> Point {
    let angle = position as f32 * GOLDEN;
    let radius = step * (position as f32).sqrt();
    [angle.cos() * radius, angle.sin() * radius]
}

fn length(point: Point) -> f32 {
    point[0].hypot(point[1])
}

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1]]
}

/// De `b` para `a`: direção e distância. Dois pontos iguais ganham uma direção fixa.
fn apart(a: Point, b: Point, seed: usize) -> (Point, f32) {
    let delta = [a[0] - b[0], a[1] - b[1]];
    let distance = length(delta);
    if distance > 1e-3 {
        ([delta[0] / distance, delta[1] / distance], distance)
    } else {
        let angle = seed as f32 * GOLDEN;
        ([angle.cos(), angle.sin()], 1e-3)
    }
}

/// Os pontos por quadrado do plano, para comparar só quem está perto.
struct Grid {
    cell: f32,
    cells: HashMap<(i32, i32), Vec<usize>>,
}

impl Grid {
    fn new(points: &[Point], cell: f32) -> Self {
        let mut cells = HashMap::<_, Vec<usize>>::new();
        for (index, point) in points.iter().enumerate() {
            cells
                .entry(Self::key(*point, cell))
                .or_default()
                .push(index);
        }
        Self { cell, cells }
    }

    fn key(point: Point, cell: f32) -> (i32, i32) {
        (
            (point[0] / cell).floor() as i32,
            (point[1] / cell).floor() as i32,
        )
    }

    fn near(&self, point: Point) -> impl Iterator<Item = usize> + '_ {
        let (x, y) = Self::key(point, self.cell);
        (-1..=1)
            .flat_map(move |dy| (-1..=1).map(move |dx| (x + dx, y + dy)))
            .filter_map(|key| self.cells.get(&key))
            .flatten()
            .copied()
    }
}

/// Arruma um grupo por dentro: todos se empurram, as ligações puxam, e no fim ninguém se cobre.
fn relax(sizes: &[f32], links: &[(usize, usize)], spacing: f32, link: f32) -> Vec<Point> {
    let count = sizes.len();
    let mut points: Vec<Point> = (0..count).map(|index| spiral(index, spacing)).collect();
    let rounds = match count {
        0..=1 => 0,
        2..=300 => 160,
        301..=2000 => 80,
        2001..=10_000 => 40,
        _ => 16,
    };
    let pull = 0.15 + 0.85 * link;
    let mut push = vec![[0.0; 2]; count];
    for round in 0..rounds {
        let grid = Grid::new(&points, spacing * 3.0);
        for (index, push) in push.iter_mut().enumerate() {
            let point = points[index];
            *push = [-point[0] * 0.04, -point[1] * 0.04];
            for other in grid.near(point).filter(|&other| other != index).take(120) {
                let (direction, distance) = apart(point, points[other], index);
                let force = (spacing * spacing / distance).min(spacing * 4.0);
                push[0] += direction[0] * force;
                push[1] += direction[1] * force;
            }
        }
        for &(a, b) in links {
            let (direction, distance) = apart(points[a], points[b], a);
            let force = distance * distance / spacing * pull;
            for axis in 0..2 {
                push[a][axis] -= direction[axis] * force;
                push[b][axis] += direction[axis] * force;
            }
        }
        let heat = spacing * (0.6 * (1.0 - round as f32 / rounds as f32) + 0.02);
        for (point, push) in points.iter_mut().zip(&push) {
            let size = length(*push).max(1e-6);
            let step = size.min(heat) / size;
            *point = add(*point, [push[0] * step, push[1] * step]);
        }
    }
    let largest = sizes.iter().copied().fold(0.0, f32::max);
    let reach = spacing * 0.55 + 2.0 * largest;
    for _ in 0..if count > 2000 { 8 } else { 24 } {
        let grid = Grid::new(&points, reach);
        let mut touched = false;
        for index in 0..count {
            for other in grid.near(points[index]).filter(|&other| other > index) {
                let wanted = spacing * 0.55 + sizes[index] + sizes[other];
                let (direction, distance) = apart(points[index], points[other], index);
                if distance < wanted {
                    touched = true;
                    let half = (wanted - distance) * 0.5;
                    for axis in 0..2 {
                        points[index][axis] += direction[axis] * half;
                        points[other][axis] -= direction[axis] * half;
                    }
                }
            }
        }
        if !touched {
            break;
        }
    }
    let middle = points
        .iter()
        .fold([0.0; 2], |sum, point| add(sum, *point))
        .map(|sum| sum / count.max(1) as f32);
    for point in &mut points {
        *point = [point[0] - middle[0], point[1] - middle[1]];
    }
    points
}

/// Põe os grupos, como círculos, perto dos que têm ligação com eles e sem sobreposição.
fn pack(radius: &[f32], bridges: &BTreeMap<(usize, usize), f32>, tuning: Tuning) -> Vec<Point> {
    let count = radius.len();
    let gap = tuning.gap.max(0.0);
    let mut area = 0.0;
    let mut centers: Vec<Point> = radius
        .iter()
        .enumerate()
        .map(|(index, radius)| {
            let away = if index == 0 {
                0.0
            } else {
                f32::sqrt(area) * 1.3 + radius
            };
            area += (radius + gap * 0.5).powi(2);
            let angle = index as f32 * GOLDEN;
            [angle.cos() * away, angle.sin() * away]
        })
        .collect();
    let separate = |centers: &mut [Point]| {
        let mut touched = false;
        for a in 0..count {
            for b in a + 1..count {
                let wanted = radius[a] + radius[b] + gap;
                let delta = [centers[a][0] - centers[b][0], centers[a][1] - centers[b][1]];
                if delta[0].abs() >= wanted
                    || delta[1].abs() >= wanted
                    || length(delta) >= wanted - 0.01
                {
                    continue;
                }
                touched = true;
                let (direction, distance) = apart(centers[a], centers[b], a);
                // O maior quase não sai do lugar.
                let (heavy, light) = (radius[a].powi(2), radius[b].powi(2));
                let share = light / (heavy + light);
                for axis in 0..2 {
                    let move_by = direction[axis] * (wanted - distance);
                    centers[a][axis] += move_by * share;
                    centers[b][axis] -= move_by * (1.0 - share);
                }
            }
        }
        touched
    };
    let rounds = match count {
        0..=1 => 0,
        2..=200 => 240,
        201..=1000 => 60,
        1001..=3000 => 12,
        _ => 3,
    };
    for _ in 0..rounds {
        for (&(a, b), &weight) in bridges {
            let (direction, distance) = apart(centers[a], centers[b], a);
            let extra = distance - radius[a] - radius[b] - gap;
            let pull = extra * 0.12 * (0.2 + 0.8 * tuning.link) * weight / (weight + 3.0);
            let (heavy, light) = (radius[a].powi(2), radius[b].powi(2));
            let share = light / (heavy + light);
            for axis in 0..2 {
                centers[a][axis] -= direction[axis] * pull * share;
                centers[b][axis] += direction[axis] * pull * (1.0 - share);
            }
        }
        for center in &mut centers {
            *center = center.map(|value| value * (1.0 - 0.03 * tuning.center));
        }
        separate(&mut centers);
    }
    for _ in 0..match count {
        0..=1000 => 200,
        1001..=3000 => 20,
        _ => 4,
    } {
        if !separate(&mut centers) {
            break;
        }
    }
    centers
}

/// Gira cada grupo para as notas que ligam para fora olharem para o grupo vizinho.
fn turn(
    points: &mut [Point],
    edges: &[(usize, usize)],
    groups: &[Option<usize>],
    centers: &[Point],
) {
    let mut sums = vec![[0.0_f32; 2]; centers.len()];
    for &(a, b) in edges {
        for (from, to) in [(a, b), (b, a)] {
            if let (Some(own), Some(other)) = (groups[from], groups[to])
                && own != other
            {
                let point = points[from];
                let (toward, _) = apart(centers[other], centers[own], own);
                sums[own][0] += point[0] * toward[0] + point[1] * toward[1];
                sums[own][1] += point[0] * toward[1] - point[1] * toward[0];
            }
        }
    }
    for (point, group) in points.iter_mut().zip(groups) {
        if let Some(group) = group {
            let (sin, cos) = sums[*group][1].atan2(sums[*group][0]).sin_cos();
            *point = [
                point[0] * cos - point[1] * sin,
                point[0] * sin + point[1] * cos,
            ];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TUNING: Tuning = Tuning {
        spacing: 60.0,
        gap: 80.0,
        link: 1.0,
        center: 0.5,
    };

    /// Três rodas de 8 notas, com uma ponte entre a 1ª e a 2ª, e duas notas soltas.
    fn wheels() -> (usize, Vec<(usize, usize)>) {
        let mut edges = Vec::new();
        for wheel in 0..3 {
            let hub = wheel * 8;
            for leaf in 1..8 {
                edges.push((hub, hub + leaf));
                edges.push((hub + leaf, hub + leaf % 7 + 1));
            }
        }
        edges.push((3, 12));
        (26, edges)
    }

    #[test]
    fn cada_roda_vira_um_grupo_e_a_nota_solta_nao_tem_grupo() {
        let (count, edges) = wheels();
        let groups = communities(count, &edges);
        for wheel in 0..3 {
            let own = groups[wheel * 8];
            assert!(own.is_some());
            assert!((0..8).all(|leaf| groups[wheel * 8 + leaf] == own));
        }
        assert_ne!(groups[0], groups[8]);
        assert_ne!(groups[8], groups[16]);
        assert_eq!(&groups[24..], [None, None]);
        assert_eq!(communities(0, &[]), []);
        assert_eq!(communities(2, &[(0, 0), (1, 1)]), [None, None]);
    }

    #[test]
    fn grupos_nao_se_cobrem_e_o_desenho_e_sempre_o_mesmo() {
        let (count, edges) = wheels();
        let groups = communities(count, &edges);
        let points = arrange(count, &edges, &groups, TUNING);
        assert_eq!(points, arrange(count, &edges, &groups, TUNING));
        assert!(points.iter().flatten().all(|value| value.is_finite()));
        for a in 0..count {
            for b in a + 1..count {
                let distance = length([points[a][0] - points[b][0], points[a][1] - points[b][1]]);
                assert!(distance > 20.0, "{a} e {b} a {distance}");
                // As soltas (`None`) contam como um grupo só.
                if groups[a] != groups[b] {
                    assert!(distance > TUNING.gap, "grupos misturados: {a} e {b}");
                }
            }
        }
    }

    #[test]
    fn casos_sem_ligacao_e_com_um_no_so_tem_posicao_valida() {
        assert!(arrange(0, &[], &[], TUNING).is_empty());
        assert_eq!(arrange(1, &[], &[None], TUNING), [[0.0, 0.0]]);
        let points = arrange(40, &[], &[None; 40], TUNING);
        assert!(points.iter().flatten().all(|value| value.is_finite()));
        // Um laço na própria nota não conta como ligação.
        let groups = communities(3, &[(0, 0), (1, 2)]);
        assert_eq!(groups, [None, Some(0), Some(0)]);
        let points = arrange(3, &[(0, 0), (1, 2)], &groups, TUNING);
        assert!(points.iter().flatten().all(|value| value.is_finite()));
    }
}
