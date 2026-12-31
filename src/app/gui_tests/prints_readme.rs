//! Capturas de tela do README, geradas sem tela no CI (`.github/workflows/prints.yml`). Cada teste
//! monta um cofre inventado em `Caderno/` (assim o nome temporário não aparece) e grava PNGs.
//!
//! Não roda no `cargo test` comum. Uso:
//! `RUSTIDIAN_PRINTS_DIR=<pasta> cargo test --bin rustidian prints_readme -- --ignored
//! --test-threads=1`

use super::*;
use crate::theme::palette::{self, Palette};
use rustidian::historico_fundo::Origem;
use serde_json::{Value, json};
use std::time::SystemTime;

const LARGURA: f32 = 1280.0;
const ALTURA: f32 = 800.0;
const ESCALA: f32 = 2.0;

// ------------------------------------------------------------------------------ andaime

pub(super) fn pasta() -> PathBuf {
    let dir = PathBuf::from(
        std::env::var_os("RUSTIDIAN_PRINTS_DIR").expect("defina RUSTIDIAN_PRINTS_DIR"),
    );
    std::fs::create_dir_all(&dir).expect("pasta dos prints");
    dir
}

/// Abre o app num cofre `Caderno/` com estes arquivos, já vestido com a paleta e o tema.
fn abrir_alto(arquivos: &[(&str, &str)], paleta: Palette, escuro: bool, altura: f32) -> Session {
    abrir_tam(arquivos, paleta, escuro, [LARGURA, altura])
}

pub(super) fn abrir_tam(
    arquivos: &[(&str, &str)],
    paleta: Palette,
    escuro: bool,
    [largura, altura]: [f32; 2],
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
        .with_size(egui::vec2(largura, altura))
        .with_pixels_per_point(ESCALA)
        .with_render_cursor(false)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
    let mut session = Session { folder, harness };
    session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
    vestir(&mut session, paleta, escuro);
    session
}

pub(super) fn abrir(arquivos: &[(&str, &str)], paleta: Palette, escuro: bool) -> Session {
    abrir_alto(arquivos, paleta, escuro, ALTURA)
}

/// Troca a paleta e o tema só em memória: nada vira preferência gravada.
pub(super) fn vestir(session: &mut Session, paleta: Palette, escuro: bool) {
    let ctx = session.app().ctx.clone();
    let aparencia = crate::theme::Appearance::from_dark(escuro);
    let app = session.app_mut();
    app.palette = paleta;
    app.appearance = aparencia;
    app.dark = escuro;
    palette::select(&ctx, paleta);
    crate::theme::apply_appearance(&ctx, aparencia);
    session.settle();
}

fn nota(session: &mut Session, caminho: &str) {
    session.app_mut().open_note(Path::new(caminho));
    session.settle();
}

pub(super) fn leitura(session: &mut Session, caminho: &str) {
    nota(session, caminho);
    session.command("Reading view");
    session.settle();
}

/// Passa quadros até o desenho parar: diagramas, fórmulas e imagens saem de outras threads.
fn assentar(session: &mut Session) {
    let ctx = session.app().ctx.clone();
    for passo in 0..1000 {
        session.harness.step();
        std::thread::sleep(Duration::from_millis(10));
        if passo >= 60
            && !ctx.has_pending_images()
            && !session.has_label("Renderizando")
            && !session.has_label("\\frac")
            && !session.has_label("\\begin")
        {
            return;
        }
    }
    panic!("o desenho não assentou (diagrama, fórmula ou imagem pendente)");
}

pub(super) fn gravar(session: &mut Session, nome: &str) {
    assentar(session);
    // Duas renderizações: a primeira põe no atlas as letras que acabaram de aparecer.
    let _ = session.harness.render();
    assentar(session);
    let imagem = session.harness.render().expect("renderização com wgpu");
    let arquivo = pasta().join(nome);
    imagem.save(&arquivo).expect("gravar o PNG");
    eprintln!("gravado: {}", arquivo.display());
}

/// Abre uma pasta do explorador (elas nascem fechadas).
pub(super) fn expandir(session: &mut Session, nome: &str) {
    if let Some(no) = session.harness.query_all_by_label(nome).next() {
        no.click();
    }
    session.settle();
}

fn modo(escuro: bool) -> &'static str {
    if escuro { "escuro" } else { "claro" }
}

// ------------------------------------------------------------------------------ a loja

const LOJA: &str = "---\nsituação: em andamento\nresponsável: Lia\nprazo: 2027-03-12\n---\n# Loja Maré\n\nPapelaria de bairro que vai abrir uma segunda porta, só com cadernos feitos à mão. O plano junta o [[Catálogo de outono]], a [[Reunião de quarta]] e o [[Orçamento]].\n\n> [!tip] Foco da semana\n> Fechar o fornecedor de papel antes de encomendar as capas.\n\n## Etapas\n\n| Etapa | Quem | Situação |\n| --- | --- | --- |\n| Reforma da vitrine | Lia | feito |\n| Capas de tecido | Ravi | em prova |\n| Página de pedidos | Noa | a fazer |\n\n## Para esta semana\n\n- [x] Medir as prateleiras novas\n- [x] Pedir amostras de papel\n- [ ] Fotografar os doze modelos\n- [ ] Escrever o texto da fachada\n\n## Depois\n\nQuando a porta abrir, ver o [[Papel Aurora]] e a [[Gráfica do Porto]] de novo.\n";

const CATALOGO: &str = "# Catálogo de outono\n\nDoze modelos, três tamanhos. Ver [[Loja Maré]] e [[Papel Aurora]].\n\n- Caderno de viagem\n- Agenda sem datas\n- Bloco de desenho\n";

const REUNIAO: &str = "# Reunião de quarta\n\nPresentes: Lia, Ravi e Noa.\n\n## Decisões\n\n1. A vitrine muda a cada estação.\n2. Pedidos grandes pagam metade na entrada.\n3. O primeiro lote sai com 120 peças.\n\n## Pendências\n\n- [ ] Ravi cota a [[Gráfica do Porto]]\n- [ ] Noa desenha a etiqueta\n";

const ORCAMENTO: &str = "# Orçamento\n\n| Item | Valor |\n| --- | ---: |\n| Papel | 2.400 |\n| Tecido | 980 |\n| Reforma | 5.100 |\n| Etiquetas | 310 |\n\nReserva de dez por cento para imprevistos. Base da [[Loja Maré]].\n";

