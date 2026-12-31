use eframe::egui;
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use pulldown_cmark::{CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd};
use std::{
    cell::RefCell,
    sync::{Arc, Weak},
    time::Instant,
};

#[derive(Clone, Default)]
struct Inline {
    text: String,
    bold: bool,
    italic: bool,
    code: bool,
    strike: bool,
    highlight: Option<rustidian::highlight::Rgba>,
    native_highlight: Option<rustidian::highlight::NativeColor>,
    html: rustidian::inline_style::Style,
    link: Option<String>,
    math: Option<rustidian::math::Span>,
    /// A quebra de linha simples mostrada como quebra: some no fim de um bloco.
    soft: bool,
    /// O número (a partir de 0) do comentário: a parte é a bolinha com o número.
    comment: Option<usize>,
    /// Faz parte do trecho comentado.
    commented: bool,
    /// Um `%%…%%` mostrado apagado (só nas colunas do modo ao vivo).
    faded: bool,
}
#[derive(Clone, Default)]
struct Block {
    parts: Vec<Inline>,
    heading: u8,
    quote: bool,
    code: Option<Code>,
    math: Option<Inline>,
    table: Option<Table>,
    rule: bool,
    image: Option<String>,
    task: Option<(usize, bool)>,
    list_depth: usize,
    loose_item: bool,
    callout: Option<CalloutBlock>,
    ordinal: usize,
    /// Título do Markdown: qual é, na ordem da nota (os de HTML não contam).
    outline: Option<usize>,
    /// Inside `align="center"` HTML.
    center: bool,
    /// Where a linked image leads.
    image_link: Option<String>,
    /// Images that follow this one in the same paragraph, shown beside it (a row of badges).
    row: Vec<RowImage>,
    /// While parsing: this image joins the previous block's row.
    joins_row: bool,
    /// Um `<iframe>` mostrado como cartão.
    video: Option<crate::video_card::Video>,
    /// Um link sozinho na linha, mostrado como cartão.
    link_card: Option<rustidian::blocks::LinkCard>,
}
#[derive(Clone, Default)]
struct RowImage {
    uri: String,
    alt: String,
    link: Option<String>,
}
#[derive(Clone)]
struct CalloutBlock {
    model: rustidian::callouts::Callout,
    children: Vec<Block>,
    ordinal: usize,
}
struct CalloutFrame {
    model: rustidian::callouts::Callout,
    parents: Vec<Block>,
    ordinal: usize,
}
#[derive(Clone, Default)]
struct Code {
    language: String,
    body: String,
}
#[derive(Clone, Default)]
struct Table {
    alignments: Vec<pulldown_cmark::Alignment>,
    rows: Vec<Vec<Vec<Inline>>>,
}

/// Share the reading renderer's inline styles with editable table cells.
pub(crate) struct TableCell {
    parts: Vec<Inline>,
    painted: RefCell<Option<(Weak<egui::Galley>, Vec<crate::math_inline::Placement>)>>,
}

impl TableCell {
    pub fn new(source: &str) -> Self {
        let (prepared, _) = prepare(source);
        let parsed = Parsed::new(&prepared);
        Self {
            parts: parsed
                .blocks
                .into_iter()
                .flat_map(|block| block.math.into_iter().chain(block.parts))
                .collect(),
            painted: RefCell::new(None),
        }
    }

    pub fn layout(&self, ui: &egui::Ui, header: bool, width: f32) -> Arc<egui::Galley> {
        self.layout_color(ui, header, width, None)
    }

    pub fn layout_color(
        &self,
        ui: &egui::Ui,
        header: bool,
        width: f32,
        color: Option<egui::Color32>,
    ) -> Arc<egui::Galley> {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = width;
        job.first_row_min_height = crate::theme::document_size(ui, 23.4);
        let mut math = Vec::new();
        for part in &self.parts {
            let mut format = inline_format(ui, part, 0, Some(header));
            if let Some(color) = color {
                format.color = color;
            }
            if let Some(formula) = &part.math {
                if let Some(placement) = crate::math_inline::append(
                    ui,
                    &mut job,
                    &part.text,
                    &formula.formula,
                    formula.display,
                    format,
                    0.0,
                ) {
                    math.push(placement);
                }
            } else {
                job.append(&part.text, 0.0, format);
            }
        }
        if job.sections.is_empty() {
            job.append(
                "",
                0.0,
                inline_format(ui, &Inline::default(), 0, Some(header)),
            );
        }
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        *self.painted.borrow_mut() = Some((Arc::downgrade(&galley), math));
        galley
    }

    pub fn paint(&self, ui: &egui::Ui, galley: &Arc<egui::Galley>, origin: egui::Pos2) {
        if let Some((owner, placements)) = &*self.painted.borrow()
            && owner.ptr_eq(&Arc::downgrade(galley))
        {
            for placement in placements {
                crate::math_inline::paint(ui, galley, origin, placement);
            }
        }
    }

    pub fn link_at(&self, character: usize) -> Option<&str> {
        let mut offset = 0;
        self.parts.iter().find_map(|part| {
            let end = offset + part.text.chars().count();
            let hit = (offset..end).contains(&character);
            offset = end;
            hit.then_some(part.link.as_deref()).flatten()
        })
    }
}
#[derive(Clone, Default)]
struct Parsed {
    source: String,
    blocks: Vec<Block>,
    fallback: bool,
    /// `strictLineBreaks` do Obsidian com que o texto foi lido.
    strict_breaks: bool,
    /// Quantos títulos do Markdown o texto tem.
    headings: usize,
}

fn strict_breaks_id() -> egui::Id {
    egui::Id::unique("strict-line-breaks")
}

/// Guarda o `strictLineBreaks` do `.obsidian/app.json` do cofre aberto, para a Leitura.
pub fn set_strict_line_breaks(ctx: &egui::Context, strict: bool) {
    ctx.data_mut(|data| data.insert_temp(strict_breaks_id(), strict));
}

fn strict_line_breaks(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(strict_breaks_id()))
        .unwrap_or(false)
}

impl Parsed {
    fn new(source: &str) -> Self {
        Self::with_breaks(source, false)
    }

    fn with_breaks(source: &str, strict_breaks: bool) -> Self {
        Self::parse(source, strict_breaks, false)
    }

