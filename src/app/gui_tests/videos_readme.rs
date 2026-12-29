//! Quadros dos vídeos curtos do README, gravados sem tela no CI (`.github/workflows/prints.yml`).
//! Cada teste é uma cena: o app roda no harness, com teclado e mouse injetados, e cada passo vira
//! um quadro em `<pasta>/quadros/<cena>/0001.ppm`. O `scripts/readme/videos.py` monta o MP4 e o
//! GIF com o ffmpeg (só no runner).
//!
//! Para uma cena nova basta um teste com `Filme::novo("<nome>", ...)` e o nome em `CENAS` do
//! `videos.py`.
//!
//! Uso: `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian videos_readme -- --ignored
//! --test-threads=1`

use super::prints_readme::{
    ROTEIRO, SERRA, cofre_da_loja, cofre_do_grafo, expandir, pasta, vestir,
};
use super::*;
use crate::theme::palette::Palette;
use rustidian::excalidraw::{Cena, Envelope};
use serde_json::{Value, json};

const FPS: f32 = 12.0;
/// Doze segundos, o teto de cada vídeo (menos o da arte, que leva mais para ser desenhada).
const MAXIMO: usize = 144;
/// Trinta segundos: uns dez do fundo em time-lapse e vinte do que vai por cima.
const MAXIMO_DA_ARTE: usize = 360;
/// A largura do trilho da opacidade na coluna de estilo.
const TRILHO_DA_OPACIDADE: f32 = 110.0;
const NENHUM: egui::Modifiers = egui::Modifiers::NONE;

struct Filme {
    session: Session,
    dir: PathBuf,
    quadros: usize,
    mouse: egui::Pos2,
    /// No time-lapse o app anda sem virar quadro; quem filma escolhe os quadros com o `gravar`.
    acelerado: bool,
    /// (primeiro quadro, legenda), para o montador escrever por cima.
    legendas: Vec<(usize, String)>,
}

impl Filme {
    /// Abre o app num cofre `Caderno/` com estes arquivos, do tamanho do vídeo.
    fn novo(cena: &str, arquivos: &[(&str, &str)], paleta: Palette, escuro: bool) -> Self {
        let session = abrir_para_filmar(arquivos, paleta, escuro, 1.0);
        let dir = pasta().join("quadros").join(cena);
        std::fs::create_dir_all(&dir).expect("pasta dos quadros");
        Self {
            session,
            dir,
            quadros: 0,
            mouse: egui::pos2(640.0, 420.0),
            acelerado: false,
            legendas: Vec::new(),
        }
    }

    /// Um quadro do que está na tela, menos no time-lapse.
    fn foto(&mut self) {
        if !self.acelerado {
            self.gravar();
        }
    }

    /// Guarda o que está na tela como o próximo quadro. PPM, porque o PNG num build de teste
    /// (sem otimização) custaria mais que o próprio desenho.
    fn gravar(&mut self) {
        let imagem = self
            .session
            .harness
            .render()
            .expect("renderização com wgpu");
        let mut bytes = format!("P6\n{} {}\n255\n", imagem.width(), imagem.height()).into_bytes();
        bytes.reserve((imagem.width() * imagem.height() * 3) as usize);
        for pixel in imagem.pixels() {
            bytes.extend_from_slice(&pixel.0[..3]);
        }
        self.quadros += 1;
        std::fs::write(self.dir.join(format!("{:04}.ppm", self.quadros)), bytes)
            .expect("gravar o quadro");
    }

    fn quadro(&mut self) {
        self.session.harness.step();
        self.foto();
    }

    fn parar(&mut self, quadros: usize) {
        for _ in 0..quadros {
            self.quadro();
        }
    }

    fn tecla(&mut self, modificadores: egui::Modifiers, tecla: egui::Key) {
        self.session
            .harness
            .key_press_modifiers(modificadores, tecla);
        self.quadro();
    }

    /// Digita de dois em dois ou três em três caracteres, um punhado por quadro. Nunca um só: o
    /// editor completa sozinho o par de um `[` ou `*` digitado isolado.
    fn digitar(&mut self, texto: &str) {
        for pedaco in pedacos(texto) {
            self.session.harness.event(egui::Event::Text(pedaco));
            self.quadro();
        }
    }

    /// Letra por letra, devagar: para os campos de busca, que não completam pares.
    fn teclar(&mut self, texto: &str, quadros_por_letra: usize) {
        for letra in texto.chars() {
            self.session
                .harness
                .event(egui::Event::Text(letra.to_string()));
            self.quadro();
            self.parar(quadros_por_letra.saturating_sub(1));
        }
    }

    fn mover(&mut self, destino: egui::Pos2, quadros: usize) {
        let origem = self.mouse;
        // No time-lapse não há quadro para suavizar: vai de uma vez.
        let quadros = if self.acelerado { 1 } else { quadros };
        for passo in 1..=quadros {
            let t = passo as f32 / quadros as f32;
            let suave = t * t * (3.0 - 2.0 * t);
            self.session
                .harness
                .hover_at(origem + (destino - origem) * suave);
            self.quadro();
        }
        self.mouse = destino;
    }

    fn clicar(&mut self) {
        for pressed in [true, false] {
            self.session.harness.event(egui::Event::PointerButton {
                pos: self.mouse,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: NENHUM,
            });
            self.quadro();
        }
    }

    /// Aperta onde o mouse está, leva até `ate` quadro a quadro e solta.
    fn arrastar(&mut self, ate: egui::Pos2, quadros: usize) {
        let botao = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: NENHUM,
        };
        self.session.harness.event(botao(self.mouse, true));
        self.quadro();
        self.mover(ate, quadros);
        self.session.harness.event(botao(ate, false));
        self.quadro();
    }

    fn tirar_mouse(&mut self) {
        self.session.harness.remove_cursor();
        self.session.harness.step();
    }

    /// O retângulo do primeiro rótulo que contém `texto` e passa no filtro.
    fn onde(&self, texto: &str, filtro: impl Fn(egui::Rect) -> bool) -> Option<egui::Rect> {
        self.session
            .harness
            .query_all_by_label_contains(texto)
            .map(|no| no.rect())
            .find(|rect| filtro(*rect))
    }

    fn fim(self) {
        self.fim_ate(MAXIMO);
    }

    fn fim_ate(self, maximo: usize) {
        eprintln!("cena {}: {} quadros", self.dir.display(), self.quadros);
        assert!(
            self.quadros <= maximo,
            "a cena passou de {} s: {} quadros",
            maximo / FPS as usize,
            self.quadros
        );
        let legendas: String = self
            .legendas
            .iter()
            .map(|(quadro, texto)| format!("{quadro}\t{texto}\n"))
            .collect();
        std::fs::write(self.dir.join("legendas.txt"), legendas).expect("gravar as legendas");
    }
}

/// Abre o app num cofre `Caderno/` com estes arquivos, na janela do vídeo.
fn abrir_para_filmar(
    arquivos: &[(&str, &str)],
    paleta: Palette,
    escuro: bool,
    escala: f32,
) -> Session {
    isolate_user_state();
    let folder = tempfile::tempdir().expect("cofre temporário");
    let root = folder.path().join("Caderno");
    std::fs::create_dir_all(&root).expect("pasta do cofre");
    for (nome, texto) in arquivos {
        let caminho = root.join(nome);
        std::fs::create_dir_all(caminho.parent().expect("pasta da nota")).expect("pasta da nota");
        std::fs::write(caminho, texto).expect("arquivo do cofre");
    }
    let harness = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_pixels_per_point(escala)
        .with_step_dt(1.0 / FPS)
        .with_render_cursor(true)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
    let mut session = Session { folder, harness };
    session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
    vestir(&mut session, paleta, escuro);
    session
}

fn pedacos(texto: &str) -> Vec<String> {
    let letras: Vec<char> = texto.chars().collect();
    let mut saida = Vec::new();
    let mut inicio = 0;
    while inicio < letras.len() {
        let resta = letras.len() - inicio;
        let mut tamanho = if saida.len() % 3 == 2 { 3 } else { 2 };
        if resta <= tamanho + 1 {
            tamanho = resta;
        }
        saida.push(letras[inicio..inicio + tamanho].iter().collect());
        inicio += tamanho;
    }
    saida
}

#[test]
#[ignore = "README: vídeo de digitar Markdown; precisa de RUSTIDIAN_PRINTS_DIR"]
fn videos_readme_escrever() {
    const NOTA: &str = "Sábado na serra.md";
    let cofre = [
        (NOTA, ""),
        ("Mala.md", "# Mala\n\n- Tênis de trilha\n- Capa de chuva\n"),
        ("Onde comer.md", "# Onde comer\n"),
        ("Roteiro de Paraty.md", "# Roteiro de Paraty\n"),
    ];
    let mut filme = Filme::novo("escrever", &cofre, Palette::Teal, true);
    filme.session.app_mut().document_font_size = 18;
    filme.session.app_mut().open_note(Path::new(NOTA));
    filme.session.settle();
    filme.session.command("Live preview");
    filme.session.settle();
    filme.parar(4);
    filme.digitar("# Sábado na serra");
    filme.tecla(NENHUM, egui::Key::Enter);
    filme.tecla(NENHUM, egui::Key::Enter);
    filme.digitar("Sair cedo e voltar com **pão quente**. Ver [[Mala]].");
    filme.tecla(NENHUM, egui::Key::Enter);
    filme.tecla(NENHUM, egui::Key::Enter);
    filme.digitar("> [!tip] Levar");
    // O Enter dentro da citação já traz o `> `; o segundo, na linha vazia, sai dela e já deixa a linha em branco.
    filme.tecla(NENHUM, egui::Key::Enter);
    filme.digitar("Casaco e *muita* água.");
    filme.tecla(NENHUM, egui::Key::Enter);
    filme.tecla(NENHUM, egui::Key::Enter);
    filme.digitar("- [x] Reservar a pousada");
    // O Enter na lista de tarefas já traz o `- [ ] `.
    filme.tecla(NENHUM, egui::Key::Enter);
    filme.digitar("Baixar o mapa");
    filme.parar(6);
    let escrito = filme.session.active_text();
    assert_eq!(escrito.trim_end(), SERRA.trim_end(), "o que foi digitado");
    // Ctrl+E: a mesma nota na leitura.
    filme.tecla(CTRL, egui::Key::E);
    filme.parar(24);
    filme.fim();
}

fn nome_da_paleta(slug: &str) -> &'static str {
    match slug {
        "teal" => "Teal",
        "signature" => "Signature",
        "love-space" => "Love Space",
        "elpis-gold" => "Elpis Gold",
        "kanagawa" => "Kanagawa",
        "midnight-ice" => "Gelo da meia-noite",
        "forest" => "Floresta",
        "natal" => "Natal",
        _ => "",
    }
}

