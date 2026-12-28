//! Verificador: a primeira busca (caches vazios) e as seguintes. Só a API que os dois lados têm.
use rustidian::vault::Vault;
use std::{path::Path, time::Instant};

fn residente_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|linha| linha.strip_prefix("VmRSS:"))
        .and_then(|valor| valor.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

fn main() {
    let raiz = std::env::args().nth(1).expect("cofre");
    let cofre = Vault::open(Path::new(&raiz)).unwrap();
    let antes = residente_kb();
    let mut linha = format!("rss_aberto_kb={antes}");
    for consulta in [
        "absent_query_zzzz",
        "absent_query_zzzz",
        "connected",
        "note 04999",
        "path:sub",
    ] {
        let inicio = Instant::now();
        let achadas = std::hint::black_box(cofre.query(consulta).unwrap()).len();
        linha += &format!(" [{consulta}]={}us/{achadas}", inicio.elapsed().as_micros());
    }
    println!("{linha} rss_buscado_kb={}", residente_kb());
}
