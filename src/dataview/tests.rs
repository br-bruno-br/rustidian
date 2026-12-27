use super::*;
use crate::vault::Vault;
use chrono::NaiveDate;
use std::path::Path;

fn cofre() -> (tempfile::TempDir, Vault) {
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in [
        ("Host.md", "# Host\n"),
        ("Projeto.md", "# Projeto\n"),
        (
            "Tarefas/Alfa.md",
            "---\nstatus: aberto\nprioridade: 2\nprazo: 2026-12-30\nPróxima Ação: ligar\nlista: [um, dois]\n---\nVer [[Projeto]]. #urgente\n",
        ),
        (
            "Tarefas/Beta.md",
            "---\nstatus: feito\nprioridade: 10\nprazo: 2026-12-01\n---\nsem link\n",
        ),
        (
            "Tarefas/Sub/Gama.md",
            "---\nstatus: aberto\n---\n[[Projeto]]\n",
        ),
        (
            "Outra/Delta.md",
            "---\nstatus: aberto\nprioridade: 1\n---\n",
        ),
    ] {
        let path = folder.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let vault = Vault::open(folder.path()).unwrap();
    (folder, vault)
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 27).unwrap()
}

fn table(vault: &Vault, source: &str) -> Table {
    let query = parse(source).unwrap_or_else(|error| panic!("{source}: {error}"));
    run(&query, vault, Path::new("Host.md"), today())
}

fn text(cell: &Cell) -> String {
    match cell {
        Cell::Empty => String::new(),
        Cell::Text(text) => text.clone(),
        Cell::Link { label, .. } => label.clone(),
        Cell::List(items) => items.iter().map(text).collect::<Vec<_>>().join(", "),
    }
}

fn names(table: &Table) -> Vec<String> {
    table.rows.iter().map(|row| text(&row[0])).collect()
}

#[test]
fn a_tabela_tem_o_arquivo_como_link_e_as_colunas_pedidas() {
    let (_folder, vault) = cofre();
    let table = table(
        &vault,
        "TABLE status, prioridade AS \"Prio\"\nFROM \"Tarefas\"\n",
    );
    assert!(table.with_id);
    assert_eq!(table.headers, ["status", "Prio"]);
    assert_eq!(table.total, 3);
    assert_eq!(names(&table), ["Alfa", "Beta", "Gama"]);
    assert_eq!(
        table.rows[0][0],
        Cell::Link {
            target: "Tarefas/Alfa.md".into(),
            label: "Alfa".into()
        }
    );
    assert_eq!(table.rows[0][1], Cell::Text("aberto".into()));
    assert_eq!(table.rows[2][2], Cell::Empty, "sem a propriedade");
}

#[test]
fn without_id_tira_a_coluna_do_arquivo() {
    let (_folder, vault) = cofre();
    let table = table(
        &vault,
        "table without id file.name, file.folder from \"Tarefas\"",
    );
    assert!(!table.with_id);
    assert_eq!(table.rows[2].len(), 2);
    assert_eq!(text(&table.rows[2][0]), "Gama");
    assert_eq!(text(&table.rows[2][1]), "Tarefas/Sub");
}

#[test]
fn from_une_pastas_e_links_com_or() {
    let (_folder, vault) = cofre();
    let table_links = table(&vault, "TABLE FROM [[Projeto]]");
    assert_eq!(names(&table_links), ["Alfa", "Gama"]);
    let both = table(&vault, "TABLE FROM [[Projeto]] OR \"Outra\"");
    assert_eq!(
        names(&both),
        ["Delta", "Alfa", "Gama"],
        "pela ordem do caminho"
    );
    assert_eq!(table(&vault, "TABLE FROM \"Nada\"").total, 0);
    assert_eq!(table(&vault, "TABLE FROM [[Inexistente]]").total, 0);
}

