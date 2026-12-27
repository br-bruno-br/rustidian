//! A pintura do desenho em SVG (a exportação). Recebe as mesmas primitivas que a tela pinta.
//! Função pura: quem lê as imagens do disco e escolhe o destino é `exportar`.

use super::cena::Alinhamento;
use super::desenho::{Cor, Fonte, Imagem, Pintura, Prim, Texto};
use crate::i18n::t;

/// A folga em volta do desenho, em unidades do desenho.
const MARGEM: f64 = 10.0;

/// O desenho como um documento SVG. `imagem` devolve o `href` (um `data:`) de cada fonte; `None`
/// vira uma caixa com o aviso, e endereço da web nunca entra no arquivo como imagem.
pub fn para_svg(
    pintura: &Pintura,
    fundo: Cor,
    imagem: &dyn Fn(&Fonte) -> Option<String>,
) -> String {
    let (x, y, largura, altura) = pintura.caixa.map_or((0.0, 0.0, 100.0, 100.0), |c| {
        (
            c.x0 - MARGEM,
            c.y0 - MARGEM,
            c.largura() + 2.0 * MARGEM,
            c.altura() + 2.0 * MARGEM,
        )
    });
    let mut svg = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" \
         width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\">\n",
        num(largura),
        num(altura),
        num(x),
        num(y),
        num(largura),
        num(altura)
    );
    if fundo.a > 0 {
        svg.push_str(&format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{}/>\n",
            num(x),
            num(y),
            num(largura),
            num(altura),
            pintado("fill", fundo)
        ));
    }
    for item in &pintura.itens {
        for prim in &item.prims {
            match prim {
                Prim::Area { pontos, cor } => svg.push_str(&format!(
                    "<polygon points=\"{}\"{}/>\n",
                    lista(pontos),
                    pintado("fill", *cor)
                )),
                Prim::Traco {
                    pontos,
                    fechado,
                    espessura,
                    cor,
                } => svg.push_str(&format!(
                    "<{} points=\"{}\" fill=\"none\"{} stroke-width=\"{}\" \
                     stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n",
                    if *fechado { "polygon" } else { "polyline" },
                    lista(pontos),
                    pintado("stroke", *cor),
                    num(*espessura)
                )),
                Prim::Texto(texto) => escrever_texto(&mut svg, texto),
                Prim::Imagem(img) => escrever_imagem(&mut svg, img, imagem),
            }
        }
    }
    svg.push_str("</svg>\n");
    svg
}

fn escrever_texto(svg: &mut String, texto: &Texto) {
    let ancora = match texto.alinhamento {
        Alinhamento::Esquerda => "start",
        Alinhamento::Centro => "middle",
        Alinhamento::Direita => "end",
    };
    let familia = if texto.mono {
        "DejaVu Sans Mono, monospace"
    } else {
        "Inter, sans-serif"
    };
    for (i, linha) in texto.linhas.iter().enumerate() {
        if linha.is_empty() {
            continue;
        }
        // A linha de base fica a 80% do corpo, com a folga da altura da linha repartida.
        let base = texto.y
            + i as f64 * texto.altura_linha
            + (texto.altura_linha - texto.tamanho) / 2.0
            + texto.tamanho * 0.8;
        svg.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" font-family=\"{familia}\" font-size=\"{}\" \
             text-anchor=\"{ancora}\" xml:space=\"preserve\"{}{}>{}</text>\n",
            num(texto.x),
            num(base),
            num(texto.tamanho),
            pintado("fill", texto.cor),
            giro(texto.angulo, texto.centro),
            escapar(linha)
        ));
    }
}

fn escrever_imagem(svg: &mut String, img: &Imagem, imagem: &dyn Fn(&Fonte) -> Option<String>) {
    let centro = img.centro();
    let Some(href) = imagem(&img.fonte) else {
        let cinza = Cor::rgb(0x86, 0x8e, 0x96);
        svg.push_str(&format!(
            "<polygon points=\"{}\" fill=\"none\"{}/>\n",
            lista(&img.cantos()),
            pintado("stroke", cinza)
        ));
        let rotulo = match &img.fonte {
            Fonte::Web(url) => url.clone(),
            Fonte::Equacao(latex) => latex.clone(),
            _ => t("Image not found").to_owned(),
        };
        svg.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" font-family=\"Inter, sans-serif\" font-size=\"12\" \
             text-anchor=\"middle\"{}>{}</text>\n",
            num(centro[0]),
            num(centro[1]),
            pintado("fill", cinza),
            escapar(&rotulo)
        ));
        return;
    };
    let href = escapar(&href);
    let [u0, v0, u1, v1] = img.uv;
    let angulo = img.angulo.to_degrees();
    let (sx, sy) = (
        if img.espelho_x { -1 } else { 1 },
        if img.espelho_y { -1 } else { 1 },
    );
    svg.push_str(&format!(
        "<g transform=\"rotate({} {cx} {cy}) translate({cx} {cy}) scale({sx} {sy}) \
         translate({} {})\" opacity=\"{}\">",
        num(angulo),
        num(-centro[0]),
        num(-centro[1]),
        num(img.opacidade),
        cx = num(centro[0]),
        cy = num(centro[1]),
    ));
    let caixa = format!(
        "x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
        num(img.x),
        num(img.y),
        num(img.largura),
        num(img.altura)
    );
    if img.uv == [0.0, 0.0, 1.0, 1.0] {
        svg.push_str(&format!(
            "<image {caixa} preserveAspectRatio=\"none\" href=\"{href}\"/>"
        ));
    } else {
        // Recorte: um SVG de dentro que mostra só o pedaço pedido da imagem (de 0 a 1).
        svg.push_str(&format!(
            "<svg {caixa} viewBox=\"{u0} {v0} {} {}\" preserveAspectRatio=\"none\">\
             <image x=\"0\" y=\"0\" width=\"1\" height=\"1\" preserveAspectRatio=\"none\" \
             href=\"{href}\"/></svg>",
            u1 - u0,
            v1 - v0
        ));
    }
    svg.push_str("</g>\n");
}

