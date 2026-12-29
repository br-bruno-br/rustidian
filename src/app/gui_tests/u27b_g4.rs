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
        if ![CAIXA, TEXTO_NA_CAIXA, SETA].contains(&a.id.as_str()) {
            assert_eq!(a.bruto, d.bruto, "{}", a.id);
            continue;
        }
        // A seta presa na caixa acompanha: nela mudam também o tamanho e os pontos.
        let mut muda = vec!["x", "y", "version", "versionNonce", "updated"];
        if a.id == SETA {
            muda.extend(["width", "height", "points"]);
        }
        for (chave, valor) in &a.bruto {
            if !muda.contains(&chave.as_str()) {
                assert_eq!(Some(valor), d.bruto.get(chave), "{}: {chave}", a.id);
            }
        }
    }
    assert!((numero(&depois, CAIXA, "x") - 100.0).abs() < 0.5);
    assert!((numero(&depois, CAIXA, "y") - 100.0).abs() < 0.5);
    assert!((numero(&depois, SETA, "x") - 324.0).abs() < 0.5);
    assert!((numero(&depois, SETA, "y") - 130.3).abs() < 0.5);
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

// ---------------------------------------------------------------------------------------------
// G4d: setas presas, rótulo, grupos e estilo; mais o que faltava da G4b
// ---------------------------------------------------------------------------------------------

const DESTINO: &str = "Bx2destn";
const SETA: &str = "setaLigaCaixas_0001ab";

/// Faz `gesto` com o Shift apertado.
fn com_shift(session: &mut Session, gesto: impl FnOnce(&mut Session)) {
    let shift = egui::Event::ModifiersChanged(egui::Modifiers::SHIFT);
    session.harness.event(shift);
    session.harness.step();
    gesto(session);
    let solto = egui::Event::ModifiersChanged(egui::Modifiers::NONE);
    session.harness.event(solto);
    session.harness.step();
}

/// Um retângulo de seleção em volta das duas caixas (e da seta entre elas).
fn lacar_as_caixas(session: &mut Session) {
    arrastar(session, [20.0, 30.0], [620.0, 140.0]);
    let selecao = estado(session).selecao();
    for id in [CAIXA, DESTINO] {
        assert!(selecao.iter().any(|s| s == id), "{id}: {selecao:?}");
    }
}

#[test]
fn a_seta_presa_segue_a_caixa_arrastada() {
    let mut session = cofre();
    abrir(&mut session);
    arrastar(&mut session, NA_CAIXA, [0.0, 60.0]);
    let novo = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let depois = cena(&novo);
    let seta = &depois.elemento(SETA).expect("seta").geo;
    assert!((seta.x - 264.0).abs() < 0.5, "{}", seta.x);
    assert!((seta.y - 146.5).abs() < 0.5, "{}", seta.y);
    let fim = seta.pontos[1];
    assert!((seta.x + fim.0 - 416.0).abs() < 0.5);
    assert!((seta.y + fim.1 - 121.9).abs() < 0.5);
}

#[test]
fn uma_seta_nova_se_prende_nas_duas_caixas() {
    let mut session = cofre();
    abrir(&mut session);
    session.click_label("Seta");
    arrastar(&mut session, NA_CAIXA, [370.0, 0.0]);
    let novo = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let depois = cena(&novo);
    let [id] = estado(&session).selecao() else {
        panic!("a seta nova fica selecionada");
    };
    let seta = depois.elemento(id).expect("seta");
    assert_eq!(seta.bruto["startBinding"]["elementId"], CAIXA);
    assert_eq!(seta.bruto["endBinding"]["elementId"], DESTINO);
    assert!((seta.geo.x - 264.0).abs() < 0.5, "{}", seta.geo.x);
}

#[test]
fn a_seta_ganha_um_rotulo() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, [340.0, 105.0]);
    assert_eq!(estado(&session).selecao(), [SETA]);
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.type_text("liga");
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    let novo = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let depois = cena(&novo);
    let rotulo = depois
        .vivos()
        .find(|e| e.geo.container.as_deref() == Some(SETA))
        .expect("o rótulo");
    assert_eq!(rotulo.geo.texto, "liga");
    let presos = &depois.elemento(SETA).expect("seta").bruto["boundElements"];
    assert_eq!(presos[0]["id"], rotulo.id.as_str());
    let meio = rotulo.geo.x + rotulo.geo.largura / 2.0;
    assert!((meio - 340.0).abs() < 1.0, "{meio}");
}

