//! UX v1: as telas da revisão de interface (dois tamanhos, dois temas), o roteiro fixo das
//! tarefas de uso (com a contagem de teclas, cliques e telas) e as medições de desempenho.
//! Tudo roda no harness do `egui_kittest`, sem janela e sem mexer no mouse ou teclado reais.
//!
//! Nada disto roda no `cargo test` comum (`#[ignore]`). Uso:
//! - telas: `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian ux_telas -- --ignored`
//! - tarefas: `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian ux_tarefas -- --ignored`
//! - desempenho (em release): `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --release --bin rustidian
//!   ux_medir -- --ignored --test-threads=1`
//!
//! `RUSTIDIAN_UX_TELAS=nota-edicao,corretor` limita as telas; `RUSTIDIAN_UX_TAMANHOS=1280x800`
//! limita os tamanhos.

use super::*;
use egui_kittest::kittest::Queryable;
use rustidian::historico_fundo::Origem;
use std::fmt::Write as _;
use std::sync::OnceLock;
use std::time::SystemTime;

const ALT: egui::Modifiers = egui::Modifiers::ALT;
const SHIFT: egui::Modifiers = egui::Modifiers::SHIFT;
const NONE: egui::Modifiers = egui::Modifiers::NONE;

pub(super) const PLANO: &str = "# Plano da vitrine

A vitrine nova entra no ar na sexta. Este é o roteiro, com prazos, responsáveis e o que ainda falta conferir antes de publicar.

## Prazos
- Layout da página: **segunda**
- Fotos dos produtos: quarta
- Publicar: *sexta*

## Tarefas
- [x] Escolher as cores
- [ ] Revisar os textos com a [[Reunião de segunda]]
- [ ] Conferir os preços da [[Tabela de preços]]

## Preços
| Produto | Preço | Estoque |
| --- | ---: | ---: |
| Camiseta | 49,90 | 120 |
| Caneca | 29,90 | 80 |
| Caderno | 24,90 | 45 |

## Código do banner
```js
const banner = document.querySelector(\"#banner\");
banner.textContent = \"Vitrine nova!\";
```

> Lembrete: o texto final passa pela Maria antes de publicar.

## Notas soltas
As fotos ficam na pasta compartilhada. Quem tirar fotos novas avisa no grupo, para ninguém refazer o mesmo trabalho.

O fornecedor das caixas prometeu entregar na quinta de manhã. Se atrasar, a vitrine sai sem as caixas e elas entram na semana seguinte.

## Depois do lançamento
1. Medir as visitas da primeira semana
2. Ouvir o que os clientes disseram
3. Decidir a próxima vitrine
";

const REUNIAO: &str = "# Reunião de segunda\n\nFalamos sobre o Plano da vitrine e definimos o prazo.\nA Maria vai revisar o texto até sexta.\n\n- Pauta fechada\n- Próxima reunião na quarta\n";
const PRECOS: &str = "# Tabela de preços\n\nCamiseta 49,90; caneca 29,90; caderno 24,90.\nVer o [[Plano da vitrine]].\n";
const DIARIO: &str = "# Diário\n\nHoje avancei no plano da vitrine com o fornecedor.\nTambém revisei a [[Tabela de preços]].\n";
const RECEITA: &str = "# Receita de bolo\n\nO caxorro correu pelo jardin e comeu o bolo da vizinha.\n\nMisture a farinha com os ovos e leve ao forno por quarenta minutos. Depois, deixe esfriar e sirva com cafe.\n";
const VITRINES: &str =
    "vitrine nova, vitrine antiga e vitrine de natal\n\nCada vitrine tem o seu prazo.\n";
const IDEIAS: &str = "# Ideias antigas\n\nUma vitrine só de cadernos.\n";

fn cofre() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Plano da vitrine.md", PLANO),
        ("Reunião de segunda.md", REUNIAO),
        ("Tabela de preços.md", PRECOS),
        ("Diário.md", DIARIO),
        ("Receita de bolo.md", RECEITA),
        ("Vitrines.md", VITRINES),
        ("Arquivo/Ideias antigas.md", IDEIAS),
    ]
}

// ------------------------------------------------------------------------------ ajudantes

/// De onde vem o dicionário pt-BR (lido antes de o estado do usuário ser isolado).
fn dicionario() -> Option<PathBuf> {
    static DICT: OnceLock<Option<PathBuf>> = OnceLock::new();
    DICT.get_or_init(|| {
        std::env::var_os("RUSTIDIAN_DICT_DIR")
            .map(PathBuf::from)
            .or_else(rustidian::spell::dictionary_dir)
    })
    .clone()
}

