//! Comentários `%%…%%` (sem Dioxus): o que some na Leitura, o que é um comentário preso a um
//! trecho (`==trecho==%%[Autor ]AAAA-MM-DD: texto%%`) e como resolver um deles.
//!
//! Regras (docs/bruno/PLANO-BLOCOS.md):
//! - dentro de código, fórmula, propriedades, HTML e endereço `http(s)`, `%%` é texto;
//! - `%%` sem par continua sendo texto: nunca se esconde o resto da nota;
//! - `$` que fecha seguido de dígito não é fórmula (`src/math.rs`): é preço;
//! - linha que só tinha comentário sai inteira: não parte parágrafo nem tabela;
//! - a nota é analisada um número fixo de vezes: o custo cresce em linha reta;
//! - nota do Excalidraw usa `%%` na própria estrutura: nada muda nela;
//! - resolver só apaga o que ainda está exatamente onde a tela viu.

use std::borrow::Cow;
use std::ops::Range;

use chrono::{Datelike, NaiveDate};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

/// Os trechos da nota que interessam a quem procura ou cria um comentário.
#[derive(Debug, Default)]
pub struct Zonas {
    /// Onde `%%` é só texto: código, fórmula, propriedades, HTML e endereço. Em ordem e sem
    /// sobreposição (a procura é binária).
    pub literais: Vec<Range<usize>>,
    /// Links e imagens inteiros (não se comenta um pedaço deles).
    pub links: Vec<Range<usize>>,
    pub tabelas: Vec<Range<usize>>,
}

// Só nos testes: quantas vezes a nota foi analisada (o custo não pode crescer com o número de
// comentários).
#[cfg(test)]
thread_local!(pub static ANALISES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

fn analisar(texto: &str, opcoes: Options) -> Parser<'_> {
    #[cfg(test)]
    ANALISES.with(|n| n.set(n.get() + 1));
    Parser::new_ext(texto, opcoes)
}

/// Ordena e junta as faixas que se tocam.
fn juntar(faixas: &mut Vec<Range<usize>>) {
    faixas.retain(|f| !f.is_empty());
    faixas.sort_unstable_by_key(|f| f.start);
    faixas.dedup_by(|b, a| {
        let junta = b.start <= a.end;
        if junta {
            a.end = a.end.max(b.end);
        }
        junta
    });
}

pub fn zonas(texto: &str) -> Zonas {
    let opcoes = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_WIKILINKS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut z = Zonas::default();
    let leitor = analisar(texto, opcoes).into_offset_iter();
    for (_, definicao) in leitor.reference_definitions().iter() {
        z.literais.push(definicao.span.clone());
    }
    // Links abertos: a faixa, onde o texto de dentro termina e se o endereço é tudo.
    let mut abertos: Vec<(Range<usize>, usize)> = Vec::new();
    for (evento, faixa) in leitor {
        if let Some((_, fim_do_texto)) = abertos.last_mut()
            && !matches!(evento, Event::End(TagEnd::Link))
        {
            *fim_do_texto = (*fim_do_texto).max(faixa.end);
        }
        match evento {
            Event::Code(_)
            | Event::Html(_)
            | Event::InlineHtml(_)
            | Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::MetadataBlock(_)) => {
                z.literais.push(faixa)
            }
            Event::Start(Tag::Table(_)) => z.tabelas.push(faixa),
            Event::Start(Tag::Image { .. }) => {
                z.links.push(faixa.clone());
                z.literais.push(faixa);
            }
            Event::Start(Tag::Link { link_type, .. }) => {
                z.links.push(faixa.clone());
                let tudo = matches!(
                    link_type,
                    LinkType::Autolink | LinkType::Email | LinkType::WikiLink { .. }
                );
                let comeco = if tudo { faixa.end } else { faixa.start + 1 };
                if tudo {
                    z.literais.push(faixa.clone());
                }
                abertos.push((faixa, comeco));
            }
            Event::End(TagEnd::Link) => {
                if let Some((faixa, fim_do_texto)) = abertos.pop()
                    && fim_do_texto < faixa.end
                {
                    z.literais.push(fim_do_texto..faixa.end);
                }
            }
            _ => {}
        }
    }
    // As fórmulas saem de uma segunda análise: a primeira não as vê, então o código de dentro de
    // um `$…$` recusado (preço) continua sendo código.
    if texto.contains('$') {
        for (evento, faixa) in analisar(texto, opcoes | Options::ENABLE_MATH).into_offset_iter() {
            let preco = texto
                .as_bytes()
                .get(faixa.end)
                .is_some_and(u8::is_ascii_digit);
            if matches!(evento, Event::DisplayMath(_))
                || (matches!(evento, Event::InlineMath(_)) && !preco)
            {
                z.literais.push(faixa);
            }
        }
    }
    juntar(&mut z.literais);
    let soltos = enderecos(texto, &z);
    z.literais.extend(soltos);
    juntar(&mut z.literais);
    z
}