    /// `link_cards`: os parágrafos só de links viram cartões (a Leitura; uma célula de tabela e um
    /// título de callout não).
    fn parse(source: &str, strict_breaks: bool, link_cards: bool) -> Self {
        let link_cards = link_cards && rustidian::blocks::may_have_link_lines(source);
        let mut parsed = Self {
            source: source.into(),
            strict_breaks,
            ..Self::default()
        };
        let mut marked = source.to_owned();
        let math = rustidian::math::spans(source);
        if source.contains("==") {
            for range in rustidian::editor::Markdown::parse(source)
                .highlights
                .into_iter()
                .filter(|range| !math.iter().any(|math| ranges_overlap(range, &math.range)))
                .rev()
            {
                let native = rustidian::highlight::NativeColor::prefix(
                    &source[range.start + 2..range.end - 2],
                );
                marked.replace_range(range.end - 2..range.end, "</mark>");
                marked.replace_range(
                    range.start..range.start + 2 + native.map_or(0, |(_, size)| size),
                    native.map_or("<mark>", |(color, _)| color.tag()),
                );
            }
        }
        let escaped = escape_prices(marked);
        let source = escaped.text.as_str();
        let mut math = rustidian::math::spans(source);
        math.retain(|math| escaped.formulas.binary_search(&math.range.start).is_ok());
        let mut block = Block::default();
        let mut style = Inline::default();
        let mut highlights = Vec::new();
        let mut list: Vec<Option<u64>> = Vec::new();
        let mut task_count = 0;
        let mut quote = 0;
        let mut plain_quotes = 0;
        let mut quote_frames: Vec<Option<CalloutFrame>> = Vec::new();
        let mut callout_ordinal = 0;
        let mut code_ordinal = 0;
        let mut heading_ordinal = 0;
        let mut table_ordinal = 0;
        let mut original_code = None;
        let mut table_row = Vec::new();
        // Open HTML wrapper elements and whether each centres its content.
        let mut html_stack: Vec<(String, bool)> = Vec::new();
        // An image just ended in this paragraph, so a following one joins its row.
        let mut image_row = false;
        // Um bloco de HTML com iframe é juntado antes de ser lido (a etiqueta pode ocupar várias
        // linhas); e o texto entre `<iframe>` e `</iframe>` no meio de um parágrafo não aparece.
        let mut frame_html: Option<String> = None;
        let mut in_frame = false;
        let flush = |block: &mut Block, blocks: &mut Vec<Block>| {
            while block.parts.last().is_some_and(|part| part.soft) {
                block.parts.pop();
            }
            if !block.parts.is_empty()
                || block.rule
                || block.image.is_some()
                || block.task.is_some()
                || block.code.is_some()
                || block.math.is_some()
                || block.table.is_some()
                || block.callout.is_some()
                || block.video.is_some()
                || block.link_card.is_some()
            {
                blocks.push(std::mem::take(block));
            }
        };
        // O cartão fica num bloco só dele, na mesma citação e no mesmo nível de lista.
        let card = |block: &mut Block, blocks: &mut Vec<Block>, video| {
            let (quote, list_depth) = (block.quote, block.list_depth);
            flush(block, blocks);
            blocks.push(Block {
                video: Some(video),
                quote,
                list_depth,
                ..Default::default()
            });
            block.quote = quote;
            block.list_depth = list_depth;
        };
        // O parágrafo que virou cartão: os eventos de dentro dele não entram de novo.
        let mut carded = false;
        for (event, range) in Parser::new_ext(
            source,
            Options::ENABLE_STRIKETHROUGH
                | Options::ENABLE_TABLES
                | Options::ENABLE_TASKLISTS
                | Options::ENABLE_MATH,
        )
        .into_offset_iter()
        {
            if carded {
                carded = !matches!(event, Event::End(TagEnd::Paragraph));
                continue;
            }
            if link_cards
                && quote == 0
                && list.is_empty()
                && matches!(event, Event::Start(Tag::Paragraph))
                && let Some(cards) =
                    rustidian::blocks::link_paragraph(&escaped.written(range.clone()))
            {
                flush(&mut block, &mut parsed.blocks);
                for card in cards {
                    parsed.blocks.push(Block {
                        link_card: Some(card),
                        ..Default::default()
                    });
                }
                carded = true;
                continue;
            }
            let block_html = matches!(event, Event::Html(_));
            if quote_frames
                .iter()
                .rev()
                .flatten()
                .next()
                .is_some_and(|frame| {
                    range.start >= frame.model.marker.start && range.end <= frame.model.header.end
                })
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
                            TagEnd::Strong
                                | TagEnd::Emphasis
                                | TagEnd::Strikethrough
                                | TagEnd::Link
                        )
                )
            {
                continue;
            }
            // Em código, HTML e `<https://…>` a barra posta num preço não some sozinha.
            let event = match event {
                Event::Code(text) => Event::Code(escaped.literal(text, &range)),
                Event::Text(text) => Event::Text(escaped.literal(text, &range)),
                Event::InlineHtml(text) => Event::InlineHtml(escaped.literal(text, &range)),
                Event::Start(Tag::Link {
                    link_type: LinkType::Autolink,
                    dest_url,
                    title,
                    id,
                }) => Event::Start(Tag::Link {
                    link_type: LinkType::Autolink,
                    dest_url: escaped.literal(dest_url, &range),
                    title,
                    id,
                }),
                event => event,
            };
            match event {
                Event::Start(Tag::HtmlBlock)
                    if crate::video_card::has_frame(&source[range.clone()]) =>
                {
                    frame_html = Some(String::new());
                }
                Event::Html(html) if frame_html.is_some() => {
                    if let Some(buffer) = &mut frame_html {
                        buffer.push_str(&html);
                    }
                }
                Event::End(TagEnd::HtmlBlock) if frame_html.is_some() => {
                    let html = frame_html.take().unwrap_or_default();
                    let Some(pieces) = crate::video_card::html_block(&html) else {
                        parsed.fallback = true;
                        continue;
                    };
                    for piece in pieces {
                        match piece {
                            crate::video_card::Piece::Video(video) => {
                                card(&mut block, &mut parsed.blocks, video);
                            }
                            crate::video_card::Piece::Text(text) => {
                                block.parts.push(Inline {
                                    text,
                                    ..style.clone()
                                });
                                flush(&mut block, &mut parsed.blocks);
                            }
                        }
                    }
                    flush(&mut block, &mut parsed.blocks);
                    image_row = false;
                }
                Event::InlineHtml(tag) if crate::video_card::inline_frame(&tag).is_some() => {
                    let Some(video) = crate::video_card::inline_frame(&tag) else {
                        continue;
                    };
                    in_frame = !tag.trim_end().ends_with("/>");
                    if block.table.is_some() || block.heading > 0 {
                        // Numa célula ou num título não cabe o cartão: fica o link.
                        block.parts.push(Inline {
                            text: video.title,
                            link: Some(video.url),
                            ..style.clone()
                        });
                    } else {
                        card(&mut block, &mut parsed.blocks, video);
                    }
                    image_row = false;
                }
                Event::InlineHtml(tag) if in_frame && crate::video_card::closes_frame(&tag) => {
                    in_frame = false;
                }
                Event::Text(_) | Event::SoftBreak | Event::InlineHtml(_) if in_frame => {}
                Event::TaskListMarker(checked) => {
                    block.task = Some((task_count, checked));
                    task_count += 1;
                    block.parts.pop();
                }
                Event::Start(Tag::Image { dest_url, .. }) => {
                    if block.table.is_some() {
                        parsed.fallback = true;
                    }
                    let joins = image_row
                        && block.table.is_none()
                        && block.parts.iter().all(|part| part.text.trim().is_empty());
                    if joins {
                        block.parts.clear();
                    } else {
                        flush(&mut block, &mut parsed.blocks);
                    }
                    block.image = Some(dest_url.into_string());
                    block.image_link = style.link.clone();
                    block.joins_row = joins;
                }
                Event::End(TagEnd::Image) => {
                    join_or_flush(&mut block, &mut parsed.blocks);
                    image_row = true;
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    block.heading = level as u8;
                    block.outline = Some(heading_ordinal);
                    heading_ordinal += 1;
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    flush(&mut block, &mut parsed.blocks);
                    block.ordinal = code_ordinal;
                    code_ordinal += 1;
                    let language = match kind {
                        CodeBlockKind::Fenced(language) => {
                            if quote == 0 && list.is_empty() {
                                original_code = rustidian::editor::CodeBlock::fenced(
                                    source,
                                    range,
                                    language.to_string(),
                                )
                                .content(source)
                                .map(str::to_owned);
                            }
                            language.into_string()
                        }
                        CodeBlockKind::Indented => String::new(),
                    };
                    block.quote = plain_quotes > 0;
                    block.list_depth = list.len();
                    block.code = Some(Code {
                        language,
                        body: String::new(),
                    });
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    flush(&mut block, &mut parsed.blocks);
                    if let Some(mut callout) =
                        rustidian::callouts::Callout::from_range(source, range)
                    {
                        // O título é mostrado e copiado como foi escrito, sem as barras dos preços.
                        let end = source[..callout.header.end].trim_end().len();
                        let start = end.saturating_sub(callout.title.len());
                        if start >= callout.marker.end
                            && source.get(start..end) == Some(callout.title.as_str())
                        {
                            callout.title = escaped.written(start..end);
                        }
                        quote_frames.push(Some(CalloutFrame {
                            model: callout,
                            parents: std::mem::take(&mut parsed.blocks),
                            ordinal: callout_ordinal,
                        }));
                        callout_ordinal += 1;
                    } else {
                        quote_frames.push(None);
                        plain_quotes += 1;
                    }
                    quote += 1;
                    block.quote = plain_quotes > 0;
                }
                Event::End(TagEnd::BlockQuote(_)) => {
                    flush(&mut block, &mut parsed.blocks);
                    if let Some(CalloutFrame {
                        model,
                        parents,
                        ordinal,
                    }) = quote_frames.pop().flatten()
                    {
                        let children = std::mem::replace(&mut parsed.blocks, parents);
                        parsed.blocks.push(Block {
                            callout: Some(CalloutBlock {
                                model,
                                children,
                                ordinal,
                            }),
                            ..Default::default()
                        });
                    } else {
                        plain_quotes -= 1;
                    }
                    quote -= 1;
                }
                Event::Start(Tag::Paragraph) => {
                    block.quote = plain_quotes > 0;
                    block.list_depth = list.len();
                    block.loose_item = !list.is_empty();
                }
                Event::Start(Tag::List(start)) => {
                    flush(&mut block, &mut parsed.blocks);
                    list.push(start);
                }
                Event::End(TagEnd::List(_)) => {
                    list.pop();
                }
                Event::Start(Tag::Item) => {
                    block.list_depth = list.len();
                    block.quote = plain_quotes > 0;
                    let marker = match list.last_mut() {
                        Some(Some(number)) => {
                            let marker = format!("{number}. ");
                            *number += 1;
                            marker
                        }
                        _ => "•  ".into(),
                    };
                    block.parts.push(Inline {
                        text: format!("{}{}", "  ".repeat(list.len().saturating_sub(1)), marker),
                        ..Default::default()
                    });
                }
                Event::Start(Tag::Strong) => style.bold = true,
                Event::End(TagEnd::Strong) => style.bold = false,
                Event::Start(Tag::Emphasis) => style.italic = true,
                Event::End(TagEnd::Emphasis) => style.italic = false,
                Event::Start(Tag::Strikethrough) => style.strike = true,
                Event::End(TagEnd::Strikethrough) => style.strike = false,
                Event::Start(Tag::Link { dest_url, .. }) => {
                    style.link = Some(dest_url.into_string())
                }
                Event::End(TagEnd::Link) => style.link = None,
                Event::Text(text) => {
                    if !text.trim().is_empty() && block.image.is_none() {
                        image_row = false;
                    }
                    if let Some(code) = &mut block.code {
                        code.body.push_str(&text);
                    } else {
                        block.parts.push(Inline {
                            text: text.into_string(),
                            ..style.clone()
                        });
                    }
                }
                Event::InlineMath(_) | Event::DisplayMath(_) => {
                    let part = Inline {
                        text: source[range.clone()].into(),
                        math: math.iter().find(|math| math.range == range).cloned(),
                        ..style.clone()
                    };
                    if part.math.as_ref().is_some_and(|math| math.display) && block.table.is_none()
                    {
                        let quote = block.quote;
                        let list_depth = block.list_depth;
                        flush(&mut block, &mut parsed.blocks);
                        parsed.blocks.push(Block {
                            math: Some(part),
                            quote,
                            list_depth,
                            ..Default::default()
                        });
                        block.quote = quote;
                        block.list_depth = list_depth;
                    } else {
                        block.parts.push(part);
                    }
                }
                Event::Code(text) => block.parts.push(Inline {
                    text: text.into_string(),
                    code: true,
                    ..style.clone()
                }),
                Event::SoftBreak => {
                    // A quebra simples aparece, como no Obsidian. Fica um espaço com
                    // `strictLineBreaks`, num título, no texto alternativo de uma imagem e no
                    // começo de um bloco (depois de uma imagem ou fórmula).
                    let breaks = !strict_breaks
                        && block.heading == 0
                        && block.image.is_none()
                        && block.parts.iter().any(|part| !part.text.trim().is_empty());
                    block.parts.push(Inline {
                        text: if breaks { "\n" } else { " " }.into(),
                        soft: breaks,
                        ..style.clone()
                    });
                }
                Event::HardBreak => block.parts.push(Inline {
                    text: "\n".into(),
                    ..style.clone()
                }),
                Event::End(TagEnd::CodeBlock) => {
                    if let Some(body) = original_code.take()
                        && let Some(code) = &mut block.code
                    {
                        code.body = body;
                    }
                    flush(&mut block, &mut parsed.blocks);
                }
                Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item) => {
                    flush(&mut block, &mut parsed.blocks);
                    image_row = false;
                    in_frame = false;
                }
                Event::End(TagEnd::HtmlBlock) => {
                    flush(&mut block, &mut parsed.blocks);
                    image_row = false;
                }
                Event::Html(html) | Event::InlineHtml(html) if layout_html(&html) => {
                    for token in rustidian::html_layout::tokens(&html) {
                        match token {
                            rustidian::html_layout::Token::Comment(_) => {}
                            rustidian::html_layout::Token::Text(text) => {
                                let mut text = rustidian::html_layout::decode(&html[text]);
                                if block_html {
                                    text = collapse_whitespace(&text);
                                    if block.parts.is_empty() {
                                        text = text.trim_start().to_owned();
                                    }
                                }
                                if text.trim().is_empty()
                                    && (block.parts.is_empty() || block_html && image_row)
                                {
                                    continue;
                                }
                                image_row = false;
                                block.parts.push(Inline {
                                    text,
                                    ..style.clone()
                                });
                            }
                            rustidian::html_layout::Token::Tag(tag) => match tag.name.as_str() {
                                "img" => {
                                    let Some(src) = tag.attribute("src") else {
                                        continue;
                                    };
                                    let joins = image_row
                                        && block
                                            .parts
                                            .iter()
                                            .all(|part| part.text.trim().is_empty());
                                    if joins {
                                        block.parts.clear();
                                    } else {
                                        flush(&mut block, &mut parsed.blocks);
                                    }
                                    let alt = tag.attribute("alt").unwrap_or_default();
                                    block.image = Some(src.into());
                                    block.image_link = style.link.clone();
                                    block.joins_row = joins;
                                    block.center = html_stack.iter().any(|(_, centres)| *centres);
                                    block.parts.push(Inline {
                                        text: match tag.pixels("width") {
                                            Some(width) => format!("{alt}|{width}"),
                                            None => alt.into(),
                                        },
                                        ..Default::default()
                                    });
                                    join_or_flush(&mut block, &mut parsed.blocks);
                                    image_row = true;
                                }
                                "br" => block.parts.push(Inline {
                                    text: "\n".into(),
                                    ..style.clone()
                                }),
                                "b" | "strong" => style.bold = !tag.closing,
                                "i" | "em" => style.italic = !tag.closing,
                                "s" | "del" | "strike" => style.strike = !tag.closing,
                                "u" | "ins" => {
                                    style.html.underline = (!tag.closing).then_some(true)
                                }
                                "a" => {
                                    style.link = if tag.closing {
                                        None
                                    } else {
                                        tag.attribute("href").map(str::to_owned)
                                    }
                                }
                                "picture" | "source" => {}
                                _ => {
                                    flush(&mut block, &mut parsed.blocks);
                                    image_row = false;
                                    if tag.closing {
                                        if let Some(index) = html_stack
                                            .iter()
                                            .rposition(|(name, _)| *name == tag.name)
                                        {
                                            html_stack.truncate(index);
                                        }
                                    } else {
                                        html_stack.push((tag.name.clone(), tag.centres()));
                                    }
                                    if tag.name == "summary" {
                                        style.bold = !tag.closing;
                                    }
                                    block.center = html_stack.iter().any(|(_, centres)| *centres);
                                }
                            },
                        }
                    }
                }
                Event::Rule => {
                    flush(&mut block, &mut parsed.blocks);
                    parsed.blocks.push(Block {
                        rule: true,
                        ..Default::default()
                    });
                }
                Event::Start(Tag::Table(alignments)) => {
                    flush(&mut block, &mut parsed.blocks);
                    block.ordinal = table_ordinal;
                    table_ordinal += 1;
                    block.table = Some(Table {
                        alignments,
                        rows: Vec::new(),
                    });
                    table_row.clear();
                }
                Event::End(TagEnd::TableCell) => {
                    table_row.push(std::mem::take(&mut block.parts));
                    in_frame = false;
                }
                Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                    if let Some(table) = &mut block.table {
                        table.rows.push(std::mem::take(&mut table_row));
                    }
                }
                Event::End(TagEnd::Table) => flush(&mut block, &mut parsed.blocks),
                Event::InlineHtml(tag) | Event::Html(tag)
                    if rustidian::inline_style::is_line_break(&tag) =>
                {
                    block.parts.push(Inline {
                        text: "\n".into(),
                        ..style.clone()
                    });
                }
                Event::InlineHtml(tag)
                    if rustidian::highlight::NativeColor::from_tag(&tag).is_some() =>
                {
                    highlights.push((
                        rustidian::inline_style::Element::Mark,
                        style.html,
                        style.highlight,
                        style.native_highlight,
                    ));
                    style.highlight = None;
                    style.native_highlight = rustidian::highlight::NativeColor::from_tag(&tag);
                }
                Event::InlineHtml(tag) => match rustidian::inline_style::parse(&tag) {
                    Some(rustidian::inline_style::Tag::Open(element, html)) => {
                        highlights.push((
                            element,
                            style.html,
                            style.highlight,
                            style.native_highlight,
                        ));
                        style.html.overlay(html);
                        if let Some(background) = html.background {
                            style.highlight = Some(background);
                            style.native_highlight = None;
                        }
                    }
                    Some(rustidian::inline_style::Tag::Close(element))
                        if highlights
                            .last()
                            .is_some_and(|(open, _, _, _)| *open == element) =>
                    {
                        let (_, html, highlight, native) = highlights.pop().unwrap();
                        style.html = html;
                        style.highlight = highlight;
                        style.native_highlight = native;
                    }
                    _ => parsed.fallback = true,
                },
                Event::Html(_) => parsed.fallback = true,
                _ => {}
            }
            if html_stack.iter().any(|(_, centres)| *centres) {
                block.center = true;
            }
        }
        flush(&mut block, &mut parsed.blocks);
        parsed.headings = heading_ordinal;
        parsed
    }

    /// Troca as marcas deixadas no lugar dos comentários pela bolinha com o número (ou, no modo ao
    /// vivo, pelo `%%…%%` apagado, que vem em `faded`).
    fn place_comments(&mut self, faded: Option<&[String]>) {
        place_comments(&mut self.blocks, faded);
    }
}

fn place_comments(blocks: &mut [Block], faded: Option<&[String]>) {
    for block in blocks {
        place_in_parts(&mut block.parts, faded);
        if let Some(table) = &mut block.table {
            for row in &mut table.rows {
                for cell in row {
                    place_in_parts(cell, faded);
                }
            }
        }
        if let Some(callout) = &mut block.callout {
            place_comments(&mut callout.children, faded);
        }
    }
}

fn place_in_parts(parts: &mut Vec<Inline>, faded: Option<&[String]>) {
    use rustidian::blocks::Piece;
    let marked = |part: &Inline| part.math.is_none() && part.text.contains('\u{10FE00}');
    if !parts.iter().any(marked) {
        return;
    }
    let mut placed: Vec<Inline> = Vec::with_capacity(parts.len() + 2);
    for part in parts.drain(..) {
        if !marked(&part) {
            placed.push(part);
            continue;
        }
        for piece in rustidian::blocks::pieces(&part.text) {
            match piece {
                Piece::Text(text) => placed.push(Inline {
                    text: text.to_owned(),
                    ..part.clone()
                }),
                Piece::Mark(index) => match faded {
                    Some(raw) => placed.push(Inline {
                        text: raw.get(index).cloned().unwrap_or_default(),
                        faded: true,
                        ..Default::default()
                    }),
                    None => {
                        for before in placed.iter_mut().rev() {
                            if before.highlight.is_none() && before.native_highlight.is_none() {
                                break;
                            }
                            before.commented = true;
                        }
                        placed.push(Inline {
                            text: format!("\u{a0}\u{a0}{}\u{a0}\u{a0}", index + 1),
                            comment: Some(index),
                            ..Default::default()
                        });
                    }
                },
            }
        }
    }
    *parts = placed;
}

/// O texto de um bloco sem as bolinhas de comentário.
fn words(parts: &[Inline]) -> String {
    parts
        .iter()
        .filter(|part| part.comment.is_none())
        .map(|part| part.text.as_str())
        .collect()
}

/// Centre each row of a paragraph within its widest row (`align="center"`).
fn center_rows(galley: &mut Arc<egui::Galley>) {
    let width = galley
        .rows
        .iter()
        .map(|row| row.row.size.x)
        .fold(0.0, f32::max);
    let galley = Arc::make_mut(galley);
    let mut bounds = egui::Rect::NOTHING;
    for row in &mut galley.rows {
        row.pos.x += ((width - row.row.size.x) / 2.0).max(0.0);
        bounds |= row.visuals.mesh_bounds.translate(row.pos.to_vec2());
    }
    galley.rect.min.x = 0.0;
    galley.rect.max.x = width;
    galley.mesh_bounds = bounds;
}

/// One image of a paragraph, at its original size up to its `|width` hint and the page width.
fn show_image(ui: &mut egui::Ui, item: &RowImage) -> egui::Response {
    if let Some(target) = item.uri.strip_prefix("rust-missing-image:") {
        return ui.weak(format!("Imagem indisponível: {target}"));
    }
    if let Some(url) = item
        .uri
        .strip_prefix(rustidian::assets::BLOCKED_IMAGE_SCHEME)
    {
        // A web image the setting keeps off: a marker, and a click loads this one image.
        let alt = item
            .alt
            .rsplit_once('|')
            .map_or(item.alt.as_str(), |(alt, _)| alt);
        let text = if alt.is_empty() {
            "imagem da internet bloqueada (clique para carregar)".to_owned()
        } else {
            format!("imagem da internet bloqueada (clique para carregar): {alt}")
        };
        let response = ui
            .add(egui::Label::new(egui::RichText::new(text).weak()).sense(egui::Sense::click()))
            .on_hover_text(url)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            rustidian::assets::allow_remote_image(url);
            ui.ctx().request_repaint();
        }
        return response;
    }
    let width = item
        .alt
        .rsplit('|')
        .next()
        .and_then(|hint| hint.split('x').next())
        .and_then(|width| width.parse::<f32>().ok())
        .filter(|width| *width > 0.0)
        .unwrap_or(ui.available_width())
        .min(ui.available_width());
    let alt = item
        .alt
        .rsplit_once('|')
        .map_or(item.alt.as_str(), |(alt, _)| alt);
    ui.add(
        egui::Image::new(&item.uri)
            .fit_to_original_size(1.0)
            .max_width(width)
            .alt_text(alt)
            .sense(if item.link.is_some() {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            }),
    )
}

/// HTML the native renderer lays out itself: README wrappers, images, links and emphasis.
fn layout_html(html: &str) -> bool {
    rustidian::html_layout::tokens(html)
        .iter()
        .all(|token| match token {
            rustidian::html_layout::Token::Tag(tag) => {
                tag.is_layout()
                    || matches!(
                        tag.name.as_str(),
                        "img"
                            | "br"
                            | "b"
                            | "strong"
                            | "i"
                            | "em"
                            | "s"
                            | "del"
                            | "strike"
                            | "u"
                            | "ins"
                    )
            }
            _ => true,
        })
        && html.contains('<')
}

/// HTML shows any run of spaces and line breaks as one space.
fn collapse_whitespace(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut space = false;
    for ch in text.chars() {
        if ch.is_whitespace() && ch != '\u{a0}' {
            if !space {
                output.push(' ');
            }
            space = true;
        } else {
            output.push(ch);
            space = false;
        }
    }
    output
}

