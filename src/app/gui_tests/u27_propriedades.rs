//! Painel de propriedades: valor que é `[[link]]` vira link, e editar troca só as linhas daquela
//! propriedade.

use super::edicao::Step;
use super::*;
use egui_kittest::kittest::NodeT;

const NOTA: &str = "---\n# comentário\nsobre: \"[[Second|a segunda]]\" # fica\n\nveja:\n  - \"[[Alpha#Alpha]]\"\n  - texto\nmisto: \"ver [[Second]]\"\n---\n\nCorpo.\n";

fn propriedades(nota: &str) -> Session {
    let mut session = Session::open_with(&[
        ("Props.md", nota.as_bytes()),
        ("Quadro.canvas", b"{\"nodes\":[],\"edges\":[]}"),
    ]);
    session.app_mut().show_left = false;
    session.app_mut().show_right = false;
    session.open_note("Props");
    session.command("Live preview");
    session.settle();
    session
}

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

fn caminho_ativo(session: &Session) -> &Path {
    &session.app().tabs[session.app().active].document.path
}

#[test]
fn so_o_valor_que_e_um_link_vira_link_e_o_arquivo_nao_muda() {
    let mut session = propriedades(NOTA);
    assert_eq!(links(&session), ["Alpha#Alpha", "a segunda"]);
    assert_eq!(session.active_text(), NOTA);
    session.assert_saved("Props.md", NOTA.as_bytes(), "só exibir não muda o YAML");
}

#[test]
fn clicar_no_link_da_propriedade_abre_a_nota() {
    let mut session = propriedades(NOTA);
    session.harness.get_by_label("a segunda").click();
    session.settle();
    session.settle();
    assert_eq!(caminho_ativo(&session), Path::new("Second.md"));
}

#[test]
fn botao_do_meio_abre_o_link_em_nova_aba() {
    let mut session = propriedades(NOTA);
    let abas = session.app().tabs.len();
    session
        .harness
        .get_by_label("a segunda")
        .click_button(egui::PointerButton::Middle);
    session.settle();
    session.settle();
    assert_eq!(session.app().tabs.len(), abas + 1);
    assert_eq!(caminho_ativo(&session), Path::new("Second.md"));
}

#[test]
fn editar_pelo_botao_troca_so_a_linha_da_propriedade() {
    let mut session = propriedades(NOTA);
    // O primeiro botão de editar é o da primeira propriedade com link.
    session.click_label("Editar o link");
    session.settle();
    session.key(CTRL, egui::Key::A);
    session.type_text("[[Alpha|outra]]");
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.settle();
    assert_eq!(links(&session), ["Alpha#Alpha", "outra"]);
    let esperado = NOTA.replace(
        "sobre: \"[[Second|a segunda]]\" # fica",
        "sobre: '[[Alpha|outra]]' # fica",
    );
    session.assert_saved("Props.md", esperado.as_bytes(), "só a linha editada muda");
}

#[test]
fn edicao_que_mexeria_no_resto_e_recusada_com_aviso() {
    let nota = "---\nlista:\n- primeiro\n# meio\n- segundo\n---\n\nCorpo.\n";
    let mut session = propriedades(nota);
    session.click_value("primeiro");
    session.type_text("x");
    session.settle();
    assert!(session.has_label("Edite esta propriedade no modo Fonte"));
    assert_eq!(session.active_text(), nota);
}

const CONCEITO: &str = "---\ntipo: conceito\ntags:\n- a\n- b\nnota: 5\n---\n\nCorpo.\n";

/// Escolhe o tipo da propriedade de número `linha` pelo menu do ícone dela.
fn trocar_tipo(session: &mut Session, linha: usize, tipo: &str) {
    // O ícone do tipo é o primeiro botão da linha, à esquerda do nome.
    let nome = ["tipo", "tags", "nota"][linha];
    let rect = session.harness.get_by_label(nome).rect();
    let pos = egui::pos2(rect.left() - 16.0, rect.center().y);
    for pressed in [true, false] {
        session.harness.event(egui::Event::PointerMoved(pos));
        session.harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        // Um quadro só: apertado por mais tempo, deixa de ser um clique.
        session.harness.step();
    }
    session.settle();
    // "Lista" também é um botão do topo da nota: vale o rótulo mais perto do ícone.
    session
        .harness
        .query_all_by_label(tipo)
        .min_by(|a, b| {
            let longe = |rect: egui::Rect| rect.center().distance(pos);
            longe(a.rect()).total_cmp(&longe(b.rect()))
        })
        .unwrap_or_else(|| panic!("sem o tipo {tipo:?} no menu"))
        .click();
    session.settle();
}

#[test]
fn ctrl_z_desfaz_a_troca_de_tipo_e_ctrl_y_refaz() {
    let mut session = propriedades(CONCEITO);
    trocar_tipo(&mut session, 0, "Caixa de seleção");
    let trocada = CONCEITO.replace("tipo: conceito", "tipo: false");
    assert_eq!(session.active_text(), trocada);
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), CONCEITO, "Ctrl+Z");
    session.key(CTRL, egui::Key::Y);
    assert_eq!(session.active_text(), trocada, "Ctrl+Y");
    session.key(CTRL, egui::Key::Z);
    session.assert_saved("Props.md", CONCEITO.as_bytes(), "desfeito e salvo");
}

#[test]
fn voltar_ao_tipo_de_antes_devolve_o_valor() {
    let mut session = propriedades(CONCEITO);
    trocar_tipo(&mut session, 0, "Caixa de seleção");
    trocar_tipo(&mut session, 0, "Texto");
    assert_eq!(session.active_text(), CONCEITO);
    // Uma lista passa por caixa de seleção e por texto, e volta com os dois itens.
    trocar_tipo(&mut session, 1, "Caixa de seleção");
    trocar_tipo(&mut session, 1, "Texto");
    assert!(session.active_text().contains("tags: a, b\n"));
    trocar_tipo(&mut session, 1, "Lista");
    assert_eq!(session.active_text(), CONCEITO);
}

