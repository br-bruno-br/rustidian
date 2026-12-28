//! Terceira rodada da verificação independente da G4 (U27B): tenta quebrar as correções da
//! segunda (fechar com texto pendente, escape reversível, ligação até o gap, pegada da alça,
//! valor já marcado, index único) e a junção com a main.

use super::*;
use rustidian::excalidraw::vista::Estado;
use rustidian::excalidraw::{Cena, CenaEditavel, Envelope, texto_novo};
use serde_json::{Value, json};

const AMOSTRA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/amostra-completa.excalidraw.md"
));
const FOTO: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/Anexos/foto.png"
));

const ARQUIVO: &str = "Amostra.excalidraw.md";
const OUTRO: &str = "Outro.excalidraw.md";
const CAIXA: &str = "cxEntradaAbc123_-XyZ9";
const SETA: &str = "setaLigaCaixas_0001ab";
const TEXTO_SOLTO: &str = "Tx2solto";
const NA_CAIXA: [f32; 2] = [150.0, 105.0];
const NO_TEXTO: [f32; 2] = [95.0, 225.0];
const NO_VAZIO: [f32; 2] = [300.0, 330.0];
const NA_SETA: [f32; 2] = [340.0, 105.0];

type Foto = (Vec<Value>, Vec<(String, String)>, Vec<(String, String)>);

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

fn retangulo() -> serde_json::Map<String, Value> {
    json!({"type": "rectangle", "x": 0, "y": 400, "width": 50, "height": 40})
        .as_object()
        .cloned()
        .unwrap_or_default()
}

// ------------------------------------------------------------------- o texto que não grava

/// Uma linha solta (sem `^id`) no fim de `## Text Elements`: um texto NOVO, acrescentado depois
/// dela, seria lido junto com ela, e a gravação recusa.
fn suja() -> String {
    let texto = AMOSTRA.replace(
        "Linha dois ^Tx2solto\n",
        "Linha dois ^Tx2solto\n\nsobra sem id\n",
    );
    assert_ne!(texto, AMOSTRA);
    texto
}

const PRESO: &str = "texto preso";

fn pendente(session: &Session) -> bool {
    session.app().desenhos.tem_texto_pendente()
}

/// `Home.md` e, ativo, o desenho sujo com um texto novo que a gravação recusa.
fn com_texto_recusado() -> Session {
    let original = suja();
    let mut session = Session::open_with(&[
        (ARQUIVO, original.as_bytes()),
        (OUTRO, AMOSTRA.as_bytes()),
        ("Anexos/foto.png", FOTO),
    ]);
    abrir(&mut session, "Home.md");
    session.app_mut().open_note_at(Path::new(ARQUIVO), true);
    session.settle();
    duplo(&mut session, NO_VAZIO);
    session.type_text(PRESO);
    // A linha solta já não faz a gravação recusar (é o que o primeiro teste cobra): a recusa,
    // aqui, é provocada.
    let aba = session.app().tabs[session.app().active].id();
    session.app_mut().desenhos.simular_recusa(aba);
    session.key(CTRL, egui::Key::S);
    assert!(
        pendente(&session),
        "pré-condição: a gravação recusou o texto"
    );
    assert_eq!(no_disco(&session, ARQUIVO), original);
    session
}

#[test]
fn texto_novo_grava_mesmo_com_uma_linha_solta_na_secao() {
    let original = suja();
    let mut session = aberto(&original);
    duplo(&mut session, NO_VAZIO);
    session.type_text(PRESO);
    session.key(CTRL, egui::Key::S);
    let erro = session.app().error.clone();
    assert!(
        no_disco(&session, ARQUIVO).contains(PRESO),
        "não dá para criar texto neste arquivo: {erro:?}"
    );
}

fn pedir_para_sair(session: &mut Session) {
    let ctx = session.harness.ctx.clone();
    session.app_mut().on_close_request(&ctx);
    session.settle();
}

