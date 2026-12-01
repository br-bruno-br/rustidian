//! Pendências A5 a A7 (UX v1): lista numerada sem recuo, `---` do front matter na
//! pré-visualização e link quebrado voltando para baixo da caixa de seleção. Tudo roda no
//! harness do `egui_kittest`, sem janela e sem mexer no mouse ou no teclado reais.
//!
//! As posições vêm do layout do último quadro do editor (o mesmo `Galley` que o app desenha):
//! o x de um caractere é o `pos` da linha mais o `pos` do glifo.
//!
//! Capturas (ignorado no `cargo test`):
//! `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian pend_capturas -- --ignored`

use super::*;
use std::sync::Arc;

const MARCADORES_E_NUMEROS: &str =
    "- Primeiro marcador\n- Segundo marcador\n\n1. Primeiro número\n2. Segundo número\n";

const FRONT_MATTER: &str = "---\ntags: [exemplo]\n---\n";

const TAREFA_LONGA: &str = "- [ ] Conferir os preços da vitrine nova com a Maria e depois ver o [[Tabela de preços]] inteiro, para ninguém refazer o mesmo trabalho, nem esquecer nenhum item da lista que ficou combinada na reunião de segunda, com as fotos novas, as caixas e o texto final do banner da loja\n";

impl Session {
    /// O layout do último quadro do editor e a posição dele na tela.
    fn layout_do_editor(&self) -> (Arc<egui::Galley>, egui::Pos2) {
        self.harness
            .ctx
            .data(|data| data.get_temp(egui::Id::unique("multicursor-probe")))
            .expect("o editor ainda não desenhou um quadro")
    }

    /// Abre a nota na pré-visualização ao vivo.
    fn ao_vivo(nome: &str, texto: &str) -> Session {
        let arquivo = format!("{nome}.md");
        let mut session = Session::open_with(&[(arquivo.as_str(), texto.as_bytes())]);
        session.edit(nome, "Live preview");
        session.settle();
        session
    }
}

/// O x (no layout, sem a posição da tela) do glifo `glifo` da linha `linha`.
fn x_do_glifo(galley: &egui::Galley, linha: usize, glifo: usize) -> f32 {
    let row = &galley.rows[linha];
    row.pos.x + row.glyphs[glifo].pos.x
}

/// O índice do caractere (não do byte) onde `trecho` começa em `texto`.
fn indice_do(texto: &str, trecho: &str) -> usize {
    let byte = texto.find(trecho).expect("o trecho está no texto");
    texto[..byte].chars().count()
}

/// A linha do layout onde o caractere `indice` está, com o índice do glifo dentro dela.
fn linha_do_caractere(galley: &egui::Galley, indice: usize) -> (usize, usize) {
    let mut inicio = 0;
    for (linha, row) in galley.rows.iter().enumerate() {
        let fim = inicio + row.char_count_including_newline().0;
        if indice < fim {
            return (linha, indice - inicio);
        }
        inicio = fim;
    }
    panic!("o caractere {indice} está depois da última linha");
}

#[test]
fn a5_lista_numerada_tem_o_mesmo_recuo_do_marcador_na_pre_visualizacao_ao_vivo() {
    let session = Session::ao_vivo("Listas", MARCADORES_E_NUMEROS);
    let (galley, _) = session.layout_do_editor();
    let texto = galley.text();
    // Ao vivo o "-" aparece como "•": o marcador é o primeiro caractere da nota.
    let marcador = 0;
    let numero = indice_do(texto, "1. Primeiro");
    let (linha_marcador, glifo_marcador) = linha_do_caractere(&galley, marcador);
    let (linha_numero, glifo_numero) = linha_do_caractere(&galley, numero);
    let x_marcador = x_do_glifo(&galley, linha_marcador, glifo_marcador);
    let x_numero = x_do_glifo(&galley, linha_numero, glifo_numero);
    assert!(
        x_marcador > 5.0,
        "o marcador tem recuo à esquerda ({x_marcador})"
    );
    assert!(
        (x_marcador - x_numero).abs() < 0.5,
        "o número ({x_numero}) começa no mesmo x do marcador ({x_marcador})"
    );
}

