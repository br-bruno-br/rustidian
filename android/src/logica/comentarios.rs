//! Comentários `%%…%%` (sem Dioxus): o que some na Leitura, o que é um comentário preso a um
//! trecho (`==trecho==%%[Autor ]AAAA-MM-DD: texto%%`) e como resolver um deles.
//!
//! Regras (docs/bruno/PLANO-BLOCOS.md):
//! - dentro de código, fórmula, propriedades, HTML e endereço de link, `%%` é texto;
//! - `%%` sem par continua sendo texto: nunca se esconde o resto da nota;
//! - nota do Excalidraw usa `%%` na própria estrutura: nada muda nela;
//! - resolver só apaga o que ainda está exatamente onde a tela viu.

use std::borrow::Cow;
use std::ops::Range;

use chrono::{Datelike, NaiveDate};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

/// Os trechos da nota que interessam a quem procura ou cria um comentário.
#[derive(Debug, Default)]
pub struct Zonas {
    /// Onde `%%` é só texto: código, fórmula, propriedades, HTML e endereço de link.
    pub literais: Vec<Range<usize>>,
    /// Links e imagens inteiros (não se comenta um pedaço deles).
    pub links: Vec<Range<usize>>,
    pub tabelas: Vec<Range<usize>>,
}

pub fn zonas(texto: &str) -> Zonas {
    let opcoes = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_WIKILINKS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_MATH;
    let mut z = Zonas::default();
    let leitor = Parser::new_ext(texto, opcoes).into_offset_iter();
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
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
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
    z
}

fn dentro(zonas: &[Range<usize>], posicao: usize) -> bool {
    zonas.iter().any(|z| z.contains(&posicao))
}

/// O primeiro `%%` a partir de `desde` fora das zonas. Um `\%%` é texto: não abre nem fecha
/// (como no computador).
fn proximo(texto: &str, desde: usize, zonas: &[Range<usize>]) -> Option<usize> {
    let mut i = desde;
    while let Some(p) = texto.get(i..)?.find("%%") {
        let p = i + p;
        let barras = texto[..p].bytes().rev().take_while(|c| *c == b'\\').count();
        if !(dentro(zonas, p) || barras % 2 == 1) {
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

/// As faixas (com os `%%`) dos comentários da nota, em ordem.
pub fn achar(texto: &str, caminho: &str) -> Vec<Range<usize>> {
    let mut achados = Vec::new();
    if !texto.contains("%%") || e_desenho(caminho, texto) {
        return achados;
    }
    // Os comentários já achados viram `x` (mesmo tamanho, mesmas linhas): a crase ou a cerca
    // escrita dentro de um não muda o que vem depois dele.
    let mut mascara = texto.to_string();
    let mut literais = zonas(&mascara).literais;
    let mut posicao = 0;
    while let Some(abre) = proximo(&mascara, posicao, &literais) {
        let Some(fecha) = proximo(&mascara, abre + 2, &literais) else {
            break;
        };
        let faixa = abre..fecha + 2;
        let refazer = mascara[faixa.clone()].contains(['`', '$', '~', '<', '\n']);
        let coberto: String = mascara[faixa.clone()]
            .bytes()
            .map(|b| match b {
                b'\n' => '\n',
                b'\r' => '\r',
                _ => 'x',
            })
            .collect();
        mascara.replace_range(faixa.clone(), &coberto);
        posicao = faixa.end;
        achados.push(faixa);
        if refazer {
            literais = zonas(&mascara).literais;
        }
    }
    achados
}

/// A nota sem os comentários, com o caminho de volta para as posições do arquivo.
pub struct Filtrado<'a> {
    pub texto: Cow<'a, str>,
    /// (posição no texto filtrado, total de bytes tirados até ali).
    saltos: Vec<(usize, usize)>,
}

impl<'a> Filtrado<'a> {
    pub fn novo(original: &'a str, comentarios: &[Range<usize>]) -> Self {
        if comentarios.is_empty() {
            return Self {
                texto: Cow::Borrowed(original),
                saltos: Vec::new(),
            };
        }
        let mut texto = String::with_capacity(original.len());
        let mut saltos = Vec::with_capacity(comentarios.len());
        let (mut copiado, mut tirado) = (0, 0);
        for c in comentarios {
            texto.push_str(&original[copiado..c.start]);
            tirado += c.len();
            saltos.push((texto.len(), tirado));
            copiado = c.end;
        }
        texto.push_str(&original[copiado..]);
        Self {
            texto: Cow::Owned(texto),
            saltos,
        }
    }

    /// A posição no arquivo do byte `p` do texto filtrado.
    pub fn original(&self, p: usize) -> usize {
        let i = self.saltos.partition_point(|&(q, _)| q <= p);
        p + if i == 0 { 0 } else { self.saltos[i - 1].1 }
    }

    /// Onde, no texto filtrado, ficava o comentário de número `i` (o mesmo de `comentarios`).
    pub fn lugar(&self, i: usize) -> usize {
        self.saltos[i].0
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
    // Um `%` colado no fecho viraria o fecho, e uma `\` o anularia: entra um espaço.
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
        assert_eq!(some("a\n%%\nb\n\nc\n%%\nd"), "a\n\nd");
        assert_eq!(some("ação 🦀 %%café 🎉%% fim"), "ação 🦀  fim");
        assert_eq!(some("a %%b\r\nc%% d\r\n"), "a  d\r\n");
        assert_eq!(some("%%a%%%%b%% z"), " z");
        assert_eq!(some("> a\n> %%\n> escondido\n> %%\n> b"), "> a\n> \n> b");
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
        assert_eq!(some("%%\n```\ncódigo\n```\n%%\nfim"), "\nfim");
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