fn dentro(zonas: &[Range<usize>], posicao: usize) -> bool {
    let i = zonas.partition_point(|z| z.end <= posicao);
    zonas.get(i).is_some_and(|z| z.start <= posicao)
}

/// Os endereços `http(s)://` escritos soltos no texto (os de destino de link já são literais).
/// Onde cada um termina segue o plano dos blocos, igual nos dois aplicativos: espaço, `<`, `>`,
/// `"`, crase, `*`, `~~`, `|` numa tabela, `)` ou `]` sem par, o `==%%` de um trecho aberto por
/// `==` antes na linha, e um `%%` que não é seguido de letra, número ou `/?#&=_-+%`. Uma passada.
fn enderecos(texto: &str, z: &Zonas) -> Vec<Range<usize>> {
    let mut achados = Vec::new();
    if !texto.contains("://") {
        return achados;
    }
    let minusculo = texto.to_ascii_lowercase();
    let b = minusculo.as_bytes();
    let mut tabelas = z.tabelas.clone();
    juntar(&mut tabelas);
    // O endereço aberto: onde começou e se está numa tabela.
    let mut aberto: Option<(usize, bool)> = None;
    let (mut parenteses, mut colchetes) = (0usize, 0usize);
    // Há um `==` abrindo antes, nesta linha? E até onde o último `==` foi lido.
    let (mut marcada, mut lido) = (false, 0);
    for (i, &c) in b.iter().enumerate() {
        if let Some((s, na_tabela)) = aberto {
            let resto = &b[i..];
            let corta = c.is_ascii_whitespace()
                || matches!(c, b'<' | b'>' | b'"' | b'`' | b'*')
                || (c == b')' && parenteses == 0)
                || (c == b']' && colchetes == 0)
                || (c == b'|' && na_tabela)
                || resto.starts_with(b"~~")
                // `==veja https://a.com==%%…%%`: o `==` fecha o trecho, não é do endereço.
                || (marcada && resto.starts_with(b"==%%"))
                || (resto.starts_with(b"%%") && !segue_no_endereco(&texto[i + 2..]))
                || (c >= 0x80
                    && texto.is_char_boundary(i)
                    && texto[i..].chars().next().is_some_and(char::is_whitespace));
            if !corta {
                match c {
                    b'(' => parenteses += 1,
                    b')' => parenteses -= 1,
                    b'[' => colchetes += 1,
                    b']' => colchetes -= 1,
                    _ => {}
                }
                continue;
            }
            achados.push(s..i);
            aberto = None;
        }
        if c == b'\n' {
            marcada = false;
        } else if i >= lido && b[i..].starts_with(b"==") && !dentro(&z.literais, i) {
            // Abre se o que vem depois não é espaço; o seguinte fecha.
            marcada = !marcada
                && texto[i + 2..]
                    .chars()
                    .next()
                    .is_some_and(|c| !c.is_whitespace());
            lido = i + 2;
        } else if (b[i..].starts_with(b"http://") || b[i..].starts_with(b"https://"))
            && !dentro(&z.literais, i)
        {
            aberto = Some((i, dentro(&tabelas, i)));
            (parenteses, colchetes) = (0, 0);
        }
    }
    if let Some((s, _)) = aberto {
        achados.push(s..texto.len());
    }
    achados
}

