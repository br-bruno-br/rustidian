//! Conceitos, item 14: dobrar itens de lista no editor, com o clique real no triângulo.
//!
//! Dobrar é só visual: o que some da tela continua nos bytes (do app e do disco). O estado é o
//! mesmo conjunto das seções (`editing-folds`), com chaves `li:<texto>:<n>`.

use super::*;

const MODES: [&str; 2] = ["Source editing", "Live preview"];

const LISTA: &str = "# Lista\n\n- Pai\n  - Filho um\n  - Filho dois\n- [ ] Tarefa\n  continuação da tarefa\n  - Subtarefa\n1. Numerado\n   1. Neto\n- Solto\n\nFim da lista\n";

const DOBRAR: &str = "Recolher item da lista";
const EXPANDIR: &str = "Expandir item da lista";

impl Session {
    fn itens_dobraveis(&self) -> usize {
        self.harness.query_all_by_label(DOBRAR).count()
    }

    fn itens_dobrados(&self) -> usize {
        self.harness.query_all_by_label(EXPANDIR).count()
    }

    fn clicar_item(&mut self, rotulo: &str, nth: usize) {
        {
            let nodes: Vec<_> = self.harness.query_all_by_label(rotulo).collect();
            nodes
                .get(nth)
                .unwrap_or_else(|| panic!("não há o {nth}º {rotulo:?}"))
                .click();
        }
        self.settle();
    }

    /// O texto das linhas que têm altura na tela (as dobradas ficam com altura zero).
    fn na_tela(&self) -> String {
        self.app().editor.visible_text()
    }

    #[track_caller]
    fn confere_tela(&self, mostra: &[&str], esconde: &[&str], quando: &str) {
        let tela = self.na_tela();
        for texto in mostra {
            assert!(
                tela.contains(texto),
                "{quando}: falta {texto:?} em {tela:?}"
            );
        }
        for texto in esconde {
            assert!(
                !tela.contains(texto),
                "{quando}: {texto:?} devia estar escondido em {tela:?}"
            );
        }
    }
}

#[test]
fn clicar_no_triangulo_recolhe_os_subitens_sem_mudar_os_bytes() {
    for mode in MODES {
        let mut session = Session::open_with(&[("Lista.md", LISTA.as_bytes())]);
        session.edit("Lista", mode);
        // Pai, Tarefa e Numerado têm o que dobrar; os demais itens não.
        assert_eq!(session.itens_dobraveis(), 3, "{mode}");
        assert_eq!(session.itens_dobrados(), 0, "{mode}");
        session.confere_tela(
            &["Filho um", "Filho dois", "continuação", "Subtarefa", "Neto"],
            &[],
            mode,
        );

        session.clicar_item(DOBRAR, 0);
        assert_eq!(session.itens_dobrados(), 1, "{mode}: Pai dobrado");
        session.confere_tela(
            &["Pai", "Tarefa", "Subtarefa", "Solto"],
            &["Filho um", "Filho dois"],
            mode,
        );

        // O próximo "Recolher" já é a tarefa: leva a continuação e o subitem.
        session.clicar_item(DOBRAR, 0);
        session.clicar_item(DOBRAR, 0);
        assert_eq!(session.itens_dobrados(), 3, "{mode}");
        session.confere_tela(
            &["Pai", "Tarefa", "Numerado", "Solto", "Fim da lista"],
            &["Filho um", "Filho dois", "continuação", "Subtarefa", "Neto"],
            mode,
        );

        // Desdobrar o Pai devolve só os filhos dele.
        session.clicar_item(EXPANDIR, 0);
        assert_eq!(session.itens_dobrados(), 2, "{mode}");
        session.confere_tela(
            &["Filho um", "Filho dois"],
            &["continuação", "Subtarefa", "Neto"],
            mode,
        );

        assert_eq!(session.active_text(), LISTA, "{mode}: o texto é o mesmo");
        assert_eq!(
            std::fs::read(session.path("Lista.md")).unwrap(),
            LISTA.as_bytes(),
            "{mode}: dobrar nunca grava"
        );
    }
}

#[test]
fn o_cursor_entrando_na_parte_recolhida_desdobra_o_item() {
    for mode in MODES {
        let mut session = Session::open_with(&[("Lista.md", LISTA.as_bytes())]);
        session.edit("Lista", mode);
        session.clicar_item(DOBRAR, 0);
        session.clicar_item(DOBRAR, 0);
        assert_eq!(session.itens_dobrados(), 2, "{mode}");

        // Ir até um texto escondido (busca, ir para a linha, link) abre só o item dele.
        let alvo = LISTA.find("Filho dois").unwrap();
        session.app_mut().editor.jump = Some(LISTA[..alvo].chars().count());
        session.settle();
        assert_eq!(session.itens_dobrados(), 1, "{mode}: só o Pai abriu");
        session.confere_tela(
            &["Filho dois"],
            &["continuação", "Subtarefa"],
            &format!("{mode}: depois do salto"),
        );
        assert_eq!(
            std::fs::read(session.path("Lista.md")).unwrap(),
            LISTA.as_bytes()
        );
    }
}

