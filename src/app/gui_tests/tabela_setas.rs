//! Setas Cima e Baixo entre células de tabela, sem janela (egui_kittest). Na primeira (ou na
//! última) linha visual da célula a seta passa para a célula de cima (ou de baixo), na mesma
//! coluna, com o conteúdo todo selecionado; no meio de uma célula de várias linhas a seta anda
//! dentro dela. Cima no cabeçalho e Baixo na última linha saem da tabela, sem criar linha nova.

use super::edicao::{NONE, SHIFT};
use super::*;

const NOTA: &str = "# T\n\n| A | B | C |\n| --- | --- | --- |\n| um | dois | tres |\n| quatro | cinco | seis |\n\nDepois\n";

/// Abre `Q.md` na pré-visualização ao vivo, onde as células são editáveis.
fn abrir_ao_vivo(nota: &str) -> Session {
    let mut session = Session::open_with(&[("Q.md", nota.as_bytes())]);
    session.open_note("Q");
    session.command("Live preview");
    session.settle();
    session
}

#[test]
fn baixo_na_celula_de_uma_linha_passa_para_a_de_baixo_com_o_conteudo_selecionado() {
    let mut session = abrir_ao_vivo(NOTA);
    session.click_value("dois");
    session.key(NONE, egui::Key::ArrowDown);
    session.type_text("X");
    session.assert_saved(
        "Q.md",
        NOTA.replace("| quatro | cinco | seis |", "| quatro | X | seis |")
            .as_bytes(),
        "o texto digitado trocou a célula de baixo (seleção inteira) e o resto ficou igual",
    );
}

#[test]
fn cima_passa_para_a_celula_de_cima_na_mesma_coluna() {
    let mut session = abrir_ao_vivo(NOTA);
    session.click_value("seis");
    session.key(NONE, egui::Key::ArrowUp);
    session.type_text("X");
    session.assert_saved(
        "Q.md",
        NOTA.replace("| um | dois | tres |", "| um | dois | X |")
            .as_bytes(),
        "a célula de cima, na mesma coluna, foi trocada",
    );
}

#[test]
fn a_seta_anda_entre_as_linhas_da_celula_antes_de_sair_dela() {
    let nota = NOTA.replace("cinco", "a<br>b");
    let mut session = abrir_ao_vivo(&nota);
    session.click_value("a\nb");
    session.key(CTRL, egui::Key::End);
    // Cima: do `b` para o `a`, dentro da mesma célula.
    session.key(NONE, egui::Key::ArrowUp);
    session.type_text("X");
    let dentro = nota.replace("a<br>b", "aX<br>b");
    session.assert_saved("Q.md", dentro.as_bytes(), "a seta andou dentro da célula");
    // Outra Cima: agora na primeira linha da célula, sai para a de cima.
    session.key(NONE, egui::Key::ArrowUp);
    session.type_text("Y");
    session.assert_saved(
        "Q.md",
        dentro.replace("| dois |", "| Y |").as_bytes(),
        "a segunda seta saiu da célula",
    );
}

#[test]
fn baixo_so_sai_da_celula_na_ultima_linha_dela() {
    let nota = NOTA.replace("dois", "a<br>b");
    let mut session = abrir_ao_vivo(&nota);
    session.click_value("a\nb");
    session.key(CTRL, egui::Key::Home);
    session.key(NONE, egui::Key::ArrowDown);
    session.type_text("X");
    let dentro = nota.replace("a<br>b", "a<br>Xb");
    session.assert_saved("Q.md", dentro.as_bytes(), "a seta desceu para o `b`");
    session.key(NONE, egui::Key::ArrowDown);
    session.type_text("Y");
    session.assert_saved(
        "Q.md",
        dentro.replace("| cinco |", "| Y |").as_bytes(),
        "a segunda seta desceu para a célula de baixo",
    );
}

#[test]
fn cima_no_cabecalho_sai_para_o_fim_da_linha_antes_da_tabela() {
    let nota = "# T\n| A | B |\n| --- | --- |\n| um | dois |\n\nDepois\n";
    let mut session = abrir_ao_vivo(nota);
    session.click_value("B");
    session.key(NONE, egui::Key::ArrowUp);
    session.type_text("Z");
    session.assert_saved(
        "Q.md",
        nota.replacen("# T", "# TZ", 1).as_bytes(),
        "o Z entrou no fim da linha anterior à tabela",
    );
}

#[test]
fn cima_no_cabecalho_de_uma_tabela_no_comeco_do_arquivo_fica_na_celula() {
    // Não há linha antes da tabela, e a posição 0 já é dentro dela (reabriria a célula A): a
    // seta não faz nada e o cursor continua onde estava, sem pânico.
    let nota = "| A | B |
| --- | --- |
| um | dois |

Depois
";
    let mut session = abrir_ao_vivo(nota);
    session.key(CTRL, egui::Key::End);
    session.click_value("B");
    session.key(NONE, egui::Key::ArrowUp);
    session.type_text("Z");
    let salvo = String::from_utf8(session.save_and_read("Q.md")).unwrap();
    let primeira = salvo.lines().next().unwrap();
    assert!(
        primeira.starts_with("| A | ") && primeira.contains('Z'),
        "o Z entrou na mesma célula do cabeçalho: {salvo:?}"
    );
    assert_eq!(salvo.replace('Z', "").lines().count(), nota.lines().count());
}