#[test]
fn recusado_sair_pergunta_salvar_nao_leva_embora_e_descartar_larga() {
    let mut session = com_texto_recusado();
    pedir_para_sair(&mut session);
    assert!(session.app().pending.is_some(), "tinha de perguntar");
    session.click_label("Salvar e continuar");
    assert!(session.app().pending.is_none());
    assert!(!session.app().allow_close, "saiu com o texto preso");
    assert!(pendente(&session), "o texto do campo sumiu");
    assert!(session.app().error.is_some(), "sem aviso");
    pedir_para_sair(&mut session);
    session.click_label("Descartar");
    assert!(session.app().allow_close, "Descartar não saiu");
    assert!(!pendente(&session));
    assert_eq!(no_disco(&session, ARQUIVO), suja());
}

#[test]
fn recusado_trocar_de_cofre_salvar_fica_e_descartar_segue() {
    let mut session = com_texto_recusado();
    session.app_mut().change_vault();
    session.settle();
    assert!(session.app().pending.is_some(), "tinha de perguntar");
    session.click_label("Salvar e continuar");
    assert!(session.app().dialog.is_none(), "abriu o diálogo de cofre");
    assert!(pendente(&session));
    session.app_mut().change_vault();
    session.settle();
    session.click_label("Descartar");
    assert!(session.app().dialog == Some(Dialog::OpenVault));
    assert!(!pendente(&session));
    passar(&mut session, 900);
    assert_eq!(no_disco(&session, ARQUIVO), suja());
}

fn gravar_espaco(session: &Session, nome: &str) {
    let raiz = session.app().vault.as_ref().expect("cofre").root.clone();
    let layout = session.app().workspace_layout();
    rustidian::workspaces::Workspaces::open(&raiz)
        .expect("espaços")
        .save(nome, layout, 1)
        .expect("salvar o espaço");
}

#[test]
fn recusado_trocar_de_espaco_salvar_fica_e_descartar_segue() {
    let mut session = com_texto_recusado();
    gravar_espaco(&session, "Dois");
    session.app_mut().request_workspace("Dois".to_owned());
    session.settle();
    assert!(session.app().pending.is_some(), "tinha de perguntar");
    session.click_label("Salvar e continuar");
    assert!(session.app().pending.is_none());
    assert!(pendente(&session), "o texto do campo sumiu");
    session.app_mut().request_workspace("Dois".to_owned());
    session.settle();
    session.click_label("Descartar");
    assert!(!pendente(&session));
    assert_eq!(session.app().tabs.len(), 2);
    assert_eq!(no_disco(&session, ARQUIVO), suja());
}

#[test]
fn recusado_fechar_a_propria_aba_nao_fecha_e_esc_libera() {
    let mut session = com_texto_recusado();
    session.key(CTRL, egui::Key::W);
    assert_eq!(session.app().tabs.len(), 2);
    assert!(pendente(&session));
    session.key(egui::Modifiers::NONE, egui::Key::Escape);
    assert!(!pendente(&session), "Esc cancela o campo");
    session.key(CTRL, egui::Key::W);
    assert_eq!(session.app().tabs.len(), 1);
}

#[test]
fn recusado_manter_o_desenho_e_fechar_as_outras_funciona() {
    let mut session = com_texto_recusado();
    session.app_mut().request_close_other_tabs();
    session.settle();
    assert_eq!(session.app().tabs.len(), 1);
    assert!(pendente(&session));
}

#[test]
fn recusado_e_a_aba_vai_para_uma_nota_ela_ainda_fecha_ou_mostra_o_campo() {
    let mut session = com_texto_recusado();
    session.app_mut().open_note(Path::new("Second.md"));
    session.settle();
    session.key(CTRL, egui::Key::W);
    let app = session.app();
    let na_frente = app.tabs[app.active].document.path.clone();
    assert!(
        app.tabs.len() == 1 || na_frente.ends_with(ARQUIVO),
        "Ctrl+W não faz nada numa aba que mostra {}: o campo que a prende está invisível",
        na_frente.display()
    );
}