#[test]
#[ignore = "README: vídeo das oito paletas; precisa de RUSTIDIAN_PRINTS_DIR"]
fn videos_readme_paletas() {
    let cofre = [
        ("Roteiro de Paraty.md", ROTEIRO),
        ("Mala.md", "# Mala\n\n- Tênis de trilha\n"),
        ("Onde comer.md", "# Onde comer\n"),
        ("Ingressos.md", "# Ingressos\n"),
    ];
    let mut filme = Filme::novo("paletas", &cofre, Palette::Teal, true);
    filme.session.harness.set_render_cursor(false);
    filme.session.app_mut().document_font_size = 16;
    filme
        .session
        .app_mut()
        .open_note(Path::new("Roteiro de Paraty.md"));
    filme.session.settle();
    filme.session.command("Reading view");
    filme.session.app_mut().show_right = true;
    filme.session.app_mut().right_tab = 0;
    filme.session.settle();
    filme.session.harness.hover_at(egui::pos2(700.0, 450.0));
    filme.session.settle();
    for (indice, paleta) in Palette::ALL.into_iter().enumerate() {
        let slug = serde_json::to_value(paleta).expect("nome da paleta");
        let nome = nome_da_paleta(slug.as_str().expect("nome em texto"));
        let escuro = indice % 2 == 0;
        vestir(&mut filme.session, paleta, escuro);
        // Desce por três paletas e sobe nas três seguintes, para a nota não parar no fim.
        let sentido = if (indice / 3) % 2 == 0 { -1.0 } else { 1.0 };
        let modo = if escuro { "escuro" } else { "claro" };
        filme
            .legendas
            .push((filme.quadros + 1, format!("{nome} · {modo}")));
        for _ in 0..14 {
            // A nota rola devagar o tempo todo: o movimento atravessa as trocas.
            filme.session.harness.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, sentido * 5.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: NENHUM,
            });
            filme.quadro();
        }
    }
    filme.fim();
}

#[test]
#[ignore = "README: vídeo do grafo; precisa de RUSTIDIAN_PRINTS_DIR"]
fn videos_readme_grafo() {
    let notas = cofre_do_grafo();
    let cofre: Vec<(&str, &str)> = notas
        .iter()
        .map(|(nome, texto)| (nome.as_str(), texto.as_str()))
        .collect();
    let mut filme = Filme::novo("grafo", &cofre, Palette::MidnightIce, true);
    filme.session.app_mut().open_note(Path::new("Caderno.md"));
    filme.session.settle();
    filme.session.command("Reading view");
    filme.parar(6);
    filme.tecla(CTRL, egui::Key::P);
    filme.teclar("grafo geral", 1);
    filme.parar(4);
    filme.tecla(NENHUM, egui::Key::Enter);
    filme
        .session
        .wait_for(|app| app.graph.test_notes().is_some());
    for _ in 0..100 {
        filme.session.harness.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    filme.parar(4);
    let botao = filme
        .onde("Animar", |_| true)
        .expect("o botão Animar do grafo")
        .center();
    filme.mouse = egui::pos2(700.0, 500.0);
    filme.mover(botao, 6);
    filme.clicar();
    // A animação dura 8 s: as notas entram uma a uma e os links vão junto.
    filme.mover(egui::pos2(520.0, 700.0), 12);
    filme.parar(88);
    filme.fim();
}

#[test]
#[ignore = "README: vídeo da busca; precisa de RUSTIDIAN_PRINTS_DIR"]
fn videos_readme_buscar() {
    let mut filme = Filme::novo("buscar", &cofre_da_loja(), Palette::Kanagawa, true);
    filme.session.app_mut().document_font_size = 16;
    filme
        .session
        .app_mut()
        .open_note(Path::new("Catálogo de outono.md"));
    filme.session.settle();
    filme.session.command("Reading view");
    expandir(&mut filme.session, "Fornecedores");
    filme.session.harness.remove_cursor();
    filme.session.settle();
    filme.parar(8);
    filme.tecla(CTRL | egui::Modifiers::SHIFT, egui::Key::F);
    filme.parar(4);
    filme.teclar("papel", 3);
    filme.parar(12);
    let lateral = |rect: egui::Rect| rect.left() < 420.0 && rect.top() > 120.0;
    // Cada linha achada por um texto que só ela tem (o nome aparece no trecho de outras).
    for (termo, espera) in [("Papelaria de bairro", 16), ("Orçamento", 16)] {
        if let Some(rect) = filme.onde(termo, lateral) {
            filme.mover(rect.center(), 10);
            filme.clicar();
        } else {
            eprintln!("aviso: o resultado {termo} não apareceu na lateral");
        }
        filme.parar(espera);
    }
    filme.tirar_mouse();
    filme.parar(8);
    filme.fim();
}

#[test]
#[ignore = "README: vídeo do Ctrl+O; precisa de RUSTIDIAN_PRINTS_DIR"]
fn videos_readme_abrir() {
    let mut filme = Filme::novo("abrir", &cofre_da_loja(), Palette::Signature, false);
    filme.session.app_mut().document_font_size = 16;
    filme.session.app_mut().open_note(Path::new("Loja Maré.md"));
    filme.session.settle();
    filme.session.command("Reading view");
    filme.parar(10);
    for (termo, setas) in [("reu", 0), ("orç", 0), ("a", 2)] {
        filme.tecla(CTRL, egui::Key::O);
        filme.parar(5);
        filme.teclar(termo, 3);
        filme.parar(5);
        for _ in 0..setas {
            filme.tecla(NENHUM, egui::Key::ArrowDown);
            filme.parar(3);
        }
        filme.tecla(NENHUM, egui::Key::Enter);
        filme.session.settle();
        filme.parar(12);
    }
    filme.fim();
}

/// Um elemento do Excalidraw com o que todo elemento tem, mais o que `extra` trouxer.
fn elemento(id: &str, tipo: &str, [x, y, largura, altura]: [i32; 4], extra: Value) -> Value {
    let mut base = json!({
        "id": id, "type": tipo, "x": x, "y": y, "width": largura, "height": altura,
        "angle": 0, "strokeColor": "#1e1e1e", "backgroundColor": "transparent",
        "fillStyle": "solid", "strokeWidth": 2, "strokeStyle": "solid", "roughness": 1,
        "opacity": 100, "groupIds": [], "frameId": null, "index": "a0", "roundness": null,
        "seed": 7, "version": 1, "versionNonce": 1, "isDeleted": false,
        "boundElements": null, "updated": 1_764_590_000_000_u64, "link": null, "locked": false
    });
    if let (Some(base), Value::Object(extra)) = (base.as_object_mut(), extra) {
        base.extend(extra);
    }
    base
}

fn rotulo(id: &str, caixa: [i32; 4], texto: &str, corpo: u32, dentro: Option<&str>) -> Value {
    elemento(
        id,
        "text",
        caixa,
        json!({
            "text": texto, "rawText": texto, "originalText": texto, "fontSize": corpo,
            "fontFamily": 5, "textAlign": "center", "verticalAlign": "middle",
            "containerId": dentro, "autoResize": true, "lineHeight": 1.25
        }),
    )
}

/// Duas caixas ligadas por uma seta de cotovelo e um canto livre para a caixa que se cria.
fn desenho_do_video() -> String {
    let presos =
        |texto: &str| json!([{"id": texto, "type": "text"}, {"id": "cotovelo", "type": "arrow"}]);
    let elementos = vec![
        rotulo(
            "titulo00",
            [180, -130, 390, 35],
            "Fluxo de um pedido",
            28,
            None,
        ),
        elemento(
            "caixaA",
            "rectangle",
            [0, 0, 190, 80],
            json!({"backgroundColor": "#b2f2bb", "boundElements": presos("textoA00")}),
        ),
        rotulo("textoA00", [50, 28, 90, 25], "Pedido", 20, Some("caixaA")),
        elemento(
            "caixaB",
            "rectangle",
            [560, 260, 190, 80],
            json!({"backgroundColor": "#a5d8ff", "boundElements": presos("textoB00")}),
        ),
        rotulo(
            "textoB00",
            [610, 288, 90, 25],
            "Entrega",
            20,
            Some("caixaB"),
        ),
        elemento(
            "cotovelo",
            "arrow",
            [194, 40, 362, 260],
            json!({
                "points": [[0, 0], [181, 0], [181, 260], [362, 260]], "elbowed": true,
                "startArrowhead": null, "endArrowhead": "arrow",
                "startBinding": {"elementId": "caixaA", "fixedPoint": [1, 0.5], "focus": 0, "gap": 4},
                "endBinding": {"elementId": "caixaB", "fixedPoint": [0, 0.5], "focus": 0, "gap": 4}
            }),
        ),
    ];
    let cena = json!({
        "type": "excalidraw", "version": 2, "source": "rustidian", "elements": elementos,
        "appState": {"gridSize": null, "viewBackgroundColor": "#ffffff"}, "files": {}
    });
    format!(
        "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n\n# Excalidraw Data\n\n## Text Elements\nFluxo de um pedido ^titulo00\n\nPedido ^textoA00\n\nEntrega ^textoB00\n\n%%\n## Drawing\n```json\n{cena}\n```\n%%\n"
    )
}

impl Filme {
    /// Um ponto do desenho na tela.
    fn no_desenho(&self, [x, y]: [f32; 2]) -> egui::Pos2 {
        let app = self.session.app();
        let estado = app
            .desenhos
            .estado(app.tabs[app.active].id())
            .expect("aba de desenho");
        let (area, zoom, pan) = (estado.area(), estado.zoom(), estado.pan());
        area.min + egui::vec2(x - pan[0] as f32, y - pan[1] as f32) * zoom
    }

    /// Leva o mouse até o botão de rótulo exato e clica.
    fn botao(&mut self, nome: &str) {
        let alvo = self
            .session
            .harness
            .query_all_by_label(nome)
            .map(|no| no.rect())
            .next()
            .unwrap_or_else(|| panic!("o botão {nome}"))
            .center();
        self.mover(alvo, 5);
        self.clicar();
    }

    /// Como o `botao`, um quadro mais ligeiro.
    fn toque(&mut self, nome: &str) {
        let alvo = self
            .session
            .harness
            .query_all_by_label(nome)
            .map(|no| no.rect())
            .next()
            .unwrap_or_else(|| panic!("o botão {nome}"))
            .center();
        self.mover(alvo, 4);
        self.clicar();
    }

    /// Um traço à mão pelos pontos do desenho: vai até o começo em `ida` quadros, aperta, passa
    /// por todos os pontos e solta. A ferramenta recebe cada ponto; o filme, `quadros` fotos.
    fn riscar(&mut self, pontos: &[Pt], ida: usize, quadros: usize) {
        let tela: Vec<egui::Pos2> = pontos.iter().map(|&p| self.no_desenho(p)).collect();
        self.mover(tela[0], ida);
        let botao = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: NENHUM,
        };
        self.session.harness.event(botao(tela[0], true));
        self.session.harness.step();
        let resto = tela.len() - 1;
        for (i, &ponto) in tela.iter().enumerate().skip(1) {
            self.session.harness.hover_at(ponto);
            self.session.harness.step();
            if i * quadros / resto > (i - 1) * quadros / resto {
                self.foto();
            }
        }
        self.mouse = tela[resto];
        self.session.harness.event(botao(self.mouse, false));
        self.quadro();
    }

    fn cena_gravada(&self) -> Cena {
        Cena::de(&Envelope::ler(&self.session.active_text()).expect("envelope")).expect("cena")
    }
}