#[test]
fn ctrl_end_numa_lista_dobrada_no_fim_da_nota_abre_o_item() {
    const FIM: &str = "# Fim\n\n- Pai\n  - Último filho";
    for mode in MODES {
        let mut session = Session::open_with(&[("Fim.md", FIM.as_bytes())]);
        session.edit("Fim", mode);
        session.key(CTRL, egui::Key::Home);
        session.clicar_item(DOBRAR, 0);
        assert_eq!(session.itens_dobrados(), 1, "{mode}");
        session.confere_tela(&["Pai"], &["Último filho"], mode);
        session.key(CTRL, egui::Key::End);
        assert_eq!(session.itens_dobrados(), 0, "{mode}: o cursor chegou lá");
        session.confere_tela(&["Pai", "Último filho"], &[], mode);
        assert_eq!(
            std::fs::read(session.path("Fim.md")).unwrap(),
            FIM.as_bytes()
        );
    }
}

#[test]
fn editar_acima_de_um_item_dobrado_nao_faz_a_dobra_pular() {
    let mut session = Session::open_with(&[("Lista.md", LISTA.as_bytes())]);
    session.edit("Lista", "Source editing");
    session.clicar_item(DOBRAR, 1);
    assert_eq!(session.itens_dobrados(), 1);
    session.confere_tela(
        &["Pai", "Filho um", "Neto"],
        &["continuação", "Subtarefa"],
        "dobrada a tarefa",
    );

    session.key(CTRL, egui::Key::Home);
    session.type_text("Acima\n\n- novo\n  - filho novo\n");
    // O item novo também dobra, mas a tarefa segue sendo a dobrada.
    assert_eq!(session.itens_dobrados(), 1, "a dobra sobrevive à edição");
    session.confere_tela(
        &["Filho um", "filho novo"],
        &["continuação"],
        "depois de editar acima",
    );
    let esperado = format!("Acima\n\n- novo\n  - filho novo\n{LISTA}");
    session.assert_saved(
        "Lista.md",
        esperado.as_bytes(),
        "o texto escondido fica nos bytes",
    );
}

// ------------------------------------------------------------------------------ captura

const CAPTURA: &str = "## Lista aberta
- Mercado
  - Frutas
  - Pão e leite
    - integral
- [ ] Ligar para o fornecedor
  - Pedir o orçamento
  - Confirmar o prazo

## Lista recolhida
- Reunião de sexta
  - Levar o relatório
  - Revisar os números
- [x] Enviar a proposta
  - Anexar a tabela
1. Primeiro passo
   1. Detalhe do primeiro
2. Segundo passo
";

/// Grava `dobrar-listas-claro.png` e `dobrar-listas-escuro.png` na pasta de
/// `RUSTIDIAN_PRINTS_DIR` (ex.: `C:\dev\_wt\prints-ux\conceitos`): uma lista aberta, com o
/// triângulo sob o mouse, e outra recolhida.
#[test]
#[ignore = "gera PNGs para o dono; precisa de RUSTIDIAN_PRINTS_DIR"]
fn dobrar_listas_prints() {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    );
    std::fs::create_dir_all(&dir).expect("pasta dos prints");
    for dark in [false, true] {
        let mut session = Session::open_with(&[("Plano.md", CAPTURA.as_bytes())]);
        let ctx = session.app().ctx.clone();
        let appearance = crate::theme::Appearance::from_dark(dark);
        session.app_mut().appearance = appearance;
        crate::theme::apply_appearance(&ctx, appearance);
        session.app_mut().dark = dark;
        session.settle();
        session.open_note("Plano");
        session.command("Live preview");
        session.settle();
        // Na ordem da nota: Mercado, Pão e leite, Ligar, Reunião, Enviar, Primeiro passo.
        for _ in 0..3 {
            session.clicar_item(DOBRAR, 3);
        }
        assert_eq!(session.itens_dobrados(), 3);
        // O mouse sobre o Mercado mostra o triângulo da linha.
        let ponto = {
            let nodes: Vec<_> = session.harness.query_all_by_label(DOBRAR).collect();
            nodes[0].rect().center()
        };
        // Sobre a linha, ao lado do triângulo, para o aviso do botão não cobrir o texto.
        session
            .harness
            .event(egui::Event::PointerMoved(ponto + egui::vec2(200.0, 0.0)));
        session.settle();
        let nome = format!(
            "dobrar-listas-{}.png",
            if dark { "escuro" } else { "claro" }
        );
        let _ = session.harness.render();
        session.settle();
        let image = session.harness.render().expect("renderização com wgpu");
        image.save(dir.join(&nome)).expect("gravar o PNG");
        eprintln!("gravado: {}", dir.join(&nome).display());
    }
}