#[test]
fn recusado_e_a_aba_vai_para_outro_desenho_o_texto_continua_alcancavel() {
    let mut session = com_texto_recusado();
    session.app_mut().open_note(Path::new(OUTRO));
    session.settle();
    passar(&mut session, 300);
    session.app_mut().open_note(Path::new(ARQUIVO));
    session.settle();
    let app = session.app();
    let id = app.tabs[app.active].id();
    assert!(
        !app.desenhos.tem_texto_pendente() || app.desenhos.campo_aberto(id),
        "o texto ficou pendente num campo que não aparece em lugar nenhum"
    );
}

// ------------------------------------------------------------------- campo comum e diálogos

fn com_campo_aberto() -> Session {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NO_TEXTO);
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    session.key(CTRL, egui::Key::A);
    session.type_text(PRESO);
    session
}

#[test]
fn campo_comum_trocar_de_cofre_salvar_grava() {
    let mut session = com_campo_aberto();
    session.app_mut().change_vault();
    session.settle();
    if session.app().pending.is_some() {
        session.click_label("Salvar e continuar");
    }
    passar(&mut session, 900);
    assert!(no_disco(&session, ARQUIVO).contains(PRESO));
    assert!(!pendente(&session));
}

#[test]
fn campo_comum_trocar_de_espaco_nao_perde_o_texto() {
    let mut session = com_campo_aberto();
    gravar_espaco(&session, "Um");
    session.app_mut().request_workspace("Um".to_owned());
    session.settle();
    if session.app().pending.is_some() {
        session.click_label("Salvar e continuar");
    }
    passar(&mut session, 900);
    let erro = session.app().error.clone();
    assert!(
        no_disco(&session, ARQUIVO).contains(PRESO),
        "perdeu ({erro:?})"
    );
}

// ------------------------------------------------------------------- escape reversível

fn ida_e_volta(caso: &str) -> Result<(), String> {
    let mut cena = CenaEditavel::ler(AMOSTRA).map_err(|e| e.to_string())?;
    cena.alterar_texto(TEXTO_SOLTO, caso, None)
        .map_err(|e| e.to_string())?;
    cena.concluir_passo();
    let novo = match texto_novo(AMOSTRA, &cena) {
        Ok(Some(novo)) => novo,
        outro => return Err(format!("{:?}", outro.map(|o| o.is_some()))),
    };
    let lida = cena_de(&novo);
    let md = lida.textos_md.get(TEXTO_SOLTO).map(String::as_str);
    if md != Some(caso) {
        return Err(format!("releu {md:?}"));
    }
    if lida.textos_md.len() != 2 || lida.links_md.len() != 1 || lida.arquivos_md.len() != 1 {
        return Err("mexeu nas outras entradas".to_owned());
    }
    Ok(())
}

fn todos(casos: impl IntoIterator<Item = String>) {
    let mut falhas: Vec<String> = casos
        .into_iter()
        .filter_map(|caso| ida_e_volta(&caso).err().map(|e| format!("{caso:?}: {e}")))
        .collect();
    let total = falhas.len();
    falhas.truncate(12);
    assert!(total == 0, "{total} falharam:\n{}", falhas.join("\n"));
}

#[test]
fn invisiveis_repetidos_voltam_iguais() {
    let z = "\u{200B}";
    let mut casos = Vec::new();
    for n in 1..4 {
        let z = z.repeat(n);
        casos.extend([
            format!("a {z}^b"),
            format!("{z}^b"),
            format!("a{z} ^b"),
            format!("%%{z}"),
            format!("{z}%%"),
            format!("## Drawing {z}"),
            format!("{z}abc"),
            format!("{z}\nabc"),
            format!("\n{z}abc"),
            format!("\n{z}\nabc"),
            format!("{z}\n\n{z}") + "x",
            format!("abc\n{z}"),
            format!("a ^{z}b"),
        ]);
    }
    todos(casos);
}