#[test]
#[ignore = "README: vídeo do desenho sendo editado; precisa de RUSTIDIAN_PRINTS_DIR"]
fn videos_readme_desenho() {
    const ARQUIVO: &str = "Fluxo de um pedido.excalidraw.md";
    let desenho = desenho_do_video();
    let cofre = [(ARQUIVO, desenho.as_str()), ("Home.md", "# Início\n")];
    let mut filme = Filme::novo("desenho", &cofre, Palette::Teal, false);
    // O explorador fora: o desenho fica grande e a coluna de estilo não cobre nada.
    filme.session.app_mut().show_left = false;
    filme.session.app_mut().open_note(Path::new(ARQUIVO));
    filme.session.wait_for(|app| {
        app.tabs
            .get(app.active)
            .and_then(|tab| app.desenhos.estado(tab.id()))
            .is_some_and(|estado| estado.itens() > 0 && estado.erro().is_none())
    });
    filme.session.settle();
    filme.mouse = egui::pos2(640.0, 560.0);
    filme.parar(4);

    // Criar uma caixa e escrever nela.
    filme.botao("Retângulo");
    let de = filme.no_desenho([0.0, 220.0]);
    filme.mover(de, 5);
    let ate = filme.no_desenho([190.0, 300.0]);
    filme.arrastar(ate, 8);
    filme.tecla(NENHUM, egui::Key::Enter);
    filme.parar(2);
    filme.teclar("Pagamento", 1);
    filme.tecla(NENHUM, egui::Key::Enter);
    filme.parar(3);

    // Uma seta presa da caixa de cima à nova.
    filme.botao("Seta");
    let de = filme.no_desenho([95.0, 62.0]);
    filme.mover(de, 4);
    let ate = filme.no_desenho([95.0, 240.0]);
    filme.arrastar(ate, 8);
    filme.parar(2);

    // Mover a caixa nova pela borda, longe das alças (senão estica): a seta vai junto.
    let borda = filme.no_desenho([40.0, 221.0]);
    filme.mover(borda, 5);
    filme.clicar();
    filme.parar(4);
    // Para a esquerda, onde não há nada: não passa por cima do cotovelo.
    let ate = filme.no_desenho([-100.0, 261.0]);
    filme.arrastar(ate, 8);
    filme.parar(2);

    // Trocar a cor de fundo no painel.
    filme.botao("Fundo #ffec99");
    filme.parar(4);

    // A seta de cotovelo: selecionar e levar o trecho do meio para o lado.
    let no_trecho = filme.no_desenho([375.0, 110.0]);
    filme.mover(no_trecho, 5);
    filme.clicar();
    filme.parar(4);
    let meio = filme.no_desenho([375.0, 170.0]);
    filme.mover(meio, 3);
    let ate = filme.no_desenho([470.0, 170.0]);
    filme.arrastar(ate, 8);
    filme.parar(10);

    // O que o vídeo mostra aconteceu no arquivo.
    let cena = filme.cena_gravada();
    let texto = cena
        .vivos()
        .find(|e| e.bruto.get("originalText").and_then(Value::as_str) == Some("Pagamento"))
        .expect("o texto escrito na caixa nova");
    let nova = texto.bruto["containerId"]
        .as_str()
        .expect("o texto preso na caixa")
        .to_owned();
    let caixa = &cena.elemento(&nova).expect("a caixa nova").bruto;
    assert!(
        caixa["x"].as_f64().unwrap_or(0.0) < -60.0,
        "a caixa não andou: {}",
        caixa["x"]
    );
    assert!(
        (caixa["width"].as_f64().unwrap_or(0.0) - 190.0).abs() < 2.0,
        "a caixa foi esticada em vez de movida: {}",
        caixa["width"]
    );
    assert_eq!(caixa["backgroundColor"], "#ffec99", "a cor não mudou");
    assert!(
        cena.vivos().any(|e| {
            let presa = |ponta: &str| {
                e.bruto
                    .get(ponta)
                    .and_then(|ligacao| ligacao["elementId"].as_str())
            };
            presa("startBinding") == Some("caixaA") && presa("endBinding") == Some(nova.as_str())
        }),
        "a seta nova não ficou presa nas duas caixas"
    );
    let cotovelo = &cena.elemento("cotovelo").expect("o cotovelo").bruto;
    assert!(
        (cotovelo["points"][1][0].as_f64().unwrap_or(0.0) - 181.0).abs() > 40.0,
        "o trecho do cotovelo não andou: {}",
        cotovelo["points"]
    );
    filme.tirar_mouse();
    filme.parar(6);
    filme.fim();
}

// ------------------------------------------------------------------ "Fim de tarde na serra"
//
// A ilustração do README. Começa no papel em branco. O fundo (céu, serra, lago, margem, casa e
// pinheiros) está descrito aqui em código, forma a forma, e o filme o desenha em time-lapse com
// as ferramentas do app; depois, na velocidade normal, o sol, o reflexo, a janela acesa, os
// pássaros, a grama e a assinatura.

type Pt = [f32; 2];

/// Catmull-Rom, a mesma do renderizador, com um ponto a cada 2,5 unidades: o lápis anda em curva.
fn curva(controle: &[Pt]) -> Vec<Pt> {
    let ultimo = controle.len() - 1;
    let mut saida = vec![controle[0]];
    for (i, par) in controle.windows(2).enumerate() {
        let p0 = controle[i.saturating_sub(1)];
        let (p1, p2) = (par[0], par[1]);
        let p3 = controle[(i + 2).min(ultimo)];
        let passos = ((p2[0] - p1[0]).hypot(p2[1] - p1[1]) / 2.5).ceil().max(1.0) as usize;
        for passo in 1..=passos {
            let t = passo as f32 / passos as f32;
            let (t2, t3) = (t * t, t * t * t);
            let eixo = |k: usize| {
                0.5 * (2.0 * p1[k]
                    + (p2[k] - p0[k]) * t
                    + (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]) * t2
                    + (3.0 * p1[k] - p0[k] - 3.0 * p2[k] + p3[k]) * t3)
            };
            saida.push([eixo(0), eixo(1)]);
        }
    }
    saida
}

/// As formas do fundo, na ordem de pintura: o roteiro do que o filme desenha.
#[derive(Default)]
struct Fundo(Vec<Value>);

impl Fundo {
    fn por(&mut self, tipo: &str, caixa: [i32; 4], extra: Value) {
        let id = format!("fundo{:03}", self.0.len());
        self.0.push(elemento(&id, tipo, caixa, extra));
    }

    /// Linha ou traço livre pelos pontos dados, com o resto do estilo em `extra`.
    fn pelos_pontos(&mut self, tipo: &str, pontos: &[Pt], mut extra: Value) {
        let decimo = |v: f32| (f64::from(v) * 10.0).round() / 10.0;
        let [x, y] = pontos[0].map(f32::round);
        let relativos: Vec<[f64; 2]> = pontos
            .iter()
            .map(|p| [decimo(p[0] - x), decimo(p[1] - y)])
            .collect();
        let medida = |k: usize| {
            let (menor, maior) = relativos
                .iter()
                .fold((0.0_f64, 0.0_f64), |(a, b), p| (a.min(p[k]), b.max(p[k])));
            (maior - menor).round() as i32
        };
        extra["points"] = json!(relativos);
        self.por(tipo, [x as i32, y as i32, medida(0), medida(1)], extra);
    }

    /// Uma área de contorno livre. A borda da mesma cor alisa o serrilhado; translúcida, fica sem
    /// borda (a sobreposição escureceria o contorno).
    fn area(&mut self, cor: &str, contorno: &[Pt], opacidade: u32) {
        let mut pontos = contorno.to_vec();
        // Fecha meio ponto antes do começo: dois vértices no mesmo lugar atrapalham o corte em
        // triângulos dos polígonos com reentrância.
        let (primeiro, ultimo) = (pontos[0], pontos[pontos.len() - 1]);
        let (dx, dy) = (ultimo[0] - primeiro[0], ultimo[1] - primeiro[1]);
        let passo = 0.6 / dx.hypot(dy);
        pontos.push([primeiro[0] + dx * passo, primeiro[1] + dy * passo]);
        let borda = if opacidade < 100 { "transparent" } else { cor };
        self.pelos_pontos(
            "line",
            &pontos,
            json!({
                "strokeColor": borda, "backgroundColor": cor, "strokeWidth": 1,
                "opacity": opacidade
            }),
        );
    }

    fn risco(&mut self, cor: &str, pontos: &[Pt], espessura: u32, opacidade: u32) {
        self.pelos_pontos(
            "line",
            pontos,
            json!({"strokeColor": cor, "strokeWidth": espessura, "opacity": opacidade}),
        );
    }

    /// Um retângulo ou elipse só de preenchimento.
    fn cheio(&mut self, tipo: &str, cor: &str, caixa: [i32; 4], opacidade: u32) {
        self.por(
            tipo,
            caixa,
            json!({"strokeColor": "transparent", "backgroundColor": cor, "opacity": opacidade}),
        );
    }

    /// O pinheiro de cinco saias, do chão em (`x`, `base`) até `altura` acima.
    fn pinheiro(&mut self, x: f32, base: f32, altura: f32, cor: &str) {
        self.cheio(
            "rectangle",
            "#2b2130",
            [x as i32 - 3, base as i32 - 8, 6, 12],
            100,
        );
        let mut esquerda = Vec::new();
        for saia in 1..=5 {
            let fracao = saia as f32 / 5.0;
            let y = base - 8.0 - (altura - 8.0) * (1.0 - fracao);
            let meia = altura * 0.27 * (0.35 + 0.65 * fracao);
            esquerda.push([(x - meia).round(), y.round()]);
            if saia < 5 {
                let acima = y - (altura - 8.0) / 5.0 * 0.3;
                esquerda.push([(x - meia * 0.45).round(), acima.round()]);
            }
        }
        let mut contorno = vec![[x, base - altura]];
        contorno.extend_from_slice(&esquerda);
        contorno.extend(esquerda.iter().rev().map(|p| [2.0 * x - p[0], p[1]]));
        self.area(cor, &contorno, 100);
    }
}

const LARGURA_DA_ARTE: f32 = 860.0;
const ALTURA_DA_ARTE: f32 = 540.0;
const HORIZONTE: f32 = 350.0;

/// Uma faixa de borda ondulada em `y`, de lado a lado, descendo até `base`.
fn faixa(y: f32, onda: f32, fase: f32, base: f32) -> Vec<Pt> {
    let mut pontos: Vec<Pt> = (0..=43)
        .map(|i| {
            let x = (i as f32 * 20.0).min(LARGURA_DA_ARTE);
            let desvio =
                onda * (x / 97.0 + fase).sin() + onda * 0.5 * (x / 41.0 + 2.0 * fase).sin();
            [x, (y + desvio).round()]
        })
        .collect();
    pontos.extend([[LARGURA_DA_ARTE, base], [0.0, base]]);
    pontos
}

/// Uma nuvem comprida, de pontas redondas.
fn capsula([cx, cy]: Pt, largura: f32, altura: f32) -> Vec<Pt> {
    let raio = altura / 2.0;
    let mut pontos = Vec::new();
    for (centro, inicio) in [
        (cx + largura / 2.0 - raio, -90.0_f32),
        (cx - largura / 2.0 + raio, 90.0),
    ] {
        for i in 0..=10 {
            let angulo = (inicio + 18.0 * i as f32).to_radians();
            pontos.push([centro + raio * angulo.cos(), cy + raio * angulo.sin()]);
        }
    }
    pontos
}

/// O reflexo de um perfil de serra na água, achatado.
fn espelho(perfil: &[Pt], achatar: f32) -> Vec<Pt> {
    perfil
        .iter()
        .map(|&[x, y]| [x, HORIZONTE + (HORIZONTE - y) * achatar])
        .collect()
}