/// Depois de um `%%` dentro de um endereço: o que vem faz o `%%` ser parte dele?
fn segue_no_endereco(depois: &str) -> bool {
    depois
        .chars()
        .next()
        .is_some_and(|c| c.is_alphanumeric() || "/?#&=_-+%".contains(c))
}

/// O primeiro `%%` a partir de `desde` fora das zonas. Um `\%%` é texto: não abre nem fecha
/// (como no computador).
fn proximo(texto: &str, desde: usize, zonas: &[Range<usize>]) -> Option<usize> {
    let mut i = desde;
    while let Some(p) = texto.get(i..)?.find("%%") {
        let p = i + p;
        let barras = texto[..p].bytes().rev().take_while(|c| *c == b'\\').count();
        if !(dentro(zonas, p) || dentro(zonas, p + 1) || barras % 2 == 1) {
            return Some(p);
        }
        i = p + 1;
    }
    None
}

/// O arquivo é um desenho do Excalidraw? Pelo nome ou pela chave nas propriedades, como no
/// computador (`src/excalidraw/mod.rs`).
pub fn e_desenho(caminho: &str, texto: &str) -> bool {
    let nome = caminho.to_ascii_lowercase();
    if nome.ends_with(".excalidraw.md") || nome.ends_with(".excalidraw") {
        return true;
    }
    let mut linhas = texto
        .strip_prefix('\u{feff}')
        .unwrap_or(texto)
        .split_inclusive('\n');
    if linhas.next().map(str::trim_end) != Some("---") {
        return false;
    }
    let mut achou = false;
    for linha in linhas {
        if linha.trim_end() == "---" {
            return achou;
        }
        achou |= linha
            .strip_prefix("excalidraw-plugin")
            .is_some_and(|r| r.trim_start().starts_with(':'));
    }
    false
}

/// As faixas (com os `%%`) dos comentários da nota, em ordem. Uma análise da nota para todos
/// (como no computador): o que há dentro de um comentário pode deixar um `%%` à vista, nunca
/// esconder o que a análise marcou como texto.
pub fn achar(texto: &str, caminho: &str) -> Vec<Range<usize>> {
    let mut achados = Vec::new();
    if !texto.contains("%%") || e_desenho(caminho, texto) {
        return achados;
    }
    let literais = zonas(texto).literais;
    let mut posicao = 0;
    while let Some(abre) = proximo(texto, posicao, &literais) {
        let Some(fecha) = proximo(texto, abre + 2, &literais) else {
            break;
        };
        posicao = fecha + 2;
        achados.push(abre..posicao);
    }
    achados
}

/// Só recuo, marcas de citação e fim de linha.
fn em_branco(s: &str) -> bool {
    s.chars().all(|c| c.is_whitespace() || c == '>')
}

/// A nota sem os comentários, com o caminho de volta para as posições do arquivo. A linha que só
/// tinha comentário sai inteira.
pub struct Filtrado<'a> {
    pub texto: Cow<'a, str>,
    /// (posição no texto filtrado, total de bytes tirados até ali).
    saltos: Vec<(usize, usize)>,
    lugares: Vec<usize>,
}

/// Copia os pedaços de uma linha do original para o texto filtrado.
fn copiar(
    original: &str,
    pedacos: &mut Vec<Range<usize>>,
    texto: &mut String,
    saltos: &mut Vec<(usize, usize)>,
) {
    for p in pedacos.drain(..) {
        let tirado = p.start - texto.len();
        if saltos.last().map_or(0, |s| s.1) != tirado {
            saltos.push((texto.len(), tirado));
        }
        texto.push_str(&original[p]);
    }
}

