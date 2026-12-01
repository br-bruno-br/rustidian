//! Quebra de linha dentro da célula de tabela, sem janela (egui_kittest). No arquivo a quebra é
//! `<br>` (a linha da tabela continua sendo uma linha só); ao editar a célula vira quebra de
//! verdade, e o Shift+Enter insere uma. Enter, Tab e Ctrl+Enter seguem como antes.

use super::edicao::{NONE, SHIFT};
use super::*;

const NOTA: &str =
    "# Quebra\n\n| Nome | Obs |\n| --- | --- |\n| Ana | pendente |\n| Bia | ok |\n\nDepois\n";

/// Abre `Q.md` na pré-visualização ao vivo, onde as células são editáveis.
fn abrir_ao_vivo(nota: &str) -> Session {
    let mut session = Session::open_with(&[("Q.md", nota.as_bytes())]);
    session.open_note("Q");
    session.command("Live preview");
    session.settle();
    session
}

impl Session {
    fn altura_da_celula(&self, valor: &str) -> f32 {
        self.harness
            .query_all_by_value(valor)
            .next()
            .unwrap_or_else(|| panic!("sem célula com o valor {valor:?}"))
            .rect()
            .height()
    }
}

#[test]
fn shift_enter_na_celula_grava_br_na_mesma_linha_e_o_resto_da_tabela_fica_intacto() {
    let mut session = abrir_ao_vivo(NOTA);
    session.click_value("pendente");
    session.select_all();
    session.type_text("linha 1");
    session.key(SHIFT, egui::Key::Enter);
    session.type_text("linha 2");
    // O Enter confirma e desce para a célula de baixo; não cria linha nova na tabela.
    session.key(NONE, egui::Key::Enter);
    let esperado = NOTA.replace("| Ana | pendente |", "| Ana | linha 1<br>linha 2 |");
    session.assert_saved(
        "Q.md",
        esperado.as_bytes(),
        "a quebra vira <br> na linha da tabela e nada mais muda (nem uma linha nova na nota)",
    );
    // A célula de Ana mostra as duas linhas, uma embaixo da outra: fica mais alta que a de Bia.
    assert!(
        session.has_value("linha 1\nlinha 2"),
        "o texto editável tem a quebra"
    );
    let (alta, baixa) = (
        session.altura_da_celula("linha 1\nlinha 2"),
        session.altura_da_celula("ok"),
    );
    assert!(
        alta > baixa + 12.0,
        "a linha da tabela cresce com a quebra: {alta} contra {baixa}"
    );
    // O foco foi para a célula de baixo (o Enter de sempre): o que se digita entra lá.
    session.type_text("!");
    let depois = esperado.replace("| Bia | ok |", "| Bia | ! |");
    session.assert_saved(
        "Q.md",
        depois.as_bytes(),
        "o Enter continua descendo uma célula",
    );
}

#[test]
fn a_celula_com_br_abre_com_a_quebra_e_a_ida_e_a_volta_nao_perdem_nada() {
    let nota = NOTA.replace("pendente", "linha 1<br>linha 2");
    let mut session = abrir_ao_vivo(&nota);
    assert!(
        session.has_value("linha 1\nlinha 2"),
        "o <br> abre como quebra"
    );
    // Só abrir a célula e sair não muda o arquivo.
    session.click_value("linha 1\nlinha 2");
    session.key(NONE, egui::Key::Escape);
    session.assert_saved("Q.md", nota.as_bytes(), "abrir e sair não grava nada");
    // Escrever no fim da célula mantém a quebra (um <br> só).
    session.click_value("linha 1\nlinha 2");
    session.key(CTRL, egui::Key::End);
    session.type_text("!");
    session.assert_saved(
        "Q.md",
        nota.replace("linha 2", "linha 2!").as_bytes(),
        "editar depois da quebra",
    );
}

#[test]
fn as_variantes_do_br_abrem_como_quebra_e_viram_br_ao_gravar_a_celula() {
    let nota = "# V\n\n| a | b |\n| --- | --- |\n| 1<br/>2 | 3<br />4 |\n| 5<BR>6 | 7<br>8 |\n";
    let mut session = abrir_ao_vivo(nota);
    for valor in ["1\n2", "3\n4", "5\n6", "7\n8"] {
        assert!(session.has_value(valor), "{valor:?}");
    }
    // Sem editar, o arquivo fica como está (as variantes não são reescritas).
    session.assert_saved("Q.md", nota.as_bytes(), "só olhar não grava");
    // Editando a célula, a quebra é gravada como <br>.
    session.click_value("1\n2");
    session.key(CTRL, egui::Key::End);
    session.type_text("x");
    session.assert_saved(
        "Q.md",
        nota.replace("1<br/>2", "1<br>2x").as_bytes(),
        "a célula editada grava <br>",
    );
}

#[test]
fn br_dentro_de_crase_e_barra_escapada_nao_sao_estragados() {
    let nota = "# C\n\n| a | b |\n| --- | --- |\n| `x<br>y` z | p\\|q<br>r |\n";
    let mut session = abrir_ao_vivo(nota);
    // O <br> dentro de crase é texto de código, não quebra: abre como está.
    assert!(session.has_value("`x<br>y` z"));
    assert!(
        session.has_value("p|q\nr"),
        "a barra escapada abre sem a barra invertida"
    );
    session.click_value("`x<br>y` z");
    session.key(CTRL, egui::Key::End);
    session.type_text("!");
    session.click_value("p|q\nr");
    session.key(CTRL, egui::Key::End);
    session.type_text("!");
    session.assert_saved(
        "Q.md",
        "# C\n\n| a | b |\n| --- | --- |\n| `x<br>y` z! | p\\|q<br>r! |\n".as_bytes(),
        "o código fica literal e a barra continua escapada",
    );
}

