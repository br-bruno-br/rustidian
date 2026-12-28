//! Quadros dos vídeos curtos do README, gravados sem tela no CI (`.github/workflows/prints.yml`).
//! Cada teste é uma cena: o app roda no harness, com teclado e mouse injetados, e cada passo vira
//! um quadro em `<pasta>/quadros/<cena>/0001.ppm`. O `scripts/readme/videos.py` monta o MP4 e o
//! GIF com o ffmpeg (só no runner).
//!
//! Para uma cena nova (a do desenho sendo editado entra quando a edição estiver na main) basta um
//! teste novo com `Filme::novo("desenho", ...)` e o nome dela em `CENAS` do `videos.py`.
//!
//! Uso: `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian videos_readme -- --ignored
//! --test-threads=1`

use super::prints_readme::{
    ROTEIRO, SERRA, cofre_da_loja, cofre_do_grafo, expandir, pasta, vestir,
};
use super::*;
use crate::theme::palette::Palette;

const FPS: f32 = 12.0;
/// Doze segundos, o teto de cada vídeo.
const MAXIMO: usize = 144;
const NENHUM: egui::Modifiers = egui::Modifiers::NONE;

struct Filme {
    session: Session,
    dir: PathBuf,
    quadros: usize,
    mouse: egui::Pos2,
    /// (primeiro quadro, legenda), para o montador escrever por cima.
    legendas: Vec<(usize, String)>,
}

impl Filme {
    /// Abre o app num cofre `Caderno/` com estes arquivos, do tamanho do vídeo.
    fn novo(cena: &str, arquivos: &[(&str, &str)], paleta: Palette, escuro: bool) -> Self {
        isolate_user_state();
        let folder = tempfile::tempdir().expect("cofre temporário");
        let root = folder.path().join("Caderno");
        std::fs::create_dir_all(&root).expect("pasta do cofre");
        for (nome, texto) in arquivos {
            let caminho = root.join(nome);
            std::fs::create_dir_all(caminho.parent().expect("pasta da nota"))
                .expect("pasta da nota");
            std::fs::write(caminho, texto).expect("arquivo do cofre");
        }
        let harness = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_pixels_per_point(1.0)
            .with_step_dt(1.0 / FPS)
            .with_render_cursor(true)
            .allow_missing_glyphs()
            .with_accessibility_check(false)
            .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
        let mut session = Session { folder, harness };
        session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
        vestir(&mut session, paleta, escuro);
        let dir = pasta().join("quadros").join(cena);
        std::fs::create_dir_all(&dir).expect("pasta dos quadros");
        Self {
            session,
            dir,
            quadros: 0,
            mouse: egui::pos2(640.0, 420.0),
            legendas: Vec::new(),
        }
    }

    /// Guarda o que está na tela como o próximo quadro. PPM, porque o PNG num build de teste
    /// (sem otimização) custaria mais que o próprio desenho.
    fn foto(&mut self) {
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
        eprintln!("cena {}: {} quadros", self.dir.display(), self.quadros);
        assert!(
            self.quadros <= MAXIMO,
            "a cena passou de 12 s: {} quadros",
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
