//! Só mede. Harness para o RustSidian (siddarth1872004/RustSidian, MIT OR Apache-2.0): o
//! `medicoes.yml` copia este arquivo para `crates/app/examples/` do clone deles, só no CI, e chama a
//! API pública de lá. Nada daqui entra no nosso app e nada do app deles é copiado para cá.
//!
//! Mesma receita e mesmo formato de saída de `examples/backlink_benchmark.rs`.

use std::{fs, time::Instant};
use vault_core::VaultStore;

fn main() {
    let temporary = tempfile::tempdir().unwrap();
    let count = 2000;
    let mut bytes = 0;
    for i in 0..count {
        let mut text = format!("# Note{i:05}\n\n");
        for j in 0..8 {
            text.push_str(&format!("[[Note{:05}]] ", (i * 17 + j * 251) % count));
        }
        text.push('\n');
        bytes += text.len();
        fs::write(temporary.path().join(format!("Note{i:05}.md")), text).unwrap();
    }
    let mut samples = Vec::new();
    for _ in 0..3 {
        let started = Instant::now();
        let (mut store, stats) = VaultStore::open(temporary.path()).unwrap();
        let index_us = started.elapsed().as_micros();
        assert!(!stats.cache_loaded && stats.notes == count);
        let mut queries = Vec::new();
        for repetition in 0..2 {
            for target in [0, 997, 1999] {
                let name = format!("Note{target:05}.md");
                let started = Instant::now();
                // O grafo de links é montado na primeira consulta e guardado.
                let graph = store.index.graph();
                let id = store.index.id(&name).unwrap();
                let paths: Vec<String> = graph.back[id as usize]
                    .iter()
                    .filter_map(|&source| store.index.entry(source))
                    .map(|note| note.path.to_string())
                    .collect();
                let elapsed_us = started.elapsed().as_micros();
                std::hint::black_box(&paths);
                queries.push(serde_json::json!({"target": name, "repetition": repetition, "elapsed_us": elapsed_us, "paths": paths}));
            }
        }
        samples.push(serde_json::json!({"index_us": index_us, "queries": queries}));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "corpus": {"notes": count, "links_per_note": 8, "utf8_bytes": bytes},
            "samples": samples
        }))
        .unwrap()
    );
}
