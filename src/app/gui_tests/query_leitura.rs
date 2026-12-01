//! Blocos `query` na Leitura: a lista clicável das notas que batem com a busca escrita dentro.

use super::*;
use egui_kittest::kittest::NodeT;

const HOST: &str = "# Host\n\n```query\nfile:Alfa\n```\n";

fn host_com(bloco: &str) -> String {
    format!("# Host\n\n```query\n{bloco}\n```\n")
}

/// Cofre com a nota `Host` e as três do molde; a Leitura aberta e os painéis laterais fechados,
/// para que só o corpo da nota entre na conta dos rótulos.
fn leitura(host: &str, outras: &[(&str, &str)]) -> Session {
    let mut files: Vec<(&str, &[u8])> = vec![("Host.md", host.as_bytes())];
    files.extend(outras.iter().map(|(name, text)| (*name, text.as_bytes())));
    let mut session = Session::open_with(&files);
    session.app_mut().show_left = false;
    session.app_mut().show_right = false;
    session.open_note("Host");
    session.command("Reading view");
    session.settle();
    session.settle();
    session
}

fn alfas() -> [(&'static str, &'static str); 3] {
    [
        ("Alfa um.md", "# Alfa um\n"),
        ("Alfa dois.md", "# Alfa dois\n"),
        ("Beta.md", "# Beta\n"),
    ]
}

/// Os rótulos dos links desenhados no corpo da nota, em ordem alfabética.
fn links(session: &Session) -> Vec<String> {
    let mut found: Vec<String> = session
        .harness
        .query_all_by_role(egui::Role::Link)
        .filter_map(|node| node.accesskit_node().label())
        .map(|label| label.to_string())
        .collect();
    found.sort();
    found
}

#[test]
fn o_bloco_query_vira_a_lista_das_notas_que_batem() {
    let session = leitura(HOST, &alfas());
    assert!(session.has_label("2 notas encontradas"), "o cabeçalho");
    assert_eq!(links(&session), ["Alfa dois", "Alfa um"]);
    assert!(!session.has_label("Beta"), "Beta não bate com a busca");
    assert!(
        !session.has_label("file:Alfa"),
        "a busca não fica como código"
    );
}

#[test]
fn uma_nota_so_diz_nota_no_singular() {
    let session = leitura(&host_com("file:Beta"), &alfas());
    assert!(session.has_label("1 nota encontrada"));
    assert_eq!(links(&session), ["Beta"]);
}

#[test]
fn clicar_no_titulo_abre_a_nota() {
    let mut session = leitura(HOST, &alfas());
    session.harness.get_by_label("Alfa um").click();
    session.settle();
    session.settle();
    let app = session.app();
    assert_eq!(app.tabs[app.active].document.path, Path::new("Alfa um.md"));
}

#[test]
fn nota_criada_de_fora_aparece_ao_atualizar_o_cofre() {
    let mut session = leitura(HOST, &alfas());
    assert_eq!(links(&session).len(), 2);
    std::fs::write(session.path("Alfa tres.md"), "# Alfa tres\n").expect("nota nova");
    let before = session.app().vault.as_ref().expect("cofre").notes.len();
    session.command("Refresh vault");
    session.wait_for(|app| {
        app.loading.is_none()
            && app
                .vault
                .as_ref()
                .is_some_and(|vault| vault.notes.len() > before)
    });
    // Sai da nota e volta, como o dono faria.
    session.open_note("Alpha");
    session.open_note("Host");
    session.command("Reading view");
    session.settle();
    session.settle();
    assert!(session.has_label("3 notas encontradas"));
    assert_eq!(links(&session), ["Alfa dois", "Alfa tres", "Alfa um"]);
}

#[test]
fn busca_invalida_mostra_o_erro_e_nenhum_link() {
    let session = leitura(&host_com("(a"), &alfas());
    assert!(session.has_label("Busca inválida"));
    assert!(links(&session).is_empty());
}

#[test]
fn busca_sem_resultado_diz_que_nenhuma_nota_bate() {
    let session = leitura(&host_com("file:zzzz"), &alfas());
    assert!(session.has_label("Nenhuma nota encontrada"));
    assert!(links(&session).is_empty());
}

#[test]
fn a_nota_hospedeira_nao_entra_no_resultado() {
    // O texto do próprio bloco tem "zzqx": sem a exclusão, a Host acharia a si mesma.
    let session = leitura(&host_com("content:zzqx"), &alfas());
    assert!(session.has_label("Nenhuma nota encontrada"));
    assert!(links(&session).is_empty());
}

#[test]
fn corpo_vazio_continua_bloco_de_codigo_comum() {
    let session = leitura("# Host\n\n```query\n   \n```\n\nDepois.\n", &alfas());
    assert!(!session.has_label("notas encontradas"));
    assert!(!session.has_label("Nenhuma nota encontrada"));
    assert!(!session.has_label("Busca inválida"));
    assert!(links(&session).is_empty());
    assert!(session.has_label("Depois."), "o resto da nota continua");
}

