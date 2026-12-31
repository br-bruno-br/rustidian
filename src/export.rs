//! Exportar uma nota (item 20): Markdown e cofre viram um HTML de um arquivo só, e o PDF sai desse
//! HTML pelo Microsoft Edge que vem com o Windows. Aqui só há função pura: nada de janela, nada de
//! diálogo; quem escolhe onde gravar é `export_ui` (no binário).
//!
//! O HTML sai do mesmo `pulldown-cmark` e das mesmas opções que a leitura do app usa (tabelas,
//! tarefas, tachado, matemática), mais as notas de rodapé. As imagens do cofre entram como
//! `data:` em base64 (o SVG como texto, sem rasterizar), o que o Obsidian tem e o HTML solto não:
//! `[[Nota]]` vira o texto, `![[Nota]]` vira `[Nota]`, o front matter some e HTML cru da nota nunca
//! roda no arquivo exportado.
use crate::{assets, callouts::Callout, paths};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::{
    collections::HashMap,
    ffi::OsString,
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

/// `strictLineBreaks` do `.obsidian/app.json` do cofre aberto: desligado (o padrão do Obsidian),
/// a quebra de linha simples sai como quebra.
static STRICT_LINE_BREAKS: AtomicBool = AtomicBool::new(false);

pub fn set_strict_line_breaks(strict: bool) {
    STRICT_LINE_BREAKS.store(strict, Ordering::Relaxed);
}

/// Uma imagem do cofre, lida para dentro do HTML.
pub struct Image {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

pub const EDGE_MISSING: &str =
    "Não achei o Microsoft Edge para gerar o PDF; exporte em HTML e imprima como PDF";

/// A maior imagem que entra no arquivo (um base64 de 25 MiB já é um HTML de 33 MiB).
const MAX_IMAGE_BYTES: u64 = 25 * 1024 * 1024;
/// O mesmo teto do leitor de SVG do app (`svg_loader`): um SVG maior que isto não é um desenho.
const MAX_SVG_BYTES: u64 = 10 * 1024 * 1024;

/// O tipo da imagem pela extensão; `None` para o que o HTML exportado não embute.
pub fn mime_for(path: &Path) -> Option<&'static str> {
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "bmp" => "image/bmp",
            "svg" => "image/svg+xml",
            _ => return None,
        },
    )
}

/// Lê uma imagem do disco para o HTML. O SVG vai como texto, só se parecer SVG e couber no teto.
pub fn read_image_file(path: &Path) -> Option<Image> {
    let mime = mime_for(path)?;
    let size = std::fs::metadata(path).ok()?.len();
    let limit = if mime == "image/svg+xml" {
        MAX_SVG_BYTES
    } else {
        MAX_IMAGE_BYTES
    };
    if size > limit {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if mime == "image/svg+xml" {
        let start = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]).to_ascii_lowercase();
        if !start.contains("<svg") {
            return None;
        }
    }
    Some(Image { bytes, mime })
}

/// O texto depois do front matter. Sem a linha de fechamento, não há front matter.
fn strip_front_matter(source: &str) -> &str {
    // O BOM de alguns editores do Windows não pode esconder a primeira linha `---`.
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut lines = source.split_inclusive('\n');
    if lines
        .next()
        .is_none_or(|line| line.trim_end_matches(['\r', '\n']) != "---")
    {
        return source;
    }
    let mut offset = source.find('\n').map_or(source.len(), |end| end + 1);
    for line in lines {
        offset += line.len();
        if matches!(line.trim_end_matches(['\r', '\n']), "---" | "...") {
            return &source[offset..];
        }
    }
    source
}

/// Se o destino é uma imagem do cofre (nem da internet, nem `data:`, nem outro tipo de arquivo).
fn is_vault_image(target: &str) -> bool {
    let name = target.split(['#', '?']).next().unwrap_or(target);
    !assets::is_remote(target) && !target.starts_with("data:") && assets::is_image(Path::new(name))
}

/// Os destinos das imagens do cofre que a nota usa, como estão escritos nela e sem repetir.
/// Quem exporta resolve cada um no cofre e devolve o arquivo em `note_to_html`.
pub fn image_targets(source: &str) -> Vec<String> {
    let body = strip_front_matter(source);
    let mut targets: Vec<String> = Vec::new();
    for image in assets::embedded_images(body) {
        if is_vault_image(&image.target) && !targets.contains(&image.target) {
            targets.push(image.target);
        }
    }
    targets
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    push_escaped(&mut out, text);
    out
}

fn push_escaped(out: &mut String, text: &str) {
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
}

/// Texto que entra no Markdown sem virar Markdown: cada pontuação ASCII leva uma barra.
fn escape_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(character);
    }
    out
}

/// O que um `[[destino]]` sem rótulo mostra: o nome, e a seção depois de " > ".
fn wiki_label(target: &str) -> String {
    if let Some((_, label)) = target.split_once('|') {
        let label = label.trim();
        if !label.is_empty() {
            return label.to_owned();
        }
    }
    let target = target.split('|').next().unwrap_or(target).trim();
    match target.split_once('#') {
        Some((note, section)) => {
            let section = section.trim_start_matches('^').trim();
            let note = note.trim();
            match (note.is_empty(), section.is_empty()) {
                (_, true) => note.to_owned(),
                (true, false) => section.to_owned(),
                (false, false) => format!("{note} > {section}"),
            }
        }
        None => target.to_owned(),
    }
}

fn data_uri(image: &Image) -> String {
    use base64::Engine;
    format!(
        "data:{};base64,{}",
        image.mime,
        base64::engine::general_purpose::STANDARD.encode(&image.bytes)
    )
}