fn ceu(fundo: &mut Fundo) {
    let largura = LARGURA_DA_ARTE as i32;
    fundo.cheio(
        "rectangle",
        "#2c2858",
        [0, 0, largura, HORIZONTE as i32],
        100,
    );
    let faixas = [
        ("#43316c", 38.0),
        ("#633b76", 72.0),
        ("#8a4676", 106.0),
        ("#b35672", 138.0),
        ("#d86967", 170.0),
        ("#ee8560", 200.0),
        ("#f6a163", 232.0),
        ("#fabd6f", 264.0),
        ("#fcd486", 296.0),
        ("#fde6a4", 324.0),
    ];
    for (i, (cor, y)) in faixas.into_iter().enumerate() {
        fundo.area(cor, &faixa(y, 5.0, i as f32 * 1.9, HORIZONTE), 100);
    }
    for [x, y, lado] in [
        [48, 18, 4],
        [131, 40, 3],
        [224, 14, 3],
        [318, 30, 4],
        [437, 12, 3],
        [520, 38, 3],
        [667, 20, 4],
        [742, 48, 3],
        [818, 16, 3],
        [388, 52, 2],
    ] {
        fundo.cheio("ellipse", "#fff1d0", [x, y, lado, lado], 80);
    }
    // O clarão onde o sol vai nascer do lápis.
    fundo.cheio("ellipse", "#fff0b0", [475, 132, 200, 200], 10);
    fundo.cheio("ellipse", "#fff0b0", [505, 162, 140, 140], 20);
    for (centro, largura, altura, cor, opacidade) in [
        ([160.0, 112.0], 210.0, 11.0, "#c96a86", 80),
        ([226.0, 124.0], 150.0, 8.0, "#c96a86", 60),
        ([722.0, 150.0], 190.0, 10.0, "#f0907a", 70),
        ([668.0, 162.0], 120.0, 8.0, "#f0907a", 60),
        ([110.0, 214.0], 170.0, 9.0, "#fbc49a", 80),
        ([468.0, 262.0], 150.0, 8.0, "#fde0b0", 80),
        ([690.0, 268.0], 210.0, 9.0, "#fde0b0", 70),
        ([420.0, 100.0], 90.0, 6.0, "#a85a80", 70),
    ] {
        fundo.area(cor, &capsula(centro, largura, altura), opacidade);
    }
}

// Coordenadas em pares, várias por linha, para o contorno se ler de uma vez.
#[rustfmt::skip]
fn serra(fundo: &mut Fundo) {
    fundo.area(
        "#b67393",
        &[
            [0.0, 262.0], [58.0, 230.0], [118.0, 250.0], [206.0, 182.0], [258.0, 222.0],
            [322.0, 212.0], [392.0, 262.0], [462.0, 280.0], [540.0, 300.0], [606.0, 294.0],
            [668.0, 248.0], [736.0, 196.0], [792.0, 236.0], [830.0, 226.0], [860.0, 232.0],
            [860.0, HORIZONTE], [0.0, HORIZONTE],
        ],
        100,
    );
    // As encostas que ainda pegam sol.
    for face in [
        &[
            [206.0, 182.0], [258.0, 222.0], [322.0, 212.0], [352.0, 238.0], [300.0, 236.0],
            [268.0, 250.0], [240.0, 222.0], [222.0, 212.0],
        ][..],
        &[
            [736.0, 196.0], [668.0, 248.0], [640.0, 270.0], [682.0, 262.0], [700.0, 240.0],
            [718.0, 236.0],
        ],
        &[[58.0, 230.0], [118.0, 250.0], [96.0, 258.0], [78.0, 244.0]],
    ] {
        fundo.area("#d18a96", face, 100);
    }
    fundo.area(
        "#804a7d",
        &[
            [0.0, 296.0], [46.0, 272.0], [108.0, 292.0], [168.0, 254.0], [232.0, 298.0],
            [300.0, 322.0], [372.0, 298.0], [430.0, 320.0], [520.0, 332.0], [612.0, 320.0],
            [668.0, 292.0], [724.0, 258.0], [776.0, 292.0], [822.0, 268.0], [860.0, 282.0],
            [860.0, HORIZONTE], [0.0, HORIZONTE],
        ],
        100,
    );
    for face in [
        &[
            [168.0, 254.0], [232.0, 298.0], [262.0, 310.0], [214.0, 304.0], [190.0, 286.0],
            [178.0, 274.0],
        ][..],
        &[[724.0, 258.0], [668.0, 292.0], [636.0, 312.0], [682.0, 304.0], [706.0, 282.0]],
        &[[372.0, 298.0], [430.0, 320.0], [404.0, 322.0], [386.0, 310.0]],
    ] {
        fundo.area("#97578a", face, 100);
    }
    // A mata na beira do lago: uma linha de morros com copas pontudas.
    let perfil: [Pt; 12] = [
        [0.0, 314.0], [70.0, 304.0], [150.0, 330.0], [230.0, 344.0], [330.0, 347.0],
        [420.0, 348.0], [520.0, 347.0], [600.0, 344.0], [680.0, 336.0], [750.0, 318.0],
        [800.0, 310.0], [860.0, 316.0],
    ];
    let altura_em = |x: f32| {
        perfil
            .windows(2)
            .find(|p| (p[0][0]..=p[1][0]).contains(&x))
            .map_or(316.0, |p| {
                p[0][1] + (p[1][1] - p[0][1]) * (x - p[0][0]) / (p[1][0] - p[0][0])
            })
    };
    let mut mata = vec![perfil[0]];
    for i in 0..86 {
        let x = 5.0 + 10.0 * i as f32;
        let mut copa = [9.0, 6.0, 11.0, 7.0, 8.0, 5.0_f32][i % 6];
        // No meio, ao longe, as árvores são miúdas.
        if x > 440.0 && x < 640.0 {
            copa = (copa / 3.0).floor().max(2.0);
        }
        let depois = (x + 5.0).min(LARGURA_DA_ARTE);
        mata.push([x, (altura_em(x) - copa).round()]);
        mata.push([depois, (altura_em(depois) + 1.0).round()]);
    }
    mata.extend([
        [LARGURA_DA_ARTE, 316.0],
        [LARGURA_DA_ARTE, HORIZONTE],
        [0.0, HORIZONTE],
    ]);
    fundo.area("#3d2b58", &mata, 100);
}

#[rustfmt::skip]
fn lago(fundo: &mut Fundo) {
    let (topo, altura) = (HORIZONTE as i32, (ALTURA_DA_ARTE - HORIZONTE) as i32);
    fundo.cheio(
        "rectangle",
        "#fbd089",
        [0, topo, LARGURA_DA_ARTE as i32, altura],
        100,
    );
    let faixas = [
        ("#f5a96c", 358.0),
        ("#de7a68", 372.0),
        ("#b4606f", 392.0),
        ("#8a4d74", 416.0),
        ("#654073", 444.0),
        ("#473669", 474.0),
    ];
    for (i, (cor, y)) in faixas.into_iter().enumerate() {
        fundo.area(cor, &faixa(y, 2.0, i as f32 * 2.3, ALTURA_DA_ARTE), 100);
    }
    let longe_esquerda = [
        [0.0, 350.0], [0.0, 262.0], [58.0, 230.0], [118.0, 250.0], [206.0, 182.0],
        [258.0, 222.0], [322.0, 212.0], [392.0, 262.0], [462.0, 290.0], [500.0, 350.0],
    ];
    let longe_direita = [
        [620.0, 350.0], [668.0, 248.0], [736.0, 196.0], [792.0, 236.0], [830.0, 226.0],
        [860.0, 232.0], [860.0, 350.0],
    ];
    let perto_esquerda = [
        [0.0, 350.0], [0.0, 300.0], [46.0, 276.0], [108.0, 294.0], [168.0, 258.0],
        [232.0, 300.0], [300.0, 344.0], [330.0, 350.0],
    ];
    let perto_direita = [
        [640.0, 350.0], [668.0, 296.0], [724.0, 262.0], [776.0, 294.0], [822.0, 272.0],
        [860.0, 284.0], [860.0, 350.0],
    ];
    fundo.area("#5a3a6e", &espelho(&longe_esquerda, 0.55), 30);
    fundo.area("#5a3a6e", &espelho(&longe_direita, 0.55), 30);
    fundo.area("#33254f", &espelho(&perto_esquerda, 0.4), 40);
    fundo.area("#33254f", &espelho(&perto_direita, 0.4), 40);
    fundo.risco(
        "#ffe9b8",
        &[[0.0, HORIZONTE], [LARGURA_DA_ARTE, HORIZONTE]],
        2,
        80,
    );
    for (x, y, comprimento, opacidade) in [
        (262.0, 362.0, 54.0, 80),
        (330.0, 362.0, 18.0, 60),
        (396.0, 372.0, 62.0, 70),
        (262.0, 386.0, 34.0, 60),
        (452.0, 394.0, 30.0, 60),
        (700.0, 366.0, 70.0, 80),
        (786.0, 384.0, 40.0, 60),
        (646.0, 398.0, 46.0, 60),
        (330.0, 410.0, 70.0, 50),
        (724.0, 424.0, 58.0, 50),
        (480.0, 440.0, 44.0, 40),
        (372.0, 452.0, 30.0, 40),
        (620.0, 456.0, 60.0, 30),
    ] {
        fundo.risco("#ffe3ad", &[[x, y], [x + comprimento, y]], 2, opacidade);
    }
}

#[rustfmt::skip]
fn margem_e_casa(fundo: &mut Fundo) {
    fundo.area(
        "#66704a",
        &[
            [0.0, 404.0], [54.0, 396.0], [140.0, 398.0], [214.0, 412.0], [276.0, 438.0],
            [330.0, 474.0], [402.0, 496.0], [500.0, 498.0], [590.0, 484.0], [660.0, 478.0],
            [744.0, 462.0], [806.0, 446.0], [860.0, 438.0], [860.0, 540.0], [0.0, 540.0],
        ],
        100,
    );
    fundo.area(
        "#3f4a3a",
        &[[0.0, 486.0], [70.0, 470.0], [150.0, 480.0], [230.0, 506.0], [300.0, 540.0], [0.0, 540.0]],
        100,
    );
    fundo.area(
        "#3f4a3a",
        &[[690.0, 540.0], [740.0, 512.0], [800.0, 498.0], [860.0, 488.0], [860.0, 540.0]],
        100,
    );
    // O caminho até a porta: as duas beiras em curva.
    let mut caminho = curva(&[
        [154.0, 420.0], [170.0, 446.0], [150.0, 470.0], [176.0, 500.0], [212.0, 533.0],
    ]);
    caminho.extend(curva(&[
        [172.0, 533.0], [146.0, 502.0], [126.0, 468.0], [150.0, 444.0], [138.0, 420.0],
    ]));
    fundo.area("#c9a27a", &caminho, 100);
    // A casinha, sem a janela da frente: quem acende é o filme.
    fundo.cheio("rectangle", "#6e2b40", [189, 338, 13, 30], 100);
    fundo.cheio("rectangle", "#eab58c", [116, 372, 96, 48], 100);
    fundo.cheio("rectangle", "#c98a70", [116, 372, 42, 48], 100);
    fundo.area("#5c2136", &[[106.0, 376.0], [137.0, 340.0], [168.0, 376.0]], 100);
    fundo.area(
        "#8d3349",
        &[[137.0, 340.0], [194.0, 342.0], [222.0, 376.0], [168.0, 376.0]],
        100,
    );
    fundo.cheio("rectangle", "#d59a7c", [116, 370, 48, 8], 100);
    fundo.area("#c98a70", &[[116.0, 377.0], [137.0, 352.0], [158.0, 377.0]], 100);
    fundo.cheio("rectangle", "#5c2a38", [137, 392, 18, 28], 100);
    fundo.cheio("ellipse", "#5c2a38", [131, 358, 13, 13], 100);
    let fumaca = curva(&[
        [196.0, 334.0], [200.0, 322.0], [192.0, 312.0], [200.0, 300.0], [214.0, 294.0],
        [212.0, 282.0], [226.0, 274.0], [244.0, 274.0], [252.0, 264.0],
    ]);
    fundo.pelos_pontos(
        "freedraw",
        &fumaca,
        json!({
            "strokeColor": "#f9dcc8", "strokeWidth": 4, "opacity": 60,
            "pressures": [], "simulatePressure": true
        }),
    );
    for (x, base, altura, cor) in [
        (262.0, 426.0, 70.0, "#2c4a4a"),
        (240.0, 414.0, 48.0, "#35544f"),
        (84.0, 406.0, 74.0, "#2c4a4a"),
        (44.0, 474.0, 150.0, "#1f3538"),
        (80.0, 496.0, 108.0, "#2c4a4a"),
        (776.0, 494.0, 142.0, "#1f3538"),
        (808.0, 480.0, 178.0, "#2c4a4a"),
        (738.0, 502.0, 92.0, "#35544f"),
    ] {
        fundo.pinheiro(x, base, altura, cor);
    }
}