const PAPEL: &str =
    "# Papel Aurora\n\nPólen 90 g, entrega em nove dias. Pedido mínimo de dez resmas.\n";
const GRAFICA: &str =
    "# Gráfica do Porto\n\nFaz o corte e a serigrafia das capas. Orçamento em até dois dias.\n";

pub(super) fn cofre_da_loja() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Loja Maré.md", LOJA),
        ("Catálogo de outono.md", CATALOGO),
        ("Orçamento.md", ORCAMENTO),
        ("Reuniões/Reunião de quarta.md", REUNIAO),
        ("Fornecedores/Papel Aurora.md", PAPEL),
        ("Fornecedores/Gráfica do Porto.md", GRAFICA),
    ]
}

// ------------------------------------------------------------------------------ capturas

#[test]
#[ignore = "README: visão geral; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_hero() {
    for escuro in [true, false] {
        let mut session = abrir(&cofre_da_loja(), Palette::Teal, escuro);
        nota(&mut session, "Reuniões/Reunião de quarta.md");
        session
            .app_mut()
            .open_note_at(Path::new("Orçamento.md"), true);
        session.settle();
        session
            .app_mut()
            .open_note_at(Path::new("Loja Maré.md"), true);
        session.settle();
        session.command("Reading view");
        session.app_mut().show_right = true;
        session.app_mut().right_tab = 0;
        session.settle();
        expandir(&mut session, "Fornecedores");
        expandir(&mut session, "Reuniões");
        gravar(&mut session, &format!("hero-{}.png", modo(escuro)));
    }
}

const FISICA: &str = r"---
matéria: Física
tema: Oscilações
revisado: 2026-12-20
---
# Movimento harmônico simples

Resumo da aula de quinta. Revisar junto com a [[Lei de Hooke]] antes da prova.

> [!tip] Ideia central
> A força sempre puxa o corpo de volta ao equilíbrio, proporcional ao deslocamento.

$$
x(t) = A \cos(\omega t + \varphi), \qquad T = 2\pi \sqrt{\frac{m}{k}}
$$

```mermaid
flowchart LR
    A[Deslocamento] --> B[Força restauradora]
    B --> C[Aceleração]
    C --> D[Nova posição]
    D --> A
```

| Grandeza | Símbolo | Unidade |
| --- | :---: | --- |
| Amplitude | A | metro |
| Período | T | segundo |
| Frequência angular | ω | radiano por segundo |

- [x] Rever a dedução do período
- [ ] Resolver a lista 4, exercícios 1 a 6

```rust
/// Período de um oscilador massa-mola, em segundos.
fn periodo(massa_kg: f64, constante: f64) -> f64 {
    2.0 * std::f64::consts::PI * (massa_kg / constante).sqrt()
}
```
";

#[test]
#[ignore = "README: a nota completa na Leitura; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_leitura() {
    // Janela mais alta que as outras, para a nota inteira caber numa imagem só.
    let mut session = abrir_alto(
        &[
            ("Movimento harmônico simples.md", FISICA),
            (
                "Lei de Hooke.md",
                "# Lei de Hooke\n\nA força é $F = -kx$.\n",
            ),
        ],
        Palette::Signature,
        true,
        1300.0,
    );
    session.app_mut().document_font_size = 16;
    session.app_mut().show_left = false;
    leitura(&mut session, "Movimento harmônico simples.md");
    gravar(&mut session, "leitura-completa.png");
    std::fs::write(pasta().join("leitura-completa.md"), FISICA).expect("gravar o Markdown");
}

pub(super) const ROTEIRO: &str = "# Roteiro de Paraty\n\nTrês dias sem pressa, saindo na sexta. A lista do que levar está em [[Mala]].\n\n> [!note] Reserva\n> Pousada confirmada para duas pessoas, com café da manhã.\n\n## Sexta\n\n- [x] Chegar antes do almoço\n- [ ] Caminhar pelo centro histórico\n- [ ] Jantar no [[Onde comer]]\n\n## Sábado\n\n| Horário | Passeio | Preço |\n| --- | --- | ---: |\n| 09:00 | Barco pelas ilhas | 90 |\n| 15:00 | Trilha da cachoeira | 0 |\n| 20:00 | Roda de choro | 25 |\n\n## Domingo\n\nVoltar pela serra, com ==parada no mirante== e *muita calma*. Gastos vão para `viagem-2027`.\n";

#[test]
#[ignore = "README: a mesma nota em todas as paletas; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_paletas() {
    let cofre = [
        ("Roteiro de Paraty.md", ROTEIRO),
        (
            "Mala.md",
            "# Mala\n\n- Tênis de trilha\n- Protetor solar\n- Capa de chuva\n",
        ),
        (
            "Onde comer.md",
            "# Onde comer\n\nPeixe na brasa perto do cais.\n",
        ),
        ("Ingressos.md", "# Ingressos\n\nComprar no dia.\n"),
    ];
    for paleta in Palette::ALL {
        let slug = serde_json::to_value(paleta).expect("nome da paleta");
        let slug = slug.as_str().expect("nome em texto");
        for escuro in [false, true] {
            let mut session = abrir(&cofre, paleta, escuro);
            leitura(&mut session, "Roteiro de Paraty.md");
            session.app_mut().show_right = true;
            session.app_mut().right_tab = 0;
            session.settle();
            gravar(&mut session, &format!("paleta-{slug}-{}.png", modo(escuro)));
        }
    }
}

const CODIGO: &str = "# Trechos úteis\n\nPequenas ferramentas que uso toda semana.\n\n## Rust: contar palavras\n\n```rust\nuse std::collections::BTreeMap;\n\nfn contar(texto: &str) -> BTreeMap<&str, usize> {\n    let mut total = BTreeMap::new();\n    for palavra in texto.split_whitespace() {\n        *total.entry(palavra).or_insert(0) += 1;\n    }\n    total\n}\n```\n\n## Python: renomear fotos pela data\n\n```python\nfrom pathlib import Path\n\nfor foto in Path(\"fotos\").glob(\"*.jpg\"):\n    data = foto.stat().st_mtime_ns\n    foto.rename(foto.with_name(f\"viagem-{data}.jpg\"))\n```\n\n## Shell: cópia do caderno\n\n```bash\n#!/usr/bin/env bash\ndestino=\"$HOME/copias/$(date +%F)\"\nmkdir -p \"$destino\"\nrsync -a --exclude '.git' ~/Caderno/ \"$destino/\"\n```\n";

