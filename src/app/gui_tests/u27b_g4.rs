//! U27B G4b e G4c: editar e criar desenhos na aba. Cada gesto grava uma vez, ao terminar, e o
//! arquivo relido tem só o que o gesto mudou; com "Editar desenhos" desligado nada muda.

use super::*;
use rustidian::excalidraw::vista::Estado;
use rustidian::excalidraw::{Cena, Envelope};

const AMOSTRA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/amostra-completa.excalidraw.md"
));
const FOTO: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/Anexos/foto.png"
));
const ARQUIVO: &str = "Amostra.excalidraw.md";
const CAIXA: &str = "cxEntradaAbc123_-XyZ9";
const TEXTO_NA_CAIXA: &str = "Tx1caixa";
const TEXTO_SOLTO: &str = "Tx2solto";
/// Pontos do desenho: o meio da caixa, o do texto solto e um canto sem nada.
const NA_CAIXA: [f32; 2] = [150.0, 105.0];
const NO_TEXTO: [f32; 2] = [95.0, 225.0];
const NO_VAZIO: [f32; 2] = [300.0, 330.0];

fn cofre() -> Session {
    Session::open_with(&[(ARQUIVO, AMOSTRA.as_bytes()), ("Anexos/foto.png", FOTO)])
}

fn abrir(session: &mut Session) {
    session.app_mut().open_note(Path::new(ARQUIVO));
    session.settle();
}

fn estado(session: &Session) -> &Estado {
    let app = session.app();
    app.desenhos
        .estado(app.tabs[app.active].id())
        .expect("aba de desenho")
}

/// Um ponto do desenho na tela.
fn na_tela(session: &Session, ponto: [f32; 2]) -> egui::Pos2 {
    let estado = estado(session);
    let (area, zoom, pan) = (estado.area(), estado.zoom(), estado.pan());
    area.min + egui::vec2(ponto[0] - pan[0] as f32, ponto[1] - pan[1] as f32) * zoom
}

fn mover(session: &mut Session, pos: egui::Pos2) {
    session.harness.event(egui::Event::PointerMoved(pos));
    session.harness.step();
}

fn botao(session: &mut Session, pos: egui::Pos2, pressed: bool) {
    session.harness.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    });
    session.harness.step();
}

fn clicar(session: &mut Session, ponto: [f32; 2]) {
    let pos = na_tela(session, ponto);
    mover(session, pos);
    botao(session, pos, true);
    botao(session, pos, false);
    session.settle();
}

/// Arrasta de um ponto do desenho por `delta` (em unidades do desenho).
fn arrastar(session: &mut Session, de: [f32; 2], delta: [f32; 2]) {
    let inicio = na_tela(session, de);
    let fim = na_tela(session, [de[0] + delta[0], de[1] + delta[1]]);
    mover(session, inicio);
    botao(session, inicio, true);
    mover(session, fim);
    botao(session, fim, false);
    session.settle();
}

fn no_disco(session: &Session, nome: &str) -> String {
    std::fs::read_to_string(session.path(nome)).expect("o desenho no cofre")
}

/// Espera o salvar de sempre levar o gesto ao disco.
fn esperar_gravar(session: &mut Session, nome: &str, antes: &str) -> String {
    let (caminho, antes) = (session.path(nome), antes.to_owned());
    session.wait_for(move |app| {
        !app.tabs[app.active].document.dirty()
            && std::fs::read_to_string(&caminho).is_ok_and(|texto| texto != antes)
    });
    no_disco(session, nome)
}

fn cena(texto: &str) -> Cena {
    Cena::de(&Envelope::ler(texto).expect("envelope")).expect("cena")
}

fn numero(cena: &Cena, id: &str, chave: &str) -> f64 {
    cena.elemento(id).expect("elemento").bruto[chave]
        .as_f64()
        .expect("número")
}

#[test]
fn arrastar_a_caixa_grava_so_ao_soltar_e_so_o_que_mudou() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NA_CAIXA);
    assert_eq!(estado(&session).selecao(), [CAIXA]);
    // Selecionar não muda o documento.
    assert_eq!(session.active_text(), AMOSTRA);

    let inicio = na_tela(&session, NA_CAIXA);
    let fim = na_tela(&session, [NA_CAIXA[0] + 60.0, NA_CAIXA[1] + 40.0]);
    mover(&mut session, inicio);
    botao(&mut session, inicio, true);
    mover(&mut session, fim);
    // No meio do arrasto nada é gravado.
    assert_eq!(session.active_text(), AMOSTRA);
    botao(&mut session, fim, false);
    session.settle();

    let novo = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let (antes, depois) = (cena(AMOSTRA), cena(&novo));
    assert_eq!(antes.elementos.len(), depois.elementos.len());
    for (a, d) in antes.elementos.iter().zip(&depois.elementos) {
        assert_eq!(a.id, d.id);
        if a.id != CAIXA && a.id != TEXTO_NA_CAIXA {
            assert_eq!(a.bruto, d.bruto, "{}", a.id);
            continue;
        }
        for (chave, valor) in &a.bruto {
            if !["x", "y", "version", "versionNonce", "updated"].contains(&chave.as_str()) {
                assert_eq!(Some(valor), d.bruto.get(chave), "{}: {chave}", a.id);
            }
        }
    }
    assert!((numero(&depois, CAIXA, "x") - 100.0).abs() < 0.5);
    assert!((numero(&depois, CAIXA, "y") - 100.0).abs() < 0.5);
    assert_eq!(antes.textos_md, depois.textos_md);
}