#[test]
fn ctrl_g_agrupa_o_clique_pega_o_grupo_e_ctrl_shift_g_desfaz() {
    let mut session = cofre();
    abrir(&mut session);
    lacar_as_caixas(&mut session);
    session.key(CTRL, egui::Key::G);
    let agrupado = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let depois = cena(&agrupado);
    let grupos = |id: &str| depois.elemento(id).expect("elemento").geo.grupos.clone();
    assert_eq!(grupos(CAIXA).len(), 1);
    assert_eq!(grupos(CAIXA), grupos(DESTINO));
    assert_eq!(grupos(CAIXA), grupos(TEXTO_NA_CAIXA));

    clicar(&mut session, NO_VAZIO);
    assert!(estado(&session).selecao().is_empty());
    clicar(&mut session, NA_CAIXA);
    let selecao = estado(&session).selecao();
    assert!(selecao.iter().any(|s| s == DESTINO), "{selecao:?}");

    let ctrl_shift = egui::Modifiers {
        shift: true,
        ..CTRL
    };
    session.key(ctrl_shift, egui::Key::G);
    let solto = esperar_gravar(&mut session, ARQUIVO, &agrupado);
    let depois = cena(&solto);
    for id in [CAIXA, DESTINO] {
        assert!(depois.elemento(id).expect("elemento").geo.grupos.is_empty());
    }
}

#[test]
fn o_painel_de_estilo_muda_a_selecao() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NA_CAIXA);
    session.click_label("Tracejado");
    let um = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    assert_eq!(
        cena(&um).elemento(CAIXA).expect("caixa").bruto["strokeStyle"],
        "dashed"
    );

    session.click_label("Fundo #ffc9c9");
    let dois = esperar_gravar(&mut session, ARQUIVO, &um);
    assert_eq!(
        cena(&dois).elemento(CAIXA).expect("caixa").bruto["backgroundColor"],
        "#ffc9c9"
    );

    // A cor do traço vale também para o texto preso.
    session.click_label("Traço #e03131");
    let tres = esperar_gravar(&mut session, ARQUIVO, &dois);
    let depois = cena(&tres);
    for id in [CAIXA, TEXTO_NA_CAIXA] {
        assert_eq!(
            depois.elemento(id).expect("elemento").bruto["strokeColor"],
            "#e03131"
        );
    }
}

#[test]
fn o_retangulo_de_selecao_com_shift_soma() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NA_CAIXA);
    com_shift(&mut session, |session| {
        arrastar(session, [20.0, 180.0], [160.0, 90.0]);
    });
    let selecao = estado(&session).selecao();
    assert_eq!(selecao, [CAIXA, TEXTO_SOLTO], "{selecao:?}");
    assert_eq!(session.active_text(), AMOSTRA);
}

#[test]
fn a_alca_do_canto_redimensiona() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NA_CAIXA);
    arrastar(&mut session, [260.0, 150.0], [40.0, 30.0]);
    let novo = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let depois = cena(&novo);
    assert!((numero(&depois, CAIXA, "width") - 260.0).abs() < 0.5);
    assert!((numero(&depois, CAIXA, "height") - 120.0).abs() < 0.5);
    assert!((numero(&depois, CAIXA, "x") - 40.0).abs() < 0.5);
    assert!((numero(&depois, CAIXA, "y") - 60.0).abs() < 0.5);
    // A seta presa acompanha a caixa maior.
    assert!((numero(&depois, SETA, "x") - 304.0).abs() < 0.5);
    assert!((numero(&depois, SETA, "y") - 114.3).abs() < 0.5);
}

#[test]
fn alinhar_a_esquerda_pelo_menu_de_acoes() {
    let mut session = cofre();
    abrir(&mut session);
    lacar_as_caixas(&mut session);
    session.click_label("Ações");
    session.click_label("Alinhar");
    session.click_label("Alinhar à esquerda");
    let novo = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let depois = cena(&novo);
    assert!((numero(&depois, CAIXA, "x") - 40.0).abs() < 0.5);
    assert!((numero(&depois, DESTINO, "x") - 40.0).abs() < 0.5);
}

// ---------------------------------------------------------------------------------------------
// G4e: laço, busca, minimapa, biblioteca, link, pontos, grupo por dentro e mais estilo
// ---------------------------------------------------------------------------------------------

/// Um clique num ponto da tela.
fn clicar_na_tela(session: &mut Session, pos: egui::Pos2) {
    mover(session, pos);
    botao(session, pos, true);
    botao(session, pos, false);
    session.settle();
}

