//! A barra de formatação acima do teclado (só na tela da nota).
//!
//! O Rust desenha os botões e calcula as mudanças (`logica::formatar`); quem mexe no campo é o
//! `barra.js`, ligado por um `eval` enquanto a tela está aberta. O Enter em lista é a exceção:
//! o `enter.js` o aplica na hora. A conversa dos botões é sempre a mesma:
//! o JavaScript manda o texto e a seleção (em UTF-16), o Rust devolve a menor troca, e o
//! JavaScript a aplica se o texto ainda for o mesmo. Nenhum botão tem tratador no Rust: assim o
//! toque não tira o foco do texto e a ação roda dentro do próprio gesto (teclado e galeria).

use std::cell::Cell;
use std::rc::Rc;

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

use crate::logica::anexo;
use crate::logica::cofre::Cofre;
use crate::logica::formatar::{self, Acao, Mudanca};
use crate::servicos::Servicos;

use super::dialogo::DialogoComentario;

const SCRIPT: &str = concat!(include_str!("enter.js"), include_str!("barra.js"));
const DESLIGAR: &str = "if (window.__barraOff) window.__barraOff();";

/// O que o `barra.js` manda.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Pedido {
    /// Um botão de formatação (`a` é o `data-acao`).
    Acao {
        id: u32,
        a: String,
        texto: String,
        ini: usize,
        fim: usize,
    },
    /// Uma imagem da galeria, em base64.
    Imagem {
        id: u32,
        texto: String,
        ini: usize,
        fim: usize,
        dados: String,
        #[serde(default)]
        reduzida: bool,
    },
    /// Inserir de novo uma imagem já gravada (o texto tinha mudado).
    Anexo {
        id: u32,
        texto: String,
        ini: usize,
        fim: usize,
        nome: String,
    },
    /// "Comentar" o trecho selecionado: o texto do comentário é pedido num diálogo.
    Comentar(Comentando),
    /// Um aviso para o dono (imagem recusada no próprio JavaScript).
    Aviso { msg: String },
}

/// O pedido de comentário que espera o diálogo.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Comentando {
    pub id: u32,
    pub texto: String,
    pub ini: usize,
    pub fim: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Troca {
    pub ini: usize,
    pub fim: usize,
    pub novo: String,
    pub sini: usize,
    pub sfim: usize,
}