#[test]
fn ctrl_z_desfaz_a_quebra_de_uma_vez_e_ctrl_y_a_refaz() {
    let mut session = abrir_ao_vivo(NOTA);
    session.click_value("pendente");
    session.select_all();
    session.type_text("linha 1");
    session.key(SHIFT, egui::Key::Enter);
    session.assert_saved(
        "Q.md",
        NOTA.replace("pendente", "linha 1<br>").as_bytes(),
        "a quebra entrou",
    );
    session.key(CTRL, egui::Key::Z);
    session.assert_saved(
        "Q.md",
        NOTA.replace("pendente", "linha 1").as_bytes(),
        "um Ctrl+Z tira só a quebra",
    );
    session.key(CTRL, egui::Key::Y);
    session.assert_saved(
        "Q.md",
        NOTA.replace("pendente", "linha 1<br>").as_bytes(),
        "Ctrl+Y devolve a quebra",
    );
}

#[test]
fn shift_enter_no_meio_do_texto_parte_a_celula_no_cursor_e_o_tab_segue_navegando() {
    let mut session = abrir_ao_vivo(NOTA);
    session.click_value("pendente");
    session.key(NONE, egui::Key::Home);
    for _ in 0..3 {
        session.key(NONE, egui::Key::ArrowRight);
    }
    session.key(SHIFT, egui::Key::Enter);
    session.assert_saved(
        "Q.md",
        NOTA.replace("pendente", "pen<br>dente").as_bytes(),
        "a quebra entra no cursor",
    );
    // O texto digitado depois da quebra fica na mesma célula, depois dela.
    session.type_text("X");
    session.assert_saved(
        "Q.md",
        NOTA.replace("pendente", "pen<br>Xdente").as_bytes(),
        "o foco ficou na célula",
    );
    // Tab vai para a próxima célula, como sempre.
    session.key(NONE, egui::Key::Tab);
    session.type_text("T");
    session.assert_saved(
        "Q.md",
        NOTA.replace("pendente", "pen<br>Xdente")
            .replace("| Bia |", "| T |")
            .as_bytes(),
        "o Tab continua indo para a próxima célula",
    );
}

#[test]
fn shift_enter_com_a_selecao_troca_o_trecho_selecionado_pela_quebra() {
    let mut session = abrir_ao_vivo(NOTA);
    session.click_value("pendente");
    session.select_all();
    session.key(SHIFT, egui::Key::Enter);
    session.assert_saved(
        "Q.md",
        NOTA.replace("pendente", "<br>").as_bytes(),
        "a seleção é trocada pela quebra",
    );
}

/// Grava `tabela-quebra-{claro,escuro}.png` em `RUSTIDIAN_PRINTS_DIR` (ex.:
/// `C:\dev\_wt\prints-ux\conceitos`).
#[test]
#[ignore = "gera PNGs para o dono; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_da_tabela_com_quebra_de_linha() {
    let pasta = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    );
    std::fs::create_dir_all(&pasta).expect("pasta dos prints");
    let nota = "# Compras da semana\n\nO que falta comprar, por dia.\n\n| Dia | Itens | Observação |\n| :--- | :--- | ---: |\n| Segunda | pão<br>leite<br>ovos | frios só no fim |\n| Terça | café | `<br>` literal fica como está |\n| Quarta |  |  |\n\nDepois da tabela, o texto segue.\n";
    for escuro in [false, true] {
        let mut session = Session::open_with(&[("Compras.md", nota.as_bytes())]);
        let ctx = session.app().ctx.clone();
        let aparencia = crate::theme::Appearance::from_dark(escuro);
        session.app_mut().appearance = aparencia;
        crate::theme::apply_appearance(&ctx, aparencia);
        session.app_mut().dark = escuro;
        session.harness.set_size(egui::vec2(1000.0, 560.0));
        session.open_note("Compras");
        session.command("Live preview");
        session.settle();
        // A célula da Terça recebe uma quebra feita na hora, com o cursor ainda nela.
        session.click_value("café");
        session.key(CTRL, egui::Key::End);
        session.key(SHIFT, egui::Key::Enter);
        session.type_text("sem açúcar");
        for _ in 0..8 {
            session.settle();
            std::thread::sleep(Duration::from_millis(15));
        }
        let _ = session.harness.render();
        session.settle();
        let imagem = session.harness.render().expect("renderização com wgpu");
        let arquivo = pasta.join(format!(
            "tabela-quebra-{}.png",
            if escuro { "escuro" } else { "claro" }
        ));
        imagem.save(&arquivo).expect("gravar o PNG");
        eprintln!("gravado: {}", arquivo.display());
        if !escuro {
            // A leitura mostra a mesma tabela, com as linhas uma embaixo da outra.
            session.key(NONE, egui::Key::Escape);
            session.command("Reading view");
            for _ in 0..8 {
                session.settle();
                std::thread::sleep(Duration::from_millis(15));
            }
            let _ = session.harness.render();
            session.settle();
            let imagem = session.harness.render().expect("renderização com wgpu");
            let arquivo = pasta.join("tabela-quebra-leitura-claro.png");
            imagem.save(&arquivo).expect("gravar o PNG");
            eprintln!("gravado: {}", arquivo.display());
        }
    }
}