#[test]
fn digitar_num_valor_e_um_passo_e_o_historico_do_corpo_continua() {
    let mut session = propriedades(CONCEITO);
    session.key(CTRL, egui::Key::End);
    session.edit("Props", "Live preview");
    session.type_text("Mais.");
    let com_corpo = session.active_text();
    assert_ne!(com_corpo, CONCEITO);
    session.click_value("conceito");
    session.key(egui::Modifiers::NONE, egui::Key::End);
    session.type_chars("xyz");
    assert!(session.active_text().contains("tipo: conceitoxyz"));
    session.key(CTRL, egui::Key::Z);
    assert_eq!(
        session.active_text(),
        com_corpo,
        "um Ctrl+Z tira as três letras"
    );
    // Com o foco no campo, o próximo passo é do corpo: nada muda até o cursor ir para ele.
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), com_corpo);
    session.edit("Props", "Live preview");
    session.key(CTRL, egui::Key::Z);
    assert_eq!(
        session.active_text(),
        CONCEITO,
        "o desfazer do corpo não se perdeu"
    );
}

#[test]
fn ctrl_z_nao_desfaz_o_que_veio_de_outro_aparelho() {
    let mut session = propriedades(CONCEITO);
    trocar_tipo(&mut session, 0, "Caixa de seleção");
    session.key(CTRL, egui::Key::S);
    let de_fora = session.active_text().replace("nota: 5", "nota: 6");
    std::fs::write(session.path("Props.md"), &de_fora).unwrap();
    super::historico::refresh(&mut session);
    session.wait_for(|app| app.tabs[app.active].document.text.contains("nota: 6"));
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), de_fora, "sem foco");
    session.edit("Props", "Live preview");
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), de_fora, "com o cursor no corpo");
}

#[test]
fn ctrl_z_nao_desfaz_o_que_mudou_fora_enquanto_a_aba_mostrava_outra_nota() {
    volta_depois_de_mudar_fora("Second");
}

#[test]
fn ctrl_z_nao_desfaz_o_que_mudou_fora_enquanto_a_aba_mostrava_um_quadro() {
    volta_depois_de_mudar_fora("Quadro.canvas");
}

fn volta_depois_de_mudar_fora(outra: &str) {
    let mut session = propriedades(CONCEITO);
    trocar_tipo(&mut session, 0, "Caixa de seleção");
    session.key(CTRL, egui::Key::S);
    let abas = session.app().tabs.len();
    if outra.ends_with(".canvas") {
        session.open_file(outra);
    } else {
        session.open_note(outra);
    }
    assert_eq!(session.app().tabs.len(), abas, "a mesma aba");
    let de_fora = CONCEITO.replace("nota: 5", "nota: 6");
    std::fs::write(session.path("Props.md"), &de_fora).unwrap();
    super::historico::refresh(&mut session);
    session.open_note("Props");
    session.settle();
    assert_eq!(session.active_text(), de_fora);
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), de_fora);
}

#[test]
fn ir_a_outra_nota_e_voltar_mantem_o_desfazer() {
    let mut session = propriedades(CONCEITO);
    trocar_tipo(&mut session, 0, "Caixa de seleção");
    session.key(CTRL, egui::Key::S);
    session.open_note("Second");
    session.open_note("Props");
    session.settle();
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), CONCEITO);
}

#[test]
fn com_o_painel_recolhido_nenhum_valor_segura_o_ctrl_z() {
    let mut session = propriedades(CONCEITO);
    session.click_value("conceito");
    let ctx = session.app().ctx.clone();
    assert!(session.app().properties.editing(&ctx));
    session.click_label("Propriedades");
    session.settle();
    assert!(!session.app().properties.editing(&ctx));
}

#[test]
fn ctrl_z_desfaz_adicionar_propriedade() {
    let mut session = propriedades("Corpo.\n");
    session.app_mut().ask(Dialog::AddProperty);
    session.wait_for(|app| app.dialog == Some(Dialog::AddProperty) && !app.dialog_focus);
    session.type_text("autor");
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.wait_for(|app| app.dialog.is_none());
    session.settle();
    assert!(session.active_text().contains("autor:"));
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), "Corpo.\n");
}

#[test]
fn com_o_cursor_no_corpo_ctrl_z_tambem_desfaz_a_propriedade() {
    let mut session = propriedades(CONCEITO);
    trocar_tipo(&mut session, 0, "Caixa de seleção");
    session.edit("Props", "Live preview");
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), CONCEITO);
    session.key(CTRL, egui::Key::Y);
    let trocada = CONCEITO.replace("tipo: conceito", "tipo: false");
    assert_eq!(session.active_text(), trocada);
    session.key(CTRL, egui::Key::Z);
    // O cursor continua no fim do corpo, embora as propriedades mudem de tamanho.
    session.type_text("Fim.");
    assert_eq!(session.active_text(), format!("{CONCEITO}Fim."));
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), CONCEITO, "o corpo ainda se desfaz");
}

#[test]
fn letra_e_ctrl_z_no_mesmo_quadro_desfazem_a_letra_e_nao_a_propriedade() {
    let mut session = propriedades(CONCEITO);
    trocar_tipo(&mut session, 0, "Caixa de seleção");
    let trocada = session.active_text();
    session.edit("Props", "Live preview");
    session.queued(&[Step::Text("x"), Step::Key(CTRL, egui::Key::Z)]);
    assert_eq!(session.active_text(), trocada, "só a letra sai");
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), CONCEITO, "depois, a propriedade");
}