/// An image that follows another in the same paragraph joins its row; any other block stands alone.
fn join_or_flush(block: &mut Block, blocks: &mut Vec<Block>) {
    if block.joins_row
        && let Some(last) = blocks.last_mut().filter(|last| last.image.is_some())
    {
        let joined = std::mem::take(block);
        last.row.push(RowImage {
            uri: joined.image.unwrap_or_default(),
            alt: joined.parts.iter().map(|part| part.text.as_str()).collect(),
            link: joined.image_link,
        });
    } else if block.image.is_some() || !block.parts.is_empty() {
        block.joins_row = false;
        blocks.push(std::mem::take(block));
    }
}

/// Translate wiki links to intercepted native actions, retaining fenced code verbatim.
pub fn prepare(text: &str) -> (String, Vec<(String, String)>) {
    let mut output = String::new();
    let mut links = Vec::new();
    let mut previous = 0;
    let math = rustidian::math::spans(text);
    for (span, target) in rustidian::vault::wiki_spans(text) {
        if math.iter().any(|math| ranges_overlap(&span, &math.range)) {
            continue;
        }
        let destination = format!("rust-note-{}", links.len());
        let label = target.split_once('|').map_or_else(
            || rustidian::structure::shown_target(&target),
            |(_, label)| label,
        );
        output.push_str(&text[previous..span.start]);
        output.push_str(&format!("[{label}]({destination})"));
        previous = span.end;
        links.push((destination, target));
    }
    output.push_str(&text[previous..]);
    (output, links)
}

fn ranges_overlap(first: &std::ops::Range<usize>, second: &std::ops::Range<usize>) -> bool {
    first.start < second.end && second.start < first.end
}

fn prepare_images(markdown: &str, resolve: impl Fn(&str) -> Option<String>) -> String {
    let mut prepared = String::new();
    let mut previous = 0;
    for math in rustidian::math::spans(markdown) {
        prepared.push_str(&rustidian::assets::prepare_images(
            &markdown[previous..math.range.start],
            &resolve,
        ));
        prepared.push_str(&markdown[math.range.clone()]);
        previous = math.range.end;
    }
    prepared.push_str(&rustidian::assets::prepare_images(
        &markdown[previous..],
        resolve,
    ));
    prepared
}

pub fn show(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    tab: &mut rustidian::tab::Tab,
    anchor: Option<&str>,
    vault: Option<&rustidian::vault::Vault>,
) -> Option<String> {
    let id = egui::Id::unique((tab.id(), tab.editor_path()));
    render(ui, cache, tab, anchor, vault, id, None)
}

pub fn show_embedded(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    text: &mut String,
    from: &std::path::Path,
    id: egui::Id,
    context: &mut crate::note_embed_ui::Context<'_>,
) -> Option<String> {
    let mut document = rustidian::vault::Document::new(from.to_owned());
    document.text.clone_from(text);
    let mut tab = rustidian::tab::Tab::new(document);
    let vault = context.vault;
    let follow = render(ui, cache, &mut tab, None, Some(vault), id, Some(context));
    *text = tab.document.text;
    follow
}

/// O que se fez num bloco de colunas desenhado no modo ao vivo.
pub struct Fragment {
    pub follow: Option<String>,
    /// A tarefa clicada, contada no trecho.
    pub task: Option<usize>,
    /// Um clique que o bloco já usou (recolher uma coluna).
    pub consumed: bool,
}

struct ParsedFragment {
    source: String,
    revision: Option<u64>,
    parsed: Parsed,
    links: Vec<(String, String)>,
    markdown: String,
}

/// Um trecho da nota (um bloco de colunas) como na Leitura, com os comentários apagados em vez de
/// escondidos.
pub fn show_fragment(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    source: &str,
    from: &std::path::Path,
    id: egui::Id,
    vault: Option<&rustidian::vault::Vault>,
) -> Fragment {
    let revision = vault.map(rustidian::vault::Vault::revision);
    let previous = ui
        .ctx()
        .data(|data| data.get_temp::<Arc<ParsedFragment>>(id))
        .filter(|previous| previous.source == source && previous.revision == revision);
    let fragment = previous.unwrap_or_else(|| {
        let marked = rustidian::blocks::mark_comments(source);
        let (shown, raw) = marked.as_ref().map_or((source, &[][..]), |(shown, raw)| {
            (shown.as_str(), raw.as_slice())
        });
        let (markdown, links) = prepare_reading(vault, from, shown, false);
        let mut parsed = Parsed::parse(&markdown, strict_line_breaks(ui.ctx()), true);
        parsed.place_comments(Some(raw));
        let fragment = Arc::new(ParsedFragment {
            source: source.to_owned(),
            revision,
            parsed,
            links,
            markdown,
        });
        ui.ctx()
            .data_mut(|data| data.insert_temp(id, fragment.clone()));
        fragment
    });
    let mut result = Fragment {
        follow: None,
        task: None,
        consumed: false,
    };
    if fragment.parsed.fallback {
        let markdown = rustidian::blocks::without_marks(&fragment.markdown);
        CommonMarkViewer::new().show(ui, cache, &markdown);
        return result;
    }
    let mut side = Side {
        notes: &[],
        lane: None,
        bottom: 0.0,
        resolve: None,
        consumed: false,
    };
    result.follow = show_blocks(
        ui,
        &fragment.parsed.blocks,
        &fragment.links,
        None,
        &mut result.task,
        from,
        id,
        None,
        cache,
        vault,
        &mut side,
    );
    result.consumed = side.consumed;
    result
}

/// O que a Leitura monta do texto antes de analisar (sem as propriedades, com os links e as
/// imagens resolvidos), e de que foi montado.
struct Prepared {
    key: PreparedKey,
    text: String,
    at: Instant,
    markdown: String,
    links: Vec<(String, String)>,
    /// Os comentários presos a trechos, na ordem dos números.
    notes: Vec<rustidian::blocks::Note>,
    /// Quando há comentário: o número, na nota inteira, de cada tarefa que a Leitura mostra.
    tasks: Option<Vec<usize>>,
}

#[derive(PartialEq)]
struct PreparedKey {
    from: std::path::PathBuf,
    revision: Option<u64>,
    remote: u64,
    strict_breaks: bool,
    embedded: bool,
}

#[cfg(test)]
thread_local! {
    static PREPARATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn prepare_reading(
    vault: Option<&rustidian::vault::Vault>,
    from: &std::path::Path,
    text: &str,
    embedded: bool,
) -> (String, Vec<(String, String)>) {
    #[cfg(test)]
    PREPARATIONS.set(PREPARATIONS.get() + 1);
    let body = rustidian::metadata::frontmatter(text)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    let text = &text[body..];
    let (markdown, links) = prepare(text);
    let markdown = prepare_images(&markdown, |destination| {
        let target = links
            .iter()
            .find(|(id, _)| id == destination)
            .map_or(destination, |(_, target)| target);
        rustidian::assets::image_uri(vault, from, target)
            .or_else(|| {
                // `![[x.excalidraw]]`: o desenho vira figura (`excalidraw::vista::embutido`).
                (links.iter().any(|(id, _)| id == destination)
                    && vault.is_some_and(|vault| {
                        rustidian::excalidraw::resolver_desenho(vault, from, target).is_some()
                    }))
                .then(|| format!("rust-excalidraw:{destination}"))
            })
            .or_else(|| {
                (embedded
                    && links.iter().any(|(id, _)| id == destination)
                    && crate::note_embed_ui::is_note(target))
                .then(|| format!("rust-note-embed:{destination}"))
            })
    });
    (markdown, links)
}

/// `prepare_reading` uma vez por estado: de novo quando muda o texto, o índice do cofre, a
/// escolha das imagens da internet ou a das quebras de linha; e passado o prazo dos anexos.
fn prepared_reading(
    ctx: &egui::Context,
    id: egui::Id,
    vault: Option<&rustidian::vault::Vault>,
    from: &std::path::Path,
    text: &str,
    strict_breaks: bool,
    embedded: bool,
) -> Arc<Prepared> {
    let key = PreparedKey {
        from: from.to_owned(),
        revision: vault.map(rustidian::vault::Vault::revision),
        remote: rustidian::assets::remote_images_generation(),
        strict_breaks,
        embedded,
    };
    if let Some(previous) = ctx.data(|data| data.get_temp::<Arc<Prepared>>(id))
        && previous.key == key
        && previous.text == text
        && previous.at.elapsed() < rustidian::assets::ATTACHMENT_TTL
    {
        return previous;
    }
    // Os comentários saem antes de tudo (um desenho do Excalidraw usa `%%` na estrutura dele).
    let hidden = (text.contains("%%") && !rustidian::excalidraw::e_desenho(from, text))
        .then(|| rustidian::blocks::hide_comments(text, true))
        .flatten();
    let shown = hidden.as_ref().map_or(text, |hidden| hidden.text.as_str());
    let (markdown, links) = prepare_reading(vault, from, shown, embedded);
    let tasks = hidden.as_ref().map(|hidden| {
        let visible = rustidian::blocks::visible_tasks(text);
        // Sem a mesma contagem dos dois lados não há como saber qual é qual: nenhuma marca.
        if visible.len() == rustidian::blocks::task_markers(&hidden.text).len() {
            visible
        } else {
            Vec::new()
        }
    });
    let prepared = Arc::new(Prepared {
        key,
        text: text.to_owned(),
        at: Instant::now(),
        markdown,
        links,
        notes: hidden.map(|hidden| hidden.notes).unwrap_or_default(),
        tasks,
    });
    ctx.data_mut(|data| data.insert_temp(id, prepared.clone()));
    prepared
}

fn render(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    tab: &mut rustidian::tab::Tab,
    anchor: Option<&str>,
    vault: Option<&rustidian::vault::Vault>,
    document_id: egui::Id,
    embedding: Option<&mut crate::note_embed_ui::Context<'_>>,
) -> Option<String> {
    let embedded = embedding.is_some();
    let from = &tab.document.path;
    let id = ui.scope_id().with("reading-blocks");
    let strict_breaks = strict_line_breaks(ui.ctx());
    let prepared = prepared_reading(
        ui.ctx(),
        id.with("prepared"),
        vault,
        from,
        &tab.document.text,
        strict_breaks,
        embedded,
    );
    let (markdown, links) = (&prepared.markdown, &prepared.links);
    let parsed = ui.ctx().data_mut(|data| {
        let previous = data.get_temp::<Arc<Parsed>>(id);
        if let Some(previous) = previous
            && previous.source == *markdown
            && previous.strict_breaks == strict_breaks
        {
            return previous;
        }
        let mut parsed = Parsed::parse(markdown, strict_breaks, true);
        parsed.place_comments(None);
        let parsed = Arc::new(parsed);
        data.insert_temp(id, parsed.clone());
        parsed
    });
    if !parsed.fallback {
        let mut task = None;
        let select_all_id = document_id.with("select-all");
        let mut select_all = ui
            .ctx()
            .data(|data| data.get_temp::<bool>(select_all_id))
            .unwrap_or(false);
        // Select all lasts until Escape or a press on the note; Ctrl+A starts it.
        if ui.input(|input| input.key_pressed(egui::Key::Escape))
            || ui.input(|input| input.pointer.any_pressed())
                && ui
                    .ctx()
                    .pointer_interact_pos()
                    .is_some_and(|pos| ui.ctx().layer_id_at(pos) == Some(ui.layer_id()))
        {
            select_all = false;
        }
        if !embedded && !ui.ctx().egui_wants_keyboard_input() && take_select_all_key(ui) {
            select_all = true;
            clear_label_selection(ui.ctx());
        }
        // Pressing the menu's Copy ends egui's text selection when this pass ends,
        // and egui gathers selected text only while a copy is pending, so ask for
        // the copy before this pass draws the text.
        let menu = document_id.with("reading-menu");
        if !select_all
            && egui::Popup::is_id_open(ui.ctx(), menu)
            && ui
                .ctx()
                .data(|data| data.get_temp::<egui::Rect>(menu.with("copy")))
                .is_some_and(|copy| {
                    // A click within one frame leaves no press origin; use its position.
                    ui.input(|input| {
                        input.pointer.primary_pressed()
                            && input
                                .pointer
                                .interact_pos()
                                .is_some_and(|pos| copy.contains(pos))
                    })
                })
        {
            ui.ctx()
                .input_mut(|input| input.events.push(egui::Event::Copy));
        }
        let top = ui.cursor().top();
        let target =
            anchor.and_then(|anchor| Anchor::find(&tab.document.text, parsed.headings, anchor));
        // A margem direita da coluna de leitura, onde cabem os cartões de comentário.
        let lane = (!embedded && !prepared.notes.is_empty())
            .then(|| {
                let left = ui.max_rect().right() + 16.0;
                let right = (ui.clip_rect().right() - 14.0).min(left + 260.0);
                (right - left >= 180.0).then(|| egui::Rangef::new(left, right))
            })
            .flatten();
        let mut side = Side {
            notes: &prepared.notes,
            lane,
            bottom: 0.0,
            resolve: None,
            consumed: false,
        };
        let follow = show_blocks(
            ui,
            &parsed.blocks,
            links,
            target.as_ref(),
            &mut task,
            from,
            document_id,
            embedding,
            cache,
            vault,
            &mut side,
        );
        // O último cartão da margem pode passar do fim da nota: ela rola até ele.
        let below = side.bottom - ui.cursor().top();
        if below > 0.0 {
            ui.add_space(below);
        }
        let resolve = side.resolve;
        let area = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
        if !embedded {
            reading_menu(ui, area, menu, &parsed.blocks, &mut select_all);
        }
        if select_all {
            ui.painter()
                .rect_filled(area, 0.0, ui.visuals().selection.bg_fill);
            if ui.input(|input| {
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Copy))
            }) {
                ui.ctx().copy_text(plain_text(&parsed.blocks));
            }
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(select_all_id, select_all));
        let task = task.and_then(|shown| match &prepared.tasks {
            Some(visible) => visible.get(shown).copied(),
            None => Some(shown),
        });
        if let Some(ordinal) = task
            && rustidian::editor::toggle_task(&mut tab.document.text, ordinal)
        {
            tab.edited();
        }
        if let Some(note) = resolve.and_then(|number| prepared.notes.get(number)) {
            let before = tab.document.clone();
            if rustidian::blocks::resolve(&mut tab.document.text, note) {
                // Ctrl+Z na Leitura devolve o comentário; numa nota incorporada quem guarda é a
                // nota de fora.
                if let Some(vault) = vault.filter(|_| !embedded) {
                    crate::editor_ui::record_document_edit(
                        ui.ctx(),
                        &vault.root,
                        &before,
                        &tab.document,
                    );
                    // O Ctrl+Z da Leitura, onde não há editor, é aplicado pelo app.
                    let key = egui::Id::unique(("resolved-comment", &tab.document.path));
                    ui.ctx().data_mut(|data| {
                        remember_resolved(
                            data.get_temp_mut_or_default(key),
                            before.text.clone(),
                            tab.document.text.clone(),
                        );
                    });
                }
                tab.edited();
                ui.ctx().request_repaint();
            }
        }
        return follow;
    }
    cache.link_hooks_clear();
    for (destination, _) in links {
        cache.add_link_hook(destination);
    }
    let markdown = rustidian::blocks::without_marks(markdown);
    CommonMarkViewer::new()
        .max_image_width(Some(ui.available_width() as usize))
        .show(ui, cache, &markdown);
    links.iter().find_map(|(destination, target)| {
        (cache.get_link_hook(destination) == Some(true)).then(|| target.clone())
    })
}

/// A nota com uma `\` antes de cada `$` de preço.
struct Escaped {
    text: String,
    /// Onde começa cada fórmula de verdade, em ordem.
    formulas: Vec<usize>,
    /// Onde está cada `\` posta, em ordem.
    slashes: Vec<usize>,
}