#[test]
#[ignore = "README: blocos de código; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_codigo() {
    let mut session = abrir_alto(
        &[("Trechos úteis.md", CODIGO)],
        Palette::LoveSpace,
        true,
        ALTURA,
    );
    session.app_mut().document_font_size = 16;
    leitura(&mut session, "Trechos úteis.md");
    gravar(&mut session, "codigo.png");
}

const CALCULO: &str = r"# Cálculo de bolso

A área sob a curva sai da integral definida:

$$
\int_0^1 x^2 \, dx = \frac{1}{3}
$$

Rotação de um ponto no plano:

$$
R(\theta) = \begin{pmatrix} \cos\theta & -\sin\theta \\ \sin\theta & \cos\theta \end{pmatrix}
$$

## Como resolvo um exercício

```mermaid
flowchart LR
    A[Ler o enunciado] --> B{Entendi?}
    B -->|sim| C[Montar a conta]
    B -->|não| D[Desenhar o problema]
    D --> B
    C --> E[Conferir a unidade]
```
";

#[test]
#[ignore = "README: fórmulas e Mermaid; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_formulas() {
    let mut session = abrir(
        &[("Cálculo de bolso.md", CALCULO)],
        Palette::ElpisGold,
        false,
    );
    session.app_mut().document_font_size = 16;
    leitura(&mut session, "Cálculo de bolso.md");
    gravar(&mut session, "formulas-mermaid.png");
}

const CHAPADA: &str = "# Viagem à Chapada\n\nCinco dias em julho, na seca.\n\n> [!info] Como chegar\n> Voo até Brasília e três horas de estrada.\n\n| Dia | Trilha | Distância | Nível |\n| --- | --- | ---: | --- |\n| 1 | Vale da Lua | 1,2 km | fácil |\n| 2 | Saltos do Rio Preto | 11 km | médio |\n| 3 | Janela do Abismo | 9 km | médio |\n| 4 | Sertão Zen | 16 km | puxado |\n\n> [!warning] Antes de sair\n> Levar dois litros de água por pessoa e avisar o horário de volta.\n\n| Gasto | Por pessoa |\n| --- | ---: |\n| Passagem | 640 |\n| Hospedagem | 520 |\n| Guia | 180 |\n\n> [!question] Falta decidir\n> Alugar carro ou dividir o traslado?\n";

#[test]
#[ignore = "README: tabelas e callouts; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_tabelas() {
    let mut session = abrir(
        &[("Viagem à Chapada.md", CHAPADA)],
        Palette::LoveSpace,
        false,
    );
    session.app_mut().document_font_size = 15;
    leitura(&mut session, "Viagem à Chapada.md");
    gravar(&mut session, "tabelas-callouts.png");
}

const QUADRO: &str = r###"{
  "nodes": [
    {"id":"grupo","type":"group","x":-30,"y":-70,"width":760,"height":720,"label":"Antes de abrir","color":"5"},
    {"id":"loja","type":"file","x":0,"y":0,"width":320,"height":300,"file":"Loja Maré.md"},
    {"id":"reuniao","type":"file","x":380,"y":0,"width":320,"height":300,"file":"Reuniões/Reunião de quarta.md"},
    {"id":"orcamento","type":"file","x":0,"y":350,"width":320,"height":270,"file":"Orçamento.md","color":"4"},
    {"id":"catalogo","type":"file","x":380,"y":350,"width":320,"height":270,"file":"Catálogo de outono.md"},
    {"id":"ideia","type":"text","x":820,"y":40,"width":300,"height":120,"text":"## Ideia\nOficina aberta aos sábados, com seis lugares.","color":"6"},
    {"id":"risco","type":"text","x":820,"y":260,"width":300,"height":120,"text":"## Risco\nO tecido das capas pode atrasar.","color":"1"},
    {"id":"meta","type":"text","x":820,"y":470,"width":300,"height":120,"text":"## Meta\n**120 peças** vendidas até abril.","color":"4"}
  ],
  "edges": [
    {"id":"e1","fromNode":"loja","fromSide":"right","toNode":"reuniao","toSide":"left"},
    {"id":"e2","fromNode":"loja","fromSide":"bottom","toNode":"orcamento","toSide":"top","label":"custa"},
    {"id":"e3","fromNode":"reuniao","fromSide":"bottom","toNode":"catalogo","toSide":"top"},
    {"id":"e4","fromNode":"reuniao","fromSide":"right","toNode":"ideia","toSide":"left"},
    {"id":"e5","fromNode":"catalogo","fromSide":"right","toNode":"risco","toSide":"left","color":"1"},
    {"id":"e6","fromNode":"risco","fromSide":"bottom","toNode":"meta","toSide":"top"}
  ]
}"###;

#[test]
#[ignore = "README: o quadro; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_quadro() {
    let mut cofre = cofre_da_loja();
    cofre.push(("Abertura.canvas", QUADRO));
    let mut session = abrir(&cofre, Palette::Kanagawa, true);
    session.app_mut().show_left = false;
    nota(&mut session, "Abertura.canvas");
    gravar(&mut session, "quadro.png");
}

/// Uns quarenta assuntos, cada tema ligado ao seu índice e alguns ligados entre si.
pub(super) fn cofre_do_grafo() -> Vec<(String, String)> {
    let temas: [(&str, [&str; 6]); 6] = [
        (
            "Cozinha",
            [
                "Pão de fermentação",
                "Caldo de legumes",
                "Geleia de amora",
                "Massa fresca",
                "Temperos",
                "Forno",
            ],
        ),
        (
            "Jardim",
            [
                "Manjericão",
                "Composteira",
                "Suculentas",
                "Poda",
                "Rega",
                "Sementes",
            ],
        ),
        (
            "Astronomia",
            [
                "Fases da Lua",
                "Constelações",
                "Telescópio",
                "Eclipses",
                "Planetas",
                "Cometas",
            ],
        ),
        (
            "Música",
            [
                "Escalas",
                "Violão",
                "Ritmo",
                "Choro",
                "Partituras",
                "Afinação",
            ],
        ),
        (
            "Viagens",
            [
                "Paraty",
                "Chapada",
                "Mala",
                "Mapas",
                "Trilhas",
                "Fotografia",
            ],
        ),
        (
            "Estudos",
            [
                "Física",
                "Química",
                "História",
                "Álgebra",
                "Redação",
                "Revisão",
            ],
        ),
    ];
    let mut notas = vec![(
        "Caderno.md".to_owned(),
        "# Caderno\n\n[[Cozinha]] [[Jardim]] [[Astronomia]] [[Música]] [[Viagens]] [[Estudos]]\n"
            .to_owned(),
    )];
    for (tema, folhas) in temas {
        let lista = format!("- [[{}]]\n", folhas.join("]]\n- [["));
        notas.push((format!("{tema}.md"), format!("# {tema}\n\n{lista}")));
        for (indice, folha) in folhas.iter().enumerate() {
            let vizinha = if indice % 2 == 0 {
                format!("Ver também [[{}]].\n", folhas[(indice + 1) % folhas.len()])
            } else {
                String::new()
            };
            notas.push((
                format!("{folha}.md"),
                format!("# {folha}\n\nParte de [[{tema}]].\n{vizinha}"),
            ));
        }
    }
    // Pontes entre temas.
    for (de, para) in [
        ("Fotografia.md", "Fases da Lua"),
        ("Temperos.md", "Manjericão"),
        ("Física.md", "Planetas"),
        ("Álgebra.md", "Ritmo"),
        ("Trilhas.md", "Constelações"),
        ("Composteira.md", "Caldo de legumes"),
    ] {
        if let Some((_, texto)) = notas.iter_mut().find(|(nome, _)| nome == de) {
            texto.push_str(&format!("\nLiga com [[{para}]].\n"));
        }
    }
    notas
}

