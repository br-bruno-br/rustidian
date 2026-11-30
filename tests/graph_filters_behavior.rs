//! Filtros do grafo (pasta, tipo, autor) e links dentro das propriedades, pelo cofre inteiro.
use rustidian::{
    graph::{Graph, Options, View},
    graph_filters::{Facet, Filters},
    vault::Vault,
};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

fn fixture(files: &[(&str, &str)]) -> (TempDir, Vault) {
    let root = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let path = root.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let vault = Vault::open(root.path()).unwrap();
    (root, vault)
}

fn cofre() -> (TempDir, Vault) {
    fixture(&[
        (
            "Home.md",
            "# Home\n[[Projetos/Plano]]\n[[Livros/Dom Casmurro]]\n[[Rascunho]]\n[[Faltando]]\n",
        ),
        (
            "Projetos/Plano.md",
            "---\ntype: projeto\nautor: \"[[Fulano]]\"\n---\n# Plano\n[[Projetos/Tarefas]]\n",
        ),
        (
            "Projetos/Tarefas.md",
            "---\ntipo: tarefa\nauthor: Beltrana\n---\n# Tarefas\n",
        ),
        (
            "Livros/Dom Casmurro.md",
            "---\ntype: livro\nauthor: Machado de Assis\nrelacionados:\n  - \"[[Projetos/Plano]]\"\n  - \"[[Home]]\"\n---\n# Dom\n",
        ),
        (
            "Livros/Quincas.md",
            "---\ntype: Livro\nauthor: \"[[Machado de Assis]]\"\n---\n# Quincas\n",
        ),
        ("Rascunho.md", "# Rascunho\n"),
    ])
}

fn caminhos(graph: &Graph, view: &View) -> Vec<String> {
    let mut paths: Vec<_> = view
        .nodes
        .iter()
        .map(|&i| graph.nodes[i].path.to_string_lossy().replace('\\', "/"))
        .collect();
    paths.sort();
    paths
}

fn tem_aresta(graph: &Graph, view: &View, de: &str, para: &str) -> bool {
    view.edges.iter().any(|edge| {
        graph.nodes[edge.from].path == Path::new(de) && graph.nodes[edge.to].path == Path::new(para)
    })
}

fn com(filters: impl FnOnce(&mut Filters)) -> Options {
    let mut options = Options::default();
    filters(&mut options.filters);
    options
}

#[test]
fn link_no_valor_de_uma_propriedade_vira_aresta_do_grafo() {
    let (_root, vault) = cofre();
    let graph = Graph::from_vault(&vault);
    let view = graph.visible(&vault, &Options::default(), None).unwrap();
    // autor: "[[Fulano]]" (a nota Fulano não existe: nó "sem arquivo", como no corpo).
    assert!(tem_aresta(&graph, &view, "Projetos/Plano.md", "Fulano.md"));
    // Lista YAML de links.
    assert!(tem_aresta(
        &graph,
        &view,
        "Livros/Dom Casmurro.md",
        "Projetos/Plano.md"
    ));
    assert!(tem_aresta(
        &graph,
        &view,
        "Livros/Dom Casmurro.md",
        "Home.md"
    ));
    // Quincas só liga a "Machado de Assis" pelo valor da propriedade.
    assert!(tem_aresta(
        &graph,
        &view,
        "Livros/Quincas.md",
        "Machado de Assis.md"
    ));
}

#[test]
fn link_na_propriedade_tambem_entra_nos_links_de_entrada_da_nota() {
    let (_root, vault) = fixture(&[
        ("Pessoas/Fulano.md", "# Fulano\n"),
        ("Livro.md", "---\nautor: \"[[Fulano]]\"\n---\n# Livro\n"),
    ]);
    let graph = Graph::from_vault(&vault);
    let view = graph.visible(&vault, &Options::default(), None).unwrap();
    assert!(tem_aresta(&graph, &view, "Livro.md", "Pessoas/Fulano.md"));
    let local = graph
        .visible(
            &vault,
            &Options::default(),
            Some(Path::new("Pessoas/Fulano.md")),
        )
        .unwrap();
    assert_eq!(caminhos(&graph, &local), ["Livro.md", "Pessoas/Fulano.md"]);
    // O índice de links do cofre (painel de links de entrada) já contava estes links.
    let entrada = vault.backlinks(Path::new("Pessoas/Fulano.md"));
    assert!(
        entrada
            .iter()
            .any(|nota| nota.path == Path::new("Livro.md")),
        "{entrada:?}"
    );
}

#[test]
fn sem_filtros_o_grafo_continua_igual() {
    let (_root, vault) = cofre();
    let graph = Graph::from_vault(&vault);
    let view = graph.visible(&vault, &Options::default(), None).unwrap();
    let notas = caminhos(&graph, &view)
        .into_iter()
        .filter(|path| path.ends_with(".md"))
        .count();
    // 6 notas + os nós sem arquivo (Faltando, Fulano, Machado de Assis).
    assert_eq!(notas, 9);
}

#[test]
fn o_catalogo_do_grafo_traz_pasta_tipo_e_autor_com_contagem() {
    let (_root, vault) = cofre();
    let graph = Graph::from_vault(&vault);
    let ver = |facet| -> Vec<(String, usize)> {
        graph
            .catalog
            .values(facet)
            .iter()
            .map(|valor| (valor.name.clone(), valor.count))
            .collect()
    };
    assert_eq!(
        ver(Facet::Folder),
        [
            (String::new(), 2),
            ("Livros".to_owned(), 2),
            ("Projetos".to_owned(), 2)
        ]
    );
    assert_eq!(
        ver(Facet::Type),
        [
            ("Livro".to_owned(), 2),
            ("projeto".to_owned(), 1),
            ("tarefa".to_owned(), 1)
        ]
    );
    assert_eq!(
        ver(Facet::Author),
        [
            ("Beltrana".to_owned(), 1),
            ("Fulano".to_owned(), 1),
            ("Machado de Assis".to_owned(), 2)
        ]
    );
}