impl Escaped {
    /// O pedaço como a pessoa escreveu, sem as barras postas.
    fn written(&self, range: std::ops::Range<usize>) -> String {
        let first = self.slashes.partition_point(|at| *at < range.start);
        let mut written = String::with_capacity(range.len());
        let mut copied = range.start;
        for at in self.slashes[first..]
            .iter()
            .take_while(|at| **at < range.end)
        {
            written.push_str(&self.text[copied..*at]);
            copied = at + 1;
        }
        written.push_str(&self.text[copied..range.end]);
        written
    }

    /// `text`, que a análise tirou de `range` sem tratar escapes, sem as barras postas ali: a
    /// enésima `\$` do texto é a enésima do pedaço.
    fn literal<'a>(&self, text: CowStr<'a>, range: &std::ops::Range<usize>) -> CowStr<'a> {
        let first = self.slashes.partition_point(|at| *at < range.start);
        if self.slashes.get(first).is_none_or(|at| *at >= range.end) {
            return text;
        }
        let mut dollars = self.text[range.clone()]
            .match_indices("\\$")
            .map(|(at, _)| range.start + at);
        let mut clean = String::with_capacity(text.len());
        for (index, piece) in text.split("\\$").enumerate() {
            if index > 0 {
                let put = dollars
                    .next()
                    .is_some_and(|at| self.slashes.binary_search(&at).is_ok());
                clean.push_str(if put { "$" } else { "\\$" });
            }
            clean.push_str(piece);
        }
        clean.into()
    }
}

/// O `$` que abre uma "fórmula" cujo fecho vem seguido de dígito (`R$10 ==hoje== R$20`) é preço:
/// escapado, o que há entre os dois é analisado como texto, com destaque, negrito e código. Só é
/// fórmula o que já era antes de escapar: em `R$10 a R$20 ou R$ 30`, o segundo `$`, solto pelo
/// primeiro, não abre outra. Cada passada escapa metade dos que sobraram, no pior caso.
fn escape_prices(text: String) -> Escaped {
    let mut escaped = Escaped {
        text,
        formulas: Vec::new(),
        slashes: Vec::new(),
    };
    if !escaped.text.contains('$') {
        return escaped;
    }
    for pass in 0..16 {
        let source = escaped.text.as_str();
        let mut prices = Vec::new();
        let mut formulas = Vec::new();
        for (event, range) in Parser::new_ext(
            source,
            Options::ENABLE_STRIKETHROUGH
                | Options::ENABLE_TABLES
                | Options::ENABLE_TASKLISTS
                | Options::ENABLE_MATH,
        )
        .into_offset_iter()
        {
            if !matches!(event, Event::InlineMath(_) | Event::DisplayMath(_)) {
                continue;
            }
            let start = range.start;
            let formula = if pass == 0 {
                rustidian::math::span(source, &event, range).is_some()
            } else {
                escaped.formulas.binary_search(&start).is_ok()
            };
            if formula {
                formulas.push(start);
            } else {
                prices.push(start);
            }
        }
        if pass == 0 {
            escaped.formulas = formulas;
        }
        if prices.is_empty() {
            break;
        }
        let mut text = String::with_capacity(source.len() + prices.len());
        let mut copied = 0;
        for at in &prices {
            text.push_str(&source[copied..*at]);
            text.push('\\');
            copied = *at;
        }
        text.push_str(&source[copied..]);
        // Cada barra posta empurra o que vem depois dela.
        for at in escaped.formulas.iter_mut().chain(&mut escaped.slashes) {
            *at += prices.partition_point(|price| *price <= *at);
        }
        let added = prices.iter().enumerate().map(|(before, at)| at + before);
        escaped.slashes.extend(added);
        escaped.slashes.sort_unstable();
        escaped.text = text;
    }
    escaped
}

/// Quantos "Resolver" a Leitura desfaz: cada um guarda a nota inteira duas vezes.
const RESOLVED_KEPT: usize = 20;

fn remember_resolved(history: &mut Vec<(String, String)>, before: String, after: String) {
    if history.len() >= RESOLVED_KEPT {
        history.remove(0);
    }
    history.push((before, after));
}

/// Obsidian's reading-view menu: Copy and Select all.
fn reading_menu(
    ui: &mut egui::Ui,
    area: egui::Rect,
    menu: egui::Id,
    blocks: &[Block],
    select_all: &mut bool,
) {
    use crate::editor_ui::{MenuArea, menu_target, take_menu_click};
    menu_target(ui, area, MenuArea::Reading);
    let opened = take_menu_click(ui.ctx(), MenuArea::Reading).is_some();
    let selected = *select_all
        || ui
            .ctx()
            .plugin_opt::<egui::text_selection::LabelSelectionState>()
            .is_some_and(|plugin| plugin.lock().has_selection());
    let shown = egui::Popup::new(
        menu,
        ui.ctx().clone(),
        egui::PopupAnchor::PointerFixed,
        ui.layer_id(),
    )
    .kind(egui::PopupKind::Menu)
    .layout(egui::Layout::top_down_justified(egui::Align::Min))
    .style(egui::menu::menu_style)
    .open_memory(opened.then_some(egui::SetOpenCommand::Bool(true)))
    .show(|ui| {
        crate::theme::menu_style(ui);
        ui.set_min_width(240.0);
        let copy = ui.add_enabled(
            selected,
            egui::Button::new("Copiar").shortcut_text("Ctrl+C"),
        );
        crate::ui_probe::record(ui.ctx(), "reading-menu:Copy", copy.rect);
        ui.ctx()
            .data_mut(|data| data.insert_temp(menu.with("copy"), copy.rect));
        // Text selected by dragging was copied when the press began (see `show`).
        if copy.is_pointer_button_down_on() || copy.clicked() {
            if *select_all {
                ui.ctx().copy_text(plain_text(blocks));
            }
            ui.close();
        }
        let all = ui.add(egui::Button::new("Selecionar tudo").shortcut_text("Ctrl+A"));
        crate::ui_probe::record(ui.ctx(), "reading-menu:Select all", all.rect);
        if all.clicked() {
            *select_all = true;
            clear_label_selection(ui.ctx());
            ui.close();
        }
    });
    if let Some(shown) = shown {
        crate::ui_probe::record(ui.ctx(), "reading-menu", shown.response.rect);
    }
}

/// Consume exactly Ctrl+A, leaving Ctrl+Shift+A to the agent shortcut.
fn take_select_all_key(ui: &egui::Ui) -> bool {
    ui.input_mut(|input| {
        let index = input.events.iter().position(|event| {
            matches!(
                event,
                egui::Event::Key { key: egui::Key::A, pressed: true, modifiers, .. }
                    if modifiers.matches_exact(egui::Modifiers::COMMAND)
            )
        });
        index.map(|index| input.events.remove(index)).is_some()
    })
}

fn clear_label_selection(ctx: &egui::Context) {
    if let Some(plugin) = ctx.plugin_opt::<egui::text_selection::LabelSelectionState>() {
        plugin.lock().clear_selection();
    }
}

/// The note's reading text, one block per line, as Select all copies it.
fn plain_text(blocks: &[Block]) -> String {
    fn collect(blocks: &[Block], lines: &mut Vec<String>) {
        let text = words;
        for block in blocks {
            if let Some(callout) = &block.callout {
                if !callout.model.title.is_empty() {
                    lines.push(callout.model.title.clone());
                }
                collect(&callout.children, lines);
            } else if let Some(math) = &block.math {
                lines.push(math.text.clone());
            } else if let Some(table) = &block.table {
                for row in &table.rows {
                    let cells: Vec<String> = row.iter().map(|cell| text(cell.as_slice())).collect();
                    lines.push(cells.join("\t"));
                }
            } else if let Some(code) = &block.code {
                lines.push(code.body.trim_end_matches('\n').to_owned());
            } else if let Some(card) = &block.link_card {
                lines.push(card.title.clone());
                if !card.url.ends_with(&card.title) {
                    lines.push(card.url.clone());
                }
            } else if let Some(video) = &block.video {
                lines.push(video.title.clone());
                if video.title != video.url {
                    lines.push(video.url.clone());
                }
            } else if block.image.is_none() && !block.rule {
                lines.push(text(block.parts.as_slice()));
            }
        }
    }
    let mut lines = Vec::new();
    collect(blocks, &mut lines);
    lines.join("\n")
}

/// O destino de um salto na Leitura.
enum Anchor {
    /// O título de número `.0` entre os do Markdown: o mesmo que o modo ao vivo escolhe.
    Heading(usize),
    /// `^id` no fim de um bloco.
    Block(String),
}

impl Anchor {
    /// `note` é o texto da nota como está no arquivo; `shown` é quantos títulos a Leitura mostra,
    /// que passam dos da nota quando ela mostra propriedades com erro.
    fn find(note: &str, shown: usize, anchor: &str) -> Option<Self> {
        if anchor.starts_with('^') {
            return Some(Self::Block(anchor.to_owned()));
        }
        use rustidian::structure::{Heading, find_heading, outline};
        // Os comentários não aparecem na Leitura, nem os títulos de dentro deles.
        let hidden = note
            .contains("%%")
            .then(|| rustidian::blocks::hide_comments(note, false))
            .flatten();
        let visible = hidden.as_ref().map_or(note, |hidden| hidden.text.as_str());
        let headings = outline(visible);
        // O Sumário pede o título como está escrito, com o `%%…%%` dele: procura na nota crua e
        // conta só os títulos à vista. Um `[[Nota#Título]]` pede sem o comentário.
        let written = || {
            hidden.as_ref()?;
            let written = outline(note);
            let wanted = find_heading(note, &written, anchor)?;
            let comments = rustidian::blocks::comment_ranges(note);
            let bytes: Vec<usize> = note.char_indices().map(|(at, _)| at).collect();
            let seen = |heading: &Heading| {
                bytes
                    .get(heading.character)
                    .is_some_and(|at| !rustidian::blocks::covers(&comments, *at))
            };
            seen(written.get(wanted)?).then(|| written[..wanted].iter().filter(|h| seen(h)).count())
        };
        let index = written().or_else(|| find_heading(visible, &headings, anchor))?;
        Some(Self::Heading(index + shown.saturating_sub(headings.len())))
    }
}

fn matches_anchor(block: &Block, anchor: &Anchor) -> bool {
    if let Some(callout) = &block.callout {
        return callout
            .children
            .iter()
            .any(|block| matches_anchor(block, anchor));
    }
    match anchor {
        Anchor::Heading(wanted) => block.outline == Some(*wanted),
        Anchor::Block(id) => words(&block.parts).split_whitespace().last() == Some(id),
    }
}

