//! Segunda rodada da verificação independente da G4 (U27B): perda de dado, compatibilidade com
//! o Excalidraw, gravação indevida, extras da G4e, desempenho e atalhos.

use super::*;
use rustidian::excalidraw::vista::Estado;
use rustidian::excalidraw::{Cena, CenaEditavel, Envelope, TextoMedido, TipoBloco, texto_novo};
use serde_json::{Value, json};

const AMOSTRA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/amostra-completa.excalidraw.md"
));
const COMPRIMIDA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/amostra-completa-comprimida.excalidraw.md"
));
const FOTO: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/Anexos/foto.png"
));

const ARQUIVO: &str = "Amostra.excalidraw.md";
const CAIXA: &str = "cxEntradaAbc123_-XyZ9";
const DESTINO: &str = "Bx2destn";
const SETA: &str = "setaLigaCaixas_0001ab";
const TEXTO_SOLTO: &str = "Tx2solto";
const NA_CAIXA: [f32; 2] = [150.0, 105.0];
const NO_TEXTO: [f32; 2] = [95.0, 225.0];
const NO_VAZIO: [f32; 2] = [300.0, 330.0];
const NA_SETA: [f32; 2] = [340.0, 105.0];

// ---------------------------------------------------------------------------------- andaime

fn cofre_com(nome: &str, texto: &str) -> Session {
    Session::open_with(&[(nome, texto.as_bytes()), ("Anexos/foto.png", FOTO)])
}

fn abrir(session: &mut Session, nome: &str) {
    session.app_mut().open_note(Path::new(nome));
    session.settle();
}