impl<'a> Filtrado<'a> {
    pub fn novo(original: &'a str, comentarios: &[Range<usize>]) -> Self {
        if comentarios.is_empty() {
            return Self {
                texto: Cow::Borrowed(original),
                saltos: Vec::new(),
                lugares: Vec::new(),
            };
        }
        let mut texto = String::with_capacity(original.len());
        let mut saltos = Vec::new();
        let mut lugares = Vec::with_capacity(comentarios.len());
        // A linha do resultado que está sendo montada: os pedaços dela no original, quantos
        // bytes são, se só há branco e se um comentário saiu dela.
        let mut linha: Vec<Range<usize>> = Vec::new();
        let (mut bytes, mut vazia, mut tocada) = (0, true, false);
        let mut copiado = 0;
        let fim = original.len();
        for c in comentarios.iter().cloned().chain(std::iter::once(fim..fim)) {
            let mut inicio = copiado;
            for parte in original[copiado..c.start].split_inclusive('\n') {
                linha.push(inicio..inicio + parte.len());
                inicio += parte.len();
                bytes += parte.len();
                vazia &= em_branco(parte);
                if parte.ends_with('\n') {
                    if tocada && vazia {
                        linha.clear();
                    } else {
                        copiar(original, &mut linha, &mut texto, &mut saltos);
                    }
                    (bytes, vazia, tocada) = (0, true, false);
                }
            }
            if !c.is_empty() {
                lugares.push(texto.len() + bytes);
                tocada = true;
            }
            copiado = c.end;
        }
        if !(tocada && vazia) {
            copiar(original, &mut linha, &mut texto, &mut saltos);
        }
        Self {
            texto: Cow::Owned(texto),
            saltos,
            lugares,
        }
    }

    /// A posição no arquivo do byte `p` do texto filtrado.
    pub fn original(&self, p: usize) -> usize {
        let i = self.saltos.partition_point(|&(q, _)| q <= p);
        p + if i == 0 { 0 } else { self.saltos[i - 1].1 }
    }

    /// Onde, no texto filtrado, ficava o comentário de número `i` (o mesmo de `comentarios`). De
    /// um comentário cuja linha saiu o número não serve para nada (não está preso a trecho).
    pub fn lugar(&self, i: usize) -> usize {
        self.lugares[i]
    }
}

/// O que um comentário preso a um trecho diz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    pub autor: Option<String>,
    pub data: NaiveDate,
    pub texto: String,
}

/// `[Autor ]AAAA-MM-DD: texto` (o que vai entre os `%%`), numa linha só.
pub fn meta(conteudo: &str) -> Option<Meta> {
    if conteudo.contains(['\n', '\r']) {
        return None;
    }
    let b = conteudo.as_bytes();
    for i in 0..conteudo.len() {
        if i > 0 && b[i - 1] != b' ' {
            continue;
        }
        let Some(marca) = b.get(i..i + 12) else {
            break;
        };
        let formato = marca.iter().enumerate().all(|(k, c)| match k {
            4 | 7 => *c == b'-',
            10 => *c == b':',
            11 => *c == b' ',
            _ => c.is_ascii_digit(),
        });
        if !formato {
            continue;
        }
        let data = NaiveDate::parse_from_str(&conteudo[i..i + 10], "%Y-%m-%d").ok()?;
        let autor = conteudo[..i].trim_end();
        if i > 0 && (autor.is_empty() || conteudo.starts_with(char::is_whitespace)) {
            return None;
        }
        let texto = &conteudo[i + 12..];
        if texto.trim().is_empty() {
            return None;
        }
        return Some(Meta {
            autor: (i > 0).then(|| autor.to_string()),
            data,
            texto: texto.to_string(),
        });
    }
    None
}

/// `DD/MM`, com o ano quando não é o de agora.
pub fn data_curta(data: NaiveDate, ano_atual: i32) -> String {
    if data.year() == ano_atual {
        data.format("%d/%m").to_string()
    } else {
        data.format("%d/%m/%Y").to_string()
    }
}

fn numa_linha(s: &str) -> String {
    let mut s = s.replace("\r\n", " ").replace(['\n', '\r'], " ");
    while s.contains("%%") {
        s = s.replace("%%", "%");
    }
    s.trim().to_string()
}