#[test]
fn linhas_vazias_no_comeco_e_no_fim_voltam_iguais() {
    todos(
        [
            "\nabc",
            "\n\n\nabc",
            "abc\n\nfim",
            "abc\n",
            "abc\n\n\n",
            "\n\nabc\n\n",
            "\n%%",
            "\n^abc",
            "  \nabc",
            "abc\n  ",
        ]
        .map(str::to_owned),
    );
}

#[test]
fn textos_sorteados_voltam_iguais() {
    const PECAS: [&str; 16] = [
        "a",
        "b",
        " ",
        " ",
        "\n",
        "\n",
        "^",
        "^",
        "%",
        "%%",
        "#",
        "## Drawing",
        "\u{200B}",
        "\u{200B}",
        "```",
        "12345678",
    ];
    let mut dado = fastrand::Rng::with_seed(7);
    let casos: Vec<String> = (0..3000)
        .map(|_| {
            (0..1 + dado.usize(0..9))
                .map(|_| PECAS[dado.usize(0..PECAS.len())])
                .collect::<String>()
        })
        .filter(|c| !c.trim().is_empty())
        .collect();
    todos(casos);
}

/// Como o Linter do Obsidian deixa o arquivo: uma linha em branco depois do título.
#[test]
fn linha_em_branco_depois_do_titulo_da_secao_nao_entra_no_primeiro_texto() {
    let original = AMOSTRA.replace("## Text Elements\n", "## Text Elements\n\n");
    let mut session = aberto(&original);
    clicar(&mut session, NA_CAIXA);
    session.settle();
    session.click_label("Texto G");
    session.settle();
    passar(&mut session, 900);
    let cena = cena_de(&no_disco(&session, ARQUIVO));
    let texto = &cena.elemento("Tx1caixa").expect("texto").bruto;
    assert_eq!(texto["originalText"], "Caixa de entrada");
    assert_eq!(texto["rawText"], "Caixa de entrada");
}

// ------------------------------------------------------------------- ligação até o gap

fn com_gap(gap: &str, x: &str, largura: &str) -> String {
    AMOSTRA
        .replace("\"x\": 264,", &format!("\"x\": {x},"))
        .replace("152", largura)
        .replace("\"gap\": 4", &format!("\"gap\": {gap}"))
}

/// Puxa a ponta do começo (em `x`, 105) por `delta` pontos de tela e diz a ligação que ficou.
fn puxar_o_comeco(original: &str, x: f32, delta: egui::Vec2) -> Value {
    let mut session = aberto(original);
    clicar(&mut session, NA_SETA);
    assert_eq!(estado(&session).selecao(), [SETA]);
    let de = na_tela(&session, [x, 105.0]);
    arrastar_na_tela(&mut session, de, de + delta);
    passar(&mut session, 900);
    let cena = cena_de(&no_disco(&session, ARQUIVO));
    cena.elemento(SETA).expect("seta").bruto["startBinding"].clone()
}

#[test]
fn gap_zero_e_negativo_puxar_um_pouco_prende_e_longe_solta() {
    for (gap, x, largura) in [("0", "260", "156"), ("-3", "257", "159")] {
        let original = com_gap(gap, x, largura);
        let x: f32 = x.parse().expect("x");
        let perto = puxar_o_comeco(&original, x, egui::vec2(0.0, 6.0));
        assert_eq!(perto["elementId"], CAIXA, "gap {gap}");
        let longe = puxar_o_comeco(&original, x, egui::vec2(0.0, 150.0));
        assert!(longe.is_null(), "gap {gap}: {longe}");
    }
}