fn aberto(texto: &str) -> Session {
    let mut session = cofre_com(ARQUIVO, texto);
    abrir(&mut session, ARQUIVO);
    session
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

fn arrastar_na_tela(session: &mut Session, inicio: egui::Pos2, fim: egui::Pos2) {
    mover(session, inicio);
    botao(session, inicio, true);
    mover(session, fim);
    botao(session, fim, false);
    session.settle();
}

/// Arrasta de `de`, anda `delta` e volta antes de soltar.
fn ir_e_voltar(session: &mut Session, de: egui::Pos2, delta: egui::Vec2) {
    mover(session, de);
    botao(session, de, true);
    mover(session, de + delta);
    mover(session, de);
    botao(session, de, false);
    session.settle();
}

fn duplo(session: &mut Session, ponto: [f32; 2]) {
    session.settle();
    let pos = na_tela(session, ponto);
    super::canvas::double_click(session, pos);
    session.settle();
}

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

fn cena_de(texto: &str) -> Cena {
    Cena::de(&Envelope::ler(texto).expect("envelope")).expect("cena")
}

/// Os elementos vivos sem os carimbos, mais as seções: o que o usuário enxerga.
fn conteudo(texto: &str) -> Foto {
    let cena = cena_de(texto);
    let elementos = cena
        .elementos
        .iter()
        .filter(|e| !e.geo.apagado)
        .map(|e| {
            let mut bruto = e.bruto.clone();
            for chave in ["version", "versionNonce", "updated"] {
                bruto.remove(chave);
            }
            Value::Object(bruto)
        })
        .collect();
    let mut textos: Vec<_> = cena.textos_md.into_iter().collect();
    textos.sort();
    let mut links: Vec<_> = cena.links_md.into_iter().collect();
    links.sort();
    (elementos, textos, links)
}

/// Edita o texto solto pelo campo: seleciona tudo, digita e confirma com Enter.
fn abrir_campo_do_texto(session: &mut Session) {
    clicar(session, NO_TEXTO);
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.key(CTRL, egui::Key::A);
}

// ------------------------------------------------------------------- 1. textos, ida e volta

/// Grava `caso` no texto solto, relê, mexe em outra coisa, regrava e compara nas três voltas.
fn voltas(original: &str, caso: &str) -> Result<(), String> {
    let mut atual = original.to_owned();
    let mut cena = CenaEditavel::ler(&atual).map_err(|e| e.to_string())?;
    cena.alterar_texto(TEXTO_SOLTO, caso, None)
        .map_err(|e| e.to_string())?;
    cena.concluir_passo();
    for volta in 0..3 {
        match texto_novo(&atual, &cena) {
            Ok(Some(novo)) => atual = novo,
            outro => return Err(format!("volta {volta}: {:?}", outro.map(|o| o.is_some()))),
        }
        let lida = cena_de(&atual);
        let md = lida.textos_md.get(TEXTO_SOLTO).map(String::as_str);
        let json = lida
            .elemento(TEXTO_SOLTO)
            .and_then(|e| e.bruto["rawText"].as_str());
        if md != Some(caso) || json != Some(caso) {
            return Err(format!("volta {volta}: seção {md:?}, json {json:?}"));
        }
        cena = CenaEditavel::ler(&atual).map_err(|e| e.to_string())?;
        if let Ok(Some(_)) = texto_novo(&atual, &cena) {
            return Err("reabrir e não mexer regrava".to_owned());
        }
        cena.mover(&[CAIXA], 1.0, 0.0).map_err(|e| e.to_string())?;
        cena.concluir_passo();
    }
    Ok(())
}

fn todas_as_voltas(casos: &[&str]) {
    let crlf = AMOSTRA.replace('\n', "\r\n");
    let mut falhas = Vec::new();
    for caso in casos {
        for (nome, original) in [
            ("lf", AMOSTRA),
            ("crlf", crlf.as_str()),
            ("comprimido", COMPRIMIDA),
        ] {
            if let Err(erro) = voltas(original, caso) {
                falhas.push(format!("{nome} {caso:?}: {erro}"));
            }
        }
    }
    assert!(falhas.is_empty(), "\n{}", falhas.join("\n"));
}

#[test]
fn textos_com_marcas_e_emoji_voltam_identicos() {
    todas_as_voltas(&[
        "^abc123",
        "fim ^abc123",
        "## Drawing",
        "## Drawing\n```json\n{\"elements\":[]}\n```",
        "```compressed-json\nN4Ig\n```\n%%",
        "%%",
        "%% \nx",
        " ## Drawing",
        "## drawing ",
        "## Text Elements\n## Element Links\n## Embedded Files",
        "# Excalidraw Data",
        "a\n```\nb",
        "família 👨‍👩‍👧‍👦 🏳️‍🌈 ^👨‍👩‍👧",
        "zero\u{200B}largura no meio",
        "tab\there  \ncom espaço no fim ",
        "[[Nota|apelido]] ^x [[outra]]",
    ]);
}

#[test]
fn espaco_de_largura_zero_que_ja_era_do_usuario_nao_some() {
    todas_as_voltas(&["a \u{200B}^b", "%%\u{200B}", "## Drawing\u{200B}"]);
}

#[test]
fn linhas_em_branco_no_comeco_do_texto_nao_somem() {
    todas_as_voltas(&["\n\ndepois de duas linhas vazias"]);
}

#[test]
fn campo_de_texto_com_marcas_grava_e_reabrir_nao_muda_um_byte() {
    let mut session = aberto(AMOSTRA);
    abrir_campo_do_texto(&mut session);
    let digitado = "## Drawing ^abc123 👨‍👩‍👧 \u{200B}fim";
    session.type_text(digitado);
    session.key(CTRL, egui::Key::S);
    let gravado = no_disco(&session, ARQUIVO);
    assert_eq!(
        cena_de(&gravado)
            .textos_md
            .get(TEXTO_SOLTO)
            .map(String::as_str),
        Some(digitado),
        "Ctrl+S com o campo aberto"
    );
    for _ in 0..3 {
        session.key(CTRL, egui::Key::W);
        abrir(&mut session, ARQUIVO);
        clicar(&mut session, NO_TEXTO);
        session.key(egui::Modifiers::NONE, egui::Key::Enter);
        session.key(egui::Modifiers::NONE, egui::Key::Enter);
        passar(&mut session, 800);
        assert_eq!(no_disco(&session, ARQUIVO), gravado);
    }
}

// ------------------------------------------------------------------- 1. campo aberto e saídas

const DIGITADO: &str = "nao pode sumir";

fn campo_com_texto() -> Session {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    abrir(&mut session, "Home.md");
    session.app_mut().open_note_at(Path::new(ARQUIVO), true);
    session.settle();
    abrir_campo_do_texto(&mut session);
    session.type_text(DIGITADO);
    session
}

#[track_caller]
fn gravou_o_digitado(session: &mut Session) {
    passar(session, 1500);
    let erro = session.app().error.clone();
    assert!(
        no_disco(session, ARQUIVO).contains(DIGITADO),
        "o texto digitado não chegou ao disco (erro: {erro:?})"
    );
}

#[test]
fn campo_aberto_e_fechar_as_outras_abas() {
    let mut session = campo_com_texto();
    session.app_mut().active = 0;
    session.app_mut().request_close_other_tabs();
    session.settle();
    assert_eq!(session.app().tabs.len(), 1);
    gravou_o_digitado(&mut session);
}

#[test]
fn campo_aberto_e_fechar_as_abas_a_direita() {
    let mut session = campo_com_texto();
    let home = session.app().tabs[0].id();
    session.app_mut().request_close_tabs_to_right(home);
    session.settle();
    assert_eq!(session.app().tabs.len(), 1);
    gravou_o_digitado(&mut session);
}

#[test]
fn campo_aberto_e_abrir_outra_nota_na_mesma_aba() {
    let mut session = campo_com_texto();
    session.app_mut().open_note(Path::new("Second.md"));
    session.settle();
    gravou_o_digitado(&mut session);
}

#[test]
fn campo_aberto_e_voltar_no_historico_da_aba() {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    abrir(&mut session, "Home.md");
    abrir(&mut session, ARQUIVO);
    abrir_campo_do_texto(&mut session);
    session.type_text(DIGITADO);
    session.key(egui::Modifiers::ALT, egui::Key::ArrowLeft);
    gravou_o_digitado(&mut session);
}

#[test]
fn campo_aberto_e_nota_nova() {
    let mut session = campo_com_texto();
    session.key(CTRL, egui::Key::N);
    gravou_o_digitado(&mut session);
}

#[test]
fn campo_aberto_e_fechar_o_app() {
    let mut session = campo_com_texto();
    let ctx = session.harness.ctx.clone();
    session.app_mut().on_close_request(&ctx);
    assert!(
        no_disco(&session, ARQUIVO).contains(DIGITADO),
        "fechou o app sem gravar o campo"
    );
}

#[test]
fn campo_aberto_e_outro_desenho_na_mesma_aba() {
    let mut session = Session::open_with(&[
        (ARQUIVO, AMOSTRA.as_bytes()),
        ("Outro.excalidraw.md", AMOSTRA.as_bytes()),
        ("Anexos/foto.png", FOTO),
    ]);
    abrir(&mut session, ARQUIVO);
    abrir_campo_do_texto(&mut session);
    session.type_text(DIGITADO);
    session
        .app_mut()
        .open_note(Path::new("Outro.excalidraw.md"));
    session.settle();
    gravou_o_digitado(&mut session);
    assert_eq!(no_disco(&session, "Outro.excalidraw.md"), AMOSTRA);
}

// ------------------------------------------------------------------- 3. gravação indevida

fn nada_mudou(session: &mut Session, original: &str, quando: &str) {
    passar(session, 900);
    let disco = no_disco(session, ARQUIVO);
    if disco != original {
        let (a, b) = (cena_de(original), cena_de(&disco));
        let mudou: Vec<String> = a
            .elementos
            .iter()
            .zip(&b.elementos)
            .filter(|(a, b)| a.bruto != b.bruto)
            .map(|(a, b)| {
                let chaves: Vec<_> = a
                    .bruto
                    .iter()
                    .filter(|(k, v)| b.bruto.get(k.as_str()) != Some(v))
                    .map(|(k, v)| format!("{k}: {v} -> {:?}", b.bruto.get(k.as_str())))
                    .collect();
                format!("{} {chaves:?}", a.id)
            })
            .collect();
        panic!("{quando}: o arquivo foi regravado: {mudou:?}");
    }
}

#[test]
fn olhar_selecionar_e_cancelar_nao_grava_em_nenhum_formato() {
    let crlf = AMOSTRA.replace('\n', "\r\n");
    for original in [AMOSTRA, crlf.as_str(), COMPRIMIDA] {
        let mut session = aberto(original);
        clicar(&mut session, NA_CAIXA);
        session.key(CTRL, egui::Key::A);
        session.key(egui::Modifiers::NONE, egui::Key::Escape);
        duplo(&mut session, NO_TEXTO);
        session.key(egui::Modifiers::NONE, egui::Key::Escape);
        duplo(&mut session, NA_CAIXA);
        session.key(egui::Modifiers::NONE, egui::Key::Enter);
        duplo(&mut session, NO_VAZIO);
        session.key(egui::Modifiers::NONE, egui::Key::Enter);
        duplo(&mut session, NA_CAIXA);
        clicar(&mut session, NO_VAZIO);
        clicar(&mut session, NA_SETA);
        session.key(CTRL, egui::Key::F);
        session.type_text("linha");
        session.key(egui::Modifiers::NONE, egui::Key::Enter);
        session.key(egui::Modifiers::NONE, egui::Key::Delete);
        session.key(egui::Modifiers::NONE, egui::Key::Escape);
        session.key(CTRL, egui::Key::Z);
        session.key(CTRL, egui::Key::S);
        nada_mudou(&mut session, original, "olhar");
    }
}

#[test]
fn puxar_a_ponta_da_seta_e_voltar_nao_grava() {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NA_SETA);
    assert_eq!(estado(&session).selecao(), [SETA]);
    for ponta in [[264.0, 105.0], [416.0, 105.0]] {
        let de = na_tela(&session, ponta);
        ir_e_voltar(&mut session, de, egui::vec2(0.0, 90.0));
        nada_mudou(&mut session, AMOSTRA, "ponta vai e volta");
    }
}