impl From<Mudanca> for Troca {
    fn from(m: Mudanca) -> Self {
        Self {
            ini: m.trecho.start,
            fim: m.trecho.end,
            novo: m.novo,
            sini: m.selecao.start,
            sfim: m.selecao.end,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Resposta {
    pub id: u32,
    /// `None`: não há o que mudar.
    pub m: Option<Troca>,
    /// O nome da imagem gravada.
    pub nome: Option<String>,
}

/// O comentário que o diálogo confirmou: a troca no texto em que o dono o pediu. `Err` é o
/// motivo da recusa: nada vai para o JavaScript e o diálogo continua aberto, com o que foi
/// escrito.
pub fn gravar_comentario(
    c: &Comentando,
    caminho: &str,
    comentario: &str,
    autor: &str,
    data: chrono::NaiveDate,
) -> Result<Resposta, String> {
    formatar::comentar(&c.texto, c.ini..c.fim, caminho, comentario, autor, data)
        .map(|m| Resposta {
            id: c.id,
            m: Some(Troca::from(m)),
            nome: None,
        })
        .map_err(|recusa| recusa.aviso().to_string())
}

/// Atende um pedido. Devolve a resposta para o JavaScript (se ele espera uma) e o aviso para a
/// tela (se há o que dizer). `carimbo` entra no nome da imagem nova. Um "Comentar" que pode ser
/// feito não tem resposta ainda: ela vem de `gravar_comentario`.
pub fn responder(
    pedido: Pedido,
    cofre: &Cofre,
    caminho: &str,
    carimbo: &str,
) -> (Option<Resposta>, Option<String>) {
    let resposta = |id, m: Option<Mudanca>, nome| {
        Some(Resposta {
            id,
            m: m.map(Troca::from),
            nome,
        })
    };
    match pedido {
        Pedido::Acao {
            id,
            a,
            texto,
            ini,
            fim,
        } => {
            let m = Acao::de_codigo(&a).and_then(|a| formatar::aplicar(&texto, ini..fim, a));
            (resposta(id, m, None), None)
        }
        Pedido::Imagem {
            id,
            texto,
            ini,
            fim,
            dados,
            reduzida,
        } => match anexo::gravar_imagem(cofre, &dados, carimbo) {
            Ok(nome) => {
                let m = formatar::inserir_anexo(&texto, ini..fim, &nome);
                let aviso = reduzida.then(|| {
                    "A foto era grande e entrou na nota reduzida. A original continua na galeria."
                        .to_string()
                });
                (resposta(id, m, Some(nome)), aviso)
            }
            Err(aviso) => (resposta(id, None, None), Some(aviso)),
        },
        Pedido::Anexo {
            id,
            texto,
            ini,
            fim,
            nome,
        } => {
            let m = formatar::inserir_anexo(&texto, ini..fim, &nome);
            (resposta(id, m, None), None)
        }
        Pedido::Comentar(c) => {
            // Conferido antes de pedir o texto, para não recusar depois de o dono escrever.
            let data = chrono::Local::now().date_naive();
            match formatar::comentar(&c.texto, c.ini..c.fim, caminho, "x", "", data) {
                Ok(_) => (None, None),
                Err(recusa) => (resposta(c.id, None, None), Some(recusa.aviso().to_string())),
            }
        }
        Pedido::Aviso { msg } => (None, Some(msg)),
    }
}

/// Os desenhos dos botões (traços num quadro de 24 x 24).
const MAIS: &str = "M12 5v14M5 12h14";
const VIRAR: &str = "M4 8h15M15 4l4 4-4 4M20 16H5M9 12l-4 4 4 4";
const IMAGEM: &str = "M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M9 9.5v.01";
const RECUAR: &str = "M11 9h9M11 14h9M4 4h16M4 19h16M8 8.5l-4 3 4 3";
const AVANCAR: &str = "M11 9h9M11 14h9M4 4h16M4 19h16M4 8.5l4 3-4 3";
const DESFAZER: &str = "M9 5L4 10l5 5M4 10h10a5.500 5.500 0 0 1 0 11h-3";
const REFAZER: &str = "M15 5l5 5-5 5M20 10H10a5.500 5.500 0 0 0 0 11h3";
const TECLADO: &str =
    "M3 4h18v11H3zM7 8v.01M11 8v.01M15 8v.01M18 8v.01M8 11.500h8M9 18.500l3 3 3-3";
const VOLTAR: &str = "M14 6l-6 6 6 6";
const COMENTAR: &str = "M4 5h16v11H10l-6 4zM8 9h8M8 12h5";
const LINK: &str =
    "M9 15l6-6M10 7l2-2a4.500 4.500 0 0 1 6.5 6.5l-2 2M14 17l-2 2a4.500 4.500 0 0 1-6.5-6.5l2-2";

fn desenho(traco: &'static str) -> Element {
    rsx! {
        svg {
            class: "desenho",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.9",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            path { d: traco }
        }
    }
}

/// Os itens do "+": (ação, marca Markdown, nome).
const INSERIR: [(&str, &str, &str); 16] = [
    ("novo-tarefa", "- [ ]", "Tarefa"),
    ("novo-lista", "-", "Lista"),
    ("novo-numerada", "1.", "Numerada"),
    ("novo-titulo1", "#", "Título 1"),
    ("novo-titulo2", "##", "Título 2"),
    ("novo-titulo3", "###", "Título 3"),
    ("novo-titulo4", "####", "Título 4"),
    ("novo-citacao", ">", "Citação"),
    ("novo-codigo", "```", "Código"),
    ("novo-tabela", "| |", "Tabela"),
    ("novo-divisor", "---", "Divisor"),
    ("novo-callout", "[!note]", "Callout"),
    ("novo-colunas2", "||", "2 colunas"),
    ("novo-colunas3", "|||", "3 colunas"),
    ("novo-equacao", "$$", "Equação"),
    ("novo-mermaid", "mermaid", "Diagrama"),
];

/// Os itens de "Transformar em".
const VIRAR_EM: [(&str, &str, &str); 10] = [
    ("vira-texto", "Aa", "Texto"),
    ("vira-titulo1", "#", "Título 1"),
    ("vira-titulo2", "##", "Título 2"),
    ("vira-titulo3", "###", "Título 3"),
    ("vira-titulo4", "####", "Título 4"),
    ("vira-lista", "-", "Lista"),
    ("vira-numerada", "1.", "Numerada"),
    ("vira-tarefa", "- [ ]", "Tarefa"),
    ("vira-citacao", ">", "Citação"),
    ("vira-codigo", "```", "Código"),
];

fn painel(nome: &'static str, titulo: &'static str, itens: &[(&str, &str, &str)]) -> Element {
    rsx! {
        div {
            class: "painel",
            "data-painel": nome,
            role: "menu",
            "aria-label": titulo,
            hidden: true,
            p { class: "painel-titulo", "{titulo}" }
            div { class: "grade",
                for (acao , marca , rotulo) in itens.iter().copied() {
                    button {
                        r#type: "button",
                        class: "item",
                        role: "menuitem",
                        "data-acao": "{acao}",
                        span { class: "marca", "aria-hidden": "true", "{marca}" }
                        span { "{rotulo}" }
                    }
                }
            }
        }
    }
}

/// O começo do trecho selecionado, para o diálogo mostrar.
fn trecho_de(c: &Comentando) -> String {
    let unidades: Vec<u16> = c.texto.encode_utf16().collect();
    let (a, b) = (c.ini.min(c.fim), c.ini.max(c.fim));
    let trecho = String::from_utf16_lossy(unidades.get(a..b).unwrap_or_default());
    let trecho = trecho.trim();
    match trecho.char_indices().nth(60) {
        Some((corte, _)) => format!("{}…", &trecho[..corte]),
        None => trecho.to_string(),
    }
}

/// A barra e os dois painéis. `on_aviso` recebe o que a tela deve dizer ao dono.
#[component]
pub fn Barra(caminho: String, on_aviso: EventHandler<String>) -> Element {
    let servicos = use_context::<Servicos>();

    // Guardado para avisar o JavaScript quando a tela sair (ele espera no `recv`).
    let ligado = use_hook(|| Rc::new(Cell::new(None::<document::Eval>)));
    let mut comentando = use_signal(|| None::<Comentando>);
    // Por que o último "Comentar" do diálogo não entrou.
    let mut recusa = use_signal(|| None::<String>);

    use_future({
        let cofre = servicos.cofre.clone();
        let ligado = ligado.clone();
        let caminho = caminho.clone();
        move || {
            let cofre = cofre.clone();
            let ligado = ligado.clone();
            let caminho = caminho.clone();
            async move {
                let mut canal = document::eval(SCRIPT);
                ligado.set(Some(canal));
                while let Ok(mensagem) = canal.recv::<serde_json::Value>().await {
                    let Ok(pedido) = serde_json::from_value::<Pedido>(mensagem) else {
                        continue;
                    };
                    let carimbo = chrono::Local::now().format("%Y-%m-%d %H%M%S").to_string();
                    let comentario = match &pedido {
                        Pedido::Comentar(c) => Some(c.clone()),
                        _ => None,
                    };
                    let (resposta, aviso) = responder(pedido, &cofre, &caminho, &carimbo);
                    if resposta.is_none() && comentario.is_some() {
                        recusa.set(None);
                        comentando.set(comentario);
                    }
                    if let Some(aviso) = aviso {
                        on_aviso.call(aviso);
                    }
                    if let Some(resposta) = resposta {
                        // Sem resposta o JavaScript desiste sozinho; nada do texto se perde.
                        let _ = canal.send(resposta);
                    }
                }
            }
        }
    });

    use_drop({
        let ligado = ligado.clone();
        move || {
            let _ = document::eval(DESLIGAR);
            if let Some(canal) = ligado.get() {
                let _ = canal.send(serde_json::json!({ "fim": true }));
            }
        }
    });

    let dialogo = match comentando.read().clone() {
        None => rsx! {},
        Some(pedido) => {
            let trecho = trecho_de(&pedido);
            let autor = servicos.arquivos.autor();
            let arquivos = servicos.arquivos.clone();
            let caminho = caminho.clone();
            let canal = ligado.clone();
            let desistir = ligado.clone();
            let id = pedido.id;
            rsx! {
                DialogoComentario {
                    trecho,
                    autor,
                    aviso: recusa.read().clone().unwrap_or_default(),
                    on_digitar: move |_| {
                        if recusa.peek().is_some() {
                            recusa.set(None);
                        }
                    },
                    on_cancelar: move |_| {
                        comentando.set(None);
                        if let Some(canal) = desistir.get() {
                            let _ = canal
                                .send(Resposta {
                                    id,
                                    m: None,
                                    nome: None,
                                });
                        }
                    },
                    on_ok: move |(comentario, nome): (String, String)| {
                        if nome.trim() != arquivos.autor()
                            && let Err(e) = arquivos.salvar_autor(&nome)
                        {
                            on_aviso.call(e);
                        }
                        let hoje = chrono::Local::now().date_naive();
                        match gravar_comentario(&pedido, &caminho, &comentario, &nome, hoje) {
                            Ok(resposta) => {
                                comentando.set(None);
                                if let Some(canal) = canal.get() {
                                    let _ = canal.send(resposta);
                                }
                            }
                            Err(motivo) => recusa.set(Some(motivo)),
                        }
                    },
                }
            }
        }
    };

    rsx! {
        div { class: "barra-area",
            div { class: "barra", role: "toolbar", "aria-label": "Formatação",
                div { class: "faixa", "data-faixa": "principal",
                    button {
                        r#type: "button",
                        "data-cmd": "mais",
                        "aria-label": "Inserir bloco",
                        "aria-expanded": "false",
                        {desenho(MAIS)}
                    }
                    button {
                        r#type: "button",
                        class: "letras",
                        "data-cmd": "marcas",
                        "aria-label": "Formatar o texto",
                        "Aa"
                    }
                    button {
                        r#type: "button",
                        "data-cmd": "virar",
                        "aria-label": "Transformar em",
                        "aria-expanded": "false",
                        {desenho(VIRAR)}
                    }
                    button {
                        r#type: "button",
                        "data-cmd": "imagem",
                        "aria-label": "Inserir imagem",
                        {desenho(IMAGEM)}
                    }
                    button {
                        r#type: "button",
                        "data-cmd": "desfazer",
                        "aria-label": "Desfazer",
                        {desenho(DESFAZER)}
                    }
                    button {
                        r#type: "button",
                        "data-cmd": "refazer",
                        "aria-label": "Refazer",
                        {desenho(REFAZER)}
                    }
                    button {
                        r#type: "button",
                        "data-acao": "recuar",
                        "aria-label": "Diminuir o recuo",
                        {desenho(RECUAR)}
                    }
                    button {
                        r#type: "button",
                        "data-acao": "avancar",
                        "aria-label": "Aumentar o recuo",
                        {desenho(AVANCAR)}
                    }
                }
                div { class: "faixa", "data-faixa": "marcas", hidden: true,
                    button {
                        r#type: "button",
                        "data-cmd": "principal",
                        "aria-label": "Voltar aos blocos",
                        {desenho(VOLTAR)}
                    }
                    button {
                        r#type: "button",
                        "data-cmd": "comentar",
                        "aria-label": "Comentar",
                        {desenho(COMENTAR)}
                    }
                    button { r#type: "button", class: "letras negrito", "data-acao": "negrito", "aria-label": "Negrito", "B" }
                    button { r#type: "button", class: "letras italico", "data-acao": "italico", "aria-label": "Itálico", "I" }
                    button { r#type: "button", class: "letras sublinhado", "data-acao": "sublinhado", "aria-label": "Sublinhado", "U" }
                    button { r#type: "button", class: "letras tachado", "data-acao": "tachado", "aria-label": "Tachado", "S" }
                    button { r#type: "button", class: "letras mono", "data-acao": "codigo", "aria-label": "Código", "</>" }
                    button { r#type: "button", class: "letras", "data-acao": "marca", "aria-label": "Marca-texto",
                        span { class: "marcado", "ab" }
                    }
                    button { r#type: "button", "data-acao": "link", "aria-label": "Link", {desenho(LINK)} }
                    button { r#type: "button", class: "letras mono", "data-acao": "link-interno", "aria-label": "Link para outra nota", "[[ ]]" }
                    button { r#type: "button", class: "letras mono", "data-acao": "equacao", "aria-label": "Equação", "$x$" }
                }
                button {
                    r#type: "button",
                    class: "fecha-teclado",
                    "data-cmd": "teclado",
                    "aria-label": "Fechar o teclado",
                    {desenho(TECLADO)}
                }
            }
            {painel("mais", "Inserir", &INSERIR)}
            {painel("virar", "Transformar em", &VIRAR_EM)}
        }
        {dialogo}
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

    fn cofre() -> (tempfile::TempDir, Cofre) {
        let t = tempfile::tempdir().unwrap();
        let c = Cofre::abrir(t.path().join("Cofre")).unwrap();
        (t, c)
    }

    fn pede(json: serde_json::Value, cofre: &Cofre) -> (Option<Resposta>, Option<String>) {
        let pedido = serde_json::from_value(json).expect("pedido do barra.js");
        responder(pedido, cofre, "Nota.md", "2026-12-29 101500")
    }

    #[test]
    fn todo_botao_tem_uma_acao_que_existe() {
        for (acao, _, _) in INSERIR.iter().chain(&VIRAR_EM) {
            assert!(Acao::de_codigo(acao).is_some(), "{acao}");
        }
    }

    #[test]
    fn a_acao_volta_como_troca_em_utf16() {
        let (_t, c) = cofre();
        let (r, aviso) = pede(
            serde_json::json!({"t": "acao", "id": 7, "a": "negrito", "texto": "🦀 oi", "ini": 3, "fim": 5}),
            &c,
        );
        assert_eq!(aviso, None);
        let r = r.unwrap();
        assert_eq!(r.id, 7);
        assert_eq!(
            serde_json::to_value(&r).unwrap(),
            serde_json::json!({"id": 7, "nome": null,
                "m": {"ini": 3, "fim": 5, "novo": "**oi**", "sini": 5, "sfim": 7}})
        );
        // Código desconhecido: responde sem mudança (o JavaScript não fica esperando).
        let (r, _) = pede(
            serde_json::json!({"t": "acao", "id": 8, "a": "nada", "texto": "a", "ini": 0, "fim": 0}),
            &c,
        );
        assert_eq!(r.unwrap().m, None);
    }

    #[test]
    fn aviso_do_javascript_vai_para_a_tela() {
        let (_t, c) = cofre();
        let (r, aviso) = pede(serde_json::json!({"t": "aviso", "msg": "grande"}), &c);
        assert_eq!((r, aviso.as_deref()), (None, Some("grande")));
    }

    #[test]
    fn comentar_confere_antes_do_dialogo_e_grava_depois() {
        let (_t, c) = cofre();
        // Sem seleção: recusa já, com o motivo.
        let (r, aviso) = pede(
            serde_json::json!({"t": "comentar", "id": 4, "texto": "um dois", "ini": 0, "fim": 0}),
            &c,
        );
        assert_eq!(r.unwrap().m, None);
        assert!(aviso.unwrap().contains("Selecione"));
        // Pode: nada a responder até o diálogo.
        let pedido =
            serde_json::json!({"t": "comentar", "id": 5, "texto": "um dois", "ini": 3, "fim": 7});
        let (r, aviso) = pede(pedido, &c);
        assert_eq!((r, aviso), (None, None));
        let c = Comentando {
            id: 5,
            texto: "um dois".into(),
            ini: 3,
            fim: 7,
        };
        assert_eq!(trecho_de(&c), "dois");
        let dia = chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let r = gravar_comentario(&c, "Nota.md", "ver", "Ana", dia).unwrap();
        assert_eq!(r.m.unwrap().novo, "==dois==%%Ana 2026-12-30: ver%%");
        // Recusa depois de escrever: nenhuma resposta para o JavaScript (o diálogo fica).
        let motivo = gravar_comentario(&c, "Nota.md", "  ", "", dia).unwrap_err();
        assert!(motivo.contains("vazio"));
    }

    #[test]
    fn imagem_grava_no_cofre_insere_e_nunca_sobrescreve() {
        let (_t, c) = cofre();
        let pedido = serde_json::json!({"t": "imagem", "id": 2, "texto": "oi", "ini": 2, "fim": 2,
            "dados": PNG, "reduzida": true});
        let (r, aviso) = pede(pedido.clone(), &c);
        assert!(aviso.unwrap().contains("reduzida"));
        let r = r.unwrap();
        let nome = "Imagem 2026-12-29 101500.png";
        assert_eq!(r.nome.as_deref(), Some(nome));
        assert_eq!(r.m.unwrap().novo, format!("\n![[{nome}]]\n"));
        assert!(c.raiz().join(nome).is_file());
        let (r, _) = pede(pedido, &c);
        assert_eq!(
            r.unwrap().nome.as_deref(),
            Some("Imagem 2026-12-29 101500 2.png")
        );
        // Recusada: aviso, e nada a inserir.
        let (r, aviso) = pede(
            serde_json::json!({"t": "imagem", "id": 3, "texto": "", "ini": 0, "fim": 0, "dados": "Zm9v"}),
            &c,
        );
        assert_eq!(r.unwrap().m, None);
        assert!(aviso.unwrap().contains("formato"));
    }

    #[test]
    fn a_leitura_mostra_a_imagem_que_a_barra_gravou() {
        use crate::logica::leitura::MundoDoCofre;
        use crate::logica::markdown;

        let (_t, c) = cofre();
        c.criar_pasta("", "Pasta").unwrap();
        let (r, _) = pede(
            serde_json::json!({"t": "imagem", "id": 1, "texto": "", "ini": 0, "fim": 0, "dados": PNG}),
            &c,
        );
        let texto = r.unwrap().m.unwrap().novo;
        for nota in ["Nota.md", "Pasta/Nota.md"] {
            let pagina = markdown::renderizar(&texto, nota, &MundoDoCofre::novo(&c));
            assert!(
                pagina.html.contains("src=\"data:image/png;base64,iVBOR"),
                "{}",
                pagina.html
            );
        }
    }
}