#[test]
fn gap_enorme_ainda_deixa_soltar_a_seta() {
    let original = com_gap("100000", "264", "152");
    let longe = puxar_o_comeco(&original, 264.0, egui::vec2(0.0, 250.0));
    assert!(
        longe.is_null(),
        "a ponta a 250 da caixa continua presa: {longe}"
    );
}

#[test]
fn gap_de_doze_puxado_para_longe_solta() {
    let original = com_gap("12", "272", "136");
    let longe = puxar_o_comeco(&original, 272.0, egui::vec2(20.0, 120.0));
    assert!(longe.is_null(), "{longe}");
}

// ------------------------------------------------------------------- pegada da alça

fn gravado_depois(session: &mut Session) -> Cena {
    passar(session, 900);
    cena_de(&no_disco(session, ARQUIVO))
}

#[test]
fn alca_pega_fora_do_centro_cresce_so_o_que_o_ponteiro_andou() {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NA_CAIXA);
    let zoom = f64::from(estado(&session).zoom());
    let canto = na_tela(&session, [260.0, 150.0]) + egui::vec2(5.0, 4.0);
    arrastar_na_tela(&mut session, canto, canto + egui::vec2(30.0, 20.0));
    let cena = gravado_depois(&mut session);
    let g = &cena.elemento(CAIXA).expect("caixa").geo;
    assert!(
        (g.largura - 220.0 - 30.0 / zoom).abs() < 0.6,
        "{}",
        g.largura
    );
    assert!((g.altura - 90.0 - 20.0 / zoom).abs() < 0.6, "{}", g.altura);
}

#[test]
fn ponto_pego_fora_do_centro_anda_so_o_que_o_ponteiro_andou() {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NA_SETA);
    let zoom = f64::from(estado(&session).zoom());
    // A ponta do fim, levada para um lugar vazio por um pego 6 px ao lado.
    let ponta = na_tela(&session, [416.0, 105.0]) + egui::vec2(0.0, 6.0);
    arrastar_na_tela(&mut session, ponta, ponta + egui::vec2(-40.0, 120.0));
    let cena = gravado_depois(&mut session);
    let g = &cena.elemento(SETA).expect("seta").geo;
    let &(x, y) = g.pontos.last().expect("ponta");
    let (x, y) = (g.x + x, g.y + y);
    assert!((x - 416.0 + 40.0 / zoom).abs() < 0.6, "x {x}");
    assert!((y - 105.0 - 120.0 / zoom).abs() < 0.6, "y {y}");
}

#[test]
fn giro_pego_de_lado_e_puxado_para_fora_nao_gira() {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NA_CAIXA);
    // A alça do giro fica acima do meio do topo; sobe-se de 16 em 16 até achá-la.
    let topo = na_tela(&session, [150.0, 60.0]);
    let mut girou = false;
    for distancia in [16.0, 20.0, 24.0, 28.0, 32.0] {
        let de = topo + egui::vec2(5.0, -distancia);
        arrastar_na_tela(&mut session, de, de + egui::vec2(0.0, -10.0));
        let cena = gravado_depois(&mut session);
        let angulo = cena.elemento(CAIXA).map_or(0.0, |e| e.geo.angulo);
        girou |= angulo.abs() > 1e-6;
    }
    assert!(!girou, "pegar a alça de lado e subir girou a caixa");
}

// ------------------------------------------------------------------- valor já marcado

fn clicar_ultimo(session: &mut Session, rotulo: &str) {
    session
        .harness
        .query_all_by_label(rotulo)
        .last()
        .unwrap_or_else(|| panic!("sem o controle {rotulo:?}"))
        .click();
    session.settle();
}