#[test]
fn a_linguagem_query_nao_diferencia_maiuscula() {
    let session = leitura("# Host\n\n```Query\nfile:Alfa\n```\n", &alfas());
    assert!(session.has_label("2 notas encontradas"));
}

#[test]
fn varias_linhas_viram_uma_busca_so() {
    let session = leitura(&host_com("file:Alfa\nfile:um"), &alfas());
    assert!(
        session.has_label("1 nota encontrada"),
        "as duas linhas se juntam com E"
    );
    assert_eq!(links(&session), ["Alfa um"]);
}

#[test]
fn duas_buscas_na_mesma_nota_tem_cada_uma_a_sua_lista() {
    let host = "# Host\n\n```query\nfile:Alfa\n```\n\n```query\nfile:Beta\n```\n";
    let session = leitura(host, &alfas());
    assert!(session.has_label("2 notas encontradas"));
    assert!(session.has_label("1 nota encontrada"));
    assert_eq!(links(&session), ["Alfa dois", "Alfa um", "Beta"]);
}

#[test]
fn dentro_de_um_callout_a_lista_aparece() {
    let host = "# Host\n\n> [!note] Busca\n> ```query\n> file:Alfa\n> ```\n";
    let session = leitura(host, &alfas());
    assert!(session.has_label("2 notas encontradas"));
    assert_eq!(links(&session), ["Alfa dois", "Alfa um"]);
}

#[test]
fn no_modo_codigo_fonte_o_texto_bruto_fica_sem_lista() {
    let mut session = leitura(HOST, &alfas());
    session.command("Source editing");
    session.settle();
    assert!(session.active_text().contains("```query\nfile:Alfa\n```"));
    assert!(!session.has_label("notas encontradas"));
    assert!(links(&session).is_empty());
}

#[test]
fn na_pre_visualizacao_ao_vivo_nao_vira_lista() {
    let mut session = leitura(HOST, &alfas());
    session.command("Live preview");
    session.settle();
    assert!(!session.has_label("notas encontradas"));
    assert!(links(&session).is_empty());
}

#[test]
fn nota_dentro_de_pasta_abre_pelo_caminho() {
    let mut session = leitura(&host_com("file:Gama"), &[("Pasta/Gama.md", "# Gama\n")]);
    session.harness.get_by_label("Gama").click();
    session.settle();
    session.settle();
    let app = session.app();
    assert_eq!(
        app.tabs[app.active].document.path,
        Path::new("Pasta/Gama.md")
    );
}

#[test]
fn titulos_iguais_mostram_a_pasta_ao_lado() {
    let session = leitura(
        &host_com("file:Nota"),
        &[("Um/Nota.md", "# Nota\n"), ("Dois/Nota.md", "# Nota\n")],
    );
    assert!(session.has_label("2 notas encontradas"));
    assert_eq!(links(&session), ["Nota", "Nota"]);
    assert!(session.has_label("Um") && session.has_label("Dois"));
}

#[test]
fn dentro_de_uma_nota_embutida_a_lista_aparece_sem_a_nota_embutida() {
    // As notas embutidas aparecem no editor (Pré-visualização ao vivo), desenhadas como leitura.
    // A embutida tem o bloco; ela é a hospedeira dele, então não entra na própria lista.
    let mut session = leitura(
        "# Host\n\n![[Embutida]]\n",
        &[
            ("Embutida.md", "# Embutida\n\n```query\nfile:Alfa\n```\n"),
            ("Alfa um.md", "# Alfa um\n"),
        ],
    );
    session.command("Live preview");
    session.settle();
    session.settle();
    assert!(session.has_label("1 nota encontrada"));
    assert!(links(&session).contains(&"Alfa um".to_owned()));
}

/// Gera `item1.png` na pasta de `RUSTIDIAN_PRINTS_DIR` (ex.: `C:\dev\_wt\prints-dez`).
/// `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian print_do_bloco_query -- --ignored`
#[test]
#[ignore = "gera um PNG para o dono; precisa de RUSTIDIAN_PRINTS_DIR"]
fn print_do_bloco_query() {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    );
    std::fs::create_dir_all(&dir).expect("pasta dos prints");
    let host = "# Host\n\nAs notas sobre o Alfa:\n\n```query\nfile:Alfa\n```\n\nE as que não existem:\n\n```query\nfile:zzzz\n```\n\nE uma busca quebrada:\n\n```query\n(a\n```\n";
    let mut session = leitura(host, &alfas());
    session.app_mut().show_left = true;
    session.settle();
    let _ = session.harness.render();
    session.settle();
    let image = session.harness.render().expect("renderização com wgpu");
    image.save(dir.join("item1.png")).expect("gravar o PNG");
}