/// Duplo clique num ponto do desenho, depois de o clique anterior já ter passado.
fn duplo_clique(session: &mut Session, ponto: [f32; 2]) {
    session.settle();
    let pos = na_tela(session, ponto);
    super::canvas::double_click(session, pos);
}

/// Os pontos da seta, em coordenadas do desenho.
fn pontos_da_seta(cena: &Cena) -> Vec<(f64, f64)> {
    let g = &cena.elemento(SETA).expect("seta").geo;
    g.pontos.iter().map(|&(x, y)| (g.x + x, g.y + y)).collect()
}

#[test]
fn o_laco_cerca_so_o_que_esta_dentro() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NO_VAZIO);
    session.key(egui::Modifiers::NONE, egui::Key::Q);
    // O último canto fica embaixo do primeiro: um retângulo entre os dois não cercaria nada.
    let inicio = na_tela(&session, [20.0, 40.0]);
    mover(&mut session, inicio);
    botao(&mut session, inicio, true);
    for canto in [[290.0, 40.0], [290.0, 170.0], [20.0, 170.0]] {
        let pos = na_tela(&session, canto);
        mover(&mut session, pos);
    }
    let fim = na_tela(&session, [20.0, 170.0]);
    botao(&mut session, fim, false);
    session.settle();
    assert_eq!(estado(&session).selecao(), [CAIXA]);
    assert_eq!(session.active_text(), AMOSTRA);
}

#[test]
fn ctrl_f_no_desenho_acha_os_textos_e_leva_a_vista() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NO_VAZIO);
    session.key(CTRL, egui::Key::F);
    assert!(!session.app().find.open, "a busca do editor não abre");
    session.type_text("a");
    assert_eq!(estado(&session).busca(), Some((1, 2)));
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    assert_eq!(estado(&session).busca(), Some((2, 2)));
    // O segundo achado, o texto solto, fica no meio da vista.
    let texto = cena(AMOSTRA)
        .elemento(TEXTO_SOLTO)
        .expect("texto")
        .geo
        .clone();
    let meio = na_tela(
        &session,
        [
            (texto.x + texto.largura / 2.0) as f32,
            (texto.y + texto.altura / 2.0) as f32,
        ],
    );
    let centro = estado(&session).area().center();
    assert!(meio.distance(centro) < 2.0, "{meio:?} {centro:?}");
    session.key(egui::Modifiers::SHIFT, egui::Key::Enter);
    assert_eq!(estado(&session).busca(), Some((1, 2)));
    session.key(egui::Modifiers::NONE, egui::Key::Escape);
    assert_eq!(estado(&session).busca(), None);
    assert_eq!(session.active_text(), AMOSTRA);
}

#[test]
fn ctrl_f_numa_nota_continua_sendo_o_do_editor() {
    let mut session = Session::open();
    session.open_note("Home");
    session.key(CTRL, egui::Key::F);
    assert!(session.app().find.open);
}

#[test]
fn o_minimapa_leva_a_vista() {
    let mut session = cofre();
    abrir(&mut session);
    session.click_label("Minimapa");
    let inicial = estado(&session).pan();
    let mapa = session.harness.get_by_label("Mapa do desenho").rect();
    clicar_na_tela(&mut session, mapa.left_center() + egui::vec2(10.0, 0.0));
    let esquerda = estado(&session).pan();
    assert!(esquerda[0] < inicial[0] - 20.0, "{esquerda:?} {inicial:?}");
    clicar_na_tela(&mut session, mapa.center());
    let voltou = estado(&session).pan();
    assert!((voltou[0] - inicial[0]).abs() < 3.0, "{voltou:?}");
    assert!((voltou[1] - inicial[1]).abs() < 3.0, "{voltou:?}");
    assert_eq!(session.active_text(), AMOSTRA);
}

#[test]
fn a_selecao_vai_para_a_biblioteca_e_volta_com_ids_novos() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NA_CAIXA);
    session.click_label("Ações");
    session.click_label("Salvar na biblioteca…");
    session.settle();
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    let arquivo = session.path(".rustidian/biblioteca-excalidraw.json");
    let guardado = std::fs::read_to_string(arquivo).expect("a biblioteca");
    assert!(guardado.contains("\"excalidrawlib\""), "{guardado}");
    assert!(guardado.contains("\"Item 1\""), "{guardado}");
    assert!(guardado.contains(CAIXA) && guardado.contains(TEXTO_NA_CAIXA));
    assert_eq!(session.active_text(), AMOSTRA);

    session.click_label("Biblioteca");
    session.click_label("Item 1");
    let novo = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let depois = cena(&novo);
    assert_eq!(depois.vivos().count(), cena(AMOSTRA).vivos().count() + 2);
    let [id] = estado(&session).selecao() else {
        panic!("a caixa nova fica selecionada");
    };
    assert_ne!(id, CAIXA);
    let preso = depois
        .vivos()
        .find(|e| e.geo.container.as_deref() == Some(id.as_str()))
        .expect("o texto veio junto");
    assert_ne!(preso.id, TEXTO_NA_CAIXA);
}

