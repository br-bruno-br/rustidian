//! Conceitos, item 19: arrastar blocos com o mouse. A alça "⋮⋮" aparece na margem do bloco sob o
//! mouse (só na pré-visualização ao vivo); segurá-la e arrastar mostra a guia, soltar move o texto
//! do bloco numa operação só do desfazer, Esc ou soltar fora cancela. Tudo com o mouse "de
//! verdade" do harness: o ponteiro desce na alça, anda quadro a quadro e sobe.
//!
//! As capturas (`#[ignore]`) saem no meio do arrasto:
//! `cargo test --bin rustidian arrastar_prints -- --ignored` grava em
//! `RUSTIDIAN_PRINTS_DIR` (ou em `C:/dev/_wt/prints-ux/conceitos`).

use super::edicao::NONE;
use super::*;
use egui_kittest::kittest::Queryable;
use std::sync::Arc;

const ALCA: &str = "Arrastar bloco";
const ALT: egui::Modifiers = egui::Modifiers::ALT;

const NOTA: &str = "# Arrastar\n\nPrimeiro parágrafo.\n\nSegundo parágrafo.\n\nTerceiro parágrafo.\n\n- item um\n  - subitem\n- item dois\n\n> citação\n";

impl Session {
    /// A nota `texto` aberta na pré-visualização ao vivo, o mouse parado fora do texto.
    fn arrasto(texto: &str) -> Session {
        let mut session = Session::open_with(&[("Arrasto.md", texto.as_bytes())]);
        session.edit("Arrasto", "Live preview");
        session
            .harness
            .event(egui::Event::PointerMoved(egui::pos2(2.0, 2.0)));
        session.settle();
        session
    }

    /// Onde o caractere `index` está na tela, pelo layout do último quadro do editor.
    fn ponto(&self, index: usize) -> egui::Pos2 {
        let (galley, origin): (Arc<egui::Galley>, egui::Pos2) = self
            .harness
            .ctx
            .data(|data| data.get_temp(egui::Id::unique("multicursor-probe")))
            .expect("o editor ainda não desenhou um quadro");
        let caret = galley.pos_from_cursor(egui::text::CCursor::new(index));
        origin + caret.center().to_vec2() + egui::vec2(0.5, 0.0)
    }

    /// O ponto do começo do `trecho` na nota aberta.
    fn em(&self, trecho: &str) -> egui::Pos2 {
        self.ponto(caractere(&self.active_text(), trecho) + 1)
    }

    fn mover_mouse(&mut self, pos: egui::Pos2) {
        self.harness.event(egui::Event::PointerMoved(pos));
        self.harness.step();
        self.settle();
    }

    /// O retângulo da alça na tela, se ela aparece.
    fn alca(&self) -> Option<egui::Rect> {
        self.harness
            .query_all_by_label(ALCA)
            .next()
            .map(|node| node.rect())
    }

    fn botao(&mut self, pos: egui::Pos2, pressed: bool, modifiers: egui::Modifiers) {
        self.harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        });
        self.harness.step();
    }

    /// Passa o mouse no `trecho`, pega a alça que aparece e anda com ela até `alvo` em passos de
    /// quadro, sem soltar. Devolve a posição da alça.
    fn pegar_e_levar(&mut self, trecho: &str, alvo: egui::Pos2) -> egui::Pos2 {
        let ponto = self.em(trecho);
        self.mover_mouse(ponto);
        let alca = self
            .alca()
            .unwrap_or_else(|| panic!("a alça não apareceu sobre {trecho:?}"))
            .center();
        self.mover_mouse(alca);
        self.botao(alca, true, NONE);
        for passo in 1..=10 {
            let t = passo as f32 / 10.0;
            self.harness
                .event(egui::Event::PointerMoved(alca + (alvo - alca) * t));
            self.harness.step();
        }
        self.settle();
        alca
    }

    fn soltar(&mut self, pos: egui::Pos2) {
        self.botao(pos, false, NONE);
        self.settle();
    }

    fn arrastar(&mut self, trecho: &str, alvo: egui::Pos2) {
        self.pegar_e_levar(trecho, alvo);
        self.soltar(alvo);
    }

    fn selecao_movida(&self) -> Option<std::ops::Range<usize>> {
        let app = self.app();
        app.editor.selected_chars(app.tabs.get(app.active)?)
    }

    fn clique(&mut self, pos: egui::Pos2, modifiers: egui::Modifiers) {
        self.harness.event(egui::Event::PointerMoved(pos));
        self.harness.step();
        if modifiers != NONE {
            self.harness.event(egui::Event::ModifiersChanged(modifiers));
        }
        for pressed in [true, false] {
            self.botao(pos, pressed, modifiers);
        }
        if modifiers != NONE {
            self.harness.event(egui::Event::ModifiersChanged(NONE));
        }
        self.settle();
    }
}