fn pasta(sub: &str) -> PathBuf {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    )
    .join(sub);
    std::fs::create_dir_all(&dir).expect("pasta dos prints");
    dir
}

fn tamanhos() -> Vec<egui::Vec2> {
    let todos = [egui::vec2(1280.0, 800.0), egui::vec2(1920.0, 1080.0)];
    match std::env::var("RUSTIDIAN_UX_TAMANHOS") {
        Ok(lista) => todos
            .into_iter()
            .filter(|size| lista.contains(&format!("{}x{}", size.x, size.y)))
            .collect(),
        Err(_) => todos.to_vec(),
    }
}

fn rotulo(size: egui::Vec2, dark: bool) -> String {
    format!(
        "{}x{}-{}",
        size.x,
        size.y,
        if dark { "escuro" } else { "claro" }
    )
}

/// Monta o cofre na pasta temporária (subpastas incluídas) e abre o app nele.
fn abrir_pasta(folder: tempfile::TempDir, nome: &str, size: egui::Vec2, dark: bool) -> Session {
    let dictionary = dicionario();
    isolate_user_state();
    if let (Some(from), Some(to)) = (dictionary, rustidian::spell::dictionary_dir()) {
        std::fs::create_dir_all(&to).expect("pasta do dicionário isolada");
        for name in ["pt_BR.aff", "pt_BR.dic"] {
            if !to.join(name).exists() {
                let _ = std::fs::copy(from.join(name), to.join(name));
            }
        }
    }
    let root = folder.path().join(nome);
    let harness = Harness::builder()
        .with_size(size)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
    let mut session = Session { folder, harness };
    session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
    tema(&mut session, dark);
    session
}

/// O nome da pasta do cofre nas capturas (o explorador e o título da janela mostram).
const COFRE: &str = "Meu cofre";

/// Um arquivo dentro do cofre aberto.
fn no_cofre(session: &Session, nome: &str) -> PathBuf {
    session
        .app()
        .vault
        .as_ref()
        .expect("cofre aberto")
        .root
        .join(nome)
}

fn escrever(folder: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = folder.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("pasta da nota");
        }
        std::fs::write(path, text).expect("nota");
    }
}

fn abrir(files: &[(&str, &str)], size: egui::Vec2, dark: bool) -> Session {
    dicionario();
    let folder = tempfile::tempdir().expect("cofre temporário");
    escrever(&folder.path().join(COFRE), files);
    abrir_pasta(folder, COFRE, size, dark)
}

/// Põe o app no tema pedido como a escolha "Claro"/"Escuro" das configurações faria: a
/// preferência guardada e a cor da tela andam juntas (o harness começa no escuro, seja qual for
/// a preferência).
fn tema(session: &mut Session, dark: bool) {
    let ctx = session.app().ctx.clone();
    let appearance = crate::theme::Appearance::from_dark(dark);
    session.app_mut().appearance = appearance;
    crate::theme::apply_appearance(&ctx, appearance);
    session.app_mut().dark = dark;
    session.settle();
    assert_eq!(session.app().dark, dark, "o tema pedido");
}

fn gravar(session: &mut Session, arquivo: &Path) {
    session.settle();
    // Duas renderizações: a primeira põe no atlas as letras que acabaram de aparecer.
    let _ = session.harness.render();
    session.settle();
    let image = session.harness.render().expect("renderização com wgpu");
    image.save(arquivo).expect("gravar o PNG");
    eprintln!("gravado: {}", arquivo.display());
}