#[test]
fn um_link_entra_em_element_links_e_sai() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NA_CAIXA);
    session.click_label("Ações");
    session.click_label("Adicionar link…");
    session.settle();
    session.type_text("[[Destino]]");
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    let com = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let [id] = estado(&session).selecao() else {
        panic!("o elemento com link fica selecionado");
    };
    let id = id.clone();
    assert_eq!(id.chars().count(), 8, "{id}");
    assert!(com.contains(&format!("{id}: [[Destino]]")), "{com}");
    assert_eq!(
        cena(&com).elemento(&id).expect("novo").bruto["link"],
        "[[Destino]]"
    );

    session.click_label("Ações");
    session.click_label("Remover link");
    let sem = esperar_gravar(&mut session, ARQUIVO, &com);
    assert!(!sem.contains("[[Destino]]"), "{sem}");
}

#[test]
fn o_duplo_clique_acrescenta_um_ponto_que_se_puxa() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, [340.0, 105.0]);
    assert_eq!(estado(&session).selecao(), [SETA]);
    duplo_clique(&mut session, [340.0, 105.0]);
    let com = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    assert_eq!(pontos_da_seta(&cena(&com)).len(), 3);
    arrastar(&mut session, [340.0, 105.0], [0.0, 60.0]);
    let puxado = esperar_gravar(&mut session, ARQUIVO, &com);
    let pontos = pontos_da_seta(&cena(&puxado));
    assert_eq!(pontos.len(), 3);
    assert!((pontos[1].0 - 340.0).abs() < 0.5, "{pontos:?}");
    assert!((pontos[1].1 - 165.0).abs() < 0.5, "{pontos:?}");
}

#[test]
fn puxar_a_ponta_solta_e_prende_a_seta() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, [340.0, 105.0]);
    arrastar(&mut session, [416.0, 105.0], [-76.0, 195.0]);
    let solta = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let depois = cena(&solta);
    assert!(depois.elemento(SETA).expect("seta").bruto["endBinding"].is_null());
    let presos = depois.elemento(DESTINO).expect("caixa").bruto["boundElements"].to_string();
    assert!(!presos.contains(SETA), "{presos}");

    arrastar(&mut session, [340.0, 300.0], [180.0, -195.0]);
    let presa = esperar_gravar(&mut session, ARQUIVO, &solta);
    let depois = cena(&presa);
    let seta = depois.elemento(SETA).expect("seta");
    assert_eq!(seta.bruto["endBinding"]["elementId"], DESTINO);
    let fim = pontos_da_seta(&depois)[1];
    assert!((fim.0 - 416.0).abs() < 0.5, "{fim:?}");
}

#[test]
fn o_duplo_clique_entra_no_grupo() {
    let mut session = cofre();
    abrir(&mut session);
    lacar_as_caixas(&mut session);
    session.key(CTRL, egui::Key::G);
    esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    clicar(&mut session, NO_VAZIO);
    clicar(&mut session, NA_CAIXA);
    assert!(estado(&session).selecao().len() > 1);
    duplo_clique(&mut session, NA_CAIXA);
    assert_eq!(estado(&session).selecao(), [CAIXA]);
    assert!(estado(&session).no_grupo());
    clicar(&mut session, NO_VAZIO);
    assert!(!estado(&session).no_grupo());
}

#[test]
fn o_painel_muda_o_tamanho_do_texto_e_a_ponta_da_seta() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NA_CAIXA);
    session.click_label("Texto G");
    let um = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    assert!((numero(&cena(&um), TEXTO_NA_CAIXA, "fontSize") - 28.0).abs() < 0.01);

    clicar(&mut session, [340.0, 105.0]);
    session.click_label("Fim em triângulo");
    let dois = esperar_gravar(&mut session, ARQUIVO, &um);
    assert_eq!(
        cena(&dois).elemento(SETA).expect("seta").bruto["endArrowhead"],
        "triangle"
    );
}