#[test]
fn where_compara_numeros_textos_e_datas() {
    let (_folder, vault) = cofre();
    let get = |condition: &str| {
        names(&table(
            &vault,
            &format!("TABLE FROM \"Tarefas\" WHERE {condition}"),
        ))
    };
    assert_eq!(get("status = \"aberto\""), ["Alfa", "Gama"]);
    assert_eq!(get("status != \"aberto\""), ["Beta"]);
    assert_eq!(get("prioridade > 2"), ["Beta"]);
    assert_eq!(
        get("prioridade >= 2 and prioridade <= 10"),
        ["Alfa", "Beta"]
    );
    assert_eq!(get("prazo < date(today)"), ["Beta"]);
    assert_eq!(get("prazo <= date(today) + dur(3 days)"), ["Alfa", "Beta"]);
    assert_eq!(get("prazo >= date(today) - dur(1 day)"), ["Alfa"]);
    assert_eq!(get("!prazo"), ["Gama"]);
    assert_eq!(
        get("!(status = \"aberto\" or prioridade > 5)"),
        Vec::<String>::new()
    );
    assert_eq!(
        get("status = \"feito\" or prioridade = 2"),
        ["Alfa", "Beta"]
    );
    assert_eq!(get("próxima-ação = \"ligar\""), ["Alfa"]);
    assert_eq!(get("file.name = \"Gama\""), ["Gama"]);
}

#[test]
fn contains_vale_para_lista_texto_e_tags() {
    let (_folder, vault) = cofre();
    let get = |condition: &str| {
        names(&table(
            &vault,
            &format!("TABLE FROM \"Tarefas\" WHERE {condition}"),
        ))
    };
    assert_eq!(get("contains(lista, \"dois\")"), ["Alfa"]);
    assert_eq!(get("contains(file.tags, \"#urgente\")"), ["Alfa"]);
    assert_eq!(get("contains(status, \"ber\")"), ["Alfa", "Gama"]);
    assert_eq!(get("!contains(status, \"ber\")"), ["Beta"]);
}

#[test]
fn sort_ordena_por_tipo_e_o_vazio_vem_primeiro_na_crescente() {
    let (_folder, vault) = cofre();
    let ascending = table(
        &vault,
        "TABLE prioridade FROM \"Tarefas\" SORT prioridade ASC",
    );
    assert_eq!(names(&ascending), ["Gama", "Alfa", "Beta"]);
    let descending = table(&vault, "TABLE FROM \"Tarefas\" SORT prioridade DESC");
    assert_eq!(names(&descending), ["Beta", "Alfa", "Gama"]);
    let two = table(&vault, "TABLE FROM \"Tarefas\" SORT status, file.name DESC");
    assert_eq!(names(&two), ["Gama", "Alfa", "Beta"]);
}

#[test]
fn datas_absurdas_e_contas_que_estouram_nao_derrubam() {
    let (_folder, vault) = cofre();
    for condition in [
        "date(today) + dur(1000000 days) > prazo",
        "date(today) - dur(1000000 days) - dur(1000000 days) < prazo",
        "date(today) - prazo > dur(1 days)",
        "prazo = \"99999999-99-99\"",
        "file.mtime > date(today) - dur(100000 days)",
        "file.ctime != null",
    ] {
        table(&vault, &format!("TABLE prazo WHERE {condition}"));
    }
}

#[test]
fn o_que_nao_e_do_subconjunto_vira_motivo() {
    for source in [
        "LIST FROM \"a\"",
        "TASK",
        "TABLE a FROM #tag",
        "TABLE a FROM -\"pasta\"",
        "TABLE a LIMIT 3",
        "TABLE a GROUP BY b",
        "TABLE length(a)",
        "TABLE file.size",
        "TABLE WITHOUT ID",
        "TABLE a WHERE date(2026-01-01) > b",
        "TABLE a WHERE dur(2 months) > b",
        "TABLE a WHERE a = \"sem fim",
        "TABLE a WHERE",
        "TABLE a SORT b SORT c",
        "TABLE a, ",
    ] {
        assert!(parse(source).is_err(), "{source}");
    }
    for source in [
        "TABLE",
        "TABLE FROM \"a\"",
        "table a as Nome, b from \"x\" or [[y]] where a sort b desc, c ascending",
        "TABLE a\nSORT a\nWHERE b",
        "TABLE due-date WHERE due-date > -5",
    ] {
        assert!(parse(source).is_ok(), "{source}: {:?}", parse(source));
    }
}

#[test]
fn consultas_gigantes_e_muito_aninhadas_sao_recusadas() {
    let deep = format!("TABLE a WHERE {}a{}", "(".repeat(1000), ")".repeat(1000));
    assert!(parse(&deep).is_err());
    let nots = format!("TABLE a WHERE {}a", "!".repeat(1000));
    assert!(parse(&nots).is_err());
    let long = format!("TABLE a WHERE a{}", " or a".repeat(5000));
    assert!(parse(&long).is_err());
    let columns = format!("TABLE a{}", ", a".repeat(100));
    assert!(parse(&columns).is_err());
}