#[allow(clippy::too_many_arguments)]
fn show_blocks(
    ui: &mut egui::Ui,
    blocks: &[Block],
    native_links: &[(String, String)],
    anchor: Option<&Anchor>,
    task: &mut Option<usize>,
    from: &std::path::Path,
    document_id: egui::Id,
    mut embedding: Option<&mut crate::note_embed_ui::Context<'_>>,
    cache: &mut CommonMarkCache,
    vault: Option<&rustidian::vault::Vault>,
    side: &mut Side<'_>,
) -> Option<String> {
    let mut clicked = None;
    ui.style_mut().spacing.item_spacing.y = 0.0;
    let mut occurrences = std::collections::HashMap::new();
    let headings: Vec<_> = blocks
        .iter()
        .map(|block| {
            if block.heading == 0 {
                return None;
            }
            let title = words(&block.parts);
            let occurrence = occurrences.entry(title.clone()).or_insert(0usize);
            let id = ui.make_persistent_id(("reading-fold", &title, *occurrence));
            *occurrence += 1;
            Some(id)
        })
        .collect();
    if let Some(anchor) = anchor {
        let mut ancestors: Vec<(u8, usize)> = Vec::new();
        for (index, block) in blocks.iter().enumerate() {
            if block.heading > 0 {
                while ancestors
                    .last()
                    .is_some_and(|&(level, _)| level >= block.heading)
                {
                    ancestors.pop();
                }
                ancestors.push((block.heading, index));
            }
            if matches_anchor(block, anchor) {
                ui.ctx().data_mut(|data| {
                    for &(_, index) in &ancestors {
                        data.insert_temp(headings[index].unwrap(), false);
                    }
                });
                break;
            }
        }
    }
    let mut folded_level = None;
    for (index, block) in blocks.iter().enumerate() {
        let ordinal = block.ordinal;
        let table_index = block.ordinal;
        if let Some(level) = folded_level {
            if block.heading == 0 || block.heading > level {
                continue;
            }
            folded_level = None;
        }
        if let Some(callout) = &block.callout
            && callout.model.identifier == rustidian::blocks::MULTI_COLUMN
            && callout.children.iter().any(|child| child.callout.is_some())
        {
            ui.add_space(8.0);
            if callout.model.has_written_title() && callout.model.folded.is_some() {
                // Com `-` ou `+` o título recolhe as colunas.
                let id = ui.make_persistent_id(("reading-callout", document_id, callout.ordinal));
                let mut folded = ui
                    .ctx()
                    .data(|data| data.get_temp::<bool>(id))
                    .unwrap_or(callout.model.folded == Some(true));
                if anchor.is_some_and(|anchor| matches_anchor(block, anchor)) {
                    folded = false;
                }
                let (header, link) = ui
                    .push_id(("columns", callout.ordinal), |ui| {
                        crate::callout_ui::styled_header(
                            ui,
                            &callout.model,
                            callout.ordinal,
                            folded,
                            false,
                        )
                    })
                    .inner;
                if let Some(link) = link {
                    clicked = follow_destination(&link, native_links);
                } else if header.clicked() {
                    folded = !folded;
                    side.consumed = true;
                }
                ui.ctx().data_mut(|data| data.insert_temp(id, folded));
                ui.add_space(6.0);
                if folded {
                    continue;
                }
            } else if callout.model.has_written_title() {
                let title = egui::RichText::new(&callout.model.title).strong();
                ui.label(title.size(crate::theme::prose_size(ui, 0)));
                ui.add_space(6.0);
            }
            // Numa coluna não há margem: o cartão do comentário vai embaixo do parágrafo.
            let lane = side.lane.take();
            let mut start = 0;
            while start < callout.children.len() {
                let is_column = callout.children[start].callout.is_some();
                let end = start
                    + callout.children[start..]
                        .iter()
                        .take_while(|child| child.callout.is_some() == is_column)
                        .count();
                let run = &callout.children[start..end];
                start = end;
                if !is_column {
                    if let Some(link) = show_blocks(
                        ui,
                        run,
                        native_links,
                        anchor,
                        task,
                        from,
                        document_id,
                        embedding.as_deref_mut(),
                        cache,
                        vault,
                        side,
                    ) {
                        clicked = Some(link);
                    }
                    continue;
                }
                let gap = 12.0;
                let available = ui.available_width();
                let fit = ((available + gap) / (rustidian::blocks::MIN_COLUMN + gap)) as usize;
                let per_row = fit.clamp(1, run.len());
                let width = (available - gap * (per_row - 1) as f32) / per_row as f32;
                for row in run.chunks(per_row) {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for column in row {
                            let Some(column) = &column.callout else {
                                continue;
                            };
                            ui.allocate_ui_with_layout(
                                egui::vec2(width, 0.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.set_width(width);
                                    if let Some(link) = show_column(
                                        ui,
                                        column,
                                        native_links,
                                        anchor,
                                        task,
                                        from,
                                        document_id,
                                        embedding.as_deref_mut(),
                                        cache,
                                        vault,
                                        side,
                                    ) {
                                        clicked = Some(link);
                                    }
                                },
                            );
                        }
                    });
                    ui.add_space(gap);
                }
            }
            side.lane = lane;
            ui.add_space(4.0);
            continue;
        }
        if let Some(callout) = &block.callout {
            let id = ui.make_persistent_id(("reading-callout", document_id, callout.ordinal));
            let mut folded = ui
                .ctx()
                .data(|data| data.get_temp::<bool>(id))
                .unwrap_or(callout.model.folded.unwrap_or(false));
            if anchor.is_some_and(|anchor| matches_anchor(block, anchor)) {
                folded = false;
            }
            ui.add_space(8.0);
            egui::Frame::NONE
                .fill(crate::callout_ui::background(ui, callout.model.kind))
                .inner_margin(egui::Margin {
                    left: 24,
                    right: 12,
                    top: 12,
                    bottom: 12,
                })
                .corner_radius(7)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.push_id(("callout", callout.ordinal), |ui| {
                        let (header, link) =
                            crate::callout_ui::header(ui, &callout.model, callout.ordinal, folded);
                        if let Some(link) = link {
                            clicked = follow_destination(&link, native_links);
                        } else if header.clicked() && callout.model.folded.is_some() {
                            folded = !folded;
                            side.consumed = true;
                        }
                        if !folded && !callout.children.is_empty() {
                            ui.add_space(10.0);
                            let content = ui.scope(|ui| {
                                show_blocks(
                                    ui,
                                    &callout.children,
                                    native_links,
                                    anchor,
                                    task,
                                    from,
                                    document_id,
                                    embedding.as_deref_mut(),
                                    cache,
                                    vault,
                                    side,
                                )
                            });
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("callout-body:{}", callout.ordinal),
                                content.response.rect,
                            );
                            if let Some(link) = content.inner {
                                clicked = Some(link);
                            }
                        }
                    });
                });
            ui.ctx().data_mut(|data| data.insert_temp(id, folded));
            ui.add_space(8.0);
            continue;
        }
        if let Some(part) = &block.math {
            let formula = part.math.as_ref().unwrap();
            ui.add_space(12.0);
            let response = ui
                .vertical(|ui| {
                    match crate::math_ui::image(
                        ui,
                        &formula.formula,
                        true,
                        crate::theme::document_size(ui, 18.0),
                        ui.visuals().text_color(),
                    ) {
                        Ok(Some(mut rendered)) => {
                            rendered.size *=
                                (ui.available_width().max(1.0) / rendered.size.x).min(1.0);
                            let response = ui.add(
                                egui::Image::new(&rendered.uri).fit_to_exact_size(rendered.size),
                            );
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("math-display:{index}"),
                                response.rect,
                            );
                            crate::editor_ui::menu_target(
                                ui,
                                response.rect,
                                crate::editor_ui::MenuArea::Native,
                            );
                            response.context_menu(|ui| {
                                crate::theme::menu_style(ui);
                                if ui.button("Copiar LaTeX").clicked() {
                                    ui.ctx().copy_text(part.text.clone());
                                    ui.close();
                                }
                            });
                        }
                        Ok(None) => {
                            ui.label(egui::RichText::new(&part.text).monospace());
                        }
                        Err(error) => {
                            let response = ui
                                .label(egui::RichText::new(&part.text).monospace())
                                .on_hover_text(error);
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("math-error:{index}"),
                                response.rect,
                            );
                        }
                    }
                })
                .response;
            crate::ui_probe::record(ui.ctx(), format!("reading-block:{index}"), response.rect);
            ui.add_space(12.0);
            continue;
        }
        if let Some(table) = &block.table {
            ui.add_space(16.0);
            let top = ui.cursor().top();
            if let Some(link) = show_table(ui, table, native_links, table_index, from) {
                clicked = Some(link);
            }
            let comments: Vec<_> = table
                .rows
                .iter()
                .flatten()
                .flatten()
                .filter_map(|part| part.comment)
                .collect();
            side.cards(ui, &comments, top);
            ui.add_space(16.0);
            continue;
        }
        if let Some(card) = &block.link_card {
            let (response, open) = ui
                .push_id(("reading-link-card", index), |ui| {
                    crate::video_card::link_card(ui, card)
                })
                .inner;
            if open {
                clicked = Some(card.url.clone());
            }
            crate::ui_probe::record(ui.ctx(), format!("reading-block:{index}"), response.rect);
            let next_is_card = blocks
                .get(index + 1)
                .is_some_and(|next| next.link_card.is_some());
            ui.add_space(if next_is_card { 8.0 } else { 16.0 });
            continue;
        }
        if let Some(video) = &block.video {
            let response = egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: if block.quote { 26 } else { 0 }
                        + if block.list_depth > 0 {
                            (20.0 + 31.5 * block.list_depth.saturating_sub(1) as f32) as i8
                        } else {
                            0
                        },
                    ..Default::default()
                })
                .show(ui, |ui| {
                    let (response, open) = ui
                        .push_id(("reading-video", index), |ui| {
                            crate::video_card::show(ui, video)
                        })
                        .inner;
                    if open {
                        clicked = Some(video.url.clone());
                    }
                    response
                })
                .inner;
            crate::ui_probe::record(ui.ctx(), format!("reading-block:{index}"), response.rect);
            if block.quote {
                ui.painter().line_segment(
                    [
                        response.rect.left_top() - egui::vec2(25.0, 0.0),
                        response.rect.left_bottom() - egui::vec2(25.0, 0.0),
                    ],
                    egui::Stroke::new(2.0, crate::theme::interactive(ui)),
                );
            }
            ui.add_space(16.0);
            continue;
        }
        if let Some(code) = &block.code {
            if index == 0 || blocks[index - 1].heading > 0 {
                ui.add_space(2.0);
            }
            let response = egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: if block.quote { 26 } else { 0 }
                        + if block.list_depth > 0 {
                            (20.0 + 31.5 * block.list_depth.saturating_sub(1) as f32) as i8
                        } else {
                            0
                        },
                    ..Default::default()
                })
                .show(ui, |ui| {
                    if code.language.eq_ignore_ascii_case("mermaid") {
                        crate::diagrams::show(ui, &code.body, ordinal)
                    } else if let Some(vault) =
                        vault.filter(|_| code.language.eq_ignore_ascii_case("query"))
                        && let Some(search) = rustidian::query::reading_search(&code.body)
                    {
                        // Só na Leitura e com o cofre carregado; sem isso, bloco de código comum.
                        let (response, link) =
                            crate::query_ui::show(ui, vault, from, &search, ordinal);
                        if link.is_some() {
                            clicked = link;
                        }
                        response
                    } else if let Some(vault) =
                        vault.filter(|_| crate::dataview_ui::handles(&code.language, &code.body))
                    {
                        let (response, link) = crate::dataview_ui::show(
                            ui,
                            vault,
                            from,
                            &code.language,
                            &code.body,
                            ordinal,
                        );
                        if link.is_some() {
                            clicked = link;
                        }
                        response
                    } else {
                        crate::code_ui::reading(ui, &code.body, &code.language, ordinal)
                    }
                })
                .inner;
            crate::ui_probe::record(ui.ctx(), format!("reading-block:{index}"), response.rect);
            if block.quote {
                ui.painter().line_segment(
                    [
                        response.rect.left_top() - egui::vec2(25.0, 0.0),
                        response.rect.left_bottom() - egui::vec2(25.0, 0.0),
                    ],
                    egui::Stroke::new(2.0, crate::theme::interactive(ui)),
                );
            }
            ui.add_space(18.0);
            continue;
        }
        if let Some(uri) = &block.image {
            if let Some(destination) = uri.strip_prefix("rust-note-embed:")
                && let Some(context) = embedding.as_deref_mut()
                && let Some((_, target)) = native_links.iter().find(|(id, _)| id == destination)
            {
                context.nested(
                    ui,
                    cache,
                    from,
                    target,
                    document_id.with(("nested-embed", index)),
                );
                ui.add_space(16.0);
                continue;
            }
            let items: Vec<RowImage> = std::iter::once(RowImage {
                uri: uri.clone(),
                alt: block.parts.iter().map(|part| part.text.as_str()).collect(),
                link: block.image_link.clone(),
            })
            .chain(block.row.iter().cloned())
            .collect();
            // A centred row is padded by its width from the previous frame; images load late.
            let row_id = document_id.with(("image-row", index));
            let measured = ui.ctx().data(|data| data.get_temp::<f32>(row_id));
            let pad = if block.center {
                measured.map_or(0.0, |width| ((ui.available_width() - width) / 2.0).max(0.0))
            } else {
                0.0
            };
            let mut extent = egui::Rangef::NOTHING;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.spacing_mut().item_spacing.y = 4.0;
                if pad > 0.0 {
                    ui.add_space(pad - 4.0);
                }
                for (number, item) in items.iter().enumerate() {
                    let drawing = item
                        .uri
                        .strip_prefix("rust-excalidraw:")
                        .and_then(|hook| native_links.iter().find(|(id, _)| id == hook))
                        .zip(vault);
                    let image = if let Some(((_, target), vault)) = drawing {
                        let response = rustidian::excalidraw::vista::embutido(
                            ui,
                            vault,
                            from,
                            target,
                            target.split_once('|').and_then(|(_, alias)| {
                                rustidian::excalidraw::vista::largura_pedida(alias)
                            }),
                            document_id.with(("drawing", index, number)),
                        );
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("excalidraw-embutido:{target}"),
                            response.rect,
                        );
                        if response.clicked() {
                            clicked = Some(target.clone());
                        }
                        response
                    } else {
                        show_image(ui, item)
                    };
                    extent = extent.union(image.rect.x_range());
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("reading-image:{index}:{number}"),
                        image.rect,
                    );
                    if embedding.is_some() && number == 0 {
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("note-embed-image:{}:{}", from.display(), item.uri),
                            image.rect,
                        );
                    }
                    if let Some(link) = &item.link {
                        if image.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if image.clicked() {
                            clicked = follow_destination(link, native_links);
                        }
                    }
                }
            });
            if block.center && extent.span().is_finite() {
                let width = extent.span();
                if measured.is_none_or(|previous| (previous - width).abs() > 0.5) {
                    ui.ctx().data_mut(|data| data.insert_temp(row_id, width));
                    ui.ctx().request_repaint();
                }
            }
            ui.add_space(16.0);
            continue;
        }
        if block.rule {
            ui.separator();
            ui.add_space(20.0);
            continue;
        }
        if block.heading > 0 && index > 0 {
            ui.add_space(if block.heading == 2 { 40.0 } else { 24.0 });
        }
        let mut job = egui::text::LayoutJob::default();
        let task_indent = if block.task.is_some() {
            13.5 + 40.5 * block.list_depth.saturating_sub(1) as f32
        } else {
            0.0
        };
        job.wrap.max_width = (ui.available_width()
            - if block.quote { 26.0 } else { 0.0 }
            - if block.task.is_some() {
                20.5 + task_indent
            } else {
                0.0
            })
        .max(1.0);
        let mut destinations = Vec::new();
        let mut math = Vec::new();
        let mut badges = Vec::new();
        let mut character = 0;
        for (part_index, part) in block.parts.iter().enumerate() {
            let mut format = inline_format(ui, part, block.heading, None);
            if block.task.is_some_and(|(_, checked)| checked) {
                format.color = ui.visuals().weak_text_color();
                format.strikethrough = egui::Stroke::new(1.0, format.color);
            }
            // A linha seguinte de um item de lista acompanha o recuo da primeira.
            let starts_line = part_index == 0 || block.parts[part_index - 1].soft;
            let leading = if starts_line && block.list_depth > 0 && block.task.is_none() {
                20.0 + 31.5 * block.list_depth.saturating_sub(1) as f32
            } else {
                0.0
            };
            if let Some(formula) = &part.math {
                if let Some(placement) = crate::math_inline::append(
                    ui,
                    &mut job,
                    &part.text,
                    &formula.formula,
                    formula.display,
                    format,
                    leading,
                ) {
                    math.push(placement);
                }
            } else {
                job.append(&part.text, leading, format);
            }
            let end = character + part.text.chars().count();
            if let Some(number) = part.comment {
                badges.push((number, character..end));
            }
            if let Some(link) = &part.link {
                destinations.push((character..end, link));
            }
            character = end;
        }
        let heading_line_height = (block.heading > 0).then(|| {
            job.sections
                .iter()
                .filter_map(|section| section.format.line_height)
                .fold(0.0, f32::max)
        });
        let mut galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        if let Some(height) = heading_line_height {
            crate::theme::set_line_height(&mut galley, height);
        }
        if block.center {
            center_rows(&mut galley);
        }
        // As bolinhas ficam atrás das letras: o lugar na pintura é guardado antes do texto.
        let behind: Vec<_> = badges
            .iter()
            .map(|_| ui.painter().add(egui::Shape::Noop))
            .collect();
        let mut draw = |ui: &mut egui::Ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: if block.quote { 26 } else { 0 },
                    ..Default::default()
                })
                .show(ui, |ui| {
                    let label = egui::Label::new(galley.clone())
                        .sense(egui::Sense::click())
                        .selectable(true);
                    if let Some((ordinal, mut checked)) = block.task {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 9.0;
                            ui.add_space(task_indent);
                            let line_height = galley.rows.first().map_or(29.16, |row| row.height());
                            let size = crate::theme::document_size(ui, 18.0);
                            let checkbox = ui
                                .allocate_ui_with_layout(
                                    egui::vec2(size, line_height),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.add_space(((line_height - size) / 2.0).max(0.0));
                                        crate::theme::checkbox(ui, &mut checked)
                                    },
                                )
                                .inner;
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("task:{ordinal}"),
                                checkbox.rect,
                            );
                            if embedding.is_some() {
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    format!("note-embed-task:{}:{ordinal}", from.display()),
                                    checkbox.rect,
                                );
                            }
                            if checkbox.clicked() {
                                *task = Some(ordinal);
                            }
                            ui.add(label)
                        })
                        .inner
                    } else {
                        ui.add(label)
                    }
                })
                .inner
        };
        let response = if block.center {
            ui.vertical_centered(draw).inner
        } else {
            draw(ui)
        };
        if embedding.is_some() {
            crate::ui_probe::record(
                ui.ctx(),
                format!(
                    "note-embed-text:{}:{}",
                    from.display(),
                    galley.job.text.trim()
                ),
                response.rect,
            );
        }
        for placement in &math {
            let rect = crate::math_inline::paint(ui, &galley, response.rect.min, placement);
            crate::ui_probe::record(
                ui.ctx(),
                format!("math-inline:{}", placement.character),
                rect,
            );
        }
        crate::ui_probe::record(ui.ctx(), format!("reading-block:{index}"), response.rect);
        for ((number, range), shape) in badges.iter().zip(behind) {
            // Sem os espaços das pontas: só o número.
            let cursor = |at| galley.pos_from_cursor(egui::text::CCursor::new(at));
            let number_rect = cursor(range.start + 2).union(cursor(range.end - 2));
            let rect = number_rect.translate(response.rect.min.to_vec2());
            // A bolinha cabe nos espaços em volta do número: não cobre a pontuação ao lado.
            let room = cursor(range.start).union(cursor(range.end)).width() / 2.0;
            let radius = (rect.height() * 0.34)
                .min(room)
                .max(rect.width() / 2.0 + 1.5);
            let center = egui::pos2(rect.center().x, rect.center().y);
            ui.painter().set(
                shape,
                egui::Shape::circle_filled(center, radius, crate::callout_ui::COMMENT),
            );
            crate::ui_probe::record(
                ui.ctx(),
                format!("comment-badge:{number}"),
                egui::Rect::from_center_size(center, egui::Vec2::splat(radius * 2.0)),
            );
        }
        if let Some(id) = headings[index] {
            let mut collapsed = ui
                .ctx()
                .data(|data| data.get_temp::<bool>(id).unwrap_or(false));
            let rect = egui::Rect::from_center_size(
                egui::pos2(
                    response.rect.left() - 16.0,
                    response.rect.top()
                        + galley.rows.first().map_or(18.0, |row| row.height()) / 2.0,
                ),
                egui::vec2(16.0, 18.0),
            );
            let toggle = ui.interact(rect, id, egui::Sense::click());
            let title = words(&block.parts);
            toggle.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    format!(
                        "{} {title}",
                        if collapsed { "Expandir" } else { "Recolher" }
                    ),
                )
            });
            crate::ui_probe::record(ui.ctx(), format!("fold:{index}"), rect);
            if toggle.clicked() {
                collapsed = !collapsed;
                ui.ctx().data_mut(|data| data.insert_temp(id, collapsed));
                ui.ctx().request_repaint();
            }
            if collapsed || response.hovered() || toggle.hovered() || toggle.has_focus() {
                crate::theme::disclosure(ui, if collapsed { 0.0 } else { 1.0 }, &toggle);
            }
            toggle.on_hover_text(if collapsed {
                "Expandir seção"
            } else {
                "Recolher seção"
            });
            if collapsed {
                folded_level = Some(block.heading);
            }
        }
        if anchor.is_some_and(|anchor| matches_anchor(block, anchor)) {
            ui.scroll_to_rect(response.rect, Some(egui::Align::Min));
        }
        if block.quote {
            ui.painter().line_segment(
                [
                    response.rect.left_top() - egui::vec2(25.0, 0.0),
                    response.rect.left_bottom() - egui::vec2(25.0, 0.0),
                ],
                egui::Stroke::new(2.0, crate::theme::interactive(ui)),
            );
        }
        if block.heading == 2 {
            ui.add_space(8.6508);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
            ui.painter().hline(
                rect.x_range(),
                rect.center().y,
                ui.visuals().widgets.noninteractive.bg_stroke,
            );
        }
        if let Some(pointer) = response.hover_pos() {
            let cursor = galley.cursor_from_pos(pointer - response.rect.min).index.0;
            if let Some((range, destination)) = destinations
                .iter()
                .find(|(range, _)| range.contains(&cursor))
            {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if let Some(target) = follow_destination(destination, native_links) {
                    let first = galley.pos_from_cursor(egui::text::CCursor::new(range.start));
                    let last = galley.pos_from_cursor(egui::text::CCursor::new(range.end));
                    crate::page_preview::offer(
                        ui,
                        from,
                        &target,
                        first.union(last).translate(response.rect.min.to_vec2()),
                    );
                }
                if crate::theme::link_clicked(&response) {
                    clicked = follow_destination(destination, native_links);
                }
            }
        }
        let comments: Vec<_> = badges.iter().map(|(number, _)| *number).collect();
        side.cards(ui, &comments, response.rect.top());
        ui.add_space(if block.list_depth > 0 && !block.loose_item {
            3.0
        } else {
            16.0
        });
    }
    clicked
}