#[test]
fn baixo_na_ultima_linha_sai_para_depois_da_tabela_sem_criar_linha() {
    let mut session = abrir_ao_vivo(NOTA);
    session.click_value("seis");
    session.key(NONE, egui::Key::ArrowDown);
    session.type_text("Z");
    let salvo = String::from_utf8(session.save_and_read("Q.md")).unwrap();
    let linhas: Vec<_> = salvo.lines().filter(|l| l.starts_with('|')).collect();
    assert_eq!(linhas.len(), 4, "a tabela continua com 4 linhas: {salvo:?}");
    assert!(
        salvo.contains("| quatro | cinco | seis |\n"),
        "a última linha da tabela ficou como era: {salvo:?}"
    );
    let z = salvo.find('Z').expect("o Z entrou na nota");
    let fim_da_tabela = salvo.find("| seis |").unwrap();
    assert!(z > fim_da_tabela, "o Z entrou depois da tabela: {salvo:?}");
    assert_eq!(salvo.replace('Z', ""), NOTA, "só o Z foi acrescentado");
}

#[test]
fn baixo_repetido_na_ultima_linha_nunca_cria_linhas() {
    let mut session = abrir_ao_vivo(NOTA);
    session.click_value("seis");
    for _ in 0..4 {
        session.key(NONE, egui::Key::ArrowDown);
    }
    session.assert_saved("Q.md", NOTA.as_bytes(), "nada mudou no arquivo");
}

#[test]
fn baixo_na_tabela_que_termina_o_arquivo_sem_quebra_de_linha_fica_na_celula() {
    // O fim do texto é o fim da última linha da tabela, dentro dela: a seta não faz nada.
    let nota = "# T

| A | B |
| --- | --- |
| um | dois |";
    let mut session = abrir_ao_vivo(nota);
    // Ao abrir, o cursor fica no fim, dentro da tabela, que aparece como texto: sobe para o título.
    session.key(CTRL, egui::Key::Home);
    session.click_value("dois");
    session.key(NONE, egui::Key::ArrowDown);
    session.type_text("Z");
    let salvo = String::from_utf8(session.save_and_read("Q.md")).unwrap();
    assert!(
        salvo.starts_with(
            "# T

| A | B |
| --- | --- |
| um | "
        ),
        "{salvo:?}"
    );
    assert_eq!(
        salvo.matches('Z').count(),
        1,
        "um Z só, dentro da célula: {salvo:?}"
    );
    assert!(
        salvo.ends_with(" |"),
        "a tabela continua fechada: {salvo:?}"
    );
}

#[test]
fn baixo_na_tabela_que_termina_o_arquivo_com_quebra_de_linha_vai_para_a_linha_vazia_do_fim() {
    let nota = "# T

| A | B |
| --- | --- |
| um | dois |
";
    let mut session = abrir_ao_vivo(nota);
    session.key(CTRL, egui::Key::Home);
    session.click_value("dois");
    session.key(NONE, egui::Key::ArrowDown);
    session.type_text("Z");
    session.assert_saved(
        "Q.md",
        format!("{nota}Z").as_bytes(),
        "o Z entrou no fim do texto",
    );
}

#[test]
fn celula_vazia_as_duas_setas_navegam() {
    let nota = NOTA.replace("| cinco |", "|  |");
    let mut session = abrir_ao_vivo(&nota);
    session.click_value("quatro");
    session.key(NONE, egui::Key::ArrowRight);
    session.key(NONE, egui::Key::Tab);
    session.type_text("a");
    // A célula do meio da última linha tinha ficado vazia e agora tem `a`.
    session.key(NONE, egui::Key::ArrowUp);
    session.type_text("U");
    session.assert_saved(
        "Q.md",
        nota.replace("| dois |", "| U |")
            .replace("|  |", "| a |")
            .as_bytes(),
        "de uma célula de uma linha só a seta sobe",
    );
}

#[test]
fn shift_seta_nao_troca_de_celula() {
    let mut session = abrir_ao_vivo(NOTA);
    session.click_value("um");
    session.key(SHIFT, egui::Key::ArrowDown);
    session.type_text("X");
    let salvo = String::from_utf8(session.save_and_read("Q.md")).unwrap();
    assert!(
        salvo.contains("| quatro | cinco | seis |\n"),
        "a linha de baixo não mudou: {salvo:?}"
    );
    assert!(
        salvo.contains('X'),
        "o X entrou na célula de cima: {salvo:?}"
    );
}

#[test]
fn a_navegacao_pelas_setas_nao_cria_ponto_de_desfazer() {
    let mut session = abrir_ao_vivo(NOTA);
    session.click_value("um");
    session.select_all();
    session.type_text("X");
    session.key(NONE, egui::Key::ArrowDown);
    session.key(NONE, egui::Key::ArrowUp);
    session.key(CTRL, egui::Key::Z);
    session.assert_saved(
        "Q.md",
        NOTA.as_bytes(),
        "um Ctrl+Z desfaz a edição; as setas não deixaram passos no meio",
    );
}

#[test]
fn cima_numa_tabela_dentro_de_citacao_sai_para_a_linha_anterior_da_mesma_citacao() {
    let nota = "# T

> antes
>
> | A | B |
> | --- | --- |
> | um | dois |

Depois
";
    let mut session = abrir_ao_vivo(nota);
    session.key(CTRL, egui::Key::Home);
    session.click_value("B");
    session.key(NONE, egui::Key::ArrowUp);
    session.type_text("Z");
    session.assert_saved(
        "Q.md",
        nota.replace(
            ">
> | A", ">Z
> | A",
        )
        .as_bytes(),
        "o Z ficou na linha `>` da citação, antes da tabela",
    );
}