#[test]
fn girar_a_forma_leva_a_seta_presa() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NA_CAIXA);
    let alca = na_tela(&session, [150.0, 60.0]) - egui::vec2(0.0, 24.0);
    let lado = na_tela(&session, [260.0, 105.0]);
    mover(&mut session, alca);
    botao(&mut session, alca, true);
    mover(&mut session, lado);
    botao(&mut session, lado, false);
    session.settle();
    let novo = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let depois = cena(&novo);
    assert!((numero(&depois, CAIXA, "angle") - std::f64::consts::FRAC_PI_2).abs() < 0.02);
    assert!((numero(&depois, SETA, "x") - 199.0).abs() < 0.8);
}

// ---------------------------------------------------------------------------------------------
// U27B G4: cotovelo, tirar ponto, moldura, "Criar nota", coluna estreita, troca de cofre e o que
// se lembra entre sessões
// ---------------------------------------------------------------------------------------------

/// Um elemento com o que todo elemento tem; `extra` troca ou acrescenta chaves.
fn el(id: &str, tipo: &str, [x, y, w, h]: [i32; 4], extra: serde_json::Value) -> serde_json::Value {
    let mut base = serde_json::json!({
        "id": id, "type": tipo, "x": x, "y": y, "width": w, "height": h, "angle": 0,
        "strokeColor": "#1e1e1e", "backgroundColor": "transparent", "fillStyle": "solid",
        "strokeWidth": 2, "strokeStyle": "solid", "roughness": 1, "opacity": 100,
        "groupIds": [], "frameId": null, "roundness": null, "seed": 7, "version": 1,
        "versionNonce": 1, "isDeleted": false, "boundElements": [], "updated": 1,
        "link": null, "locked": false
    });
    let chaves = base.as_object_mut().expect("objeto");
    chaves.extend(extra.as_object().expect("objeto").clone());
    base
}

fn desenho_com(elementos: Vec<serde_json::Value>) -> String {
    let cena = serde_json::json!({
        "type": "excalidraw", "version": 2, "source": "rustidian", "elements": elementos,
        "appState": {"gridSize": null, "viewBackgroundColor": "#ffffff"}, "files": {}
    });
    format!(
        "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n\n# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```json\n{cena}\n```\n%%\n"
    )
}

fn aberto_com(desenho: &str) -> Session {
    let mut session = Session::open_with(&[(ARQUIVO, desenho.as_bytes())]);
    abrir(&mut session);
    session
}

/// Duas caixas e uma seta de cotovelo da direita da primeira à esquerda da segunda.
fn com_cotovelo() -> String {
    use serde_json::json;
    let presa = json!([{"id": "cotovelo", "type": "arrow"}]);
    desenho_com(vec![
        el(
            "caixaA",
            "rectangle",
            [0, 0, 100, 60],
            json!({"index": "a0", "boundElements": presa}),
        ),
        el(
            "caixaB",
            "rectangle",
            [300, 200, 100, 60],
            json!({"index": "a1", "boundElements": presa}),
        ),
        el(
            "cotovelo",
            "arrow",
            [104, 30, 192, 200],
            json!({
                "index": "a2", "points": [[0, 0], [96, 0], [96, 200], [192, 200]],
                "elbowed": true, "startArrowhead": null, "endArrowhead": "arrow",
                "startBinding": {"elementId": "caixaA", "fixedPoint": [1, 0.5], "focus": 0, "gap": 4},
                "endBinding": {"elementId": "caixaB", "fixedPoint": [0, 0.5], "focus": 0, "gap": 4}
            }),
        ),
    ])
}

fn caminho_de(texto: &str, id: &str) -> Vec<(f64, f64)> {
    let cena = cena(texto);
    let g = &cena.elemento(id).expect("seta").geo;
    g.pontos.iter().map(|&(x, y)| (g.x + x, g.y + y)).collect()
}

#[track_caller]
fn confere_caminho(texto: &str, esperado: &[(f64, f64)]) {
    let caminho = caminho_de(texto, "cotovelo");
    let perto = caminho.len() == esperado.len()
        && caminho
            .iter()
            .zip(esperado)
            .all(|(a, b)| (a.0 - b.0).abs() < 0.6 && (a.1 - b.1).abs() < 0.6);
    assert!(perto, "{caminho:?} != {esperado:?}");
}