/// Os comentários da nota que se está mostrando.
struct Side<'a> {
    notes: &'a [rustidian::blocks::Note],
    /// A margem direita, quando os cartões cabem nela.
    lane: Option<egui::Rangef>,
    /// Até onde os cartões da margem já vão.
    bottom: f32,
    /// O número do comentário em que se clicou "Resolver".
    resolve: Option<usize>,
    /// Um clique recolheu ou abriu um callout.
    consumed: bool,
}

impl Side<'_> {
    /// Os cartões dos comentários de um bloco que começa em `top`: na margem, ou embaixo dele.
    fn cards(&mut self, ui: &mut egui::Ui, numbers: &[usize], top: f32) {
        let year = chrono::Datelike::year(&chrono::Local::now());
        for &number in numbers {
            let Some(note) = self.notes.get(number) else {
                continue;
            };
            let date = note.shown_date(year);
            let probe = format!("comment-card:{number}");
            let resolve = if let Some(lane) = self.lane {
                let top = top.max(self.bottom + 8.0);
                let rect = egui::Rect::from_min_max(
                    egui::pos2(lane.min, top),
                    egui::pos2(lane.max, top + 4000.0),
                );
                let mut margin = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("comment-margin", number))
                        .max_rect(rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                let resolve =
                    crate::callout_ui::comment_card(&mut margin, number + 1, note, &date, &probe);
                self.bottom = margin.min_rect().bottom();
                resolve
            } else {
                ui.add_space(8.0);
                ui.push_id(("comment-below", number), |ui| {
                    ui.set_max_width(ui.available_width().min(460.0));
                    crate::callout_ui::comment_card(ui, number + 1, note, &date, &probe)
                })
                .inner
            };
            if resolve {
                self.resolve = Some(number);
            }
        }
    }
}

/// Uma coluna: o callout filho como um cartão, com o título sem ícone.
#[allow(clippy::too_many_arguments)]
fn show_column(
    ui: &mut egui::Ui,
    column: &CalloutBlock,
    native_links: &[(String, String)],
    anchor: Option<&Anchor>,
    task: &mut Option<usize>,
    from: &std::path::Path,
    document_id: egui::Id,
    embedding: Option<&mut crate::note_embed_ui::Context<'_>>,
    cache: &mut CommonMarkCache,
    vault: Option<&rustidian::vault::Vault>,
    side: &mut Side<'_>,
) -> Option<String> {
    let mut clicked = None;
    let id = ui.make_persistent_id(("reading-callout", document_id, column.ordinal));
    let mut folded = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(id))
        .unwrap_or(column.model.folded.unwrap_or(false));
    if anchor.is_some_and(|anchor| {
        column
            .children
            .iter()
            .any(|block| matches_anchor(block, anchor))
    }) {
        folded = false;
    }
    let frame = egui::Frame::NONE
        .fill(ui.visuals().code_bg_color)
        .corner_radius(7)
        .inner_margin(egui::Margin {
            left: 12,
            right: 12,
            top: 12,
            bottom: 4,
        })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.push_id(("callout", column.ordinal), |ui| {
                let (header, link) = crate::callout_ui::styled_header(
                    ui,
                    &column.model,
                    column.ordinal,
                    folded,
                    false,
                );
                if let Some(link) = link {
                    clicked = follow_destination(&link, native_links);
                } else if header.clicked() && column.model.folded.is_some() {
                    folded = !folded;
                    side.consumed = true;
                }
                ui.add_space(8.0);
                if !folded
                    && let Some(link) = show_blocks(
                        ui,
                        &column.children,
                        native_links,
                        anchor,
                        task,
                        from,
                        document_id,
                        embedding,
                        cache,
                        vault,
                        side,
                    )
                {
                    clicked = Some(link);
                }
            });
        });
    let rect = frame.response.rect;
    ui.painter().rect_filled(
        egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), 3.0)),
        egui::CornerRadius {
            nw: 7,
            ne: 7,
            sw: 0,
            se: 0,
        },
        crate::callout_ui::color(ui, column.model.kind),
    );
    crate::ui_probe::record(ui.ctx(), format!("column:{}", column.ordinal), rect);
    ui.ctx().data_mut(|data| data.insert_temp(id, folded));
    clicked
}

fn inline_format(
    ui: &egui::Ui,
    part: &Inline,
    heading: u8,
    table_header: Option<bool>,
) -> egui::TextFormat {
    let size = if heading > 0 || !part.code {
        crate::theme::prose_size(ui, heading)
    } else {
        crate::theme::document_size(
            ui,
            if table_header.is_some() {
                crate::code_ui::FONT_SIZE
            } else {
                16.0
            },
        )
    };
    let family = if part.code {
        egui::FontFamily::Monospace
    } else if heading == 1 || part.html.bold == Some(true) {
        crate::theme::fonts::text("bold")
    } else if part
        .html
        .bold
        .unwrap_or(part.bold || heading > 0 || table_header == Some(true))
    {
        crate::theme::fonts::text("semibold")
    } else if part.html.italic.unwrap_or(part.italic) {
        crate::theme::fonts::text("italic")
    } else {
        crate::theme::fonts::text("regular")
    };
    let color = if part.comment.is_some() {
        egui::Color32::from_rgb(33, 24, 12)
    } else if part.faded {
        ui.visuals().weak_text_color()
    } else if let Some([red, green, blue, alpha]) = part.html.color {
        egui::Color32::from_rgba_unmultiplied(red, green, blue, alpha)
    } else if part.link.is_some() {
        crate::theme::accent(ui)
    } else if heading > 0 {
        crate::theme::heading(ui, heading)
    } else if part.code && table_header.is_some() {
        ui.visuals().weak_text_color()
    } else {
        ui.visuals().text_color()
    };
    // A bolinha do comentário: número pequeno. Numa célula o fundo faz as vezes do círculo.
    let size = if part.comment.is_some() {
        size * 0.7
    } else {
        size
    };
    egui::TextFormat {
        font_id: egui::FontId::new(size, family),
        color,
        italics: part.html.italic.unwrap_or(part.italic),
        extra_letter_spacing: if heading > 0 { -0.025 * size } else { 0.0 },
        line_height: Some(
            size * if table_header.is_some() {
                1.3
            } else if heading > 0 {
                1.2
            } else {
                1.62
            },
        ),
        valign: if part.comment.is_some() {
            egui::Align::Center
        } else {
            egui::Align::BOTTOM
        },
        background: if part.comment.is_some() && table_header.is_some() {
            crate::callout_ui::COMMENT
        } else if let Some([red, green, blue, alpha]) = part
            .native_highlight
            .map(|color| color.rgba(ui.visuals().dark_mode))
            .or(part.highlight)
        {
            egui::Color32::from_rgba_unmultiplied(red, green, blue, alpha)
        } else if part.code && table_header.is_none() {
            ui.visuals().code_bg_color
        } else {
            egui::Color32::TRANSPARENT
        },
        strikethrough: if part.html.strike.unwrap_or(part.strike) {
            egui::Stroke::new(1.0, color)
        } else {
            egui::Stroke::NONE
        },
        underline: if part.commented {
            egui::Stroke::new(2.0, crate::callout_ui::COMMENT)
        } else if part
            .html
            .underline
            .unwrap_or(part.link.is_some() && table_header.is_some())
        {
            egui::Stroke::new(1.0, color)
        } else {
            egui::Stroke::NONE
        },
        ..Default::default()
    }
}

fn follow_destination(destination: &str, native_links: &[(String, String)]) -> Option<String> {
    if let Some((_, target)) = native_links.iter().find(|(hook, _)| hook == destination) {
        Some(target.clone())
    } else {
        Some(destination.to_owned())
    }
}

const INLINE_PADDING: f32 = 3.9375;

fn table_job(
    ui: &egui::Ui,
    parts: &[Inline],
    header: bool,
    width: f32,
) -> (egui::text::LayoutJob, Vec<crate::math_inline::Placement>) {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    job.first_row_min_height = 23.4;
    let mut math = Vec::new();
    let mut previous_code = false;
    for part in parts {
        let leading = INLINE_PADDING * (usize::from(part.code) + usize::from(previous_code)) as f32;
        let format = inline_format(ui, part, 0, Some(header));
        if let Some(formula) = &part.math {
            if let Some(placement) = crate::math_inline::append(
                ui,
                &mut job,
                &part.text,
                &formula.formula,
                formula.display,
                format,
                leading,
            ) {
                math.push(placement);
            }
        } else {
            job.append(&part.text, leading, format);
        }
        previous_code = part.code;
    }
    if parts.is_empty() {
        job.append(
            "",
            0.0,
            inline_format(ui, &Inline::default(), 0, Some(header)),
        );
    }
    (job, math)
}

fn table_line_height(galley: &egui::Galley, has_code: bool, has_math: bool) -> f32 {
    let height: f32 = if has_code { 23.625 } else { 23.4 };
    if has_math {
        galley
            .rows
            .iter()
            .fold(height, |height, row| height.max(row.height()))
    } else {
        height
    }
}

fn show_table(
    ui: &mut egui::Ui,
    table: &Table,
    native_links: &[(String, String)],
    ordinal: usize,
    from: &std::path::Path,
) -> Option<String> {
    use egui::text::CCursor;
    let columns = table.alignments.len();
    let mut widths = vec![0.0_f32; columns];
    let mut heights = Vec::new();
    let mut cells = Vec::new();
    for (row_index, row) in table.rows.iter().enumerate() {
        let mut shaped_row = Vec::new();
        let mut height = 23.4_f32;
        for (column, parts) in row.iter().enumerate() {
            let (job, math) = table_job(ui, parts, row_index == 0, f32::INFINITY);
            let mut character = 0;
            let mut links = Vec::new();
            let mut code_ranges = Vec::new();
            let mut previous_code = false;
            for part in parts {
                let end = character + part.text.chars().count();
                if let Some(destination) = &part.link {
                    links.push((character..end, destination));
                }
                if part.code {
                    code_ranges.push(character..end);
                }
                character = end;
                previous_code = part.code;
            }
            let mut galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
            let line_height = table_line_height(&galley, !code_ranges.is_empty(), !math.is_empty());
            crate::theme::set_line_height(&mut galley, line_height);
            let content_width = galley.size().x + if previous_code { INLINE_PADDING } else { 0.0 };
            if let Some(width) = widths.get_mut(column) {
                *width = width.max(content_width + 17.0);
            }
            height = height.max(galley.size().y);
            shaped_row.push((galley, content_width, links, code_ranges, math));
        }
        heights.push(height + 9.0);
        cells.push(shaped_row);
    }
    let available = ui.available_width();
    let resized = crate::table_layout::widths(ui.ctx(), from, ordinal, &widths, available);
    if resized != widths {
        widths = resized;
        for (row, cells) in cells.iter_mut().enumerate() {
            let mut height = 23.4_f32;
            for (column, (galley, content_width, _, code_ranges, math)) in
                cells.iter_mut().enumerate()
            {
                let (job, placements) = table_job(
                    ui,
                    &table.rows[row][column],
                    row == 0,
                    (widths[column] - 17.0).max(1.0),
                );
                *math = placements;
                *galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                let line_height =
                    table_line_height(galley, !code_ranges.is_empty(), !math.is_empty());
                crate::theme::set_line_height(galley, line_height);
                *content_width = galley.size().x;
                height = height.max(galley.size().y);
            }
            heights[row] = height + 9.0;
        }
    }
    let border = ui.visuals().widgets.noninteractive.bg_stroke;
    let mut follow = None;
    egui::ScrollArea::horizontal()
        .id_salt(("reading-table", ordinal))
        .auto_shrink([true, true])
        .show(ui, |ui| {
            let size = egui::vec2(
                widths.iter().sum::<f32>() + 1.0,
                heights.iter().sum::<f32>() + 1.0,
            );
            let (outer, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            crate::ui_probe::record(
                ui.ctx(),
                format!("table:{ordinal}"),
                outer.intersect(ui.clip_rect()),
            );
            let start = outer.min + egui::vec2(0.5, 0.5);
            let mut y = start.y;
            for (row_index, row) in cells.iter().enumerate() {
                let mut x = start.x;
                for (column, (galley, width, links, codes, math)) in row.iter().enumerate() {
                    let Some(&cell_width) = widths.get(column) else {
                        continue;
                    };
                    let cell = egui::Rect::from_min_size(
                        egui::pos2(x, y),
                        egui::vec2(cell_width, heights[row_index]),
                    );
                    if !cell.intersects(ui.clip_rect()) {
                        x += cell_width;
                        continue;
                    }
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("table-cell:{ordinal}:{row_index}:{column}"),
                        cell.intersect(ui.clip_rect()),
                    );
                    let text_x = match table.alignments[column] {
                        pulldown_cmark::Alignment::Center => cell.center().x - width / 2.0,
                        pulldown_cmark::Alignment::Right => cell.right() - 8.5 - width,
                        _ => cell.left() + 8.5,
                    };
                    let position = egui::pos2(text_x, cell.top() + 4.5);
                    for range in codes {
                        let first = galley.pos_from_cursor(CCursor::new(range.start));
                        let last = galley.pos_from_cursor(CCursor::new(range.end));
                        let rect = egui::Rect::from_min_max(
                            position + egui::vec2(first.left() - INLINE_PADDING, 0.0),
                            position + egui::vec2(last.left() + INLINE_PADDING, 23.625),
                        );
                        ui.painter()
                            .rect_filled(rect, 3, ui.visuals().code_bg_color);
                    }
                    let text_rect = egui::Rect::from_min_size(position, galley.size());
                    ui.put(text_rect, egui::Label::new(galley.clone()).selectable(true));
                    for placement in math {
                        let rect = crate::math_inline::paint(ui, galley, position, placement);
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!(
                                "math-table:{ordinal}:{row_index}:{column}:{}",
                                placement.character
                            ),
                            rect.intersect(ui.clip_rect()),
                        );
                    }
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("table-text:{ordinal}:{row_index}:{column}"),
                        text_rect.intersect(ui.clip_rect()),
                    );
                    for (link_index, (range, destination)) in links.iter().enumerate() {
                        let first = galley.pos_from_cursor(CCursor::new(range.start));
                        let last = galley.pos_from_cursor(CCursor::new(range.end));
                        let rect = egui::Rect::from_min_max(
                            position + first.min.to_vec2(),
                            position + last.max.to_vec2(),
                        );
                        let response = ui
                            .interact(
                                rect.intersect(ui.clip_rect()),
                                ui.make_persistent_id((
                                    "table-link",
                                    ordinal,
                                    row_index,
                                    column,
                                    link_index,
                                )),
                                egui::Sense::click(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("table-link:{ordinal}:{row_index}:{column}:{link_index}"),
                            rect,
                        );
                        if crate::theme::link_clicked(&response) {
                            follow = follow_destination(destination, native_links);
                        }
                        if response.hovered()
                            && let Some(target) = follow_destination(destination, native_links)
                        {
                            crate::page_preview::offer(ui, from, &target, rect);
                        }
                    }
                    x += cell_width;
                }
                y += heights[row_index];
            }
            let stroke = border;
            let mut x = start.x;
            for width in widths.iter().chain(std::iter::once(&0.0)) {
                ui.painter()
                    .line_segment([egui::pos2(x, start.y), egui::pos2(x, y)], stroke);
                x += width;
            }
            let mut y = start.y;
            for height in heights.iter().chain(std::iter::once(&0.0)) {
                ui.painter()
                    .line_segment([egui::pos2(start.x, y), egui::pos2(x, y)], stroke);
                y += height;
            }
            let in_hover_card = ui.ctx().data(|data| {
                data.get_temp::<bool>(egui::Id::unique("inside-page-preview"))
                    .unwrap_or(false)
            });
            if !in_hover_card {
                crate::table_layout::handles(ui, from, ordinal, outer, &widths, available);
            }
        });
    follow
}

