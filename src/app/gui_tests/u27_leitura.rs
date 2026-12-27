//! UPSTREAM-27 F-D · Leitura: quebra de linha simples, cartão de vídeo e `dataview TABLE`.

use super::*;
use egui_kittest::kittest::NodeT;

/// Cofre com as notas pedidas; a `Host` aberta na Leitura, sem os painéis laterais.
fn leitura(files: &[(&str, &str)]) -> Session {
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, text)| (*name, text.as_bytes()))
        .collect();
    let mut session = Session::open_with(&files);
    session.app_mut().show_left = false;
    session.app_mut().show_right = false;
    session.open_note("Host");
    session.command("Reading view");
    session.settle();
    session.settle();
    session
}

/// Os rótulos dos links desenhados no corpo da nota.
fn links(session: &Session) -> Vec<String> {
    session
        .harness
        .query_all_by_role(egui::Role::Link)
        .filter_map(|node| node.accesskit_node().label())
        .map(|label| label.to_string())
        .collect()
}

#[test]
fn a_quebra_de_linha_simples_aparece_na_leitura() {
    let session = leitura(&[("Host.md", "primeira\nsegunda\n")]);
    assert!(session.has_label("primeira\nsegunda"));
}

#[test]
fn strict_line_breaks_do_obsidian_junta_as_linhas() {
    let session = leitura(&[
        ("Host.md", "primeira\nsegunda\n"),
        (".obsidian/app.json", "{\"strictLineBreaks\": true}"),
    ]);
    assert!(session.has_label("primeira segunda"));
}

#[test]
fn iframe_vira_cartao_e_o_resto_da_nota_continua() {
    let session = leitura(&[(
        "Host.md",
        "# Host\n\n<iframe src=\"https://www.youtube.com/embed/dQw4w9WgXcQ\" title=\"Aula gravada\"></iframe>\n\nDepois **disso**.\n",
    )]);
    assert_eq!(links(&session), ["Aula gravada"]);
    assert!(session.has_label("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
    // No renderizador nativo: o parágrafo é um rótulo só, sem as marcas do Markdown.
    assert!(session.has_label("Depois disso."));
    assert!(!session.has_label("<iframe"), "a etiqueta não é texto");
}

#[test]
fn dataview_table_vira_tabela_com_o_arquivo_clicavel() {
    let mut session = leitura(&[
        (
            "Host.md",
            "# Host\n\n```dataview\nTABLE status AS \"Situação\"\nFROM \"Tarefas\"\nWHERE status = \"aberto\"\n```\n",
        ),
        ("Tarefas/Pintar.md", "---\nstatus: aberto\n---\n"),
        ("Tarefas/Lixar.md", "---\nstatus: feito\n---\n"),
    ]);
    assert!(session.has_label("Arquivo (1)"));
    assert!(session.has_label("Situação"));
    assert_eq!(links(&session), ["Pintar"]);
    session.harness.get_by_label("Pintar").click();
    session.settle();
    session.settle();
    let app = session.app();
    assert_eq!(
        app.tabs[app.active].document.path,
        Path::new("Tarefas/Pintar.md")
    );
}

#[test]
fn dataview_sem_resultado_diz_que_nao_ha_nada() {
    let session = leitura(&[("Host.md", "```dataview\nTABLE FROM \"Nada\"\n```\n")]);
    assert!(session.has_label("Nenhum resultado"));
    assert!(links(&session).is_empty());
}

#[test]
fn dataview_nao_suportado_mostra_o_motivo_e_o_codigo() {
    let session = leitura(&[(
        "Host.md",
        "```dataview\nLIST FROM \"x\"\n```\n\n```dataviewjs\ndv.pages()\n```\n",
    )]);
    assert!(session.has_label("Consulta Dataview não suportada"));
    assert!(session.has_label("LIST FROM"), "o bloco segue como código");
    assert!(session.has_label("dv.pages()"));
    assert!(links(&session).is_empty());
}