/// Clica em cada controle já marcado (nada pode mudar) e, no fim, em `outro`, para provar que os
/// cliques chegam ao painel.
fn marcados(original: &str, onde: [f32; 2], rotulos: &[&str], outro: &str) {
    let mut session = aberto(original);
    clicar(&mut session, onde);
    session.settle();
    let mut mudaram = Vec::new();
    for rotulo in rotulos {
        clicar_ultimo(&mut session, rotulo);
        passar(&mut session, 800);
        if no_disco(&session, ARQUIVO) != original {
            mudaram.push(*rotulo);
            session.key(CTRL, egui::Key::Z);
            passar(&mut session, 800);
        }
    }
    assert!(mudaram.is_empty(), "regravaram já marcados: {mudaram:?}");
    clicar_ultimo(&mut session, outro);
    passar(&mut session, 800);
    assert_ne!(
        conteudo(&no_disco(&session, ARQUIVO)),
        conteudo(original),
        "o clique em {outro:?} não chegou ao painel"
    );
}

#[test]
fn marcados_da_caixa_nao_gravam() {
    marcados(
        AMOSTRA,
        NA_CAIXA,
        &[
            "Traço #1e1e1e",
            "Fundo #a5d8ff",
            "Sólido",
            "Médio",
            "Contínuo",
            "Texto M",
            "Cantos arredondados",
        ],
        "Cantos retos",
    );
}

#[test]
fn marcados_da_seta_nao_gravam() {
    marcados(
        AMOSTRA,
        NA_SETA,
        &[
            "Traço #1e1e1e",
            "Sem fundo",
            "Sólido",
            "Médio",
            "Contínuo",
            "Início liso",
            "Fim em seta",
            "Cantos arredondados",
        ],
        "Cantos retos",
    );
}

#[test]
fn opacidade_no_valor_que_ja_tem_nao_grava() {
    let mut session = aberto(AMOSTRA);
    clicar(&mut session, NA_CAIXA);
    session.settle();
    let trilho = session
        .harness
        .query_all_by_label("Opacidade")
        .map(|n| n.rect())
        .max_by(|a, b| a.width().total_cmp(&b.width()))
        .expect("o controle");
    let fim = trilho.right_center() - egui::vec2(2.0, 0.0);
    arrastar_na_tela(&mut session, fim, fim);
    passar(&mut session, 900);
    assert_eq!(no_disco(&session, ARQUIVO), AMOSTRA);
}

#[test]
fn preenchimento_desconhecido_escolhido_no_painel_e_gravado() {
    // Um `fillStyle` que a vista mostra como sólido: escolher "Hachura" tem de gravar.
    let original = AMOSTRA.replacen("\"fillStyle\": \"solid\"", "\"fillStyle\": \"dots\"", 1);
    let mut session = aberto(&original);
    clicar(&mut session, NA_CAIXA);
    session.settle();
    clicar_ultimo(&mut session, "Hachura");
    let cena = gravado_depois(&mut session);
    assert_eq!(
        cena.elemento(CAIXA).expect("caixa").bruto["fillStyle"],
        "hachure"
    );
}

// ------------------------------------------------------------------- index com desfazer e link