#[cfg(test)]
#[path = "preview_callout_tests.rs"]
mod callout_tests;

#[cfg(test)]
mod tests {
    use super::{Anchor, Parsed, TableCell, prepare, remember_resolved};
    use eframe::egui;

    #[test]
    fn destaque_entre_precos_nao_mostra_a_marca_crua() {
        let parsed = Parsed::new("R$10 ==hoje== R$20");
        let text: String = parsed
            .blocks
            .iter()
            .flat_map(|block| block.parts.iter().map(|part| part.text.as_str()))
            .collect();
        assert_eq!(text, "R$10 hoje R$20");
    }

    fn texto_e_formulas(note: &str) -> (String, Vec<String>) {
        let parsed = Parsed::new(note);
        let parts = || parsed.blocks.iter().flat_map(|block| &block.parts);
        (
            parts().map(|part| part.text.as_str()).collect(),
            parts()
                .filter_map(|part| part.math.as_ref())
                .map(|math| math.formula.clone())
                .collect(),
        )
    }

    #[test]
    fn preco_escapado_nao_abre_outra_formula() {
        for note in [
            "de R$10 a R$20 ou R$ 30",
            "R$1 a R$2 a R$3 a R$4 a R$5 ou R$ 6",
            "R$10 a R$20 ou R$30 e US$ 40, US$50 ou R$ 60",
        ] {
            assert_eq!(texto_e_formulas(note), (note.to_owned(), vec![]));
        }
        // As fórmulas de verdade continuam, também coladas num preço.
        for (note, formulas) in [
            ("R$10 a R$20 (a$x$) e $y$", vec!["x", "y"]),
            ("$x$ de R$10 a R$20 ou R$ 30 e $y$", vec!["x", "y"]),
        ] {
            assert_eq!(texto_e_formulas(note).1, formulas, "{note:?}");
        }
    }

    #[test]
    fn a_barra_do_preco_nao_aparece_em_codigo_nem_em_endereco() {
        for (note, seen) in [
            (
                r#"R$10 usa `"$1","$2"` e R$20"#,
                r#"R$10 usa "$1","$2" e R$20"#,
            ),
            // A barra que a pessoa escreveu fica.
            (
                r#"R$10 usa `"\$1","$2"` e R$20"#,
                r#"R$10 usa "\$1","$2" e R$20"#,
            ),
        ] {
            assert_eq!(texto_e_formulas(note), (seen.to_owned(), vec![]));
        }
        let note = "R$10 em <https://a.com/x$2/y$3> por R$20";
        let parsed = Parsed::new(note);
        let link = parsed.blocks[0]
            .parts
            .iter()
            .find_map(|part| part.link.as_deref());
        assert_eq!(link, Some("https://a.com/x$2/y$3"));
        assert_eq!(texto_e_formulas(note).0, note.replace(['<', '>'], ""));
    }

    #[test]
    fn a_barra_do_preco_nao_entra_no_cartao_nem_no_titulo() {
        let parsed = Parsed::parse("https://a.com/$1\nhttps://b.com/$2", false, true);
        let urls: Vec<_> = parsed
            .blocks
            .iter()
            .filter_map(|block| block.link_card.as_ref())
            .map(|card| card.url.as_str())
            .collect();
        assert_eq!(urls, ["https://a.com/$1", "https://b.com/$2"]);
        let parsed = Parsed::new("> [!note] De R$10 a R$20\n> corpo");
        let callout = parsed.blocks[0].callout.as_ref().unwrap();
        assert_eq!(callout.model.title, "De R$10 a R$20");
    }

    #[test]
    fn o_sumario_pula_para_um_titulo_com_comentario() {
        let found = |note: &str, anchor: &str| match Anchor::find(note, 0, anchor) {
            Some(Anchor::Heading(index)) => Some(index),
            _ => None,
        };
        let note = "## Prazo %%rever%%";
        assert_eq!(found(note, "Prazo %%rever%%"), Some(0));
        assert_eq!(found(note, "Prazo"), Some(0));
        // O título escondido num comentário não conta.
        let note = "%%\n# Escondido\n%%\n\n# Um\n\n## Prazo %%rever%%\n";
        assert_eq!(found(note, "Prazo %%rever%%"), Some(1));
    }

    #[test]
    fn o_historico_do_resolver_tem_teto() {
        let mut history = Vec::new();
        for number in 0..50 {
            remember_resolved(&mut history, number.to_string(), String::new());
        }
        assert_eq!(history.len(), 20);
        assert_eq!(history[0].0, "30");
    }

    #[test]
    fn markdown_layout_html_breaks_render_in_paragraphs_quotes_and_table_cells() {
        for tag in ["<br>", "<br/>", "<br />", "</br>", "<BR>"] {
            for source in [
                format!("Before{tag}After"),
                format!("> Before{tag}After"),
                format!("| Cell |\n| --- |\n| Before{tag}After |\n"),
            ] {
                let parsed = Parsed::new(&source);
                assert!(!parsed.fallback, "{source} must use the native renderer");
                let rendered: String = parsed
                    .blocks
                    .iter()
                    .flat_map(|block| {
                        if let Some(table) = &block.table {
                            table
                                .rows
                                .iter()
                                .flat_map(|row| row.iter().flat_map(|cell| cell.iter()))
                                .map(|part| part.text.as_str())
                                .collect::<Vec<_>>()
                        } else {
                            block.parts.iter().map(|part| part.text.as_str()).collect()
                        }
                    })
                    .collect();
                assert!(rendered.contains("Before\nAfter"), "{source}: {rendered}");
                assert!(!rendered.contains(tag));
            }
        }
    }

    #[test]
    fn preview_transforms_do_not_rewrite_math_as_links_highlights_or_images() {
        let raw_math = "$[[x]] ==y== ![z](missing.png)$";
        let source = format!("[[Home]] {raw_math} ==outside==\n\n![Outside](outside.png)");
        let (prepared, links) = prepare(&source);
        assert_eq!(links, [("rust-note-0".into(), "Home".into())]);
        let prepared = super::prepare_images(&prepared, |_| Some("file:///resolved.png".into()));
        assert!(prepared.contains(raw_math));
        assert!(prepared.contains("![Outside](<file:///resolved.png>)"));
        let parsed = Parsed::new(&prepared);
        assert!(!parsed.fallback);
        let parts: Vec<_> = parsed
            .blocks
            .iter()
            .flat_map(|block| &block.parts)
            .collect();
        let math = parts.iter().find(|part| part.math.is_some()).unwrap();
        assert_eq!(math.text, raw_math);
        assert_eq!(
            math.math.as_ref().unwrap().formula,
            "[[x]] ==y== ![z](missing.png)"
        );
        assert!(
            parts
                .iter()
                .any(|part| part.text == "outside" && part.highlight.is_some())
        );
    }

    #[test]
    fn reading_math_keeps_surrounding_prose_nested_blocks_and_literal_prices() {
        let source = "Before $x$ after\n\n$$\\frac{a}{b}$$\n\n> [!note]\n> Inline $y$\n>\n> $$z^2$$\n>\n> | Formula |\n> | --- |\n> | $w$ |\n\nAfter $5 and$10.";
        let parsed = Parsed::new(source);
        assert!(!parsed.fallback);
        assert_eq!(
            parsed.blocks[0]
                .parts
                .iter()
                .map(|part| part.text.as_str())
                .collect::<String>(),
            "Before $x$ after"
        );
        assert_eq!(
            parsed.blocks[0]
                .parts
                .iter()
                .filter_map(|part| part.math.as_ref())
                .map(|math| math.formula.as_str())
                .collect::<Vec<_>>(),
            ["x"]
        );
        let display = parsed.blocks[1].math.as_ref().unwrap();
        assert_eq!(display.text, "$$\\frac{a}{b}$$");
        assert_eq!(display.math.as_ref().unwrap().formula, "\\frac{a}{b}");
        let callout = parsed
            .blocks
            .iter()
            .find_map(|block| block.callout.as_ref())
            .unwrap();
        assert!(callout.children.iter().any(|block| {
            block
                .math
                .as_ref()
                .is_some_and(|part| part.math.as_ref().is_some_and(|math| math.formula == "z^2"))
        }));
        let table = callout
            .children
            .iter()
            .find_map(|block| block.table.as_ref())
            .unwrap();
        assert_eq!(table.rows[1][0][0].text, "$w$");
        assert_eq!(table.rows[1][0][0].math.as_ref().unwrap().formula, "w");
        let last = parsed.blocks.last().unwrap();
        assert_eq!(
            last.parts
                .iter()
                .map(|part| part.text.as_str())
                .collect::<String>(),
            "After $5 and$10."
        );
        assert!(last.parts.iter().all(|part| part.math.is_none()));
    }

    #[test]
    fn an_empty_native_mark_is_invisible_and_keeps_the_next_color() {
        let parsed = Parsed::new("Before ==🔵== ==🟣EXISTING== after");
        assert!(!parsed.fallback);
        let parts: Vec<_> = parsed
            .blocks
            .iter()
            .flat_map(|block| &block.parts)
            .collect();
        let visible: String = parts.iter().map(|part| part.text.as_str()).collect();
        assert_eq!(visible, "Before  EXISTING after");
        assert!(parts.iter().any(|part| part.text == "EXISTING"
            && part.native_highlight == Some(rustidian::highlight::NativeColor::Purple)));
    }

    #[test]
    fn reader_resolves_native_color_markers_adjacent_spans_and_literal_code() {
        use rustidian::highlight::NativeColor;
        let source = "==🔵TA====🟣RGE====🔵T== and ==🟡[TARGET](Other.md)== plus `==🔴literal==`";
        let parsed = Parsed::new(source);
        assert!(!parsed.fallback);
        let parts: Vec<_> = parsed
            .blocks
            .iter()
            .flat_map(|block| &block.parts)
            .collect();
        for (text, color) in [
            ("TA", NativeColor::Blue),
            ("RGE", NativeColor::Purple),
            ("T", NativeColor::Blue),
            ("TARGET", NativeColor::Yellow),
        ] {
            assert!(
                parts
                    .iter()
                    .any(|part| part.text == text && part.native_highlight == Some(color)),
                "{text}"
            );
        }
        assert!(parts.iter().any(|part| part.code
            && part.text == "==🔴literal=="
            && part.native_highlight.is_none()));
        assert!(
            parts
                .iter()
                .any(|part| part.text == "TARGET" && part.link.as_deref() == Some("Other.md"))
        );
    }

    #[test]
    fn reader_preserves_code_body_bytes_empty_blocks_and_literal_examples() {
        let source = "Before\r\n\r\n~~~rust\r\nfn main() {\r\n    let s = \"[[No link]] π\";\r\n}\r\n~~~\r\n\r\n~~~text\r\n~~~\r\n\r\nAfter";
        let parsed = Parsed::new(source);
        let code: Vec<_> = parsed
            .blocks
            .iter()
            .filter_map(|block| block.code.as_ref())
            .collect();
        assert_eq!(code.len(), 2);
        assert_eq!(code[0].language, "rust");
        assert_eq!(
            code[0].body,
            "fn main() {\r\n    let s = \"[[No link]] π\";\r\n}\r\n"
        );
        assert_eq!(code[1].body, "");
        assert_eq!(parsed.blocks.first().unwrap().parts[0].text, "Before");
        assert_eq!(parsed.blocks.last().unwrap().parts[0].text, "After");
        let nested = Parsed::new(
            "> ~~~rust\n> fn quoted() {}\n> ~~~\n\n- Item\n\n  ~~~text\n  [[Literal]]\n  ~~~\n",
        );
        let code: Vec<_> = nested
            .blocks
            .iter()
            .filter_map(|block| block.code.as_ref())
            .collect();
        assert_eq!(
            code.iter()
                .map(|code| code.body.as_str())
                .collect::<Vec<_>>(),
            ["fn quoted() {}\n", "[[Literal]]\n"]
        );
        assert!(nested.blocks[0].quote);
        assert_eq!(nested.blocks.last().unwrap().list_depth, 1);
    }

    #[test]
    fn reader_tracks_nested_list_indentation_and_task_content() {
        let parsed = Parsed::new("- Root\n  - Nested\n- [ ] Task\n\nOutside");
        assert!(!parsed.fallback);
        assert_eq!(
            parsed
                .blocks
                .iter()
                .map(|block| block.list_depth)
                .collect::<Vec<_>>(),
            [1, 2, 1, 0]
        );
        assert_eq!(
            parsed.blocks[2]
                .parts
                .iter()
                .map(|part| part.text.as_str())
                .collect::<String>(),
            "Task"
        );
        assert!(parsed.blocks[3].task.is_none());
    }