#[test]
fn a_seta_de_cotovelo_refaz_o_caminho_quando_a_forma_anda() {
    let desenho = com_cotovelo();
    let mut session = aberto_com(&desenho);
    clicar(&mut session, [350.0, 230.0]);
    arrastar(&mut session, [350.0, 230.0], [0.0, 100.0]);
    let movido = esperar_gravar(&mut session, ARQUIVO, &desenho);
    confere_caminho(
        &movido,
        &[(104.0, 30.0), (200.0, 30.0), (200.0, 330.0), (296.0, 330.0)],
    );
    session.key(CTRL, egui::Key::Z);
    let desfeito = esperar_gravar(&mut session, ARQUIVO, &movido);
    assert_eq!(
        caminho_de(&desfeito, "cotovelo"),
        caminho_de(&desenho, "cotovelo")
    );
}

#[test]
fn os_trechos_do_cotovelo_se_levam_e_ficam_fixados() {
    let desenho = com_cotovelo();
    let mut session = aberto_com(&desenho);
    clicar(&mut session, [200.0, 80.0]);
    assert_eq!(estado(&session).selecao(), ["cotovelo"]);
    // O trecho em pé, pelo meio, para a direita.
    arrastar(&mut session, [200.0, 130.0], [40.0, 0.0]);
    let levado = esperar_gravar(&mut session, ARQUIVO, &desenho);
    confere_caminho(
        &levado,
        &[(104.0, 30.0), (240.0, 30.0), (240.0, 230.0), (296.0, 230.0)],
    );
    let fixos = cena(&levado).elemento("cotovelo").expect("seta").bruto["fixedSegments"].clone();
    assert_eq!(fixos[0]["index"], 2, "{fixos}");
    assert_eq!(fixos.as_array().map(Vec::len), Some(1));

    // A forma presa anda e o trecho fixado fica onde a pessoa o pôs.
    clicar(&mut session, [350.0, 230.0]);
    arrastar(&mut session, [350.0, 230.0], [0.0, 60.0]);
    let movido = esperar_gravar(&mut session, ARQUIVO, &levado);
    confere_caminho(
        &movido,
        &[(104.0, 30.0), (240.0, 30.0), (240.0, 290.0), (296.0, 290.0)],
    );

    // O primeiro trecho: a ponta continua saindo pelo lado da forma, e o resto se atravessa.
    clicar(&mut session, [240.0, 100.0]);
    arrastar(&mut session, [172.0, 30.0], [0.0, -50.0]);
    let toco = esperar_gravar(&mut session, ARQUIVO, &movido);
    confere_caminho(
        &toco,
        &[
            (104.0, 30.0),
            (134.0, 30.0),
            (134.0, -20.0),
            (240.0, -20.0),
            (240.0, 290.0),
            (296.0, 290.0),
        ],
    );
    let fixos = cena(&toco).elemento("cotovelo").expect("seta").bruto["fixedSegments"].clone();
    assert_eq!(
        (&fixos[0]["index"], &fixos[1]["index"]),
        (&3.into(), &4.into()),
        "{fixos}"
    );
    session.key(CTRL, egui::Key::Z);
    let desfeito = esperar_gravar(&mut session, ARQUIVO, &toco);
    assert_eq!(
        caminho_de(&desfeito, "cotovelo"),
        caminho_de(&movido, "cotovelo")
    );
}

#[test]
fn o_duplo_clique_num_ponto_o_tira_e_a_ponta_tirada_se_solta() {
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, [340.0, 105.0]);
    duplo_clique(&mut session, [340.0, 105.0]);
    let com = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    assert_eq!(pontos_da_seta(&cena(&com)).len(), 3);
    duplo_clique(&mut session, [340.0, 105.0]);
    let sem = esperar_gravar(&mut session, ARQUIVO, &com);
    assert_eq!(pontos_da_seta(&cena(&sem)).len(), 2);
    assert_eq!(estado(&session).selecao(), [SETA]);
    // Com dois pontos não há o que tirar.
    let fim = pontos_da_seta(&cena(&sem))[1];
    duplo_clique(&mut session, [fim.0 as f32, fim.1 as f32]);
    session.settle();
    assert_eq!(pontos_da_seta(&cena(&session.active_text())).len(), 2);
    session.key(CTRL, egui::Key::Z);
    let desfeito = esperar_gravar(&mut session, ARQUIVO, &sem);
    assert_eq!(pontos_da_seta(&cena(&desfeito)).len(), 3);
    // A primeira ponta, presa na caixa: sai o ponto e a ligação dele.
    let inicio = pontos_da_seta(&cena(&desfeito))[0];
    duplo_clique(&mut session, [inicio.0 as f32, inicio.1 as f32]);
    let solta = esperar_gravar(&mut session, ARQUIVO, &desfeito);
    let seta = cena(&solta).elemento(SETA).expect("seta").clone();
    assert_eq!(seta.geo.pontos.len(), 2);
    assert!(seta.geo.ligacao_inicio.is_none());
    assert!(seta.geo.ligacao_fim.is_some());
}