/// Um desenho sem nada, só com a cor do papel.
fn papel_em_branco(cor: &str) -> String {
    let cena = json!({
        "type": "excalidraw", "version": 2, "source": "rustidian", "elements": [],
        "appState": {"gridSize": null, "viewBackgroundColor": cor}, "files": {}
    });
    format!(
        "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n\n# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```json\n{cena}\n```\n%%\n"
    )
}

fn camada(desenhar: impl FnOnce(&mut Fundo)) -> Vec<Value> {
    let mut fundo = Fundo::default();
    desenhar(&mut fundo);
    fundo.0
}

/// O fundo da primeira arte, camada por camada.
fn fundo_da_arte() -> [Vec<Value>; 4] {
    let (largura, altura) = (LARGURA_DA_ARTE as i32, ALTURA_DA_ARTE as i32);
    [
        camada(ceu),
        camada(serra),
        camada(lago),
        camada(|fundo| {
            margem_e_casa(fundo);
            // A borda do quadro e, por fora, o fio do passe-partout que abraça a assinatura.
            fundo.por(
                "rectangle",
                [0, 0, largura, altura],
                json!({"strokeColor": "#3a2540", "strokeWidth": 4}),
            );
            fundo.por(
                "rectangle",
                [-14, -14, largura + 28, altura + 84],
                json!({"strokeColor": "#cdb89a", "strokeWidth": 1}),
            );
        }),
    ]
}

/// O reflexo do sol: riscos ondulados que encurtam para baixo.
fn reflexo_da_arte() -> Vec<Vec<Pt>> {
    [
        (365.0, 546.0, 608.0),
        (382.0, 534.0, 620.0),
        (399.0, 550.0, 604.0),
        (417.0, 561.0, 595.0),
        (433.0, 569.0, 587.0),
    ]
    .into_iter()
    .map(|(y, de, ate): (f32, f32, f32)| {
        let controle: Vec<Pt> = (0..=4)
            .map(|i| {
                let desce = if i % 2 == 0 { -2.0 } else { 2.0 };
                [de + (ate - de) * i as f32 / 4.0, y + desce]
            })
            .collect();
        curva(&controle)
    })
    .collect()
}

fn passaros_da_arte() -> [Vec<Pt>; 3] {
    [
        ([352.0, 152.0], 1.15),
        ([404.0, 126.0], 0.85),
        ([318.0, 188.0], 0.7),
    ]
    .map(|([x, y], t): (Pt, f32)| {
        let asas = [
            [-18.0, 1.0],
            [-11.0, -7.0],
            [-4.0, -5.0],
            [0.0, 2.0],
            [4.0, -6.0],
            [11.0, -9.0],
            [19.0, -2.0],
        ];
        curva(&asas.map(|p: Pt| [x + p[0] * t, y + p[1] * t]))
    })
}

/// Três tufos: cada folha sobe torta, dá a volta na ponta e volta ao chão.
fn grama_da_arte() -> [Vec<Pt>; 3] {
    let tufo = |x: f32, y: f32, folhas: &[[f32; 2]]| {
        let mut controle = vec![[x, y]];
        for (i, &[dx, h]) in folhas.iter().enumerate() {
            let pe = x + i as f32 * 5.0;
            controle.extend([
                [pe + dx * 0.35 + 1.0, y - h * 0.65],
                [pe + dx, y - h],
                [pe + dx * 0.45 + 3.0, y - h * 0.55],
                [pe + 5.0, y],
            ]);
        }
        curva(&controle)
    };
    [
        tufo(
            226.0,
            502.0,
            &[
                [-11.0, 19.0],
                [-7.0, 30.0],
                [1.0, 38.0],
                [10.0, 28.0],
                [15.0, 16.0],
            ],
        ),
        tufo(
            452.0,
            532.0,
            &[
                [-14.0, 18.0],
                [-8.0, 32.0],
                [-1.0, 42.0],
                [4.0, 30.0],
                [11.0, 37.0],
                [16.0, 21.0],
            ],
        ),
        tufo(
            634.0,
            522.0,
            &[
                [-10.0, 16.0],
                [-4.0, 33.0],
                [5.0, 26.0],
                [12.0, 31.0],
                [16.0, 15.0],
            ],
        ),
    ]
}

/// "Rustidian" à mão, no passe-partout: a palavra num traço só, depois o corte do t e os pingos.
#[rustfmt::skip]
fn assinatura_da_arte() -> [Vec<Pt>; 4] {
    const LETRAS: &[Pt] = &[
        // R
        [0.0, 0.0], [2.0, -13.0], [3.0, -27.0], [3.0, -12.0], [2.0, -26.0], [11.0, -29.0],
        [17.0, -23.0], [13.0, -16.0], [4.0, -13.0], [10.0, -10.0], [14.0, -2.0], [18.0, 0.0],
        // u
        [21.0, -7.0], [23.0, -13.0], [22.0, -4.0], [25.0, 0.0], [29.0, -3.0], [31.0, -13.0],
        [31.0, -3.0], [34.0, 0.0], [37.0, -3.0],
        // s
        [40.0, -9.0], [43.0, -13.0], [44.0, -8.0], [46.0, -3.0], [43.0, 0.0], [39.0, -2.0],
        [44.0, -1.0], [49.0, -4.0],
        // t
        [52.0, -14.0], [55.0, -25.0], [54.0, -12.0], [53.0, -3.0], [56.0, 0.0], [60.0, -3.0],
        // i
        [63.0, -13.0], [62.0, -4.0], [65.0, 0.0], [69.0, -3.0],
        // d
        [76.0, -11.0], [73.0, -13.0], [69.0, -7.0], [70.0, -1.0], [74.0, -1.0], [78.0, -10.0],
        [80.0, -20.0], [82.0, -28.0], [80.0, -14.0], [79.0, -3.0], [82.0, 0.0], [86.0, -3.0],
        // i
        [89.0, -13.0], [88.0, -4.0], [91.0, 0.0], [95.0, -3.0],
        // a
        [103.0, -11.0], [99.0, -13.0], [95.0, -6.0], [97.0, 0.0], [101.0, -3.0], [104.0, -12.0],
        [103.0, -3.0], [106.0, 0.0], [109.0, -3.0],
        // n
        [112.0, -13.0], [112.0, -6.0], [112.0, 0.0], [113.0, -6.0], [118.0, -13.0],
        [122.0, -11.0], [122.0, -4.0], [124.0, 0.0], [128.0, -1.0], [134.0, -6.0],
    ];
    let no_papel = |pontos: &[Pt]| {
        let pontos: Vec<Pt> = pontos
            .iter()
            .map(|p| [666.0 + p[0] * 1.4, 590.0 + p[1] * 1.4])
            .collect();
        curva(&pontos)
    };
    [
        no_papel(LETRAS),
        no_papel(&[[49.0, -17.0], [55.0, -18.0], [62.0, -18.0]]),
        no_papel(&[[63.0, -20.0], [65.5, -19.0]]),
        no_papel(&[[89.0, -20.0], [91.5, -19.0]]),
    ]
}

/// Um campo de texto de uma forma do roteiro.
fn campo<'a>(forma: &'a Value, chave: &str) -> &'a str {
    forma[chave].as_str().expect("campo de texto")
}

/// O time-lapse do fundo: cada forma é feita com as ferramentas do app e vira um quadro.
impl Filme {
    /// O app anda sem virar quadro: o que separa dois cliques (para não virarem um duplo) e o que
    /// a coluna de estilo leva para aparecer.
    fn esperar(&mut self, passos: usize) {
        for _ in 0..passos {
            self.session.harness.step();
        }
    }