    #[test]
    fn a_github_readme_header_renders_natively_centred_with_one_row_of_badges() {
        let source = "<div align=\"center\">\n\n<img src=\"logo.png\" alt=\"Skills\" width=\"650\">\n\n<br>\n\n**Do not re-explain.**\n\n[![Skills](https://img.shields.io/badge/skills-19-orange)](#available-skills)\n[![Install](https://img.shields.io/badge/install-npx-green)](#quick-start)\n\n</div>\n\nAfter the header.\n";
        let parsed = Parsed::new(source);
        assert!(
            !parsed.fallback,
            "README layout HTML must not fall back to raw text"
        );
        let text = |block: &super::Block| -> String {
            block.parts.iter().map(|part| part.text.as_str()).collect()
        };
        let logo = parsed
            .blocks
            .iter()
            .find(|block| block.image.as_deref() == Some("logo.png"))
            .unwrap();
        assert!(logo.center && text(logo) == "Skills|650");
        let bold = parsed
            .blocks
            .iter()
            .find(|block| text(block) == "Do not re-explain.")
            .unwrap();
        assert!(bold.center && bold.parts[0].bold);
        let badges = parsed
            .blocks
            .iter()
            .find(|block| {
                block
                    .image
                    .as_deref()
                    .is_some_and(|uri| uri.contains("skills-19"))
            })
            .unwrap();
        assert!(badges.center);
        assert_eq!(badges.image_link.as_deref(), Some("#available-skills"));
        assert_eq!(
            badges.row.len(),
            1,
            "the second badge joins the first one's row"
        );
        assert_eq!(badges.row[0].link.as_deref(), Some("#quick-start"));
        assert!(
            !parsed.blocks.iter().any(|block| text(block).contains('<')),
            "no tag is shown as text"
        );
        let after = parsed.blocks.last().unwrap();
        assert!(
            text(after) == "After the header." && !after.center,
            "centring ends at </div>"
        );
    }

    #[test]
    fn a_centred_html_paragraph_keeps_its_links_and_emphasis() {
        let parsed = Parsed::new(
            "<p align=\"center\"><b>The harness.</b></p>\n\n<p align=\"center\"><a href=\"https://example.com/r\">Releases</a> &middot; <a href=\"docs/GUIDE.md\">Guide</a></p>\n\nPlain <b>bold</b> text.\n\n<table><tr><td>x</td></tr></table>\n",
        );
        assert!(
            parsed.fallback,
            "other HTML, such as a table, still uses the full renderer"
        );
        let parsed = Parsed::new(
            "<p align=\"center\"><b>The harness.</b></p>\n\n<p align=\"center\"><a href=\"https://example.com/r\">Releases</a> &middot; <a href=\"docs/GUIDE.md\">Guide</a></p>\n\nPlain <b>bold</b> text.\n",
        );
        assert!(!parsed.fallback);
        assert!(parsed.blocks[0].center && parsed.blocks[0].parts[0].bold);
        let links = &parsed.blocks[1];
        assert!(links.center);
        let text: String = links.parts.iter().map(|part| part.text.as_str()).collect();
        assert_eq!(text, "Releases · Guide");
        assert_eq!(
            links.parts[0].link.as_deref(),
            Some("https://example.com/r")
        );
        assert_eq!(
            links.parts.last().unwrap().link.as_deref(),
            Some("docs/GUIDE.md")
        );
        let plain = &parsed.blocks[2];
        assert!(!plain.center);
        assert!(
            plain
                .parts
                .iter()
                .any(|part| part.text == "bold" && part.bold)
        );
    }

    #[test]
    fn native_images_preserve_caption_and_neighboring_text() {
        let parsed = Parsed::new("Before\n\n![Caption|180](Assets/image.png)\n\nAfter");
        assert!(!parsed.fallback);
        assert_eq!(parsed.blocks[1].image.as_deref(), Some("Assets/image.png"));
        assert_eq!(parsed.blocks[1].parts[0].text, "Caption|180");
        assert_eq!(parsed.blocks[2].parts[0].text, "After");
    }

    #[test]
    fn reader_applies_weight_and_link_styles_without_leaking_to_the_rest() {
        let parsed = Parsed::new(
            "## Heading\n\n**Bold** plain [link](https://example.com) `code`.\n\n> Quoted\n",
        );
        assert!(!parsed.fallback);
        assert_eq!(parsed.blocks[0].heading, 2);
        let body = &parsed.blocks[1].parts;
        assert!(body[0].bold);
        assert!(!body[1].bold);
        assert!(
            body.iter()
                .any(|part| part.link.as_deref() == Some("https://example.com"))
        );
        assert!(body.iter().any(|part| part.code && part.text == "code"));
        assert!(parsed.blocks[2].quote);
    }

    #[test]
    fn reader_keeps_the_existing_html_renderer_for_complex_blocks() {
        assert!(Parsed::new("<table><tr><td>HTML</td></tr></table>\n").fallback);
        assert!(!Parsed::new("| A | B |\n|---|---|\n| 1 | 2 |\n").fallback);
        assert!(!Parsed::new("![Image](image.png)").fallback);
        assert!(!Parsed::new("```\n**literal**\n```\n").fallback);
    }

    #[test]
    fn compound_inline_styles_keep_the_whole_document_on_the_native_renderer() {
        let parsed = Parsed::new(include_str!("../tests/fixtures/inline-styles.md"));
        assert!(!parsed.fallback);
        let table = parsed
            .blocks
            .iter()
            .find_map(|block| block.table.as_ref())
            .unwrap();
        let header = &table.rows[0][1];
        assert_eq!(
            header
                .iter()
                .map(|part| part.text.as_str())
                .collect::<String>(),
            "DW"
        );
        assert!(header.iter().all(
            |part| part.html.color == Some([43, 122, 75, 255]) && part.html.bold == Some(true)
        ));
        assert!(
            table.rows[1][1]
                .iter()
                .any(|part| part.text == "11h" && part.highlight.is_some())
        );
        assert!(
            table.rows[1][2]
                .iter()
                .any(|part| part.text == "8h" && part.highlight == Some([46, 204, 113, 102]))
        );
        let callout = parsed
            .blocks
            .iter()
            .find_map(|block| block.callout.as_ref())
            .unwrap();
        assert!(
            callout
                .children
                .iter()
                .flat_map(|block| &block.parts)
                .any(|part| part.text == "DW" && part.html.color == Some([43, 122, 75, 255]))
        );
        let nested = callout
            .children
            .iter()
            .find_map(|block| block.table.as_ref())
            .unwrap();
        assert!(
            nested.rows[1][1]
                .iter()
                .any(|part| part.text == "49h" && part.highlight == Some([46, 204, 113, 102]))
        );
        assert!(
            parsed
                .blocks
                .iter()
                .flat_map(|block| &block.parts)
                .any(|part| part.code && part.text.contains("<mark style="))
        );
    }

    #[test]
    fn actual_cell_layout_paints_shared_styles_and_restores_following_text() {
        let cell = TableCell::new(
            "<span style='color:#2b7a4b;font-weight:700'><mark style='background-color:rgba(46,204,113,.4);padding:0.1em 0.2em'>DW</mark></span> plain ==11h==",
        );
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx, true);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = cell.layout(ui, false, 900.0);
            assert_eq!(galley.job.text, "DW plain 11h");
            let styled = &galley.job.sections[0].format;
            assert_eq!(styled.color, egui::Color32::from_rgb(43, 122, 75));
            assert_eq!(
                styled.background,
                egui::Color32::from_rgba_unmultiplied(46, 204, 113, 102)
            );
            assert_eq!(styled.font_id.family, crate::theme::fonts::text("bold"));
            let plain = galley
                .job
                .sections
                .iter()
                .find(|section| {
                    galley.job.text[section.byte_range.start.0..section.byte_range.end.0]
                        .contains("plain")
                })
                .unwrap();
            assert_eq!(plain.format.color, ui.visuals().text_color());
            assert_eq!(plain.format.background, egui::Color32::TRANSPARENT);
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn native_tables_preserve_alignments_styles_links_empty_cells_and_neighboring_code() {
        let (source, links) =
            prepare(&include_str!("../tests/fixtures/table.md").replace("\r\n", "\n"));
        let parsed = Parsed::new(&source);
        assert!(!parsed.fallback);
        assert_eq!(parsed.blocks.len(), 4);
        let table = parsed.blocks[1].table.as_ref().unwrap();
        assert_eq!(
            table.alignments,
            [
                pulldown_cmark::Alignment::Left,
                pulldown_cmark::Alignment::Center,
                pulldown_cmark::Alignment::Right
            ]
        );
        assert_eq!(table.rows.len(), 4);
        assert!(table.rows.iter().all(|row| row.len() == 3));
        assert_eq!(table.rows[0][0][0].text, "Item");
        assert!(table.rows[1][0][0].bold);
        assert!(table.rows[1][1][0].italic);
        assert_eq!(table.rows[2][0][0].text, "Home note");
        assert_eq!(table.rows[2][0][0].link.as_deref(), Some("rust-note-0"));
        assert!(table.rows[2][1][0].code);
        assert_eq!(table.rows[2][2][0].text, "π");
        assert!(table.rows[3][1].is_empty());
        assert_eq!(links[0].1, "Home|Home note");
        assert_eq!(parsed.blocks[2].heading, 2);
        assert_eq!(
            parsed.blocks[3].code.as_ref().unwrap().body,
            "fn main() {\n    let answer: u32 = 42;\n}\n"
        );
        assert!(Parsed::new("| Image |\n| --- |\n| ![Caption](image.png) |\n").fallback);
    }

    #[test]
    fn translates_wiki_links_but_preserves_code_and_unclosed_links() {
        let (text, links) = prepare("[[Folder/Note|Read this]]\n```\n[[Code]]\n```\n[[Unclosed");
        assert!(text.starts_with("[Read this](rust-note-0)"));
        assert!(text.contains("[[Code]]"));
        assert!(text.ends_with("[[Unclosed"));
        assert_eq!(
            links,
            vec![("rust-note-0".into(), "Folder/Note|Read this".into())]
        );
    }

    fn joined(block: &super::Block) -> String {
        block.parts.iter().map(|part| part.text.as_str()).collect()
    }

    #[test]
    fn a_quebra_de_linha_simples_vira_quebra_salvo_strict_line_breaks() {
        let source = "um\ndois\n\n- item\n  segue\n\n> citado\n> outra\n";
        let loose = Parsed::new(source);
        assert_eq!(joined(&loose.blocks[0]), "um\ndois");
        assert_eq!(joined(&loose.blocks[1]), "\u{2022}  item\nsegue");
        assert_eq!(joined(&loose.blocks[2]), "citado\noutra");
        let strict = Parsed::with_breaks(source, true);
        assert_eq!(joined(&strict.blocks[0]), "um dois");
        assert_eq!(joined(&strict.blocks[1]), "\u{2022}  item segue");
        assert_eq!(joined(&strict.blocks[2]), "citado outra");
    }

    #[test]
    fn a_quebra_antes_de_uma_imagem_nao_deixa_linha_vazia() {
        let parsed = Parsed::new("texto\n![a](x.png)\nlegenda\n");
        assert_eq!(joined(&parsed.blocks[0]), "texto");
        assert_eq!(parsed.blocks[1].image.as_deref(), Some("x.png"));
        assert_eq!(joined(&parsed.blocks[2]), " legenda");
    }

    #[test]
    fn iframe_vira_cartao_sem_cair_no_renderizador_reserva() {
        let source = "Antes\n\n<iframe width=\"560\" height=\"315\"\n  src=\"https://www.youtube.com/embed/dQw4w9WgXcQ\" title=\"Aula\"></iframe>\n\nDepois com <iframe src=\"https://exemplo.invalido/v\">nada</iframe> no meio.\n\n> <iframe src=\"https://youtu.be/dQw4w9WgXcQ\"></iframe>\n\n| a |\n|---|\n| <iframe src=\"https://exemplo.invalido/t\"></iframe> |\n";
        let parsed = Parsed::new(source);
        assert!(!parsed.fallback);
        let videos: Vec<_> = parsed
            .blocks
            .iter()
            .filter_map(|block| block.video.as_ref())
            .collect();
        assert_eq!(videos.len(), 3);
        assert_eq!(videos[0].title, "Aula");
        assert_eq!(videos[0].url, "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
        assert_eq!(videos[1].url, "https://exemplo.invalido/v");
        assert!(
            parsed
                .blocks
                .iter()
                .all(|block| !joined(block).contains("nada"))
        );
        let table = parsed
            .blocks
            .iter()
            .find_map(|block| block.table.as_ref())
            .unwrap();
        assert_eq!(
            table.rows[1][0][0].link.as_deref(),
            Some("https://exemplo.invalido/t")
        );
        // Um link solto continua link; um iframe sem endereço web segue a rota de antes.
        let link = Parsed::new("https://youtu.be/dQw4w9WgXcQ\n");
        assert!(link.blocks.iter().all(|block| block.video.is_none()));
        assert!(Parsed::new("<iframe src=\"local.html\"></iframe>\n").fallback);
    }

    #[test]
    fn clicar_no_titulo_do_cartao_pede_o_endereco_do_video() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        egui_extras::install_image_loaders(&ctx);
        let mut document = rustidian::vault::Document::new("nota.md".into());
        document.text =
            "<iframe src=\"https://www.youtube.com/embed/dQw4w9WgXcQ\" title=\"Aula\"></iframe>\n"
                .into();
        let mut tab = rustidian::tab::Tab::new(document);
        let mut cache = egui_commonmark::CommonMarkCache::default();
        let mut frame = |events: Vec<egui::Event>| {
            let mut follow = None;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 700.0),
                )),
                events,
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| {
                follow = super::show(ui, &mut cache, &mut tab, None, None);
            });
            let title = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == "Aula" => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()).center())
                }
                _ => None,
            });
            output.drop_without_applying_deltas();
            (follow, title)
        };
        frame(Vec::new());
        let at = frame(Vec::new()).1.expect("o título do cartão");
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(at), button(true)]);
        let follow = frame(vec![button(false)]).0;
        assert_eq!(
            follow.as_deref(),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
        );
    }

    #[test]
    fn a_leitura_so_prepara_o_texto_de_novo_quando_algo_muda() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let id = egui::Id::unique("prepared");
        let from = std::path::Path::new("nota.md");
        let counted = || super::PREPARATIONS.get();
        let prepared = |text: &str, strict: bool| {
            super::prepared_reading(&ctx, id, None, from, text, strict, false)
        };
        let texts = [
            "",
            "ação 🎉 [[Outra|apelido]] ![[a.png]]\n",
            "---\ntitulo: é\n---\ncorpo [[x]] ==marca==\r\n![i](http://exemplo.invalido/i.png)\r\n",
            "\u{feff}---\na: 1\n---\n$[[não]]$ [[sim]]",
        ];
        for text in texts {
            let (markdown, links) = super::prepare_reading(None, from, text, false);
            let cached = prepared(text, false);
            assert_eq!(
                (&cached.markdown, &cached.links),
                (&markdown, &links),
                "{text:?}"
            );
        }
        let text = texts[1];
        prepared(text, false);
        let before = counted();
        for _ in 0..3 {
            prepared(text, false);
        }
        assert_eq!(counted(), before, "Nada mudou");
        prepared("outro texto", false);
        prepared("outro texto", true);
        assert_eq!(counted(), before + 2, "Texto e quebras de linha invalidam");
        rustidian::assets::allow_remote_image("http://leitura.invalido/nova.png");
        prepared("outro texto", true);
        assert_eq!(counted(), before + 3, "Uma imagem liberada invalida");

        // Dois quadros iguais da Leitura preparam uma vez; editar prepara de novo.
        let mut document = rustidian::vault::Document::new("nota.md".into());
        document.text = "um [[link]]".into();
        let mut tab = rustidian::tab::Tab::new(document);
        let mut cache = egui_commonmark::CommonMarkCache::default();
        let mut frame = |tab: &mut rustidian::tab::Tab| {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                super::show(ui, &mut cache, tab, None, None);
            })
            .drop_without_applying_deltas();
        };
        let before = counted();
        frame(&mut tab);
        frame(&mut tab);
        assert_eq!(counted(), before + 1);
        tab.document.text.push_str(" mais");
        frame(&mut tab);
        assert_eq!(counted(), before + 2);
    }

    #[test]
    fn retains_inline_code_examples_verbatim() {
        let (text, links) = prepare("Write `[[Home]]`, then open [[Home]].");
        assert_eq!(text, "Write `[[Home]]`, then open [Home](rust-note-0).");
        assert_eq!(links.len(), 1);
    }
}
