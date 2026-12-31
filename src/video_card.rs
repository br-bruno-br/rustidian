//! Cartão de vídeo na Leitura: um `<iframe src="http…">` vira título e endereço clicáveis, no
//! lugar de mandar a nota inteira para o renderizador reserva. Nada do HTML é executado.
//!
//! Com "imagens remotas" ligada, um vídeo do YouTube ganha a miniatura (pelo carregador de imagem
//! do egui, atrás da mesma guarda) e o título e o canal pelo oEmbed público, pedidos numa thread e
//! guardados em memória por ID. Desligada, nenhum pedido vai à rede. A descrição do vídeo não é
//! buscada: exigiria uma chave de API.

use crate::theme::space;
use eframe::egui;
use rustidian::html_layout::{Token, decode, tokens};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

const THUMBNAIL_WIDTH: f32 = 320.0;
/// Pedidos de título ao mesmo tempo; o resto espera um deles acabar.
const MAX_LOADING: usize = 4;
const MAX_OEMBED_BYTES: u64 = 64 * 1024;
const MAX_TITLE: usize = 200;

/// Um vídeo (ou outra página) que um `<iframe>` mostraria.
#[derive(Clone, Debug, PartialEq)]
pub struct Video {
    /// O endereço que o clique abre.
    pub url: String,
    /// O atributo `title` do iframe, ou o endereço.
    pub title: String,
    /// O ID, quando é um vídeo do YouTube.
    pub youtube: Option<String>,
}

/// Um trecho de um bloco de HTML que tem iframe.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Video(Video),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub title: String,
    pub channel: String,
}

/// O ID de um vídeo do YouTube em `/embed/ID`, `shorts/ID`, `youtu.be/ID` ou `watch?v=ID`.
pub fn youtube_id(url: &str) -> Option<&str> {
    let (_, rest) = url.split_once("://")?;
    let (host, path) = rest.split_once('/')?;
    let path = path.split('#').next().unwrap_or("");
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let mut segments = path.split('/');
    let id = match host.to_ascii_lowercase().as_str() {
        "youtu.be" => segments.next(),
        "youtube.com"
        | "www.youtube.com"
        | "m.youtube.com"
        | "music.youtube.com"
        | "youtube-nocookie.com"
        | "www.youtube-nocookie.com" => match segments.next() {
            Some("embed" | "shorts") => segments.next(),
            Some("watch") => query.split('&').find_map(|pair| pair.strip_prefix("v=")),
            _ => None,
        },
        _ => None,
    }?;
    // `embed/videoseries` é uma lista de reprodução, com o mesmo tamanho de um ID.
    (id.len() == 11
        && id != "videoseries"
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')))
    .then_some(id)
}

/// O cartão de um `src`; só `http` e `https` (e `//`, que vira `https`).
pub fn video(src: &str, title: Option<&str>) -> Option<Video> {
    let src = src.trim();
    let lower = src.to_ascii_lowercase();
    let address = if lower.starts_with("https://") || lower.starts_with("http://") {
        src.to_owned()
    } else if src.starts_with("//") {
        format!("https:{src}")
    } else {
        return None;
    };
    if address.chars().any(char::is_control) {
        return None;
    }
    let youtube = youtube_id(&address).map(str::to_owned);
    let url = match &youtube {
        Some(id) => format!("https://www.youtube.com/watch?v={id}"),
        None => address,
    };
    let title: String = title
        .unwrap_or("")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_TITLE)
        .collect();
    Some(Video {
        title: if title.is_empty() { url.clone() } else { title },
        url,
        youtube,
    })
}

/// Se o HTML tem uma etiqueta `<iframe`.
pub fn has_frame(html: &str) -> bool {
    html.as_bytes()
        .windows(7)
        .any(|window| window.eq_ignore_ascii_case(b"<iframe"))
}

/// Uma etiqueta `<iframe src=…>` solta no meio de um parágrafo.
pub fn inline_frame(tag: &str) -> Option<Video> {
    match tokens(tag).first()? {
        Token::Tag(tag) if tag.name == "iframe" && !tag.closing => {
            video(tag.attribute("src")?, tag.attribute("title"))
        }
        _ => None,
    }
}

pub fn closes_frame(tag: &str) -> bool {
    matches!(tokens(tag).first(), Some(Token::Tag(tag)) if tag.name == "iframe" && tag.closing)
}