fn giro(angulo: f64, centro: [f64; 2]) -> String {
    if angulo == 0.0 {
        return String::new();
    }
    format!(
        " transform=\"rotate({} {} {})\"",
        num(angulo.to_degrees()),
        num(centro[0]),
        num(centro[1])
    )
}

/// `fill="#rrggbb"` (ou `stroke`), com a opacidade quando a cor não é opaca.
fn pintado(atributo: &str, cor: Cor) -> String {
    let mut saida = format!(" {atributo}=\"#{:02x}{:02x}{:02x}\"", cor.r, cor.g, cor.b);
    if cor.a < 255 {
        saida.push_str(&format!(
            " {atributo}-opacity=\"{}\"",
            num(f64::from(cor.a) / 255.0)
        ));
    }
    saida
}

fn lista(pontos: &[[f64; 2]]) -> String {
    pontos
        .iter()
        .map(|p| format!("{},{}", num(p[0]), num(p[1])))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Um número curto: até duas casas, sem zeros à toa; o que não é finito vira 0.
fn num(valor: f64) -> String {
    if !valor.is_finite() {
        return "0".to_owned();
    }
    let texto = format!("{valor:.2}");
    let texto = texto.trim_end_matches('0').trim_end_matches('.');
    if texto == "-0" {
        "0".to_owned()
    } else {
        texto.to_owned()
    }
}

/// Texto seguro para XML: escapa os cinco caracteres e tira os de controle que o XML não aceita.
fn escapar(texto: &str) -> String {
    let mut saida = String::with_capacity(texto.len());
    for c in texto.chars() {
        match c {
            '&' => saida.push_str("&amp;"),
            '<' => saida.push_str("&lt;"),
            '>' => saida.push_str("&gt;"),
            '"' => saida.push_str("&quot;"),
            '\'' => saida.push_str("&apos;"),
            '\t' | '\n' | '\r' => saida.push(c),
            c if c < ' ' || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => saida.push(c),
        }
    }
    saida
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excalidraw::desenho::{cor_de_fundo, pintar};
    use crate::excalidraw::{Cena, Envelope};

    fn svg_de(texto: &str, imagem: &dyn Fn(&Fonte) -> Option<String>) -> String {
        let envelope = Envelope::ler(texto).unwrap();
        let cena = Cena::de(&envelope).unwrap();
        para_svg(
            &pintar(&cena, envelope.modo, false),
            cor_de_fundo(&cena),
            imagem,
        )
    }

    #[test]
    fn todos_os_tipos_saem_como_svg() {
        let svg = svg_de(amostra!("todos-os-tipos.excalidraw.md"), &|_| None);
        assert!(svg.starts_with("<?xml") && svg.trim_end().ends_with("</svg>"));
        for pedaco in ["<polygon", "<polyline", "<text", ">Moldura</text>"] {
            assert!(svg.contains(pedaco), "{pedaco} em {svg}");
        }
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
    }

    #[test]
    fn a_imagem_entra_como_data_e_sem_ela_fica_o_aviso() {
        let texto = amostra!("com-imagem.excalidraw.md");
        let com = svg_de(texto, &|fonte| {
            matches!(fonte, Fonte::Cofre(_)).then(|| "data:image/png;base64,AAAA".to_owned())
        });
        assert!(com.contains("<image ") && com.contains("data:image/png;base64,AAAA"));
        let sem = svg_de(texto, &|_| None);
        assert!(!sem.contains("<image ") && sem.contains("Imagem não encontrada"));
    }

    #[test]
    fn texto_e_numeros_seguros() {
        assert_eq!(escapar("a<b & \"c\"\u{1}"), "a&lt;b &amp; &quot;c&quot;");
        assert_eq!(num(1.0), "1");
        assert_eq!(num(1.256), "1.26");
        assert_eq!(num(-0.001), "0");
        assert_eq!(num(f64::NAN), "0");
    }
}
