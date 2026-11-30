//! Prova de uso sem tela (H0 do plano headless): abre um cofre de teste com o `Vault` e faz buscas.
//!
//! Compila com `cargo build --example headless_smoke --no-default-features`, ou seja, sem
//! eframe, winit, glow nem wgpu. Roda com `cargo run --example headless_smoke --no-default-features`.
use rustidian::{search::FileMatcher, vault::Vault};

fn main() {
    let dir = tempfile::tempdir().expect("pasta temporária");
    let root = dir.path();
    std::fs::create_dir_all(root.join("projetos")).unwrap();
    std::fs::write(
        root.join("Inicio.md"),
        "---\naliases: [Casa]\ntags: [base]\n---\n# Início\n\nVeja [[Cafeteira]] e [[Projeto Alfa]].\n",
    )
    .unwrap();
    std::fs::write(
        root.join("Cafeteira.md"),
        "# Cafeteira\n\nA cafeteira moka faz café forte. #cozinha\n",
    )
    .unwrap();
    std::fs::write(
        root.join("projetos/Projeto Alfa.md"),
        "# Projeto Alfa\n\nRelacionado à [[Inicio]]. Prazo: sexta.\n",
    )
    .unwrap();

    let vault = Vault::open(root).expect("abrir o cofre");
    assert_eq!(vault.notes.len(), 3, "o cofre tem 3 notas");

    // Busca no texto das notas.
    let hits = vault.query("moka").expect("consulta");
    assert_eq!(hits.len(), 1, "só a Cafeteira tem 'moka'");
    assert!(hits[0].path.ends_with("Cafeteira.md"));

    // Busca por nome de arquivo (e apelido), a do seletor de notas.
    let mut matcher = FileMatcher::from_vault(&vault);
    let ranked = matcher.rank("alfa", 5);
    assert!(
        ranked
            .first()
            .is_some_and(|path| path.ends_with("Projeto Alfa.md")),
        "'alfa' acha o Projeto Alfa primeiro: {ranked:?}"
    );

    println!(
        "headless_smoke ok: {} notas, {} acerto(s) para 'moka', {} para o nome 'alfa'",
        vault.notes.len(),
        hits.len(),
        ranked.len()
    );
}
