//! Links Markdown para notas do cofre contam como os wikilinks: backlinks, links de saída,
//! grafo, menções não ligadas e atualização ao renomear ou mover.

use rustidian::{
    graph::{Graph, Options},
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

fn backlinks(vault: &Vault, target: &str) -> Vec<PathBuf> {
    vault
        .backlinks(Path::new(target))
        .into_iter()
        .map(|note| note.path.clone())
        .collect()
}

fn paths(list: &[&str]) -> Vec<PathBuf> {
    list.iter().map(PathBuf::from).collect()
}

/// Cada forma de link Markdown para `Alvo.md` (ou `Pasta/Alvo com espaço.md`) vira backlink.
#[test]
fn every_markdown_link_form_is_a_backlink() {
    let forms = [
        ("Root.md", "[a](Alvo.md)"),
        ("Pasta/Irma.md", "[a](Alvo.md)"),
        ("Pasta/Sub/Fundo.md", "[a](../../Alvo.md)"),
        ("Pasta/Raiz.md", "[a](Alvo.md#Seção)"),
        ("Pasta/Sub/Encoded.md", "[a](../../Alvo.md#Se%C3%A7%C3%A3o)"),
        ("Outra/Titulo.md", "[b](../Alvo.md \"título\")"),
    ];
    let mut files: Vec<(&str, &str)> = forms.to_vec();
    files.push(("Alvo.md", "# Alvo\n"));
    let (_root, vault) = fixture(&files);
    assert_eq!(
        backlinks(&vault, "Alvo.md"),
        paths(&[
            "Outra/Titulo.md",
            "Pasta/Irma.md",
            "Pasta/Raiz.md",
            "Pasta/Sub/Encoded.md",
            "Pasta/Sub/Fundo.md",
            "Root.md",
        ])
    );
}

#[test]
fn folder_relative_link_to_a_note_in_a_folder() {
    let (_root, vault) = fixture(&[
        ("Pasta/Nota.md", "# Nota\n"),
        ("Pasta/Outra.md", "[a](Nota.md) e [b](./Nota.md)"),
        ("Raiz.md", "[a](Pasta/Nota.md)"),
        ("Ao/Lado.md", "[a](../Pasta/Nota.md)"),
    ]);
    assert_eq!(
        backlinks(&vault, "Pasta/Nota.md"),
        paths(&["Ao/Lado.md", "Pasta/Outra.md", "Raiz.md"])
    );
}

#[test]
fn encoded_and_angle_bracket_destinations_with_spaces_resolve() {
    let (_root, vault) = fixture(&[
        ("Nota com espaço.md", "# Nota\n"),
        ("Codificado.md", "[a](Nota%20com%20espa%C3%A7o.md)"),
        ("Codificado2.md", "[a](Nota%20com%20espaço.md)"),
        ("Angular.md", "[a](<Nota com espaço.md>)"),
        ("Pasta/Angular.md", "[a](<../Nota com espaço.md#Seção>)"),
        ("Sem espaco invalido.md", "[a](Nota com espaço.md)"),
    ]);
    assert_eq!(
        backlinks(&vault, "Nota com espaço.md"),
        paths(&[
            "Angular.md",
            "Codificado.md",
            "Codificado2.md",
            "Pasta/Angular.md"
        ])
    );
}

/// Como o Obsidian: relativo à nota, depois a partir da raiz do cofre.
#[test]
fn resolution_tries_the_note_folder_then_the_vault_root() {
    let (_root, vault) = fixture(&[
        ("A/B/Alvo.md", "# Alvo\n"),
        ("A/B/Origem.md", "[a](A/B/Alvo.md)"),
        ("Z/Origem.md", "[a](A/B/Alvo.md)"),
    ]);
    assert_eq!(
        backlinks(&vault, "A/B/Alvo.md"),
        paths(&["A/B/Origem.md", "Z/Origem.md"])
    );
}

#[test]
fn extensionless_target_counts_only_when_it_resolves_to_a_note() {
    let (_root, vault) = fixture(&[
        ("Alvo.md", "# Alvo\n"),
        ("Sim.md", "[a](Alvo) [b](Alvo#Seção)"),
        ("Nao.md", "[a](Inexistente) [b](Alvo.pdf) [c](Alvo.png)"),
    ]);
    assert_eq!(backlinks(&vault, "Alvo.md"), paths(&["Sim.md"]));
}

#[test]
fn external_images_code_and_non_notes_are_not_links() {
    let (_root, vault) = fixture(&[
        ("Alvo.md", "# Alvo\n"),
        ("figura.png", "x"),
        ("doc.pdf", "x"),
        (
            "Fora.md",
            concat!(
                "[h](http://example.org/Alvo.md)\n",
                "[s](https://example.org/Alvo.md)\n",
                "[m](mailto:alvo@example.org)\n",
                "[f](ftp://example.org/Alvo.md)\n",
                "[o](obsidian://open?vault=x&file=Alvo.md)\n",
                "<https://example.org/Alvo.md>\n",
                "![i](figura.png)\n",
                "[p](doc.pdf)\n",
                "`[c](Alvo.md)`\n",
                "``[c](Alvo.md)``\n",
                "```md\n[c](Alvo.md)\n```\n",
                "~~~\n[c](Alvo.md)\n~~~\n",
                "    [indentado](Alvo.md)\n",
            ),
        ),
    ]);
    assert!(backlinks(&vault, "Alvo.md").is_empty());
    assert!(backlinks(&vault, "Fora.md").is_empty());
    assert!(
        vault
            .backlink_mentions(Path::new("Alvo.md"), &[])
            .is_empty()
    );
}

#[test]
fn backlink_mentions_and_outgoing_links_for_a_markdown_link() {
    let source = "Veja [o alvo](Pasta/Alvo%20um.md#Seção) e [[Outro]].\n";
    let (_root, vault) = fixture(&[
        ("Origem.md", source),
        ("Pasta/Alvo um.md", "# Alvo\n"),
        ("Outro.md", "# Outro\n"),
    ]);
    let mentions = vault.backlink_mentions(Path::new("Pasta/Alvo um.md"), &[]);
    assert_eq!(mentions.len(), 1);
    assert_eq!(mentions[0].path, Path::new("Origem.md"));
    assert_eq!(mentions[0].label(), "o alvo");
    assert_eq!(&source[mentions[0].range.clone()], mentions[0].link);
    assert_eq!(
        vault.outgoing_links(Path::new("Origem.md"), source),
        ["Pasta/Alvo um.md#Seção|Alvo um#Seção", "Outro"]
    );
}

#[test]
fn outgoing_links_skip_external_images_code_and_non_notes() {
    let source = concat!(
        "[a](Alvo.md) [b](<Alvo com espaço.md>) [c](Alvo) [d](Alvo.md#Seção)\n",
        "[e](https://example.org/x.md) [f](mailto:a@b.c) ![g](figura.png) [h](doc.pdf)\n",
        "`[i](Alvo.md)`\n\n```\n[j](Alvo.md)\n```\n",
        "[k](#Seção) [[Wiki]] [l](Inexistente.md)\n",
    );
    let (_root, vault) = fixture(&[
        ("Origem.md", source),
        ("Alvo.md", ""),
        ("Alvo com espaço.md", ""),
        ("Wiki.md", ""),
    ]);
    assert_eq!(
        vault.outgoing_links(Path::new("Origem.md"), source),
        [
            "Alvo.md|Alvo",
            "Alvo com espaço.md|Alvo com espaço",
            "Alvo|Alvo",
            "Alvo.md#Seção|Alvo#Seção",
            "Wiki",
            "Inexistente.md|Inexistente",
        ]
    );
}

#[test]
fn the_incremental_index_follows_markdown_links() {
    let (root, mut vault) = fixture(&[
        ("Alvo.md", "# Alvo\n"),
        ("Origem.md", "sem link\n"),
        ("Outra.md", "nada\n"),
    ]);
    assert!(backlinks(&vault, "Alvo.md").is_empty());
    let origem = PathBuf::from("Origem.md");
    fs::write(root.path().join(&origem), "[a](Alvo.md)\n").unwrap();
    assert_eq!(
        vault
            .refresh_changed(std::slice::from_ref(&origem))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(backlinks(&vault, "Alvo.md"), paths(&["Origem.md"]));
    fs::write(root.path().join(&origem), "sem link\n").unwrap();
    assert_eq!(vault.refresh_changed(&[origem]).unwrap().len(), 1);
    assert!(backlinks(&vault, "Alvo.md").is_empty());
}

#[test]
fn the_graph_draws_an_edge_for_every_markdown_form() {
    let (_root, vault) = fixture(&[
        ("Alvo.md", "# Alvo\n"),
        ("Nota com espaço.md", "# N\n"),
        (
            "Origem.md",
            "[a](Alvo.md) [b](<Nota com espaço.md>) [c](https://example.org/Alvo.md) `[d](Alvo.md)`\n",
        ),
        (
            "Pasta/Dentro.md",
            "[a](../Alvo.md#Seção) [b](Nota%20com%20espa%C3%A7o.md)",
        ),
    ]);
    let graph = Graph::from_vault(&vault);
    let view = graph.visible(&vault, &Options::default(), None).unwrap();
    let has = |from: &str, to: &str| {
        view.edges.iter().any(|edge| {
            graph.nodes[edge.from].path == Path::new(from)
                && graph.nodes[edge.to].path == Path::new(to)
        })
    };
    assert!(has("Origem.md", "Alvo.md"));
    assert!(has("Origem.md", "Nota com espaço.md"));
    assert!(has("Pasta/Dentro.md", "Alvo.md"));
    assert!(has("Pasta/Dentro.md", "Nota com espaço.md"));
    assert_eq!(
        view.edges.len(),
        4,
        "o externo e o código não desenham aresta"
    );
}

// ----- menções não ligadas ----------------------------------------------------------------

#[test]
fn a_mention_already_linked_by_a_markdown_link_is_not_unlinked() {
    let source = concat!(
        "[Projeto](Projeto.md) já ligado.\n",
        "[veja o Projeto aqui](Projeto.md) também.\n",
        "[Projeto](<Projeto.md>) e [Projeto](Projeto.md#Seção) e [Projeto][ref].\n",
        "![Projeto](Projeto.md)\n",
        "[Projeto](https://example.org) externo.\n\n",
        "[ref]: Projeto.md\n",
        "Mas este Projeto solto conta.\n",
    );
    let (_root, vault) = fixture(&[("Projeto.md", "# Projeto\n"), ("Diario.md", source)]);
    let mentions = vault.unlinked_mentions(Path::new("Projeto.md"), &[]);
    assert_eq!(mentions.len(), 1, "{mentions:#?}");
    assert_eq!(mentions[0].line, 8);
    assert_eq!(&source[mentions[0].range.clone()], "Projeto");
    assert!(source[..mentions[0].range.start].ends_with("este "));
}

#[test]
fn a_destination_name_with_spaces_is_not_an_unlinked_mention() {
    let source = "[x](<Projeto Alfa.md>) [y](Projeto%20Alfa.md) texto Projeto Alfa solto\n";
    let (_root, vault) = fixture(&[("Projeto Alfa.md", ""), ("Diario.md", source)]);
    let mentions = vault.unlinked_mentions(Path::new("Projeto Alfa.md"), &[]);
    assert_eq!(mentions.len(), 1, "{mentions:#?}");
    assert_eq!(&source[mentions[0].range.clone()], "Projeto Alfa");
    assert!(source[..mentions[0].range.start].ends_with("texto "));
}

// ----- renomear e mover ---------------------------------------------------------------------

fn rename(root: &TempDir, vault: &mut Vault, from: &str, to: &str) {
    let plan = vault.plan_rename(Path::new(from), Path::new(to)).unwrap();
    let outcome = vault.rename_note(plan).unwrap();
    assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
    assert!(root.path().join(to).is_file());
}

fn read(root: &TempDir, name: &str) -> String {
    fs::read_to_string(root.path().join(name)).unwrap()
}

#[test]
fn renaming_the_target_updates_markdown_links_keeping_the_section_and_the_title() {
    let (root, mut vault) = fixture(&[
        ("Alvo.md", "# Alvo\n"),
        (
            "Origem.md",
            concat!(
                "[a](Alvo.md) [b](Alvo.md#Seção) [d](Alvo.md \"título\")\n",
                "[[Alvo]] [g][r] [h](Alvo.md#Se%C3%A7%C3%A3o)\n\n[r]: Alvo.md\n",
            ),
        ),
        (
            "Pasta/Dentro.md",
            "[a](../Alvo.md) [b](<../Alvo.md#Seção>)\n",
        ),
    ]);
    rename(&root, &mut vault, "Alvo.md", "Novo nome.md");
    assert_eq!(
        read(&root, "Origem.md"),
        concat!(
            "[a](Novo%20nome.md) [b](Novo%20nome.md#Seção) [d](Novo%20nome.md \"título\")\n",
            "[[Novo nome]] [g][r] [h](Novo%20nome.md#Se%C3%A7%C3%A3o)\n\n",
            "[r]: Novo%20nome.md\n",
        )
    );
    assert_eq!(
        read(&root, "Pasta/Dentro.md"),
        "[a](../Novo%20nome.md) [b](<../Novo%20nome.md#Seção>)\n"
    );
    assert_eq!(
        backlinks(&vault, "Novo nome.md"),
        paths(&["Origem.md", "Pasta/Dentro.md"])
    );
}

/// O destino entre `<>` fica cru (sem `%20`) e o link sem `.md` continua sem `.md`.
#[test]
fn renaming_keeps_angle_destinations_raw_and_extensionless_links_extensionless() {
    let (root, mut vault) = fixture(&[
        ("Alvo um.md", "# Alvo\n"),
        (
            "Origem.md",
            concat!(
                "[a](<Alvo um.md#Minha Seção>) [b](Alvo%20um.md) [c](Alvo%20um) ",
                "[d](Alvo%20um#Seção)\n[e](<Alvo um>)\n\n[r]: <Alvo um.md>\n",
            ),
        ),
    ]);
    rename(&root, &mut vault, "Alvo um.md", "Outro nome.md");
    assert_eq!(
        read(&root, "Origem.md"),
        concat!(
            "[a](<Outro nome.md#Minha Seção>) [b](Outro%20nome.md) [c](Outro%20nome) ",
            "[d](Outro%20nome#Seção)\n[e](<Outro nome>)\n\n[r]: <Outro nome.md>\n",
        )
    );
}

#[test]
fn moving_the_target_to_a_folder_updates_the_markdown_links_that_would_break() {
    let (root, mut vault) = fixture(&[
        ("Alvo.md", "# Alvo\n"),
        ("Destino/.keep", ""),
        ("Origem.md", "[a](./Alvo.md#Seção) [b](Alvo.md)\n"),
        ("Pasta/Dentro.md", "[a](../Alvo.md) [b](Alvo.md)\n"),
    ]);
    let updates = vault
        .begin_move_file(Path::new("Alvo.md"), Path::new("Destino"), false)
        .unwrap()
        .unwrap();
    // `[b](Alvo.md)` continua valendo pelo nome único; os outros dois quebrariam.
    assert_eq!(updates.counts(), (2, 2));
    let outcome = vault.finish_link_updates(updates);
    assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
    assert_eq!(
        read(&root, "Origem.md"),
        "[a](Destino/Alvo.md#Seção) [b](Alvo.md)\n"
    );
    assert_eq!(
        read(&root, "Pasta/Dentro.md"),
        "[a](../Destino/Alvo.md) [b](Alvo.md)\n"
    );
    assert_eq!(
        backlinks(&vault, "Destino/Alvo.md"),
        paths(&["Origem.md", "Pasta/Dentro.md"])
    );
}

#[test]
fn moving_the_source_note_leaves_links_that_still_resolve_alone() {
    let (root, mut vault) = fixture(&[
        ("A/Alvo.md", "# Alvo\n"),
        ("Z/.keep", ""),
        (
            "Origem.md",
            "[a](A/Alvo.md) [b](Outra%20nota.md) [c](./Outra%20nota.md)\n",
        ),
        ("Outra nota.md", ""),
    ]);
    let updates = vault
        .begin_move_file(Path::new("Origem.md"), Path::new("Z"), false)
        .unwrap()
        .unwrap();
    vault.finish_link_updates(updates);
    // O caminho a partir da raiz, o `./` e o nome único seguem valendo a partir da raiz.
    assert_eq!(
        read(&root, "Z/Origem.md"),
        "[a](A/Alvo.md) [b](Outra%20nota.md) [c](./Outra%20nota.md)\n"
    );
    assert_eq!(backlinks(&vault, "A/Alvo.md"), paths(&["Z/Origem.md"]));
    assert_eq!(backlinks(&vault, "Outra nota.md"), paths(&["Z/Origem.md"]));
}