    /// Zoom e rolagem até a caixa `[x0, y0, x1, y1]` ficar onde o "Ajustar" a poria: num papel
    /// em branco não há o que ajustar.
    fn enquadrar(&mut self, [x0, y0, x1, y1]: [f32; 4]) {
        let onde = |filme: &Filme| {
            let app = filme.session.app();
            let estado = app
                .desenhos
                .estado(app.tabs[app.active].id())
                .expect("aba de desenho");
            (estado.area(), estado.zoom(), estado.pan())
        };
        let (area, zoom, _) = onde(self);
        self.session.harness.hover_at(area.center());
        self.esperar(2);
        let cabe = ((area.width() - 80.0) / (x1 - x0))
            .min((area.height() - 80.0) / (y1 - y0))
            .min(1.0);
        if (cabe - zoom).abs() > 0.001 {
            self.session.harness.event(egui::Event::Zoom(cabe / zoom));
            self.esperar(2);
        }
        for _ in 0..4 {
            let (area, zoom, pan) = onde(self);
            let alvo = egui::vec2(
                (x0 + x1) / 2.0 - area.width() / 2.0 / zoom,
                (y0 + y1) / 2.0 - area.height() / 2.0 / zoom,
            );
            let delta = (egui::vec2(pan[0] as f32, pan[1] as f32) - alvo) * zoom;
            if delta.length() < 0.5 {
                break;
            }
            self.session.harness.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: NENHUM,
            });
            // A rolagem chega em parcelas, ao longo de vários quadros.
            self.esperar(30);
        }
    }

    /// A cor do traço ou do fundo: pela amostra, se é uma das oito; senão, pelo código digitado.
    fn escolher_cor(&mut self, rotulo: &str, cor: &str) {
        let amostra = format!("{rotulo} {cor}");
        if self
            .session
            .harness
            .query_all_by_label(&amostra)
            .next()
            .is_some()
        {
            self.toque(&amostra);
        } else {
            self.esperar(4);
            self.toque(&format!("Código da cor do {}", rotulo.to_lowercase()));
            self.session
                .harness
                .event(egui::Event::Text(cor.to_owned()));
            self.esperar(1);
            self.tecla(NENHUM, egui::Key::Enter);
        }
        self.esperar(1);
    }

    /// Leva a opacidade da forma selecionada a `valor` (de 10 em 10) pelo controle da coluna:
    /// um clique no trilho; se ele não pegar, um arrasto; por fim, as setas com o controle focado.
    fn opacidade(&mut self, valor: f32) {
        let atual = |filme: &Filme| {
            let cena = filme.cena_gravada();
            let ultimo = cena.vivos().last();
            ultimo
                .and_then(|e| e.bruto["opacity"].as_f64())
                .expect("a opacidade da forma") as f32
        };
        // O nome, o trilho e o número respondem por "Opacidade": o trilho é o mais baixo e largo.
        let mut nos: Vec<egui::Rect> = self
            .session
            .harness
            .query_all_by_label("Opacidade")
            .map(|no| no.rect())
            .collect();
        nos.sort_by(|a, b| {
            (b.center().y, b.width())
                .partial_cmp(&(a.center().y, a.width()))
                .expect("medidas finitas")
        });
        let ponto = |controle: egui::Rect, valor: f32| {
            let raio = controle.height() / 2.5;
            let x = controle.left() + raio + (TRILHO_DA_OPACIDADE - 2.0 * raio) * valor / 100.0;
            egui::pos2(x, controle.center().y)
        };
        for &controle in &nos {
            self.mover(ponto(controle, valor), 1);
            self.clicar();
            self.esperar(1);
            if atual(self) == valor {
                return;
            }
            let de = atual(self);
            self.mover(ponto(controle, de), 1);
            self.arrastar(ponto(controle, valor), 2);
            self.esperar(1);
            if atual(self) == valor {
                eprintln!("opacidade {valor}: pegou no arrasto, {nos:?}");
                return;
            }
            for _ in 0..10 {
                let de = atual(self);
                if de == valor {
                    eprintln!("opacidade {valor}: pegou nas setas, {nos:?}");
                    return;
                }
                let seta = if de > valor {
                    egui::Key::ArrowLeft
                } else {
                    egui::Key::ArrowRight
                };
                self.tecla(NENHUM, seta);
                self.esperar(1);
            }
        }
        panic!(
            "a opacidade ficou em {}, era para ser {valor}; controles: {nos:?}",
            atual(self)
        );
    }

    /// Faz a forma do roteiro com a ferramenta que a faria à mão (retângulo, elipse, linha reta
    /// ou, nos contornos livres, o lápis) e acerta o estilo na coluna.
    fn desenhar(&mut self, forma: &Value) {
        let numero = |chave: &str| forma[chave].as_f64().expect("campo numérico") as f32;
        let (x, y) = (numero("x"), numero("y"));
        let pontos: Vec<Pt> = forma["points"].as_array().map_or_else(Vec::new, |pontos| {
            let em = |p: &Value, k: usize| p[k].as_f64().expect("ponto") as f32;
            pontos
                .iter()
                .map(|p| [x + em(p, 0), y + em(p, 1)])
                .collect()
        });
        let tipo = campo(forma, "type");
        let (traco, fundo) = (campo(forma, "strokeColor"), campo(forma, "backgroundColor"));
        let onde_fica = if pontos.is_empty() || (tipo == "line" && pontos.len() == 2) {
            let (ferramenta, de, ate) = match tipo {
                "line" => ("Linha", pontos[0], pontos[1]),
                "ellipse" => (
                    "Elipse",
                    [x, y],
                    [x + numero("width"), y + numero("height")],
                ),
                _ => (
                    "Retângulo",
                    [x, y],
                    [x + numero("width"), y + numero("height")],
                ),
            };
            self.toque(ferramenta);
            let de = self.no_desenho(de);
            self.mover(de, 1);
            let ate = self.no_desenho(ate);
            self.arrastar(ate, 1);
            ate
        } else {
            self.toque("Lápis");
            self.riscar(&pontos, 1, 1);
            // O lápis não deixa o traço selecionado: um clique nele, o de cima, o pega.
            self.toque("Selecionar");
            self.esperar(4);
            let comeco = self.no_desenho(pontos[0]);
            self.mover(comeco, 1);
            self.clicar();
            comeco
        };
        // A coluna de estilo aparece no quadro seguinte ao da seleção.
        self.esperar(1);
        if tipo == "rectangle" {
            self.toque("Cantos retos");
        }
        if fundo != "transparent" && campo(forma, "fillStyle") == "hachure" {
            self.toque("Hachura");
        }
        match numero("strokeWidth") as u32 {
            1 => self.toque("Fino"),
            4 => self.toque("Grosso"),
            _ => {}
        }
        if traco != "#1e1e1e" {
            self.escolher_cor("Traço", traco);
        }
        if fundo != "transparent" {
            self.escolher_cor("Fundo", fundo);
        }
        if numero("opacity") < 100.0 {
            self.opacidade(numero("opacity"));
        }
        // O quadro do time-lapse: a forma pronta, com o ponteiro sobre ela.
        self.session.harness.hover_at(onde_fica);
        self.mouse = onde_fica;
        self.esperar(1);
        self.gravar();
        // Sem seleção, a coluna sai de cima do canto onde a próxima forma pode começar.
        self.tecla(NENHUM, egui::Key::Escape);
        self.esperar(1);
    }

    /// O fundo inteiro, em velocidade acelerada, com uma pausa a cada camada pronta.
    fn pintar_o_fundo(&mut self, camadas: &[Vec<Value>]) {
        self.acelerado = true;
        for camada in camadas {
            for forma in camada {
                self.desenhar(forma);
            }
            for _ in 0..3 {
                self.gravar();
            }
        }
        let meio = egui::pos2(640.0, 420.0);
        self.mover(meio, 1);
        self.acelerado = false;
        eprintln!(
            "cena {}: o fundo em {} quadros",
            self.dir.display(),
            self.quadros
        );
    }

    /// Confere no arquivo que o fundo desenhado é o do roteiro, sem nada que um laço ou um clique
    /// de depois tenha mudado, e devolve quantas formas são.
    fn conferir_fundo(&self, camadas: &[Vec<Value>]) -> usize {
        let cena = self.cena_gravada();
        let roteiro: Vec<&Value> = camadas.iter().flatten().collect();
        let vivos: Vec<_> = cena.vivos().collect();
        assert!(vivos.len() >= roteiro.len(), "faltam formas do fundo");
        // Junta tudo o que saiu diferente, para uma falha mostrar o quadro inteiro.
        let mut diferencas = Vec::new();
        for (i, (e, forma)) in vivos.iter().zip(&roteiro).enumerate() {
            let feito = &e.bruto;
            let mut difere = |chave: &str, igual: bool| {
                if !igual {
                    diferencas.push(format!(
                        "forma {i} ({} {}): {chave} = {} em vez de {}",
                        forma["type"], forma["id"], feito[chave], forma[chave]
                    ));
                }
            };
            for chave in ["strokeColor", "backgroundColor"] {
                difere(chave, feito[chave] == forma[chave]);
            }
            for chave in ["strokeWidth", "opacity"] {
                difere(chave, feito[chave].as_f64() == forma[chave].as_f64());
            }
            if forma["backgroundColor"] != "transparent" {
                difere("fillStyle", feito["fillStyle"] == forma["fillStyle"]);
            }
            // Um contorno começa no primeiro ponto; os retângulos e elipses, no canto.
            for chave in ["x", "y"] {
                let (a, b) = (feito[chave].as_f64(), forma[chave].as_f64());
                difere(
                    chave,
                    (a.unwrap_or(f64::MAX) - b.unwrap_or(0.0)).abs() < 3.0,
                );
            }
        }
        assert!(diferencas.is_empty(), "{}", diferencas.join("\n"));
        roteiro.len()
    }
}

#[test]
#[ignore = "README: vídeo da ilustração sendo desenhada; precisa de RUSTIDIAN_PRINTS_DIR"]
fn videos_readme_arte() {
    const ARQUIVO: &str = "Fim de tarde na serra.excalidraw.md";
    let desenho = papel_em_branco("#fbf5ea");
    let fundo = fundo_da_arte();
    let cofre = [(ARQUIVO, desenho.as_str()), ("Home.md", "# Início\n")];
    let mut filme = Filme::novo("arte", &cofre, Palette::ElpisGold, false);
    filme.session.app_mut().show_left = false;
    abrir_o_desenho(&mut filme.session, ARQUIVO);
    filme.enquadrar([-14.0, -14.0, LARGURA_DA_ARTE + 14.0, ALTURA_DA_ARTE + 70.0]);
    filme.mouse = egui::pos2(640.0, 420.0);
    filme.parar(4);
    filme.pintar_o_fundo(&fundo);
    filme.parar(2);

    // O sol: uma elipse, amarela por dentro e laranja na borda.
    filme.toque("Elipse");
    let de = filme.no_desenho([533.0, 190.0]);
    filme.mover(de, 4);
    let ate = filme.no_desenho([617.0, 274.0]);
    filme.arrastar(ate, 7);
    // A coluna de estilo aparece no quadro seguinte ao da seleção.
    filme.parar(2);
    filme.toque("Fundo #ffec99");
    filme.toque("Traço #f08c00");
    filme.parar(2);
    filme.tecla(NENHUM, egui::Key::Escape);

    // O reflexo a lápis, cercado com o laço e pintado de laranja de uma vez.
    filme.toque("Lápis");
    for traco in reflexo_da_arte() {
        filme.riscar(&traco, 2, 2);
    }
    filme.toque("Laço");
    let laco = curva(&[
        [520.0, 355.0],
        [580.0, 348.0],
        [640.0, 355.0],
        [636.0, 400.0],
        [612.0, 448.0],
        [570.0, 455.0],
        [534.0, 440.0],
        [516.0, 395.0],
        [520.0, 358.0],
    ]);
    filme.riscar(&laco, 2, 8);
    filme.parar(2);
    filme.toque("Traço #f08c00");
    filme.parar(3);
    filme.tecla(NENHUM, egui::Key::Escape);

    // A janela acende.
    filme.toque("Retângulo");
    let de = filme.no_desenho([172.0, 385.0]);
    filme.mover(de, 3);
    let ate = filme.no_desenho([200.0, 408.0]);
    filme.arrastar(ate, 4);
    filme.parar(2);
    filme.toque("Fundo #ffec99");
    filme.parar(3);
    filme.tecla(NENHUM, egui::Key::Escape);

    // Pássaros, grama e a assinatura.
    filme.toque("Lápis");
    for traco in passaros_da_arte() {
        filme.riscar(&traco, 2, 4);
    }
    for traco in grama_da_arte() {
        filme.riscar(&traco, 2, 5);
    }
    let [letras, resto @ ..] = assinatura_da_arte();
    filme.riscar(&letras, 3, 24);
    for traco in resto {
        filme.riscar(&traco, 1, 1);
    }
    filme.tirar_mouse();
    filme.parar(24);

    // O que o vídeo mostra está no arquivo.
    let do_fundo = filme.conferir_fundo(&fundo);
    let cena = filme.cena_gravada();
    let novos: Vec<_> = cena.vivos().skip(do_fundo).collect();
    let com = |tipo: &str, traco: &str, fundo: &str| {
        novos
            .iter()
            .filter(|e| {
                e.bruto["type"] == tipo
                    && e.bruto["strokeColor"] == traco
                    && e.bruto["backgroundColor"] == fundo
            })
            .count()
    };
    assert_eq!(com("ellipse", "#f08c00", "#ffec99"), 1, "o sol");
    assert_eq!(com("rectangle", "#1e1e1e", "#ffec99"), 1, "a janela");
    assert_eq!(com("freedraw", "#f08c00", "transparent"), 5, "o reflexo");
    assert_eq!(
        com("freedraw", "#1e1e1e", "transparent"),
        10,
        "pássaros, grama e assinatura"
    );
    assert_eq!(novos.len(), 17, "nada além do que se desenhou");

    // A obra pronta, parada, no dobro da resolução.
    let pronta = filme.session.active_text();
    let mut session = abrir_para_filmar(
        &[(ARQUIVO, pronta.as_str())],
        Palette::ElpisGold,
        false,
        2.0,
    );
    session.app_mut().show_left = false;
    abrir_o_desenho(&mut session, ARQUIVO);
    session.harness.remove_cursor();
    session.settle();
    // Duas renderizações: a primeira põe no atlas as letras que acabaram de aparecer.
    let _ = session.harness.render();
    session.settle();
    session
        .harness
        .render()
        .expect("renderização com wgpu")
        .save(filme.dir.join("foto.png"))
        .expect("gravar a foto da arte");
    filme.fim_ate(MAXIMO_DA_ARTE);
}