fn push_text(pieces: &mut Vec<Piece>, text: &mut String) {
    let words = decode(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !words.is_empty() {
        pieces.push(Piece::Text(words));
    }
    text.clear();
}

/// Um bloco de HTML com iframes e, no máximo, texto e etiquetas de embrulho. `None` quando há
/// outra coisa (ou um iframe sem endereço web): aí o bloco segue a rota de HTML de antes.
pub fn html_block(html: &str) -> Option<Vec<Piece>> {
    let mut pieces = Vec::new();
    let mut text = String::new();
    let mut inside = false;
    let mut found = false;
    for token in tokens(html) {
        match token {
            Token::Comment(_) => {}
            // O que fica dentro do iframe é o texto para quem não o vê.
            Token::Text(range) if !inside => text.push_str(&html[range]),
            Token::Text(_) => {}
            Token::Tag(tag) if tag.name == "iframe" => {
                if tag.closing {
                    inside = false;
                } else if !inside {
                    push_text(&mut pieces, &mut text);
                    pieces.push(Piece::Video(video(
                        tag.attribute("src")?,
                        tag.attribute("title"),
                    )?));
                    found = true;
                    inside = !html[tag.range.clone()].ends_with("/>");
                }
            }
            Token::Tag(_) if inside => {}
            Token::Tag(tag) => match tag.name.as_str() {
                "div" | "p" | "center" | "figure" | "figcaption" => {
                    push_text(&mut pieces, &mut text);
                }
                "span" => {}
                "br" => text.push(' '),
                _ => return None,
            },
        }
    }
    push_text(&mut pieces, &mut text);
    found.then_some(pieces)
}

pub fn thumbnail_url(id: &str) -> String {
    format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")
}

pub fn oembed_url(id: &str) -> String {
    let watch = format!("https://www.youtube.com/watch?v={id}");
    format!(
        "https://www.youtube.com/oembed?url={}&format=json",
        percent_encoding::utf8_percent_encode(&watch, percent_encoding::NON_ALPHANUMERIC)
    )
}

/// O título e o canal numa resposta do oEmbed.
pub fn parse_oembed(bytes: &[u8]) -> Option<Meta> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let field = |name: &str| -> String {
        value
            .get(name)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim()
            .chars()
            .take(MAX_TITLE)
            .collect()
    };
    let title = field("title");
    (!title.is_empty()).then(|| Meta {
        title,
        channel: field("author_name"),
    })
}

/// O título e o canal do cartão: os do oEmbed quando vieram; senão o título do iframe (ou o
/// endereço), sem canal.
pub fn texts<'a>(video: &'a Video, meta: Option<&'a Meta>) -> (&'a str, Option<&'a str>) {
    match meta {
        Some(meta) => (
            &meta.title,
            (!meta.channel.is_empty()).then_some(meta.channel.as_str()),
        ),
        None => (&video.title, None),
    }
}

/// Rede só com "imagens remotas" ligada; nos testes, nunca.
fn network_allowed(id: &str) -> bool {
    !cfg!(test) && rustidian::assets::remote_image_allowed(&thumbnail_url(id))
}

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .max_redirects(0)
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|error| error.to_string())?;
    response
        .body_mut()
        .with_config()
        .limit(MAX_OEMBED_BYTES)
        .read_to_vec()
        .map_err(|error| error.to_string())
}

enum Entry {
    Loading(mpsc::Receiver<Option<Meta>>),
    Done(Option<Meta>),
}

type Cache = Arc<Mutex<HashMap<String, Entry>>>;

/// O título e o canal do vídeo, se já chegaram; senão pede numa thread, que acorda a tela.
fn metadata(ctx: &egui::Context, id: &str) -> Option<Meta> {
    let cache = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Cache>(egui::Id::unique("video-card-metadata"))
            .clone()
    });
    let mut entries = cache.lock().unwrap_or_else(|error| error.into_inner());
    // Recolhe as respostas de todos, mesmo de cartões que já saíram da tela.
    let mut loading = 0;
    for entry in entries.values_mut() {
        if let Entry::Loading(receiver) = entry {
            match receiver.try_recv() {
                Ok(meta) => *entry = Entry::Done(meta),
                Err(mpsc::TryRecvError::Disconnected) => *entry = Entry::Done(None),
                Err(mpsc::TryRecvError::Empty) => loading += 1,
            }
        }
    }
    match entries.get(id) {
        Some(Entry::Done(meta)) => return meta.clone(),
        Some(Entry::Loading(_)) => return None,
        None => {}
    }
    if loading < MAX_LOADING {
        let (sender, receiver) = mpsc::channel();
        let url = oembed_url(id);
        let ctx = ctx.clone();
        // Se a thread não subir, o canal fecha e o cartão fica sem título.
        let _ = std::thread::Builder::new()
            .name("video-oembed".into())
            .spawn(move || {
                let _ = sender.send(fetch(&url).ok().and_then(|bytes| parse_oembed(&bytes)));
                ctx.request_repaint();
            });
        entries.insert(id.to_owned(), Entry::Loading(receiver));
    }
    None
}