#[test]
fn puxar_a_ponta_de_seta_com_folga_grande_e_voltar_nao_solta_a_ligacao() {
    // A seta como o Excalidraw a deixa com traço grosso: a ponta a 12 da forma, gap 12.
    let original = AMOSTRA
        .replace("\"x\": 264,", "\"x\": 272,")
        .replace("152", "136")
        .replace("\"gap\": 4", "\"gap\": 12");
    let mut session = aberto(&original);
    clicar(&mut session, NA_SETA);
    assert_eq!(estado(&session).selecao(), [SETA]);
    let de = na_tela(&session, [272.0, 105.0]);
    ir_e_voltar(&mut session, de, egui::vec2(0.0, 90.0));
    nada_mudou(&mut session, &original, "ponta com gap 12 vai e volta");
}

#[test]
fn redimensionar_pelo_meio_da_alca_e_mover_varios_e_voltar_nao_grava() {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NA_CAIXA);
    let canto = na_tela(&session, [260.0, 150.0]);
    ir_e_voltar(&mut session, canto, egui::vec2(60.0, 40.0));
    nada_mudou(&mut session, AMOSTRA, "redimensionar um");
    session.key(CTRL, egui::Key::A);
    let de = na_tela(&session, NA_CAIXA);
    ir_e_voltar(&mut session, de, egui::vec2(60.0, 40.0));
    nada_mudou(&mut session, AMOSTRA, "mover tudo");
}

#[test]
fn pegar_a_alca_fora_do_centro_e_voltar_nao_grava() {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NA_CAIXA);
    let canto = na_tela(&session, [260.0, 150.0]) + egui::vec2(4.0, 4.0);
    ir_e_voltar(&mut session, canto, egui::vec2(60.0, 40.0));
    nada_mudou(&mut session, AMOSTRA, "alça pega a 4 px do centro");
}

/// Um texto que a gravação recusa (ver o teste do espaço de largura zero).
const RECUSADO: &str = "a \u{200B}^b";

fn campo_com_texto_recusado() -> Session {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    abrir(&mut session, "Home.md");
    session.app_mut().open_note_at(Path::new(ARQUIVO), true);
    session.settle();
    abrir_campo_do_texto(&mut session);
    session.type_text(RECUSADO);
    session
}