/// O índice, em caracteres, do começo de `trecho` em `texto`.
fn caractere(texto: &str, trecho: &str) -> usize {
    let byte = texto
        .find(trecho)
        .unwrap_or_else(|| panic!("{trecho:?} não está em {texto:?}"));
    texto[..byte].chars().count()
}

/// Um ponto acima do meio da linha do `trecho`, na altura do título (o topo da nota).
fn no_topo(session: &Session) -> egui::Pos2 {
    let titulo = session.ponto(1);
    egui::pos2(titulo.x + 30.0, titulo.y)
}

#[test]
fn a_alca_aparece_com_o_mouse_sobre_o_bloco_e_some_sem_ele() {
    let mut session = Session::arrasto(NOTA);
    assert!(session.alca().is_none(), "sem o mouse sobre a nota");
    let segundo = session.em("Segundo");
    session.mover_mouse(segundo);
    let alca = session.alca().expect("a alça aparece sobre o parágrafo");
    // Na margem: à esquerda do texto, sem cobri-lo, na altura da primeira linha do bloco.
    assert!(
        alca.max.x < segundo.x,
        "{alca:?} cobre o texto em {segundo:?}"
    );
    assert!((alca.center().y - segundo.y).abs() < 12.0, "{alca:?}");
    // Outro bloco, outra alça.
    let terceiro = session.em("Terceiro");
    session.mover_mouse(terceiro);
    let outra = session.alca().expect("a alça do outro bloco");
    assert!(outra.center().y > alca.center().y + 20.0, "{outra:?}");
    // O mouse fora da nota (no canto da janela) e a alça vai embora.
    session.mover_mouse(egui::pos2(2.0, 2.0));
    assert!(session.alca().is_none(), "o mouse saiu");
    assert_eq!(session.active_text(), NOTA, "passar o mouse não muda nada");
}

#[test]
fn a_alca_tambem_aparece_nos_titulos_listas_citacao_e_subitens() {
    let mut session = Session::arrasto(NOTA);
    for trecho in ["Arrastar", "item um", "subitem", "item dois", "citação"] {
        session.mover_mouse(egui::pos2(2.0, 2.0));
        let ponto = session.em(trecho);
        session.mover_mouse(ponto);
        let alca = session
            .alca()
            .unwrap_or_else(|| panic!("sem alça sobre {trecho:?}"));
        assert!(alca.max.x < ponto.x, "{trecho:?}: {alca:?} cobre o texto");
    }
}

#[test]
fn a_alca_nao_aparece_no_editor_de_codigo_fonte() {
    let mut session = Session::open_with(&[("Arrasto.md", NOTA.as_bytes())]);
    session.edit("Arrasto", "Source editing");
    let ponto = session.em("Segundo");
    session.mover_mouse(ponto);
    assert!(session.alca().is_none());
}

#[test]
fn arrastar_o_terceiro_paragrafo_para_o_topo_move_o_texto_e_um_ctrl_z_volta() {
    let mut session = Session::arrasto(NOTA);
    let topo = no_topo(&session);
    session.arrastar("Terceiro", topo);
    let esperado = "Terceiro parágrafo.\n\n# Arrastar\n\nPrimeiro parágrafo.\n\nSegundo parágrafo.\n\n- item um\n  - subitem\n- item dois\n\n> citação\n";
    assert_eq!(session.active_text(), esperado);
    // A seleção cobre o bloco movido.
    let movido = "Terceiro parágrafo.".chars().count();
    assert_eq!(session.selecao_movida(), Some(0..movido));
    // É uma edição como as outras: o Ctrl+S grava os bytes do texto novo.
    session.assert_saved("Arrasto.md", esperado.as_bytes(), "salvou o movimento");
    // Um Ctrl+Z desfaz tudo.
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), NOTA, "um Ctrl+Z devolve o texto");
    // E o Ctrl+Y (refazer) leva de novo.
    session.key(CTRL, egui::Key::Y);
    assert_eq!(session.active_text(), esperado, "Ctrl+Y refaz o movimento");
}

