//! Só a análise do Markdown de 104 KB, em laço: para o perfil mostrar onde vai o tempo.
//! O texto é o mesmo do `vault_benchmark`. Argumento opcional: quantas análises.
use rustidian::editor::Markdown;
use std::{hint::black_box, time::Instant};

fn main() {
    let source = "# Heading\n\n**Bold** text with [[Home]] and `code`.\n\n".repeat(2000);
    let rounds: u32 = std::env::args()
        .nth(1)
        .map_or(2000, |rounds| rounds.parse().expect("Pass how many parses"));
    let started = Instant::now();
    for _ in 0..rounds {
        black_box(Markdown::parse(black_box(&source)));
    }
    println!(
        "{} bytes, {rounds} análises, {} µs cada",
        source.len(),
        started.elapsed().as_micros() / u128::from(rounds)
    );
}
