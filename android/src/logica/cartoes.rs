//! Cartão de link (sem Dioxus): a linha de parágrafo que é só um endereço `http(s)` vira um
//! cartão. Nada é buscado na internet: título, serviço e cor saem do próprio texto do link.

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

use super::markdown::{escapar, url_web};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cartao {
    /// Já conferido por `url_web`.
    pub url: String,
    pub titulo: String,
    /// `Serviço · tipo`, ou o servidor.
    pub sub: String,
    /// A letra do quadrado.
    pub letra: char,
    /// A classe da cor do quadrado (lista fixa).
    pub cor: &'static str,
}

impl Cartao {
    /// O HTML do cartão; `indice` é o lugar do endereço em `Pagina::alvos`.
    pub fn html(&self, indice: usize) -> String {
        format!(
            "<a class=\"cartao-link\" role=\"link\" tabindex=\"0\" data-a=\"{indice}\"><span class=\"cartao-letra {}\">{}</span><span class=\"cartao-textos\"><span class=\"cartao-titulo\">{}</span><span class=\"cartao-sub\">{}</span></span></a>\n",
            self.cor,
            escapar(&self.letra.to_string()),
            escapar(&self.titulo),
            escapar(&self.sub),
        )
    }
}

/// Os cartões de um parágrafo em que TODA linha é um link sozinho; senão `None`.
pub fn do_paragrafo(paragrafo: &str) -> Option<Vec<Cartao>> {
    let mut cartoes = Vec::new();
    for linha in paragrafo.lines() {
        let linha = linha.trim();
        // A barra no fim é só a quebra de linha do Markdown.
        let linha = linha.strip_suffix('\\').unwrap_or(linha).trim_end();
        if linha.is_empty() {
            continue;
        }
        let (url, titulo) = link_sozinho(linha)?;
        cartoes.push(cartao(url, titulo));
    }
    (!cartoes.is_empty()).then_some(cartoes)
}

fn endereco_cru(s: &str) -> Option<String> {
    let minusculo = s.to_ascii_lowercase();
    ((minusculo.starts_with("http://") || minusculo.starts_with("https://"))
        && !s.contains(|c: char| c.is_whitespace() || c == '<' || c == '>'))
    .then(|| url_web(s))
    .flatten()
}

/// `https://…`, `<https://…>` ou `[texto](https://…)`: (endereço, texto do link).
fn link_sozinho(linha: &str) -> Option<(String, Option<String>)> {
    if let Some(url) = endereco_cru(linha) {
        return Some((url, None));
    }
    if let Some(dentro) = linha.strip_prefix('<').and_then(|l| l.strip_suffix('>')) {
        return endereco_cru(dentro).map(|u| (u, None));
    }
    if !linha.starts_with('[') || linha.starts_with("[[") || !linha.ends_with(')') {
        return None;
    }
    let mut destino = None;
    let mut fechado = false;
    let mut texto = String::new();
    for (evento, faixa) in Parser::new_ext(linha, Options::ENABLE_STRIKETHROUGH).into_offset_iter()
    {
        match evento {
            Event::Start(Tag::Paragraph) | Event::End(TagEnd::Paragraph) => {}
            Event::Start(Tag::Link {
                link_type: LinkType::Inline,
                dest_url,
                ..
            }) if destino.is_none() && faixa == (0..linha.len()) => {
                destino = Some(dest_url.to_string())
            }
            Event::End(TagEnd::Link) if destino.is_some() && !fechado => fechado = true,
            // Antes ou depois do link não pode haver nada.
            _ if destino.is_none() || fechado => return None,
            Event::Text(t) | Event::Code(t) => texto.push_str(&t),
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough)
            | Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {}
            _ => return None,
        }
    }
    if !fechado {
        return None;
    }
    let url = url_web(&destino?)?;
    let texto = texto.trim();
    Some((url, (!texto.is_empty()).then(|| texto.to_string())))
}