fn esperar(session: &mut Session, quadros: usize) {
    for _ in 0..quadros {
        session.harness.step();
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn clique_em(session: &mut Session, pos: egui::Pos2, button: egui::PointerButton) {
    session.harness.event(egui::Event::PointerMoved(pos));
    session.harness.step();
    for pressed in [true, false] {
        session.harness.event(egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: NONE,
        });
        session.harness.step();
    }
    session.settle();
}

/// O retângulo na tela de uma palavra sublinhada pelo corretor.
fn palavra_sublinhada(session: &mut Session, palavra: &str) -> egui::Rect {
    for _ in 0..600 {
        session.harness.step();
        let app = session.app();
        if let Some(tab) = app.tabs.get(app.active)
            && let Some((_, rect)) = app
                .editor
                .spell_rects()
                .iter()
                .find(|(bytes, _)| tab.document.text.get(bytes.clone()) == Some(palavra))
        {
            return *rect;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("o corretor não sublinhou {palavra}");
}

fn versoes(session: &Session, path: &str) -> usize {
    session
        .app()
        .historico
        .as_ref()
        .and_then(|historico| historico.leitor().versoes(Path::new(path)).ok())
        .map_or(0, |list| list.len())
}

fn esperar_versoes(session: &mut Session, path: &str, quantas: usize) {
    for _ in 0..1000 {
        session.harness.step();
        if versoes(session, path) >= quantas {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("o histórico de {path} não chegou a {quantas} versões");
}

const PLANO_V1: &str = "# Plano da vitrine\n\nPrimeira ideia: uma vitrine só de camisetas.\n";
const PLANO_V2: &str = "# Plano da vitrine\n\nPrimeira ideia: uma vitrine só de camisetas.\n\n## Prazos\n- Publicar: sexta\n";

/// Duas versões antigas do plano no histórico, de dias atrás, antes de a nota abrir.
fn semear_historico(session: &mut Session) {
    session.wait_for(|app| app.historico.is_some());
    let agora = SystemTime::now();
    let historico = session.app().historico.as_ref().unwrap();
    let nota = Path::new("Plano da vitrine.md");
    for (texto, origem, segundos) in [
        (PLANO_V1, Origem::Editor, 3 * 86_400),
        (PLANO_V2, Origem::Externa, 26 * 3_600),
        (PLANO, Origem::Editor, 2 * 3_600),
    ] {
        historico.gravar_em(nota, texto, origem, agora - Duration::from_secs(segundos));
    }
    esperar_versoes(session, "Plano da vitrine.md", 3);
}

// ------------------------------------------------------------------------------ telas

type Tela = fn(egui::Vec2, bool, &Path);

const TELAS: [(&str, Tela); 14] = [
    ("inicio", tela_inicio),
    ("nota-edicao", tela_nota_edicao),
    ("nota-leitura", tela_nota_leitura),
    ("busca", tela_busca),
    ("paleta", tela_paleta),
    ("backlinks", tela_backlinks),
    ("corretor", tela_corretor),
    ("dividida", tela_dividida),
    ("historico", tela_historico),
    ("configuracoes", tela_configuracoes),
    ("configuracoes-fim", tela_configuracoes_fim),
    ("multicursor", tela_multicursor),
    ("barra-formatacao", tela_barra_formatacao),
    ("erro", tela_erro),
];

/// Grava `telas/<tela>-<largura>x<altura>-<claro|escuro>.png` para cada tela, tamanho e tema.
#[test]
#[ignore = "UX: gera as capturas das telas; precisa de RUSTIDIAN_PRINTS_DIR"]
fn ux_telas() {
    let dir = pasta("telas");
    let filtro = std::env::var("RUSTIDIAN_UX_TELAS").ok();
    for (nome, tela) in TELAS {
        if filtro
            .as_ref()
            .is_some_and(|lista| !lista.split(',').any(|item| item == nome))
        {
            continue;
        }
        for size in tamanhos() {
            for dark in [false, true] {
                let arquivo = dir.join(format!("{nome}-{}.png", rotulo(size, dark)));
                tela(size, dark, &arquivo);
            }
        }
    }
}

/// Primeira abertura, sem cofre escolhido: o app abre o cofre de demonstração que vem junto.
fn tela_inicio(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let folder = tempfile::tempdir().expect("cofre temporário");
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo-vault");
    let destino = folder.path().join("demo-vault");
    std::fs::create_dir_all(&destino).unwrap();
    copiar_pasta(&demo, &destino);
    let mut session = abrir_pasta(folder, "demo-vault", size, dark);
    session.wait_for(|app| app.editor.spelling.active());
    esperar(&mut session, 20);
    gravar(&mut session, arquivo);
}

fn copiar_pasta(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).expect("pasta de origem") {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            std::fs::create_dir_all(&target).unwrap();
            copiar_pasta(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn nota_aberta(size: egui::Vec2, dark: bool) -> Session {
    let mut session = abrir(&cofre(), size, dark);
    session.open_note("Plano da vitrine");
    session.wait_for(|app| app.editor.spelling.active());
    esperar(&mut session, 10);
    session
}

fn tela_nota_edicao(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = nota_aberta(size, dark);
    gravar(&mut session, arquivo);
}

fn tela_nota_leitura(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = nota_aberta(size, dark);
    session.command("Reading view");
    esperar(&mut session, 10);
    gravar(&mut session, arquivo);
}

fn com_busca(size: egui::Vec2, dark: bool) -> Session {
    let mut session = nota_aberta(size, dark);
    session.key(CTRL | SHIFT, egui::Key::F);
    session.type_text("vitrine");
    esperar(&mut session, 10);
    session
}

fn tela_busca(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = com_busca(size, dark);
    gravar(&mut session, arquivo);
}

fn tela_paleta(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = com_busca(size, dark);
    session.key(CTRL, egui::Key::P);
    esperar(&mut session, 5);
    gravar(&mut session, arquivo);
}

fn tela_backlinks(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = nota_aberta(size, dark);
    session.app_mut().show_right = true;
    session.app_mut().right_tab = 1;
    session.app_mut().unlinked_open = true;
    esperar(&mut session, 10);
    gravar(&mut session, arquivo);
}

fn corretor_aberto(size: egui::Vec2, dark: bool) -> Session {
    let mut session = abrir(&cofre(), size, dark);
    session.open_note("Receita de bolo");
    session.wait_for(|app| app.editor.spelling.active());
    let rect = palavra_sublinhada(&mut session, "caxorro");
    clique_em(&mut session, rect.center(), egui::PointerButton::Secondary);
    session
}

fn tela_corretor(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = corretor_aberto(size, dark);
    gravar(&mut session, arquivo);
}

fn tela_dividida(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = nota_aberta(size, dark);
    session.app_mut().open_note_in_other_pane(
        Path::new("Reunião de segunda.md"),
        rustidian::panes::Orientation::Side,
    );
    session.settle();
    session.app_mut().focus_pane(0);
    esperar(&mut session, 10);
    gravar(&mut session, arquivo);
}

fn tela_historico(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = abrir(&cofre(), size, dark);
    semear_historico(&mut session);
    session.open_note("Plano da vitrine");
    session.command("File recovery: Open local history");
    session.wait_for(|app| app.recovery_manager.active());
    esperar(&mut session, 30);
    session.wait_for(|app| !app.recovery_manager.ocupado());
    // A versão que mudou fora do app, com a diferença por palavra.
    session
        .harness
        .get_by_label_contains("mudou fora do app")
        .click();
    esperar(&mut session, 30);
    session.wait_for(|app| !app.recovery_manager.ocupado());
    gravar(&mut session, arquivo);
}

fn configuracoes(size: egui::Vec2, dark: bool) -> Session {
    let mut session = nota_aberta(size, dark);
    session.command("Open settings");
    esperar(&mut session, 10);
    session
}

fn tela_configuracoes(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = configuracoes(size, dark);
    gravar(&mut session, arquivo);
}

fn tela_configuracoes_fim(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = configuracoes(size, dark);
    let centro = egui::pos2(size.x * 0.55, size.y * 0.55);
    session.harness.event(egui::Event::PointerMoved(centro));
    for _ in 0..60 {
        session.harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -400.0),
            modifiers: NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        });
        session.harness.step();
    }
    esperar(&mut session, 20);
    gravar(&mut session, arquivo);
}

fn tela_multicursor(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = abrir(&cofre(), size, dark);
    session.open_note("Vitrines");
    session.settle();
    session.key(CTRL, egui::Key::Home);
    for _ in 0..3 {
        session.key(CTRL, egui::Key::D);
    }
    assert_eq!(
        session.app().editor.multi_cursor_count(),
        3,
        "três cursores"
    );
    esperar(&mut session, 5);
    gravar(&mut session, arquivo);
}

/// Um trecho do plano marcado pelo teclado: a barra de formatação aparece acima dele.
fn barra_aberta(size: egui::Vec2, dark: bool) -> Session {
    let mut session = nota_aberta(size, dark);
    // "A vitrine nova entra no ar na sexta.": marca "vitrine nova" (linha 2 da nota).
    session.select_chars(2, 2, 12);
    assert!(
        session.bar_visible(),
        "a barra aparece com o trecho marcado"
    );
    esperar(&mut session, 5);
    session
}

fn tela_barra_formatacao(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = barra_aberta(size, dark);
    gravar(&mut session, arquivo);
}

/// A barra com o menu "Transformar em" aberto.
fn tela_barra_transformar(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = barra_aberta(size, dark);
    session.click_bar("turn-into");
    esperar(&mut session, 5);
    gravar(&mut session, arquivo);
}

/// A barra com o menu "Cor" aberto.
fn tela_barra_cor(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = barra_aberta(size, dark);
    session.click_bar("color");
    esperar(&mut session, 5);
    gravar(&mut session, arquivo);
}

/// Só as capturas da barra de formatação (claro e escuro, 1280x800), bem mais rápido que as 14
/// telas: `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian ux_barra -- --ignored`
/// grava em `<pasta>/barra/`.
#[test]
#[ignore = "UX: gera as capturas da barra de formatação; precisa de RUSTIDIAN_PRINTS_DIR"]
fn ux_barra() {
    let dir = pasta("barra");
    let size = egui::vec2(1280.0, 800.0);
    for dark in [false, true] {
        for (nome, tela) in [
            ("barra-formatacao", tela_barra_formatacao as Tela),
            ("barra-formatacao-transformar", tela_barra_transformar),
            ("barra-formatacao-cor", tela_barra_cor),
        ] {
            let arquivo = dir.join(format!("{nome}-{}.png", rotulo(size, dark)));
            tela(size, dark, &arquivo);
        }
    }
}

/// Somente leitura no arquivo: o salvar falha e o aviso aparece.
fn somente_leitura(path: &Path, sim: bool) {
    let mut permissions = std::fs::metadata(path).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(sim);
    std::fs::set_permissions(path, permissions).unwrap();
}

fn tela_erro(size: egui::Vec2, dark: bool, arquivo: &Path) {
    let mut session = nota_aberta(size, dark);
    let path = no_cofre(&session, "Plano da vitrine.md");
    somente_leitura(&path, true);
    session.key(CTRL, egui::Key::End);
    session.type_text(" Mais uma linha.");
    session.key(CTRL, egui::Key::S);
    esperar(&mut session, 20);
    gravar(&mut session, arquivo);
    somente_leitura(&path, false);
}

// ------------------------------------------------------------------------------ tarefas

/// Uma tarefa do roteiro: conta o que o usuário faz e grava um quadro a cada passo.
struct Roteiro {
    session: Session,
    dir: PathBuf,
    passo: usize,
    teclas: usize,
    caracteres: usize,
    cliques: usize,
    quadros: Vec<String>,
}

impl Roteiro {
    fn novo(session: Session, nome: &str) -> Self {
        let dir = pasta(&format!("tarefas/{nome}"));
        Self {
            session,
            dir,
            passo: 0,
            teclas: 0,
            caracteres: 0,
            cliques: 0,
            quadros: Vec::new(),
        }
    }

    /// Uma combinação conta uma tecla por tecla apertada (Ctrl+Shift+F são três).
    fn tecla(&mut self, modifiers: egui::Modifiers, key: egui::Key) {
        self.teclas += 1
            + usize::from(modifiers.ctrl || modifiers.command)
            + usize::from(modifiers.shift)
            + usize::from(modifiers.alt);
        self.session.key(modifiers, key);
    }

    fn digitar(&mut self, texto: &str) {
        self.caracteres += texto.chars().count();
        for c in texto.chars() {
            self.session.harness.event(egui::Event::Text(c.to_string()));
            self.session.harness.step();
        }
        self.session.settle();
    }

    fn clicar(&mut self, rotulo: &str) {
        self.cliques += 1;
        self.session.harness.get_by_label(rotulo).click();
        esperar(&mut self.session, 10);
    }

    fn clicar_contendo(&mut self, rotulo: &str) {
        self.cliques += 1;
        self.session.harness.get_by_label_contains(rotulo).click();
        esperar(&mut self.session, 10);
    }

    fn clicar_em(&mut self, pos: egui::Pos2, button: egui::PointerButton) {
        self.cliques += 1;
        clique_em(&mut self.session, pos, button);
    }

    fn quadro(&mut self, descricao: &str) {
        self.passo += 1;
        let nome = format!("{:02}-{descricao}.png", self.passo);
        gravar(&mut self.session, &self.dir.join(&nome));
        self.quadros.push(nome);
    }

    fn resumo(&self, tarefa: &str, conferido: &str) -> String {
        format!(
            "| {tarefa} | {} | {} | {} | {} | {conferido} |\n",
            self.teclas,
            self.caracteres,
            self.cliques,
            self.quadros.len().saturating_sub(2),
        )
    }
}

/// As seis tarefas da seção 6, em 1280x800, tema claro. Grava os quadros em
/// `tarefas/<n>-<tarefa>/` e a contagem em `tarefas/contagem.md`.
#[test]
#[ignore = "UX: roteiro das tarefas de uso; precisa de RUSTIDIAN_PRINTS_DIR"]
fn ux_tarefas() {
    let size = egui::vec2(1280.0, 800.0);
    let mut tabela = String::from(
        "| Tarefa | Teclas | Caracteres digitados | Cliques | Telas intermediárias | Conferido |\n| --- | ---: | ---: | ---: | ---: | --- |\n",
    );
    tabela += &tarefa_criar_nota(size);
    tabela += &tarefa_link(size);
    tabela += &tarefa_busca_outro_painel(size);
    tabela += &tarefa_corretor(size);
    tabela += &tarefa_desfazer_e_historico(size);
    tabela += &tarefa_tema(size);
    let arquivo = pasta("tarefas").join("contagem.md");
    std::fs::write(&arquivo, &tabela).unwrap();
    eprintln!("{tabela}");
}

fn tarefa_criar_nota(size: egui::Vec2) -> String {
    let mut r = Roteiro::novo(abrir(&cofre(), size, false), "1-criar-nota");
    r.quadro("inicio");
    r.tecla(CTRL, egui::Key::N);
    r.quadro("nota-nova");
    r.digitar("Compras da semana");
    r.tecla(NONE, egui::Key::Enter);
    r.quadro("titulo");
    r.digitar("- pão");
    r.tecla(NONE, egui::Key::Enter);
    r.digitar("leite");
    r.tecla(NONE, egui::Key::Enter);
    r.digitar("café");
    esperar(&mut r.session, 80);
    r.quadro("fim");
    let app = r.session.app();
    let tab = &app.tabs[app.active];
    let conferido = format!(
        "arquivo `{}`, texto {:?}",
        tab.document.path.display(),
        tab.document.text
    );
    r.resumo("Criar nota com título e três itens", &conferido)
}

fn tarefa_link(size: egui::Vec2) -> String {
    let mut files = cofre();
    files.push((
        "Compras da semana.md",
        "# Compras da semana\n\n- pão\n- leite\n- café\n",
    ));
    let mut r = Roteiro::novo(abrir(&files, size, false), "2-link");
    r.quadro("inicio");
    r.tecla(CTRL, egui::Key::O);
    r.digitar("Compras");
    r.quadro("abrir-rapido");
    r.tecla(NONE, egui::Key::Enter);
    r.tecla(CTRL, egui::Key::End);
    r.tecla(NONE, egui::Key::Enter);
    r.digitar("Ver o [[Plano");
    r.quadro("sugestoes-do-link");
    r.tecla(NONE, egui::Key::Tab);
    r.quadro("link-completo");
    // Alt+Enter segue o link na mesma aba (como no Obsidian): Alt+← volta.
    r.tecla(ALT, egui::Key::Enter);
    esperar(&mut r.session, 20);
    r.quadro("fim");
    let app = r.session.app();
    let conferido = format!(
        "aba ativa `{}`; abas {}",
        app.tabs[app.active].document.path.display(),
        app.tabs.len()
    );
    r.resumo("Ligar com [[...]] e seguir o link", &conferido)
}

fn tarefa_busca_outro_painel(size: egui::Vec2) -> String {
    let mut r = Roteiro::novo(abrir(&cofre(), size, false), "3-busca-outro-painel");
    r.session.open_note("Diário");
    r.quadro("inicio");
    r.tecla(CTRL | SHIFT, egui::Key::F);
    r.digitar("preços");
    esperar(&mut r.session, 10);
    r.quadro("resultados");
    // O gesto do link (Ctrl+Alt+clique) no resultado da busca.
    r.cliques += 1;
    r.teclas += 2;
    r.session
        .harness
        .get_all_by_label("Tabela de preços")
        .last()
        .expect("o resultado")
        .click_modifiers(CTRL | ALT);
    esperar(&mut r.session, 20);
    r.quadro("ctrl-alt-clique-no-resultado");
    if r.session.app().panes.len() < 2 {
        // Sem o outro painel: o caminho que sobra é abrir e dividir pela paleta.
        r.tecla(CTRL, egui::Key::P);
        r.digitar("dividir à direita");
        r.quadro("paleta-dividir");
        r.tecla(NONE, egui::Key::Enter);
        esperar(&mut r.session, 20);
    }
    r.quadro("fim");
    let app = r.session.app();
    let conferido = format!(
        "painéis {}; aba ativa `{}`",
        app.panes.len(),
        app.tabs[app.active].document.path.display()
    );
    r.resumo("Achar pela busca e abrir no outro painel", &conferido)
}

fn tarefa_corretor(size: egui::Vec2) -> String {
    let mut r = Roteiro::novo(abrir(&cofre(), size, false), "4-corretor");
    r.quadro("inicio");
    r.tecla(CTRL, egui::Key::O);
    r.digitar("Receita");
    r.tecla(NONE, egui::Key::Enter);
    r.session.wait_for(|app| app.editor.spelling.active());
    let rect = palavra_sublinhada(&mut r.session, "caxorro");
    r.quadro("sublinhada");
    r.clicar_em(rect.center(), egui::PointerButton::Secondary);
    r.quadro("menu");
    r.clicar("cachorro");
    r.quadro("fim");
    let conferido = format!(
        "a nota tem \"cachorro\": {}",
        r.session.active_text().contains("cachorro")
    );
    r.resumo("Corrigir uma palavra pelo corretor", &conferido)
}

fn tarefa_desfazer_e_historico(size: egui::Vec2) -> String {
    let mut session = abrir(&cofre(), size, false);
    semear_historico(&mut session);
    let mut r = Roteiro::novo(session, "5-desfazer-e-historico");
    r.tecla(CTRL, egui::Key::O);
    r.digitar("Plano");
    r.tecla(NONE, egui::Key::Enter);
    r.quadro("inicio");
    r.tecla(CTRL, egui::Key::A);
    r.tecla(NONE, egui::Key::Delete);
    r.quadro("apagou-tudo");
    r.tecla(CTRL, egui::Key::Z);
    r.quadro("desfez");
    let voltou = r.session.active_text() == PLANO;
    r.tecla(CTRL, egui::Key::P);
    r.digitar("histórico");
    r.quadro("paleta-historico");
    r.tecla(NONE, egui::Key::Enter);
    r.session.wait_for(|app| app.recovery_manager.active());
    esperar(&mut r.session, 30);
    r.session.wait_for(|app| !app.recovery_manager.ocupado());
    r.quadro("historico");
    r.clicar_contendo("mudou fora do app");
    r.session.wait_for(|app| !app.recovery_manager.ocupado());
    r.quadro("versao-antiga");
    r.clicar("Restaurar");
    esperar(&mut r.session, 40);
    r.quadro("fim");
    let disco = std::fs::read_to_string(no_cofre(&r.session, "Plano da vitrine.md")).unwrap();
    let conferido = format!(
        "desfazer devolveu o texto: {voltou}; arquivo = versão antiga: {}",
        disco == PLANO_V2
    );
    r.resumo("Desfazer exclusão grande e restaurar versão", &conferido)
}

fn tarefa_tema(size: egui::Vec2) -> String {
    let mut r = Roteiro::novo(nota_aberta(size, false), "6-tema");
    r.quadro("inicio");
    r.tecla(CTRL, egui::Key::P);
    r.digitar("tema");
    r.quadro("paleta-tema");
    r.tecla(NONE, egui::Key::Enter);
    esperar(&mut r.session, 10);
    r.quadro("trocou");
    let trocou = r.session.app().dark;
    r.tecla(CTRL, egui::Key::P);
    r.digitar("tema");
    r.tecla(NONE, egui::Key::Enter);
    esperar(&mut r.session, 10);
    r.quadro("fim");
    let conferido = format!(
        "escuro depois da 1ª: {trocou}; claro no fim: {}",
        !r.session.app().dark
    );
    r.resumo("Trocar o tema e voltar", &conferido)
}

// ------------------------------------------------------------------------------ desempenho

/// Uma nota de 5 mil linhas com títulos, listas, tarefas, links, tabelas e código.
fn nota_de_5000_linhas() -> String {
    let mut text = String::from("# Nota grande\n\n");
    let mut section = 0;
    while text.lines().count() < 5000 {
        section += 1;
        let _ = write!(
            text,
            "## Seção {section}\n\nParágrafo da seção {section}, com **negrito**, *itálico* e um [[Plano da vitrine]].\n\n- item um\n- item dois\n- [ ] tarefa {section}\n\n| A | B |\n| --- | --- |\n| {section} | x |\n\n```rust\nlet valor = {section};\n```\n\n"
        );
    }
    text
}

fn estatisticas(tempos: &mut [f64]) -> (f64, f64, f64) {
    tempos.sort_by(f64::total_cmp);
    let media = tempos.iter().sum::<f64>() / tempos.len() as f64;
    let p95 = tempos[(tempos.len() * 95 / 100).min(tempos.len() - 1)];
    (media, p95, *tempos.last().unwrap())
}

/// Digitar numa nota de 5 mil linhas (três rodadas de 200 letras, no começo da nota, no modo
/// padrão) e abrir um cofre de 10 mil notas (três rodadas, com a foto do índice). O tempo de
/// quadro é o do `update` do app (o mesmo que o `RUSTIDIAN_PERF` mede em `quadro_lento`), sem a
/// pintura na GPU. Grava `desempenho.md` e o `perf.jsonl` do `RUSTIDIAN_PERF`.
#[test]
#[ignore = "UX: medição; rodar em release"]
fn ux_medir() {
    let dir = pasta("desempenho");
    let perf = dir.join("perf.jsonl");
    let _ = std::fs::remove_file(&perf);
    rustidian::perf::enable_at(&perf);
    let mut relatorio = format!(
        "Perfil: {}\n\n",
        if cfg!(debug_assertions) {
            "debug (NÃO vale como medida)"
        } else {
            "release"
        }
    );
    let nota = nota_de_5000_linhas();
    relatorio += &format!(
        "Digitar 200 letras no começo de uma nota de {} linhas ({} bytes), modo padrão, 1280x800:\n\n| Rodada | Média (ms) | p95 (ms) | Pior (ms) | Quadros > 50 ms |\n| --- | ---: | ---: | ---: | ---: |\n",
        nota.lines().count(),
        nota.len()
    );
    for rodada in 1..=3 {
        let files = [("Plano da vitrine.md", PLANO), ("Grande.md", nota.as_str())];
        let mut session = abrir(&files, egui::vec2(1280.0, 800.0), false);
        session.open_note("Grande");
        esperar(&mut session, 30);
        session.key(CTRL, egui::Key::Home);
        session.key(NONE, egui::Key::End);
        esperar(&mut session, 10);
        let mut tempos = Vec::new();
        for (i, c) in "digitando sem pressa numa nota grande "
            .chars()
            .cycle()
            .take(200)
            .enumerate()
        {
            let _ = i;
            session.harness.event(egui::Event::Text(c.to_string()));
            let started = Instant::now();
            session.harness.step();
            tempos.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        let acima = tempos.iter().filter(|t| **t > 50.0).count();
        let (media, p95, pior) = estatisticas(&mut tempos);
        relatorio += &format!("| {rodada} | {media:.2} | {p95:.2} | {pior:.2} | {acima} |\n");
    }

    relatorio += "\nAbrir um cofre de 10 mil notas (a 1ª abertura cria a foto do índice; as rodadas abrem de novo com ela):\n\n| Rodada | Até o cofre aberto (s) |\n| --- | ---: |\n";
    let folder = tempfile::tempdir().expect("cofre grande");
    for i in 0..10_000 {
        let sub = folder.path().join(format!("pasta {}", i / 500));
        if i % 500 == 0 {
            std::fs::create_dir_all(&sub).unwrap();
        }
        std::fs::write(
            sub.join(format!("Nota {i}.md")),
            format!(
                "# Nota {i}\n\nTexto da nota {i} com um [[Nota {}]].\n",
                (i + 1) % 10_000
            ),
        )
        .unwrap();
    }
    let root = folder.path().to_path_buf();
    let abrir_grande = |root: &Path| {
        let root = root.to_path_buf();
        let started = Instant::now();
        let harness = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .allow_missing_glyphs()
            .with_accessibility_check(false)
            .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
        let mut harness = harness;
        for _ in 0..3000 {
            harness.step();
            let app = harness.state();
            if app.vault.is_some() && app.loading.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let elapsed = started.elapsed().as_secs_f64();
        // Deixa o app gravar a foto do índice antes de fechar.
        for _ in 0..50 {
            harness.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        elapsed
    };
    isolate_user_state();
    let primeira = abrir_grande(&root);
    relatorio += &format!("| 1ª (sem foto) | {primeira:.2} |\n");
    for rodada in 1..=3 {
        let tempo = abrir_grande(&root);
        relatorio += &format!("| {rodada} | {tempo:.2} |\n");
    }
    let arquivo = dir.join("desempenho.md");
    std::fs::write(&arquivo, &relatorio).unwrap();
    eprintln!("{relatorio}");
}