#[test]
#[ignore = "README: o grafo; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_grafo() {
    let notas = cofre_do_grafo();
    let cofre: Vec<(&str, &str)> = notas
        .iter()
        .map(|(nome, texto)| (nome.as_str(), texto.as_str()))
        .collect();
    let mut session = abrir(&cofre, Palette::MidnightIce, true);
    session.app_mut().open_global_graph();
    session.settle();
    session.wait_for(|app| app.graph.test_notes().is_some());
    // Dá tempo ao desenho do grafo se acomodar.
    for _ in 0..200 {
        session.harness.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    gravar(&mut session, "grafo.png");
}

#[test]
#[ignore = "README: o calendário; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_calendario() {
    let dia = "# Sexta, 18 de dezembro\n\n## Manhã\n\n- [x] Regar as mudas\n- [x] Separar os livros para doar\n- [ ] Ligar para a oficina\n\n## Nota\n\nO céu abriu depois da chuva; bom dia para ver [[Constelações]].\n";
    let session_files = [
        (
            ".obsidian/daily-notes.json",
            r#"{"folder":"Diario","format":"YYYY-MM-DD","template":"Modelos/Modelo"}"#,
        ),
        ("Modelos/Modelo.md", "# {{title}}\n"),
        ("Diario/2026-12-02.md", "# Dois\n"),
        ("Diario/2026-12-07.md", "# Sete\n"),
        ("Diario/2026-12-11.md", "# Onze\n"),
        ("Diario/2026-12-15.md", "# Quinze\n"),
        ("Diario/2026-12-18.md", dia),
        ("Diario/2026-12-23.md", "# Vinte e três\n"),
        (
            "Constelações.md",
            "# Constelações\n\nÓrion, Cruzeiro do Sul, Escorpião.\n",
        ),
    ];
    let mut session = abrir(&session_files, Palette::Forest, false);
    leitura(&mut session, "Diario/2026-12-18.md");
    session.app_mut().show_right = true;
    session.app_mut().right_tab = CALENDAR_TAB;
    session.app_mut().calendar.ir_para(2026, 12);
    session.settle();
    expandir(&mut session, "Diario");
    gravar(&mut session, "calendario.png");
    // A versão escura do mosaico usa o mesmo calendário, no tema escuro.
    vestir(&mut session, Palette::Forest, true);
    gravar(&mut session, "calendario-escuro.png");
}

#[test]
#[ignore = "README: dois painéis; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_dividir() {
    let mut session = abrir(&cofre_da_loja(), Palette::Natal, false);
    leitura(&mut session, "Loja Maré.md");
    session.app_mut().open_note_in_other_pane(
        Path::new("Reuniões/Reunião de quarta.md"),
        rustidian::panes::Orientation::Side,
    );
    session.settle();
    session.command("Reading view");
    session.app_mut().focus_pane(0);
    session.settle();
    gravar(&mut session, "dividir.png");
}

const ENSAIO: &str = "# Carta sobre o jardim\n\nComecei com três vasos na janela da cozinha, sem saber se o sol da manhã bastava.\n\nO manjericão foi o primeiro a responder. Em duas semanas já pedia poda, e a casa inteira cheirava a verão.\n\nA hortelã veio depois, teimosa, ocupando o espaço dos outros. Aprendi que cada planta pede o seu canto.\n\nHoje são onze vasos. Rego cedo, anoto o que brotou e deixo o resto acontecer.\n\nNão é uma horta grande, mas é o lugar da casa onde o tempo anda mais devagar.\n\nNa primavera quero tentar tomates, se o vizinho não reclamar das estacas.\n";

#[test]
#[ignore = "README: modo foco; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_foco() {
    let mut session = abrir(
        &[("Carta sobre o jardim.md", ENSAIO)],
        Palette::Forest,
        true,
    );
    nota(&mut session, "Carta sobre o jardim.md");
    session.command("Live preview");
    session.key(CTRL, egui::Key::Home);
    for _ in 0..6 {
        session.key(egui::Modifiers::NONE, egui::Key::ArrowDown);
    }
    session.command("Alternar modo foco");
    gravar(&mut session, "modo-foco.png");
}