#[test]
fn texto_que_nao_grava_impede_fechar_o_app_sem_perguntar() {
    let mut session = campo_com_texto_recusado();
    let ctx = session.harness.ctx.clone();
    session.app_mut().on_close_request(&ctx);
    let gravado = no_disco(&session, ARQUIVO) != AMOSTRA;
    assert!(
        gravado || session.app().pending.is_some(),
        "o app fecha sem perguntar e o texto do campo se perde"
    );
}

#[test]
fn texto_que_nao_grava_impede_fechar_as_outras_abas() {
    let mut session = campo_com_texto_recusado();
    session.app_mut().active = 0;
    session.app_mut().request_close_other_tabs();
    session.settle();
    let gravado = no_disco(&session, ARQUIVO) != AMOSTRA;
    assert!(
        gravado || session.app().tabs.len() == 2,
        "a aba com o texto não gravado foi fechada"
    );
}

#[test]
fn clicar_no_tamanho_e_na_cor_ja_marcados_nao_grava() {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NO_TEXTO);
    session.settle();
    session.click_label("Texto M");
    session.settle();
    nada_mudou(
        &mut session,
        AMOSTRA,
        "clicar em Texto M, que já está marcado",
    );
}

#[test]
fn com_a_edicao_desligada_nada_grava() {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    session.app_mut().editor_preferences.excalidraw_edit = false;
    abrir(&mut session, ARQUIVO);
    clicar(&mut session, NA_CAIXA);
    session.key(CTRL, egui::Key::A);
    session.key(egui::Modifiers::NONE, egui::Key::Delete);
    session.key(CTRL, egui::Key::D);
    session.key(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
    let de = na_tela(&session, NA_CAIXA);
    arrastar_na_tela(&mut session, de, de + egui::vec2(80.0, 50.0));
    duplo(&mut session, NO_VAZIO);
    session.type_text("x");
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.key(egui::Modifiers::NONE, egui::Key::R);
    let de = na_tela(&session, NO_VAZIO);
    arrastar_na_tela(&mut session, de, de + egui::vec2(80.0, 50.0));
    session.key(CTRL, egui::Key::S);
    nada_mudou(&mut session, AMOSTRA, "edição desligada");
}

// ------------------------------------------------------------------- 4. extras e desfazer

#[test]
fn minimapa_com_ferramenta_de_criar_na_mao_nao_cria_nada() {
    let mut session = aberto(AMOSTRA);
    session.click_label("Minimapa");
    session.settle();
    clicar(&mut session, NO_VAZIO);
    session.key(egui::Modifiers::NONE, egui::Key::R);
    let mapa = session.harness.get_by_label("Mapa do desenho").rect();
    arrastar_na_tela(
        &mut session,
        mapa.center(),
        mapa.center() + egui::vec2(30.0, 20.0),
    );
    nada_mudou(&mut session, AMOSTRA, "arrastar no minimapa");
}

#[track_caller]
fn desfaz_e_refaz(session: &mut Session, o_que: &str) {
    passar(session, 900);
    let feito = no_disco(session, ARQUIVO);
    assert_ne!(conteudo(&feito), conteudo(AMOSTRA), "{o_que}: não fez nada");
    session.key(CTRL, egui::Key::Z);
    passar(session, 900);
    assert_eq!(
        conteudo(&no_disco(session, ARQUIVO)),
        conteudo(AMOSTRA),
        "{o_que}: Ctrl+Z não voltou"
    );
    session.key(CTRL, egui::Key::Y);
    passar(session, 900);
    assert_eq!(
        conteudo(&no_disco(session, ARQUIVO)),
        conteudo(&feito),
        "{o_que}: Ctrl+Y não refez"
    );
}

#[test]
fn duplo_clique_na_seta_acrescenta_ponto_e_desfaz() {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NA_SETA);
    duplo(&mut session, NA_SETA);
    passar(&mut session, 900);
    let pontos = cena_de(&no_disco(&session, ARQUIVO))
        .elemento(SETA)
        .map(|e| e.geo.pontos.len());
    assert_eq!(pontos, Some(3));
    desfaz_e_refaz(&mut session, "ponto novo");
}

#[test]
fn tamanho_da_fonte_desfaz_e_refaz() {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NO_TEXTO);
    session.settle();
    session.click_label("Texto GG");
    session.settle();
    desfaz_e_refaz(&mut session, "fonte GG");
}

#[test]
fn prender_a_seta_pela_ponta_desfaz_e_refaz() {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NA_SETA);
    let de = na_tela(&session, [416.0, 105.0]);
    let ate = na_tela(&session, [450.0, 230.0]);
    arrastar_na_tela(&mut session, de, ate);
    desfaz_e_refaz(&mut session, "prender na imagem");
}

#[test]
fn biblioteca_volta_reciproca_e_desfaz() {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NA_CAIXA);
    session.key(CTRL, egui::Key::A);
    session.click_label("Ações");
    session.click_label("Salvar na biblioteca…");
    session.settle();
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    nada_mudou(&mut session, AMOSTRA, "salvar na biblioteca");
    clicar(&mut session, NO_VAZIO);
    session.click_label("Biblioteca");
    session.settle();
    session.click_label("Item 1");
    session.settle();
    passar(&mut session, 900);
    let problemas = reciprocidade(&no_disco(&session, ARQUIVO));
    assert!(problemas.is_empty(), "{problemas:?}");
    desfaz_e_refaz(&mut session, "item da biblioteca");
}

