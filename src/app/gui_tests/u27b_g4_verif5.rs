//! Quinta rodada da verificação independente da G4 (U27B): o desvio do cotovelo, o polígono
//! fechado, o nome curto do desenho puro, a moldura e a regressão do núcleo.

use super::*;
use rustidian::excalidraw::vista::Estado;
use rustidian::excalidraw::{CaixaNova, Cena, CenaEditavel, Envelope, TextoMedido, texto_novo};
use rustidian::vault::Vault;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const AMOSTRA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/amostra-completa.excalidraw.md"
));
const FOTO: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/Anexos/foto.png"
));
const ARQUIVO: &str = "Amostra.excalidraw.md";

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

fn cena_de(texto: &str) -> Cena {
    Cena::de(&Envelope::ler(texto).expect("envelope")).expect("cena")
}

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

fn pontos_de(cena: &Cena, id: &str) -> Vec<(f64, f64)> {
    let g = &cena.elemento(id).expect("linha").geo;
    g.pontos.iter().map(|&(x, y)| (g.x + x, g.y + y)).collect()
}

// ------------------------------------------------------------------------------ cotovelo

#[derive(Clone, Copy, Debug)]
struct Forma {
    tipo: &'static str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    angulo: f64,
}

impl Forma {
    fn centro(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// `p` está dentro da forma de verdade, encolhida de 1 px.
    fn contem(&self, p: (f64, f64)) -> bool {
        let c = self.centro();
        let (s, co) = (-self.angulo).sin_cos();
        let (dx, dy) = (p.0 - c.0, p.1 - c.1);
        let (x, y) = (dx * co - dy * s, dx * s + dy * co);
        let (a, b) = (self.w / 2.0 - 1.0, self.h / 2.0 - 1.0);
        match self.tipo {
            "ellipse" => (x / a).powi(2) + (y / b).powi(2) < 1.0,
            "diamond" => x.abs() / a + y.abs() / b < 1.0,
            _ => x.abs() < a && y.abs() < b,
        }
    }

    fn envoltoria(&self) -> [f64; 4] {
        let c = self.centro();
        let (s, co) = self.angulo.sin_cos();
        let (a, b) = (self.w / 2.0, self.h / 2.0);
        let ex = (a * co).abs() + (b * s).abs();
        let ey = (a * s).abs() + (b * co).abs();
        [c.0 - ex, c.1 - ey, c.0 + ex, c.1 + ey]
    }
}

/// A folga entre as envoltórias: negativa quando se sobrepõem.
fn folga_entre(a: &Forma, b: &Forma) -> f64 {
    let (a, b) = (a.envoltoria(), b.envoltoria());
    let x = (b[0] - a[2]).max(a[0] - b[2]);
    let y = (b[1] - a[3]).max(a[1] - b[3]);
    x.max(y)
}

fn sortear_forma(dado: &mut fastrand::Rng, x: f64, y: f64, variada: bool) -> Forma {
    let tipo = if variada {
        ["rectangle", "ellipse", "diamond"][dado.usize(0..3)]
    } else {
        "rectangle"
    };
    let angulo = if variada && dado.bool() {
        f64::from(dado.u8(1..63)) / 10.0
    } else {
        0.0
    };
    Forma {
        tipo,
        x,
        y,
        w: f64::from(dado.i32(4..=30) * 10),
        h: f64::from(dado.i32(4..=30) * 10),
        angulo,
    }
}

struct Cenario {
    a: Forma,
    b: Forma,
    desenho: String,
}

fn cenario(dado: &mut fastrand::Rng, variada: bool) -> Cenario {
    let a = sortear_forma(dado, 0.0, 0.0, variada);
    let (mut b, modo) = (sortear_forma(dado, 0.0, 0.0, variada), dado.u8(0..10));
    (b.x, b.y) = match modo {
        // Dentro (ou em volta).
        0 => (a.w / 2.0 - b.w / 2.0, a.h / 2.0 - b.h / 2.0),
        // Encostadas.
        1 => (a.w, f64::from(dado.i32(-10..=10) * 10)),
        2 => (f64::from(dado.i32(-10..=10) * 10), a.h),
        // Quase encostadas.
        3 => (a.w + f64::from(dado.i32(10..=39)), 0.0),
        _ => (
            f64::from(dado.i32(-70..=70) * 10),
            f64::from(dado.i32(-70..=70) * 10),
        ),
    };
    let fixos = [
        [1.0, 0.5],
        [0.0, 0.5],
        [0.5, 0.0],
        [0.5, 1.0],
        [1.0, 1.0],
        [0.5001, 0.5001],
        [1.0, 0.2],
    ];
    let (fa, fb) = (
        fixos[dado.usize(0..fixos.len())],
        fixos[dado.usize(0..fixos.len())],
    );
    let gap = [0, 4, 4, 4, 20][dado.usize(0..5)];
    let presa = json!([{"id": "cotovelo", "type": "arrow"}]);
    let forma = |id: &str, f: &Forma, index: &str| {
        let mut v = el(
            id,
            f.tipo,
            [0, 0, 0, 0],
            json!({"index": index, "boundElements": presa}),
        );
        for (chave, valor) in [
            ("x", f.x),
            ("y", f.y),
            ("width", f.w),
            ("height", f.h),
            ("angle", f.angulo),
        ] {
            v[chave] = json!(valor);
        }
        v
    };
    let desenho = desenho_com(vec![
        forma("caixaA", &a, "a0"),
        forma("caixaB", &b, "a1"),
        el(
            "cotovelo",
            "arrow",
            [104, 30, 192, 200],
            json!({
                "index": "a2", "points": [[0, 0], [96, 0], [96, 200], [192, 200]],
                "elbowed": true, "startArrowhead": null, "endArrowhead": "arrow",
                "startBinding": {"elementId": "caixaA", "fixedPoint": fa, "focus": 0, "gap": gap},
                "endBinding": {"elementId": "caixaB", "fixedPoint": fb, "focus": 0, "gap": gap}
            }),
        ),
    ]);
    Cenario { a, b, desenho }
}

/// Anda 1 px as duas caixas, para as duas pontas da seta sintética irem para as âncoras.
fn tracar(cena: &mut CenaEditavel) {
    let as_duas = ["caixaA", "caixaB"];
    cena.mover(&as_duas, 0.0, 1.0).expect("mover");
    cena.acompanhar(&as_duas).expect("acompanhar");
}

fn forma_de(cena: &Cena, id: &str) -> Forma {
    let e = cena.elemento(id).expect("forma");
    let g = &e.geo;
    Forma {
        tipo: match e.bruto["type"].as_str() {
            Some("ellipse") => "ellipse",
            Some("diamond") => "diamond",
            _ => "rectangle",
        },
        x: g.x,
        y: g.y,
        w: g.largura,
        h: g.altura,
        angulo: g.angulo,
    }
}

fn amostras(a: (f64, f64), b: (f64, f64)) -> impl Iterator<Item = (f64, f64)> {
    let tamanho = (b.0 - a.0).hypot(b.1 - a.1);
    let passos = (tamanho / 2.0).ceil().max(1.0) as u32;
    (1..passos).map(move |k| {
        let t = f64::from(k) / f64::from(passos);
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    })
}

fn defeitos(texto: &str) -> Vec<(&'static str, String)> {
    let cena = cena_de(texto);
    let p = pontos_de(&cena, "cotovelo");
    let n = p.len();
    let (a, b) = (forma_de(&cena, "caixaA"), forma_de(&cena, "caixaB"));
    let onde = format!("{p:?} A={a:?} B={b:?}");
    let mut ruins = Vec::new();
    let mut ruim = |c: &'static str| ruins.push((c, onde.clone()));
    if p.iter().any(|q| !q.0.is_finite() || !q.1.is_finite()) || !(2..=14).contains(&n) {
        ruim("pontos absurdos");
        return ruins;
    }
    if p.windows(2)
        .any(|s| (s[0].0 - s[1].0).abs() > 0.05 && (s[0].1 - s[1].1).abs() > 0.05)
    {
        ruim("diagonal");
    }
    let seta = cena.elemento("cotovelo").expect("seta");
    let g = &seta.geo;
    for f in seta
        .bruto
        .get("fixedSegments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let i = f["index"].as_u64().unwrap_or(0) as usize;
        if i < 2 || i + 1 >= n {
            ruim("fixo na ponta");
            continue;
        }
        for (chave, k) in [("start", i - 1), ("end", i)] {
            let x = f[chave][0].as_f64().unwrap_or(f64::NAN) + g.x;
            let y = f[chave][1].as_f64().unwrap_or(f64::NAN) + g.y;
            if (x - p[k].0).abs() > 0.05 || (y - p[k].1).abs() > 0.05 {
                ruim("fixo fora do ponto");
            }
        }
    }
    if folga_entre(&a, &b) < 45.0 {
        return ruins;
    }
    if p.windows(2)
        .any(|s| (s[0].0 - s[1].0).abs() < 0.02 && (s[0].1 - s[1].1).abs() < 0.02)
    {
        ruim("trecho vazio");
    }
    for (forma, outra, ponta, vizinho) in [(a, b, 0, 1), (b, a, n - 1, n - 2)] {
        if forma.contem(p[ponta]) {
            ruim("ponta dentro da forma");
        }
        if amostras(p[ponta], p[vizinho]).any(|q| forma.contem(q)) {
            ruim("ponta sai por dentro");
        }
        if amostras(p[ponta], p[vizinho]).any(|q| outra.contem(q)) {
            ruim("trecho de ponta atravessa a outra forma");
        }
    }
    if n > 3
        && p[1..n - 1]
            .windows(2)
            .any(|s| amostras(s[0], s[1]).any(|q| a.contem(q) || b.contem(q)))
    {
        ruim("meio atravessa uma forma");
    }
    ruins
}

type Achados = BTreeMap<&'static str, (usize, String)>;

/// Sorteia posições e mexe nas formas (e, com `trechos`, nos trechos).
fn sortear_cotovelos(variada: bool, trechos: bool) -> Achados {
    let mut achados = Achados::new();
    for semente in 0..700_u64 {
        let mut dado = fastrand::Rng::with_seed(semente);
        let c = cenario(&mut dado, variada);
        let mut texto = c.desenho.clone();
        let mut cena = CenaEditavel::ler(&texto).expect("cena");
        let mut feitos = vec![format!("A={:?} B={:?}", c.a, c.b)];
        for passo in 0..6 {
            let forma = if dado.bool() { "caixaA" } else { "caixaB" };
            let op = if passo == 0 {
                0
            } else {
                dado.u8(0..if trechos { 4 } else { 2 })
            };
            let (dx, dy) = (
                f64::from(dado.i32(-30..=30) * 10),
                f64::from(dado.i32(-30..=30) * 10),
            );
            match op {
                0 if passo == 0 => {
                    tracar(&mut cena);
                    feitos.push("traçar".to_owned());
                }
                0 => {
                    cena.mover(&[forma], dx, dy).expect("mover");
                    cena.acompanhar(&[forma]).expect("acompanhar");
                    feitos.push(format!("mover {forma} {dx} {dy}"));
                }
                1 => {
                    let g = forma_de(cena.cena(), forma);
                    let largura = f64::from(dado.i32(4..=30) * 10);
                    let altura = f64::from(dado.i32(4..=30) * 10);
                    cena.redimensionar(
                        forma,
                        CaixaNova {
                            x: g.x,
                            y: g.y,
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
            let mut ruins = defeitos(&texto);
            if texto_novo(&texto, &cena).expect("regravar").is_some() {
                ruins.push(("grava de novo sem edição", String::new()));
            }
            for (categoria, detalhe) in ruins {
                let relato = format!("semente {semente} {feitos:?} -> {detalhe}");
                let melhor = achados
                    .entry(categoria)
                    .or_insert_with(|| (0, relato.clone()));
                melhor.0 += 1;
                if relato.len() < melhor.1.len() {
                    melhor.1 = relato;
                }
            }
        }
    }
    achados
}

#[track_caller]
fn sem(achados: &Achados, categorias: &[&str]) {
    let ruins: Vec<_> = achados
        .iter()
        .filter(|(c, _)| categorias.contains(c))
        .collect();
    assert!(ruins.is_empty(), "{ruins:#?}");
}

const FORMATO: &[&str] = &[
    "pontos absurdos",
    "diagonal",
    "fixo na ponta",
    "fixo fora do ponto",
    "grava de novo sem edição",
    "trecho vazio",
];
const POR_FORA: &[&str] = &["ponta dentro da forma", "ponta sai por dentro"];
const ATRAVESSA: &[&str] = &[
    "trecho de ponta atravessa a outra forma",
    "meio atravessa uma forma",
];

#[test]
fn cotovelo_retangulos_formato() {
    sem(&sortear_cotovelos(false, false), FORMATO);
}

#[test]
fn cotovelo_retangulos_saem_por_fora() {
    sem(&sortear_cotovelos(false, false), POR_FORA);
}

#[test]
fn cotovelo_retangulos_nao_atravessam() {
    sem(&sortear_cotovelos(false, false), ATRAVESSA);
}

#[test]
fn cotovelo_trechos_formato() {
    sem(&sortear_cotovelos(false, true), FORMATO);
}

#[test]
fn cotovelo_trechos_saem_por_fora_e_nao_atravessam() {
    let achados = sortear_cotovelos(false, true);
    sem(&achados, &[POR_FORA, ATRAVESSA].concat());
}

#[test]
fn cotovelo_girado_losango_elipse_formato() {
    sem(&sortear_cotovelos(true, true), FORMATO);
}

#[test]
fn cotovelo_girado_losango_elipse_por_fora_e_sem_atravessar() {
    let achados = sortear_cotovelos(true, false);
    sem(&achados, &[POR_FORA, ATRAVESSA].concat());
}

/// Um trecho levado para um lugar livre (longe das duas caixas) tem de ficar lá.
#[test]
fn cotovelo_trecho_levado_para_lugar_livre_fica_onde_foi_posto() {
    let (mut total, mut ignorados, mut exemplo) = (0, 0, String::new());
    for semente in 0..700_u64 {
        let mut dado = fastrand::Rng::with_seed(semente);
        let c = cenario(&mut dado, false);
        if folga_entre(&c.a, &c.b) < 80.0 {
            continue;
        }
        let mut cena = CenaEditavel::ler(&c.desenho).expect("cena");
        tracar(&mut cena);
        cena.concluir_passo();
        let p = pontos_de(cena.cena(), "cotovelo");
        let i = dado.usize(1..p.len());
        let em_pe = (p[i].0 - p[i - 1].0).abs() < 0.05;
        let eixo = if em_pe { 0 } else { 1 };
        let valor = if em_pe { p[i].0 } else { p[i].1 } + f64::from(dado.i32(-40..=40) * 10);
        // Livre: a reta nova passa a mais de 40 px das duas caixas inteiras.
        let livre = [
            forma_de(cena.cena(), "caixaA"),
            forma_de(cena.cena(), "caixaB"),
        ]
        .iter()
        .all(|f| {
            let r = f.envoltoria();
            valor < r[eixo] - 40.0 || valor > r[eixo + 2] + 40.0
        });
        let igual = if em_pe { p[i].0 } else { p[i].1 };
        if !livre || (valor - igual).abs() < 1.0 {
            continue;
        }
        total += 1;
        cena.mover_trecho("cotovelo", i, valor).expect("trecho");
        let depois = pontos_de(cena.cena(), "cotovelo");
        let ficou = depois.windows(2).any(|s| {
            let (u, v) = if em_pe {
                (s[0].0, s[1].0)
            } else {
                (s[0].1, s[1].1)
            };
            (u - valor).abs() < 0.05 && (v - valor).abs() < 0.05
        });
        if !ficou {
            ignorados += 1;
            let relato = format!(
                "semente {semente}: trecho {i} de {p:?} para {valor} deu {depois:?} A={:?} B={:?}",
                c.a, c.b
            );
            if exemplo.is_empty() || relato.len() < exemplo.len() {
                exemplo = relato;
            }
        }
    }
    assert_eq!(ignorados, 0, "{ignorados} de {total}; {exemplo}");
}

// ---------------------------------------------------------------------------- o polígono

#[test]
fn tirar_vertices_ao_acaso_nunca_abre_o_poligono() {
    for semente in 0..4_u64 {
        let mut dado = fastrand::Rng::with_seed(semente);
        let cantos = [
            [0, 0],
            [100, 0],
            [200, 0],
            [200, 80],
            [200, 160],
            [100, 160],
            [0, 160],
            [0, 80],
            [0, 0],
        ];
        let desenho = desenho_com(vec![el(
            "poli",
            "line",
            [50, 50, 200, 160],
            json!({"index": "a0", "backgroundColor": "#a5d8ff", "points": cantos}),
        )]);
        let mut session = aberto(&desenho);
        clicar(&mut session, [100.0, 50.0]);
        assert_eq!(estado(&session).selecao(), ["poli"]);
        for passo in 0..10 {
            let antes = pontos_de(&cena_de(&session.active_text()), "poli");
            // A emenda com frequência: é o caso que abria.
            let k = if dado.bool() {
                0
            } else {
                dado.usize(0..antes.len() - 1)
            };
            duplo(&mut session, [antes[k].0 as f32, antes[k].1 as f32]);
            passar(&mut session, 900);
            let depois = pontos_de(&cena_de(&session.active_text()), "poli");
            let esperado = if antes.len() > 4 {
                antes.len() - 1
            } else {
                antes.len()
            };
            assert!(
                depois.len() == esperado && depois.first() == depois.last(),
                "semente {semente} passo {passo} ponto {k}: {antes:?} -> {depois:?}"
            );
            assert_eq!(session.app().error, None);
        }
    }
}

// ---------------------------------------------------------------- o nome curto do desenho

const VAZIO: &str = "{\"type\":\"excalidraw\",\"version\":2,\"elements\":[]}";

fn cofre_em_disco(arquivos: &[(String, String)]) -> (tempfile::TempDir, Vault) {
    let pasta = tempfile::tempdir().expect("pasta");
    for (nome, texto) in arquivos {
        let caminho = pasta.path().join(nome);
        std::fs::create_dir_all(caminho.parent().expect("pai")).expect("pastas");
        std::fs::write(caminho, texto).expect("escrever");
    }
    let vault = Vault::open(pasta.path()).expect("cofre");
    (pasta, vault)
}

/// Os alvos escritos na nota, na ordem.
fn alvos(texto: &str) -> Vec<String> {
    texto
        .lines()
        .filter_map(|l| {
            if let Some(r) = l.split_once("[[") {
                r.1.split_once("]]").map(|a| a.0.to_owned())
            } else {
                l.split_once("](")
                    .and_then(|r| r.1.split_once(')'))
                    .map(|a| a.0.to_owned())
            }
        })
        .collect()
}

#[test]
fn renomear_e_mover_desenhos_sorteados_nao_quebra_nem_desvia_link() {
    let pastas = ["", "arte/", "x/", "arte/fundo/mais/", "Zeta/"];
    let nomes = ["Plano", "Mapa", "plano", "Meu Mapa"];
    let notas = ["Ref.md", "arte/Ref.md", "x/y/Ref.md"];
    let mut falhas = Vec::new();
    for semente in 0..400_u64 {
        let mut dado = fastrand::Rng::with_seed(semente);
        let mut desenhos: Vec<String> = Vec::new();
        for _ in 0..dado.usize(1..5) {
            let c = format!(
                "{}{}.excalidraw",
                pastas[dado.usize(0..pastas.len())],
                nomes[dado.usize(0..nomes.len())]
            );
            if !desenhos.iter().any(|d| d.eq_ignore_ascii_case(&c)) {
                desenhos.push(c);
            }
        }
        let mut linhas = String::new();
        for d in &desenhos {
            let curto = d.rsplit('/').next().expect("nome");
            for alvo in [d.clone(), curto.to_owned(), curto.to_lowercase()] {
                if dado.bool() {
                    linhas.push_str(&format!("[[{alvo}]]\n"));
                } else {
                    linhas.push_str(&format!("[t]({})\n", alvo.replace(' ', "%20")));
                }
            }
        }
        let mut arquivos: Vec<(String, String)> = desenhos
            .iter()
            .map(|d| (d.clone(), VAZIO.to_owned()))
            .collect();
        arquivos.extend(notas.iter().map(|n| ((*n).to_owned(), linhas.clone())));
        let (pasta, mut vault) = cofre_em_disco(&arquivos);
        let resolver = |vault: &Vault, pasta: &tempfile::TempDir| -> Vec<Vec<Option<PathBuf>>> {
            notas
                .iter()
                .map(|n| {
                    let texto = std::fs::read_to_string(pasta.path().join(n)).expect("nota");
                    alvos(&texto)
                        .iter()
                        .map(|a| vault.resolve_destination(Path::new(n), a))
                        .collect()
                })
                .collect()
        };
        let antes = resolver(&vault, &pasta);
        let de = desenhos[dado.usize(0..desenhos.len())].clone();
        let para = format!(
            "{}{}.excalidraw",
            pastas[dado.usize(0..pastas.len())],
            ["Novo", "Mapa", "Plano"][dado.usize(0..3)]
        );
        // Destino ocupado ou igual: o cofre recusa, e não há o que conferir.
        let Ok(plano) = vault.plan_rename(Path::new(&de), Path::new(&para)) else {
            continue;
        };
        let Ok(trocas) = vault.begin_rename(plano) else {
            continue;
        };
        vault.finish_link_updates(trocas);
        let depois = resolver(&vault, &pasta);
        for (n, nota) in notas.iter().enumerate() {
            for (k, alvo) in antes[n].iter().enumerate() {
                let Some(alvo) = alvo else { continue };
                let esperado = if alvo == Path::new(&de) {
                    PathBuf::from(&para)
                } else {
                    alvo.clone()
                };
                if depois[n].get(k) != Some(&Some(esperado.clone())) {
                    let texto = std::fs::read_to_string(pasta.path().join(nota)).expect("nota");
                    falhas.push(format!(
                        "semente {semente}: {de} -> {para}, desenhos {desenhos:?}, {nota} link {k} ia para {alvo:?}, agora {:?} (escrito {:?})",
                        depois[n].get(k),
                        alvos(&texto).get(k)
                    ));
                }
            }
        }
    }
    let total = falhas.len();
    falhas.sort_by_key(String::len);
    falhas.truncate(4);
    assert_eq!(total, 0, "{falhas:#?}");
}

// ------------------------------------------------------------------------------- moldura

fn moldura_depois(borda: Value, largura: f64, altura: f64) -> (Cena, String) {
    let desenho = desenho_com(vec![
        el("moldura", "frame", [0, 0, 200, 200], json!({"index": "a0"})),
        borda,
    ]);
    let mut cena = CenaEditavel::ler(&desenho).expect("cena");
    cena.redimensionar(
        "moldura",
        CaixaNova {
            x: 0.0,
            y: 0.0,
            largura,
            altura,
        },
    )
    .expect("moldura");
    cena.concluir_passo();
    let novo = texto_novo(&desenho, &cena).expect("gravar").expect("mudou");
    (cena_de(&novo), novo)
}

#[test]
fn moldura_quem_cruza_fica_e_quem_deixa_de_cruzar_sai() {
    let de = |x: i32, angulo: f64| {
        el(
            "borda",
            "rectangle",
            [x, 50, 60, 40],
            json!({"index": "a1", "frameId": "moldura", "angle": angulo}),
        )
    };
    let dela = |c: &(Cena, String)| c.0.elemento("borda").expect("borda").geo.moldura.clone();
    let sim = Some("moldura".to_owned());
    assert_eq!(dela(&moldura_depois(de(190, 0.0), 200.0, 260.0)), sim);
    assert_eq!(dela(&moldura_depois(de(190, 0.0), 180.0, 200.0)), None);
    // Girado de 90 graus, vai de x 200 a 240: encosta em 200 e deixa de cruzar em 190.
    assert_eq!(
        dela(&moldura_depois(
            de(190, std::f64::consts::FRAC_PI_2),
            190.0,
            200.0
        )),
        None
    );
    // O que está fora e nunca foi dela não entra por só cruzar.
    let solto = el(
        "borda",
        "rectangle",
        [190, 50, 60, 40],
        json!({"index": "a1"}),
    );
    assert_eq!(dela(&moldura_depois(solto, 200.0, 260.0)), None);
}

// ------------------------------------------------------------------------------ regressão

#[test]
fn regressao_do_nucleo_com_sequencias_sorteadas() {
    let mut falhas = Vec::new();
    for semente in 0..700_u64 {
        let mut dado = fastrand::Rng::with_seed(10_000 + semente);
        let mut texto = AMOSTRA.to_owned();
        let mut cena = CenaEditavel::ler(&texto).expect("cena");
        let mut feitos: Vec<String> = Vec::new();
        for passo in 0..18 {
            let vivos: Vec<String> = cena
                .cena()
                .elementos
                .iter()
                .filter(|e| !e.geo.apagado && e.geo.container.is_none())
                .map(|e| e.id.clone())
                .collect();
            let textos: Vec<String> = cena
                .cena()
                .elementos
                .iter()
                .filter(|e| !e.geo.apagado && e.bruto["type"] == "text")
                .map(|e| e.id.clone())
                .collect();
            let qual = if vivos.is_empty() { 0 } else { dado.u8(0..14) };
            let mut ids: Vec<&str> = vivos
                .iter()
                .filter(|_| dado.u8(0..3) == 0)
                .map(String::as_str)
                .collect();
            if ids.is_empty() && !vivos.is_empty() {
                ids.push(&vivos[dado.usize(0..vivos.len())]);
            }
            let um = ids.first().copied().unwrap_or("x").to_owned();
            let cru = format!("texto {semente} {passo}\n\nfim ^");
            let medida = TextoMedido {
                quebrado: cru.clone(),
                largura: 90.0,
                altura: 70.0,
            };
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
                6 | 7 => cena.reordenar(&ids, qual == 7),
                8 => cena.agrupar(&ids),
                9 => cena.desagrupar(&ids),
                10 => cena.espelhar(&ids, dado.bool(), 100.0),
                11 => cena.definir_estilo(&ids, "opacity", json!(dado.u8(1..100))),
                12 if !textos.is_empty() => {
                    cena.alterar_texto(&textos[dado.usize(0..textos.len())], &cru, Some(&medida))
                }
                _ => cena
                    .mover(&ids, 17.0, -9.0)
                    .and_then(|()| cena.acompanhar(&ids)),
            };
            resultado.unwrap_or_else(|e| panic!("semente {semente} op {qual}: {e}"));
            feitos.push(format!("{qual}:{um}+{}", ids.len()));
            cena.concluir_passo();
            match texto_novo(&texto, &cena) {
                Ok(Some(novo)) => texto = novo,
                Ok(None) => {}
                Err(e) => {
                    falhas.push(format!("semente {semente}: não grava: {e} | {feitos:?}"));
                    break;
                }
            }
            let mut ruins = indices_ruins(&texto);
            ruins.extend(reciprocidade(&texto));
            let lido = cena_de(&texto);
            for e in cena
                .cena()
                .elementos
                .iter()
                .filter(|e| !e.geo.apagado && e.bruto["type"] == "text")
            {
                if cena.cena().textos_md.get(&e.id) != lido.textos_md.get(&e.id) {
                    ruins.push(format!(
                        "texto {}: {:?} != {:?}",
                        e.id,
                        cena.cena().textos_md.get(&e.id),
                        lido.textos_md.get(&e.id)
                    ));
                }
            }
            if texto_novo(&texto, &cena).expect("regravar").is_some() {
                ruins.push("grava de novo sem edição".to_owned());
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
