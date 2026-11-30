//! Filtros do grafo (pasta, tipo, autor) na tela: abrir a lista, marcar um valor e ver o grafo
//! mostrar só as notas dele. Os nós do grafo vêm do último resultado calculado pelo gerente do
//! grafo (`Manager::test_notes`), o mesmo que a tela pinta.
use super::*;
use egui_kittest::kittest::Queryable;

const COFRE_DE_TESTE: [(&str, &str); 5] = [
    ("Home.md", "# Home\n[[Plano]]\n[[Dom Casmurro]]\n"),
    (
        "Projetos/Plano.md",
        "---\ntype: projeto\nautor: \"[[Fulano]]\"\n---\n# Plano\n[[Tarefas]]\n",
    ),
    (
        "Projetos/Tarefas.md",
        "---\ntipo: tarefa\nauthor: Beltrana\n---\n# Tarefas\n",
    ),
    (
        "Livros/Dom Casmurro.md",
        "---\ntype: livro\nauthor: Machado de Assis\nrelacionados: [\"[[Plano]]\"]\n---\n# Dom\n",
    ),
    (
        "Livros/Quincas.md",
        "---\ntype: Livro\nauthor: \"[[Machado de Assis]]\"\n---\n# Quincas\n",
    ),
];

fn abrir_com_grafo(size: egui::Vec2, dark: bool) -> Session {
    isolate_user_state();
    let folder = tempfile::tempdir().expect("cofre temporário");
    let root = folder.path().join("Meu cofre");
    for (name, text) in COFRE_DE_TESTE {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let harness = Harness::builder()
        .with_size(size)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
    let mut session = Session { folder, harness };
    session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
    let ctx = session.app().ctx.clone();
    let appearance = crate::theme::Appearance::from_dark(dark);
    session.app_mut().appearance = appearance;
    crate::theme::apply_appearance(&ctx, appearance);
    session.app_mut().dark = dark;
    session.settle();
    session.app_mut().open_global_graph();
    session.settle();
    session.app_mut().graph.test_open_filters();
    // Os valores das listas vêm do grafo calculado fora da tela: espera o primeiro resultado.
    session.wait_for(|app| app.graph.test_notes().is_some());
    session.settle();
    session
}

fn clicar(session: &mut Session, rotulo: &str) {
    session.harness.get_by_label(rotulo).click();
    session.settle();
}

#[track_caller]
fn esperar_notas(session: &mut Session, esperado: &[&str]) {
    let esperado: Vec<String> = esperado.iter().map(|nome| (*nome).to_owned()).collect();
    session.wait_for(|app| app.graph.test_notes().as_ref() == Some(&esperado));
}

#[test]
fn marcar_uma_pasta_no_filtro_deixa_no_grafo_so_as_notas_dela() {
    let mut session = abrir_com_grafo(egui::vec2(1280.0, 800.0), false);
    esperar_notas(
        &mut session,
        &[
            "Home.md",
            "Livros/Dom Casmurro.md",
            "Livros/Quincas.md",
            "Projetos/Plano.md",
            "Projetos/Tarefas.md",
        ],
    );
    // A lista abre pelo botão e traz cada pasta com a contagem de notas.
    clicar(&mut session, "Pasta");
    for rotulo in ["Projetos (2)", "Livros (2)"] {
        assert!(session.has_label(rotulo), "a lista não mostra {rotulo}");
    }
    clicar(&mut session, "Projetos (2)");
    esperar_notas(&mut session, &["Projetos/Plano.md", "Projetos/Tarefas.md"]);
    assert_eq!(session.app().graph.test_filters().folders, ["Projetos"]);
    // Marcar outra pasta soma (OU); desmarcar a primeira deixa só a nova.
    clicar(&mut session, "Livros (2)");
    esperar_notas(
        &mut session,
        &[
            "Livros/Dom Casmurro.md",
            "Livros/Quincas.md",
            "Projetos/Plano.md",
            "Projetos/Tarefas.md",
        ],
    );
    clicar(&mut session, "Projetos (2)");
    esperar_notas(
        &mut session,
        &["Livros/Dom Casmurro.md", "Livros/Quincas.md"],
    );
    // "Limpar" volta ao grafo inteiro.
    clicar(&mut session, "Limpar");
    esperar_notas(
        &mut session,
        &[
            "Home.md",
            "Livros/Dom Casmurro.md",
            "Livros/Quincas.md",
            "Projetos/Plano.md",
            "Projetos/Tarefas.md",
        ],
    );
}

#[test]
fn filtros_de_tipo_e_autor_combinam_com_e_e_o_autor_em_link_aparece_pelo_nome() {
    let mut session = abrir_com_grafo(egui::vec2(1280.0, 800.0), false);
    esperar_notas(
        &mut session,
        &[
            "Home.md",
            "Livros/Dom Casmurro.md",
            "Livros/Quincas.md",
            "Projetos/Plano.md",
            "Projetos/Tarefas.md",
        ],
    );
    clicar(&mut session, "Autor");
    // O link [[Machado de Assis]] e o texto simples contam como o mesmo autor.
    assert!(session.has_label("Machado de Assis (2)"));
    assert!(
        session.has_label("Fulano (1)"),
        "o link [[Fulano]] aparece como Fulano"
    );
    clicar(&mut session, "Machado de Assis (2)");
    esperar_notas(
        &mut session,
        &["Livros/Dom Casmurro.md", "Livros/Quincas.md"],
    );
    clicar(&mut session, "Tipo");
    clicar(&mut session, "projeto (1)");
    esperar_notas(&mut session, &[]);
}

#[test]
fn os_filtros_ficam_nas_preferencias_do_grafo_que_o_app_guarda_por_cofre() {
    let mut session = abrir_com_grafo(egui::vec2(1280.0, 800.0), false);
    clicar(&mut session, "Pasta");
    clicar(&mut session, "Livros (2)");
    esperar_notas(
        &mut session,
        &["Livros/Dom Casmurro.md", "Livros/Quincas.md"],
    );
    let json = serde_json::to_string(&session.app().graph.snapshot()).unwrap();
    assert!(json.contains("Livros"), "{json}");
    session.app_mut().graph.restore(Default::default());
    assert!(session.app().graph.test_filters().folders.is_empty());
    session
        .app_mut()
        .graph
        .restore(serde_json::from_str(&json).unwrap());
    assert_eq!(session.app().graph.test_filters().folders, ["Livros"]);
}

/// Capturas da lista de pastas aberta, nos dois temas. Uso:
/// `RUSTIDIAN_PRINTS_DIR=C:/dev/_wt/prints-ux/conceitos cargo test --bin rustidian grafo_filtros_capturas -- --ignored`
#[test]
#[ignore = "UX: gera as capturas do filtro do grafo"]
fn grafo_filtros_capturas() {
    let dir = std::env::var_os("RUSTIDIAN_PRINTS_DIR").map_or_else(
        || PathBuf::from("C:/dev/_wt/prints-ux/conceitos"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&dir).expect("pasta das capturas");
    for (dark, nome) in [(false, "claro"), (true, "escuro")] {
        let mut session = abrir_com_grafo(egui::vec2(1280.0, 800.0), dark);
        clicar(&mut session, "Pasta");
        clicar(&mut session, "Projetos (2)");
        clicar(&mut session, "Autor");
        esperar_notas(&mut session, &["Projetos/Plano.md", "Projetos/Tarefas.md"]);
        // Dá tempo ao desenho do grafo acomodar.
        for _ in 0..40 {
            session.harness.step();
            std::thread::sleep(Duration::from_millis(15));
        }
        session.settle();
        let _ = session.harness.render();
        session.settle();
        let image = session.harness.render().expect("renderização com wgpu");
        let arquivo = dir.join(format!("grafo-filtros-{nome}.png"));
        image.save(&arquivo).expect("gravar o PNG");
        eprintln!("gravado: {}", arquivo.display());
    }
}