/// Desenha o cartão; o `bool` diz se o clique pede para abrir o endereço.
pub fn show(ui: &mut egui::Ui, video: &Video) -> (egui::Response, bool) {
    let online = video.youtube.as_deref().filter(|id| network_allowed(id));
    let meta = online.and_then(|id| metadata(ui.ctx(), id));
    let (title, channel) = texts(video, meta.as_ref());
    let mut clicked = false;
    let frame = egui::Frame::NONE
        .fill(ui.visuals().code_bg_color)
        .corner_radius(7)
        .inner_margin(space::margin(space::L, space::M))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = space::XS;
            if let Some(id) = online {
                let width = ui.available_width().min(THUMBNAIL_WIDTH);
                let thumbnail = ui
                    .add(
                        egui::Image::new(thumbnail_url(id))
                            .max_width(width)
                            .alt_text(title)
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                clicked |= crate::theme::link_clicked(&thumbnail);
            }
            let link = ui
                .add(egui::Link::new(egui::RichText::new(title).underline()))
                .on_hover_text(&video.url);
            clicked |= crate::theme::link_clicked(&link);
            if let Some(channel) = channel {
                ui.weak(channel);
            }
            if title != video.url {
                let address = ui
                    .add(
                        egui::Label::new(egui::RichText::new(&video.url).small().weak())
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                clicked |= crate::theme::link_clicked(&address);
            }
        });
    (frame.response, clicked)
}

/// Um servidor comprido demais perde o começo, não o fim: o fim é o que diz de quem é o site.
fn keep_end(ui: &egui::Ui, text: &str, size: f32) -> String {
    let font = egui::FontId::proportional(size);
    let width = ui.available_width();
    let fits = |shown: &str| {
        let galley =
            ui.painter()
                .layout_no_wrap(shown.to_owned(), font.clone(), egui::Color32::WHITE);
        galley.size().x <= width
    };
    if text.chars().nth(300).is_none() && fits(text) {
        return text.to_owned();
    }
    // Um nome de servidor tem no máximo 253 caracteres.
    let mut starts: Vec<usize> = text
        .char_indices()
        .rev()
        .take(300)
        .map(|(at, _)| at)
        .collect();
    starts.reverse();
    let first = starts.partition_point(|&at| !fits(&format!("…{}", &text[at..])));
    let start = starts.get(first).copied().unwrap_or(text.len());
    format!("…{}", &text[start..])
}

