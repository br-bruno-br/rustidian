//! Só mede. Harness para o RustSidian (siddarth1872004/RustSidian, MIT OR Apache-2.0): o
//! `medicoes.yml` copia este arquivo para `crates/app/examples/` do clone deles, só no CI, e chama a
//! API pública de lá. Nada daqui entra no nosso app e nada do app deles é copiado para cá.
//!
//! Mesma receita e mesmo formato de saída de `examples/vault_benchmark.rs`.

use search_core::{Corpus, Query, RankWeights, Sort};
use std::{path::Path, time::Instant};
use vault_core::VaultStore;

fn main() {
    let root = std::env::args()
        .nth(1)
        .expect("Pass a disposable benchmark vault");
    let root = Path::new(&root);
    let mut samples = Vec::new();
    for _ in 0..5 {
        let started = Instant::now();
        let (store, stats) = VaultStore::open(root).unwrap();
        let index_us = started.elapsed().as_micros();
        // O índice persistido deles nunca é salvo aqui: é a abertura que lê e analisa tudo,
        // como a dos outros lados.
        assert!(!stats.cache_loaded && stats.parsed == stats.notes);
        let mut corpus = None;
        let mut searches = Vec::new();
        for query in ["connected", "note 04999", "你好", "absent_query_zzzz"] {
            let started = Instant::now();
            // Como no app deles: o corpus é montado na primeira busca e reaproveitado.
            let corpus = corpus.get_or_insert_with(|| Corpus::build(&store.index, root));
            let parsed = Query::parse(query).unwrap();
            // Sem limite de resultados: os outros lados devolvem todos.
            let hits = std::hint::black_box(corpus.search(
                &store.index,
                root,
                &parsed,
                Sort::Relevance,
                RankWeights::default(),
                usize::MAX,
            ))
            .len();
            searches.push(serde_json::json!({"query": query, "hits": hits, "us": started.elapsed().as_micros()}));
        }
        let source = "# Heading\n\n**Bold** text with [[Home]] and `code`.\n\n".repeat(2000);
        let started = Instant::now();
        let blocks = std::hint::black_box(md_engine::parse(&source)).blocks.len();
        samples.push(serde_json::json!({"notes": stats.notes, "index_us": index_us, "searches": searches, "parse_bytes": source.len(), "parse_us": started.elapsed().as_micros(), "blocks": blocks}));
    }
    println!("{}", serde_json::to_string_pretty(&samples).unwrap());
}