#[test]
fn duplo_clique_entra_no_grupo_e_apagar_desfaz() {
    let mut session = aberto(AMOSTRA);
    session.key(CTRL, egui::Key::A);
    clicar(&mut session, NA_CAIXA);
    session.key(CTRL, egui::Key::A);
    session.key(CTRL, egui::Key::G);
    clicar(&mut session, NO_VAZIO);
    clicar(&mut session, NA_CAIXA);
    let grupo = estado(&session).selecao().len();
    assert!(grupo > 3, "o clique pega o grupo: {grupo}");
    duplo(&mut session, NA_CAIXA);
    assert!(estado(&session).no_grupo());
    assert_eq!(estado(&session).selecao(), [CAIXA]);
    session.key(egui::Modifiers::NONE, egui::Key::Delete);
    passar(&mut session, 900);
    let gravado = no_disco(&session, ARQUIVO);
    assert!(
        cena_de(&gravado)
            .elemento(CAIXA)
            .expect("caixa")
            .geo
            .apagado
    );
    assert!(
        cena_de(&gravado)
            .elemento(DESTINO)
            .is_some_and(|e| !e.geo.apagado)
    );
    let problemas = reciprocidade(&gravado);
    assert!(problemas.is_empty(), "{problemas:?}");
}

// ------------------------------------------------------------------- 2. compatibilidade

/// Ligações que o Excalidraw espera nos dois sentidos, entre os elementos vivos.
fn reciprocidade(texto: &str) -> Vec<String> {
    let cena = cena_de(texto);
    let vivo = |id: &str| cena.elemento(id).filter(|e| !e.geo.apagado);
    let mut problemas = Vec::new();
    let mut ids = std::collections::HashSet::new();
    for e in &cena.elementos {
        if !ids.insert(e.id.as_str()) {
            problemas.push(format!("id repetido {}", e.id));
        }
        if e.geo.apagado {
            continue;
        }
        let presos: Vec<&str> = e.bruto["boundElements"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| i["id"].as_str())
            .collect();
        for preso in &presos {
            let volta = vivo(preso).is_some_and(|o| {
                [
                    &o.bruto.get("containerId"),
                    &o.bruto.get("startBinding").and_then(|b| b.get("elementId")),
                    &o.bruto.get("endBinding").and_then(|b| b.get("elementId")),
                ]
                .iter()
                .any(|v| v.and_then(Value::as_str) == Some(e.id.as_str()))
            });
            if !volta {
                problemas.push(format!("{} lista {preso}, que não aponta de volta", e.id));
            }
        }
        let aponta = [
            e.bruto.get("containerId").and_then(Value::as_str),
            e.bruto
                .get("startBinding")
                .and_then(|b| b["elementId"].as_str()),
            e.bruto
                .get("endBinding")
                .and_then(|b| b["elementId"].as_str()),
        ];
        for alvo in aponta.into_iter().flatten() {
            let lista = vivo(alvo).is_some_and(|o| {
                o.bruto["boundElements"]
                    .as_array()
                    .is_some_and(|l| l.iter().any(|i| i["id"] == e.id.as_str()))
            });
            if !lista {
                problemas.push(format!("{} aponta {alvo}, que não o lista", e.id));
            }
        }
        if let Some(moldura) = e.bruto.get("frameId").and_then(Value::as_str)
            && vivo(moldura).is_none()
        {
            problemas.push(format!("{} numa moldura que não existe", e.id));
        }
    }
    problemas
}

/// Os `index` na ordem da lista: únicos, crescentes e no formato.
fn indices_ruins(texto: &str) -> Vec<String> {
    let cena = cena_de(texto);
    let mut anterior = String::new();
    let mut ruins = Vec::new();
    for e in &cena.elementos {
        let Some(indice) = e.bruto.get("index").and_then(Value::as_str) else {
            ruins.push(format!("{} sem index", e.id));
            continue;
        };
        if indice <= anterior.as_str() {
            ruins.push(format!("{} {indice:?} depois de {anterior:?}", e.id));
        }
        anterior = indice.to_owned();
    }
    ruins
}

fn gravar(atual: &mut String, cena: &mut CenaEditavel) {
    cena.concluir_passo();
    if let Some(novo) = texto_novo(atual, cena).expect("grava") {
        *atual = novo;
    }
}