#[test]
fn redimensionar_a_moldura_reavalia_quem_esta_dentro() {
    use serde_json::json;
    let desenho = desenho_com(vec![
        el(
            "moldura",
            "frame",
            [0, 0, 200, 200],
            json!({"index": "a0", "name": "Quadro"}),
        ),
        el(
            "dentro",
            "rectangle",
            [80, 40, 40, 40],
            json!({"index": "a1", "frameId": "moldura"}),
        ),
        el(
            "fora",
            "rectangle",
            [260, 60, 40, 40],
            json!({"index": "a2"}),
        ),
    ]);
    let moldura_de = |texto: &str, id: &str| {
        cena(texto)
            .elemento(id)
            .expect("elemento")
            .geo
            .moldura
            .clone()
    };
    let mut session = aberto_com(&desenho);
    clicar(&mut session, [0.0, 150.0]);
    assert_eq!(estado(&session).selecao(), ["moldura"]);
    arrastar(&mut session, [200.0, 200.0], [150.0, 0.0]);
    let maior = esperar_gravar(&mut session, ARQUIVO, &desenho);
    assert_eq!(moldura_de(&maior, "dentro").as_deref(), Some("moldura"));
    assert_eq!(moldura_de(&maior, "fora").as_deref(), Some("moldura"));
    arrastar(&mut session, [350.0, 200.0], [-290.0, 0.0]);
    let menor = esperar_gravar(&mut session, ARQUIVO, &maior);
    assert_eq!(moldura_de(&menor, "dentro"), None);
    assert_eq!(moldura_de(&menor, "fora"), None);
    session.key(CTRL, egui::Key::Z);
    let desfeito = esperar_gravar(&mut session, ARQUIVO, &menor);
    assert_eq!(moldura_de(&desfeito, "dentro").as_deref(), Some("moldura"));
    assert_eq!(moldura_de(&desfeito, "fora").as_deref(), Some("moldura"));
}

#[test]
fn o_link_para_nota_que_falta_pergunta_antes_de_criar() {
    let mut session = cofre();
    abrir(&mut session);
    let nota = session.path("Lista de compras.md");
    session.click_label("Abrir link");
    assert!(session.has_label("Esta nota não existe"));
    session.click_label("Cancelar");
    session.settle();
    assert!(!session.has_label("Esta nota não existe"));
    assert!(!nota.exists(), "cancelar não cria");
    session.click_label("Abrir link");
    session.click_label("Criar nota");
    session.wait_for(|app| {
        app.tabs
            .get(app.active)
            .is_some_and(|tab| tab.document.path.ends_with("Lista de compras.md"))
    });
    assert!(nota.exists());
    assert_eq!(no_disco(&session, ARQUIVO), AMOSTRA);
}

/// Recarrega o mesmo cofre, como ao abrir o aplicativo outra vez.
fn reabrir_cofre(session: &mut Session) {
    let raiz = session.app().vault.as_ref().expect("cofre").root.clone();
    session.app_mut().load_vault(&raiz);
    session.wait_for(|app| app.loading_root.is_none() && app.loading.is_none());
    session.settle();
}

#[test]
fn em_painel_estreito_a_coluna_vem_recolhida_e_a_escolha_e_lembrada() {
    let mut session = cofre();
    session.harness.set_size(egui::vec2(700.0, 800.0));
    abrir(&mut session);
    clicar(&mut session, NA_CAIXA);
    assert!(
        estado(&session).area().width() < 520.0,
        "o painel ficou largo"
    );
    assert!(session.has_label("Mostrar o painel de estilo"));
    assert_eq!(
        session.app().editor_preferences.excalidraw_panel_collapsed,
        None
    );
    session.click_label("Mostrar o painel de estilo");
    session.settle();
    assert!(session.has_label("Recolher o painel de estilo"));
    assert_eq!(
        session.app().editor_preferences.excalidraw_panel_collapsed,
        Some(false)
    );
    reabrir_cofre(&mut session);
    abrir(&mut session);
    clicar(&mut session, NA_CAIXA);
    assert!(
        session.has_label("Recolher o painel de estilo"),
        "não lembrou"
    );
}