#[test]
#[ignore = "README: o histórico de versões; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_historico() {
    const NOTA: &str = "Conto da maré.md";
    let primeira = "# Conto da maré\n\nO farol ficava na ponta da ilha.\n";
    let segunda =
        "# Conto da maré\n\nO farol velho ficava na ponta da ilha, onde só se chegava de barco.\n";
    let terceira = "# Conto da maré\n\nO farol velho ficava na ponta da ilha, onde só se chegava de barco.\n\nClara subia os degraus contando em voz baixa.\n";
    let atual = "# Conto da maré\n\nO farol branco ficava na ponta da ilha, onde só se chegava na maré cheia.\n\nClara subia os noventa degraus contando em voz baixa.\n\nLá em cima, a lâmpada ainda estava quente.\n";
    // A `Home` é a nota que o app abre sozinho; assim o conto só abre depois do histórico pronto.
    let cofre = [(NOTA, atual), ("Home.md", "# Início\n")];
    let mut session = abrir(&cofre, Palette::ElpisGold, true);
    session.wait_for(|app| app.historico.is_some());
    let agora = SystemTime::now();
    {
        // As versões entram antes de a nota abrir; a última é igual ao arquivo.
        let historico = session.app().historico.as_ref().expect("histórico");
        for (texto, origem, segundos) in [
            (primeira, Origem::Editor, 2 * 86_400 + 3600),
            (segunda, Origem::Editor, 86_400 + 7200),
            (terceira, Origem::Externa, 3 * 3600),
            (atual, Origem::Editor, 3 * 60),
        ] {
            historico.gravar_em(
                Path::new(NOTA),
                texto,
                origem,
                agora - Duration::from_secs(segundos),
            );
        }
    }
    nota(&mut session, NOTA);
    session.wait_for(|app| {
        app.historico
            .as_ref()
            .and_then(|historico| historico.leitor().versoes(Path::new(NOTA)).ok())
            .is_some_and(|versoes| versoes.len() >= 4)
    });
    session.command("File recovery: Open local history");
    session.wait_for(|app| app.recovery_manager.active());
    session.settle();
    session.wait_for(|app| !app.recovery_manager.ocupado());
    session.settle();
    session
        .harness
        .get_by_label_contains("mudou fora do app")
        .click();
    session.settle();
    session.wait_for(|app| !app.recovery_manager.ocupado());
    gravar(&mut session, "historico.png");
}

/// Um elemento do Excalidraw em `[x, y, largura, altura]`, com os campos próprios em `extra`.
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

fn texto_do_desenho(id: &str, caixa: [i32; 4], texto: &str, corpo: u32) -> Value {
    elemento(
        id,
        "text",
        caixa,
        json!({
            "text": texto, "rawText": texto, "originalText": texto, "fontSize": corpo,
            "fontFamily": 5, "textAlign": "center", "verticalAlign": "top",
            "containerId": null, "autoResize": true, "lineHeight": 1.25
        }),
    )
}

fn seta(id: &str, x: i32, y: i32, pontos: &[[i32; 2]]) -> Value {
    let largura = pontos.iter().map(|p| p[0].abs()).max().unwrap_or(0);
    let altura = pontos.iter().map(|p| p[1].abs()).max().unwrap_or(0);
    elemento(
        id,
        "arrow",
        [x, y, largura, altura],
        json!({
            "points": pontos, "startBinding": null, "endBinding": null,
            "startArrowhead": null, "endArrowhead": "arrow", "elbowed": false
        }),
    )
}

fn desenho() -> String {
    let formas = [
        ("f1", "ellipse", [0, 0, 190, 80], "#b2f2bb", "Pedido chega"),
        (
            "f2",
            "rectangle",
            [270, 0, 190, 80],
            "#a5d8ff",
            "Ver estoque",
        ),
        (
            "f3",
            "diamond",
            [540, -30, 180, 140],
            "#ffec99",
            "Tem papel?",
        ),
        ("f4", "rectangle", [800, 0, 190, 80], "#a5d8ff", "Montar"),
        (
            "f5",
            "rectangle",
            [530, 210, 200, 80],
            "#ffc9c9",
            "Pedir mais",
        ),
        ("f6", "ellipse", [800, 210, 190, 80], "#b2f2bb", "Enviar"),
    ];
    let mut elementos = Vec::new();
    let mut rotulos = String::new();
    let mut escrever = |elementos: &mut Vec<Value>, id: &str, caixa, texto: &str, corpo| {
        rotulos.push_str(&format!("{texto} ^{id}\n\n"));
        elementos.push(texto_do_desenho(id, caixa, texto, corpo));
    };
    for (id, tipo, caixa, cor, texto) in formas {
        elementos.push(elemento(id, tipo, caixa, json!({"backgroundColor": cor})));
        let [x, y, largura, altura] = caixa;
        escrever(
            &mut elementos,
            &format!("texto{id}"),
            [x, y + altura / 2 - 12, largura, 25],
            texto,
            20,
        );
    }
    escrever(
        &mut elementos,
        "titulo00",
        [300, -140, 390, 45],
        "Fluxo de um pedido",
        36,
    );
    escrever(&mut elementos, "simsim00", [722, 12, 70, 25], "sim", 18);
    escrever(&mut elementos, "naonao00", [640, 140, 60, 25], "não", 18);
    elementos.push(seta("s1", 195, 40, &[[0, 0], [70, 0]]));
    elementos.push(seta("s2", 465, 40, &[[0, 0], [70, 0]]));
    elementos.push(seta("s3", 725, 40, &[[0, 0], [70, 0]]));
    elementos.push(seta("s4", 630, 115, &[[0, 0], [0, 90]]));
    elementos.push(seta("s5", 895, 85, &[[0, 0], [0, 120]]));
    elementos.push(seta("s6", 525, 250, &[[0, 0], [-160, 0], [-160, -165]]));
    let cena = json!({
        "type": "excalidraw", "version": 2, "source": "rustidian", "elements": elementos,
        "appState": {"gridSize": null, "viewBackgroundColor": "#ffffff"}, "files": {}
    });
    format!(
        "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n\n# Excalidraw Data\n\n## Text Elements\n{rotulos}%%\n## Drawing\n```json\n{cena}\n```\n%%\n"
    )
}

#[test]
#[ignore = "README: desenho do Excalidraw; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_desenho() {
    const ARQUIVO: &str = "Fluxo de um pedido.excalidraw.md";
    let desenho = desenho();
    let cofre = [(ARQUIVO, desenho.as_str()), ("Home.md", "# Início\n")];
    let mut session = abrir(&cofre, Palette::Kanagawa, false);
    nota(&mut session, ARQUIVO);
    session.wait_for(|app| {
        app.tabs
            .get(app.active)
            .and_then(|tab| app.desenhos.estado(tab.id()))
            .is_some_and(|estado| estado.itens() > 0 && estado.erro().is_none())
    });
    gravar(&mut session, "desenho.png");
}