// ------------------------------------------------------------------ "Balões sobre as nuvens"
//
// A segunda ilustração do README. Começa no papel em branco: o fundo (céu em faixas, raios, lua,
// estrelas, balões ao longe e o mar de nuvens) sai em time-lapse, com as ferramentas do app;
// depois, na velocidade normal, o filme desenha dois balões inteiros, pinta o traço deles de uma
// vez com o laço, solta os pássaros e assina.

const LARGURA_2: f32 = 800.0;
const ALTURA_2: f32 = 540.0;
/// O meio do balão grande; o clarão e os raios saem daqui.
const FOCO: Pt = [460.0, 190.0];

/// Uma faixa do céu: borda ondulada em `y`, descendo até o pé do quadro.
fn faixa_do_ceu(y: f32, onda: f32, fase: f32) -> Vec<Pt> {
    let mut pontos: Vec<Pt> = (0..=40)
        .map(|i| {
            let x = i as f32 * 20.0;
            let desvio =
                onda * (x / 113.0 + fase).sin() + onda * 0.5 * (x / 47.0 + 2.0 * fase).sin();
            [x, y + desvio]
        })
        .collect();
    pontos.extend([[LARGURA_2, ALTURA_2], [0.0, ALTURA_2]]);
    pontos
}

/// Onde o raio que sai do foco em `graus` bate na moldura.
fn na_moldura(graus: f32) -> Pt {
    let (dy, dx) = graus.to_radians().sin_cos();
    let ate = |d: f32, de: f32, lado: f32| {
        if d > 1e-4 {
            (lado - de) / d
        } else if d < -1e-4 {
            -de / d
        } else {
            f32::INFINITY
        }
    };
    let t = ate(dx, FOCO[0], LARGURA_2).min(ate(dy, FOCO[1], ALTURA_2));
    [
        (FOCO[0] + dx * t).clamp(0.0, LARGURA_2).round(),
        (FOCO[1] + dy * t).clamp(0.0, ALTURA_2).round(),
    ]
}

/// O contorno de um mar de nuvens: o alto de cada bola, um piso ondulado entre elas e o pé.
fn nuvens(bolas: &[[f32; 3]], piso: f32) -> Vec<Pt> {
    let mut pontos: Vec<Pt> = (0..=160)
        .map(|i| {
            let x = i as f32 * 5.0;
            let chao = piso + 3.0 * (x / 23.0).sin();
            let alto = bolas
                .iter()
                .filter(|[cx, _, r]| (x - cx).abs() < *r)
                .map(|[cx, cy, r]| cy - (r * r - (x - cx) * (x - cx)).sqrt())
                .fold(chao, f32::min);
            [x, alto]
        })
        .collect();
    pontos.extend([[LARGURA_2, ALTURA_2], [0.0, ALTURA_2]]);
    pontos
}

/// A gota de um balão visto de longe; `magreza` estreita para fazer o gomo do meio.
fn gota([cx, cy]: Pt, raio: f32, magreza: f32) -> Vec<Pt> {
    let mut pontos: Vec<Pt> = (0..=26)
        .map(|i| {
            let (sen, cos) = (140.0 + 10.0 * i as f32).to_radians().sin_cos();
            [cx + raio * magreza * cos, cy + raio * sen]
        })
        .collect();
    pontos.extend([
        [cx + raio * magreza * 0.25, cy + raio * 1.45],
        [cx - raio * magreza * 0.25, cy + raio * 1.45],
    ]);
    pontos
}

impl Fundo {
    fn balao_longe(&mut self, centro: Pt, raio: f32, cor: &str, gomo: &str, opacidade: u32) {
        let [cx, cy] = centro;
        for lado in [-1.0, 1.0] {
            self.risco(
                "#3b4f73",
                &[
                    [cx + lado * raio * 0.25, cy + raio * 1.45],
                    [cx + lado * raio * 0.18, cy + raio * 1.8],
                ],
                1,
                opacidade,
            );
        }
        self.area(cor, &gota(centro, raio, 1.0), opacidade);
        self.area(gomo, &gota(centro, raio, 0.5), opacidade);
        self.cheio(
            "rectangle",
            "#6b4a5e",
            [
                (cx - raio * 0.22) as i32,
                (cy + raio * 1.75) as i32,
                (raio * 0.44).round() as i32,
                (raio * 0.34).round() as i32,
            ],
            opacidade,
        );
    }

    /// Uma elipse só de hachura: a textura das sombras.
    fn hachura(&mut self, cor: &str, caixa: [i32; 4], opacidade: u32) {
        self.por(
            "ellipse",
            caixa,
            json!({
                "strokeColor": "transparent", "backgroundColor": cor, "fillStyle": "hachure",
                "strokeWidth": 2, "opacity": opacidade
            }),
        );
    }

    /// Um brilho de quatro pontas.
    fn estrela(&mut self, [x, y]: Pt, raio: f32, opacidade: u32) {
        let r = raio * 0.24;
        self.area(
            "#fff6da",
            &[
                [x, y - raio],
                [x + r, y - r],
                [x + raio, y],
                [x + r, y + r],
                [x, y + raio],
                [x - r, y + r],
                [x - raio, y],
                [x - r, y - r],
            ],
            opacidade,
        );
    }
}

fn ceu_dos_baloes(fundo: &mut Fundo) {
    fundo.cheio(
        "rectangle",
        "#2b4a7c",
        [0, 0, LARGURA_2 as i32, ALTURA_2 as i32],
        100,
    );
    let faixas = [
        ("#31598a", 34.0),
        ("#376a98", 70.0),
        ("#3f7ea4", 108.0),
        ("#4a93ad", 146.0),
        ("#5ca8b3", 184.0),
        ("#74bcb8", 222.0),
        ("#94cec0", 260.0),
        ("#b9ddc6", 298.0),
        ("#dbe8c9", 334.0),
        ("#f6e9c6", 368.0),
        ("#fdd9b5", 402.0),
        ("#f8c0ac", 436.0),
    ];
    for (i, (cor, y)) in faixas.into_iter().enumerate() {
        fundo.area(cor, &faixa_do_ceu(y, 4.0, i as f32 * 1.7), 100);
    }
    // O sol nascendo atrás do balão: raios finos e três halos.
    for i in 0..14 {
        let meio = 8.0 + i as f32 * 360.0 / 14.0;
        let (a, b) = (na_moldura(meio - 5.0), na_moldura(meio + 5.0));
        let mut raio = vec![FOCO, a];
        if (a[0] - b[0]).abs() > 0.5 && (a[1] - b[1]).abs() > 0.5 {
            let de_lado = a[0] == 0.0 || a[0] == LARGURA_2;
            raio.push(if de_lado { [a[0], b[1]] } else { [b[0], a[1]] });
        }
        raio.push(b);
        fundo.area("#fff5d2", &raio, 10);
    }
    for (raio, opacidade) in [(212, 10), (170, 10), (132, 20)] {
        let (x, y) = (FOCO[0] as i32 - raio, FOCO[1] as i32 - raio);
        fundo.cheio(
            "ellipse",
            "#fff3c8",
            [x, y.max(0), 2 * raio, raio + FOCO[1] as i32 - y.max(0)],
            opacidade,
        );
    }
    // A lua minguando no canto, inclinada.
    let (centro, raio, giro): (Pt, f32, f32) = ([78.0, 66.0], 30.0, -28.0);
    let (sen, cos) = giro.to_radians().sin_cos();
    let girar = |[x, y]: Pt| [centro[0] + x * cos - y * sen, centro[1] + x * sen + y * cos];
    let mut lua: Vec<Pt> = (0..=18)
        .map(|i| {
            let (s, c) = (90.0 + 10.0 * i as f32).to_radians().sin_cos();
            girar([raio * c, raio * s])
        })
        .collect();
    lua.extend((1..18).map(|i| {
        let (s, c) = (10.0 * i as f32).to_radians().sin_cos();
        girar([-raio * 0.42 * s, -raio * c])
    }));
    fundo.cheio("ellipse", "#fff3c8", [34, 22, 88, 88], 10);
    fundo.area("#fff3cf", &lua, 100);
    for (x, y, raio, opacidade) in [
        (158.0, 34.0, 7.0, 90),
        (232.0, 88.0, 4.0, 70),
        (286.0, 26.0, 5.0, 80),
        (36.0, 132.0, 4.0, 60),
        (618.0, 30.0, 6.0, 90),
        (700.0, 68.0, 4.0, 70),
        (772.0, 30.0, 5.0, 80),
        (558.0, 18.0, 3.0, 60),
        (128.0, 118.0, 3.0, 60),
    ] {
        fundo.estrela([x, y], raio, opacidade);
    }
    for (x, y, lado) in [
        (196, 56, 3),
        (264, 142, 3),
        (330, 44, 3),
        (740, 118, 3),
        (582, 66, 3),
        (18, 44, 3),
        (108, 16, 3),
    ] {
        fundo.cheio("ellipse", "#fff6da", [x, y, lado, lado], 70);
    }
    // Véus de nuvem no alto.
    for (centro, largura, altura, opacidade) in [
        ([180.0, 150.0], 190.0, 9.0, 30),
        ([240.0, 163.0], 130.0, 7.0, 20),
        ([676.0, 168.0], 180.0, 9.0, 30),
        ([622.0, 182.0], 110.0, 6.0, 20),
        ([96.0, 368.0], 150.0, 8.0, 60),
        ([664.0, 350.0], 200.0, 9.0, 60),
        ([612.0, 364.0], 100.0, 6.0, 50),
    ] {
        fundo.area("#ffffff", &capsula(centro, largura, altura), opacidade);
    }
}

#[rustfmt::skip]
fn mar_de_nuvens(fundo: &mut Fundo) {
    fundo.balao_longe([694.0, 252.0], 30.0, "#f08a78", "#ffe8b8", 100);
    fundo.balao_longe([756.0, 196.0], 15.0, "#8f7cc0", "#e9d8f2", 80);
    fundo.balao_longe([56.0, 228.0], 20.0, "#e9a15f", "#fff0c4", 80);
    // Ao longe, lilás; cada camada mais perto é mais clara.
    fundo.area(
        "#b9a3cc",
        &nuvens(
            &[
                [30.0, 452.0, 46.0], [92.0, 446.0, 34.0], [150.0, 456.0, 44.0], [236.0, 468.0, 38.0],
                [318.0, 462.0, 30.0], [574.0, 462.0, 34.0], [640.0, 448.0, 50.0], [712.0, 446.0, 38.0],
                [776.0, 438.0, 52.0],
            ],
            462.0,
        ),
        100,
    );
    fundo.area(
        "#dfc0d6",
        &nuvens(
            &[
                [10.0, 482.0, 40.0], [76.0, 488.0, 46.0], [196.0, 490.0, 42.0], [262.0, 484.0, 50.0],
                [342.0, 494.0, 38.0], [420.0, 492.0, 30.0], [506.0, 490.0, 44.0], [590.0, 484.0, 36.0],
                [668.0, 480.0, 48.0], [750.0, 476.0, 42.0],
            ],
            488.0,
        ),
        100,
    );
    for caixa in [[40, 452, 96, 40], [226, 446, 90, 36], [636, 440, 96, 38]] {
        fundo.hachura("#fdeee9", caixa, 60);
    }
    fundo.area(
        "#f8dcda",
        &nuvens(
            &[
                [40.0, 520.0, 50.0], [120.0, 512.0, 40.0], [170.0, 522.0, 44.0], [300.0, 524.0, 52.0],
                [388.0, 516.0, 36.0], [454.0, 522.0, 46.0], [548.0, 514.0, 40.0], [628.0, 506.0, 54.0],
                [724.0, 500.0, 50.0], [792.0, 508.0, 42.0],
            ],
            516.0,
        ),
        100,
    );
    for caixa in [[10, 486, 84, 34], [262, 484, 90, 32], [426, 490, 74, 28]] {
        fundo.hachura("#d9a9c4", caixa, 40);
    }
    fundo.area(
        "#fff6ee",
        &nuvens(
            &[
                [8.0, 548.0, 52.0], [90.0, 550.0, 44.0], [218.0, 552.0, 56.0], [352.0, 556.0, 48.0],
                [506.0, 552.0, 46.0], [590.0, 536.0, 56.0], [660.0, 526.0, 62.0], [736.0, 522.0, 58.0],
                [800.0, 534.0, 48.0],
            ],
            532.0,
        ),
        100,
    );
}