/// (servidor em minúsculas, sem usuário nem porta; caminho). A `\` vale como `/`, como no
/// navegador: `https://a.com\@b.com` é o servidor `a.com`.
pub fn servidor_e_caminho(url: &str) -> (String, String) {
    let sem_esquema = url.split_once("://").map_or(url, |(_, r)| r);
    let fim = sem_esquema
        .find(['/', '\\', '?', '#'])
        .unwrap_or(sem_esquema.len());
    let (autoridade, resto) = sem_esquema.split_at(fim);
    let servidor = autoridade.rsplit('@').next().unwrap_or(autoridade);
    let servidor = match servidor.rsplit_once(':') {
        Some((s, porta)) if porta.bytes().all(|b| b.is_ascii_digit()) => s,
        _ => servidor,
    };
    let caminho = resto.split(['?', '#']).next().unwrap_or("");
    (
        servidor.trim_end_matches('.').to_ascii_lowercase(),
        caminho.replace('\\', "/"),
    )
}

/// Um servidor comprido demais mostra o **fim**, que é o que diz de quem é o site.
pub fn encurtar_servidor(servidor: &str) -> String {
    let n = servidor.chars().count();
    if n <= 60 {
        return servidor.to_string();
    }
    let fim: String = servidor.chars().skip(n - 59).collect();
    format!("…{fim}")
}

/// O servidor é `dominio` ou um subdomínio de verdade dele.
fn e_de(servidor: &str, dominio: &str) -> bool {
    servidor
        .strip_suffix(dominio)
        .is_some_and(|antes| antes.is_empty() || (antes.len() > 1 && antes.ends_with('.')))
}

/// (serviço, tipo, letra, cor) para os sites conhecidos.
fn servico(
    servidor: &str,
    caminho: &str,
) -> Option<(&'static str, Option<&'static str>, char, &'static str)> {
    let partes: Vec<&str> = caminho.split('/').filter(|p| !p.is_empty()).collect();
    let primeira = partes.first().copied().unwrap_or("");
    let em = |dominio: &str| e_de(servidor, dominio);
    let mapa = Some(("Google Maps", Some("lugar"), 'M', "cor-telha"));
    // Os mais específicos primeiro.
    if em("drive.google.com") {
        let tipo = match (primeira, partes.get(1).copied()) {
            ("file", _) => Some("arquivo"),
            ("drive", Some("folders")) => Some("pasta"),
            _ => None,
        };
        return Some(("Google Drive", tipo, 'D', "cor-verde"));
    }
    if em("docs.google.com") {
        return Some(match primeira {
            "document" => ("Google Docs", Some("documento"), 'D', "cor-azul"),
            "spreadsheets" => ("Google Drive", Some("planilha"), 'P', "cor-verde"),
            "presentation" => ("Google Drive", Some("apresentação"), 'A', "cor-ambar"),
            "forms" => ("Google Drive", Some("formulário"), 'F', "cor-roxo"),
            _ => ("Google Drive", None, 'D', "cor-verde"),
        });
    }
    if em("forms.gle") {
        return Some(("Google Drive", Some("formulário"), 'F', "cor-roxo"));
    }
    if em("calendar.google.com") {
        return Some(("Google Agenda", None, 'A', "cor-azul"));
    }
    let do_google = matches!(
        servidor,
        "google.com" | "www.google.com" | "google.com.br" | "www.google.com.br" | "goo.gl"
    );
    if em("maps.google.com") || em("maps.app.goo.gl") || (do_google && primeira == "maps") {
        return mapa;
    }
    if em("gist.github.com") {
        return Some(("GitHub", Some("gist"), 'G', "cor-roxo"));
    }
    if em("github.com") {
        let tipo = match (partes.len(), partes.get(2).copied()) {
            (0, _) => None,
            (1, _) => Some("perfil"),
            (2, _) => Some("repositório"),
            (_, Some("issues")) => Some("issue"),
            (_, Some("pull")) => Some("pull request"),
            (_, Some("blob")) => Some("arquivo"),
            _ => None,
        };
        return Some(("GitHub", tipo, 'G', "cor-roxo"));
    }
    if em("gitlab.com") {
        let tipo = (partes.len() >= 2).then_some("projeto");
        return Some(("GitLab", tipo, 'G', "cor-ambar"));
    }
    if em("figma.com") {
        let tipo = match primeira {
            "file" | "design" => Some("design"),
            "board" => Some("quadro"),
            "proto" => Some("protótipo"),
            _ => None,
        };
        return Some(("Figma", tipo, 'F', "cor-roxo"));
    }
    if em("notion.so") || em("notion.site") {
        return Some(("Notion", Some("página"), 'N', "cor-cinza"));
    }
    if em("trello.com") {
        let tipo = match primeira {
            "b" => Some("quadro"),
            "c" => Some("cartão"),
            _ => None,
        };
        return Some(("Trello", tipo, 'T', "cor-azul"));
    }
    if em("dropbox.com") {
        return Some(("Dropbox", None, 'D', "cor-azul"));
    }
    if em("onedrive.live.com") || em("1drv.ms") {
        return Some(("OneDrive", None, 'O', "cor-azul"));
    }
    if em("spotify.com") {
        let tipo = match primeira {
            "track" => Some("música"),
            "album" => Some("álbum"),
            "playlist" => Some("playlist"),
            "episode" => Some("episódio"),
            "show" => Some("podcast"),
            "artist" => Some("artista"),
            _ => None,
        };
        return Some(("Spotify", tipo, 'S', "cor-verde"));
    }
    if em("vimeo.com") {
        return Some(("Vimeo", Some("vídeo"), 'V', "cor-azul"));
    }
    if em("loom.com") {
        return Some(("Loom", Some("vídeo"), 'L', "cor-roxo"));
    }
    if em("miro.com") {
        return Some(("Miro", Some("quadro"), 'M', "cor-ambar"));
    }
    if em("canva.com") {
        return Some(("Canva", Some("design"), 'C', "cor-azul"));
    }
    if em("slack.com") {
        return Some(("Slack", None, 'S', "cor-roxo"));
    }
    if em("discord.gg") {
        return Some(("Discord", Some("convite"), 'D', "cor-roxo"));
    }
    if em("discord.com") {
        return Some(("Discord", None, 'D', "cor-roxo"));
    }
    if em("chat.whatsapp.com") {
        return Some(("WhatsApp", Some("grupo"), 'W', "cor-verde"));
    }
    if em("wa.me") || em("whatsapp.com") {
        return Some(("WhatsApp", None, 'W', "cor-verde"));
    }
    if em("instagram.com") {
        let tipo = match primeira {
            "p" => Some("publicação"),
            "reel" => Some("reel"),
            "" => None,
            _ => Some("perfil"),
        };
        return Some(("Instagram", tipo, 'I', "cor-rosa"));
    }
    if em("wikipedia.org") {
        return Some(("Wikipédia", Some("artigo"), 'W', "cor-cinza"));
    }
    None
}

