#!/usr/bin/env python3
"""A faixa de capa do README: camadas de notas, links entre elas e o logo atual, desenhada à mão
em SVG, em claro e escuro, em português e inglês.

Uso: capa.py [saida] (o padrão é docs/images/readme). Precisa de Pillow só para reduzir o logo
(o desenho dele não muda) e embuti-lo: um SVG mostrado como imagem não pode buscar outro arquivo.
"""
import base64
import io
import pathlib
import sys

from PIL import Image

RAIZ = pathlib.Path(__file__).resolve().parents[2]
LOGO = RAIZ / "docs/brand/themes/signature.png"
LARGURA, ALTURA = 1280, 400
FONTE = "Inter, 'Segoe UI', system-ui, -apple-system, Helvetica, Arial, sans-serif"

TEMAS = {
    "escuro": dict(
        fundo1="#101517", fundo2="#1d272a", ponto="#2a363a", cartao="#1b2326", fundo_cartao="#151c1e",
        borda="#33413f", traco="#3b4a4e", texto="#eef3f3", fraco="#96a8aa", destaque="#65b7b6",
        rosa="#fa766b", ouro="#f2a93b", azul="#8ed0f6", verde="#92ca80", sombra="0.45",
    ),
    "claro": dict(
        fundo1="#fbfaf6", fundo2="#e9ece5", ponto="#d5d8d0", cartao="#ffffff", fundo_cartao="#f4f3ee",
        borda="#d8d6cc", traco="#d6dbd8", texto="#181f21", fraco="#546467", destaque="#0e757c",
        rosa="#b10f4b", ouro="#a86a00", azul="#3e4296", verde="#2d683a", sombra="0.14",
    ),
}

TEXTOS = {
    "pt": dict(
        lema="Notas em Markdown, nativo em Rust.", sub="Seus arquivos, suas pastas, sem conta.",
        chips=["Windows", "Linux", "Android", "servidor"], nota="Caderno", tarefa="rever a lição",
        nos=["Ideias", "Física", "Viagem", "Loja"],
    ),
    "en": dict(
        lema="Markdown notes, native in Rust.", sub="Your files, your folders, no account.",
        chips=["Windows", "Linux", "Android", "server"], nota="Notebook", tarefa="review lesson",
        nos=["Ideas", "Physics", "Travel", "Shop"],
    ),
}


def logo_embutido():
    imagem = Image.open(LOGO).convert("RGBA").resize((320, 320), Image.LANCZOS)
    memoria = io.BytesIO()
    imagem.save(memoria, "PNG", optimize=True)
    return "data:image/png;base64," + base64.b64encode(memoria.getvalue()).decode("ascii")


def linha(x, y, largura, cor, altura=7):
    return f'<rect x="{x}" y="{y}" width="{largura}" height="{altura}" rx="{altura / 2}" fill="{cor}"/>'


def cartao(x, y, largura, altura, giro, t, miolo):
    cx, cy = x + largura / 2, y + altura / 2
    return (
        f'<g transform="rotate({giro} {cx} {cy})">'
        f'<rect x="{x}" y="{y}" width="{largura}" height="{altura}" rx="14" fill="{t["cartao"]}" '
        f'stroke="{t["borda"]}" stroke-width="1.5" filter="url(#sombra)"/>{miolo}</g>'
    )


def no(x, y, raio, cor, rotulo, t):
    return (
        f'<circle cx="{x}" cy="{y}" r="{raio + 6}" fill="{cor}" opacity="0.18"/>'
        f'<circle cx="{x}" cy="{y}" r="{raio}" fill="{cor}"/>'
        f'<text x="{x}" y="{y + raio + 22}" text-anchor="middle" font-size="15" '
        f'fill="{t["fraco"]}">{rotulo}</text>'
    )


def ligacao(x1, y1, x2, y2, cor, curva=60, opacidade=0.75):
    return (
        f'<path d="M{x1} {y1} C{x1 + curva} {y1} {x2 - curva} {y2} {x2} {y2}" fill="none" '
        f'stroke="{cor}" stroke-width="2" stroke-linecap="round" opacity="{opacidade}"/>'
    )