#[test]
#[ignore = "README: dataview; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_dataview() {
    let estante = "# Estante\n\nO que li e o que estou lendo, direto das fichas de cada livro.\n\n```dataview\nTABLE autor AS \"Autor\", nota AS \"Nota\", situacao AS \"Situação\"\nFROM \"Livros\"\nSORT nota DESC\n```\n\n## Na mesa de cabeceira\n\n```dataview\nTABLE autor AS \"Autor\", paginas AS \"Páginas\"\nFROM \"Livros\"\nWHERE situacao = \"lendo\"\n```\n";
    let ficha = |autor: &str, nota: u8, situacao: &str, paginas: u16| {
        format!(
            "---\nautor: {autor}\nnota: {nota}\nsituacao: {situacao}\npaginas: {paginas}\n---\n"
        )
    };
    let livros = [
        (
            "Livros/Dom Casmurro.md",
            ficha("Machado de Assis", 10, "lido", 256),
        ),
        (
            "Livros/Vidas Secas.md",
            ficha("Graciliano Ramos", 9, "lido", 176),
        ),
        (
            "Livros/A Hora da Estrela.md",
            ficha("Clarice Lispector", 9, "lido", 88),
        ),
        (
            "Livros/Grande Sertão.md",
            ficha("Guimarães Rosa", 10, "lendo", 624),
        ),
        (
            "Livros/Quarto de Despejo.md",
            ficha("Carolina de Jesus", 9, "lendo", 200),
        ),
        (
            "Livros/O Cortiço.md",
            ficha("Aluísio Azevedo", 8, "lido", 304),
        ),
        (
            "Livros/Capitães da Areia.md",
            ficha("Jorge Amado", 8, "na fila", 280),
        ),
    ];
    let mut cofre = vec![("Estante.md", estante)];
    cofre.extend(livros.iter().map(|(nome, texto)| (*nome, texto.as_str())));
    let mut session = abrir(&cofre, Palette::Natal, true);
    session.app_mut().document_font_size = 16;
    leitura(&mut session, "Estante.md");
    expandir(&mut session, "Livros");
    gravar(&mut session, "dataview.png");
}

#[test]
#[ignore = "README: cartão de vídeo; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_video() {
    let aula = "# Oficina de encadernação\n\nA aula que me ensinou a costura copta. O vídeo vira um cartão clicável, sem carregar nada da rede.\n\n<iframe src=\"https://www.youtube.com/embed/Rs7aQ2kLm9p\" title=\"Encadernação à mão: a costura copta passo a passo\"></iframe>\n\n## Material\n\n- [x] Linha encerada\n- [x] Agulha curva\n- [ ] Papelão de 2 mm\n\n## O que anotei\n\n1. Furar os cadernos com o mesmo gabarito.\n2. Apertar o ponto sem rasgar o papel.\n3. Deixar a cola descansar de um dia para o outro.\n";
    let mut session = abrir(
        &[("Oficina de encadernação.md", aula)],
        Palette::Signature,
        false,
    );
    leitura(&mut session, "Oficina de encadernação.md");
    gravar(&mut session, "cartao-video.png");
}

#[test]
#[ignore = "README: o desenho em destaque no mosaico; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_desenho_mosaico() {
    const ARQUIVO: &str = "Fluxo de um pedido.excalidraw.md";
    // O mesmo fluxo, com uma moldura em volta do fim dele.
    let desenho = desenho().replace(
        "\"elements\":[",
        &format!(
            "\"elements\":[{},",
            elemento(
                "moldura0",
                "frame",
                [505, 180, 510, 135],
                json!({"name": "Reposição e envio", "strokeColor": "#bbbbbb"}),
            )
        ),
    );
    let cofre = [(ARQUIVO, desenho.as_str()), ("Home.md", "# Início\n")];
    for escuro in [false, true] {
        // Janela larga e baixa, do formato do cartão de destaque.
        let mut session = abrir_tam(&cofre, Palette::Teal, escuro, [1176.0, 560.0]);
        session.app_mut().show_left = false;
        nota(&mut session, ARQUIVO);
        session.wait_for(|app| {
            app.tabs
                .get(app.active)
                .and_then(|tab| app.desenhos.estado(tab.id()))
                .is_some_and(|estado| estado.itens() > 0 && estado.erro().is_none())
        });
        session.settle();
        let tela = |session: &Session| {
            let app = session.app();
            let estado = app
                .desenhos
                .estado(app.tabs[app.active].id())
                .expect("desenho");
            (estado.area(), estado.zoom(), estado.pan())
        };
        // Rola o desenho para a esquerda: a coluna de estilo ocupa a direita.
        let (area, zoom, pan) = tela(&session);
        let sobra = (0.0 - pan[0] as f32) * zoom - 30.0;
        session.harness.hover_at(area.center());
        session.harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(-sobra, 0.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        for _ in 0..40 {
            session.harness.step();
        }
        // O losango selecionado mostra as alças e o painel de estilo.
        let (area, zoom, pan) = tela(&session);
        let alvo = area.min + egui::vec2(630.0 - pan[0] as f32, 0.0 - pan[1] as f32) * zoom;
        clicar_em(&mut session, alvo);
        session.harness.remove_cursor();
        session.settle();
        gravar(
            &mut session,
            &format!("desenho-mosaico-{}.png", modo(escuro)),
        );
    }
}

// ------------------------------------------------------------------------------ edição do desenho

const AMOSTRA_DO_DESENHO: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/amostra-completa.excalidraw.md"
));
const FOTO_DO_DESENHO: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/excalidraw/Anexos/foto.png"
));

/// A amostra completa aberta para editar, com a imagem dela no cofre.
fn abrir_editando(paleta: Palette, escuro: bool) -> Session {
    const ARQUIVO: &str = "Amostra.excalidraw.md";
    isolate_user_state();
    let folder = tempfile::tempdir().expect("cofre temporário");
    let root = folder.path().join("Caderno");
    std::fs::create_dir_all(root.join("Anexos")).expect("pasta do cofre");
    std::fs::write(root.join(ARQUIVO), AMOSTRA_DO_DESENHO).expect("desenho");
    std::fs::write(root.join("Anexos/foto.png"), FOTO_DO_DESENHO).expect("imagem");
    std::fs::write(root.join("Home.md"), "# Início\n").expect("nota");
    let harness = Harness::builder()
        .with_size(egui::vec2(LARGURA, ALTURA))
        .with_pixels_per_point(ESCALA)
        .with_render_cursor(false)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| NotesApp::new(cc, &root, Instant::now(), None));
    let mut session = Session { folder, harness };
    session.wait_for(|app| app.vault.is_some() && app.loading.is_none());
    vestir(&mut session, paleta, escuro);
    nota(&mut session, ARQUIVO);
    session.wait_for(|app| {
        app.tabs
            .get(app.active)
            .and_then(|tab| app.desenhos.estado(tab.id()))
            .is_some_and(|estado| estado.itens() > 0 && estado.erro().is_none())
    });
    session.settle();
    session
}