#[test]
fn arrastar_para_o_meio_poe_o_bloco_entre_os_outros_com_uma_linha_em_branco() {
    let mut session = Session::arrasto(NOTA);
    // Entre o Primeiro e o Segundo: o ponteiro na altura da linha do Segundo, um pouco acima.
    let segundo = session.em("Segundo");
    session.arrastar("Terceiro", egui::pos2(segundo.x + 20.0, segundo.y - 6.0));
    assert_eq!(
        session.active_text(),
        "# Arrastar\n\nPrimeiro parágrafo.\n\nTerceiro parágrafo.\n\nSegundo parágrafo.\n\n- item um\n  - subitem\n- item dois\n\n> citação\n"
    );
}

#[test]
fn arrastar_um_item_leva_os_subitens_e_para_o_fim_vai_depois_da_citacao() {
    let mut session = Session::arrasto(NOTA);
    let topo = no_topo(&session);
    session.arrastar("item um", topo);
    assert_eq!(
        session.active_text(),
        "- item um\n  - subitem\n\n# Arrastar\n\nPrimeiro parágrafo.\n\nSegundo parágrafo.\n\nTerceiro parágrafo.\n\n- item dois\n\n> citação\n"
    );
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), NOTA);
}

#[test]
fn o_front_matter_fica_onde_estava() {
    let nota = "---\ntitle: Teste\ntags: [a]\n---\n\nUm\n\nDois\n\nTrês\n";
    let mut session = Session::arrasto(nota);
    let alvo = session.em("Um");
    session.arrastar("Três", egui::pos2(alvo.x + 20.0, alvo.y));
    assert_eq!(
        session.active_text(),
        "---\ntitle: Teste\ntags: [a]\n---\n\nTrês\n\nUm\n\nDois\n"
    );
}

#[test]
fn esc_durante_o_arrasto_cancela() {
    let mut session = Session::arrasto(NOTA);
    let topo = no_topo(&session);
    session.pegar_e_levar("Terceiro", topo);
    session.key(NONE, egui::Key::Escape);
    session.soltar(topo);
    assert_eq!(session.active_text(), NOTA, "Esc cancela o movimento");
    // E o mouse continua livre: um arrasto novo funciona.
    session.arrastar("Terceiro", topo);
    assert!(
        session
            .active_text()
            .starts_with("Terceiro parágrafo.\n\n# Arrastar")
    );
}

#[test]
fn soltar_fora_do_editor_cancela() {
    let mut session = Session::arrasto(NOTA);
    // Bem fora da janela, à direita.
    session.arrastar("Terceiro", egui::pos2(3000.0, 300.0));
    assert_eq!(session.active_text(), NOTA);
    // Soltar na própria alça, sem andar, também não mexe em nada.
    let ponto = session.em("Terceiro");
    session.mover_mouse(ponto);
    let alca = session.alca().expect("a alça").center();
    session.clique(alca, NONE);
    assert_eq!(session.active_text(), NOTA);
}

#[test]
fn alt_clique_ainda_cria_o_segundo_cursor_com_a_alca_na_tela() {
    let mut session = Session::arrasto(NOTA);
    session.key(CTRL, egui::Key::Home);
    // O mouse sobre o Primeiro: a alça está à vista.
    let primeiro = session.em("Primeiro");
    session.mover_mouse(primeiro);
    assert!(session.alca().is_some());
    let segundo = session.em("Segundo");
    session.clique(segundo, ALT);
    assert_eq!(session.app().editor.multi_cursor_count(), 2);
    assert_eq!(session.active_text(), NOTA);
    // Com o Alt apertado a alça não se mostra (não rouba o clique).
    session.harness.event(egui::Event::ModifiersChanged(ALT));
    session.mover_mouse(session.em("Terceiro"));
    assert!(session.alca().is_none(), "com Alt a alça fica fora");
    session.harness.event(egui::Event::ModifiersChanged(NONE));
    session.settle();
}