def desenhar(tema, idioma, logo):
    t, x = TEMAS[tema], TEXTOS[idioma]
    p = []
    p.append(
        f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" '
        f'width="{LARGURA}" height="{ALTURA}" viewBox="0 0 {LARGURA} {ALTURA}" '
        f'font-family="{FONTE}" role="img" aria-label="Rustidian. {x["lema"]} {x["sub"]}">'
        f'<defs><linearGradient id="fundo" x1="0" y1="0" x2="1" y2="1">'
        f'<stop offset="0" stop-color="{t["fundo1"]}"/><stop offset="1" stop-color="{t["fundo2"]}"/>'
        f'</linearGradient>'
        f'<pattern id="pontos" width="26" height="26" patternUnits="userSpaceOnUse">'
        f'<circle cx="2" cy="2" r="1.3" fill="{t["ponto"]}"/></pattern>'
        f'<radialGradient id="brilho"><stop offset="0" stop-color="{t["rosa"]}" stop-opacity="0.22"/>'
        f'<stop offset="1" stop-color="{t["rosa"]}" stop-opacity="0"/></radialGradient>'
        f'<filter id="sombra" x="-20%" y="-20%" width="140%" height="150%">'
        f'<feDropShadow dx="0" dy="10" stdDeviation="12" flood-color="#000" '
        f'flood-opacity="{t["sombra"]}"/></filter></defs>'
        f'<rect width="{LARGURA}" height="{ALTURA}" rx="24" fill="url(#fundo)"/>'
        f'<rect width="{LARGURA}" height="{ALTURA}" rx="24" fill="url(#pontos)" opacity="0.7"/>'
        f'<circle cx="150" cy="190" r="190" fill="url(#brilho)"/>'
    )

    # O logo e o nome.
    p.append(f'<image x="62" y="108" width="160" height="160" xlink:href="{logo}"/>')
    p.append(
        f'<text x="250" y="178" font-size="82" font-weight="700" letter-spacing="-1.5" '
        f'textLength="368" lengthAdjust="spacingAndGlyphs" fill="{t["texto"]}">Rustidian</text>'
        f'<text x="253" y="222" font-size="24" font-weight="600" fill="{t["destaque"]}">{x["lema"]}</text>'
        f'<text x="253" y="254" font-size="20" fill="{t["fraco"]}">{x["sub"]}</text>'
    )
    cx = 253
    for chip in x["chips"]:
        largura = 26 + 9 * len(chip)
        p.append(
            f'<rect x="{cx}" y="276" width="{largura}" height="32" rx="16" fill="{t["cartao"]}" '
            f'stroke="{t["borda"]}"/><text x="{cx + largura / 2}" y="297" text-anchor="middle" '
            f'font-size="15" fill="{t["texto"]}">{chip}</text>'
        )
        cx += largura + 10

    # Os links, por baixo dos cartões.
    p.append(ligacao(960, 196, 1122, 84, t["destaque"]))
    p.append(ligacao(968, 236, 1168, 214, t["ouro"], 70))
    p.append(ligacao(930, 296, 1110, 330, t["verde"], 70))
    p.append(ligacao(1128, 84, 1172, 214, t["traco"], 40, 1))
    p.append(ligacao(1172, 218, 1112, 330, t["traco"], -40, 1))
    p.append(ligacao(742, 118, 692, 58, t["azul"], -50))

    # As camadas de notas: a de trás, a do meio e a da frente.
    atras = "".join(linha(792, 74 + i * 22, w, t["traco"]) for i, w in enumerate((180, 220, 150, 205)))
    p.append(cartao(772, 44, 268, 232, 9, t, atras))
    meio = linha(756, 92, 120, t["ouro"], 11) + "".join(
        linha(756, 126 + i * 24, w, t["traco"]) for i, w in enumerate((196, 160, 214, 132, 190)))
    p.append(cartao(736, 66, 260, 270, -8, t, meio))
    frente = (
        f'<text x="782" y="128" font-size="26" font-weight="700" fill="{t["texto"]}">'
        f'<tspan fill="{t["rosa"]}"># </tspan>{x["nota"]}</text>'
        + linha(782, 148, 208, t["traco"])
        + linha(782, 168, 140, t["traco"])
        + f'<rect x="782" y="185" width="{34 + 11 * len(x["nos"][0])}" height="28" rx="8" '
          f'fill="{t["destaque"]}" opacity="0.16"/>'
        + f'<text x="792" y="205" font-size="17" fill="{t["destaque"]}">[[{x["nos"][0]}]]</text>'
        + linha(782, 228, 186, t["traco"])
        + f'<rect x="782" y="250" width="18" height="18" rx="5" fill="{t["destaque"]}"/>'
        + f'<path d="M786 259 l4 4 l7 -8" fill="none" stroke="{t["cartao"]}" stroke-width="2.5" '
          f'stroke-linecap="round" stroke-linejoin="round"/>'
        + f'<text x="812" y="265" font-size="16" fill="{t["fraco"]}">{x["tarefa"]}</text>'
        + f'<rect x="782" y="282" width="18" height="18" rx="5" fill="none" stroke="{t["fraco"]}" '
          f'stroke-width="1.8"/>'
        + linha(812, 287, 118, t["traco"])
    )
    p.append(cartao(758, 84, 262, 240, -1.5, t, frente))

    for px, py, r, cor in ((1228, 112, 5, t["fraco"]), (1058, 36, 4, t["fraco"]), (1224, 300, 6, t["rosa"])):
        p.append(f'<circle cx="{px}" cy="{py}" r="{r}" fill="{cor}" opacity="0.8"/>')
    p.append(ligacao(1134, 80, 1228, 112, t["traco"], 30, 1))
    p.append(ligacao(1124, 76, 1058, 36, t["traco"], -20, 1))
    p.append(ligacao(1176, 224, 1224, 300, t["traco"], 20, 1))
    # Os nós do grafo.
    p.append(no(1128, 80, 13, t["destaque"], x["nos"][0], t))
    p.append(no(1176, 214, 16, t["ouro"], x["nos"][1], t))
    p.append(no(1112, 330, 11, t["verde"], x["nos"][2], t))
    p.append(no(688, 52, 9, t["azul"], x["nos"][3], t))
    p.append("</svg>\n")
    return "".join(p)


def main():
    saida = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else RAIZ / "docs/images/readme"
    saida.mkdir(parents=True, exist_ok=True)
    logo = logo_embutido()
    for idioma in ("pt", "en"):
        for tema in TEMAS:
            sufixo = "" if idioma == "pt" else f"-{idioma}"
            arquivo = saida / f"capa{sufixo}-{tema}.svg"
            arquivo.write_text(desenhar(tema, idioma, logo), encoding="utf-8", newline="\n")
            print(f"{arquivo.name}: {arquivo.stat().st_size // 1024} KB")


if __name__ == "__main__":
    main()