fn cartao(url: String, titulo: Option<String>) -> Cartao {
    let titulo = titulo.unwrap_or_else(|| {
        match url.get(..8) {
            Some(p) if p.eq_ignore_ascii_case("https://") => &url[8..],
            _ => &url,
        }
        .to_string()
    });
    let (servidor, caminho) = servidor_e_caminho(&url);
    let (sub, letra, cor) = match servico(&servidor, &caminho) {
        Some((nome, Some(tipo), letra, cor)) => (format!("{nome} · {tipo}"), letra, cor),
        Some((nome, None, letra, cor)) => (nome.to_string(), letra, cor),
        None => {
            let letra = servidor
                .strip_prefix("www.")
                .unwrap_or(&servidor)
                .chars()
                .find(|c| c.is_alphanumeric())
                .and_then(|c| c.to_uppercase().next())
                .unwrap_or('#');
            (encurtar_servidor(&servidor), letra, "cor-cinza")
        }
    };
    Cartao {
        url,
        titulo,
        sub,
        letra,
        cor,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn um(linha: &str) -> Cartao {
        let mut c = do_paragrafo(linha).unwrap_or_else(|| panic!("sem cartão: {linha:?}"));
        assert_eq!(c.len(), 1);
        c.remove(0)
    }

    #[test]
    fn as_tres_formas_de_link_sozinho() {
        let c = um("https://exemplo.com/a_b?q=1");
        assert_eq!(c.titulo, "exemplo.com/a_b?q=1");
        assert_eq!((c.sub.as_str(), c.letra), ("exemplo.com", 'E'));
        assert_eq!(um("<https://exemplo.com>").titulo, "exemplo.com");
        assert_eq!(um("HTTPS://Exemplo.com").titulo, "Exemplo.com");
        assert_eq!(um("http://exemplo.com").titulo, "http://exemplo.com");
        let c = um("[Orçamento da **reforma** 🦀](https://docs.google.com/spreadsheets/d/x)");
        assert_eq!(c.titulo, "Orçamento da reforma 🦀");
        assert_eq!((c.sub.as_str(), c.letra), ("Google Drive · planilha", 'P'));
        assert_eq!(um("  [](https://a.com)  ").titulo, "a.com");
        assert_eq!(um("[a](https://a.com \"t\")\\").titulo, "a");
    }

    #[test]
    fn linha_com_mais_coisa_nao_vira_cartao() {
        for texto in [
            "",
            "veja https://a.com",
            "https://a.com aqui",
            "[a](https://a.com) e mais",
            "[a](https://a.com)[b](https://b.com)",
            "[a](https://a.com)\ntexto",
            "texto\nhttps://a.com",
            "![a](https://a.com/x.png)",
            "[![a](https://a.com/x.png)](https://a.com)",
            "[a](javascript:alert(1))",
            "[a](nota.md)",
            "[[https://a.com]]",
            "javascript:alert(1)",
            "ftp://a.com",
            "https://",
            "[a][ref]",
            "<https://a.com> <https://b.com>",
            "**https://a.com**",
        ] {
            assert_eq!(do_paragrafo(texto), None, "{texto:?}");
        }
        let varios = do_paragrafo("https://a.com\r\n[b](https://b.com)\n").unwrap();
        assert_eq!(varios.len(), 2);
    }

    #[test]
    fn servico_so_pelo_servidor_exato_ou_subdominio() {
        for (url, sub) in [
            (
                "https://drive.google.com/drive/folders/x",
                "Google Drive · pasta",
            ),
            (
                "https://docs.google.com/document/d/x",
                "Google Docs · documento",
            ),
            ("https://www.google.com/maps/place/x", "Google Maps · lugar"),
            ("https://maps.app.goo.gl/x", "Google Maps · lugar"),
            ("https://calendar.google.com/x", "Google Agenda"),
            ("https://github.com/a/rustidian", "GitHub · repositório"),
            ("https://pt.wikipedia.org/wiki/x", "Wikipédia · artigo"),
            ("https://open.spotify.com/track/x", "Spotify · música"),
            ("https://usuario@github.com:443/a", "GitHub · perfil"),
            ("https://youtube.com/watch?v=x", "youtube.com"),
            (
                "https://docs.google.com.golpe.com/document",
                "docs.google.com.golpe.com",
            ),
            (
                "https://golpedocs.google.com.br/document",
                "golpedocs.google.com.br",
            ),
            ("https://falsogithub.com/a/b", "falsogithub.com"),
            ("https://github.com@evil.com/a", "evil.com"),
            ("https://evil.com\\@github.com/a", "evil.com"),
            ("https://evil.com/github.com", "evil.com"),
            ("https://evil.com?u=https://github.com", "evil.com"),
            ("https://.github.com/a", ".github.com"),
        ] {
            assert_eq!(um(url).sub, sub, "{url}");
        }
    }

    #[test]
    fn servidor_comprido_mostra_o_fim() {
        let longo = format!("https://docs.google.com.{}.golpe.com/x", "a".repeat(100));
        let sub = um(&longo).sub;
        assert!(sub.starts_with('…') && sub.ends_with(".golpe.com"), "{sub}");
        assert_eq!(sub.chars().count(), 60);
        let justo = "é".repeat(60);
        assert_eq!(encurtar_servidor(&justo), justo);
    }

    #[test]
    fn texto_do_cartao_sai_escapado() {
        let c = um("[a \"b\" & 'c'](https://a.com/\"><script>)");
        let html = c.html(0);
        assert!(html.contains("a &quot;b&quot; &amp; &#39;c&#39;"), "{html}");
        assert!(!html.contains("<script"), "{html}");
        let html = um("https://a.com/\"onx=1&y").html(0);
        assert!(html.contains("a.com/&quot;onx=1&amp;y"), "{html}");
        assert_eq!(do_paragrafo("[<img src=x onerror=1>](https://a.com)"), None);
    }
}