#[test]
fn a_alca_nao_fica_sobre_as_setas_de_dobra_nem_sobre_o_texto() {
    for (largura, nome) in [(1700.0, "largo"), (860.0, "estreito")] {
        let mut session = Session::arrasto(NOTA);
        session.harness.set_size(egui::vec2(largura, 800.0));
        session.settle();
        session.settle();
        // O título tem seção para dobrar: a seta dele e a alça dividem a margem. Com a margem larga
        // a alça fica à esquerda da seta; na estreita ela cobre a seta (que some enquanto a alça
        // está lá), então só a margem larga exige que não se toquem.
        let titulo = session.ponto(1);
        session.mover_mouse(titulo);
        let alca = session.alca().unwrap_or_else(|| panic!("{nome}: sem alça"));
        let seta = session
            .harness
            .query_all_by_label("Recolher seção")
            .next()
            .map(|node| node.rect())
            .unwrap_or_else(|| panic!("{nome}: sem seta de dobra"));
        assert!(
            largura < 1000.0 || !alca.intersects(seta),
            "{nome}: a alça {alca:?} cobre a seta {seta:?}"
        );
        assert!(alca.max.x <= titulo.x, "{nome}: a alça cobre o texto");
        let item = session.em("item um");
        session.mover_mouse(item);
        let alca_item = session.alca().unwrap_or_else(|| panic!("{nome}: sem alça"));
        let seta_item = session
            .harness
            .query_all_by_label("Recolher item da lista")
            .next()
            .map(|node| node.rect())
            .unwrap_or_else(|| panic!("{nome}: sem seta do item"));
        assert!(
            largura < 1000.0 || !alca_item.intersects(seta_item),
            "{nome}: a alça {alca_item:?} cobre a seta {seta_item:?}"
        );
        // Arrastar vale nos dois tamanhos.
        let topo = no_topo(&session);
        session.arrastar("Segundo", topo);
        assert!(
            session
                .active_text()
                .starts_with("Segundo parágrafo.\n\n# Arrastar"),
            "{nome}: {:?}",
            session.active_text()
        );
    }
}

#[test]
fn a_1280_a_alca_tem_ao_menos_9_de_largura_e_4_de_vao_ate_o_texto() {
    let mut session = Session::arrasto(NOTA);
    session.harness.set_size(egui::vec2(1280.0, 800.0));
    session.settle();
    session.settle();
    // Parágrafo (sem seta de dobra) e título (com seta): a alça é grande o bastante para pegar e
    // fica longe da primeira letra, mesmo na margem de 24 pontos.
    for trecho in ["Primeiro", "Arrastar"] {
        session.mover_mouse(egui::pos2(2.0, 2.0));
        let letra = session.ponto(caractere(&session.active_text(), trecho));
        session.mover_mouse(session.em(trecho));
        let alca = session
            .alca()
            .unwrap_or_else(|| panic!("sem alça sobre {trecho:?}"));
        assert!(alca.width() >= 9.0, "{trecho:?}: alça estreita {alca:?}");
        assert!(
            alca.max.x + 4.0 <= letra.x,
            "{trecho:?}: a alça {alca:?} está a menos de 4 pontos da letra em {letra:?}"
        );
        // E dentro da nota: não vaza para a barra lateral.
        assert!(alca.min.x >= 349.0, "{trecho:?}: {alca:?} vaza da nota");
    }
}

#[test]
fn clicar_no_lugar_da_seta_coberta_pela_alca_ainda_dobra_a_secao() {
    let mut session = Session::arrasto(NOTA);
    session.harness.set_size(egui::vec2(1280.0, 800.0));
    session.settle();
    session.settle();
    let titulo = session.ponto(1);
    session.mover_mouse(titulo);
    let seta = session
        .harness
        .query_all_by_label("Recolher seção")
        .next()
        .map(|node| node.rect())
        .expect("a seta de dobra");
    session.mover_mouse(seta.center());
    session.clique(seta.center(), NONE);
    assert!(
        session
            .harness
            .query_all_by_label("Expandir seção")
            .next()
            .is_some(),
        "o clique no lugar da seta devia dobrar a seção"
    );
    assert_eq!(session.active_text(), NOTA, "dobrar não muda o texto");
}

#[test]
fn perto_da_borda_de_baixo_a_nota_rola_sozinha() {
    let mut nota = String::from("# Longa\n\n");
    for n in 1..=120 {
        nota.push_str(&format!("Parágrafo número {n}.\n\n"));
    }
    let mut session = Session::arrasto(&nota);
    session.key(CTRL, egui::Key::Home);
    let antes = session.ponto(1).y;
    // Pega o primeiro parágrafo e leva o ponteiro até a borda de baixo da área da nota.
    let primeiro = session.em("Parágrafo número 1.");
    session.mover_mouse(primeiro);
    let alca = session.alca().expect("a alça").center();
    session.mover_mouse(alca);
    session.botao(alca, true, NONE);
    let borda = egui::pos2(alca.x + 100.0, 790.0);
    for passo in 1..=6 {
        let t = passo as f32 / 6.0;
        session
            .harness
            .event(egui::Event::PointerMoved(alca + (borda - alca) * t));
        session.harness.step();
    }
    for _ in 0..40 {
        session.harness.step();
    }
    let depois = session.ponto(1).y;
    assert!(
        depois < antes - 100.0,
        "a nota devia ter rolado: {antes} -> {depois}"
    );
    session.soltar(borda);
}