/// Um ponto do desenho na tela.
fn no_desenho(session: &Session, [x, y]: [f32; 2]) -> egui::Pos2 {
    let app = session.app();
    let estado = app
        .desenhos
        .estado(app.tabs[app.active].id())
        .expect("aba de desenho");
    let pan = estado.pan();
    estado.area().min + egui::vec2(x - pan[0] as f32, y - pan[1] as f32) * estado.zoom()
}

fn apertar_em(session: &mut Session, pos: egui::Pos2, pressed: bool) {
    session.harness.event(egui::Event::PointerMoved(pos));
    session.harness.step();
    session.harness.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    });
    session.harness.step();
}

fn clicar_em(session: &mut Session, pos: egui::Pos2) {
    apertar_em(session, pos, true);
    apertar_em(session, pos, false);
    session.settle();
}

fn arrastar_de(session: &mut Session, de: egui::Pos2, ate: egui::Pos2) {
    apertar_em(session, de, true);
    apertar_em(session, ate, false);
    session.settle();
}

/// Tira o ponteiro da frente antes da captura, para não sair dica nem realce.
fn fotografar(session: &mut Session, nome: &str) {
    session.harness.event(egui::Event::PointerGone);
    session.settle();
    gravar(session, nome);
}

#[test]
#[ignore = "README: a edição do desenho; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_desenho_editando() {
    let caixa = [150.0, 105.0];
    let mut session = abrir_editando(Palette::default(), false);
    fotografar(&mut session, "editando-1-barra.png");

    let pos = no_desenho(&session, caixa);
    clicar_em(&mut session, pos);
    fotografar(&mut session, "editando-2-caixa-alcas-painel.png");

    // A alça de rotação fica 24 pontos acima do meio do topo.
    let giro = no_desenho(&session, [150.0, 60.0]) - egui::vec2(0.0, 24.0);
    let ate = no_desenho(&session, [215.0, 55.0]);
    arrastar_de(&mut session, giro, ate);
    fotografar(&mut session, "editando-3-caixa-girada.png");
    session.key(CTRL, egui::Key::Z);

    let de = no_desenho(&session, caixa);
    let ate = no_desenho(&session, [120.0, 360.0]);
    arrastar_de(&mut session, de, ate);
    fotografar(&mut session, "editando-4-caixa-movida.png");
    let vazio = no_desenho(&session, [330.0, 60.0]);
    clicar_em(&mut session, vazio);
    fotografar(&mut session, "editando-5-seta-presa.png");

    session.key(CTRL, egui::Key::A);
    fotografar(&mut session, "editando-6-tudo-selecionado.png");
    session.click_label("Ações");
    fotografar(&mut session, "editando-7-menu-acoes.png");

    let mut session = abrir_editando(Palette::default(), false);
    let pos = no_desenho(&session, [95.0, 225.0]);
    clicar_em(&mut session, pos);
    session.key(egui::Modifiers::NONE, egui::Key::Enter);
    fotografar(&mut session, "editando-8-campo-de-texto.png");

    let mut session = abrir_editando(Palette::default(), false);
    let pos = no_desenho(&session, [340.0, 105.0]);
    clicar_em(&mut session, pos);
    fotografar(&mut session, "editando-9-seta-selecionada.png");

    let mut session = abrir_editando(Palette::default(), true);
    let pos = no_desenho(&session, caixa);
    clicar_em(&mut session, pos);
    fotografar(&mut session, "editando-10-escuro.png");

    let mut session = abrir_editando(Palette::Kanagawa, true);
    let pos = no_desenho(&session, caixa);
    clicar_em(&mut session, pos);
    fotografar(&mut session, "editando-11-escuro-kanagawa.png");

    let mut session = abrir_editando(Palette::default(), false);
    session.command("Dividir à direita");
    session.settle();
    let pos = no_desenho(&session, caixa);
    clicar_em(&mut session, pos);
    fotografar(&mut session, "editando-12-dividido.png");
}

/// Conferência visual da seta de cotovelo: os trechos com alça, levados à mão e depois de a
/// forma andar, e a coluna recolhida numa janela estreita. Não entra no README.
#[test]
#[ignore = "U27B G4: seta de cotovelo; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_desenho_cotovelo() {
    const ARQUIVO: &str = "Cotovelo.excalidraw.md";
    let presa = json!([{"id": "s1", "type": "arrow"}]);
    let elementos = vec![
        elemento(
            "f1",
            "rectangle",
            [0, 0, 190, 80],
            json!({"backgroundColor": "#b2f2bb", "boundElements": presa}),
        ),
        elemento(
            "f2",
            "rectangle",
            [460, 240, 190, 80],
            json!({"backgroundColor": "#a5d8ff", "boundElements": presa}),
        ),
        elemento(
            "s1",
            "arrow",
            [194, 40, 262, 240],
            json!({
                "points": [[0, 0], [131, 0], [131, 240], [262, 240]], "elbowed": true,
                "startArrowhead": null, "endArrowhead": "arrow",
                "startBinding": {"elementId": "f1", "fixedPoint": [1, 0.5], "focus": 0, "gap": 4},
                "endBinding": {"elementId": "f2", "fixedPoint": [0, 0.5], "focus": 0, "gap": 4}
            }),
        ),
    ];
    let cena = json!({
        "type": "excalidraw", "version": 2, "source": "rustidian", "elements": elementos,
        "appState": {"gridSize": null, "viewBackgroundColor": "#ffffff"}, "files": {}
    });
    let desenho = format!(
        "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n\n# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```json\n{cena}\n```\n%%\n"
    );
    let cofre = [(ARQUIVO, desenho.as_str()), ("Home.md", "# Início\n")];
    let mut session = abrir(&cofre, Palette::Kanagawa, false);
    nota(&mut session, ARQUIVO);
    session.wait_for(|app| {
        app.tabs
            .get(app.active)
            .and_then(|tab| app.desenhos.estado(tab.id()))
            .is_some_and(|estado| estado.itens() > 0 && estado.erro().is_none())
    });
    assentar(&mut session);
    let na_tela = |session: &Session, ponto: [f32; 2]| {
        let app = session.app();
        let estado = app
            .desenhos
            .estado(app.tabs[app.active].id())
            .expect("desenho");
        let (area, zoom, pan) = (estado.area(), estado.zoom(), estado.pan());
        area.min + egui::vec2(ponto[0] - pan[0] as f32, ponto[1] - pan[1] as f32) * zoom
    };
    let arrastar = |session: &mut Session, de: [f32; 2], ate: [f32; 2]| {
        let (de, ate) = (na_tela(session, de), na_tela(session, ate));
        let botao = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for evento in [
            egui::Event::PointerMoved(de),
            botao(de, true),
            egui::Event::PointerMoved(ate),
            botao(ate, false),
        ] {
            session.harness.event(evento);
            session.harness.step();
        }
        session.settle();
    };
    // Selecionar a seta: os meios dos trechos ganham alça.
    arrastar(&mut session, [325.0, 100.0], [325.0, 100.0]);
    gravar(&mut session, "desenho-cotovelo.png");
    // O trecho do meio para a direita e a segunda caixa para baixo.
    arrastar(&mut session, [325.0, 160.0], [390.0, 160.0]);
    // Pelo lado esquerdo da caixa: o direito fica debaixo da coluna de estilo.
    arrastar(&mut session, [490.0, 300.0], [490.0, 370.0]);
    arrastar(&mut session, [390.0, 100.0], [390.0, 100.0]);
    gravar(&mut session, "desenho-cotovelo-levado.png");
    session.harness.set_size(egui::vec2(720.0, 800.0));
    session.settle();
    session.click_label("Ajustar");
    assentar(&mut session);
    gravar(&mut session, "desenho-estreito.png");
}