/// O cartão de um link sozinho na linha: letra do serviço, título, serviço e "Abrir". Nada é
/// buscado na internet. Devolve `true` no clique.
pub fn link_card(ui: &mut egui::Ui, card: &rustidian::blocks::LinkCard) -> (egui::Response, bool) {
    let frame = egui::Frame::NONE
        .fill(ui.visuals().code_bg_color)
        .corner_radius(7)
        .inner_margin(space::margin(space::M, space::M))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::M;
                let size = crate::theme::document_size(ui, 36.0);
                let (square, _) =
                    ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
                let [red, green, blue] = card.color;
                ui.painter()
                    .rect_filled(square, 7.0, egui::Color32::from_rgb(red, green, blue));
                ui.painter().text(
                    square.center(),
                    egui::Align2::CENTER_CENTER,
                    card.letter,
                    egui::FontId::new(size * 0.5, crate::theme::fonts::text("bold")),
                    egui::Color32::WHITE,
                );
                let open = rustidian::i18n::t("Open");
                let small = crate::theme::document_size(ui, 14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(
                        egui::RichText::new(format!("{open} ↗")).size(small).weak(),
                    ));
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&card.title)
                                    .family(crate::theme::fonts::text("semibold"))
                                    .size(crate::theme::document_size(ui, 16.0)),
                            )
                            .truncate(),
                        );
                        let caption = keep_end(ui, &card.caption, small);
                        ui.add(
                            egui::Label::new(egui::RichText::new(caption).size(small).weak())
                                .truncate(),
                        );
                    });
                });
            });
        });
    let response = ui.interact(
        frame.response.rect,
        ui.scope_id().with("link-card"),
        egui::Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &card.title));
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(&card.url);
    crate::ui_probe::record(ui.ctx(), format!("link-card:{}", card.url), response.rect);
    let open = crate::theme::link_clicked(&response);
    (response, open)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "dQw4w9WgXcQ";

    #[test]
    fn o_id_do_youtube_sai_das_quatro_formas() {
        for url in [
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?start=30",
            "https://youtube.com/shorts/dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "https://www.youtube.com/watch?feature=x&v=dQw4w9WgXcQ#t=2",
        ] {
            assert_eq!(youtube_id(url), Some(ID), "{url}");
        }
        for url in [
            "https://www.youtube.com/embed/videoseries?list=abc",
            "https://www.youtube.com/channel/dQw4w9WgXcQ",
            "https://exemplo.invalido/embed/dQw4w9WgXcQ",
            "https://youtu.be",
            "https://youtu.be/curto",
        ] {
            assert_eq!(youtube_id(url), None, "{url}");
        }
    }

    #[test]
    fn so_endereco_web_vira_cartao() {
        let found = video("//www.youtube.com/embed/dQw4w9WgXcQ", None).unwrap();
        assert_eq!(found.url, "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
        assert_eq!(found.title, found.url);
        assert_eq!(found.youtube.as_deref(), Some(ID));
        let other = video("http://exemplo.invalido/v", Some("  Uma\n aula ")).unwrap();
        assert_eq!(other.url, "http://exemplo.invalido/v");
        assert_eq!(other.title, "Uma aula");
        for src in [
            "javascript:alert(1)",
            "file:///c:/x",
            "data:text/html,x",
            "v.mp4",
            "",
        ] {
            assert_eq!(video(src, None), None, "{src}");
        }
    }

    #[test]
    fn o_bloco_de_html_le_a_etiqueta_em_varias_linhas() {
        let html = "<div>\n<iframe width=\"560\" height=\"315\"\n src=\"https://www.youtube.com/embed/dQw4w9WgXcQ\"\n title=\"Meu vídeo\" frameborder=\"0\" allowfullscreen>sem suporte</iframe>\n</div>\nLegenda &amp; fim\n";
        let pieces = html_block(html).unwrap();
        assert_eq!(pieces.len(), 2, "{pieces:?}");
        assert!(matches!(&pieces[0], Piece::Video(video) if video.title == "Meu vídeo"));
        assert_eq!(pieces[1], Piece::Text("Legenda & fim".into()));
        assert_eq!(
            html_block("<table><iframe src=\"https://a.invalido/\"></iframe></table>"),
            None
        );
        assert_eq!(html_block("<iframe></iframe>"), None, "sem endereço");
        assert_eq!(html_block("<div></div>"), None);
    }

    #[test]
    fn o_oembed_da_o_titulo_e_o_canal_sem_rede() {
        let meta =
            parse_oembed(br#"{"title":"Aula 1","author_name":"Canal","type":"video","width":200}"#)
                .unwrap();
        assert_eq!(
            meta,
            Meta {
                title: "Aula 1".into(),
                channel: "Canal".into()
            }
        );
        assert_eq!(parse_oembed(b"Not Found"), None);
        assert_eq!(parse_oembed(b"{}"), None);
        let card = video("https://youtu.be/dQw4w9WgXcQ", Some("Do iframe")).unwrap();
        assert_eq!(texts(&card, None), ("Do iframe", None));
        assert_eq!(texts(&card, Some(&meta)), ("Aula 1", Some("Canal")));
        assert_eq!(
            oembed_url(ID),
            "https://www.youtube.com/oembed?url=https%3A%2F%2Fwww%2Eyoutube%2Ecom%2Fwatch%3Fv%3DdQw4w9WgXcQ&format=json"
        );
        assert!(!network_allowed(ID), "nos testes a rede fica desligada");
    }
}