fn retangulo() -> serde_json::Map<String, Value> {
    json!({"type": "rectangle", "x": 0, "y": 400, "width": 50, "height": 40})
        .as_object()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn indices_continuam_validos_reordenando_inserindo_e_duplicando() {
    let mut texto = AMOSTRA.to_owned();
    let mut cena = CenaEditavel::ler(&texto).expect("cena");
    for volta in 0..80 {
        let id = if volta % 3 == 0 { DESTINO } else { CAIXA };
        cena.reordenar(&[id], false).expect("para trás");
        gravar(&mut texto, &mut cena);
        cena.reordenar(&[TEXTO_SOLTO], false).expect("para trás");
        cena.reordenar(&[id], true).expect("para a frente");
        if volta % 10 == 0 {
            cena.inserir(retangulo()).expect("inserir");
            cena.duplicar(&[CAIXA], 3.0, 3.0).expect("duplicar");
        }
        gravar(&mut texto, &mut cena);
        let ruins = indices_ruins(&texto);
        assert!(ruins.is_empty(), "volta {volta}: {ruins:?}");
    }
}

#[test]
fn indices_validos_depois_de_desfazer_uma_copia_ja_gravada() {
    let mut texto = AMOSTRA.to_owned();
    let mut cena = CenaEditavel::ler(&texto).expect("cena");
    cena.inserir(retangulo()).expect("inserir");
    gravar(&mut texto, &mut cena);
    assert!(cena.desfazer());
    gravar(&mut texto, &mut cena);
    cena.inserir(retangulo()).expect("inserir");
    gravar(&mut texto, &mut cena);
    let ruins = indices_ruins(&texto);
    assert!(ruins.is_empty(), "{ruins:?}");
}

#[test]
fn indices_validos_depois_de_dar_link_a_elemento_de_id_longo() {
    let mut texto = AMOSTRA.to_owned();
    let mut cena = CenaEditavel::ler(&texto).expect("cena");
    cena.dar_link(CAIXA, "[[Second]]").expect("link");
    gravar(&mut texto, &mut cena);
    assert_eq!(reciprocidade(&texto), Vec::<String>::new());
    let ruins = indices_ruins(&texto);
    assert!(ruins.is_empty(), "{ruins:?}");
}

type Foto = (Vec<Value>, Vec<(String, String)>, Vec<(String, String)>);

fn foto(cena: &CenaEditavel) -> Foto {
    let c = cena.cena();
    let elementos = c
        .elementos
        .iter()
        .map(|e| Value::Object(e.bruto.clone()))
        .collect();
    let mut textos: Vec<_> = c.textos_md.clone().into_iter().collect();
    textos.sort();
    let mut links: Vec<_> = c.links_md.clone().into_iter().collect();
    links.sort();
    (elementos, textos, links)
}

/// Uma operação sorteada, como o editor a faria (só sobre o que se seleciona).
fn sortear_operacao(cena: &mut CenaEditavel, dado: &mut fastrand::Rng) -> String {
    let todos: Vec<(String, String, bool)> = cena
        .cena()
        .elementos
        .iter()
        .filter(|e| !e.geo.apagado)
        .map(|e| {
            (
                e.id.clone(),
                e.bruto["type"].as_str().unwrap_or_default().to_owned(),
                e.geo.container.is_some(),
            )
        })
        .filter(|e| !e.2)
        .collect();
    if todos.is_empty() {
        cena.inserir(retangulo()).expect("inserir");
        return "inserir".to_owned();
    }
    let n = 1 + dado.usize(0..3.min(todos.len()));
    let mut ids: Vec<String> = Vec::new();
    while ids.len() < n {
        let id = todos[dado.usize(0..todos.len())].0.clone();
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let formas: Vec<&str> = todos
        .iter()
        .filter(|e| e.1 == "rectangle")
        .map(|e| e.0.as_str())
        .collect();
    let setas: Vec<&str> = todos
        .iter()
        .filter(|e| e.1 == "arrow")
        .map(|e| e.0.as_str())
        .collect();
    let qual = dado.u8(0..12);
    let feito = match qual {
        0 => cena.apagar(&refs),
        1 => cena.duplicar(&refs, 10.0, 10.0).map(|_| ()),
        2 => cena.agrupar(&refs),
        3 => cena.desagrupar(&refs),
        4 => cena.reordenar(&refs, dado.bool()),
        5 => cena.dar_link(refs[0], "[[Second]]").map(|_| ()),
        6 if !setas.is_empty() => {
            let seta = setas[dado.usize(0..setas.len())];
            let no_inicio = dado.bool();
            let outra = cena.elemento(seta).and_then(|e| {
                let ligacao = if no_inicio {
                    &e.geo.ligacao_fim
                } else {
                    &e.geo.ligacao_inicio
                };
                ligacao.as_ref().map(|l| l.elemento_id.clone())
            });
            let forma = (!formas.is_empty() && dado.bool())
                .then(|| formas[dado.usize(0..formas.len())])
                .filter(|f| outra.as_deref() != Some(*f));
            cena.ligar_ponta(seta, no_inicio, forma)
        }
        7 if !formas.is_empty() => {
            let forma = formas[dado.usize(0..formas.len())];
            let tem = cena
                .cena()
                .elementos
                .iter()
                .any(|e| !e.geo.apagado && e.geo.container.as_deref() == Some(forma));
            if tem {
                Ok(())
            } else {
                let medido = TextoMedido {
                    quebrado: "r".to_owned(),
                    largura: 8.0,
                    altura: 25.0,
                };
                cena.inserir_texto_em(forma, "r", &medido).map(|_| ())
            }
        }
        8 => cena.definir_estilo(&refs, "strokeColor", json!("#e03131")),
        9 => cena
            .mover(&refs, 7.0, -3.0)
            .and_then(|()| cena.acompanhar(&refs))
            .and_then(|()| cena.soltar_pontas(&refs)),
        _ => cena.inserir(retangulo()).map(|_| ()),
    };
    feito.unwrap_or_else(|e| panic!("operação {qual} em {ids:?}: {e}"));
    format!("{qual}:{ids:?}")
}

#[test]
fn operacoes_sorteadas_mantem_as_ligacoes_e_o_desfazer_volta_tudo() {
    let mut falhas = Vec::new();
    for semente in 0..120_u64 {
        let mut dado = fastrand::Rng::with_seed(semente);
        let mut texto = AMOSTRA.to_owned();
        let mut cena = CenaEditavel::ler(&texto).expect("cena");
        let mut fotos = vec![foto(&cena)];
        let mut feitos = Vec::new();
        let mut erro = None;
        for _ in 0..14 {
            feitos.push(sortear_operacao(&mut cena, &mut dado));
            if cena.concluir_passo() {
                fotos.push(foto(&cena));
            }
            if dado.u8(0..3) == 0 {
                match texto_novo(&texto, &cena) {
                    Ok(Some(novo)) => texto = novo,
                    Ok(None) => {}
                    Err(e) => erro = Some(format!("não grava: {e}")),
                }
                let problemas = reciprocidade(&texto);
                if !problemas.is_empty() {
                    erro = Some(format!("{problemas:?}"));
                }
            }
            if erro.is_some() {
                break;
            }
        }
        if erro.is_none() {
            let fim = fotos.len();
            for passo in (0..fim - 1).rev() {
                assert!(cena.desfazer(), "semente {semente}: faltou passo");
                if foto(&cena) != fotos[passo] {
                    erro = Some(format!("desfazer não voltou ao passo {passo}"));
                    break;
                }
            }
            if erro.is_none() {
                match texto_novo(&texto, &cena) {
                    Ok(novo) => {
                        let texto = novo.unwrap_or(texto.clone());
                        if conteudo(&texto) != conteudo(AMOSTRA) {
                            erro = Some("desfeito tudo, o arquivo não é o original".to_owned());
                        }
                    }
                    Err(e) => erro = Some(format!("não grava o desfeito: {e}")),
                }
            }
            if erro.is_none() {
                for (passo, esperado) in fotos.iter().enumerate().skip(1) {
                    assert!(cena.refazer(), "semente {semente}: faltou refazer");
                    if foto(&cena) != *esperado {
                        erro = Some(format!("refazer não chegou ao passo {passo}"));
                        break;
                    }
                }
            }
        }
        if let Some(erro) = erro {
            falhas.push(format!("semente {semente}: {erro} | {feitos:?}"));
        }
    }
    let total = falhas.len();
    falhas.truncate(8);
    assert!(
        total == 0,
        "{total} sequências falharam:\n{}",
        falhas.join("\n")
    );
}

#[test]
fn comprimido_vai_e_volta_dez_vezes() {
    let mut texto = COMPRIMIDA.to_owned();
    for volta in 0..10 {
        let mut cena = CenaEditavel::ler(&texto).expect("cena");
        cena.duplicar(&[CAIXA, DESTINO, SETA], 5.0, 5.0)
            .expect("duplicar");
        gravar(&mut texto, &mut cena);
        let envelope = Envelope::ler(&texto).expect("envelope");
        assert_eq!(envelope.tipo, TipoBloco::Comprimido);
        assert_eq!(reciprocidade(&texto), Vec::<String>::new(), "volta {volta}");
    }
    assert_eq!(cena_de(&texto).elementos.len(), 8 + 10 * 4);
}

// ------------------------------------------------------------------- 5. desempenho

/// 2000 elementos: 500 caixas com texto, 250 caixas soltas e 250 setas presas em duas caixas.
fn grande() -> String {
    let base = |id: String, tipo: &str, caixa: [i64; 4], n: usize, extra: Value| {
        let [x, y, largura, altura] = caixa;
        let mut e = json!({
            "id": id, "type": tipo, "x": x, "y": y, "width": largura, "height": altura,
            "angle": 0, "strokeColor": "#1e1e1e", "backgroundColor": "#a5d8ff",
            "fillStyle": "solid", "strokeWidth": 2, "strokeStyle": "solid", "roughness": 0,
            "opacity": 100, "groupIds": [], "frameId": null, "index": format!("b{n:02}"),
            "roundness": null, "seed": 1, "version": 1, "versionNonce": 1, "isDeleted": false,
            "boundElements": null, "updated": 1, "link": null, "locked": false
        });
        if let (Some(e), Value::Object(extra)) = (e.as_object_mut(), extra) {
            e.extend(extra);
        }
        e
    };
    let mut elementos = Vec::new();
    let mut textos = String::new();
    for i in 0..750_i64 {
        let (x, y) = ((i % 25) * 120, (i / 25) * 80);
        let caixa = format!("C{i:07}");
        let mut presos = Vec::new();
        if i < 500 {
            presos.push(json!({"id": format!("T{i:07}"), "type": "text"}));
        }
        if i < 500 && i % 2 == 0 {
            presos.push(json!({"id": format!("S{:07}", i / 2), "type": "arrow"}));
        }
        if i < 500 && i % 2 == 1 {
            presos.push(json!({"id": format!("S{:07}", i / 2), "type": "arrow"}));
        }
        elementos.push(base(
            caixa.clone(),
            "rectangle",
            [x, y, 80, 40],
            elementos.len(),
            json!({"boundElements": presos}),
        ));
        if i < 500 {
            let id = format!("T{i:07}");
            textos.push_str(&format!("t{i} ^{id}\n\n"));
            elementos.push(base(
                id,
                "text",
                [x + 20, y + 8, 40, 25],
                elementos.len(),
                json!({"containerId": caixa, "text": format!("t{i}"),
                    "originalText": format!("t{i}"), "rawText": format!("t{i}"),
                    "fontSize": 20, "fontFamily": 5, "textAlign": "center",
                    "verticalAlign": "middle", "lineHeight": 1.25}),
            ));
        }
    }
    for s in 0..250_i64 {
        let i = s * 2;
        let (x, y) = ((i % 25) * 120, (i / 25) * 80);
        elementos.push(base(
            format!("S{s:07}"),
            "arrow",
            [x + 84, y + 20, 32, 0],
            elementos.len(),
            json!({"points": [[0, 0], [32, 0]],
                "startBinding": {"elementId": format!("C{i:07}"), "focus": 0, "gap": 4},
                "endBinding": {"elementId": format!("C{:07}", i + 1), "focus": 0, "gap": 4},
                "endArrowhead": "arrow"}),
        ));
    }
    let cena = json!({
        "type": "excalidraw", "version": 2, "source": "rustidian", "elements": elementos,
        "appState": {"viewBackgroundColor": "#ffffff"}, "files": {}
    });
    format!(
        "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n# Excalidraw Data\n\n## Text Elements\n{textos}%%\n## Drawing\n```json\n{cena}\n```\n%%\n"
    )
}

#[test]
fn codec_com_2000_elementos_presos_responde() {
    let original = grande();
    let mut cena = CenaEditavel::ler(&original).expect("cena");
    assert_eq!(cena.cena().elementos.len(), 1500);
    let ids: Vec<String> = cena
        .cena()
        .elementos
        .iter()
        .filter(|e| e.geo.container.is_none())
        .map(|e| e.id.clone())
        .collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let mut tempos = Vec::new();
    let mut medir = |nome: &str, f: &mut dyn FnMut()| {
        let relogio = Instant::now();
        f();
        tempos.push((nome.to_owned(), relogio.elapsed()));
    };
    medir("mover+setas", &mut || {
        cena.mover(&ids, 3.0, 3.0).expect("mover");
        cena.acompanhar(&ids).expect("acompanhar");
        cena.soltar_pontas(&ids).expect("soltar");
    });
    medir("concluir", &mut || {
        cena.concluir_passo();
    });
    medir("gravar", &mut || {
        texto_novo(&original, &cena).expect("grava");
    });
    medir("desfazer", &mut || {
        cena.desfazer();
    });
    medir("duplicar", &mut || {
        cena.duplicar(&ids, 10.0, 10.0).expect("duplicar");
        cena.concluir_passo();
    });
    let mut duplicado = String::new();
    medir("gravar as copias", &mut || {
        duplicado = texto_novo(&original, &cena).expect("grava").expect("mudou");
    });
    medir("desfazer as copias", &mut || {
        cena.desfazer();
    });
    medir("gravar o desfeito", &mut || {
        texto_novo(&duplicado, &cena).expect("grava");
    });
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "MEDIDA codec {tempos:?}");
    for (nome, tempo) in &tempos {
        assert!(*tempo < Duration::from_secs(8), "{nome}: {tempo:?}");
    }
}

#[test]
fn na_tela_com_2000_elementos_arrasta_e_desfaz() {
    let original = grande();
    let mut session = aberto(&original);
    session.wait_for(|app| {
        app.desenhos
            .estado(app.tabs[app.active].id())
            .is_some_and(|estado| estado.itens() >= 1500)
    });
    session.settle();
    let canto = estado(&session).area().min + egui::vec2(3.0, 3.0);
    mover(&mut session, canto);
    botao(&mut session, canto, true);
    botao(&mut session, canto, false);
    session.settle();
    session.key(CTRL, egui::Key::A);
    let selecionados = estado(&session).selecao().len();
    assert_eq!(selecionados, 1000);
    let inicio = na_tela(&session, [10.0, 10.0]);
    mover(&mut session, inicio);
    botao(&mut session, inicio, true);
    mover(&mut session, inicio + egui::vec2(10.0, 10.0));
    let relogio = Instant::now();
    for passo in 0..3 {
        mover(
            &mut session,
            inicio + egui::vec2(12.0 + passo as f32 * 2.0, 12.0),
        );
    }
    let quadro = relogio.elapsed() / 3;
    let relogio = Instant::now();
    botao(&mut session, inicio + egui::vec2(18.0, 12.0), false);
    let soltar = relogio.elapsed();
    let relogio = Instant::now();
    session.harness.key_press_modifiers(CTRL, egui::Key::Z);
    session.harness.step();
    session.harness.step();
    let desfazer = relogio.elapsed();
    use std::io::Write;
    let _ = writeln!(
        std::io::stderr(),
        "MEDIDA tela quadro {quadro:?}, soltar {soltar:?}, desfazer {desfazer:?}"
    );
    assert!(quadro < Duration::from_secs(1), "quadro {quadro:?}");
    assert!(soltar < Duration::from_secs(5), "soltar {soltar:?}");
    assert!(desfazer < Duration::from_secs(5), "desfazer {desfazer:?}");
}

// ------------------------------------------------------------------- 6. atalhos fora do desenho

#[test]
fn numa_nota_ao_lado_os_atalhos_sao_os_dela() {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NA_CAIXA);
    session
        .app_mut()
        .open_note_in_other_pane(Path::new("Second.md"), rustidian::panes::Orientation::Side);
    session.settle();
    session.command("Source editing");
    session.settle();
    session.key(CTRL, egui::Key::A);
    session.type_text("trocado");
    assert_eq!(session.active_text(), "trocado");
    session.key(CTRL, egui::Key::Z);
    assert_eq!(session.active_text(), SECOND);
    session.key(CTRL, egui::Key::G);
    session.key(CTRL, egui::Key::D);
    session.key(CTRL, egui::Key::F);
    assert!(session.app().find.open, "Ctrl+F na nota");
    nada_mudou(&mut session, AMOSTRA, "atalhos na nota");
}
