//! Markdown -> HTML SEGURO para a tela de Leitura (sem Dioxus; testa no Windows).
//!
//! Por que não usar o gerador de HTML da `pulldown-cmark`: as notas chegarão pelo sync de outro
//! aparelho, e a WebView tem ponte para o Rust. Todo o HTML sai daqui, de uma lista fixa de
//! tags e atributos, e o que vem da nota nunca vira marcação:
//!
//! - HTML cru (`Html` e `InlineHtml`) vira **texto escapado**;
//! - texto, `alt` e nomes são escapados (`& < > " '`);
//! - nenhum `href` é gerado: um link é um `<a data-a="N">` sem endereço, e o destino real fica
//!   na lista `alvos` do Rust (a WebView nunca navega para lugar nenhum);
//! - só `http(s)` é aceito como endereço externo; qualquer outro esquema (`javascript:`, `data:`,
//!   `vbscript:`, `file:`...) é descartado, em qualquer caixa e com espaços ou controles no meio;
//! - imagem só vem do cofre (quem sabe é o `Mundo`) e entra como `data:` gerado por nós.
//!
//! Além do Markdown comum, três coisas que a barra de formatação escreve e o Obsidian entende:
//! callout (`> [!tipo] Título`, que com `-` ou `+` recolhe), marca-texto `==x==` e o par exato
//! `<u>` / `</u>` (sem atributo nenhum; qualquer outro HTML segue virando texto).
//!
//! A caixa de tarefa é um `<span data-t="N">`; `Pagina::tarefas[N].byte` é o lugar exato do
//! `[ ]` / `[x]` no texto, para a tela trocar só aquele par de colchetes.
//!
//! Os três blocos de docs/bruno/PLANO-BLOCOS.md (só de leitura: a nota continua um `.md` comum):
//!
//! - `%%comentário%%` some (ver `comentarios.rs`); preso a um `==trecho==` vira número e cartão
//!   (`data-c` abre, `data-r` resolve: `Pagina::comentarios[N]`);
//! - `> [!multi-column]` é uma moldura sem título e sem ícone; no celular as colunas empilham;
//! - parágrafo que é só link `http(s)` vira cartão (ver `cartoes.rs`), sem buscar nada.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use chrono::Datelike;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};

use super::cartoes;
use super::comentarios::{self, Ancorado, Filtrado, Meta};

/// O que o Markdown precisa saber do cofre (separado para testar sem disco).
pub trait Mundo {
    /// Caminho da nota (com `.md`) a que `alvo` se refere, ou `None` se não existe. `alvo` é
    /// um nome ou caminho **sem** `.md` e sem `#cabeçalho`; `de` é a nota que contém o link.
    fn nota(&self, alvo: &str, de: &str) -> Option<String>;
    /// A imagem como URI `data:` se for um arquivo de imagem **de dentro do cofre**; `None`
    /// para qualquer outra coisa (fora do cofre, grande demais, não é imagem).
    fn imagem(&self, origem: &str, de: &str) -> Option<String>;
}

/// Para onde um toque em link leva.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Alvo {
    /// Abrir esta nota no app (caminho relativo ao cofre, com `.md`).
    Nota(String),
    /// Abrir no navegador do sistema (sempre `http://` ou `https://`).
    Web(String),
}

/// Uma caixa de tarefa da nota.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tarefa {
    /// Posição (em bytes) do `[` do `[ ]` / `[x]` no texto lido.
    pub byte: usize,
    pub marcada: bool,
}

/// O resultado: o HTML e as tabelas que os `data-a` e `data-t` do HTML indexam.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Pagina {
    pub html: String,
    pub alvos: Vec<Alvo>,
    pub tarefas: Vec<Tarefa>,
    /// Os comentários presos a um trecho, em ordem (os `data-c` e `data-r`).
    pub comentarios: Vec<Ancorado>,
    /// A marca do texto de que a página saiu (vai no `data-v` de cada "Resolver").
    pub versao: u64,
}

/// A marca de um texto: um "Resolver" tocado numa página velha não vale no texto novo, em que o
/// mesmo número já é de outro comentário.
pub fn versao(texto: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    texto.hash(&mut h);
    h.finish()
}

/// Escapa texto para HTML (também serve dentro de atributo entre aspas).
pub fn escapar(texto: &str) -> String {
    let mut s = String::with_capacity(texto.len() + 8);
    for c in texto.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            '\'' => s.push_str("&#39;"),
            _ => s.push(c),
        }
    }
    s
}

/// O esquema de um destino (`javascript`, `http`...) em minúsculas, ou `None` se é um caminho
/// relativo. Tira controles e espaços de dentro antes de olhar (o navegador ignora tabulação e
/// quebra de linha no meio do esquema). Dois-pontos antes de qualquer `/`, `?` ou `#` conta
/// como esquema, mesmo que mal formado (vira `"?"`, que nunca é aceito).
pub fn esquema(destino: &str) -> Option<String> {
    let limpo: String = destino
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect();
    let fim = limpo.find([':', '/', '?', '#'])?;
    if limpo.as_bytes()[fim] != b':' {
        return None;
    }
    let e = &limpo[..fim];
    let bem_formado = e.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && e.chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    Some(if bem_formado {
        e.to_ascii_lowercase()
    } else {
        "?".to_string()
    })
}

/// O endereço externo aceito (`http`/`https` com algo depois), pronto para abrir; `None` para o
/// resto. Espaço no meio vira `%20`; controle no meio rejeita.
pub fn url_web(destino: &str) -> Option<String> {
    let d = destino.trim();
    if d.chars().any(char::is_control) {
        return None;
    }
    match esquema(d)?.as_str() {
        "http" | "https" => {}
        _ => return None,
    }
    let minusculo = d.to_ascii_lowercase();
    let resto = minusculo
        .strip_prefix("https://")
        .or_else(|| minusculo.strip_prefix("http://"))?;
    if resto.is_empty() || resto.starts_with('/') {
        return None;
    }
    Some(d.replace(' ', "%20"))
}

/// O "endereço" curto para mostrar ao lado do texto do link (`exemplo.com`).
fn host_de(url: &str) -> String {
    let sem_esquema = url.split_once("://").map_or(url, |(_, r)| r);
    let autoridade = sem_esquema
        .split(['/', '\\', '?', '#'])
        .next()
        .unwrap_or(sem_esquema);
    let host = autoridade.rsplit('@').next().unwrap_or(autoridade);
    cartoes::encurtar_servidor(host)
}

fn valor_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// `%20` -> espaço (sequência inválida fica como está; bytes que não formam UTF-8 viram `�`).
pub fn decodificar_percentual(s: &str) -> String {
    let b = s.as_bytes();
    let mut saida = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(a), Some(c)) = (valor_hex(b[i + 1]), valor_hex(b[i + 2]))
        {
            saida.push(a * 16 + c);
            i += 3;
            continue;
        }
        saida.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&saida).into_owned()
}

/// Tira `#âncora`, `^bloco` e `?consulta` do fim de um destino.
fn sem_ancora(s: &str) -> &str {
    s.split(['#', '^', '?']).next().unwrap_or(s)
}

fn sem_md(s: &str) -> &str {
    let t = s.trim();
    if t.len() > 3 && t.to_ascii_lowercase().ends_with(".md") {
        &t[..t.len() - 3]
    } else {
        t
    }
}

/// O que um link vira.
enum Destino {
    Nota(String),
    /// Nota que não existe no cofre.
    Faltando,
    Web(String),
    /// Descartado: fica só o texto.
    Nenhum,
}

fn classificar(tipo: LinkType, destino: &str, de: &str, mundo: &dyn Mundo) -> Destino {
    if let Some(e) = esquema(destino) {
        return match (e.as_str(), url_web(destino)) {
            ("http" | "https", Some(u)) => Destino::Web(u),
            _ => Destino::Nenhum,
        };
    }
    let eh_wiki = matches!(tipo, LinkType::WikiLink { .. });
    let sem = sem_ancora(destino);
    let decodificado = decodificar_percentual(sem);
    let alvo = sem_md(&decodificado);
    if alvo.is_empty() {
        return Destino::Nenhum; // `[[#cabeçalho]]`, `[x](#ancora)`
    }
    // Link comum só vale para nota: `Nota.md`. Wiki aceita nome sem extensão.
    if !eh_wiki && !decodificado.trim().to_ascii_lowercase().ends_with(".md") {
        return Destino::Nenhum;
    }
    match mundo.nota(alvo, de) {
        Some(c) => Destino::Nota(c),
        None => Destino::Faltando,
    }
}

/// Nome do arquivo de um destino de imagem, para o texto "imagem: nome".
fn nome_da_imagem(destino: &str) -> String {
    let sem = decodificar_percentual(sem_ancora(destino.trim()));
    let ultimo = sem.rsplit('/').next().unwrap_or(&sem).trim();
    ultimo.to_string()
}

/// Só letras, números e `+-_#.` da linguagem de um bloco de código (vai para um `class`).
fn linguagem(info: &str) -> String {
    info.split(|c: char| c.is_whitespace() || c == '{' || c == ',')
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "+-_#.".contains(*c))
        .take(24)
        .collect()
}

fn classe_alinhamento(a: Alignment) -> &'static str {
    match a {
        Alignment::None => "",
        Alignment::Left => " class=\"a-e\"",
        Alignment::Center => " class=\"a-c\"",
        Alignment::Right => " class=\"a-d\"",
    }
}

struct ImagemAberta {
    destino: String,
    alt: String,
    /// Imagens dentro do texto alternativo de outra: só conta a profundidade.
    fundo: u32,
}

/// O começo `> [!tipo]-` de um callout, achado no texto da nota.
struct Callout {
    cor: &'static str,
    nome: &'static str,
    /// `Some(aberto)` quando o título recolhe o corpo.
    recolhe: Option<bool>,
    /// Onde o título começa e onde a primeira linha acaba (bytes na nota).
    titulo: Range<usize>,
    /// Onde a citação começa.
    inicio: usize,
    /// É um `[!multi-column]`.
    colunas: bool,
}

/// A cor (classe) e o nome de cada tipo de callout do Obsidian; tipo desconhecido é nota.
fn tipo_de_callout(tipo: &str) -> (&'static str, &'static str) {
    match tipo.to_ascii_lowercase().as_str() {
        "info" => ("azul", "Informação"),
        "todo" => ("azul", "A fazer"),
        "abstract" | "summary" | "tldr" => ("ciano", "Resumo"),
        "tip" | "hint" => ("ciano", "Dica"),
        "important" => ("ciano", "Importante"),
        "success" | "check" | "done" => ("verde", "Feito"),
        "question" | "help" | "faq" => ("laranja", "Pergunta"),
        "warning" | "caution" | "attention" => ("laranja", "Aviso"),
        "failure" | "fail" | "missing" => ("vermelho", "Falha"),
        "danger" | "error" => ("vermelho", "Perigo"),
        "bug" => ("vermelho", "Bug"),
        "example" => ("roxo", "Exemplo"),
        "quote" | "cite" => ("cinza", "Citação"),
        _ => ("azul", "Nota"),
    }
}