#[test]
fn a6_o_front_matter_nao_aparece_na_leitura_nem_na_pre_visualizacao_ao_vivo() {
    let nota = format!("{FRONT_MATTER}# Titulo\n\nCorpo da nota.\n");
    // Leitura: só o painel de propriedades, nunca o `---` cru.
    let mut session = Session::open_with(&[("Meta.md", nota.as_bytes())]);
    session.open_note("Meta");
    session.command("Reading view");
    session.settle();
    session.settle();
    assert!(
        session.has_label("Corpo da nota"),
        "a leitura mostra o corpo"
    );
    assert!(
        !session.has_label("---"),
        "a leitura não mostra o `---` do front matter"
    );
    assert!(
        !session.has_label("tags: [exemplo]"),
        "a leitura não mostra o YAML cru"
    );
    // Ao vivo: o trecho do front matter fica transparente e sem largura.
    let session = Session::ao_vivo("Meta", &nota);
    let (galley, _) = session.layout_do_editor();
    let ate = FRONT_MATTER.len();
    let mut conferidas = 0;
    for section in &galley.job.sections {
        if section.byte_range.start.0 < ate {
            conferidas += 1;
            assert_eq!(
                section.format.color,
                egui::Color32::TRANSPARENT,
                "o front matter está escondido ao vivo"
            );
            assert!(
                section.format.font_id.size < 0.1,
                "o front matter não ocupa largura ao vivo"
            );
        }
    }
    assert!(conferidas > 0, "o layout tem trechos do front matter");
}

#[test]
fn a7_a_linha_quebrada_da_tarefa_volta_para_baixo_do_texto_e_nao_da_caixa() {
    let session = Session::ao_vivo("Tarefa", TAREFA_LONGA);
    let (galley, _) = session.layout_do_editor();
    assert!(
        galley.rows.len() >= 2,
        "a tarefa longa quebra em mais de uma linha ({} linha)",
        galley.rows.len()
    );
    let texto = galley.text();
    let primeira = indice_do(texto, "Conferir");
    let (linha, glifo) = linha_do_caractere(&galley, primeira);
    assert_eq!(linha, 0);
    let x_texto = x_do_glifo(&galley, 0, glifo);
    // A última linha, vazia (depois da quebra de linha final), não tem glifo.
    let continuacoes: Vec<usize> = (1..galley.rows.len())
        .filter(|linha| !galley.rows[*linha].glyphs.is_empty())
        .collect();
    assert!(
        !continuacoes.is_empty(),
        "a tarefa longa tem linhas seguintes"
    );
    for continuacao in continuacoes {
        let x = x_do_glifo(&galley, continuacao, 0);
        assert!(
            (x - x_texto).abs() < 1.0,
            "a linha {continuacao} começa em x={x}, o texto da tarefa em x={x_texto}"
        );
    }
    // O cursor na linha vazia depois da quebra final fica na margem, não no recuo da tarefa.
    let ultima = galley.rows.last().expect("o layout tem linhas");
    assert!(ultima.glyphs.is_empty() && ultima.pos.x < 1.0);
}

#[test]
#[ignore = "gera as capturas das pendências A5 a A7; precisa de RUSTIDIAN_PRINTS_DIR"]
fn pend_capturas() {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    );
    std::fs::create_dir_all(&dir).expect("pasta das capturas");
    let nota = "---\ntags: [exemplo]\n---\n# Lista\n\n- Primeiro marcador\n- Segundo marcador\n\n1. Primeiro número\n2. Segundo número\n3. Terceiro número\n\n- [ ] Conferir os preços da vitrine nova com a Maria e depois ver o [[Tabela de preços]] inteiro, para ninguém refazer o mesmo trabalho\n";
    for (modo, nome) in [("Live preview", "live"), ("Reading view", "leitura")] {
        let mut session = Session::open_with(&[("Lista.md", nota.as_bytes())]);
        session.open_note("Lista");
        session.command(modo);
        session.settle();
        session.settle();
        // Duas renderizações: a primeira põe no atlas as letras que acabaram de aparecer.
        let _ = session.harness.render();
        session.settle();
        let image = session.harness.render().expect("renderização com wgpu");
        image
            .save(dir.join(format!("{nome}.png")))
            .expect("gravar o PNG");
    }
}
