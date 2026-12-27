//! Verificação independente da G4 (U27B): testes que tentam quebrar a edição de desenhos. A régua
//! é o contrato de `src/excalidraw/escrita.rs` e a de que o arquivo continua abrindo no Obsidian
//! sem perder nada.

use super::*;
use rustidian::excalidraw::vista::Estado;
use rustidian::excalidraw::{Cena, CenaEditavel, Envelope, TipoBloco, texto_novo};
use rustidian::panes::Orientation;
use serde_json::{Value, json};

const AMOSTRA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/amostra-completa.excalidraw.md"
));
const COMPRIMIDA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/amostra-completa-comprimida.excalidraw.md"
));
const ABRIR_MD: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/abrir-md.excalidraw.md"
));
const FOTO: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/Anexos/foto.png"
));

const ARQUIVO: &str = "Amostra.excalidraw.md";
const CAIXA: &str = "cxEntradaAbc123_-XyZ9";
const TEXTO_NA_CAIXA: &str = "Tx1caixa";
const DESTINO: &str = "Bx2destn";
const SETA: &str = "setaLigaCaixas_0001ab";
const TEXTO_SOLTO: &str = "Tx2solto";
/// Pontos do desenho: o meio da caixa, o do texto solto e um canto sem nada.
const NA_CAIXA: [f32; 2] = [150.0, 105.0];
const NO_TEXTO: [f32; 2] = [95.0, 225.0];
const NO_VAZIO: [f32; 2] = [300.0, 330.0];

// ---------------------------------------------------------------------------------- andaime

fn cofre_com(nome: &str, texto: &str) -> Session {
    Session::open_with(&[(nome, texto.as_bytes()), ("Anexos/foto.png", FOTO)])
}

fn abrir(session: &mut Session, nome: &str) {
    session.app_mut().open_note(Path::new(nome));
    session.settle();
}

/// Duas abas: a `Home.md` e, ativa, o desenho.
fn duas_abas() -> Session {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    abrir(&mut session, "Home.md");
    session.app_mut().open_note_at(Path::new(ARQUIVO), true);
    session.settle();
    assert_eq!(session.app().tabs.len(), 2);
    assert!(desenho_ativo(&session));
    session
}

fn desenho_ativo(session: &Session) -> bool {
    let app = session.app();
    app.tabs
        .get(app.active)
        .is_some_and(|tab| tab.is_drawing_tab())
}

fn estado(session: &Session) -> &Estado {
    let app = session.app();
    app.desenhos
        .estado(app.tabs[app.active].id())
        .expect("aba de desenho")
}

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

fn arrastar(session: &mut Session, de: [f32; 2], delta: [f32; 2]) {
    let inicio = na_tela(session, de);
    let fim = na_tela(session, [de[0] + delta[0], de[1] + delta[1]]);
    mover(session, inicio);
    botao(session, inicio, true);
    mover(session, fim);
    botao(session, fim, false);
    session.settle();
}