/// Se a citação que começa em `inicio` é um callout.
fn achar_callout(fonte: &str, inicio: usize) -> Option<Callout> {
    let resto = fonte.get(inicio..)?;
    let linha = resto.split('\n').next().unwrap_or(resto);
    let fim = inicio + linha.len();
    let depois = linha.trim_start().strip_prefix('>')?.trim_start();
    let (tipo, depois) = depois.strip_prefix("[!")?.split_once(']')?;
    if tipo.is_empty()
        || !tipo
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    let (recolhe, depois) = match depois.strip_prefix('-') {
        Some(d) => (Some(false), d),
        None => match depois.strip_prefix('+') {
            Some(d) => (Some(true), d),
            None => (None, depois),
        },
    };
    if !depois.is_empty() && !depois.starts_with(char::is_whitespace) {
        return None;
    }
    let (cor, nome) = tipo_de_callout(tipo);
    Some(Callout {
        cor,
        nome,
        recolhe,
        titulo: fim - depois.trim_start().len()..fim,
        inicio,
        colunas: tipo.eq_ignore_ascii_case("multi-column"),
    })
}

/// Onde começam os `[!multi-column]` que têm ao menos um callout filho direto. Sem filho, é um
/// callout comum.
fn molduras(fonte: &str, eventos: &[(Event<'_>, Range<usize>)]) -> HashSet<usize> {
    let mut achadas = HashSet::new();
    // Um nível por bloco aberto: onde começa, se é uma moldura em potencial.
    let mut abertos: Vec<Option<usize>> = Vec::new();
    for (i, (evento, faixa)) in eventos.iter().enumerate() {
        match evento {
            Event::Start(tag) => {
                let callout = (matches!(tag, Tag::BlockQuote(_))
                    && matches!(eventos.get(i + 1), Some((Event::Start(Tag::Paragraph), _))))
                .then(|| achar_callout(fonte, faixa.start))
                .flatten();
                if callout.is_some()
                    && let Some(Some(pai)) = abertos.last()
                {
                    achadas.insert(*pai);
                }
                abertos.push(callout.filter(|c| c.colunas).map(|c| c.inicio));
            }
            Event::End(_) => {
                abertos.pop();
            }
            _ => {}
        }
    }
    achadas
}

struct Renderizador<'a> {
    fonte: &'a str,
    de: &'a str,
    mundo: &'a dyn Mundo,
    saida: String,
    /// Saídas guardadas enquanto uma nota de rodapé é escrita à parte.
    guardadas: Vec<String>,
    alvos: Vec<Alvo>,
    tarefas: Vec<Tarefa>,
    /// O que escrever quando o link aberto terminar.
    fecho_link: Vec<String>,
    imagem: Option<ImagemAberta>,
    alinhamentos: Vec<Alignment>,
    coluna: usize,
    no_cabecalho: bool,
    numeros: HashMap<String, usize>,
    definicoes: Vec<(usize, String)>,
    rodape_atual: Option<usize>,
    /// Um callout esperando o seu primeiro parágrafo para começar.
    callout: Option<Callout>,
    /// O fechamento de cada citação aberta.
    citacoes: Vec<&'static str>,
    /// Dentro do primeiro parágrafo de um callout: onde a linha do título acaba.
    cabecalho: Option<usize>,
    corpo_no_cabecalho: bool,
    /// `<u>` abertos, fechados no fim do bloco se sobrarem.
    sublinhados: usize,
    /// Os `==` que têm par: posição -> (abre, posição do par).
    marcas: HashMap<usize, (bool, usize)>,
    literal: bool,
    /// O `==` que abre e o que fecha cada trecho comentado -> número do comentário.
    comentado_abre: HashMap<usize, usize>,
    comentado_fecha: HashMap<usize, usize>,
    /// O HTML do cartão de cada comentário, e os que esperam o fim do bloco.
    cartoes_comentario: Vec<String>,
    a_mostrar: Vec<usize>,
    na_tabela: bool,
    molduras: HashSet<usize>,
}

impl<'a> Renderizador<'a> {
    fn novo(fonte: &'a str, de: &'a str, mundo: &'a dyn Mundo) -> Self {
        Self {
            fonte,
            de,
            mundo,
            saida: String::new(),
            guardadas: Vec::new(),
            alvos: Vec::new(),
            tarefas: Vec::new(),
            fecho_link: Vec::new(),
            imagem: None,
            alinhamentos: Vec::new(),
            coluna: 0,
            no_cabecalho: false,
            numeros: HashMap::new(),
            definicoes: Vec::new(),
            rodape_atual: None,
            callout: None,
            citacoes: Vec::new(),
            cabecalho: None,
            corpo_no_cabecalho: false,
            sublinhados: 0,
            marcas: HashMap::new(),
            literal: false,
            comentado_abre: HashMap::new(),
            comentado_fecha: HashMap::new(),
            cartoes_comentario: Vec::new(),
            a_mostrar: Vec::new(),
            na_tabela: false,
            molduras: HashSet::new(),
        }
    }

    /// Os cartões dos comentários do bloco que acabou (numa tabela, só depois dela).
    fn soltar_comentarios(&mut self) {
        if self.na_tabela {
            return;
        }
        for n in self.a_mostrar.drain(..) {
            self.saida.push_str(&self.cartoes_comentario[n]);
        }
    }

    fn numero(&mut self, nome: &str) -> usize {
        let proximo = self.numeros.len() + 1;
        *self.numeros.entry(nome.to_string()).or_insert(proximo)
    }

    fn texto(&mut self, s: &str) {
        self.saida.push_str(&escapar(s));
    }

    fn evento(&mut self, evento: Event<'_>, faixa: Range<usize>) {
        if let Some(callout) = self.callout.take() {
            if matches!(evento, Event::Start(Tag::Paragraph)) {
                self.abrir_callout(callout);
                return;
            }
            // A primeira linha não é um parágrafo (virou título, tabela...): é citação comum.
            self.saida.push_str("<blockquote>\n");
            self.citacoes.push("</blockquote>\n");
        }
        if let Some(fim) = self.cabecalho {
            match evento {
                Event::End(TagEnd::Paragraph) => {
                    self.cabecalho = None;
                    if !self.corpo_no_cabecalho {
                        return;
                    }
                }
                Event::SoftBreak | Event::HardBreak if !self.corpo_no_cabecalho => {
                    self.corpo_no_cabecalho = true;
                    self.saida.push_str("<p>");
                    return;
                }
                // O resto da linha do título já foi escrito dentro dele.
                _ if faixa.start < fim => return,
                _ => {}
            }
        }
        if self.imagem.is_some() {
            self.dentro_da_imagem(evento);
            return;
        }
        // Um bloco novo (uma lista dentro do item, por exemplo): os cartões vêm antes dele.
        if matches!(
            evento,
            Event::Rule
                | Event::Start(
                    Tag::Paragraph
                        | Tag::Heading { .. }
                        | Tag::BlockQuote(_)
                        | Tag::CodeBlock(_)
                        | Tag::HtmlBlock
                        | Tag::List(_)
                        | Tag::Item
                        | Tag::Table(_)
                        | Tag::FootnoteDefinition(_)
                        | Tag::DefinitionList
                )
        ) {
            self.soltar_comentarios();
        }
        match evento {
            Event::Start(Tag::BlockQuote(_)) => match achar_callout(self.fonte, faixa.start) {
                Some(callout) => self.callout = Some(callout),
                None => {
                    self.saida.push_str("<blockquote>\n");
                    self.citacoes.push("</blockquote>\n");
                }
            },
            Event::Start(tag) => self.abrir(tag),
            Event::End(fim) => self.fechar(fim),
            Event::Text(s) => self.texto_da_nota(&s, faixa),
            // Só o par exato; com atributo é HTML cru como qualquer outro.
            Event::InlineHtml(s) if &*s == "<u>" => {
                self.sublinhados += 1;
                self.saida.push_str("<u>");
            }
            Event::InlineHtml(s) if &*s == "</u>" && self.sublinhados > 0 => {
                self.sublinhados -= 1;
                self.saida.push_str("</u>");
            }
            Event::Code(s) => {
                self.saida.push_str("<code>");
                self.texto(&s);
                self.saida.push_str("</code>");
            }
            // HTML cru da nota: NUNCA vira marcação, só texto.
            Event::Html(s) | Event::InlineHtml(s) => self.texto(&s),
            Event::InlineMath(s) | Event::DisplayMath(s) => {
                self.saida.push_str("<code>");
                self.texto(&s);
                self.saida.push_str("</code>");
            }
            Event::FootnoteReference(nome) => {
                let n = self.numero(&nome);
                self.saida
                    .push_str(&format!("<sup class=\"nota-rodape\">{n}</sup>"));
            }
            Event::SoftBreak => self.saida.push('\n'),
            Event::HardBreak => self.saida.push_str("<br>\n"),
            Event::Rule => self.saida.push_str("<hr>\n"),
            Event::TaskListMarker(marcada) => {
                let i = self.tarefas.len();
                self.tarefas.push(Tarefa {
                    byte: faixa.start,
                    marcada,
                });
                self.saida.push_str(&format!(
                    "<span class=\"caixa\" role=\"checkbox\" tabindex=\"0\" aria-checked=\"{marcada}\" data-t=\"{i}\"></span>"
                ));
            }
        }
    }

    /// Texto da nota, com os `==marca-texto==` que têm par (ver `achar_marcas`).
    fn texto_da_nota(&mut self, s: &str, faixa: Range<usize>) {
        if self.literal || self.marcas.is_empty() || self.fonte.get(faixa.clone()) != Some(s) {
            self.texto(s);
            return;
        }
        let mut feito = 0;
        for (p, _) in s.match_indices("==") {
            let lugar = faixa.start + p;
            let Some(&(abre, _)) = self.marcas.get(&lugar) else {
                continue;
            };
            self.texto(&s[feito..p]);
            if abre {
                match self.comentado_abre.get(&lugar) {
                    Some(n) => self
                        .saida
                        .push_str(&format!("<mark class=\"comentado\" data-c=\"{n}\">")),
                    None => self.saida.push_str("<mark>"),
                }
            } else {
                self.saida.push_str("</mark>");
                if let Some(&n) = self.comentado_fecha.get(&lugar) {
                    self.saida.push_str(&format!(
                        "<span class=\"num-comentario\" role=\"button\" tabindex=\"0\" data-c=\"{n}\">{}</span>",
                        n + 1
                    ));
                    self.a_mostrar.push(n);
                }
            }
            feito = p + 2;
        }
        self.texto(&s[feito..]);
    }

    /// Fecha o que um bloco deixou aberto (`<u>` sem par, por exemplo).
    fn fechar_soltos(&mut self) {
        for _ in 0..std::mem::take(&mut self.sublinhados) {
            self.saida.push_str("</u>");
        }
    }

    /// `[!multi-column]`: sem título nem ícone; o título escrito aparece.
    fn abrir_moldura(&mut self, c: Callout) {
        let fonte = self.fonte;
        let texto = fonte[c.titulo.clone()].trim_end();
        let fecho = match (c.recolhe, texto.is_empty()) {
            (_, true) => {
                self.saida.push_str("<div class=\"colunas\">");
                "</div></div>\n"
            }
            (None, false) => {
                self.saida
                    .push_str("<div class=\"colunas\"><div class=\"colunas-titulo\">");
                self.titulo_do_callout(texto, c.titulo.start);
                self.saida.push_str("</div>");
                "</div></div>\n"
            }
            (Some(aberto), false) => {
                let aberto = if aberto { " open=\"\"" } else { "" };
                self.saida.push_str(&format!(
                    "<details class=\"colunas\"{aberto}><summary class=\"colunas-titulo\">"
                ));
                self.titulo_do_callout(texto, c.titulo.start);
                self.saida.push_str("</summary>");
                "</div></details>\n"
            }
        };
        self.saida.push_str("\n<div class=\"colunas-corpo\">");
        self.soltar_comentarios();
        self.citacoes.push(fecho);
        self.cabecalho = Some(c.titulo.end);
        self.corpo_no_cabecalho = false;
    }

    fn abrir_callout(&mut self, c: Callout) {
        if c.colunas && self.molduras.contains(&c.inicio) {
            self.abrir_moldura(c);
            return;
        }
        let (tag, titulo, aberto) = match c.recolhe {
            Some(true) => ("details", "summary", " open=\"\""),
            Some(false) => ("details", "summary", ""),
            None => ("div", "div", ""),
        };
        self.saida.push_str(&format!(
            "<{tag} class=\"callout callout-{}\"{aberto}><{titulo} class=\"callout-titulo\">",
            c.cor
        ));
        let fonte = self.fonte;
        let texto = fonte[c.titulo.clone()].trim_end();
        if texto.is_empty() {
            self.texto(c.nome);
        } else {
            self.titulo_do_callout(texto, c.titulo.start);
        }
        self.saida
            .push_str(&format!("</{titulo}>\n<div class=\"callout-corpo\">"));
        self.soltar_comentarios();
        self.citacoes.push(if c.recolhe.is_some() {
            "</div></details>\n"
        } else {
            "</div></div>\n"
        });
        self.cabecalho = Some(c.titulo.end);
        self.corpo_no_cabecalho = false;
    }

    /// Só o que é de dentro da linha: um título nunca abre bloco nem cria caixa de tarefa.
    /// A letra posta na frente faz do título um parágrafo: `1. a`, `- x`, `---` e HTML no
    /// começo aparecem como foram escritos.
    /// `inicio` é onde o título está na nota (para o marca-texto e os comentários dele).
    fn titulo_do_callout(&mut self, titulo: &str, inicio: usize) {
        let opcoes = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_WIKILINKS;
        let mut sobra = 2;
        let paragrafo = format!("x {titulo}");
        for (mut evento, faixa) in Parser::new_ext(&paragrafo, opcoes).into_offset_iter() {
            let mut comeco = faixa.start;
            if sobra > 0
                && let Event::Text(t) = &evento
            {
                let corte = sobra.min(t.len());
                sobra -= corte;
                comeco += corte;
                evento = Event::Text(t[corte..].to_string().into());
            }
            let de_linha = matches!(
                evento,
                Event::Text(_)
                    | Event::Code(_)
                    | Event::InlineHtml(_)
                    | Event::Start(
                        Tag::Emphasis
                            | Tag::Strong
                            | Tag::Strikethrough
                            | Tag::Link { .. }
                            | Tag::Image { .. }
                    )
                    | Event::End(
                        TagEnd::Emphasis
                            | TagEnd::Strong
                            | TagEnd::Strikethrough
                            | TagEnd::Link
                            | TagEnd::Image
                    )
            );
            if de_linha {
                // Do parágrafo de mentira (`x ` na frente) de volta para a nota.
                let na_nota = |p: usize| inicio + p.saturating_sub(2);
                self.evento(evento, na_nota(comeco)..na_nota(faixa.end));
            }
        }
        self.fechar_soltos();
    }

    /// Enquanto uma imagem está aberta só interessa o texto dela (vira o `alt`).
    fn dentro_da_imagem(&mut self, evento: Event<'_>) {
        let Some(img) = self.imagem.as_mut() else {
            return;
        };
        match evento {
            Event::Text(s) | Event::Code(s) | Event::Html(s) | Event::InlineHtml(s) => {
                img.alt.push_str(&s)
            }
            Event::Start(Tag::Image { .. }) => img.fundo += 1,
            Event::End(TagEnd::Image) if img.fundo > 0 => img.fundo -= 1,
            Event::End(TagEnd::Image) => {
                let img = self.imagem.take().expect("imagem aberta");
                self.fim_da_imagem(&img);
            }
            Event::SoftBreak | Event::HardBreak => img.alt.push(' '),
            _ => {}
        }
    }

    fn fim_da_imagem(&mut self, img: &ImagemAberta) {
        let nome = nome_da_imagem(&img.destino);
        let dentro = if esquema(&img.destino).is_some() {
            None
        } else {
            let origem = decodificar_percentual(sem_ancora(img.destino.trim()));
            self.mundo.imagem(&origem, self.de)
        };
        match dentro {
            Some(uri) => self.saida.push_str(&format!(
                "<img class=\"imagem\" src=\"{}\" alt=\"{}\">",
                escapar(&uri),
                escapar(&img.alt)
            )),
            None => {
                let rotulo = if nome.is_empty() {
                    "imagem".to_string()
                } else {
                    format!("imagem: {nome}")
                };
                self.saida.push_str(&format!(
                    "<span class=\"imagem-fora\">{}</span>",
                    escapar(&rotulo)
                ));
            }
        }
    }

    fn abrir(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => self.saida.push_str("<p>"),
            Tag::Heading { level, .. } => {
                let n = level as usize;
                self.saida.push_str(&format!("<h{n}>"));
            }
            // Tratada em `evento` (precisa do lugar na nota).
            Tag::BlockQuote(_) => {}
            Tag::CodeBlock(tipo) => {
                self.literal = true;
                let lang = match tipo {
                    CodeBlockKind::Fenced(info) => linguagem(&info),
                    CodeBlockKind::Indented => String::new(),
                };
                if lang.is_empty() {
                    self.saida.push_str("<pre class=\"codigo\"><code>");
                } else {
                    self.saida.push_str(&format!(
                        "<pre class=\"codigo\"><code class=\"lang-{lang}\">"
                    ));
                }
            }
            Tag::HtmlBlock => {
                self.literal = true;
                self.saida.push_str("<pre class=\"html-cru\">");
            }
            Tag::List(None) => self.saida.push_str("<ul>\n"),
            Tag::List(Some(1)) => self.saida.push_str("<ol>\n"),
            Tag::List(Some(n)) => self.saida.push_str(&format!("<ol start=\"{n}\">\n")),
            Tag::Item => self.saida.push_str("<li>"),
            Tag::FootnoteDefinition(nome) => {
                let n = self.numero(&nome);
                self.guardadas.push(std::mem::take(&mut self.saida));
                self.rodape_atual = Some(n);
            }
            Tag::DefinitionList => self.saida.push_str("<dl>\n"),
            Tag::DefinitionListTitle => self.saida.push_str("<dt>"),
            Tag::DefinitionListDefinition => self.saida.push_str("<dd>"),
            Tag::Table(alinhamentos) => {
                self.na_tabela = true;
                self.alinhamentos = alinhamentos;
                self.saida.push_str("<div class=\"tabela\"><table>\n");
            }
            Tag::TableHead => {
                self.no_cabecalho = true;
                self.coluna = 0;
                self.saida.push_str("<thead><tr>");
            }
            Tag::TableRow => {
                self.coluna = 0;
                self.saida.push_str("<tr>");
            }
            Tag::TableCell => {
                let a = self
                    .alinhamentos
                    .get(self.coluna)
                    .copied()
                    .unwrap_or(Alignment::None);
                self.coluna += 1;
                let t = if self.no_cabecalho { "th" } else { "td" };
                self.saida
                    .push_str(&format!("<{t}{}>", classe_alinhamento(a)));
            }
            Tag::Emphasis => self.saida.push_str("<em>"),
            Tag::Strong => self.saida.push_str("<strong>"),
            Tag::Strikethrough => self.saida.push_str("<del>"),
            Tag::Superscript => self.saida.push_str("<sup>"),
            Tag::Subscript => self.saida.push_str("<sub>"),
            Tag::Link {
                link_type,
                dest_url,
                ..
            } => self.abrir_link(link_type, &dest_url),
            Tag::Image { dest_url, .. } => {
                self.imagem = Some(ImagemAberta {
                    destino: dest_url.to_string(),
                    alt: String::new(),
                    fundo: 0,
                });
            }
            Tag::MetadataBlock(_) => {
                self.literal = true;
                self.saida.push_str(
                    "<details class=\"propriedades\"><summary>Propriedades</summary><pre>",
                );
            }
        }
    }

    fn abrir_link(&mut self, tipo: LinkType, destino: &str) {
        match classificar(tipo, destino, self.de, self.mundo) {
            Destino::Nota(caminho) => {
                let i = self.alvos.len();
                self.alvos.push(Alvo::Nota(caminho));
                self.saida.push_str(&format!(
                    "<a class=\"link-nota\" role=\"link\" tabindex=\"0\" data-a=\"{i}\">"
                ));
                self.fecho_link.push("</a>".into());
            }
            Destino::Web(url) => {
                let i = self.alvos.len();
                // O texto do autolink já é o endereço; nos outros mostramos o servidor.
                let mostra_host = !matches!(tipo, LinkType::Autolink);
                let host = host_de(&url);
                self.alvos.push(Alvo::Web(url));
                self.saida.push_str(&format!(
                    "<a class=\"link-web\" role=\"link\" tabindex=\"0\" data-a=\"{i}\">"
                ));
                let mut fecho = String::from("</a>");
                if mostra_host && !host.is_empty() {
                    fecho.push_str(&format!(
                        " <span class=\"host\">({})</span>",
                        escapar(&host)
                    ));
                }
                self.fecho_link.push(fecho);
            }
            Destino::Faltando => {
                self.saida.push_str("<span class=\"link-quebrado\">");
                self.fecho_link.push("</span>".into());
            }
            Destino::Nenhum => {
                self.saida.push_str("<span class=\"sem-link\">");
                self.fecho_link.push("</span>".into());
            }
        }
    }

    fn fechar(&mut self, fim: TagEnd) {
        match fim {
            TagEnd::CodeBlock | TagEnd::HtmlBlock | TagEnd::MetadataBlock(_) => {
                self.literal = false;
            }
            TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::Item
            | TagEnd::TableCell
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition => self.fechar_soltos(),
            _ => {}
        }
        // Dentro do bloco que está fechando.
        if matches!(
            fim,
            TagEnd::Item
                | TagEnd::BlockQuote(_)
                | TagEnd::FootnoteDefinition
                | TagEnd::DefinitionListTitle
                | TagEnd::DefinitionListDefinition
        ) {
            self.soltar_comentarios();
        }
        match fim {
            TagEnd::Paragraph => self.saida.push_str("</p>\n"),
            TagEnd::Heading(nivel) => {
                let n = nivel as usize;
                self.saida.push_str(&format!("</h{n}>\n"));
            }
            TagEnd::BlockQuote(_) => {
                let fecho = self.citacoes.pop().unwrap_or("</blockquote>\n");
                self.saida.push_str(fecho);
            }
            TagEnd::CodeBlock => self.saida.push_str("</code></pre>\n"),
            TagEnd::HtmlBlock => self.saida.push_str("</pre>\n"),
            TagEnd::List(ordenada) => {
                self.saida
                    .push_str(if ordenada { "</ol>\n" } else { "</ul>\n" })
            }
            TagEnd::Item => self.saida.push_str("</li>\n"),
            TagEnd::FootnoteDefinition => {
                if let (Some(n), Some(anterior)) = (self.rodape_atual.take(), self.guardadas.pop())
                {
                    let html = std::mem::replace(&mut self.saida, anterior);
                    self.definicoes.push((n, html));
                }
            }
            TagEnd::DefinitionList => self.saida.push_str("</dl>\n"),
            TagEnd::DefinitionListTitle => self.saida.push_str("</dt>\n"),
            TagEnd::DefinitionListDefinition => self.saida.push_str("</dd>\n"),
            TagEnd::Table => self.saida.push_str("</tbody></table></div>\n"),
            TagEnd::TableHead => {
                self.no_cabecalho = false;
                self.saida.push_str("</tr></thead><tbody>\n");
            }
            TagEnd::TableRow => self.saida.push_str("</tr>\n"),
            TagEnd::TableCell => {
                self.saida
                    .push_str(if self.no_cabecalho { "</th>" } else { "</td>" })
            }
            TagEnd::Emphasis => self.saida.push_str("</em>"),
            TagEnd::Strong => self.saida.push_str("</strong>"),
            TagEnd::Strikethrough => self.saida.push_str("</del>"),
            TagEnd::Superscript => self.saida.push_str("</sup>"),
            TagEnd::Subscript => self.saida.push_str("</sub>"),
            TagEnd::Link => {
                if let Some(fecho) = self.fecho_link.pop() {
                    self.saida.push_str(&fecho);
                }
            }
            TagEnd::Image => {}
            TagEnd::MetadataBlock(_) => self.saida.push_str("</pre></details>\n"),
        }
        match fim {
            TagEnd::Table => {
                self.na_tabela = false;
                self.soltar_comentarios();
            }
            TagEnd::Paragraph | TagEnd::Heading(_) => self.soltar_comentarios(),
            _ => {}
        }
    }

    fn terminar(mut self) -> Pagina {
        self.soltar_comentarios();
        self.definicoes.sort_by_key(|(n, _)| *n);
        if !self.definicoes.is_empty() {
            self.saida
                .push_str("<section class=\"rodape-notas\"><hr><ol>\n");
            for (n, html) in std::mem::take(&mut self.definicoes) {
                self.saida
                    .push_str(&format!("<li value=\"{n}\">{html}</li>\n"));
            }
            self.saida.push_str("</ol></section>\n");
        }
        Pagina {
            html: self.saida,
            alvos: self.alvos,
            tarefas: self.tarefas,
            comentarios: Vec::new(),
            versao: 0,
        }
    }
}

