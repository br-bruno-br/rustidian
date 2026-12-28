//! Quarta rodada da verificação independente da G4 (U27B): cotovelo, tirar ponto, moldura,
//! renomear desenho puro, o que se lembra entre sessões, o conserto do `index`, o campo recusado
//! que volta à tela e a linha solta.

use super::*;
use rustidian::excalidraw::vista::Estado;
use rustidian::excalidraw::{CaixaNova, Cena, CenaEditavel, Envelope, texto_novo};
use rustidian::vault::Vault;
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
const NO_TEXTO: [f32; 2] = [95.0, 225.0];
const NO_VAZIO: [f32; 2] = [300.0, 330.0];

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

const PRESO: &str = "texto preso";
const PURO: &str = "Plano.excalidraw";

fn retangulo() -> serde_json::Map<String, Value> {
    json!({"type": "rectangle", "x": 0, "y": 400, "width": 50, "height": 40})
        .as_object()
        .cloned()
        .unwrap_or_default()
}

fn el(id: &str, tipo: &str, [x, y, w, h]: [i32; 4], extra: Value) -> Value {
    let mut base = json!({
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

fn json_de(elementos: Vec<Value>) -> String {
    json!({
        "type": "excalidraw", "version": 2, "source": "rustidian", "elements": elementos,
        "appState": {"gridSize": null, "viewBackgroundColor": "#ffffff"}, "files": {}
    })
    .to_string()
}

fn desenho_com(elementos: Vec<Value>) -> String {
    format!(
        "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n\n# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```json\n{}\n```\n%%\n",
        json_de(elementos)
    )
}

fn com_cotovelo() -> String {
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

fn pontos_de(cena: &Cena, id: &str) -> Vec<(f64, f64)> {
    let g = &cena.elemento(id).expect("linha").geo;
    g.pontos.iter().map(|&(x, y)| (g.x + x, g.y + y)).collect()
}

/// `(x, y, largura, altura)` de uma forma.
fn caixa_de(cena: &Cena, id: &str) -> (f64, f64, f64, f64) {
    let g = &cena.elemento(id).expect("forma").geo;
    (g.x, g.y, g.largura, g.altura)
}

fn dentro_de((x, y, w, h): (f64, f64, f64, f64), p: (f64, f64), folga: f64) -> bool {
    p.0 > x + folga && p.0 < x + w - folga && p.1 > y + folga && p.1 < y + h - folga
}

/// O que um cotovelo tem de respeitar, por categoria.
fn defeitos_do_cotovelo(texto: &str) -> Vec<(&'static str, String)> {
    let cena = cena_de(texto);
    let p = pontos_de(&cena, "cotovelo");
    let n = p.len();
    let mut ruins = Vec::new();
    if p.windows(2)
        .any(|s| (s[0].0 - s[1].0).abs() > 0.05 && (s[0].1 - s[1].1).abs() > 0.05)
    {
        ruins.push(("diagonal", format!("{p:?}")));
    }
    let e = cena.elemento("cotovelo").expect("seta");
    let g = &e.geo;
    if let Some(fixos) = e.bruto.get("fixedSegments").and_then(Value::as_array) {
        for f in fixos {
            let i = f["index"].as_u64().unwrap_or(0) as usize;
            if i < 2 || i + 1 >= n {
                ruins.push(("fixo na ponta", format!("index {i} de {n} pontos {p:?}")));
            }
            if i >= 1 && i < n {
                for (chave, k) in [("start", i - 1), ("end", i)] {
                    let x = f[chave][0].as_f64().unwrap_or(f64::NAN) + g.x;
                    let y = f[chave][1].as_f64().unwrap_or(f64::NAN) + g.y;
                    if (x - p[k].0).abs() > 0.05 || (y - p[k].1).abs() > 0.05 {
                        ruins.push(("fixo fora do ponto", format!("{f} {p:?}")));
                    }
                }
            }
        }
    }
    for (forma, ponta, vizinho) in [("caixaA", 0, 1), ("caixaB", n - 1, n - 2)] {
        let c = caixa_de(&cena, forma);
        let (x, y, w, h) = c;
        let fim = p[ponta];
        let fora_x = (x - fim.0).max(fim.0 - (x + w)).max(0.0);
        let fora_y = (y - fim.1).max(fim.1 - (y + h)).max(0.0);
        let longe = fora_x.hypot(fora_y);
        if !(3.0..=5.0).contains(&longe) {
            ruins.push(("ponta longe", format!("{forma} a {longe:.1}: {p:?} {c:?}")));
            continue;
        }
        // O trecho da ponta chega de fora: seguindo por ele, entra na forma.
        let v = (fim.0 - p[vizinho].0, fim.1 - p[vizinho].1);
        let tamanho = v.0.hypot(v.1);
        if tamanho < 0.05 {
            ruins.push(("trecho de ponta vazio", format!("{forma}: {p:?} {c:?}")));
            continue;
        }
        let adiante = (fim.0 + v.0 / tamanho * 6.0, fim.1 + v.1 / tamanho * 6.0);
        if !dentro_de(c, adiante, 0.5) {
            ruins.push((
                "ponta de costas ou de lado",
                format!("{forma}: {p:?} {c:?}"),
            ));
        }
    }
    let (a, b) = (caixa_de(&cena, "caixaA"), caixa_de(&cena, "caixaB"));
    let separadas = a.0 + a.2 + 70.0 < b.0 || b.0 + b.2 + 70.0 < a.0;
    let atravessa = p.windows(2).any(|s| {
        (1..40).any(|k| {
            let t = f64::from(k) / 40.0;
            let q = (
                s[0].0 + (s[1].0 - s[0].0) * t,
                s[0].1 + (s[1].1 - s[0].1) * t,
            );
            dentro_de(a, q, 1.0) || dentro_de(b, q, 1.0)
        })
    });
    if separadas && atravessa {
        ruins.push(("atravessa a forma", format!("{p:?} A={a:?} B={b:?}")));
    }
    ruins
}

/// Mexe ao acaso em caixas (e trechos) e junta, por categoria, o menor relato de defeito.
fn cotovelo_sorteado(com_trechos: bool) -> std::collections::BTreeMap<&'static str, String> {
    let mut achados: std::collections::BTreeMap<&'static str, String> = Default::default();
    for semente in 0..300_u64 {
        let mut dado = fastrand::Rng::with_seed(semente);
        let mut texto = com_cotovelo();
        let mut cena = CenaEditavel::ler(&texto).expect("cena");
        let mut feitos: Vec<String> = Vec::new();
        for _ in 0..8 {
            let forma = if dado.bool() { "caixaA" } else { "caixaB" };
            let op = dado.u8(0..if com_trechos { 4 } else { 2 });
            let (dx, dy) = (
                f64::from(dado.i32(-30..=30) * 10),
                f64::from(dado.i32(-30..=30) * 10),
            );
            match op {
                0 => {
                    cena.mover(&[forma], dx, dy).expect("mover");
                    cena.acompanhar(&[forma]).expect("acompanhar");
                    feitos.push(format!("mover {forma} {dx} {dy}"));
                }
                1 => {
                    let (x, y, _, _) = caixa_de(cena.cena(), forma);
                    let largura = f64::from(dado.i32(4..=30) * 10);
                    let altura = f64::from(dado.i32(4..=30) * 10);
                    cena.redimensionar(
                        forma,
                        CaixaNova {
                            x,
                            y,
                            largura,
                            altura,
                        },
                    )
                    .expect("redimensionar");
                    cena.acompanhar(&[forma]).expect("acompanhar");
                    feitos.push(format!("tamanho {forma} {largura}x{altura}"));
                }
                _ => {
                    let p = pontos_de(cena.cena(), "cotovelo");
                    let i = dado.usize(1..p.len());
                    let em_pe = (p[i].0 - p[i - 1].0).abs() < 0.05;
                    let valor = if em_pe { p[i].0 + dx } else { p[i].1 + dy };
                    cena.mover_trecho("cotovelo", i, valor).expect("trecho");
                    feitos.push(format!("trecho {i} para {valor}"));
                }
            }
            cena.concluir_passo();
            if let Some(novo) = texto_novo(&texto, &cena).expect("gravar") {
                texto = novo;
            }
            // Formas em cima uma da outra não têm caminho bom: não contam.
            let lido = cena_de(&texto);
            let (a, b) = (caixa_de(&lido, "caixaA"), caixa_de(&lido, "caixaB"));
            let coladas = a.0 < b.0 + b.2 + 40.0
                && b.0 < a.0 + a.2 + 40.0
                && a.1 < b.1 + b.3 + 40.0
                && b.1 < a.1 + a.3 + 40.0;
            if coladas {
                break;
            }
            for (categoria, detalhe) in defeitos_do_cotovelo(&texto) {
                let relato = format!("semente {semente} {feitos:?} -> {detalhe}");
                let melhor = achados.entry(categoria).or_insert_with(|| relato.clone());
                if relato.len() < melhor.len() {
                    *melhor = relato;
                }
            }
        }
    }
    achados
}

#[track_caller]
fn sem_categorias(achados: &std::collections::BTreeMap<&'static str, String>, categorias: &[&str]) {
    let ruins: Vec<_> = achados
        .iter()
        .filter(|(c, _)| categorias.contains(c))
        .collect();
    assert!(ruins.is_empty(), "{ruins:#?}");
}

#[test]
fn cotovelo_so_movendo_as_caixas_fica_reto_e_preso() {
    sem_categorias(
        &cotovelo_sorteado(false),
        &[
            "diagonal",
            "ponta longe",
            "trecho de ponta vazio",
            "ponta de costas ou de lado",
        ],
    );
}

#[test]
fn cotovelo_so_movendo_as_caixas_nao_atravessa_as_formas() {
    sem_categorias(&cotovelo_sorteado(false), &["atravessa a forma"]);
}

#[test]
fn cotovelo_com_trechos_fixados_fica_reto_e_o_fixed_segments_confere() {
    sem_categorias(
        &cotovelo_sorteado(true),
        &["diagonal", "ponta longe", "fixo fora do ponto"],
    );
}

#[test]
fn cotovelo_com_trechos_fixados_nao_fixa_o_primeiro_nem_o_ultimo() {
    sem_categorias(&cotovelo_sorteado(true), &["fixo na ponta"]);
}

#[test]
fn cotovelo_com_trechos_fixados_chega_de_fora_na_forma() {
    sem_categorias(
        &cotovelo_sorteado(true),
        &[
            "trecho de ponta vazio",
            "ponta de costas ou de lado",
            "atravessa a forma",
        ],
    );
}

#[test]
fn duplo_clique_no_canto_do_cotovelo_nao_o_entorta() {
    let desenho = com_cotovelo();
    let mut session = aberto(&desenho);
    clicar(&mut session, [200.0, 80.0]);
    for ponto in [[200.0, 30.0], [200.0, 230.0], [150.0, 30.0]] {
        duplo(&mut session, ponto);
    }
    passar(&mut session, 900);
    assert_eq!(
        pontos_de(&cena_de(&session.active_text()), "cotovelo"),
        pontos_de(&cena_de(&desenho), "cotovelo")
    );
    assert_eq!(session.app().error, None);
}

#[test]
fn tirar_o_primeiro_ponto_de_um_poligono_fechado_o_deixa_fechado() {
    let desenho = desenho_com(vec![el(
        "poli",
        "line",
        [50, 50, 200, 150],
        json!({
            "index": "a0", "backgroundColor": "#a5d8ff",
            "points": [[0, 0], [200, 0], [200, 150], [0, 150], [0, 0]]
        }),
    )]);
    let mut session = aberto(&desenho);
    clicar(&mut session, [150.0, 50.0]);
    assert_eq!(estado(&session).selecao(), ["poli"]);
    duplo(&mut session, [50.0, 50.0]);
    passar(&mut session, 900);
    let p = pontos_de(&cena_de(&session.active_text()), "poli");
    assert!(p.len() < 5, "não tirou: {p:?}");
    assert_eq!(p.first(), p.last(), "abriu o polígono: {p:?}");
}

#[test]
fn duplo_clique_num_vertice_de_linha_nao_selecionada_nao_apaga_o_vertice() {
    let desenho = desenho_com(vec![el(
        "linha",
        "line",
        [50, 50, 200, 150],
        json!({"index": "a0", "points": [[0, 0], [200, 0], [200, 150]]}),
    )]);
    let mut session = aberto(&desenho);
    assert!(estado(&session).selecao().is_empty());
    duplo(&mut session, [250.0, 50.0]);
    passar(&mut session, 900);
    assert_eq!(
        pontos_de(&cena_de(&session.active_text()), "linha").len(),
        3
    );
}

/// Moldura 200x200 e um retângulo que passa da borda direita: o centro fica fora, mas ele é dela.
#[test]
fn aumentar_a_moldura_para_baixo_nao_tira_quem_passa_da_borda() {
    let desenho = desenho_com(vec![
        el("moldura", "frame", [0, 0, 200, 200], json!({"index": "a0"})),
        el(
            "borda",
            "rectangle",
            [190, 50, 60, 40],
            json!({"index": "a1", "frameId": "moldura"}),
        ),
    ]);
    let mut cena = CenaEditavel::ler(&desenho).expect("cena");
    let caixa = CaixaNova {
        x: 0.0,
        y: 0.0,
        largura: 200.0,
        altura: 260.0,
    };
    cena.redimensionar("moldura", caixa).expect("moldura");
    cena.concluir_passo();
    let novo = texto_novo(&desenho, &cena).expect("gravar").expect("mudou");
    assert_eq!(
        cena_de(&novo)
            .elemento("borda")
            .expect("borda")
            .geo
            .moldura
            .as_deref(),
        Some("moldura")
    );
}

// ------------------------------------------------------------------------------- index

/// Sem `index` e sem carimbos.
fn sem_index(bruto: &serde_json::Map<String, Value>) -> serde_json::Map<String, Value> {
    let mut bruto = bruto.clone();
    for chave in ["index", "version", "versionNonce", "updated"] {
        bruto.remove(chave);
    }
    bruto
}

#[test]
fn index_sorteado_segue_o_array_nao_muda_o_intocado_e_a_gravacao_assenta() {
    let mut falhas = Vec::new();
    for semente in 0..400_u64 {
        let mut dado = fastrand::Rng::with_seed(semente);
        let mut texto = AMOSTRA.to_owned();
        let mut cena = CenaEditavel::ler(&texto).expect("cena");
        let mut feitos: Vec<String> = Vec::new();
        for _ in 0..20 {
            let vivos: Vec<String> = cena
                .cena()
                .elementos
                .iter()
                .filter(|e| !e.geo.apagado && e.geo.container.is_none())
                .map(|e| e.id.clone())
                .collect();
            let qual = if vivos.is_empty() { 0 } else { dado.u8(0..8) };
            let mut ids: Vec<&str> = vivos
                .iter()
                .filter(|_| dado.u8(0..3) == 0)
                .map(String::as_str)
                .collect();
            if ids.is_empty() && !vivos.is_empty() {
                ids.push(&vivos[dado.usize(0..vivos.len())]);
            }
            let um = ids.first().copied().unwrap_or("x").to_owned();
            let resultado = match qual {
                0 => cena.inserir(retangulo()).map(|_| ()),
                1 => cena.duplicar(&ids, 5.0, 5.0).map(|_| ()),
                2 => cena.dar_link(&um, "[[Second]]").map(|_| ()),
                3 => {
                    cena.desfazer();
                    Ok(())
                }
                4 => {
                    cena.refazer();
                    Ok(())
                }
                5 => cena.apagar(&[um.as_str()]),
                _ => cena.reordenar(&ids, qual == 7),
            };
            resultado.unwrap_or_else(|e| panic!("semente {semente} op {qual}: {e}"));
            feitos.push(format!("{qual}:{um}+{}", ids.len()));
            cena.concluir_passo();
            let antes = cena_de(&texto);
            if let Some(novo) = texto_novo(&texto, &cena).expect("gravar") {
                texto = novo;
            }
            let mut ruins = indices_ruins(&texto);
            let depois = cena_de(&texto);
            if !matches!(qual, 3 | 4 | 6 | 7) {
                for a in antes.elementos.iter().filter(|e| !e.geo.apagado) {
                    let Some(d) = depois.elemento(&a.id).filter(|e| !e.geo.apagado) else {
                        continue;
                    };
                    if sem_index(&a.bruto) == sem_index(&d.bruto)
                        && a.bruto.get("index") != d.bruto.get("index")
                    {
                        ruins.push(format!("index do intocado {} mudou", a.id));
                    }
                }
            }
            if let Some(de_novo) = texto_novo(&texto, &cena).expect("regravar") {
                let mudados: Vec<String> = cena_de(&de_novo)
                    .elementos
                    .iter()
                    .filter(|e| depois.elemento(&e.id).is_none_or(|d| d.bruto != e.bruto))
                    .map(|e| e.id.clone())
                    .collect();
                ruins.push(format!("sem edição nova, grava de novo: {mudados:?}"));
            }
            if !ruins.is_empty() {
                falhas.push(format!("semente {semente}: {ruins:?} | {feitos:?}"));
                break;
            }
        }
    }
    let total = falhas.len();
    falhas.sort_by_key(String::len);
    falhas.truncate(3);
    assert_eq!(total, 0, "{falhas:#?}");
}

#[test]
fn index_repetido_no_arquivo_mandar_para_tras_nao_deixa_index_nulo() {
    let r = |id: &str, x: i32, index: &str| {
        el(id, "rectangle", [x, 0, 40, 40], json!({"index": index}))
    };
    let desenho = desenho_com(vec![
        r("um", 0, "a1"),
        r("dois", 50, "a1"),
        r("tres", 100, "a2"),
    ]);
    for (ids, frente) in [(["tres"], false), (["um"], true), (["dois"], false)] {
        let mut cena = CenaEditavel::ler(&desenho).expect("cena");
        cena.reordenar(&ids, frente).expect("reordenar");
        cena.concluir_passo();
        let novo = texto_novo(&desenho, &cena).expect("gravar").expect("mudou");
        for e in &cena_de(&novo).elementos {
            assert!(
                e.bruto["index"].is_string(),
                "{ids:?} {frente} {}",
                e.bruto["index"]
            );
        }
    }
}

// ------------------------------------------------------------------------- linha solta

#[test]
fn linha_solta_sobrevive_a_criar_editar_e_apagar_textos() {
    let original = AMOSTRA.replace(
        "Linha dois ^Tx2solto\n",
        "Linha dois ^Tx2solto\n\nsobra sem id\n",
    );
    assert_ne!(original, AMOSTRA);
    let mut falhas = Vec::new();
    for semente in 0..200_u64 {
        let mut dado = fastrand::Rng::with_seed(semente);
        let mut texto = original.clone();
        let mut cena = CenaEditavel::ler(&texto).expect("cena");
        let mut feitos = Vec::new();
        for passo in 0..8 {
            let textos: Vec<String> = cena
                .cena()
                .elementos
                .iter()
                .filter(|e| !e.geo.apagado && e.bruto["type"] == "text")
                .map(|e| e.id.clone())
                .collect();
            let qual = if textos.is_empty() { 0 } else { dado.u8(0..4) };
            let id = textos
                .get(dado.usize(0..textos.len().max(1)))
                .cloned()
                .unwrap_or_default();
            let cru = format!("novo {semente} {passo}");
            let medida = rustidian::excalidraw::TextoMedido {
                quebrado: cru.clone(),
                largura: 80.0,
                altura: 25.0,
            };
            match qual {
                0 => {
                    let dados = json!({"type": "text", "x": 0, "y": 500, "width": 80,
                        "height": 25, "text": cru, "rawText": cru, "originalText": cru,
                        "fontSize": 20, "fontFamily": 5});
                    cena.inserir(dados.as_object().cloned().unwrap_or_default())
                        .map(|_| ())
                }
                1 => cena.alterar_texto(&id, &cru, Some(&medida)),
                2 => cena.apagar(&[id.as_str()]),
                _ => {
                    cena.desfazer();
                    Ok(())
                }
            }
            .unwrap_or_else(|e| panic!("semente {semente} op {qual}: {e}"));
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
            let lido = cena_de(&texto);
            let esperado: std::collections::BTreeMap<_, _> = cena
                .cena()
                .elementos
                .iter()
                .filter(|e| !e.geo.apagado && e.bruto["type"] == "text")
                .filter_map(|e| Some((e.id.clone(), cena.cena().textos_md.get(&e.id)?.clone())))
                .collect();
            let tem: std::collections::BTreeMap<_, _> = lido
                .textos_md
                .iter()
                .filter(|(id, _)| esperado.contains_key(*id))
                .map(|(a, b)| (a.clone(), b.clone()))
                .collect();
            if esperado != tem || !texto.contains("sobra sem id\n") {
                falhas.push(format!(
                    "semente {semente}: {esperado:?} != {tem:?} | {feitos:?}"
                ));
                break;
            }
        }
    }
    let total = falhas.len();
    falhas.sort_by_key(String::len);
    falhas.truncate(3);
    assert_eq!(total, 0, "{falhas:#?}");
}

// ------------------------------------------------------------------- o campo recusado

fn pendente(session: &Session) -> bool {
    session.app().desenhos.tem_texto_pendente()
}

fn recusando(session: &mut Session) {
    let aba = session.app().tabs[session.app().active].id();
    session.app_mut().desenhos.simular_recusa(aba);
}

fn escrevendo() -> Session {
    let mut session = aberto(AMOSTRA);
    duplo(&mut session, NO_VAZIO);
    session.type_text(PRESO);
    recusando(&mut session);
    session
}

fn campo_a_vista(session: &Session) -> Option<String> {
    let app = session.app();
    let tab = app.tabs.get(app.active)?;
    if !tab.is_drawing_tab() {
        return None;
    }
    app.desenhos
        .estado(tab.id())?
        .texto_do_campo()
        .map(str::to_owned)
}

#[test]
fn recusado_ao_sair_sem_salvar_antes_volta_ao_desenho_quantas_vezes_for() {
    let mut session = escrevendo();
    for volta in 0..5 {
        session.app_mut().open_note(Path::new("Home.md"));
        session.settle();
        assert_eq!(
            campo_a_vista(&session).as_deref(),
            Some(PRESO),
            "volta {volta}"
        );
        assert!(session.app().error.is_some(), "sem aviso na volta {volta}");
    }
    assert!(
        session.app().tabs.len() <= 3,
        "{} abas",
        session.app().tabs.len()
    );
    assert_eq!(no_disco(&session, ARQUIVO), AMOSTRA);
    session.key(egui::Modifiers::NONE, egui::Key::Escape);
    assert!(!pendente(&session), "o Esc não libera");
}

#[test]
fn recusado_com_o_arquivo_apagado_por_fora_o_aviso_traz_o_texto() {
    let mut session = escrevendo();
    std::fs::remove_file(session.path(ARQUIVO)).expect("apagar");
    passar(&mut session, 600);
    session.app_mut().open_note(Path::new("Home.md"));
    session.settle();
    passar(&mut session, 600);
    let visto = campo_a_vista(&session);
    let erro = session.app().error.clone().unwrap_or_default();
    assert!(
        visto.as_deref() == Some(PRESO) || erro.contains(PRESO),
        "campo {visto:?}, aviso {erro:?}, pendente {}",
        pendente(&session)
    );
}

// ------------------------------------------------------------- renomear o desenho puro

fn cofre_em_disco(arquivos: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
    let pasta = tempfile::tempdir().expect("pasta");
    for (nome, texto) in arquivos {
        let caminho = pasta.path().join(nome);
        std::fs::create_dir_all(caminho.parent().expect("pai")).expect("pastas");
        std::fs::write(caminho, texto).expect("escrever");
    }
    let vault = Vault::open(pasta.path()).expect("cofre");
    (pasta, vault)
}

fn renomear(vault: &mut Vault, de: &str, para: &str) {
    let plano = vault
        .plan_rename(Path::new(de), Path::new(para))
        .expect("plano");
    let trocas = vault.begin_rename(plano).expect("renomear");
    vault.finish_link_updates(trocas);
}

fn ler(pasta: &tempfile::TempDir, nome: &str) -> String {
    std::fs::read_to_string(pasta.path().join(nome)).expect(nome)
}

const VAZIO: &str = "{\"type\":\"excalidraw\",\"version\":2,\"elements\":[]}";

#[test]
fn renomear_o_puro_nao_rouba_os_links_da_nota_de_mesmo_nome() {
    let (pasta, mut vault) = cofre_em_disco(&[
        (PURO, VAZIO),
        ("Plano.excalidraw.md", "# nota\n"),
        ("Ref.md", "[[Plano.excalidraw]] [p](Plano.excalidraw)\n"),
    ]);
    renomear(&mut vault, PURO, "Mapa.excalidraw");
    assert_eq!(
        ler(&pasta, "Ref.md"),
        "[[Plano.excalidraw]] [p](Plano.excalidraw)\n"
    );
}

#[test]
fn renomear_o_puro_em_subpasta_atualiza_o_link_pelo_nome_curto() {
    let (pasta, mut vault) = cofre_em_disco(&[
        ("arte/Plano.excalidraw", VAZIO),
        ("Ref.md", "![[Plano.excalidraw]]\n"),
    ]);
    renomear(&mut vault, "arte/Plano.excalidraw", "arte/Mapa.excalidraw");
    let ref_ = ler(&pasta, "Ref.md");
    assert!(ref_.contains("Mapa.excalidraw"), "link órfão: {ref_:?}");
}

#[test]
fn renomear_o_puro_atualiza_link_em_outra_caixa_de_letras() {
    let (pasta, mut vault) = cofre_em_disco(&[(PURO, VAZIO), ("Ref.md", "[[plano.excalidraw]]\n")]);
    renomear(&mut vault, PURO, "Mapa.excalidraw");
    assert_eq!(ler(&pasta, "Ref.md"), "[[Mapa.excalidraw]]\n");
}

#[test]
fn renomear_o_puro_com_espaco_alias_fragmento_e_por_cento_vinte() {
    let (pasta, mut vault) = cofre_em_disco(&[
        ("Meu Plano.excalidraw", VAZIO),
        (
            "Ref.md",
            "[[Meu Plano.excalidraw#^abc|ver]] [p](Meu%20Plano.excalidraw) `[[Meu Plano.excalidraw]]`\n",
        ),
    ]);
    renomear(&mut vault, "Meu Plano.excalidraw", "Outro Mapa.excalidraw");
    assert_eq!(
        ler(&pasta, "Ref.md"),
        "[[Outro Mapa.excalidraw#^abc|ver]] [p](Outro%20Mapa.excalidraw) `[[Meu Plano.excalidraw]]`\n"
    );
}

#[test]
fn renomear_a_pasta_do_desenho_puro_atualiza_os_links() {
    let (pasta, mut vault) = cofre_em_disco(&[
        ("arte/Plano.excalidraw", VAZIO),
        (
            "Ref.md",
            "[[arte/Plano.excalidraw]] [p](arte/Plano.excalidraw)\n",
        ),
    ]);
    renomear(&mut vault, "arte", "desenhos");
    assert_eq!(
        ler(&pasta, "Ref.md"),
        "[[desenhos/Plano.excalidraw]] [p](desenhos/Plano.excalidraw)\n"
    );
}

fn puro_aberto() -> (Session, String) {
    let original = json_de(vec![el(
        "caixaA",
        "rectangle",
        [0, 0, 100, 60],
        json!({"index": "a0", "backgroundColor": "#a5d8ff"}),
    )]);
    let mut session = Session::open_with(&[
        (PURO, original.as_bytes()),
        ("Ref.md", b"[[Plano.excalidraw]]\n"),
    ]);
    abrir(&mut session, PURO);
    (session, original)
}

fn renomear_pela_tela(session: &mut Session) {
    session
        .app_mut()
        .start_rename(PathBuf::from(PURO), PathBuf::from("Mapa.excalidraw"));
    session.wait_for(|app| !app.renaming());
    session.settle();
    passar(session, 900);
}

#[test]
fn renomear_o_puro_aberto_logo_depois_de_mover_nao_perde_nada() {
    let (mut session, original) = puro_aberto();
    let de = na_tela(&session, [50.0, 30.0]);
    let ate = na_tela(&session, [250.0, 230.0]);
    arrastar_na_tela(&mut session, de, ate);
    renomear_pela_tela(&mut session);
    assert!(!session.path(PURO).exists(), "o nome velho voltou");
    let novo = no_disco(&session, "Mapa.excalidraw");
    assert_ne!(novo, original, "o movimento se perdeu");
    let tab = &session.app().tabs[session.app().active];
    assert_eq!(tab.document.path, Path::new("Mapa.excalidraw"));
    assert!(tab.is_drawing_tab());
}

#[test]
fn renomear_o_puro_com_o_campo_de_texto_aberto_nao_perde_o_texto() {
    let (mut session, _) = puro_aberto();
    duplo(&mut session, NO_VAZIO);
    session.type_text(PRESO);
    renomear_pela_tela(&mut session);
    let velho = std::fs::read_to_string(session.path(PURO)).ok();
    let novo = std::fs::read_to_string(session.path("Mapa.excalidraw")).unwrap_or_default();
    assert!(
        velho.is_none()
            && (novo.contains(PRESO) || campo_a_vista(&session).as_deref() == Some(PRESO)),
        "velho existe: {}; novo tem o texto: {}; campo {:?}; aviso {:?}",
        velho.is_some(),
        novo.contains(PRESO),
        campo_a_vista(&session),
        session.app().error
    );
}

#[test]
fn renomear_o_puro_com_texto_recusado_nao_o_perde_calado() {
    let (mut session, _) = puro_aberto();
    duplo(&mut session, NO_VAZIO);
    session.type_text(PRESO);
    recusando(&mut session);
    renomear_pela_tela(&mut session);
    let campo = campo_a_vista(&session);
    let erro = session.app().error.clone().unwrap_or_default();
    assert!(
        campo.as_deref() == Some(PRESO) || erro.contains(PRESO),
        "campo {campo:?}, aviso {erro:?}, pendente {}",
        pendente(&session)
    );
}

// ------------------------------------------------------------- o que fica entre sessões

#[test]
fn o_minimapa_e_de_cada_cofre() {
    let outro = tempfile::tempdir().expect("outro cofre");
    let raiz = outro.path().join("outro-cofre");
    std::fs::create_dir(&raiz).expect("pasta");
    std::fs::write(raiz.join("B.excalidraw.md"), AMOSTRA).expect("desenho");
    let mut session = aberto(AMOSTRA);
    let primeiro = session.app().vault.as_ref().expect("cofre").root.clone();
    session.click_label("Minimapa");
    session.settle();
    assert!(session.has_label("Mapa do desenho"));
    let trocar = |session: &mut Session, destino: &Path| {
        session.app_mut().request_vault(destino.to_path_buf());
        let fim = destino.file_name().expect("nome").to_owned();
        session.wait_for(|app| {
            app.loading_root.is_none()
                && app.loading.is_none()
                && app.vault.as_ref().is_some_and(|v| v.root.ends_with(&fim))
        });
        session.settle();
    };
    trocar(&mut session, &raiz);
    abrir(&mut session, "B.excalidraw.md");
    assert!(
        !session.has_label("Mapa do desenho"),
        "o minimapa vazou de um cofre para outro"
    );
    trocar(&mut session, &primeiro);
    abrir(&mut session, ARQUIVO);
    assert!(
        session.has_label("Mapa do desenho"),
        "o primeiro cofre esqueceu"
    );
}