/// Passa quadros por tempo de sobra para o autosave (600 ms) agir.
fn passar(session: &mut Session, milissegundos: u64) {
    let fim = Instant::now() + Duration::from_millis(milissegundos);
    while Instant::now() < fim {
        session.harness.step();
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn no_disco(session: &Session, nome: &str) -> String {
    std::fs::read_to_string(session.path(nome)).expect("o desenho no cofre")
}

fn esperar_gravar(session: &mut Session, nome: &str, antes: &str) -> String {
    let (caminho, antes) = (session.path(nome), antes.to_owned());
    session.wait_for(move |app| {
        !app.tabs[app.active].document.dirty()
            && std::fs::read_to_string(&caminho).is_ok_and(|texto| texto != antes)
    });
    no_disco(session, nome)
}

fn cena_de(texto: &str) -> Cena {
    Cena::de(&Envelope::ler(texto).expect("envelope")).expect("cena")
}

fn numero(cena: &Cena, id: &str, chave: &str) -> f64 {
    cena.elemento(id).expect("elemento").bruto[chave]
        .as_f64()
        .expect("número")
}

fn elemento(id: &str, tipo: &str, [x, y, largura, altura]: [i64; 4], extra: Value) -> Value {
    let mut base = json!({
        "id": id, "type": tipo, "x": x, "y": y, "width": largura, "height": altura,
        "angle": 0, "strokeColor": "#1e1e1e", "backgroundColor": "transparent",
        "fillStyle": "solid", "strokeWidth": 2, "strokeStyle": "solid", "roughness": 0,
        "opacity": 100, "groupIds": [], "frameId": null, "roundness": null, "seed": 1,
        "version": 1, "versionNonce": 1, "isDeleted": false, "boundElements": null,
        "updated": 1, "link": null, "locked": false
    });
    if let (Some(base), Value::Object(extra)) = (base.as_object_mut(), extra) {
        base.extend(extra);
    }
    base
}

fn desenho_md(elementos: Vec<Value>) -> String {
    let cena = json!({
        "type": "excalidraw", "version": 2, "source": "rustidian", "elements": elementos,
        "appState": {"viewBackgroundColor": "#ffffff"}, "files": {}
    });
    format!(
        "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```json\n{cena}\n```\n%%\n"
    )
}

// ------------------------------------------------------------------- gestos interrompidos

#[test]
fn trocar_de_aba_no_meio_do_arrasto_nao_leva_a_caixa_para_onde_o_mouse_andou() {
    let mut session = duas_abas();
    let inicio = na_tela(&session, NA_CAIXA);
    let meio = na_tela(&session, [NA_CAIXA[0] + 60.0, NA_CAIXA[1]]);
    let longe = na_tela(&session, [NA_CAIXA[0] + 20.0, NA_CAIXA[1] + 220.0]);
    mover(&mut session, inicio);
    botao(&mut session, inicio, true);
    mover(&mut session, meio);
    session.key(CTRL, egui::Key::Tab);
    assert!(!desenho_ativo(&session), "Ctrl+Tab saiu do desenho");
    // Solta na outra aba e só depois leva o mouse para longe.
    botao(&mut session, meio, false);
    mover(&mut session, longe);
    session.settle();
    session.key(CTRL, egui::Key::Tab);
    assert!(desenho_ativo(&session), "Ctrl+Tab voltou ao desenho");
    passar(&mut session, 1200);
    let cena = cena_de(&no_disco(&session, ARQUIVO));
    let (x, y) = (numero(&cena, CAIXA, "x"), numero(&cena, CAIXA, "y"));
    assert!(
        (y - 60.0).abs() < 1.0 && ((x - 40.0).abs() < 1.0 || (x - 100.0).abs() < 1.0),
        "a caixa devia ficar na origem (40,60) ou onde estava na troca (100,60); foi para ({x},{y}) sem botão apertado"
    );
}

#[test]
fn esc_no_meio_do_arrasto_nao_grava_nada() {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    abrir(&mut session, ARQUIVO);
    let inicio = na_tela(&session, NA_CAIXA);
    let meio = na_tela(&session, [NA_CAIXA[0] + 60.0, NA_CAIXA[1] + 40.0]);
    mover(&mut session, inicio);
    botao(&mut session, inicio, true);
    mover(&mut session, meio);
    session.key(egui::Modifiers::NONE, egui::Key::Escape);
    let depois = na_tela(&session, [NA_CAIXA[0] + 90.0, NA_CAIXA[1] + 80.0]);
    mover(&mut session, depois);
    botao(&mut session, depois, false);
    passar(&mut session, 1200);
    assert_eq!(session.active_text(), AMOSTRA);
    assert_eq!(no_disco(&session, ARQUIVO), AMOSTRA);
}

#[test]
fn sair_da_janela_e_soltar_fora_encerra_o_gesto() {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    abrir(&mut session, ARQUIVO);
    let inicio = na_tela(&session, NA_CAIXA);
    let meio = na_tela(&session, [NA_CAIXA[0] + 60.0, NA_CAIXA[1]]);
    mover(&mut session, inicio);
    botao(&mut session, inicio, true);
    mover(&mut session, meio);
    session.harness.event(egui::Event::PointerGone);
    session.harness.step();
    botao(&mut session, egui::pos2(-40.0, -40.0), false);
    session.settle();
    let gravado = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let x = numero(&cena_de(&gravado), CAIXA, "x");
    // O mouse volta sem botão: nada mais anda.
    let outro = na_tela(&session, [400.0, 300.0]);
    mover(&mut session, outro);
    passar(&mut session, 900);
    assert_eq!(no_disco(&session, ARQUIVO), gravado, "x gravado: {x}");
}

#[test]
fn arquivo_mudado_por_fora_no_meio_do_arrasto_fica_como_veio() {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    abrir(&mut session, ARQUIVO);
    let inicio = na_tela(&session, NA_CAIXA);
    let meio = na_tela(&session, [NA_CAIXA[0] + 60.0, NA_CAIXA[1]]);
    mover(&mut session, inicio);
    botao(&mut session, inicio, true);
    mover(&mut session, meio);
    let fora = AMOSTRA.replace("Esta linha é texto do usuário.", "Linha escrita por fora.");
    std::fs::write(session.path(ARQUIVO), &fora).expect("escrita por fora");
    let esperado = fora.clone();
    session.wait_for(move |app| app.tabs[app.active].document.text == esperado);
    session.settle();
    botao(&mut session, meio, false);
    passar(&mut session, 1200);
    session.key(CTRL, egui::Key::Z);
    passar(&mut session, 900);
    assert_eq!(no_disco(&session, ARQUIVO), fora);
}

#[test]
fn texto_digitado_no_campo_nao_se_perde_ao_fechar_a_aba() {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    abrir(&mut session, ARQUIVO);
    clicar(&mut session, NO_TEXTO);
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.key(CTRL, egui::Key::A);
    session.type_text("Nunca perder");
    session.key(CTRL, egui::Key::W);
    passar(&mut session, 1200);
    assert!(session.app().tabs.is_empty(), "o Ctrl+W fechou a aba");
    assert!(
        no_disco(&session, ARQUIVO).contains("Nunca perder"),
        "o texto digitado sumiu ao fechar a aba, sem pergunta nem gravação"
    );
}

#[test]
fn campo_de_texto_aberto_nao_trava_o_desenho_depois_de_trocar_de_aba() {
    let mut session = duas_abas();
    clicar(&mut session, NO_TEXTO);
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.type_text(" mais");
    session.key(CTRL, egui::Key::Tab);
    assert!(!desenho_ativo(&session));
    session.key(CTRL, egui::Key::Tab);
    assert!(desenho_ativo(&session));
    // Clicar fora confirma o campo; o segundo clique seleciona a caixa.
    clicar(&mut session, NO_VAZIO);
    clicar(&mut session, NA_CAIXA);
    passar(&mut session, 900);
    assert_eq!(
        estado(&session).selecao(),
        [CAIXA],
        "os cliques no desenho são ignorados: o campo ficou aberto sem foco"
    );
}

// ------------------------------------------------------------------- desfazer e reabrir

#[test]
fn ctrl_z_alem_do_inicio_e_depois_de_reabrir_nao_grava_de_novo() {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    abrir(&mut session, ARQUIVO);
    clicar(&mut session, NA_CAIXA);
    session.key(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
    let um = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    session.key(CTRL, egui::Key::Z);
    let dois = esperar_gravar(&mut session, ARQUIVO, &um);
    for _ in 0..4 {
        session.key(CTRL, egui::Key::Z);
    }
    passar(&mut session, 900);
    assert_eq!(no_disco(&session, ARQUIVO), dois);
    let (antes, depois) = (cena_de(AMOSTRA), cena_de(&dois));
    for (a, d) in antes.elementos.iter().zip(&depois.elementos) {
        for (chave, valor) in &a.bruto {
            if !["version", "versionNonce", "updated"].contains(&chave.as_str()) {
                assert_eq!(Some(valor), d.bruto.get(chave), "{}: {chave}", a.id);
            }
        }
    }
    session.key(CTRL, egui::Key::W);
    abrir(&mut session, ARQUIVO);
    clicar(&mut session, NA_CAIXA);
    session.key(CTRL, egui::Key::Z);
    passar(&mut session, 900);
    assert_eq!(no_disco(&session, ARQUIVO), dois);
}

#[test]
fn arrastar_e_voltar_ao_lugar_nao_grava() {
    // A seta como outro programa a deixou: a ponta não está exatamente onde a nossa conta a poria.
    let original = AMOSTRA.replace("\"x\": 264,", "\"x\": 270,");
    assert_ne!(original, AMOSTRA);
    let mut session = cofre_com(ARQUIVO, &original);
    abrir(&mut session, ARQUIVO);
    let inicio = na_tela(&session, NA_CAIXA);
    let meio = na_tela(&session, [NA_CAIXA[0] + 60.0, NA_CAIXA[1] + 40.0]);
    mover(&mut session, inicio);
    botao(&mut session, inicio, true);
    mover(&mut session, meio);
    mover(&mut session, inicio);
    botao(&mut session, inicio, false);
    passar(&mut session, 1200);
    let depois = no_disco(&session, ARQUIVO);
    let seta = numero(&cena_de(&depois), SETA, "x");
    assert!(
        depois == original,
        "nada mudou para o usuário, mas o arquivo foi regravado (seta.x {seta}, era 270)"
    );
}

// ------------------------------------------------------------------- teclado fora do desenho

#[test]
fn letras_no_campo_de_texto_e_na_paleta_nao_trocam_a_ferramenta() {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    abrir(&mut session, ARQUIVO);
    clicar(&mut session, NO_TEXTO);
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.key(egui::Modifiers::NONE, egui::Key::R);
    session.key(egui::Modifiers::NONE, egui::Key::Delete);
    session.key(egui::Modifiers::NONE, egui::Key::Escape);
    session.key(CTRL, egui::Key::P);
    session.key(egui::Modifiers::NONE, egui::Key::R);
    session.key(egui::Modifiers::NONE, egui::Key::Escape);
    arrastar(&mut session, NO_VAZIO, [100.0, 60.0]);
    passar(&mut session, 900);
    assert_eq!(no_disco(&session, ARQUIVO), AMOSTRA);
}

#[test]
fn ctrl_d_numa_nota_depois_de_usar_o_desenho_continua_sendo_o_do_editor() {
    let mut session = Session::open_with(&[
        (ARQUIVO, AMOSTRA.as_bytes()),
        ("Anexos/foto.png", FOTO),
        ("Multi.md", b"um dois um"),
    ]);
    abrir(&mut session, ARQUIVO);
    clicar(&mut session, NA_CAIXA);
    session.app_mut().open_note_at(Path::new("Multi.md"), true);
    session.settle();
    session.command("Source editing");
    session.settle();
    session.key(CTRL, egui::Key::Home);
    session.key(CTRL, egui::Key::D);
    session.key(CTRL, egui::Key::D);
    session.type_text("tres");
    assert_eq!(session.active_text(), "tres dois tres");
    assert_eq!(no_disco(&session, ARQUIVO), AMOSTRA);
}

// ------------------------------------------------------------------- formatos e painéis

#[test]
fn o_desenho_nos_dois_paineis_edita_uma_vez_so() {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    abrir(&mut session, ARQUIVO);
    session.command("Dividir à direita");
    session.settle();
    assert_eq!(session.app().tabs.len(), 1);
    arrastar(&mut session, NA_CAIXA, [60.0, 0.0]);
    let um = esperar_gravar(&mut session, ARQUIVO, AMOSTRA);
    let x = numero(&cena_de(&um), CAIXA, "x");
    assert!((x - 100.0).abs() < 1.0, "{x}");
    session.key(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
    let dois = esperar_gravar(&mut session, ARQUIVO, &um);
    let x = numero(&cena_de(&dois), CAIXA, "x");
    assert!((x - 110.0).abs() < 1.0, "{x}");
    session.key(CTRL, egui::Key::Z);
    let tres = esperar_gravar(&mut session, ARQUIVO, &dois);
    let x = numero(&cena_de(&tres), CAIXA, "x");
    assert!((x - 100.0).abs() < 1.0, "{x}");
}

#[test]
fn o_desenho_ao_lado_de_uma_nota_nao_rouba_o_teclado_dela() {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    abrir(&mut session, ARQUIVO);
    clicar(&mut session, NA_CAIXA);
    session
        .app_mut()
        .open_note_in_other_pane(Path::new("Second.md"), Orientation::Side);
    session.settle();
    session.command("Source editing");
    session.settle();
    session.key(CTRL, egui::Key::End);
    session.type_text("rvd");
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.key(egui::Modifiers::NONE, egui::Key::Backspace);
    assert_eq!(session.active_text(), format!("{SECOND}rvd"));
    passar(&mut session, 900);
    assert_eq!(no_disco(&session, ARQUIVO), AMOSTRA);
}

#[test]
fn excalidraw_puro_abre_edita_e_continua_json() {
    let original = json!({
        "type": "excalidraw", "version": 2, "source": "x",
        "elements": [elemento("Rt000001", "rectangle", [40, 60, 220, 90], json!({"backgroundColor": "#a5d8ff"}))],
        "appState": {"viewBackgroundColor": "#ffffff"}, "files": {}
    })
    .to_string();
    let mut session = cofre_com("Antigo.excalidraw", &original);
    abrir(&mut session, "Antigo.excalidraw");
    let erro = session.app().error.clone();
    assert!(desenho_ativo(&session), "o .excalidraw não abriu: {erro:?}");
    clicar(&mut session, NA_CAIXA);
    session.key(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
    let novo = esperar_gravar(&mut session, "Antigo.excalidraw", &original);
    let lido: Value = serde_json::from_str(&novo).expect("continua sendo só JSON");
    assert_eq!(lido["elements"][0]["x"], 50);
}

#[test]
fn com_open_md_abre_como_texto_e_editar_o_desenho_mantem_o_frontmatter() {
    let mut session = cofre_com(ARQUIVO, ABRIR_MD);
    abrir(&mut session, ARQUIVO);
    assert!(!desenho_ativo(&session));
    session.key(egui::Modifiers::NONE, egui::Key::R);
    session.key(egui::Modifiers::NONE, egui::Key::Delete);
    assert_eq!(no_disco(&session, ARQUIVO), ABRIR_MD);
    session.key(CTRL, egui::Key::E);
    assert!(desenho_ativo(&session), "Ctrl+E leva ao desenho");
    arrastar(&mut session, [110.0, 75.0], [30.0, 20.0]);
    let novo = esperar_gravar(&mut session, ARQUIVO, ABRIR_MD);
    let fim = ABRIR_MD.find("## Text Elements").expect("seção");
    assert_eq!(&novo[..fim], &ABRIR_MD[..fim]);
}

#[test]
fn clicar_num_embeddable_para_selecionar_nao_sai_do_desenho() {
    let original = desenho_md(vec![elemento(
        "Em000001",
        "embeddable",
        [40, 60, 220, 90],
        json!({"link": "[[Second]]"}),
    )]);
    let mut session = cofre_com(ARQUIVO, &original);
    abrir(&mut session, ARQUIVO);
    clicar(&mut session, NA_CAIXA);
    let app = session.app();
    let caminho = app.tabs[app.active].document.path.clone();
    assert!(
        caminho.ends_with(ARQUIVO),
        "o clique de seleção seguiu o link e abriu {}",
        caminho.display()
    );
}

// ------------------------------------------------------------------- desenho grande

fn grande() -> String {
    let elementos = (0..2000_i64)
        .map(|i| {
            let id = format!("R{i:07}");
            elemento(
                &id,
                "rectangle",
                [(i % 50) * 40, (i / 50) * 30, 30, 20],
                json!({"backgroundColor": "#a5d8ff"}),
            )
        })
        .collect();
    desenho_md(elementos)
}

#[test]
fn desenho_de_2000_elementos_arrasta_sem_travar_e_sem_gravar_no_meio() {
    let original = grande();
    assert!(original.len() > 256 * 1024);
    let mut session = cofre_com(ARQUIVO, &original);
    abrir(&mut session, ARQUIVO);
    session.wait_for(|app| {
        app.desenhos
            .estado(app.tabs[app.active].id())
            .is_some_and(|estado| estado.itens() == 2000)
    });
    session.settle();
    let canto = estado(&session).area().min + egui::vec2(8.0, 8.0);
    mover(&mut session, canto);
    botao(&mut session, canto, true);
    botao(&mut session, canto, false);
    session.settle();
    session.key(CTRL, egui::Key::A);
    assert_eq!(estado(&session).selecao().len(), 2000);
    let inicio = na_tela(&session, [15.0, 10.0]);
    mover(&mut session, inicio);
    botao(&mut session, inicio, true);
    // O primeiro quadro monta a cena editável; mede-se a partir do terceiro.
    mover(&mut session, inicio + egui::vec2(10.0, 10.0));
    mover(&mut session, inicio + egui::vec2(12.0, 12.0));
    let relogio = Instant::now();
    for passo in 0..3 {
        mover(
            &mut session,
            inicio + egui::vec2(14.0 + passo as f32 * 2.0, 14.0),
        );
    }
    let por_quadro = relogio.elapsed() / 3;
    assert_eq!(session.active_text(), original, "nada se grava no arrasto");
    eprintln!("2000 selecionados: {por_quadro:?} por quadro de arrasto");
    botao(&mut session, inicio + egui::vec2(18.0, 14.0), false);
    session.settle();
    assert_ne!(session.active_text(), original, "soltar grava");
    assert!(
        por_quadro < Duration::from_millis(500),
        "cada quadro do arrasto levou {por_quadro:?}"
    );
}

#[test]
fn mover_e_cancelar_2000_elementos_e_rapido() {
    let original = grande();
    let mut cena = CenaEditavel::ler(&original).expect("cena");
    let ids: Vec<String> = cena.cena().elementos.iter().map(|e| e.id.clone()).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    cena.mover(&ids, 1.0, 1.0).expect("mover");
    let relogio = Instant::now();
    cena.cancelar_passo();
    let cancelar = relogio.elapsed();
    let relogio = Instant::now();
    cena.mover(&ids, 2.0, 2.0).expect("mover");
    let mover = relogio.elapsed();
    eprintln!("2000 elementos: mover {mover:?}, cancelar {cancelar:?}");
    assert!(
        cancelar < Duration::from_millis(400),
        "o arrasto chama cancelar_passo a cada quadro e ele levou {cancelar:?} (mover: {mover:?})"
    );
}

// ------------------------------------------------------------------- a cena e o arquivo

#[test]
fn textos_com_marcas_das_secoes_gravam_e_releem_iguais() {
    let casos = [
        "a ^ b",
        "a ^abc",
        "x ^2\n\ny",
        "senha ^12345678\nfim",
        "antes\n## Drawing\ndepois",
        "a\n%%\nb",
        "a\n## Element Links\nb",
        "```\ncodigo\n```",
        "[[Nota]] e [[aberto",
        "linha1\r\nlinha2 😀 [[a|b]]",
    ];
    let mut falhas = Vec::new();
    for caso in casos {
        let mut cena = CenaEditavel::ler(AMOSTRA).expect("cena");
        cena.alterar_texto(TEXTO_SOLTO, caso, None)
            .expect("alterar");
        cena.concluir_passo();
        match texto_novo(AMOSTRA, &cena) {
            Ok(Some(novo)) => {
                let lida = cena_de(&novo);
                let esperado = caso.replace("\r\n", "\n");
                let texto = lida.textos_md.get(TEXTO_SOLTO).cloned();
                let na_caixa = lida.textos_md.get(TEXTO_NA_CAIXA).map(String::as_str);
                if texto.as_deref() != Some(esperado.as_str())
                    || na_caixa != Some("Caixa de entrada")
                    || lida.links_md.len() != 1
                    || lida.arquivos_md.len() != 1
                {
                    falhas.push(format!("{caso:?}: gravou, mas releu {texto:?}"));
                }
            }
            outro => falhas.push(format!("{caso:?}: {:?}", outro.map(|o| o.is_some()))),
        }
    }
    assert!(falhas.is_empty(), "\n{}", falhas.join("\n"));
}

#[test]
fn crlf_com_bom_e_comprimido_continuam_como_vieram() {
    let original = format!("\u{feff}{}", AMOSTRA.replace('\n', "\r\n"));
    let mut cena = CenaEditavel::ler(&original).expect("cena");
    cena.alterar_texto(TEXTO_SOLTO, "um\ndois 😀", None)
        .expect("alterar");
    cena.mover(&[CAIXA], 5.0, 5.0).expect("mover");
    cena.concluir_passo();
    let novo = texto_novo(&original, &cena).expect("grava").expect("mudou");
    assert!(novo.starts_with('\u{feff}'));
    assert_eq!(
        novo.matches('\n').count(),
        novo.matches("\r\n").count(),
        "sobrou um LF solto"
    );
    let fim = original.find("## Text Elements").expect("seção");
    assert_eq!(&novo[..fim], &original[..fim]);
    assert!(novo.contains("um\r\ndois 😀 ^Tx2solto"));

    let mut cena = CenaEditavel::ler(COMPRIMIDA).expect("cena");
    cena.alterar_texto(TEXTO_SOLTO, "três ``` 😀", None)
        .expect("alterar");
    cena.concluir_passo();
    let novo = texto_novo(COMPRIMIDA, &cena)
        .expect("grava")
        .expect("mudou");
    let envelope = Envelope::ler(&novo).expect("envelope");
    assert_eq!(envelope.tipo, TipoBloco::Comprimido);
    assert_eq!(
        cena_de(&novo)
            .textos_md
            .get(TEXTO_SOLTO)
            .map(String::as_str),
        Some("três ``` 😀")
    );
    let antigo = Envelope::ler(COMPRIMIDA).expect("envelope");
    assert_eq!(&novo[envelope.bloco.end..], &COMPRIMIDA[antigo.bloco.end..]);
}

#[test]
fn apagar_forma_com_seta_e_rotulo_e_desfazer_volta_tudo() {
    let mut cena = CenaEditavel::ler(AMOSTRA).expect("cena");
    let medido = rustidian::excalidraw::TextoMedido {
        quebrado: "liga".to_owned(),
        largura: 40.0,
        altura: 25.0,
    };
    let rotulo = cena
        .inserir_texto_em(SETA, "liga", &medido)
        .expect("rótulo");
    cena.concluir_passo();
    let com_rotulo = texto_novo(AMOSTRA, &cena).expect("grava").expect("mudou");

    cena.apagar(&[CAIXA]).expect("apagar");
    cena.concluir_passo();
    let sem_caixa = texto_novo(&com_rotulo, &cena)
        .expect("grava")
        .expect("mudou");
    let lida = cena_de(&sem_caixa);
    let seta = &lida.elemento(SETA).expect("seta").bruto;
    assert!(seta["startBinding"].is_null());
    assert_eq!(seta["endBinding"]["elementId"], DESTINO);
    assert_eq!(seta["boundElements"][0]["id"], rotulo.as_str());
    assert!(!lida.textos_md.contains_key(TEXTO_NA_CAIXA));
    assert!(lida.textos_md.contains_key(&rotulo));

    cena.apagar(&[SETA]).expect("apagar");
    cena.concluir_passo();
    let sem_seta = texto_novo(&sem_caixa, &cena)
        .expect("grava")
        .expect("mudou");
    let lida = cena_de(&sem_seta);
    assert_eq!(
        lida.elemento(&rotulo).expect("rótulo").bruto["isDeleted"],
        true
    );
    let presos = lida.elemento(DESTINO).expect("destino").bruto["boundElements"]
        .as_array()
        .map_or(0, Vec::len);
    assert_eq!(presos, 0);

    assert!(cena.desfazer());
    assert!(cena.desfazer());
    let volta = texto_novo(&sem_seta, &cena).expect("grava").expect("mudou");
    let (antes, depois) = (cena_de(&com_rotulo), cena_de(&volta));
    for (a, d) in antes.elementos.iter().zip(&depois.elementos) {
        for (chave, valor) in &a.bruto {
            if !["version", "versionNonce", "updated"].contains(&chave.as_str()) {
                assert_eq!(Some(valor), d.bruto.get(chave), "{}: {chave}", a.id);
            }
        }
    }
    assert_eq!(antes.textos_md, depois.textos_md);
    assert_eq!(antes.links_md, depois.links_md);
}

#[test]
fn duplicar_grupos_aninhados_com_seta_presa_aponta_para_as_copias() {
    let mut cena = CenaEditavel::ler(AMOSTRA).expect("cena");
    cena.agrupar(&[CAIXA, DESTINO, SETA]).expect("grupo");
    cena.concluir_passo();
    cena.agrupar(&[CAIXA, DESTINO, SETA, TEXTO_SOLTO])
        .expect("grupo de fora");
    cena.concluir_passo();
    let pedidos = [CAIXA, DESTINO, SETA, TEXTO_SOLTO];
    let novos = cena.duplicar(&pedidos, 10.0, 10.0).expect("duplicar");
    cena.concluir_passo();
    let lida = cena_de(&texto_novo(AMOSTRA, &cena).expect("grava").expect("mudou"));
    let [caixa, destino, seta, solto] = [0, 1, 2, 3].map(|i| {
        lida.elemento(&novos[i])
            .unwrap_or_else(|| panic!("cópia {i}"))
    });
    assert_eq!(seta.bruto["startBinding"]["elementId"], caixa.id.as_str());
    assert_eq!(seta.bruto["endBinding"]["elementId"], destino.id.as_str());
    let presos = caixa.bruto["boundElements"].as_array().expect("presos");
    assert_eq!(presos.len(), 2);
    for preso in presos {
        let id = preso["id"].as_str().expect("id");
        assert_ne!(id, SETA);
        assert_ne!(id, TEXTO_NA_CAIXA);
        assert!(lida.elemento(id).is_some(), "{id}");
    }
    let originais = &lida.elemento(CAIXA).expect("caixa").geo.grupos;
    assert_eq!(caixa.geo.grupos.len(), 2);
    assert_eq!(caixa.geo.grupos, destino.geo.grupos);
    assert_eq!(solto.geo.grupos.last(), caixa.geo.grupos.last());
    assert_eq!(solto.geo.grupos.len(), 1);
    assert!(caixa.geo.grupos.iter().all(|g| !originais.contains(g)));
}

#[test]
fn tirar_um_elemento_da_moldura_tira_o_frame_id() {
    let original = desenho_md(vec![
        elemento("Fr000001", "frame", [0, 0, 300, 200], json!({"name": "M"})),
        elemento(
            "Rt000001",
            "rectangle",
            [50, 50, 60, 40],
            json!({"frameId": "Fr000001"}),
        ),
    ]);
    let mut cena = CenaEditavel::ler(&original).expect("cena");
    cena.mover(&["Rt000001"], 800.0, 0.0).expect("mover");
    cena.concluir_passo();
    let lida = cena_de(&texto_novo(&original, &cena).expect("grava").expect("mudou"));
    let moldura = &lida.elemento("Rt000001").expect("retângulo").bruto["frameId"];
    assert!(
        moldura.is_null(),
        "o retângulo saiu da moldura e continua com frameId {moldura}: o Obsidian o recorta (some)"
    );
}

#[test]
fn mover_a_moldura_leva_o_que_esta_dentro() {
    let original = desenho_md(vec![
        elemento("Fr000001", "frame", [0, 0, 300, 200], json!({"name": "M"})),
        elemento(
            "Rt000001",
            "rectangle",
            [50, 50, 60, 40],
            json!({"frameId": "Fr000001"}),
        ),
    ]);
    let mut cena = CenaEditavel::ler(&original).expect("cena");
    cena.mover(&["Fr000001"], 800.0, 0.0).expect("mover");
    cena.concluir_passo();
    let lida = cena_de(&texto_novo(&original, &cena).expect("grava").expect("mudou"));
    let x = numero(&lida, "Rt000001", "x");
    assert!(
        (x - 850.0).abs() < 0.5,
        "a moldura andou 800 e o filho ficou em x={x}, fora dela"
    );
}

#[test]
fn em_modo_raw_editar_texto_e_mover_preserva_o_resto() {
    const RAW: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/excalidraw/raw.excalidraw.md"
    ));
    let original = RAW.replace("\r\n", "\n");
    let mut cena = CenaEditavel::ler(&original).expect("cena");
    cena.alterar_texto("Tq7mW2xa", "leite [[Mercado]]", None)
        .expect("alterar");
    cena.mover(&["Bx81kLmZ"], 30.0, 20.0).expect("mover");
    cena.concluir_passo();
    let novo = texto_novo(&original, &cena).expect("grava").expect("mudou");
    let fim = original.find("## Text Elements").expect("seção");
    assert_eq!(&novo[..fim], &original[..fim]);
    assert!(novo.contains("## Text Elements\nleite [[Mercado]] ^Tq7mW2xa\n"));
    assert!(novo.contains("Bx81kLmZ: [[Lista de compras]]\n"));
    assert!(novo.contains("9f3e0c7a51d2: [[Anexos/recibo.png]]\n"));
    let lida = cena_de(&novo);
    let texto = &lida.elemento("Tq7mW2xa").expect("texto").bruto;
    assert_eq!(texto["rawText"], "leite [[Mercado]]");
    assert_eq!(texto["originalText"], "leite [[Mercado]]");
    assert_eq!(numero(&lida, "Im5cV3bn", "version"), 1.0);
    assert!(numero(&lida, "Ar9pQ0zN", "version") > 5.0);
}