#[test]
fn o_minimapa_e_lembrado_ao_reabrir_o_cofre() {
    let mut session = cofre();
    abrir(&mut session);
    assert!(!session.has_label("Mapa do desenho"));
    session.click_label("Minimapa");
    session.settle();
    assert!(session.app().editor_preferences.excalidraw_minimap);
    // Reabrir zera as preferências antes de ler a sessão do cofre.
    reabrir_cofre(&mut session);
    abrir(&mut session);
    assert!(session.has_label("Mapa do desenho"), "não lembrou");
    assert_eq!(session.active_text(), AMOSTRA);
}

/// Abre o campo do texto solto e troca o que está nele, sem confirmar.
fn escrever_no_campo(session: &mut Session, texto: Option<&str>) {
    clicar(session, NO_TEXTO);
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    if let Some(texto) = texto {
        session.key(CTRL, egui::Key::A);
        session.type_text(texto);
    }
}

#[test]
fn trocar_de_cofre_com_o_campo_aberto_pergunta_e_nao_perde_o_texto() {
    let outro = tempfile::tempdir().expect("outro cofre");
    let raiz = outro.path().join("outro-cofre");
    std::fs::create_dir(&raiz).expect("pasta");
    std::fs::write(raiz.join("Outra.md"), "# Outra\n").expect("nota");
    let chegou = |app: &NotesApp| {
        app.loading_root.is_none()
            && app.loading.is_none()
            && app
                .vault
                .as_ref()
                .is_some_and(|v| v.root.ends_with("outro-cofre"))
    };

    let mut session = cofre();
    abrir(&mut session);
    escrever_no_campo(&mut session, Some("Antes de trocar"));
    session.app_mut().request_vault(raiz.clone());
    session.settle();
    if session.app().pending.is_some() {
        session.click_label("Salvar e continuar");
    }
    session.wait_for(chegou);
    assert!(
        no_disco(&session, ARQUIVO).contains("Antes de trocar ^Tx2solto"),
        "o texto do campo sumiu na troca"
    );
    assert!(!session.app().desenhos.tem_texto_pendente());

    // Campo aberto sem nada mudado: troca sem perguntar e sem gravar.
    let mut session = cofre();
    abrir(&mut session);
    escrever_no_campo(&mut session, None);
    session.app_mut().request_vault(raiz);
    session.settle();
    assert!(session.app().pending.is_none(), "não havia o que salvar");
    session.wait_for(chegou);
    assert_eq!(no_disco(&session, ARQUIVO), AMOSTRA);
}

/// Clica no campo de cor do painel, digita e confirma com Enter.
fn digitar_cor(session: &mut Session, campo: &str, texto: &str) {
    session.click_label(campo);
    session.type_text(texto);
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
}

#[test]
fn a_cor_digitada_vai_para_a_selecao_e_para_o_arquivo() {
    const TRACO: &str = "Código da cor do traço";
    const FUNDO: &str = "Código da cor do fundo";
    let mut session = cofre();
    abrir(&mut session);
    clicar(&mut session, NA_CAIXA);
    digitar_cor(&mut session, FUNDO, "#2C2858");
    let um = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let caixa =
        |texto: &str, chave: &str| cena(texto).elemento(CAIXA).expect("caixa").bruto[chave].clone();
    assert_eq!(caixa(&um, "backgroundColor"), "#2c2858");

    // Três dígitos viram seis, e o traço vale também para o texto preso.
    digitar_cor(&mut session, TRACO, "#abc");
    let dois = esperar_gravar(&mut session, ARQUIVO, &um);
    let depois = cena(&dois);
    for id in [CAIXA, TEXTO_NA_CAIXA] {
        assert_eq!(
            depois.elemento(id).expect("elemento").bruto["strokeColor"],
            "#aabbcc"
        );
    }
    digitar_cor(&mut session, TRACO, "transparent");
    let tres = esperar_gravar(&mut session, ARQUIVO, &dois);
    assert_eq!(caixa(&tres, "strokeColor"), "transparent");

    // O que não é cor é recusado: nada muda e a seleção fica.
    let antes = session.active_text();
    digitar_cor(&mut session, FUNDO, "#12g");
    assert_eq!(session.active_text(), antes);
    assert_eq!(estado(&session).selecao(), [CAIXA]);

    // Clicar no desenho com a cor digitada a aplica em quem estava selecionado.
    session.click_label(FUNDO);
    session.type_text("#f5a96c");
    clicar(&mut session, NO_VAZIO);
    let quatro = esperar_gravar(&mut session, ARQUIVO, &tres);
    assert_eq!(caixa(&quatro, "backgroundColor"), "#f5a96c");
    assert!(estado(&session).selecao().is_empty());
}