/// A imagem pelo destino escrito na nota: `data:` decodifica, internet nunca, o resto é do cofre.
fn load_image(target: &str, read_image: &dyn Fn(&str) -> Option<Image>) -> Option<Image> {
    if target.starts_with("data:") {
        let uri = assets::data_image_uri(target)?;
        let (bytes, mime) = assets::data_image(&uri)?;
        return Some(Image {
            bytes: bytes.to_vec(),
            mime,
        });
    }
    if assets::is_remote(target) || !is_vault_image(target) {
        return None;
    }
    read_image(target)
}

/// A nota sem front matter e com tudo o que o Obsidian entende e o HTML solto não já trocado por
/// Markdown comum: imagens por `![alt](data:...)` (ou pelo texto do link se faltar), `![[Nota]]`
/// por `[Nota]` e `[[Nota|rótulo]]` pelo rótulo.
fn prepare(body: &str, read_image: &dyn Fn(&str) -> Option<Image>) -> String {
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for image in assets::embedded_images(body) {
        let wiki = body[image.range.clone()].starts_with("![[");
        let name = image.target.split('#').next().unwrap_or(&image.target);
        let text = if wiki && !is_vault_image(&image.target) && !image.target.starts_with("data:") {
            // Embed de nota (ou de PDF): só o nome, entre colchetes.
            format!("\\[{}\\]", escape_markdown(name.trim()))
        } else if let Some(loaded) = load_image(&image.target, read_image) {
            let alt = match image.alt.rsplit_once('|') {
                Some((alt, _)) if image.width.is_some() && !image.html => alt.to_owned(),
                _ if wiki && image.width.is_some() => image.target.clone(),
                _ => image.alt.clone(),
            };
            format!("![{}](<{}>)", escape_markdown(&alt), data_uri(&loaded))
        } else {
            let shown = paths::decode(&image.target).unwrap_or_else(|| image.target.clone());
            escape_markdown(&shown)
        };
        edits.push((image.range, text));
    }
    for (range, target) in crate::vault::wiki_spans(body) {
        if edits
            .iter()
            .any(|(done, _)| range.start < done.end && done.start < range.end)
        {
            continue;
        }
        edits.push((range, escape_markdown(&wiki_label(&target))));
    }
    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut text = body.to_owned();
    for (range, replacement) in edits {
        text.replace_range(range, &replacement);
    }
    text
}

/// O HTML cru da nota só passa se for uma etiqueta simples de formatação, sem atributos: o resto
/// aparece como texto, e nenhum script roda no arquivo exportado.
fn safe_html(html: &str) -> String {
    let trimmed = html.trim();
    if trimmed.starts_with("<!--") {
        return String::new();
    }
    let inner = trimmed
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
        .map(|rest| rest.trim_end_matches('/').trim_end());
    if let Some(inner) = inner {
        let name = inner.strip_prefix('/').unwrap_or(inner);
        if matches!(
            name.to_ascii_lowercase().as_str(),
            "br" | "hr"
                | "kbd"
                | "sub"
                | "sup"
                | "mark"
                | "u"
                | "b"
                | "i"
                | "em"
                | "strong"
                | "small"
                | "s"
                | "del"
                | "ins"
                | "abbr"
                | "details"
                | "summary"
                | "center"
        ) {
            return html.to_owned();
        }
    }
    escape(html)
}

fn slug(label: &str) -> String {
    label
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect()
}

#[derive(Default)]
struct Writer {
    out: String,
    aligns: Vec<Alignment>,
    cell: usize,
    in_head: bool,
    footnotes: HashMap<String, usize>,
    /// O destino e o texto alternativo da imagem que está sendo lida.
    image: Option<(String, String)>,
    /// Um callout por citação aberta (`None`: citação comum).
    quotes: Vec<Option<Callout>>,
    /// Para cada citação aberta, se virou a moldura das colunas.
    columns: Vec<bool>,
    /// Cada link aberto: se vira `<a>` ou só texto.
    links: Vec<bool>,
    /// A quebra de linha simples fica só como espaço (`strictLineBreaks`).
    strict_breaks: bool,
}

impl Writer {
    fn footnote_number(&mut self, label: &str) -> usize {
        let next = self.footnotes.len() + 1;
        *self.footnotes.entry(label.to_owned()).or_insert(next)
    }

    fn in_callout_header(&self, range: &Range<usize>) -> bool {
        self.quotes
            .iter()
            .flatten()
            .any(|callout| range.start >= callout.marker.start && range.end <= callout.header.end)
    }

    fn event(&mut self, body: &str, event: Event, range: Range<usize>) {
        if self.in_callout_header(&range)
            && matches!(
                event,
                Event::Text(_)
                    | Event::Code(_)
                    | Event::InlineMath(_)
                    | Event::DisplayMath(_)
                    | Event::SoftBreak
                    | Event::HardBreak
                    | Event::Start(
                        Tag::Strong | Tag::Emphasis | Tag::Strikethrough | Tag::Link { .. }
                    )
                    | Event::End(
                        TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough | TagEnd::Link
                    )
            )
        {
            return;
        }
        if let Some((_, alt)) = &mut self.image {
            match event {
                Event::Text(text) | Event::Code(text) => alt.push_str(&text),
                Event::SoftBreak | Event::HardBreak => alt.push(' '),
                Event::End(TagEnd::Image) => {
                    let (source, alt) = self.image.take().unwrap_or_default();
                    if source.starts_with("data:image/") {
                        self.out.push_str("<img src=\"");
                        push_escaped(&mut self.out, &source);
                        self.out.push_str("\" alt=\"");
                        push_escaped(&mut self.out, &alt);
                        self.out.push_str("\">");
                    } else {
                        push_escaped(&mut self.out, &alt);
                    }
                }
                _ => {}
            }
            return;
        }
        match event {
            Event::Start(tag) => self.start(body, tag, range),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => push_escaped(&mut self.out, &text),
            Event::Code(text) => {
                self.out.push_str("<code>");
                push_escaped(&mut self.out, &text);
                self.out.push_str("</code>");
            }
            Event::InlineMath(text) => {
                self.out.push_str("<code class=\"math\">");
                push_escaped(&mut self.out, &text);
                self.out.push_str("</code>");
            }
            Event::DisplayMath(text) => {
                self.out.push_str("<pre class=\"math\">");
                push_escaped(&mut self.out, &text);
                self.out.push_str("</pre>\n");
            }
            Event::Html(html) | Event::InlineHtml(html) => self.out.push_str(&safe_html(&html)),
            Event::FootnoteReference(label) => {
                let number = self.footnote_number(&label);
                self.out.push_str(&format!(
                    "<sup class=\"footnote-reference\"><a href=\"#fn-{}\">{number}</a></sup>",
                    slug(&label)
                ));
            }
            Event::SoftBreak => self
                .out
                .push_str(if self.strict_breaks { "\n" } else { "<br>\n" }),
            Event::HardBreak => self.out.push_str("<br>\n"),
            Event::Rule => self.out.push_str("<hr>\n"),
            Event::TaskListMarker(checked) => self.out.push_str(if checked {
                "<input type=\"checkbox\" disabled checked> "
            } else {
                "<input type=\"checkbox\" disabled> "
            }),
        }
    }