/// Os `==` que abrem e fecham um marca-texto: só em texto corrido (não em código), os dois na
/// mesma linha e no mesmo nível (dentro ou fora do mesmo negrito, link ou `<u>`).
fn achar_marcas(
    fonte: &str,
    eventos: &[(Event<'_>, Range<usize>)],
) -> HashMap<usize, (bool, usize)> {
    let mut marcas = HashMap::new();
    // Um nível por marcação aberta; cada um guarda o `==` que espera o par.
    let mut niveis: Vec<Option<usize>> = vec![None];
    let mut literal = false;
    for (evento, faixa) in eventos {
        match evento {
            Event::Start(
                Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::Link { .. }
                | Tag::Image { .. },
            ) => niveis.push(None),
            Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Link
                | TagEnd::Image,
            ) => {
                niveis.pop();
            }
            Event::InlineHtml(s) if &**s == "<u>" => niveis.push(None),
            Event::InlineHtml(s) if &**s == "</u>" && niveis.len() > 1 => {
                niveis.pop();
            }
            Event::SoftBreak | Event::HardBreak => niveis.iter_mut().for_each(|n| *n = None),
            Event::Start(tag) => {
                literal = matches!(tag, Tag::CodeBlock(_) | Tag::MetadataBlock(_));
                niveis = vec![None];
            }
            Event::End(_) => {
                literal = false;
                niveis = vec![None];
            }
            Event::Text(s) if !literal && fonte.get(faixa.clone()) == Some(&**s) => {
                for (p, _) in s.match_indices("==") {
                    let p = faixa.start + p;
                    let antes = fonte[..p].chars().next_back();
                    if antes == Some('\\') {
                        continue;
                    }
                    let colado =
                        |c: Option<char>| c.is_some_and(|c| !c.is_whitespace() && c != '=');
                    let Some(nivel) = niveis.last_mut() else {
                        continue;
                    };
                    match *nivel {
                        Some(abertura) if colado(antes) => {
                            marcas.insert(abertura, (true, p));
                            marcas.insert(p, (false, abertura));
                            *nivel = None;
                        }
                        None if colado(fonte[p + 2..].chars().next()) => *nivel = Some(p),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    marcas
}

const OPCOES: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_FOOTNOTES)
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_WIKILINKS)
    .union(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);

/// Um comentário preso a um trecho, com o que o cartão mostra e onde o trecho está no texto
/// sem os comentários.
struct Preso {
    ancorado: Ancorado,
    meta: Meta,
    abre: usize,
    fecha: usize,
}

/// Os `%%[Autor ]data: texto%%` colados no `==` que fecha um marca-texto, em ordem.
fn prender(
    original: &str,
    faixas: &[Range<usize>],
    filtrado: &Filtrado<'_>,
    marcas: &HashMap<usize, (bool, usize)>,
) -> Vec<Preso> {
    let mut presos = Vec::new();
    for (i, c) in faixas.iter().enumerate() {
        let Some(meta) = comentarios::meta(&original[c.start + 2..c.end - 2]) else {
            continue;
        };
        let Some(fecha) = filtrado.lugar(i).checked_sub(2) else {
            continue;
        };
        let Some(&(false, abre)) = marcas.get(&fecha) else {
            continue;
        };
        // Colado também no arquivo: nada entre o `==` e o `%%`.
        let comeco = filtrado.original(abre);
        if filtrado.original(fecha) + 2 != c.start || original.get(comeco..comeco + 2) != Some("==")
        {
            continue;
        }
        presos.push(Preso {
            ancorado: Ancorado {
                abre: comeco,
                fecha: c.start - 2,
                fim: c.end,
                original: original[comeco..c.end].to_string(),
            },
            meta,
            abre,
            fecha,
        });
    }
    presos
}

/// O cartão (escondido) de um comentário.
fn cartao_do_comentario(n: usize, meta: &Meta, ano: i32, versao: u64) -> String {
    let data = comentarios::data_curta(meta.data, ano);
    let quem = match &meta.autor {
        Some(a) => format!("{a} · {data}"),
        None => data,
    };
    format!(
        "<div class=\"cartao-comentario\" data-k=\"{n}\" hidden=\"\"><span class=\"com-autor\">{}</span><span class=\"com-texto\">{}</span><span class=\"com-resolver\" role=\"button\" tabindex=\"0\" data-r=\"{n}\" data-v=\"{versao}\">Resolver</span></div>\n",
        escapar(&quem),
        escapar(meta.texto.trim())
    )
}

/// Converte a nota em HTML seguro. `de` é o caminho da nota (para resolver links e imagens
/// relativos).
pub fn renderizar(texto: &str, de: &str, mundo: &dyn Mundo) -> Pagina {
    renderizar_no_ano(texto, de, mundo, chrono::Local::now().year())
}

/// `renderizar` com o ano de agora escolhido (a data de um comentário de outro ano mostra o ano).
pub fn renderizar_no_ano(original: &str, de: &str, mundo: &dyn Mundo, ano: i32) -> Pagina {
    let faixas = comentarios::achar(original, de);
    let filtrado = Filtrado::novo(original, &faixas);
    let texto: &str = &filtrado.texto;
    let mut r = Renderizador::novo(texto, de, mundo);
    let eventos: Vec<_> = Parser::new_ext(texto, OPCOES).into_offset_iter().collect();
    r.marcas = achar_marcas(texto, &eventos);
    r.molduras = molduras(texto, &eventos);
    let presos = prender(original, &faixas, &filtrado, &r.marcas);
    let versao = versao(original);
    for (n, p) in presos.iter().enumerate() {
        r.comentado_abre.insert(p.abre, n);
        r.comentado_fecha.insert(p.fecha, n);
        r.cartoes_comentario
            .push(cartao_do_comentario(n, &p.meta, ano, versao));
    }
    // Em ordem, para saber por busca binária se um parágrafo tem um trecho comentado.
    let mut comentados: Vec<usize> = presos.iter().map(|p| p.abre).collect();
    comentados.sort_unstable();
    let tem_comentado = |faixa: &Range<usize>| {
        let i = comentados.partition_point(|&a| a < faixa.start);
        comentados.get(i).is_some_and(|&a| a < faixa.end)
    };
    // Quantos blocos estão abertos: só o parágrafo no nível da nota vira cartão de link.
    let mut nivel = 0usize;
    let mut eventos = eventos.into_iter();
    while let Some((evento, faixa)) = eventos.next() {
        if nivel == 0
            && matches!(evento, Event::Start(Tag::Paragraph))
            && !tem_comentado(&faixa)
            && let Some(lista) = cartoes::do_paragrafo(&texto[faixa.clone()])
        {
            r.soltar_comentarios();
            for c in lista {
                r.saida.push_str(&c.html(r.alvos.len()));
                r.alvos.push(Alvo::Web(c.url));
            }
            for (e, _) in eventos.by_ref() {
                if matches!(e, Event::End(TagEnd::Paragraph)) {
                    break;
                }
            }
            continue;
        }
        match evento {
            Event::Start(_) => nivel += 1,
            Event::End(_) => nivel = nivel.saturating_sub(1),
            _ => {}
        }
        r.evento(evento, faixa);
    }
    let mut pagina = r.terminar();
    for t in &mut pagina.tarefas {
        t.byte = filtrado.original(t.byte);
    }
    pagina.comentarios = presos.into_iter().map(|p| p.ancorado).collect();
    pagina.versao = versao;
    pagina
}

/// O que a barra precisa saber para comentar sem estragar a nota (posições no arquivo).
#[derive(Debug, Default)]
pub struct Estrutura {
    /// Os blocos, o negrito, o itálico, o riscado, os links e o texto corrido (sem os `==`), na
    /// ordem: um comentário não pode mudar nada disso.
    pub forma: Vec<String>,
    /// (`==` que abre, `==` que fecha) de cada marca-texto.
    pub marcas: Vec<(usize, usize)>,
    pub comentarios: Vec<Ancorado>,
}

pub fn estrutura(original: &str, de: &str) -> Estrutura {
    let faixas = comentarios::achar(original, de);
    let filtrado = Filtrado::novo(original, &faixas);
    let texto: &str = &filtrado.texto;
    let eventos: Vec<_> = Parser::new_ext(texto, OPCOES).into_offset_iter().collect();
    let marcas = achar_marcas(texto, &eventos);
    let presos = prender(original, &faixas, &filtrado, &marcas);
    // O texto chega em pedaços que mudam com os `==`: junta-se antes de comparar.
    let mut forma = Vec::new();
    let mut corrido = String::new();
    let soltar = |corrido: &mut String, forma: &mut Vec<String>| {
        let texto = corrido.replace("==", "");
        corrido.clear();
        if !texto.is_empty() {
            forma.push(texto);
        }
    };
    for (evento, _) in &eventos {
        match evento {
            Event::Text(t) => corrido.push_str(t),
            outro => {
                soltar(&mut corrido, &mut forma);
                forma.push(format!("{outro:?}"));
            }
        }
    }
    soltar(&mut corrido, &mut forma);
    let mut pares: Vec<_> = marcas
        .iter()
        .filter(|(_, (abre, _))| *abre)
        .map(|(a, (_, f))| (filtrado.original(*a), filtrado.original(*f)))
        .collect();
    pares.sort_unstable();
    Estrutura {
        forma,
        marcas: pares,
        comentarios: presos.into_iter().map(|p| p.ancorado).collect(),
    }
}

/// Troca o `[ ]` por `[x]` (ou o contrário) que começa em `byte`, e só ele. `None` se ali não
/// há uma caixa de tarefa (o texto mudou).
pub fn alternar_tarefa(texto: &str, byte: usize) -> Option<String> {
    let b = texto.as_bytes();
    if b.get(byte) != Some(&b'[') || b.get(byte + 2) != Some(&b']') {
        return None;
    }
    let novo = match b.get(byte + 1)? {
        b' ' => 'x',
        b'x' | b'X' => ' ',
        _ => return None,
    };
    let mut s = String::with_capacity(texto.len());
    s.push_str(&texto[..byte + 1]);
    s.push(novo);
    s.push_str(&texto[byte + 2..]);
    Some(s)
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Um cofre de mentira: resolve só o que foi cadastrado.
    #[derive(Default)]
    struct Falso {
        notas: Vec<(&'static str, &'static str)>,
        imagens: Vec<&'static str>,
    }

    impl Mundo for Falso {
        fn nota(&self, alvo: &str, _de: &str) -> Option<String> {
            self.notas
                .iter()
                .find(|(a, _)| *a == alvo)
                .map(|(_, c)| c.to_string())
        }
        fn imagem(&self, origem: &str, _de: &str) -> Option<String> {
            self.imagens
                .contains(&origem)
                .then(|| "data:image/png;base64,AAAA".to_string())
        }
    }

    fn mundo() -> Falso {
        Falso {
            notas: vec![
                ("Projeto", "Trabalho/Projeto.md"),
                ("Pasta/Outra nota", "Pasta/Outra nota.md"),
            ],
            imagens: vec!["foto.png", "img/dentro.png"],
        }
    }

    fn md(texto: &str) -> Pagina {
        renderizar(texto, "Nota.md", &mundo())
    }

    /// Confere que TODA tag e atributo do HTML está na lista permitida. Como o texto vem
    /// escapado, qualquer `<` do HTML é uma tag nossa.
    fn so_marcacao_permitida(html: &str) {
        const TAGS: &[&str] = &[
            "p",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "blockquote",
            "pre",
            "code",
            "ul",
            "ol",
            "li",
            "dl",
            "dt",
            "dd",
            "table",
            "thead",
            "tbody",
            "tr",
            "th",
            "td",
            "div",
            "em",
            "strong",
            "del",
            "sup",
            "sub",
            "a",
            "span",
            "br",
            "hr",
            "img",
            "section",
            "details",
            "summary",
            "u",
            "mark",
        ];
        const ATRIBUTOS: &[&str] = &[
            "class",
            "role",
            "tabindex",
            "aria-checked",
            "data-a",
            "data-t",
            "start",
            "value",
            "src",
            "alt",
            "open",
            "hidden",
            "data-c",
            "data-k",
            "data-r",
            "data-v",
        ];
        let mut resto = html;
        while let Some(i) = resto.find('<') {
            let depois = &resto[i + 1..];
            let fim = depois.find('>').expect("tag sem fechar");
            let tag = &depois[..fim];
            let tag = tag.trim_start_matches('/');
            let mut partes = tag.splitn(2, char::is_whitespace);
            let nome = partes.next().unwrap();
            assert!(TAGS.contains(&nome), "tag não permitida: <{tag}> em {html}");
            if let Some(atrs) = partes.next() {
                // name="valor" ... (o valor nunca tem aspas, vem escapado)
                let mut a = atrs.trim();
                while !a.is_empty() {
                    let eq = a.find("=\"").expect("atributo sem valor entre aspas");
                    let nome_atr = a[..eq].trim();
                    assert!(
                        ATRIBUTOS.contains(&nome_atr),
                        "atributo não permitido: {nome_atr} em <{tag}>"
                    );
                    let valor = &a[eq + 2..];
                    let f = valor.find('"').expect("valor sem fechar");
                    a = valor[f + 1..].trim();
                }
            }
            resto = &depois[fim + 1..];
        }
    }

    // ---------- 1. HTML cru nunca executa ----------

    #[test]
    fn html_cru_vira_texto_escapado() {
        let p = md(
            "<script>alert(1)</script>\n\ntexto <img src=x onerror=alert(1)> e <b onclick=\"x()\">negrito</b>\n\n<div onclick=\"roubar()\">\nbloco\n</div>\n",
        );
        assert!(!p.html.contains("<script"), "{}", p.html);
        assert!(!p.html.contains("<img"), "{}", p.html);
        assert!(!p.html.contains("<b "), "{}", p.html);
        assert!(!p.html.contains("<div onclick"), "{}", p.html);
        assert!(
            p.html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
            "{}",
            p.html
        );
        assert!(
            p.html.contains("&lt;img src=x onerror=alert(1)&gt;"),
            "{}",
            p.html
        );
        assert!(p.html.contains("&lt;b onclick=&quot;x()&quot;&gt;"));
        so_marcacao_permitida(&p.html);
    }

    #[test]
    fn html_cru_dentro_de_outros_blocos_tambem_e_texto() {
        let p = md(
            "> <script>x</script>\n\n- item <iframe src=//evil></iframe>\n\n| a |\n|---|\n| <svg onload=x> |\n\n`<script>` e\n\n```\n<script>y</script>\n```\n\n[<img src=x onerror=1>](Projeto.md)\n\n![<svg onload=1>](foto.png)\n\n<!-- comentário -->\n\n<style>*{display:none}</style>\n\n<a href=\"javascript:alert(1)\">clique</a>\n",
        );
        assert!(!p.html.contains("<script"), "{}", p.html);
        assert!(!p.html.contains("<iframe"), "{}", p.html);
        assert!(!p.html.contains("<svg"), "{}", p.html);
        assert!(!p.html.contains("<style"), "{}", p.html);
        assert!(!p.html.contains("<a href"), "{}", p.html);
        so_marcacao_permitida(&p.html);
    }

    #[test]
    fn texto_com_aspas_e_e_comercial_e_escapado_nos_atributos() {
        let p = md("![a\"b'c<d>&e](foto.png)\n\n![x\" onerror=\"1](https://x/y.png)\n");
        assert!(p.html.contains("alt=\"a&quot;b&#39;c&lt;d&gt;&amp;e\""));
        assert!(!p.html.contains("onerror=\"1"));
        so_marcacao_permitida(&p.html);
    }

    #[test]
    fn linguagem_do_bloco_de_codigo_nao_escapa_do_atributo() {
        let p = md("```rust\" onclick=\"x\nfn a() {}\n```\n\n```c++{.x}\nint a;\n```\n");
        assert!(p.html.contains("class=\"lang-rust\""), "{}", p.html);
        assert!(p.html.contains("class=\"lang-c++\""), "{}", p.html);
        assert!(!p.html.contains("onclick"));
        so_marcacao_permitida(&p.html);
    }

    // ---------- Callout, marca-texto e sublinhado ----------

    /// Toda tag aberta é fechada, na ordem (fora `br`, `hr` e `img`).
    fn bem_formado(html: &str) {
        let mut abertas: Vec<&str> = Vec::new();
        let mut resto = html;
        while let Some(i) = resto.find('<') {
            let depois = &resto[i + 1..];
            let fim = depois.find('>').expect("tag sem fechar");
            let tag = &depois[..fim];
            let nome = tag.trim_start_matches('/').split(' ').next().unwrap();
            if tag.starts_with('/') {
                assert_eq!(abertas.pop(), Some(nome), "{html}");
            } else if !["br", "hr", "img"].contains(&nome) {
                abertas.push(nome);
            }
            resto = &depois[fim + 1..];
        }
        assert!(abertas.is_empty(), "{abertas:?} em {html}");
    }

    fn certo(texto: &str) -> String {
        let p = md(texto);
        so_marcacao_permitida(&p.html);
        bem_formado(&p.html);
        p.html
    }

    #[test]
    fn callout_com_titulo_cor_e_corpo() {
        assert_eq!(
            certo("> [!warning] Cuidado com o **forno**\n> Está quente.\n"),
            "<div class=\"callout callout-laranja\"><div class=\"callout-titulo\">Cuidado com o <strong>forno</strong></div>\n<div class=\"callout-corpo\"><p>Está quente.</p>\n</div></div>\n"
        );
        // Sem título: o nome do tipo. Tipo desconhecido é nota.
        let html = certo("> [!note]\n> corpo\n\n> [!TIP]\n\n> [!xyz]\n> a\n");
        assert!(html.contains(">Nota</div>"), "{html}");
        assert!(
            html.contains("callout-ciano\"><div class=\"callout-titulo\">Dica<"),
            "{html}"
        );
        assert!(html.contains("<p>a</p>"), "{html}");
        assert!(!html.contains("[!"), "{html}");
    }

    #[test]
    fn callout_recolhido_ou_aberto_usa_details() {
        let html = certo("> [!note]- Fechado\n> escondido\n\n> [!note]+ Aberto\n> à vista\n");
        assert!(
            html.contains("<details class=\"callout callout-azul\"><summary class=\"callout-titulo\">Fechado</summary>"),
            "{html}"
        );
        assert!(
            html.contains("<details class=\"callout callout-azul\" open=\"\"><summary class=\"callout-titulo\">Aberto</summary>"),
            "{html}"
        );
    }

    #[test]
    fn callout_com_lista_varios_paragrafos_aninhado_e_crlf() {
        for texto in [
            "> [!note] T\n> - [ ] um\n> - dois\n",
            "> [!note] T\n>\n> um\n>\n> dois\n",
            "> [!note] fora\n> > [!danger]- dentro\n> > x\n> y\n",
            "> [!note] T\r\n> corpo\r\n\r\ndepois\r\n",
            "> [!note] **não fecha\n> na linha** seguinte\n",
            "> [!note] ![f](foto.png) <u>x\n> <u>y\n",
            "> [!note] - [ ] não é tarefa\n",
            "> [!note] título\n> ---\n",
            "- item\n\n  > [!note] na lista\n  > x\n",
        ] {
            certo(texto);
        }
        // A caixa dentro do callout continua apontando para o lugar certo da nota.
        let texto = "> [!todo] T\n> - [ ] um\n";
        let p = md(texto);
        assert_eq!(&texto[p.tarefas[0].byte..][..3], "[ ]");
        assert!(md("> [!note] - [ ] x\n").tarefas.is_empty());
    }

    #[test]
    fn citacao_comum_e_marcador_mal_formado_continuam_citacao() {
        for texto in [
            "> [!note]sem espaço\n",
            "> [!] vazio\n",
            "> [! x] y\n",
            "> texto [!note]\n",
            "> [!a\"b] y\n",
        ] {
            let html = certo(texto);
            assert!(html.starts_with("<blockquote>"), "{texto:?} -> {html}");
        }
    }

    #[test]
    fn callout_com_html_no_titulo_continua_escapado() {
        let html = certo("> [!note] <img src=x onerror=alert(1)>\n> <script>a</script>\n");
        assert!(!html.contains("<img"), "{html}");
        assert!(!html.contains("<script"), "{html}");
    }

    #[test]
    fn marca_texto_e_sublinhado() {
        assert_eq!(
            certo("um ==dois== e <u>três</u>"),
            "<p>um <mark>dois</mark> e <u>três</u></p>\n"
        );
        assert_eq!(
            certo("==**x**=="),
            "<p><mark><strong>x</strong></mark></p>\n"
        );
        // Conta, código e sinal sem par ficam como estão.
        for texto in [
            "a == b == c",
            "`==x==`",
            "```\n==x==\n```",
            "==sem par",
            "\\==x==",
        ] {
            let html = certo(texto);
            assert!(!html.contains("<mark>"), "{texto:?} -> {html}");
        }
        // Sem par é fechado no fim do bloco; com atributo é texto.
        assert_eq!(
            certo("<u>solto\n\noutro"),
            "<p><u>solto</u></p>\n<p>outro</p>\n"
        );
        let html = certo("a <u onclick=\"x\">b</u> </u>");
        assert!(!html.contains("<u onclick"), "{html}");
        assert!(!html.contains("<u>"), "{html}");
    }

    #[test]
    fn marca_so_com_o_par_na_mesma_linha_no_mesmo_nivel_e_fora_de_codigo() {
        for texto in [
            "==a e `b==` depois",
            "==a `==` b",
            "==a **b== c**",
            "**==a** b==",
            "==a [link==](b) c",
            "==a\nb==",
            "==a <u>b==</u> c",
        ] {
            let html = certo(texto);
            assert!(!html.contains("<mark>"), "{texto:?} -> {html}");
            assert!(!html.contains("</mark>"), "{texto:?} -> {html}");
        }
        assert_eq!(
            certo("==a `b==` c== e ==d=="),
            "<p><mark>a <code>b==</code> c</mark> e <mark>d</mark></p>\n"
        );
        assert_eq!(certo("==a ==b=="), "<p><mark>a ==b</mark></p>\n");
        assert_eq!(
            certo("**==forte==** fim"),
            "<p><strong><mark>forte</mark></strong> fim</p>\n"
        );
    }

    #[test]
    fn titulo_de_callout_que_parece_bloco_aparece_inteiro() {
        for (titulo, visto) in [
            ("1. Contexto", "1. Contexto"),
            ("- x", "- x"),
            ("---", "---"),
            ("# um", "# um"),
            ("> dois", "&gt; dois"),
            ("<div>a</div>", "&lt;div&gt;a&lt;/div&gt;"),
            ("<b>a</b> fim", "&lt;b&gt;a&lt;/b&gt; fim"),
            ("**forte** e x", "<strong>forte</strong> e x"),
            ("&amp; fim", "&amp; fim"),
            ("[ ] caixa", "[ ] caixa"),
        ] {
            let html = certo(&format!("> [!note] {titulo}\n> corpo\n"));
            assert!(
                html.contains(&format!("<div class=\"callout-titulo\">{visto}</div>")),
                "{titulo:?} -> {html}"
            );
            assert!(html.contains("<p>corpo</p>"), "{titulo:?} -> {html}");
        }
    }

    // ---------- 2. URLs perigosas ----------

    fn nenhum_link(texto: &str) {
        let p = md(texto);
        assert!(p.alvos.is_empty(), "virou link: {texto:?} -> {:?}", p.alvos);
        assert!(!p.html.contains("data-a"), "{texto:?} -> {}", p.html);
        assert!(!p.html.contains("href"), "{texto:?} -> {}", p.html);
        so_marcacao_permitida(&p.html);
    }

    #[test]
    fn links_javascript_data_e_vbscript_sao_descartados() {
        for texto in [
            "[a](javascript:alert(1))",
            "[a](JaVaScRiPt:alert(1))",
            "[a](JAVASCRIPT:alert(1))",
            "[a](<  javascript:alert(1)>)",
            "[a](<\tjavascript:alert(1)>)",
            "[a](java&#9;script:alert(1))",
            "[a](java&#10;script:alert(1))",
            "[a](&#106;avascript:alert(1))",
            "[a](&#x6A;avascript:alert(1))",
            "[a](data:text/html,<script>alert(1)</script>)",
            "[a](DaTa:text/html;base64,PHNjcmlwdD4=)",
            "[a](<  data:text/html,x>)",
            "[a](vbscript:msgbox(1))",
            "[a](VBScript:x)",
            "[a](file:///etc/passwd)",
            "[a](intent://x#Intent;end)",
            "[a](content://x)",
            "[a](mailto:x@y.com)",
            "[a](ftp://x/y)",
            "[a](//evil.com/x)",
            "[a](tel:123)",
            "<javascript:alert(1)>",
            "<JaVaScRiPt:alert(1)>",
            "<data:text/html,x>",
            "[ref]\n\n[ref]: javascript:alert(1)",
            "[ref]\n\n[ref]: DATA:text/html,x",
            "![x](javascript:alert(1))",
            "![x](data:text/html,x)",
        ] {
            nenhum_link(texto);
        }
    }

    #[test]
    fn link_descartado_mantem_o_texto() {
        let p = md("[clique aqui](javascript:alert(1))");
        assert!(p.html.contains("clique aqui"));
        assert!(!p.html.contains("javascript"));
    }

    #[test]
    fn esquema_ignora_controles_e_espacos_no_meio() {
        assert_eq!(esquema("java\tscript:x").as_deref(), Some("javascript"));
        assert_eq!(esquema("  JaVa\nScRiPt :x").as_deref(), Some("javascript"));
        assert_eq!(esquema("\u{1}data:x").as_deref(), Some("data"));
        assert_eq!(esquema("Nota.md"), None);
        assert_eq!(esquema("Pasta/a:b.md"), None);
        assert_eq!(esquema("#x"), None);
        // Mal formado também conta como esquema (nunca aceito).
        assert_eq!(esquema("1x:y").as_deref(), Some("?"));
        assert_eq!(esquema("a b:c").as_deref(), Some("ab"));
    }

    #[test]
    fn url_web_so_aceita_http_e_https() {
        assert_eq!(
            url_web("https://exemplo.com/a b").as_deref(),
            Some("https://exemplo.com/a%20b")
        );
        assert_eq!(
            url_web(" HTTP://Exemplo.com ").as_deref(),
            Some("HTTP://Exemplo.com")
        );
        for ruim in [
            "javascript:x",
            "http:foo",
            "http://",
            "https:///x",
            "ftp://x",
            "data:x",
            "http://x\ny",
            "Nota.md",
            "",
        ] {
            assert_eq!(url_web(ruim), None, "{ruim:?}");
        }
    }

    // ---------- 3. Links entre notas e web ----------

    #[test]
    fn wikilinks_abrem_a_nota_pela_lista_de_alvos() {
        for texto in [
            "[[Projeto]]",
            "[[Projeto|ver o projeto]]",
            "[[Projeto#Meta]]",
            "[[Projeto.md]]",
            "[ver](Projeto.md)",
            "[ver](Projeto.md#meta)",
            "[ver](Projeto.MD)",
            "[ver](<Projeto.md>)",
        ] {
            let p = md(texto);
            assert_eq!(
                p.alvos,
                [Alvo::Nota("Trabalho/Projeto.md".into())],
                "{texto:?} -> {}",
                p.html
            );
            assert!(p.html.contains("data-a=\"0\""));
            // Nada de endereço no HTML: a WebView nunca navega.
            assert!(!p.html.contains("href"));
            assert!(!p.html.contains("Trabalho/Projeto.md"));
            so_marcacao_permitida(&p.html);
        }
    }

    #[test]
    fn texto_do_wikilink_com_pothole_e_o_apelido() {
        let p = md("[[Projeto|o grande projeto]]");
        assert!(p.html.contains(">o grande projeto</a>"), "{}", p.html);
        let p = md("[[Projeto]]");
        assert!(p.html.contains(">Projeto</a>"));
    }

    #[test]
    fn link_com_caminho_e_espaco_percentual() {
        let p = md("[x](Pasta/Outra%20nota.md#sec)");
        assert_eq!(p.alvos, [Alvo::Nota("Pasta/Outra nota.md".into())]);
    }

    #[test]
    fn link_para_nota_que_nao_existe_e_para_ancora_nao_e_clicavel() {
        for texto in [
            "[[Fantasma]]",
            "[x](Fantasma.md)",
            "[[#cabeçalho]]",
            "[x](#sec)",
        ] {
            let p = md(texto);
            assert!(p.alvos.is_empty(), "{texto:?}");
            assert!(!p.html.contains("data-a"));
        }
        let p = md("[[Fantasma]]");
        assert!(p.html.contains("link-quebrado"));
        // Link comum para o que não é nota: só texto.
        let p = md("[x](documento.pdf) [y](pasta/)");
        assert!(p.alvos.is_empty());
    }

    #[test]
    fn links_http_abrem_no_navegador_e_mostram_o_servidor() {
        let p = md("[veja](https://exemplo.com/caminho?q=1) e [outro](HTTP://Outro.org)");
        assert_eq!(
            p.alvos,
            [
                Alvo::Web("https://exemplo.com/caminho?q=1".into()),
                Alvo::Web("HTTP://Outro.org".into()),
            ]
        );
        assert!(p.html.contains("(exemplo.com)"), "{}", p.html);
        assert!(!p.html.contains("href"));
        assert!(!p.html.contains("https://exemplo.com/caminho"));
        so_marcacao_permitida(&p.html);
    }

    #[test]
    fn autolink_http_mostra_o_proprio_endereco() {
        let p = md("veja <https://exemplo.com/a>");
        assert_eq!(p.alvos, [Alvo::Web("https://exemplo.com/a".into())]);
        assert!(p.html.contains(">https://exemplo.com/a</a>"), "{}", p.html);
    }

    #[test]
    fn servidor_do_link_nao_se_deixa_enganar_por_usuario() {
        let p = md("[x](https://banco.com@evil.com/p) aqui");
        assert!(p.html.contains("(evil.com)"), "{}", p.html);
        // Barra invertida de verdade no endereço (`\\` no Markdown).
        let p = md(r"[x](https://evil.com\\@banco.com/p) aqui");
        assert!(p.html.contains("(evil.com)"), "{}", p.html);
    }

    #[test]
    fn titulo_do_link_e_ignorado() {
        let p = md("[x](https://a.com \"onmouseover=alert(1)\")");
        assert!(!p.html.contains("onmouseover"));
        assert!(!p.html.contains("title"));
    }

    // ---------- 4. Imagens ----------

    #[test]
    fn imagem_do_cofre_vira_img_e_o_resto_vira_texto() {
        let p = md(
            "![legenda](foto.png) ![d](img/dentro.png) ![e](../fora.png) ![r](https://x.com/y.png) ![](data:image/png;base64,AAAA) ![[foto.png]]",
        );
        assert_eq!(p.html.matches("<img").count(), 3, "{}", p.html);
        assert!(p.html.contains("alt=\"legenda\""));
        assert!(p.html.contains("imagem: fora.png"));
        assert!(p.html.contains("imagem: y.png"));
        // `data:` escrito pela nota nunca vira src.
        assert!(!p.html.contains("src=\"data:image/png;base64,AAAA\"\n"));
        assert_eq!(
            p.html.matches("src=\"data:image/png;base64,AAAA\"").count(),
            3
        );
        so_marcacao_permitida(&p.html);
    }

    #[test]
    fn imagem_remota_ou_com_esquema_nunca_e_pedida_ao_cofre() {
        struct Espiao;
        impl Mundo for Espiao {
            fn nota(&self, _: &str, _: &str) -> Option<String> {
                None
            }
            fn imagem(&self, origem: &str, _: &str) -> Option<String> {
                panic!("pediu a imagem {origem:?}");
            }
        }
        let p = renderizar(
            "![a](https://x/y.png) ![b](file:///etc/x.png) ![c](javascript:x)",
            "n.md",
            &Espiao,
        );
        assert!(!p.html.contains("<img"));
        assert!(p.html.contains("imagem: y.png"));
    }

    // ---------- 5. Tarefas ----------

    #[test]
    fn tarefas_guardam_o_lugar_do_colchete() {
        let texto = "# Lista\n\n- [ ] comprar pão\n- [x] pagar conta\n  - [X] sub tarefa\n- item comum [ ] não é tarefa\n\n```\n- [ ] dentro de código\n```\n";
        let p = md(texto);
        assert_eq!(p.tarefas.len(), 3);
        assert_eq!(
            p.tarefas.iter().map(|t| t.marcada).collect::<Vec<_>>(),
            [false, true, true]
        );
        for t in &p.tarefas {
            let trecho = &texto[t.byte..t.byte + 3];
            assert!(["[ ]", "[x]", "[X]"].contains(&trecho), "{trecho:?}");
        }
        assert!(p.html.contains("aria-checked=\"false\" data-t=\"0\""));
        assert!(p.html.contains("aria-checked=\"true\" data-t=\"1\""));
        so_marcacao_permitida(&p.html);
    }

    #[test]
    fn alternar_troca_so_o_par_de_colchetes_daquela_linha() {
        let texto = "- [ ] a\n- [x] b\n- [ ] c [ ] igual\n";
        let p = md(texto);
        let t0 = &p.tarefas[0];
        let novo = alternar_tarefa(texto, t0.byte).unwrap();
        assert_eq!(novo, "- [x] a\n- [x] b\n- [ ] c [ ] igual\n");
        let t1 = &p.tarefas[1];
        assert_eq!(
            alternar_tarefa(texto, t1.byte).unwrap(),
            "- [ ] a\n- [ ] b\n- [ ] c [ ] igual\n"
        );
        // Só mudou um byte.
        let diferentes = texto
            .bytes()
            .zip(novo.bytes())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(diferentes, 1);
        assert_eq!(novo.len(), texto.len());
    }

    #[test]
    fn alternar_funciona_com_crlf_acentos_e_numeradas() {
        let texto = "ação ✓\r\n\r\n1. [ ] pão\r\n2. [x] café\r\n";
        let p = md(texto);
        assert_eq!(p.tarefas.len(), 2);
        let novo = alternar_tarefa(texto, p.tarefas[0].byte).unwrap();
        assert_eq!(novo, "ação ✓\r\n\r\n1. [x] pão\r\n2. [x] café\r\n");
        let novo = alternar_tarefa(&novo, p.tarefas[1].byte).unwrap();
        assert_eq!(novo, "ação ✓\r\n\r\n1. [x] pão\r\n2. [ ] café\r\n");
    }

    #[test]
    fn alternar_recusa_quando_o_texto_nao_bate() {
        assert_eq!(alternar_tarefa("- [ ] a", 0), None);
        assert_eq!(alternar_tarefa("- [-] a", 2), None);
        assert_eq!(alternar_tarefa("- [ ] a", 99), None);
        assert_eq!(alternar_tarefa("", 0), None);
        // Meio de um caractere de vários bytes: não entra em pânico.
        assert_eq!(alternar_tarefa("ç[ ]", 1), None);
        assert_eq!(alternar_tarefa("- [ ] a", 3), None);
    }

    // ---------- 6. O resto do Markdown ----------

    #[test]
    fn titulo_lista_codigo_e_citacao() {
        let p = md(
            "# Título\n\n## Sub\n\n- um\n- dois\n\n3. três\n4. quatro\n\n> citação\n\n`código` e **forte** e *itálico* e ~~riscado~~\n\n```rust\nlet a = 1 < 2;\n```\n\n---\n",
        );
        for esperado in [
            "<h1>Título</h1>",
            "<h2>Sub</h2>",
            "<ul>",
            "<ol start=\"3\">",
            "<blockquote>",
            "<code>código</code>",
            "<strong>forte</strong>",
            "<em>itálico</em>",
            "<del>riscado</del>",
            "<code class=\"lang-rust\">let a = 1 &lt; 2;\n</code>",
            "<hr>",
        ] {
            assert!(
                p.html.contains(esperado),
                "faltou {esperado:?} em {}",
                p.html
            );
        }
        so_marcacao_permitida(&p.html);
    }

    #[test]
    fn tabela_com_alinhamento() {
        let p =
            md("| Item | Qtd | Preço |\n|:--|:-:|--:|\n| pão | 2 | 5,00 |\n| café | 1 | 12,50 |\n");
        for esperado in [
            "<div class=\"tabela\"><table>",
            "<thead><tr><th class=\"a-e\">Item</th><th class=\"a-c\">Qtd</th><th class=\"a-d\">Preço</th></tr></thead>",
            "<td class=\"a-e\">pão</td><td class=\"a-c\">2</td><td class=\"a-d\">5,00</td>",
            "</tbody></table></div>",
        ] {
            assert!(
                p.html.contains(esperado),
                "faltou {esperado:?} em {}",
                p.html
            );
        }
        so_marcacao_permitida(&p.html);
    }

    #[test]
    fn notas_de_rodape_vao_para_o_fim_em_ordem() {
        let p = md("Primeira[^b] e segunda[^a].\n\n[^a]: Texto A\n[^b]: Texto B\n");
        assert!(
            p.html
                .contains("Primeira<sup class=\"nota-rodape\">1</sup>"),
            "{}",
            p.html
        );
        assert!(p.html.contains("segunda<sup class=\"nota-rodape\">2</sup>"));
        let b = p.html.find("Texto B").unwrap();
        let a = p.html.find("Texto A").unwrap();
        assert!(b < a, "ordem de referência, não de definição: {}", p.html);
        assert!(p.html.find("rodape-notas").unwrap() < b);
        assert!(p.html.contains("<li value=\"1\">"));
        so_marcacao_permitida(&p.html);
    }

    #[test]
    fn propriedades_do_inicio_ficam_recolhidas() {
        let p = md("---\ntags: [a, b]\ntitulo: <script>x</script>\n---\n\nCorpo\n");
        assert!(
            p.html.contains("<details class=\"propriedades\">"),
            "{}",
            p.html
        );
        assert!(p.html.contains("tags: [a, b]"));
        assert!(!p.html.contains("<script"));
        assert!(p.html.contains("<p>Corpo</p>"));
        so_marcacao_permitida(&p.html);
    }

    #[test]
    fn quebra_de_linha_dura_e_vazio() {
        assert!(md("a  \nb").html.contains("a<br>\nb"));
        assert_eq!(md("").html, "");
        assert_eq!(md("   \n\n").html, "");
    }

    #[test]
    fn nota_com_acentos_e_emoji_passa_inteira() {
        let p = md("ação, pão e açúcar 😀\n");
        assert!(p.html.contains("ação, pão e açúcar 😀"));
    }

    #[test]
    fn entrada_hostil_nunca_quebra_a_marcacao() {
        let hostil = [
            "[[".to_string(),
            "]]".to_string(),
            "[[a|b|c]]".to_string(),
            "![[".to_string(),
            "[^".to_string(),
            "[^x]: ".to_string(),
            "- [".to_string(),
            "- [ ]".to_string(),
            "|a|\n|-|\n|<|".to_string(),
            "<".repeat(500),
            "[a](".repeat(200),
            "> ".repeat(300) + "x",
            "\u{0}\u{1}[a](java\u{0}script:x)".to_string(),
            "%%".to_string(),
            "==a==%%2026-01-01: ".to_string(),
            "==<img src=x>==%%<b> 2026-01-01: <script>x</script>\" onclick=\"y%%".to_string(),
            "> [!multi-column]\n> > [!note] <script>x</script>\n> > <img src=x>\n".to_string(),
            "> [!multi-column]- <svg onload=x>\n> > [!x\"y] \"><img>\n".to_string(),
            "> [!multi-column]\n".repeat(50),
            "https://exemplo.com/\"><script>x</script>".to_string(),
            "[<img src=x>\"](https://a.com/\"onclick=\"x)".to_string(),
            "<https://a.com/'\"&>".to_string(),
            "%%x%% ".repeat(300),
            "==a==%%2026-01-01: b%%".repeat(100),
        ];
        for h in hostil {
            let p = md(&h);
            so_marcacao_permitida(&p.html);
            assert!(!p.html.contains("<script"));
        }
    }

    // ---------- os três blocos de docs/bruno/PLANO-BLOCOS.md ----------

    fn no_ano(texto: &str) -> Pagina {
        let p = renderizar_no_ano(texto, "Nota.md", &mundo(), 2026);
        so_marcacao_permitida(&p.html);
        p
    }

    #[test]
    fn comentario_some_da_leitura_e_o_solto_fica() {
        for (nota, fica) in [
            ("antes %%some%% depois", "<p>antes  depois</p>\n"),
            (
                "a\n\n%%\nvárias\n\nlinhas 🦀\n%%\n\nb",
                "<p>a</p>\n<p>b</p>\n",
            ),
            ("50%% de desconto", "<p>50%% de desconto</p>\n"),
            ("", ""),
        ] {
            let p = no_ano(nota);
            assert_eq!(p.html, fica, "{nota:?}");
            assert!(p.comentarios.is_empty());
        }
        let p = no_ano("`%%código%%` e $%%m%%$\n\n```\n%%bloco%%\n```\n");
        for trecho in ["%%código%%", "%%m%%", "%%bloco%%"] {
            assert!(p.html.contains(trecho), "{trecho}: {}", p.html);
        }
        let p = no_ano("---\nk: \"%%v%%\"\n---\n");
        assert!(p.html.contains("%%v%%"), "{}", p.html);
    }

    #[test]
    fn entre_dois_enderecos_marcados_so_o_segundo_tem_comentario() {
        let nota = "==https://a.com== e ==https://b.com==%%2026-12-30: x%% Pagar. %%y%%";
        let p = no_ano(nota);
        assert_eq!(p.comentarios.len(), 1, "{}", p.html);
        assert_eq!(p.comentarios[0].abre, nota.find("==https://b").unwrap());
        assert_eq!(p.html.matches("<span class=\"num-comentario\"").count(), 1);
        assert_eq!(p.html.matches(">Resolver</span>").count(), 1);
        assert!(p.html.contains("Pagar."), "{}", p.html);
        assert!(!p.html.contains("%%"), "{}", p.html);
        assert_eq!(
            crate::logica::comentarios::resolver(nota, &p.comentarios[0]).as_deref(),
            Some("==https://a.com== e https://b.com Pagar. %%y%%")
        );
    }

    #[test]
    fn comentario_preso_vira_marca_numero_e_cartao() {
        let nota = "Ação ==duas semanas==%%Ana 2026-12-29: <b>ver</b> & \"já\"%% e ==outro==%%2025-01-02: y%%.\r\n\r\nfim %%comum%%";
        let p = no_ano(nota);
        assert!(
            p.html.contains("<mark class=\"comentado\" data-c=\"0\">duas semanas</mark><span class=\"num-comentario\" role=\"button\" tabindex=\"0\" data-c=\"0\">1</span>"),
            "{}",
            p.html
        );
        assert!(p.html.contains("data-c=\"1\">2</span>"), "{}", p.html);
        assert!(p.html.contains("<span class=\"com-autor\">Ana · 29/12</span><span class=\"com-texto\">&lt;b&gt;ver&lt;/b&gt; &amp; &quot;já&quot;</span>"), "{}", p.html);
        assert!(
            p.html
                .contains("<span class=\"com-autor\">02/01/2025</span>"),
            "{}",
            p.html
        );
        assert!(p.html.contains("data-k=\"0\" hidden=\"\""), "{}", p.html);
        assert!(
            p.html.contains(&format!(
                "data-r=\"1\" data-v=\"{}\">Resolver</span>",
                versao(nota)
            )),
            "{}",
            p.html
        );
        assert!(!p.html.contains("%%"), "{}", p.html);
        // Os cartões vêm depois do parágrafo, não no meio dele.
        assert!(p.html.find("</p>").unwrap() < p.html.find("cartao-comentario").unwrap());
        assert_eq!(p.comentarios.len(), 2);
        let c = &p.comentarios[0];
        assert_eq!(&nota[c.abre..c.abre + 2], "==");
        assert_eq!(&nota[c.fecha..c.fecha + 2], "==");
        assert_eq!(c.original, &nota[c.abre..c.fim]);
    }

    #[test]
    fn comentario_com_espaco_ou_data_errada_e_comum() {
        for nota in [
            "==a== %%2026-01-01: x%%",
            "==a==%%ontem: x%%",
            "==a==%%2026-13-01: x%%",
            "a%%2026-01-01: x%%",
            "`==a==`%%2026-01-01: x%%",
        ] {
            let p = no_ano(nota);
            assert!(p.comentarios.is_empty(), "{nota}");
            assert!(!p.html.contains("num-comentario"), "{}", p.html);
            assert!(!p.html.contains("2026-"), "{}", p.html);
        }
    }

    #[test]
    fn comentario_em_lista_tabela_titulo_e_callout() {
        let c = "%%2026-01-01: x%%";
        for nota in [
            format!("- ==a=={c}\n  - b\n"),
            format!("| h |\n|---|\n| ==a=={c} |\n"),
            format!("## ==a=={c}\n"),
            format!("> [!note] ==a=={c}\n> corpo\n"),
            format!("> [!note]- ==a=={c}\n"),
            format!("> ==a=={c}\n"),
        ] {
            let p = no_ano(&nota);
            assert_eq!(p.comentarios.len(), 1, "{nota:?}");
            assert_eq!(p.html.matches("cartao-comentario").count(), 1, "{}", p.html);
            assert!(p.html.contains("num-comentario"), "{}", p.html);
        }
        // O cartão nunca cai no meio da tabela.
        let p = no_ano(&format!("| h |\n|---|\n| ==a=={c} |\n| b |\n"));
        assert!(p.html.find("</table>").unwrap() < p.html.find("cartao-comentario").unwrap());
    }

    #[test]
    fn excalidraw_nao_muda() {
        let nota =
            "---\nexcalidraw-plugin: parsed\n---\n==a==%%2026-01-01: x%%\n%%\n## Drawing\n%%\n";
        let p = no_ano(nota);
        assert!(p.comentarios.is_empty());
        assert!(p.html.contains("Drawing"), "{}", p.html);
    }

    const COLUNAS: &str = "> [!Multi-Column]\r\n>\r\n> > [!todo] A fazer 🦀\r\n> > - [ ] pão\r\n> > - [x] café\r\n>\r\n> > [!note] Fazendo\r\n> > - [ ] ação\r\n";

    #[test]
    fn colunas_viram_moldura_sem_titulo_nem_icone() {
        let p = no_ano(COLUNAS);
        assert!(
            p.html
                .starts_with("<div class=\"colunas\">\n<div class=\"colunas-corpo\">"),
            "{}",
            p.html
        );
        assert_eq!(
            p.html.matches("<div class=\"callout callout-").count(),
            2,
            "{}",
            p.html
        );
        assert!(p.html.find("A fazer").unwrap() < p.html.find("Fazendo").unwrap());
        assert!(
            !p.html.contains("multi-column") && !p.html.contains("Multi-Column"),
            "{}",
            p.html
        );
        assert!(!p.html.contains("[!"), "{}", p.html);
        // Título escrito aparece; o que não é callout fica em largura inteira, na ordem.
        let p = no_ano("> [!multi-column] Quadro\n> antes\n>\n> > [!note] Um\n>\n> depois\n");
        assert!(
            p.html
                .contains("<div class=\"colunas-titulo\">Quadro</div>"),
            "{}",
            p.html
        );
        let ordem: Vec<usize> = ["antes", "Um", "depois"]
            .iter()
            .map(|x| p.html.find(x).unwrap())
            .collect();
        assert!(ordem.windows(2).all(|v| v[0] < v[1]), "{}", p.html);
        let p = no_ano("> [!multi-column]- Quadro\n> > [!note] Um\n");
        assert!(
            p.html.contains(
                "<details class=\"colunas\"><summary class=\"colunas-titulo\">Quadro</summary>"
            ),
            "{}",
            p.html
        );
    }

    #[test]
    fn colunas_sem_callout_filho_e_um_callout_comum() {
        for nota in [
            "> [!multi-column]\n> texto\n",
            "> [!multi-column]\n> > citação comum\n",
            "> [!multi-column]\n",
        ] {
            let p = no_ano(nota);
            assert!(p.html.contains("callout callout-"), "{nota:?}: {}", p.html);
            assert!(!p.html.contains("class=\"colunas\""), "{}", p.html);
        }
    }

    #[test]
    fn tarefa_dentro_da_coluna_marca_o_byte_certo() {
        let com = format!("%%um\r\ncomentário 🦀 antes%%\r\n\r\n{COLUNAS}");
        for nota in [COLUNAS.to_string(), com] {
            let p = no_ano(&nota);
            assert_eq!(p.tarefas.len(), 3);
            for (t, antes) in p.tarefas.iter().zip(["pão", "café", "ação"]) {
                let linha = &nota[t.byte..];
                assert!(
                    linha.starts_with('[') && linha[4..].starts_with(antes),
                    "{linha:?}"
                );
            }
            let novo = alternar_tarefa(&nota, p.tarefas[2].byte).unwrap();
            assert_eq!(novo, nota.replace("[ ] ação", "[x] ação"));
        }
    }

    #[test]
    fn linha_so_com_link_vira_cartao() {
        let p = no_ano(
            "https://docs.google.com/spreadsheets/d/abc\r\n[Loja & cia](https://maps.google.com/x)\r\n\r\nveja https://a.com\r\n",
        );
        assert_eq!(
            p.html.matches("class=\"cartao-link\"").count(),
            2,
            "{}",
            p.html
        );
        assert!(p.html.contains("Google Drive · planilha"), "{}", p.html);
        assert!(p.html.contains("data-a=\"0\""), "{}", p.html);
        assert_eq!(
            p.alvos[0],
            Alvo::Web("https://docs.google.com/spreadsheets/d/abc".into())
        );
        let p = no_ano(
            "[Planilha de preços](https://docs.google.com/spreadsheets/d/abc)\n<https://github.com/a/b>",
        );
        assert_eq!(
            p.html.matches("class=\"cartao-link\"").count(),
            2,
            "{}",
            p.html
        );
        assert!(p.html.contains("Planilha de preços"), "{}", p.html);
        assert_eq!(p.alvos.len(), 2);
    }

    #[test]
    fn link_no_meio_de_texto_lista_citacao_ou_tabela_nao_vira_cartao() {
        for nota in [
            "veja https://a.com",
            "https://a.com\ne mais texto",
            "- https://a.com",
            "> https://a.com",
            "| a |\n|---|\n| https://a.com |\n",
            "## https://a.com",
            "`https://a.com`",
            "```\nhttps://a.com\n```",
            "[x](javascript:alert(1))",
            "[[https://a.com]]",
            "![x](https://a.com/i.png)",
            "---\nurl: https://a.com\n---\n",
        ] {
            let p = no_ano(nota);
            assert!(!p.html.contains("cartao-link"), "{nota:?}: {}", p.html);
        }
    }

    #[test]
    fn decodificar_percentual_basico() {
        assert_eq!(decodificar_percentual("a%20b"), "a b");
        assert_eq!(decodificar_percentual("%C3%A7"), "ç");
        assert_eq!(decodificar_percentual("100%"), "100%");
        assert_eq!(decodificar_percentual("%zz"), "%zz");
        assert_eq!(decodificar_percentual("%"), "%");
    }
}