/// O fundo da segunda arte, camada por camada.
fn fundo_da_arte2() -> [Vec<Value>; 2] {
    [
        camada(ceu_dos_baloes),
        camada(|fundo| {
            mar_de_nuvens(fundo);
            fundo.por(
                "rectangle",
                [0, 0, LARGURA_2 as i32, ALTURA_2 as i32],
                json!({"strokeColor": "#24345a", "strokeWidth": 4}),
            );
        }),
    ]
}

/// Segmentos retos, com um ponto a cada 3 unidades: o lápis faz canto.
fn reta(cantos: &[Pt]) -> Vec<Pt> {
    let mut saida = vec![cantos[0]];
    for par in cantos.windows(2) {
        let (a, b) = (par[0], par[1]);
        let passos = ((b[0] - a[0]).hypot(b[1] - a[1]) / 3.0).ceil().max(1.0) as usize;
        saida.extend((1..=passos).map(|i| {
            let t = i as f32 / passos as f32;
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        }));
    }
    saida
}

/// A guirlanda em seis festões, acompanhando a barriga do balão.
fn guirlanda() -> Vec<Pt> {
    let altura = |x: f32| 176.0 + 18.0 * (1.0 - ((x - FOCO[0]) / 116.0).powi(2));
    let mut pontos = Vec::new();
    for i in 0..6 {
        let de = 345.0 + i as f32 * 230.0 / 6.0;
        let ate = de + 230.0 / 6.0;
        let meio = (de + ate) / 2.0;
        pontos.extend(curva(&[
            [de, altura(de)],
            [meio, altura(meio) + 15.0],
            [ate, altura(ate)],
        ]));
    }
    pontos
}

impl Filme {
    /// Uma forma nova: a tecla da ferramenta, o arrasto de um canto ao outro e a cor no painel.
    fn forma(&mut self, tecla: egui::Key, [x0, y0, x1, y1]: [f32; 4], cor: &str) {
        self.tecla(NENHUM, tecla);
        let de = self.no_desenho([x0, y0]);
        self.mover(de, 3);
        let ate = self.no_desenho([x1, y1]);
        self.arrastar(ate, 3);
        // A coluna de estilo aparece no quadro seguinte ao da seleção.
        self.parar(1);
        self.toque(cor);
    }
}

#[test]
#[ignore = "README: vídeo da segunda ilustração; precisa de RUSTIDIAN_PRINTS_DIR"]
fn videos_readme_arte2() {
    const ARQUIVO: &str = "Balões sobre as nuvens.excalidraw.md";
    let desenho = papel_em_branco("#f7f4ee");
    let fundo_do_quadro = fundo_da_arte2();
    let cofre = [(ARQUIVO, desenho.as_str()), ("Home.md", "# Início\n")];
    let mut filme = Filme::novo("arte2", &cofre, Palette::Teal, false);
    filme.session.app_mut().show_left = false;
    abrir_o_desenho(&mut filme.session, ARQUIVO);
    filme.enquadrar([0.0, 0.0, LARGURA_2, ALTURA_2]);
    filme.mouse = egui::pos2(640.0, 420.0);
    filme.parar(4);
    filme.pintar_o_fundo(&fundo_do_quadro);
    filme.parar(2);

    // O balão grande: três elipses da mesma altura, uma dentro da outra, viram cinco gomos.
    filme.toque("Elipse");
    let de = filme.no_desenho([344.0, 58.0]);
    filme.mover(de, 3);
    let ate = filme.no_desenho([576.0, 320.0]);
    filme.arrastar(ate, 5);
    filme.parar(2);
    filme.toque("Fundo #ffc9c9");
    filme.forma(egui::Key::O, [381.0, 58.0, 539.0, 320.0], "Fundo #ffec99");
    filme.forma(egui::Key::O, [425.0, 58.0, 495.0, 320.0], "Fundo #eebefa");

    // O cesto.
    filme.forma(egui::Key::R, [434.0, 372.0, 486.0, 410.0], "Fundo #ffec99");

    // A lápis: as cordas num traço só, a guirlanda e a trama do cesto.
    filme.tecla(NENHUM, egui::Key::P);
    let cordas = reta(&[
        [390.0, 293.0],
        [438.0, 372.0],
        [452.0, 320.0],
        [468.0, 320.0],
        [482.0, 372.0],
        [530.0, 293.0],
    ]);
    filme.riscar(&cordas, 2, 9);
    filme.riscar(&guirlanda(), 2, 11);
    let trama = reta(&[
        [438.0, 380.0],
        [445.0, 402.0],
        [452.0, 380.0],
        [460.0, 402.0],
        [468.0, 380.0],
        [475.0, 402.0],
        [482.0, 380.0],
    ]);
    filme.riscar(&trama, 2, 6);
    // A chama, um losango amarelo entre as cordas.
    filme.forma(egui::Key::D, [450.0, 324.0, 470.0, 356.0], "Fundo #ffec99");

    // O balão menor: uma elipse lilás, o gomo e o cesto a lápis.
    filme.forma(egui::Key::O, [120.0, 180.0, 212.0, 292.0], "Fundo #d0bfff");
    filme.tecla(NENHUM, egui::Key::P);
    let gomo = curva(&[
        [166.0, 180.0],
        [149.0, 206.0],
        [147.0, 252.0],
        [166.0, 292.0],
        [185.0, 252.0],
        [183.0, 206.0],
        [166.0, 180.0],
    ]);
    filme.riscar(&gomo, 2, 5);
    let cesto = reta(&[
        [131.0, 269.0],
        [157.0, 322.0],
        [157.0, 339.0],
        [175.0, 339.0],
        [175.0, 322.0],
        [157.0, 322.0],
        [175.0, 322.0],
        [201.0, 269.0],
    ]);
    filme.riscar(&cesto, 2, 6);

    // O laço cerca os dois balões e troca a cor do traço de todos de uma vez.
    filme.tecla(NENHUM, egui::Key::Q);
    let laco = curva(&[
        [98.0, 168.0],
        [140.0, 170.0],
        [176.0, 171.0],
        [208.0, 152.0],
        [262.0, 156.0],
        [318.0, 96.0],
        [400.0, 40.0],
        [530.0, 42.0],
        [586.0, 132.0],
        [583.0, 190.0],
        [576.0, 280.0],
        [520.0, 430.0],
        [404.0, 428.0],
        [330.0, 310.0],
        [236.0, 352.0],
        [116.0, 354.0],
        [92.0, 260.0],
        [98.0, 171.0],
    ]);
    filme.riscar(&laco, 2, 9);
    filme.parar(2);
    filme.toque("Traço #c2255c");
    filme.tecla(NENHUM, egui::Key::Escape);

    // Dois pássaros e a assinatura, na nuvem da frente. O Escape tira o foco do desenho, então
    // o lápis volta pelo botão da barra, não pela tecla.
    filme.toque("Lápis");
    for ([x, y], t) in [([622.0, 116.0], 1.2_f32), ([664.0, 92.0], 0.8)] {
        let asas = [
            [-18.0, 1.0],
            [-11.0, -7.0],
            [-4.0, -5.0],
            [0.0, 2.0],
            [4.0, -6.0],
            [11.0, -9.0],
            [19.0, -2.0],
        ]
        .map(|p: Pt| [x + p[0] * t, y + p[1] * t]);
        filme.riscar(&curva(&asas), 2, 3);
    }
    // A mesma letra da primeira arte, noutro lugar do papel.
    let [letras, resto @ ..] = assinatura_da_arte().map(|traco| {
        traco
            .into_iter()
            .map(|[x, y]| [x - 76.0, y - 66.0])
            .collect::<Vec<Pt>>()
    });
    filme.riscar(&letras, 3, 19);
    for traco in resto {
        filme.riscar(&traco, 1, 1);
    }
    filme.tirar_mouse();
    filme.parar(6);

    // O que o vídeo mostra está no arquivo.
    let do_fundo = filme.conferir_fundo(&fundo_do_quadro);
    let cena = filme.cena_gravada();
    let novos: Vec<_> = cena.vivos().skip(do_fundo).collect();
    let com = |tipo: &str, traco: &str, fundo: &str| {
        novos
            .iter()
            .filter(|e| {
                e.bruto["type"] == tipo
                    && e.bruto["strokeColor"] == traco
                    && e.bruto["backgroundColor"] == fundo
            })
            .count()
    };
    for fundo in ["#ffc9c9", "#ffec99", "#eebefa", "#d0bfff"] {
        assert_eq!(com("ellipse", "#c2255c", fundo), 1, "o gomo {fundo}");
    }
    assert_eq!(com("rectangle", "#c2255c", "#ffec99"), 1, "o cesto");
    assert_eq!(com("diamond", "#c2255c", "#ffec99"), 1, "a chama");
    assert_eq!(
        com("freedraw", "#c2255c", "transparent"),
        5,
        "cordas, guirlanda, trama e o balão menor"
    );
    assert_eq!(
        com("freedraw", "#1e1e1e", "transparent"),
        6,
        "pássaros e assinatura"
    );
    assert_eq!(novos.len(), 17, "nada além do que se desenhou");

    // A obra pronta, parada, no dobro da resolução e centrada.
    let pronta = filme.session.active_text();
    let mut session = abrir_para_filmar(&[(ARQUIVO, pronta.as_str())], Palette::Teal, false, 2.0);
    session.app_mut().show_left = false;
    abrir_o_desenho(&mut session, ARQUIVO);
    session.click_label("Ajustar");
    session.harness.remove_cursor();
    session.settle();
    // Duas renderizações: a primeira põe no atlas as letras que acabaram de aparecer.
    let _ = session.harness.render();
    session.settle();
    session
        .harness
        .render()
        .expect("renderização com wgpu")
        .save(filme.dir.join("foto.png"))
        .expect("gravar a foto da arte");
    filme.fim_ate(MAXIMO_DA_ARTE);
}

/// Abre o `.excalidraw.md` e espera o desenho aparecer.
fn abrir_o_desenho(session: &mut Session, arquivo: &str) {
    session.app_mut().open_note(Path::new(arquivo));
    session.wait_for(|app| {
        app.tabs
            .get(app.active)
            .and_then(|tab| app.desenhos.estado(tab.id()))
            // A área só é medida com o desenho carregado; pode não ter nada nele.
            .is_some_and(|estado| estado.area().width() > 0.0 && estado.erro().is_none())
    });
    session.settle();
}

#[test]
fn os_pedacos_nunca_tem_um_caractere_so() {
    for texto in [
        "ab",
        "abc",
        "abcd",
        "abcde",
        "**pão quente**. Ver [[Mala]].",
    ] {
        let pedacos = pedacos(texto);
        assert_eq!(pedacos.concat(), texto);
        assert!(
            pedacos.iter().all(|p| p.chars().count() >= 2),
            "{pedacos:?}"
        );
    }
}