/// O `%%…%%` a gravar. `None` se não sobrou texto.
pub fn montar(autor: &str, data: NaiveDate, texto: &str) -> Option<String> {
    let texto = numa_linha(texto);
    if texto.is_empty() {
        return None;
    }
    let autor = numa_linha(autor);
    let autor = autor.trim_matches('%').trim();
    let autor = if autor.is_empty() {
        String::new()
    } else {
        format!("{autor} ")
    };
    // Um `%` colado no fecho viraria o fecho e uma `\\` o anularia: entra um espaço.
    let folga = if texto.ends_with(['%', '\\']) {
        " "
    } else {
        ""
    };
    Some(format!(
        "%%{autor}{}: {texto}{folga}%%",
        data.format("%Y-%m-%d")
    ))
}

/// Um comentário preso a um trecho, como a Leitura o viu (posições em bytes no arquivo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ancorado {
    /// Onde começa o `==` que abre o trecho.
    pub abre: usize,
    /// Onde começa o `==` que fecha.
    pub fecha: usize,
    /// Onde o `%%…%%` termina.
    pub fim: usize,
    /// O arquivo de `abre` até `fim`, para conferir antes de mexer.
    pub original: String,
}

/// Apaga o `%%…%%` e tira o `==` do trecho. `None` se o que está ali já não é o que a tela viu.
pub fn resolver(texto: &str, c: &Ancorado) -> Option<String> {
    let atual = texto.get(c.abre..c.fim)?;
    let (abre, fecha) = (c.abre, c.fecha);
    if atual != c.original
        || fecha < abre + 2
        || !atual.starts_with("==")
        || !texto.get(fecha..c.fim)?.starts_with("==%%")
        || !atual.ends_with("%%")
    {
        return None;
    }
    let mut s = String::with_capacity(texto.len());
    s.push_str(&texto[..abre]);
    s.push_str(&texto[abre + 2..fecha]);
    s.push_str(&texto[c.fim..]);
    Some(s)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn some(texto: &str) -> String {
        let c = achar(texto, "Nota.md");
        Filtrado::novo(texto, &c).texto.into_owned()
    }

    #[test]
    fn some_na_linha_e_em_varias_linhas() {
        assert_eq!(some("a %%b%% c"), "a  c");
        assert_eq!(some("%%x%%"), "");
        assert_eq!(some("a\n%%\nb\n\nc\n%%\nd"), "a\nd");
        assert_eq!(some("ação 🦀 %%café 🎉%% fim"), "ação 🦀  fim");
        assert_eq!(some("a %%b\r\nc%% d\r\n"), "a  d\r\n");
        assert_eq!(some("%%a%%%%b%% z"), " z");
        assert_eq!(some("> a\n> %%\n> escondido\n> %%\n> b"), "> a\n> b");
    }

    #[test]
    fn sem_par_continua_visivel() {
        for texto in [
            "100%% certo",
            "a %% b\n\nresto da nota",
            "100%% e depois `%%`",
            "100%% e\n\n```matlab\n%% seção\n```\n",
            "%",
            "%%",
            "",
            "\\%%a%%",
            "%%a\\%% fim",
        ] {
            assert_eq!(some(texto), texto, "{texto:?}");
        }
        // Três: o primeiro par some, o terceiro fica.
        assert_eq!(some("a %%b%% c %% d"), "a  c %% d");
    }

    #[test]
    fn dentro_de_codigo_formula_propriedades_e_endereco_e_texto() {
        for texto in [
            "`%%a%%`",
            "```\n%%a%%\n```\n",
            "~~~\n%%a%%\n~~~\n",
            "    %%a%%\n",
            "$%%a%%$",
            "$$\n%%a%%\n$$\n",
            "---\nk: '%%a%%'\n---\ncorpo",
            "<div>\n%%a%%\n</div>\n",
            "[x](https://a.com/%%20%%)",
            "<https://a.com/%%20%%>",
            "![x](a%%b%%.png)",
            "[[Nota %%a%%]]",
        ] {
            assert_eq!(some(texto), texto, "{texto:?}");
        }
        // O que está no comentário não protege o fecho nem o que vem depois.
        assert_eq!(some("a %%usa `%%` aqui%% b"), "a  b");
        // Crase solta no comentário que fecha com outra depois: na dúvida, nada some.
        let duvida = "a %%crase ` solta%% b `c` d";
        assert_eq!(some(duvida), duvida);
        assert_eq!(some("%%\n```\ncódigo\n```\n%%\nfim"), "fim");
    }

    #[test]
    fn linha_so_de_comentario_sai_inteira() {
        assert_eq!(some("a\n%%x%%\nb"), "a\nb");
        assert_eq!(some("a\r\n  %%x%% %%y%%  \r\nb"), "a\r\nb");
        assert_eq!(
            some("| a |\n|---|\n%%x%%\n| 1 |\n"),
            "| a |\n|---|\n| 1 |\n"
        );
        assert_eq!(some("> a\n> %%x%%\n> b"), "> a\n> b");
        assert_eq!(some("a\n%%x%%"), "a\n");
        assert_eq!(some("a\n\n\nb %%x%%\n"), "a\n\n\nb \n");
        // Marcador de lista não é linha vazia; sem comentário, a linha em branco fica.
        assert_eq!(some("- %%x%%\nfim"), "- \nfim");
        let texto = "%%a%%\n%%b%%\num ==dois== %%c%%\n> %%d%%\ntrês";
        let c = achar(texto, "n.md");
        let f = Filtrado::novo(texto, &c);
        assert_eq!(f.texto, "um ==dois== \ntrês");
        for palavra in ["um", "dois", "três"] {
            let p = f.texto.find(palavra).unwrap();
            assert_eq!(&texto[f.original(p)..][..palavra.len()], palavra);
        }
    }

    #[test]
    fn preco_com_cifrao_nao_e_formula() {
        assert_eq!(
            some("==R$10==%%2026-12-30: era R$12%% hoje"),
            "==R$10== hoje"
        );
        assert_eq!(some("De R$10 %%nota%% ou R$20"), "De R$10  ou R$20");
        assert_eq!(some("de R$10 por %%x%% R$20"), "de R$10 por  R$20");
        // Fórmula de verdade continua protegendo, e o código dentro de um preço também.
        assert_eq!(some("$a %%b%% c$ x"), "$a %%b%% c$ x");
        assert_eq!(some("R$10 `%%y%%` R$20"), "R$10 `%%y%%` R$20");
    }

    #[test]
    fn por_cento_dentro_de_endereco_e_de_html_e_texto() {
        for texto in [
            "https://a.com/?q=1%%2%%3",
            "veja HTTP://a.com/%%x%%y aqui",
            "[t](https://a.com/?q=1%%2%%3)",
            "a <!-- %%x%% --> b",
            "<span title=\"%%\">a</span> e <b data=\"%%\">",
            "<!--\n%%\nx\n%%\n-->\n",
        ] {
            assert_eq!(some(texto), texto, "{texto:?}");
        }
        // Comentário que encosta num endereço sem ser dele.
        for (texto, sobra) in [
            ("%%ver https://a.com%% fim", " fim"),
            ("%%https://a.com%% fim", " fim"),
            ("a %%ver https://a.com%%. b", "a . b"),
            ("https://a.com%% nota %%", "https://a.com"),
            (
                "[https://a.com](https://a.com)%%x%% fim",
                "[https://a.com](https://a.com) fim",
            ),
            ("(veja https://a.com)%%x%% fim", "(veja https://a.com) fim"),
            (
                "| https://a.com|%%x%% |\n|---|---|\n",
                "| https://a.com| |\n|---|---|\n",
            ),
            ("==https://a.com==%%2026-12-30: x%%", "==https://a.com=="),
            (
                "https://a.com/?t=ab==%%20 %%x%%",
                "https://a.com/?t=ab==%%20 ",
            ),
        ] {
            assert_eq!(some(texto), sobra, "{texto:?}");
        }
        // Endereço no fim do comentário: o formato é o mesmo, sem espaço antes do fecho. Colado
        // numa letra, o `%%` passa a ser do endereço e nada some.
        let dia = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let feito = montar("", dia, "ver https://a.com/x").unwrap();
        assert_eq!(feito, "%%2026-12-30: ver https://a.com/x%%");
        assert_eq!(some(&format!("==a=={feito} b")), "==a== b");
        let colado = format!("==a=={feito}b");
        assert_eq!(some(&colado), colado);
    }

    /// A tabela de "Onde o endereço solto termina" do plano, que o computador também testa.
    #[test]
    fn onde_o_endereco_solto_termina() {
        for (entrada, leitura) in [
            ("https://a.com/?q=1%%2%%3", "https://a.com/?q=1%%2%%3"),
            (
                "**https://a.com**%%nota%% Pagar até sexta. %%outra%%",
                "**https://a.com** Pagar até sexta. ",
            ),
            (
                "veja \"https://a.com\"%%nota%% fim",
                "veja \"https://a.com\" fim",
            ),
            ("%%ver https://a.com%%. b", ". b"),
            ("https://a.com%% nota %% b", "https://a.com b"),
            (
                "==https://a.com==%%2026-12-30: x%% b",
                "==https://a.com== b",
            ),
            (
                "https://a.com/?t=ab==%%20 %%x%% b",
                "https://a.com/?t=ab==%%20  b",
            ),
            ("(https://a.com)%%x%% b", "(https://a.com) b"),
            (
                "[t](https://a.com/1%%2)%%x%% b",
                "[t](https://a.com/1%%2) b",
            ),
        ] {
            assert_eq!(some(entrada), leitura, "{entrada:?}");
        }
        // Cada corte da regra, com um comentário colado no que vem depois.
        for fim in ["<", ">", "\"", "`", "*", "~~", ")", "]"] {
            let texto = format!("https://a.com{fim}%%x%%a");
            assert_eq!(some(&texto), format!("https://a.com{fim}a"), "{texto:?}");
        }
        // O que tem par, um `~` só e um `|` fora de tabela são do endereço.
        for texto in [
            "https://a.com/(x)%%2",
            "http://[::1]/%%2",
            "https://a.com/~a%%2",
            "https://a.com/a|b%%2",
            "https://a.com/%%é",
        ] {
            assert_eq!(some(&format!("{texto} %%x%%.")), format!("{texto} ."));
        }
        // O `==` que abriu já fechou: o do endereço continua dele.
        assert_eq!(
            some("==a== https://a.com/?t==%%20 %%x%%."),
            "==a== https://a.com/?t==%%20 ."
        );
    }

    #[test]
    fn a_nota_e_analisada_um_numero_fixo_de_vezes() {
        let analises = |texto: &str| {
            let antes = ANALISES.with(|n| n.get());
            let achados = achar(texto, "n.md").len();
            (achados, ANALISES.with(|n| n.get()) - antes)
        };
        let maldoso = "%%\n%%\n".repeat(1_900_000 / 6);
        assert_eq!(analises(&maldoso), (maldoso.len() / 6, 1));
        let legitimo = "a %%x `y`\n~z~ <b>\n%% b\n\n".repeat(500);
        assert_eq!(analises(&legitimo), (500, 1));
        assert_eq!(analises(&format!("{legitimo}R$ 1")), (500, 2));
        // Uma corrida enorme de endereços colados é olhada uma vez só.
        let colados = format!("==a {}%%x%%", "http://==%%".repeat(20_000));
        assert_eq!(analises(&colados).1, 1);
        let juntos = "http://".repeat(100_000) + " %%x%%";
        assert_eq!(analises(&juntos), (1, 1));
    }

    #[test]
    fn excalidraw_nao_muda() {
        let desenho = "---\n\nexcalidraw-plugin: parsed\n\n---\n%%\n## Drawing\n%%\n";
        assert!(achar(desenho, "Nota.md").is_empty());
        assert!(
            achar(
                "\u{feff}---\r\nexcalidraw-plugin: raw\r\n---\r\n%%a%%",
                "n.md"
            )
            .is_empty()
        );
        assert!(achar("%%a%%", "Desenhos/Plano.excalidraw.md").is_empty());
        assert!(achar("%%a%%", "Plano.EXCALIDRAW.MD").is_empty());
        // A chave no corpo não faz um desenho.
        assert_eq!(achar("excalidraw-plugin: x %%a%%", "n.md").len(), 1);
    }

    #[test]
    fn posicoes_voltam_para_o_arquivo() {
        let texto = "%%á%% um %%🦀%% dois %%c%%";
        let c = achar(texto, "n.md");
        let f = Filtrado::novo(texto, &c);
        assert_eq!(f.texto, " um  dois ");
        for palavra in ["um", "dois"] {
            let p = f.texto.find(palavra).unwrap();
            assert_eq!(&texto[f.original(p)..][..palavra.len()], palavra);
        }
    }

    #[test]
    fn meta_do_comentario() {
        let dia = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();
        assert_eq!(
            meta("Bruno 2026-12-29: Confirmar o prazo."),
            Some(Meta {
                autor: Some("Bruno".into()),
                data: dia,
                texto: "Confirmar o prazo.".into()
            })
        );
        let m = meta("2026-12-29: ok: sim").unwrap();
        assert_eq!((m.autor, m.texto.as_str()), (None, "ok: sim"));
        let m = meta("Ana  2026-12-29: x").unwrap();
        assert_eq!(m.autor.as_deref(), Some("Ana"));
        let m = meta("João da Silva 2026-12-29: é 🦀").unwrap();
        assert_eq!(m.autor.as_deref(), Some("João da Silva"));
        for comum in [
            "nota",
            "2026-13-01: x",
            "2026-02-30: x",
            "2026-1-1: x",
            "2026-12-29:x",
            "2026-12-29 x",
            "Bruno2026-12-29: x",
            " 2026-12-29: x",
            "2026-12-29: ",
            "a\n2026-12-29: x",
            "2026-12-29: x\ny",
            "",
            "éééééééééééé",
        ] {
            assert_eq!(meta(comum), None, "{comum:?}");
        }
        assert_eq!(data_curta(dia, 2026), "29/12");
        assert_eq!(data_curta(dia, 2027), "29/12/2026");
    }

    #[test]
    fn montar_limpa_quebras_e_porcentos() {
        let dia = NaiveDate::from_ymd_opt(2027, 1, 5).unwrap();
        assert_eq!(
            montar("", dia, "  um\r\ndois\ntrês ").as_deref(),
            Some("%%2027-01-05: um dois três%%")
        );
        assert_eq!(
            montar(" Ana\n%% ", dia, "a %%%% b").as_deref(),
            Some("%%Ana 2027-01-05: a % b%%")
        );
        assert_eq!(
            montar("", dia, "desconto 50%").as_deref(),
            Some("%%2027-01-05: desconto 50% %%")
        );
        assert_eq!(
            montar("", dia, "C:\\").as_deref(),
            Some("%%2027-01-05: C:\\ %%")
        );
        assert_eq!(montar("x", dia, " \n "), None);
        let feito = montar("", dia, "desconto 50%").unwrap();
        assert_eq!(some(&format!("a {feito} b")), "a  b");
        assert!(meta(&feito[2..feito.len() - 2]).is_some());
    }

    #[test]
    fn resolver_so_o_que_ainda_esta_la() {
        let texto = "a ==dois 🦀==%%2027-01-05: x%% fim";
        let abre = texto.find("==").unwrap();
        let fecha = texto.rfind("==").unwrap();
        let fim = texto.rfind("%%").unwrap() + 2;
        let c = Ancorado {
            abre,
            fecha,
            fim,
            original: texto[abre..fim].to_string(),
        };
        assert_eq!(resolver(texto, &c).as_deref(), Some("a dois 🦀 fim"));
        assert_eq!(resolver(&format!("z{texto}"), &c), None);
        assert_eq!(resolver(&texto.replace("x%%", "y%%"), &c), None);
        assert_eq!(resolver("", &c), None);
    }
}