#[test]
fn a_ferramenta_retangulo_cria_um_retangulo() {
    let mut session = cofre();
    abrir(&mut session);
    let antes = cena(AMOSTRA).vivos().count();
    session.click_label("Retângulo");
    arrastar(&mut session, NO_VAZIO, [100.0, 60.0]);
    let novo = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let depois = cena(&novo);
    assert_eq!(depois.vivos().count(), antes + 1);
    let [id] = estado(&session).selecao() else {
        panic!("o retângulo novo fica selecionado");
    };
    let e = depois.elemento(id).expect("no arquivo");
    assert_eq!(e.bruto["type"].as_str(), Some("rectangle"));
    assert!((numero(&depois, id, "width") - 100.0).abs() < 0.5);
    assert!((numero(&depois, id, "height") - 60.0).abs() < 0.5);
}

#[test]
fn delete_apaga_e_ctrl_z_desfaz() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NA_CAIXA);
    session.key(egui::Modifiers::NONE, egui::Key::Delete);
    let apagado = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let depois = cena(&apagado);
    for id in [CAIXA, TEXTO_NA_CAIXA] {
        assert_eq!(depois.elemento(id).expect("fica").bruto["isDeleted"], true);
    }
    assert!(estado(&session).selecao().is_empty());

    session.key(CTRL, egui::Key::Z);
    let desfeito = esperar_gravar(&mut session, ARQUIVO, &apagado);
    let volta = cena(&desfeito);
    for id in [CAIXA, TEXTO_NA_CAIXA] {
        assert_eq!(volta.elemento(id).expect("volta").bruto["isDeleted"], false);
    }
}

#[test]
fn setas_empurram_e_ctrl_d_duplica() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NA_CAIXA);
    session.key(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
    let empurrado = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    assert_eq!(numero(&cena(&empurrado), CAIXA, "x"), 50.0);

    let antes = cena(&empurrado).vivos().count();
    session.key(CTRL, egui::Key::D);
    let copiado = esperar_gravar(&mut session, ARQUIVO, &empurrado);
    // A caixa e o texto preso nela.
    assert_eq!(cena(&copiado).vivos().count(), antes + 2);
}

#[test]
fn editar_um_texto_grava_o_json_e_a_secao() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NO_TEXTO);
    assert_eq!(estado(&session).selecao(), [TEXTO_SOLTO]);
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.key(CTRL, egui::Key::A);
    session.type_text("Texto trocado");
    assert_eq!(session.active_text(), AMOSTRA);
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    let novo = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    assert!(novo.contains("Texto trocado ^Tx2solto"), "{novo}");
    let depois = cena(&novo);
    assert_eq!(
        depois.elemento(TEXTO_SOLTO).expect("texto").bruto["text"],
        "Texto trocado"
    );
}

fn desenhos_novos(session: &Session) -> Vec<String> {
    std::fs::read_dir(session.path(""))
        .expect("cofre")
        .filter_map(|entrada| entrada.ok()?.file_name().into_string().ok())
        .filter(|nome| nome.starts_with("Desenho ") && nome.ends_with(".excalidraw.md"))
        .collect()
}

#[test]
fn novo_desenho_cria_um_arquivo_que_abre_e_nao_sobrescreve() {
    let mut session = cofre();
    session.command("Novo desenho");
    session.wait_for(|app| app.tabs[app.active].is_drawing_tab());
    session.settle();
    let [nome]: [String; 1] = desenhos_novos(&session)
        .try_into()
        .expect("um desenho novo");
    let original = no_disco(&session, &nome);
    assert!(original.contains("```compressed-json"));
    assert!(cena(&original).elementos.is_empty());
    assert!(estado(&session).erro().is_none());

    // O primeiro elemento, com a tecla da ferramenta: o clique dá o foco ao desenho.
    let centro = estado(&session).area().center();
    mover(&mut session, centro);
    botao(&mut session, centro, true);
    botao(&mut session, centro, false);
    session.settle();
    session.key(egui::Modifiers::NONE, egui::Key::R);
    let fim = centro + egui::vec2(120.0, 80.0);
    mover(&mut session, centro);
    botao(&mut session, centro, true);
    mover(&mut session, fim);
    botao(&mut session, fim, false);
    session.settle();
    let desenhado = esperar_gravar(&mut session, &nome, &original);
    assert_eq!(cena(&desenhado).vivos().count(), 1);

    session.command("Novo desenho");
    session.wait_for(|app| app.tabs[app.active].is_drawing_tab());
    assert_eq!(desenhos_novos(&session).len(), 2);
    assert_eq!(no_disco(&session, &nome), desenhado);
}

#[test]
fn com_a_opcao_desligada_nada_edita() {
    let mut session = cofre();
    session.app_mut().editor_preferences.excalidraw_edit = false;
    abrir(&mut session);
    assert!(!session.has_label("Retângulo"));
    arrastar(&mut session, NA_CAIXA, [60.0, 40.0]);
    clicar(&mut session, NA_CAIXA);
    session.key(egui::Modifiers::NONE, egui::Key::Delete);
    session.settle();
    assert!(estado(&session).selecao().is_empty());
    let app = session.app();
    assert!(!app.tabs[app.active].document.dirty());
    assert_eq!(session.active_text(), AMOSTRA);
    assert_eq!(no_disco(&session, ARQUIVO), AMOSTRA);
}