// ------------------------------------------------------------------ as três telas "simples de usar"

/// A nota dos três passos (e do vídeo de digitação, em `videos_readme.rs`).
pub(super) const SERRA: &str = "# Sábado na serra\n\nSair cedo e voltar com **pão quente**. Ver [[Mala]].\n\n> [!tip] Levar\n> Casaco e *muita* água.\n\n- [x] Reservar a pousada\n- [ ] Baixar o mapa\n";

/// Janela pequena: os três passos ficam lado a lado e o texto continua legível.
const PASSO_ABRIR: [f32; 2] = [720.0, 640.0];
const PASSO: [f32; 2] = [460.0, 560.0];

#[test]
#[ignore = "README: os três passos; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_passos() {
    let cofre = [
        ("Sábado na serra.md", SERRA),
        ("Mala.md", "# Mala\n\n- Tênis de trilha\n- Capa de chuva\n"),
        ("Loja Maré.md", LOJA),
        ("Catálogo de outono.md", CATALOGO),
        ("Orçamento.md", ORCAMENTO),
        ("Reuniões/Reunião de quarta.md", REUNIAO),
        ("Fornecedores/Papel Aurora.md", PAPEL),
    ];
    for escuro in [true, false] {
        // 1: abrir a pasta.
        let mut session = abrir_tam(&cofre, Palette::Teal, escuro, PASSO_ABRIR);
        nota(&mut session, "Sábado na serra.md");
        session.command("Reading view");
        session.app_mut().show_right = false;
        session.settle();
        session.harness.get_by_label("Arquivo").click();
        session.settle();
        session.harness.get_by_label_contains("Abrir pasta").hover();
        session.settle();
        gravar(&mut session, &format!("passo-1-{}.png", modo(escuro)));

        // 2: escrever, com o cursor na linha do negrito (a marcação aparece).
        let mut session = abrir_tam(&cofre, Palette::Teal, escuro, PASSO);
        session.app_mut().document_font_size = 18;
        session.app_mut().show_left = false;
        session.app_mut().show_right = false;
        nota(&mut session, "Sábado na serra.md");
        session.command("Live preview");
        session.key(CTRL, egui::Key::Home);
        for _ in 0..2 {
            session.key(egui::Modifiers::NONE, egui::Key::ArrowDown);
        }
        session.key(egui::Modifiers::NONE, egui::Key::End);
        gravar(&mut session, &format!("passo-2-{}.png", modo(escuro)));

        // 3: ver.
        let mut session = abrir_tam(&cofre, Palette::Teal, escuro, PASSO);
        session.app_mut().document_font_size = 18;
        session.app_mut().show_left = false;
        session.app_mut().show_right = false;
        leitura(&mut session, "Sábado na serra.md");
        gravar(&mut session, &format!("passo-3-{}.png", modo(escuro)));
    }
}

// ------------------------------------------------------------------------ tarefas e terminal

#[test]
#[ignore = "README: tarefas com data; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_tarefas() {
    let cofre = [
        (
            "Home.md",
            "# Casa\n\n- [ ] Regar as mudas 📅 2026-12-27\n- [ ] Levar o notebook à assistência 📅 2026-12-27\n",
        ),
        (
            "Contas.md",
            "# Contas\n\n- [ ] Pagar a internet 📅 2026-12-22\n- [ ] Renovar o seguro ⏳ 2026-12-29\n- [ ] Guardar os recibos 📅 2026-12-31\n",
        ),
        (
            "Loja Maré.md",
            "# Loja Maré\n\n- [ ] Fotografar os doze modelos 📅 2026-12-24\n- [ ] Fechar o fornecedor de papel 📅 2026-12-28\n- [ ] Escrever o texto da fachada 📅 2027-01-02\n",
        ),
        (
            "Viagem.md",
            "# Viagem\n\n- [ ] Comprar as passagens 📅 2026-12-30\n- [ ] Reservar a pousada 📅 2027-01-03\n",
        ),
    ];
    // Janela estreita: a vista fica do formato do cartão do mosaico e o enche inteiro.
    let mut session = abrir_tam(&cofre, Palette::Signature, false, [640.0, ALTURA]);
    session.app_mut().tarefas.today_override = chrono::NaiveDate::from_ymd_opt(2026, 12, 27);
    leitura(&mut session, "Loja Maré.md");
    session.command("Mostrar tarefas com data");
    session.wait_for(|app| app.tarefas.open);
    session.settle();
    for escuro in [false, true] {
        vestir(&mut session, Palette::Signature, escuro);
        gravar(&mut session, &format!("tarefas-{}.png", modo(escuro)));
    }
}

/// O cofre em que o workflow roda o `nota` (o Rustidian sem tela); a saída dele vira a imagem do
/// terminal no README.
#[test]
#[ignore = "README: cofre para o terminal; precisa de RUSTIDIAN_PRINTS_DIR"]
fn prints_readme_cofre_do_terminal() {
    let raiz = pasta().join("cofre-terminal");
    let mut arquivos = cofre_da_loja();
    arquivos.push(("Diario/2026-12-27.md", "# Sábado, 27 de dezembro\n\n"));
    for (nome, texto) in arquivos {
        let caminho = raiz.join(nome);
        std::fs::create_dir_all(caminho.parent().expect("pasta da nota")).expect("pasta da nota");
        std::fs::write(caminho, texto).expect("arquivo do cofre");
    }
}