#[test]
fn nota_filtrada_some_do_grafo_junto_com_as_arestas_dela() {
    let (_root, vault) = cofre();
    let graph = Graph::from_vault(&vault);
    let options = com(|filters| filters.toggle(Facet::Folder, "Projetos"));
    let view = graph.visible(&vault, &options, None).unwrap();
    let nomes = caminhos(&graph, &view);
    // As duas notas da pasta ficam; "Fulano" (sem arquivo) fica porque uma nota que passou liga a ele.
    assert_eq!(
        nomes,
        ["Fulano.md", "Projetos/Plano.md", "Projetos/Tarefas.md"]
    );
    assert!(tem_aresta(
        &graph,
        &view,
        "Projetos/Plano.md",
        "Projetos/Tarefas.md"
    ));
    assert!(tem_aresta(&graph, &view, "Projetos/Plano.md", "Fulano.md"));
    // Nenhuma aresta aponta para um nó que sumiu.
    assert_eq!(view.edges.len(), 2, "{:?}", view.edges);
    assert!(!tem_aresta(&graph, &view, "Home.md", "Projetos/Plano.md"));
}

#[test]
fn ou_dentro_do_filtro_e_e_entre_filtros() {
    let (_root, vault) = cofre();
    let graph = Graph::from_vault(&vault);
    let notas = |options: &Options| -> Vec<String> {
        let view = graph.visible(&vault, options, None).unwrap();
        caminhos(&graph, &view)
            .into_iter()
            .filter(|path| {
                graph.nodes[graph.node(Path::new(path)).unwrap()].kind
                    == rustidian::graph::Kind::Note
            })
            .collect()
    };
    // OU: tipos projeto ou tarefa.
    let options = com(|filters| {
        filters.toggle(Facet::Type, "projeto");
        filters.toggle(Facet::Type, "tarefa");
    });
    assert_eq!(
        notas(&options),
        ["Projetos/Plano.md", "Projetos/Tarefas.md"]
    );
    // E: pasta Livros e autor Machado de Assis (um escrito simples, outro como link).
    let options = com(|filters| {
        filters.toggle(Facet::Folder, "Livros");
        filters.toggle(Facet::Author, "Machado de Assis");
    });
    assert_eq!(
        notas(&options),
        ["Livros/Dom Casmurro.md", "Livros/Quincas.md"]
    );
    // E sem ninguém que passe: pasta Projetos e tipo livro.
    let options = com(|filters| {
        filters.toggle(Facet::Folder, "Projetos");
        filters.toggle(Facet::Type, "livro");
    });
    assert!(notas(&options).is_empty());
    // OU nas pastas, E com o autor.
    let options = com(|filters| {
        filters.toggle(Facet::Folder, "Projetos");
        filters.toggle(Facet::Folder, "Livros");
        filters.toggle(Facet::Author, "Fulano");
    });
    assert_eq!(notas(&options), ["Projetos/Plano.md"]);
}

#[test]
fn o_campo_de_texto_continua_valendo_junto_dos_filtros() {
    let (_root, vault) = cofre();
    let graph = Graph::from_vault(&vault);
    let mut options = com(|filters| filters.toggle(Facet::Folder, "Projetos"));
    options.filter = "file:tarefas".into();
    let view = graph.visible(&vault, &options, None).unwrap();
    assert_eq!(caminhos(&graph, &view), ["Projetos/Tarefas.md"]);
}

#[test]
fn nos_sem_arquivo_so_ficam_se_uma_nota_que_passou_liga_a_eles() {
    let (_root, vault) = cofre();
    let graph = Graph::from_vault(&vault);
    let options = com(|filters| filters.toggle(Facet::Folder, ""));
    let view = graph.visible(&vault, &options, None).unwrap();
    let nomes = caminhos(&graph, &view);
    assert!(nomes.contains(&"Faltando.md".to_owned()), "{nomes:?}");
    assert!(!nomes.contains(&"Fulano.md".to_owned()), "{nomes:?}");
}

#[test]
fn o_grafo_local_respeita_os_filtros() {
    let (_root, vault) = cofre();
    let graph = Graph::from_vault(&vault);
    let options = com(|filters| filters.toggle(Facet::Folder, "Projetos"));
    let view = graph
        .visible(&vault, &options, Some(Path::new("Projetos/Plano.md")))
        .unwrap();
    let nomes: Vec<PathBuf> = view
        .nodes
        .iter()
        .map(|&i| graph.nodes[i].path.clone())
        .collect();
    assert!(!nomes.contains(&PathBuf::from("Home.md")));
    assert!(nomes.contains(&PathBuf::from("Projetos/Tarefas.md")));
    // A nota raiz fora do filtro não mostra nada.
    let fora = graph
        .visible(&vault, &options, Some(Path::new("Home.md")))
        .unwrap();
    assert!(fora.nodes.is_empty());
}

#[test]
fn os_filtros_sobrevivem_ao_json_das_preferencias() {
    let options = com(|filters| {
        filters.toggle(Facet::Author, "Fulano");
        filters.toggle(Facet::Folder, "Projetos");
    });
    let json = serde_json::to_string(&options).unwrap();
    let volta: Options = serde_json::from_str(&json).unwrap();
    assert_eq!(volta.filters, options.filters);
    // Preferências gravadas antes dos filtros continuam abrindo.
    let antiga: Options = serde_json::from_str(r#"{"filter":"x","depth":2}"#).unwrap();
    assert!(antiga.filters.is_empty());
}