/// Sequências com desfazer e refazer no meio, gravando: o `index` fica único e em ordem.
fn sequencias(com_reordenar: bool) {
    let mut falhas = Vec::new();
    for semente in 0..300_u64 {
        let mut dado = fastrand::Rng::with_seed(semente);
        let mut texto = AMOSTRA.to_owned();
        let mut cena = CenaEditavel::ler(&texto).expect("cena");
        let mut feitos: Vec<String> = Vec::new();
        for _ in 0..16 {
            let vivos: Vec<String> = cena
                .cena()
                .elementos
                .iter()
                .filter(|e| !e.geo.apagado && e.geo.container.is_none())
                .map(|e| e.id.clone())
                .collect();
            let mut qual = dado.u8(0..if com_reordenar { 8 } else { 6 });
            if vivos.is_empty() {
                qual = 0;
            }
            let id = vivos.get(dado.usize(0..vivos.len().max(1))).cloned();
            let id = id.as_deref().unwrap_or(CAIXA);
            let resultado = match qual {
                0 => cena.inserir(retangulo()).map(|_| ()),
                1 => cena.duplicar(&[id], 5.0, 5.0).map(|_| ()),
                2 => cena.dar_link(id, "[[Second]]").map(|_| ()),
                3 => {
                    cena.desfazer();
                    Ok(())
                }
                4 => {
                    cena.refazer();
                    Ok(())
                }
                5 => cena.apagar(&[id]),
                _ => cena.reordenar(&[id], qual == 7),
            };
            resultado.unwrap_or_else(|e| panic!("semente {semente} op {qual}: {e}"));
            feitos.push(format!("{qual}:{id}"));
            cena.concluir_passo();
            match texto_novo(&texto, &cena) {
                Ok(Some(novo)) => texto = novo,
                Ok(None) => {}
                Err(e) => {
                    falhas.push(format!("semente {semente}: não grava: {e} | {feitos:?}"));
                    break;
                }
            }
            let ruins = indices_ruins(&texto);
            if !ruins.is_empty() {
                falhas.push(format!("semente {semente}: {ruins:?} | {feitos:?}"));
                break;
            }
            let ligacoes = reciprocidade(&texto);
            if !ligacoes.is_empty() {
                falhas.push(format!("semente {semente}: {ligacoes:?} | {feitos:?}"));
                break;
            }
        }
    }
    let total = falhas.len();
    falhas.sort_by_key(String::len);
    falhas.truncate(5);
    assert!(total == 0, "{total} sequências:\n{}", falhas.join("\n"));
}

#[test]
fn index_unico_com_desfazer_e_link() {
    sequencias(false);
}

#[test]
fn index_unico_com_desfazer_link_e_camadas() {
    sequencias(true);
}

// ------------------------------------------------------------------- junção com a main

fn ler_como<T: serde::de::DeserializeOwned>(_molde: &T, texto: &str) -> T {
    serde_json::from_str(texto).expect("preferências")
}

#[test]
fn preferencias_antigas_ligam_a_edicao_e_as_duas_novas_convivem() {
    let session = aberto(AMOSTRA);
    let molde = session.app().editor_preferences.clone();
    for antigo in ["{}", r#"{"startup_note":"a"}"#, r#"{"reading_view":true}"#] {
        assert!(ler_como(&molde, antigo).excalidraw_edit, "{antigo}");
    }
    let lido = ler_como(&molde, r#"{"excalidraw_edit":false,"startup_note":"x"}"#);
    assert!(!lido.excalidraw_edit);
    assert_eq!(lido.startup_note.as_deref(), Some("x"));
}

#[test]
fn nota_de_abertura_desenho_com_a_edicao_desligada_sobrevive_a_reabrir_o_cofre() {
    let mut session = cofre_com(ARQUIVO, AMOSTRA);
    abrir(&mut session, "Home.md");
    session.app_mut().editor_preferences.excalidraw_edit = false;
    session.app_mut().editor_preferences.startup_note = Some(ARQUIVO.to_owned());
    session.app().persist_session();
    let raiz = session.app().vault.as_ref().expect("cofre").root.clone();
    session.app_mut().load_vault(&raiz);
    session.wait_for(|app| app.loading_root.is_none() && app.loading.is_none());
    session.settle();
    passar(&mut session, 900);
    let app = session.app();
    assert!(
        !app.editor_preferences.excalidraw_edit,
        "preferência perdida"
    );
    assert_eq!(
        app.editor_preferences.startup_note.as_deref(),
        Some(ARQUIVO)
    );
    assert!(
        app.tabs[app.active].document.path.ends_with(ARQUIVO),
        "a nota de abertura não veio para a frente"
    );
    assert!(app.tabs[app.active].is_drawing_tab());
    clicar(&mut session, NA_CAIXA);
    session.key(egui::Modifiers::NONE, egui::Key::Delete);
    passar(&mut session, 900);
    assert_eq!(no_disco(&session, ARQUIVO), AMOSTRA);
}