    fn start(&mut self, body: &str, tag: Tag, range: Range<usize>) {
        match tag {
            Tag::Paragraph => self.out.push_str("<p>"),
            Tag::Heading { level, .. } => self.out.push_str(&format!("<h{}>", level as u8)),
            Tag::BlockQuote(_) => {
                let callout = Callout::from_range(body, range.clone());
                let columns = callout.as_ref().is_some_and(|callout| {
                    callout.identifier == crate::blocks::MULTI_COLUMN
                        && crate::blocks::has_column_children(&body[range])
                });
                self.columns.push(columns);
                match &callout {
                    Some(callout) if columns => {
                        self.out.push_str("<div class=\"columns\">\n");
                        if callout.has_written_title() {
                            self.out.push_str(&format!(
                                "<div class=\"columns-title\">{}</div>\n",
                                escape(&callout.title)
                            ));
                        }
                    }
                    Some(callout) => self.out.push_str(&format!(
                        "<div class=\"callout callout-{}\"><div class=\"callout-title\">{}</div><div class=\"callout-body\">\n",
                        slug(&callout.identifier),
                        escape(&callout.title)
                    )),
                    None => self.out.push_str("<blockquote>\n"),
                }
                self.quotes.push(callout);
            }
            Tag::CodeBlock(kind) => {
                self.out.push_str("<pre><code");
                if let CodeBlockKind::Fenced(info) = kind
                    && let Some(language) = info.split_whitespace().next()
                {
                    self.out
                        .push_str(&format!(" class=\"language-{}\"", escape(language)));
                }
                self.out.push('>');
            }
            Tag::List(None) => self.out.push_str("<ul>\n"),
            Tag::List(Some(1)) => self.out.push_str("<ol>\n"),
            Tag::List(Some(first)) => self.out.push_str(&format!("<ol start=\"{first}\">\n")),
            Tag::Item => self.out.push_str("<li>"),
            Tag::FootnoteDefinition(label) => {
                let number = self.footnote_number(&label);
                self.out.push_str(&format!(
                    "<div class=\"footnote-definition\" id=\"fn-{}\"><sup class=\"footnote-definition-label\">{number}</sup>",
                    slug(&label)
                ));
            }
            Tag::Table(aligns) => {
                self.aligns = aligns;
                self.out.push_str("<table>\n");
            }
            Tag::TableHead => {
                self.in_head = true;
                self.cell = 0;
                self.out.push_str("<thead>\n<tr>");
            }
            Tag::TableRow => {
                self.cell = 0;
                self.out.push_str("<tr>");
            }
            Tag::TableCell => {
                let name = if self.in_head { "th" } else { "td" };
                let style = match self.aligns.get(self.cell) {
                    Some(Alignment::Left) => " style=\"text-align:left\"",
                    Some(Alignment::Center) => " style=\"text-align:center\"",
                    Some(Alignment::Right) => " style=\"text-align:right\"",
                    _ => "",
                };
                self.out.push_str(&format!("<{name}{style}>"));
            }
            Tag::Emphasis => self.out.push_str("<em>"),
            Tag::Strong => self.out.push_str("<strong>"),
            Tag::Strikethrough => self.out.push_str("<del>"),
            Tag::Superscript => self.out.push_str("<sup>"),
            Tag::Subscript => self.out.push_str("<sub>"),
            Tag::Link { dest_url, .. } => {
                let external = ["http://", "https://", "mailto:"]
                    .iter()
                    .any(|scheme| dest_url.to_ascii_lowercase().starts_with(scheme));
                if external {
                    self.out
                        .push_str(&format!("<a href=\"{}\">", escape(&dest_url)));
                }
                self.links.push(external);
            }
            Tag::Image { dest_url, .. } => {
                self.image = Some((dest_url.into_string(), String::new()));
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.out.push_str("</p>\n"),
            TagEnd::Heading(level) => self.out.push_str(&format!("</h{}>\n", level as u8)),
            TagEnd::BlockQuote(_) => {
                let callout = self.quotes.pop().flatten();
                self.out.push_str(if self.columns.pop().unwrap_or(false) {
                    "</div>\n"
                } else if callout.is_some() {
                    "</div></div>\n"
                } else {
                    "</blockquote>\n"
                });
            }
            TagEnd::CodeBlock => self.out.push_str("</code></pre>\n"),
            TagEnd::List(ordered) => self
                .out
                .push_str(if ordered { "</ol>\n" } else { "</ul>\n" }),
            TagEnd::Item => self.out.push_str("</li>\n"),
            TagEnd::FootnoteDefinition => self.out.push_str("</div>\n"),
            TagEnd::Table => self.out.push_str("</tbody>\n</table>\n"),
            TagEnd::TableHead => {
                self.in_head = false;
                self.out.push_str("</tr>\n</thead>\n<tbody>\n");
            }
            TagEnd::TableRow => self.out.push_str("</tr>\n"),
            TagEnd::TableCell => {
                self.out
                    .push_str(if self.in_head { "</th>" } else { "</td>" });
                self.cell += 1;
            }
            TagEnd::Emphasis => self.out.push_str("</em>"),
            TagEnd::Strong => self.out.push_str("</strong>"),
            TagEnd::Strikethrough => self.out.push_str("</del>"),
            TagEnd::Superscript => self.out.push_str("</sup>"),
            TagEnd::Subscript => self.out.push_str("</sub>"),
            TagEnd::Link if self.links.pop().unwrap_or(false) => self.out.push_str("</a>"),
            _ => {}
        }
    }
}

/// O HTML do corpo da nota, já sem front matter nem sintaxe do Obsidian.
fn render_body(
    source: &str,
    read_image: &dyn Fn(&str) -> Option<Image>,
    strict_breaks: bool,
) -> String {
    let body = prepare(strip_front_matter(source), read_image);
    let mut writer = Writer {
        strict_breaks,
        ..Writer::default()
    };
    // As opções do leitor do app (`preview`), mais as notas de rodapé.
    let options = Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
        | Options::ENABLE_FOOTNOTES;
    for (event, range) in Parser::new_ext(&body, options).into_offset_iter() {
        writer.event(&body, event, range);
    }
    // O cabeçalho de um callout sem texto deixa um parágrafo vazio.
    writer.out.replace("<p></p>\n", "")
}

const STYLE: &str = "
:root { color-scheme: light; }
* { box-sizing: border-box; }
body { margin: 0; background: #fff; color: #1f2328; font: 16px/1.6 system-ui, -apple-system, \"Segoe UI\", Roboto, \"Helvetica Neue\", Arial, sans-serif; }
article { max-width: 44rem; margin: 0 auto; padding: 2.5rem 1.25rem 4rem; }
h1, h2, h3, h4, h5, h6 { line-height: 1.25; margin: 1.6em 0 .5em; break-after: avoid; }
h1 { font-size: 2em; margin-top: 0; } h2 { font-size: 1.5em; } h3 { font-size: 1.25em; }
p, ul, ol, blockquote, pre, table, .callout { margin: 0 0 1em; }
a { color: #0b5cad; }
img { max-width: 100%; height: auto; break-inside: avoid; }
code { font: .9em ui-monospace, SFMono-Regular, Consolas, \"Liberation Mono\", monospace; background: #f2f4f6; padding: .1em .3em; border-radius: 3px; }
pre { background: #f2f4f6; padding: .8em 1em; border-radius: 6px; overflow-x: auto; white-space: pre-wrap; word-break: break-word; break-inside: avoid; }
pre code { background: none; padding: 0; font-size: .88em; }
blockquote { margin-left: 0; padding: .1em 1em; border-left: 4px solid #c8ced4; color: #4a525a; }
table { border-collapse: collapse; width: 100%; }
th, td { border: 1px solid #b8bfc6; padding: .4em .7em; text-align: left; vertical-align: top; }
th { background: #eef1f4; }
tr { break-inside: avoid; }
hr { border: 0; border-top: 1px solid #c8ced4; margin: 1.6em 0; }
li:has(> input[type=checkbox]:first-child) { list-style: none; margin-left: -1.3em; }
input[type=checkbox] { margin-right: .35em; }
.callout { border: 1px solid #c3d4ea; border-left: 4px solid #3b82c4; background: #f3f8fd; border-radius: 4px; padding: .6em 1em; break-inside: avoid; }
.callout-title { font-weight: 600; margin-bottom: .3em; }
.callout-body > :last-child { margin-bottom: 0; }
.callout-warning, .callout-caution { border-color: #ecd9b0; border-left-color: #d9922b; background: #fdf7ea; }
.callout-danger, .callout-error, .callout-bug, .callout-failure { border-color: #ecc5c5; border-left-color: #d04545; background: #fdf1f1; }
.callout-tip, .callout-success { border-color: #bfe0cb; border-left-color: #34a15b; background: #f1faf4; }
.columns { display: flex; flex-wrap: wrap; gap: 1em; margin: 0 0 1em; align-items: flex-start; }
.columns > * { flex-basis: 100%; min-width: 0; margin: 0; }
.columns > .callout { flex: 1 1 12em; }
.columns-title { font-weight: 600; }
.footnote-definition { font-size: .9em; color: #4a525a; }
.footnote-definition p { display: inline; }
.math { font-style: italic; }
@media print { body { font-size: 11pt; } article { max-width: none; padding: 0; } a { color: inherit; } }
";

/// O arquivo HTML inteiro da nota: um só, com o CSS dentro e as imagens embutidas.
/// `read_image` recebe o destino como está na nota (o que `image_targets` devolveu).
pub fn note_to_html(
    title: &str,
    source: &str,
    read_image: &dyn Fn(&str) -> Option<Image>,
) -> String {
    let strict_breaks = STRICT_LINE_BREAKS.load(Ordering::Relaxed);
    note_to_html_with(title, source, read_image, strict_breaks)
}

/// [`note_to_html`] com o `strictLineBreaks` dado por quem chama.
pub fn note_to_html_with(
    title: &str,
    source: &str,
    read_image: &dyn Fn(&str) -> Option<Image>,
    strict_breaks: bool,
) -> String {
    // Os comentários não vão no arquivo (um desenho do Excalidraw usa `%%` na estrutura dele).
    let hidden = (source.contains("%%") && !crate::excalidraw::e_desenho(Path::new(title), source))
        .then(|| crate::blocks::hide_comments(source, false))
        .flatten();
    let source = hidden
        .as_ref()
        .map_or(source, |hidden| hidden.text.as_str());
    let body = render_body(source, read_image, strict_breaks);
    // O nome da nota é o título; se a nota já abre com o seu `# Título`, não se repete.
    let heading = if body.trim_start().starts_with("<h1>") {
        String::new()
    } else {
        format!("<h1 class=\"titulo-nota\">{}</h1>\n", escape(title))
    };
    format!(
        "<!doctype html>\n<html lang=\"pt-BR\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>{STYLE}</style>\n</head>\n<body>\n<article>\n{heading}{body}</article>\n</body>\n</html>\n",
        escape(title)
    )
}

/// Onde o Edge costuma ficar, na ordem de procura: o Windows 10 instala em Arquivos de Programas
/// (x86), o 11 e os instaladores novos às vezes em Arquivos de Programas, e o do usuário em AppData.
pub fn edge_candidates(
    program_files: Option<&str>,
    program_files_x86: Option<&str>,
    local_app_data: Option<&str>,
) -> Vec<PathBuf> {
    [program_files_x86, program_files, local_app_data]
        .into_iter()
        .flatten()
        .filter(|base| !base.is_empty())
        .map(|base| PathBuf::from(base).join(r"Microsoft\Edge\Application\msedge.exe"))
        .collect()
}

/// O caminho que `reg query "...\App Paths\msedge.exe" /ve` imprime: a primeira linha `REG_SZ`
/// cujo valor termina em `.exe` (o nome do valor muda com o idioma do Windows).
pub fn parse_app_path(output: &str) -> Option<PathBuf> {
    output.lines().find_map(|line| {
        let value = line.split_once("REG_SZ")?.1.trim();
        value
            .to_ascii_lowercase()
            .ends_with(".exe")
            .then(|| PathBuf::from(value))
    })
}

/// O PDF que o Edge terminou de gravar: abre com `%PDF` e fecha com `%%EOF`.
pub fn is_complete_pdf(path: &Path) -> bool {
    std::fs::read(path)
        .is_ok_and(|bytes| bytes.starts_with(b"%PDF") && bytes.trim_ascii_end().ends_with(b"%%EOF"))
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// O `msedge.exe` do sistema: os caminhos de sempre e, se não estiver neles, o registro (App Paths).
#[cfg(windows)]
pub fn find_edge() -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    let env = |name: &str| std::env::var(name).ok();
    let usual = edge_candidates(
        env("ProgramFiles").as_deref(),
        env("ProgramFiles(x86)").as_deref(),
        env("LocalAppData").as_deref(),
    );
    if let Some(found) = usual.into_iter().find(|path| path.is_file()) {
        return Some(found);
    }
    ["HKLM", "HKCU"].into_iter().find_map(|hive| {
        let output = std::process::Command::new("reg")
            .args([
                "query",
                &format!(r"{hive}\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\msedge.exe"),
                "/ve",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        parse_app_path(&String::from_utf8_lossy(&output.stdout)).filter(|path| path.is_file())
    })
}

#[cfg(not(windows))]
pub fn find_edge() -> Option<PathBuf> {
    None
}

/// A linha de comando do Edge sem janela: o perfil é uma pasta provisória (senão o Edge que o dono
/// já tem aberto engole o pedido), sem cabeçalho nem rodapé de página, e a página vai como URL
/// `file:///` (com os espaços codificados).
pub fn edge_args(profile: &Path, output: &Path, html: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "--headless",
        "--disable-gpu",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-extensions",
        "--no-pdf-header-footer",
        "--print-to-pdf-no-header",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    let mut with_path = |flag: &str, path: &Path| {
        let mut arg = OsString::from(flag);
        arg.push(path);
        args.push(arg);
    };
    with_path("--user-data-dir=", profile);
    with_path("--print-to-pdf=", output);
    args.push(paths::windows_file_uri(&html.to_string_lossy()).into());
    args
}

/// O PDF da página HTML, pelo Edge, em quem espera: bloqueia até acabar ou até `limit`, então
/// roda fora da thread da janela. O Edge deixa processos filhos; passado o prazo, a árvore toda cai.
#[cfg(windows)]
pub fn html_to_pdf(edge: &Path, html: &Path, output: &Path, limit: Duration) -> Result<(), String> {
    use std::{os::windows::process::CommandExt, process::Stdio, time::Instant};
    let work = tempfile::Builder::new()
        .prefix("rustidian-edge-")
        .tempdir()
        .map_err(|error| format!("Não foi possível criar a pasta provisória do PDF: {error}"))?;
    let profile = work.path().join("perfil");
    let produced = work.path().join("saida.pdf");
    let mut child = std::process::Command::new(edge)
        .args(edge_args(&profile, &produced, html))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| format!("Não foi possível abrir o Microsoft Edge: {error}"))?;
    let started = Instant::now();
    let mut exited = None;
    let mut timed_out = false;
    loop {
        // O Edge às vezes grava o PDF e fica vivo: o arquivo completo basta, sem esperar o prazo.
        if is_complete_pdf(&produced) {
            break;
        }
        match child.try_wait() {
            Ok(Some(done)) => {
                exited = Some(done);
                break;
            }
            Ok(None) if started.elapsed() >= limit => {
                timed_out = true;
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(error) => {
                let _ = child.kill();
                return Err(format!("O Microsoft Edge parou de responder: {error}"));
            }
        }
    }
    if exited.is_none_or(|status| !status.success()) {
        // O Edge deixa filhos (GPU, rede, relatório de falhas): derruba a árvore, não só o pai.
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        let _ = child.kill();
        let _ = child.wait();
    }
    if !is_complete_pdf(&produced) {
        return Err(if timed_out {
            format!(
                "O Microsoft Edge não terminou o PDF em {} segundos.",
                limit.as_secs()
            )
        } else {
            "O Microsoft Edge não gerou o PDF.".into()
        });
    }
    std::fs::copy(&produced, output)
        .map(|_| ())
        .map_err(|error| format!("Não foi possível gravar {}: {error}", output.display()))
}

#[cfg(not(windows))]
pub fn html_to_pdf(
    _edge: &Path,
    _html: &Path,
    _output: &Path,
    _limit: Duration,
) -> Result<(), String> {
    Err(EDGE_MISSING.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    fn html(source: &str) -> String {
        note_to_html("Minha nota", source, &|_| None)
    }

    fn png() -> Image {
        Image {
            bytes: vec![0x89, b'P', b'N', b'G', 1, 2, 3],
            mime: "image/png",
        }
    }

    fn base64_of(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn titulo_e_paragrafo() {
        let saida = html("# Olá\n\nUm parágrafo com **negrito**, *itálico* e ~~tachado~~.\n");
        assert!(saida.starts_with("<!doctype html>"), "{saida}");
        assert!(saida.contains("<title>Minha nota</title>"), "{saida}");
        assert!(saida.contains("<h1>Olá</h1>"), "{saida}");
        assert!(saida.contains("<strong>negrito</strong>"), "{saida}");
        assert!(saida.contains("<em>itálico</em>"), "{saida}");
        assert!(saida.contains("<del>tachado</del>"), "{saida}");
        assert!(saida.contains("<style>"), "o CSS vai embutido");
    }

    #[test]
    fn o_nome_da_nota_aparece_se_ela_nao_abre_com_titulo() {
        let sem = html("Só texto.\n");
        assert!(
            sem.contains("<h1 class=\"titulo-nota\">Minha nota</h1>"),
            "{sem}"
        );
        let com = html("# Já tem\n\nTexto.\n");
        assert!(!com.contains("<h1 class=\"titulo-nota\">"), "{com}");
    }

    #[test]
    fn tabela() {
        let saida = html("| Nome | Qtd |\n|:-----|----:|\n| Maçã | 3 |\n");
        assert!(saida.contains("<table>"), "{saida}");
        assert!(
            saida.contains("<th style=\"text-align:left\">Nome</th>"),
            "{saida}"
        );
        assert!(
            saida.contains("<td style=\"text-align:right\">3</td>"),
            "{saida}"
        );
        assert!(
            saida.contains("<td style=\"text-align:left\">Maçã</td>"),
            "{saida}"
        );
    }

    #[test]
    fn tarefa_marcada_e_desmarcada() {
        let saida = html("- [x] feita\n- [ ] aberta\n");
        assert!(
            saida.contains("<input type=\"checkbox\" disabled checked> feita"),
            "{saida}"
        );
        assert!(
            saida.contains("<input type=\"checkbox\" disabled> aberta"),
            "{saida}"
        );
    }

    #[test]
    fn imagem_png_do_cofre_vira_data_uri() {
        let esperado = format!("data:image/png;base64,{}", base64_of(&png().bytes));
        let le = |alvo: &str| (alvo == "foto.png").then(png);
        for fonte in ["![[foto.png]]\n", "![uma foto](foto.png)\n"] {
            let saida = note_to_html("N", fonte, &le);
            assert!(
                saida.contains(&format!("<img src=\"{esperado}\"")),
                "{fonte}: {saida}"
            );
        }
    }

    #[test]
    fn imagem_svg_vira_data_uri_sem_rasterizar() {
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2\" height=\"2\"></svg>";
        let le = |alvo: &str| {
            (alvo == "logo.svg").then(|| Image {
                bytes: svg.as_bytes().to_vec(),
                mime: "image/svg+xml",
            })
        };
        let saida = note_to_html("N", "![[logo.svg]]\n", &le);
        let esperado = format!("data:image/svg+xml;base64,{}", base64_of(svg.as_bytes()));
        assert!(saida.contains(&esperado), "{saida}");
    }

    #[test]
    fn imagem_ausente_vira_o_texto_do_link() {
        let saida = html("Antes ![[sumiu.png]] e ![legenda](pasta/outra.jpg) depois.\n");
        assert!(!saida.contains("<img"), "{saida}");
        assert!(saida.contains("sumiu.png"), "{saida}");
        assert!(saida.contains("pasta/outra.jpg"), "{saida}");
    }

    #[test]
    fn imagem_da_internet_nao_e_buscada() {
        let saida = html("![x](https://exemplo.com/a.png)\n");
        assert!(!saida.contains("<img"), "{saida}");
        assert!(saida.contains("https://exemplo.com/a.png"), "{saida}");
    }

    #[test]
    fn wikilinks_viram_o_texto_do_rotulo() {
        let saida = html("Veja [[Outra]] e [[Nota|o rótulo]] e [[Nota#Seção]].\n");
        assert!(
            saida.contains("Veja Outra e o rótulo e Nota &gt; Seção."),
            "{saida}"
        );
        assert!(!saida.contains("[["), "{saida}");
        assert!(!saida.contains("<a "), "{saida}");
    }

    #[test]
    fn wikilink_numa_tabela_com_barra_escapada() {
        let saida = html("| a |\n|---|\n| [[Nota\\|rótulo]] |\n");
        assert!(saida.contains("<td>rótulo</td>"), "{saida}");
    }

    #[test]
    fn embed_de_nota_vira_o_nome_entre_colchetes() {
        let saida = html("![[Outra nota]]\n");
        assert!(saida.contains("[Outra nota]"), "{saida}");
        assert!(!saida.contains("<img"), "{saida}");
    }

    #[test]
    fn o_front_matter_some() {
        let saida = html("---\ntags: [a]\nsegredo: xyz\n---\n# Corpo\n");
        assert!(!saida.contains("segredo"), "{saida}");
        assert!(!saida.contains("tags"), "{saida}");
        assert!(saida.contains("<h1>Corpo</h1>"), "{saida}");
    }

    #[test]
    fn menor_e_e_comercial_saem_escapados() {
        let saida = html("1 < 2 & 3 > 2 e `a<b&c`\n\n<script>alert(1)</script>\n");
        assert!(saida.contains("1 &lt; 2 &amp; 3 &gt; 2"), "{saida}");
        assert!(saida.contains("<code>a&lt;b&amp;c</code>"), "{saida}");
        assert!(!saida.contains("<script>alert"), "{saida}");
        assert!(saida.contains("&lt;script&gt;"), "{saida}");
    }

    #[test]
    fn codigo_cercado_leva_a_linguagem() {
        let saida = html("```rust\nfn main() { let x = 1 < 2; }\n```\n");
        assert!(
            saida.contains(
                "<pre><code class=\"language-rust\">fn main() { let x = 1 &lt; 2; }\n</code></pre>"
            ),
            "{saida}"
        );
    }

    #[test]
    fn callout_sai_como_bloco_com_o_titulo() {
        let saida = html("> [!warning] Cuidado\n> Não faça isso.\n");
        assert!(saida.contains("callout callout-warning"), "{saida}");
        assert!(
            saida.contains("<div class=\"callout-title\">Cuidado</div>"),
            "{saida}"
        );
        assert!(saida.contains("Não faça isso."), "{saida}");
        assert!(!saida.contains("[!warning]"), "{saida}");
        let sem_titulo = html("> [!tip]\n> Dica.\n");
        assert!(
            sem_titulo.contains("<div class=\"callout-title\">Tip</div>"),
            "{sem_titulo}"
        );
        assert!(!sem_titulo.contains("<p></p>"), "{sem_titulo}");
    }

    #[test]
    fn comentario_nao_vai_no_arquivo_e_as_colunas_saem_lado_a_lado() {
        let saida = html(
            "Prazo ==duas semanas==%%Ana 2026-12-29: segredo%% aqui. %%outro segredo%%\n\n\
             `%%código%%` e %% solto\n",
        );
        assert!(!saida.contains("segredo"), "{saida}");
        assert!(saida.contains("duas semanas"), "{saida}");
        assert!(saida.contains("%%código%%"), "{saida}");
        assert!(saida.contains("%% solto"), "{saida}");

        let saida = html(
            "> [!multi-column]\n>\n> > [!todo] A fazer\n> > - [ ] Tinta\n>\n> > [!note] Fazendo\n> > texto\n",
        );
        assert!(saida.contains("<div class=\"columns\">"), "{saida}");
        assert!(!saida.contains("callout-multi-column"), "{saida}");
        assert!(saida.contains("callout callout-todo"), "{saida}");
        assert!(saida.contains("callout callout-note"), "{saida}");
        assert_eq!(
            saida.matches("<div").count(),
            saida.matches("</div>").count()
        );
        // Sem coluna nenhuma é um callout comum.
        let sem = html("> [!multi-column]\n> só texto\n");
        assert!(sem.contains("callout callout-multi-column"), "{sem}");
        let link = html("[Planilha](https://docs.google.com/spreadsheets/d/1)\n");
        assert!(
            link.contains("href=\"https://docs.google.com/spreadsheets/d/1\""),
            "{link}"
        );
    }

    #[test]
    fn a_quebra_de_linha_simples_sai_como_quebra_salvo_strict_line_breaks() {
        let fonte = "um\ndois\n";
        let solto = note_to_html_with("N", fonte, &|_| None, false);
        assert!(solto.contains("<p>um<br>\ndois</p>"), "{solto}");
        let estrito = note_to_html_with("N", fonte, &|_| None, true);
        assert!(estrito.contains("<p>um\ndois</p>"), "{estrito}");
    }

    #[test]
    fn citacao_comum_continua_citacao() {
        let saida = html("> uma citação\n");
        assert!(saida.contains("<blockquote>"), "{saida}");
    }

    #[test]
    fn notas_de_rodape() {
        let saida = html("Texto[^a].\n\n[^a]: A nota.\n");
        assert!(saida.contains("href=\"#fn-a\""), "{saida}");
        assert!(saida.contains("id=\"fn-a\""), "{saida}");
    }

    #[test]
    fn links_externos_ficam_e_os_internos_viram_texto() {
        let saida = html("[site](https://exemplo.com) e [nota](Outra.md)\n");
        assert!(
            saida.contains("<a href=\"https://exemplo.com\">site</a>"),
            "{saida}"
        );
        assert!(saida.contains("e nota"), "{saida}");
        assert!(!saida.contains("Outra.md"), "{saida}");
    }

    #[test]
    fn alvos_das_imagens() {
        let alvos = image_targets("![[a.png|300]] ![x](b/c.jpg) ![[Nota]] ![y](https://x/y.png)\n");
        assert_eq!(alvos, ["a.png", "b/c.jpg"]);
    }

    #[test]
    fn caminhos_do_edge_em_ordem() {
        let caminhos = edge_candidates(
            Some(r"C:\Program Files"),
            Some(r"C:\Program Files (x86)"),
            Some(r"C:\Users\a\AppData\Local"),
        );
        assert_eq!(
            caminhos[0],
            PathBuf::from(r"C:\Program Files (x86)").join(r"Microsoft\Edge\Application\msedge.exe")
        );
        assert_eq!(caminhos.len(), 3);
        assert!(edge_candidates(None, None, None).is_empty());
    }

    #[test]
    fn caminho_do_edge_no_registro() {
        let saida = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\msedge.exe\r\n    (Padrão)    REG_SZ    C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe\r\n    Path    REG_SZ    C:\\x\r\n";
        assert_eq!(
            parse_app_path(saida),
            Some(PathBuf::from(
                r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
            ))
        );
        assert_eq!(parse_app_path("ERRO: nada"), None);
    }

    #[test]
    fn pdf_completo_so_com_o_fim_do_arquivo() {
        let pasta = tempfile::tempdir().unwrap();
        let arquivo = pasta.path().join("a.pdf");
        assert!(!is_complete_pdf(&arquivo), "não existe");
        std::fs::write(
            &arquivo,
            b"%PDF-1.4
1 0 obj",
        )
        .unwrap();
        assert!(!is_complete_pdf(&arquivo), "ainda sendo gravado");
        std::fs::write(
            &arquivo,
            b"%PDF-1.4
1 0 obj
%%EOF
",
        )
        .unwrap();
        assert!(is_complete_pdf(&arquivo));
        std::fs::write(&arquivo, b"<html>%%EOF").unwrap();
        assert!(!is_complete_pdf(&arquivo), "não é PDF");
    }

    #[test]
    fn linha_de_comando_do_edge() {
        let args = edge_args(
            Path::new(r"C:\Temp\perfil x"),
            Path::new(r"C:\Meus Docs\saida.pdf"),
            Path::new(r"C:\Temp\nota 1\nota.html"),
        );
        let args: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args.contains(&"--headless".to_owned()), "{args:?}");
        assert!(args.contains(&"--disable-gpu".to_owned()), "{args:?}");
        assert!(
            args.contains(&"--no-pdf-header-footer".to_owned()),
            "{args:?}"
        );
        assert!(
            args.contains(&r"--user-data-dir=C:\Temp\perfil x".to_owned()),
            "{args:?}"
        );
        assert!(
            args.contains(&r"--print-to-pdf=C:\Meus Docs\saida.pdf".to_owned()),
            "{args:?}"
        );
        assert_eq!(
            args.last().unwrap(),
            "file:///C:/Temp/nota%201/nota.html",
            "o arquivo vai como URL, com o espaço codificado"
        );
    }

    /// Precisa do Edge instalado: `cargo test --lib edge_gera_pdf_de_verdade -- --ignored`.
    #[test]
    #[ignore]
    fn edge_gera_pdf_de_verdade() {
        let edge = find_edge().expect("o Edge não está instalado nesta máquina");
        let pasta = tempfile::tempdir().unwrap();
        let html = pasta.path().join("a b.html");
        std::fs::write(&html, note_to_html("T", "# Oi\n\nTexto.\n", &|_| None)).unwrap();
        let pdf = pasta.path().join("saída.pdf");
        html_to_pdf(&edge, &html, &pdf, Duration::from_secs(60)).unwrap();
        assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
    }

    /// Grava o exemplo para olhar: `RUSTIDIAN_EXPORT_SAMPLE_DIR=<pasta> cargo test --lib
    /// exemplo_para_ver -- --ignored` deixa `exportar-exemplo.html` e (com o Edge) `.pdf`.
    #[test]
    #[ignore]
    fn exemplo_para_ver() {
        let Some(pasta) = std::env::var_os("RUSTIDIAN_EXPORT_SAMPLE_DIR") else {
            return;
        };
        let pasta = PathBuf::from(pasta);
        let mut pixels = image::RgbImage::new(240, 90);
        for (x, y, pixel) in pixels.enumerate_pixels_mut() {
            *pixel = image::Rgb([(x * 255 / 240) as u8, (y * 255 / 90) as u8, 160]);
        }
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(pixels)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"120\" height=\"60\"><rect width=\"120\" height=\"60\" rx=\"8\" fill=\"#3b82c4\"/><circle cx=\"60\" cy=\"30\" r=\"18\" fill=\"#fff\"/></svg>";
        let le = |alvo: &str| match alvo {
            "foto.png" => Some(Image {
                bytes: png.clone(),
                mime: "image/png",
            }),
            "logo.svg" => Some(Image {
                bytes: svg.as_bytes().to_vec(),
                mime: "image/svg+xml",
            }),
            _ => None,
        };
        let nota = "---\ntags: [exemplo]\n---\n# Planejamento da viagem\n\nUma nota com **negrito**, *itálico*, ~~tachado~~ e `código`. Veja [[Roteiro|o roteiro]] e [[Orçamento]]; o site é [aqui](https://exemplo.com).\n\n## Itens\n\n| Item | Qtd | Preço |\n|:-----|:---:|------:|\n| Passagem | 2 | R$ 1.200,00 |\n| Hotel (3 noites) | 1 | R$ 980,50 |\n\n- [x] Comprar as passagens\n- [ ] Reservar o hotel\n- [ ] Seguro viagem\n\n![[foto.png]]\n\n![[logo.svg]]\n\n![[Nota que não existe]] e ![[sumiu.png]]\n\n> [!warning] Documentos\n> Leve o passaporte e uma cópia impressa da reserva.\n\n> Uma citação comum.\n\n```rust\nfn total(preco: f64, qtd: u32) -> f64 {\n    preco * qtd as f64 < 1e9\n}\n```\n\nO preço pode mudar[^1].\n\n[^1]: Conferido em novembro.\n";
        let html = note_to_html("Planejamento da viagem", nota, &le);
        std::fs::create_dir_all(&pasta).unwrap();
        let destino = pasta.join("exportar-exemplo.html");
        std::fs::write(&destino, &html).unwrap();
        if let Some(edge) = find_edge() {
            html_to_pdf(
                &edge,
                &destino,
                &pasta.join("exportar-exemplo.pdf"),
                Duration::from_secs(60),
            )
            .unwrap();
        }
    }
}

#[cfg(test)]
mod revisao_b {
    #[test]
    fn b8_front_matter_depois_do_bom_fica_fora_da_exportacao() {
        let source = "\u{feff}---\r\nsegredo: 1\r\n---\r\ncorpo\r\n";
        assert_eq!(super::strip_front_matter(source), "corpo\r\n");
        assert_eq!(super::strip_front_matter("\u{feff}corpo"), "corpo");
    }
}