// ---------------------------------------------------------------- capturas

fn pasta_das_capturas() -> PathBuf {
    let dir = std::env::var_os("RUSTIDIAN_PRINTS_DIR").map_or_else(
        || PathBuf::from("C:/dev/_wt/prints-ux/conceitos"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&dir).expect("pasta das capturas");
    dir
}

fn capturar(session: &mut Session, arquivo: &Path) {
    session.settle();
    // Duas renderizações: a primeira põe no atlas as letras que acabaram de aparecer.
    let _ = session.harness.render();
    session.settle();
    let image = session.harness.render().expect("renderização com wgpu");
    image.save(arquivo).expect("gravar o PNG");
    eprintln!("gravado: {}", arquivo.display());
}

/// Grava a tela inteira e, ao lado, um recorte ampliado (5x, pixels nítidos) em volta de `foco`.
fn capturar_com_zoom(session: &mut Session, arquivo: &Path, foco: egui::Pos2) {
    session.settle();
    let _ = session.harness.render();
    session.settle();
    let image = session.harness.render().expect("renderização com wgpu");
    image.save(arquivo).expect("gravar o PNG");
    let (largura, altura) = (130u32, 70u32);
    let x = (foco.x as u32).saturating_sub(largura / 2);
    let y = (foco.y as u32).saturating_sub(altura / 2);
    let recorte = image::imageops::crop_imm(&image, x, y, largura, altura).to_image();
    let ampliado = image::imageops::resize(
        &recorte,
        largura * 5,
        altura * 5,
        image::imageops::FilterType::Nearest,
    );
    let zoom = arquivo.with_file_name(format!(
        "{}-zoom.png",
        arquivo.file_stem().unwrap().to_string_lossy()
    ));
    ampliado.save(&zoom).expect("gravar o PNG ampliado");
    eprintln!("gravado: {} e {}", arquivo.display(), zoom.display());
}

/// No meio do arrasto: a alça do terceiro parágrafo na mão, a guia entre o primeiro e o segundo
/// e o bloco destacado.
fn arrasto_a_meio(dark: bool, largura: f32) -> Session {
    let mut session = Session::arrasto(NOTA);
    session.harness.set_size(egui::vec2(largura, 800.0));
    let ctx = session.app().ctx.clone();
    let appearance = crate::theme::Appearance::from_dark(dark);
    session.app_mut().appearance = appearance;
    crate::theme::apply_appearance(&ctx, appearance);
    session.app_mut().dark = dark;
    session.settle();
    let segundo = session.em("Segundo");
    session.pegar_e_levar("Terceiro", egui::pos2(segundo.x + 20.0, segundo.y - 6.0));
    for _ in 0..5 {
        session.harness.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    session
}

#[test]
#[ignore = "UX: gera as capturas do arrasto de blocos; use RUSTIDIAN_PRINTS_DIR"]
fn arrastar_prints() {
    let dir = pasta_das_capturas();
    for (dark, nome) in [(false, "claro"), (true, "escuro")] {
        let mut session = arrasto_a_meio(dark, 1280.0);
        let alca = session
            .alca()
            .map_or(egui::pos2(366.0, 416.0), |r| r.center());
        capturar_com_zoom(
            &mut session,
            &dir.join(format!("arrastar-{nome}.png")),
            alca,
        );
        // Sem arrastar: a alça no parágrafo, no título (cobre a seta) e no item com subitens.
        for (trecho, quem) in [
            ("Primeiro", "paragrafo"),
            ("Arrastar", "titulo"),
            ("item um", "item"),
        ] {
            let mut session = Session::arrasto(NOTA);
            session.harness.set_size(egui::vec2(1280.0, 800.0));
            let ctx = session.app().ctx.clone();
            let appearance = crate::theme::Appearance::from_dark(dark);
            session.app_mut().appearance = appearance;
            crate::theme::apply_appearance(&ctx, appearance);
            session.app_mut().dark = dark;
            session.settle();
            let ponto = session.em(trecho);
            session.mover_mouse(ponto);
            let alca = session.alca().expect("a alça").center();
            capturar_com_zoom(
                &mut session,
                &dir.join(format!("arrastar-alca-{quem}-{nome}.png")),
                alca,
            );
        }
    }
    // A margem larga: a alça fica à esquerda das setas de dobra.
    let mut session = arrasto_a_meio(false, 1700.0);
    capturar(&mut session, &dir.join("arrastar-claro-largo.png"));
}
