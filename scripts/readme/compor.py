#!/usr/bin/env python3
"""Monta as telas do README a partir das capturas dos testes `prints_readme`.

Uso: compor.py <capturas> <saida>. Precisa de Pillow. Gera, em português e em inglês, claro e
escuro:
- `simples[-en]-{claro,escuro}.webp`: abrir a pasta, escrever e ver;
- `ferramentas[-en]-{claro,escuro}.webp`: o mosaico das ferramentas.
O terminal do mosaico é desenhado com a saída real do `nota` (`<capturas>/terminal.txt`).
"""
import pathlib
import sys

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

RAIZ = pathlib.Path(__file__).resolve().parents[2]
ESCALA = 2  # pixels por ponto das capturas
LARGURA = 1660
MARGEM = 56
VAO = 44

# Cores da paleta Teal do app (src/palette.rs).
TEMAS = {
    "escuro": {
        "fundo": (16, 20, 22), "borda": (44, 54, 57), "texto": (238, 243, 243),
        "fraco": (150, 168, 170), "destaque": (101, 183, 182), "sobre": (10, 30, 31),
        "chip": (32, 41, 44), "sombra": 150,
    },
    "claro": {
        "fundo": (241, 240, 234), "borda": (218, 216, 206), "texto": (24, 31, 33),
        "fraco": (84, 100, 103), "destaque": (14, 117, 124), "sobre": (255, 255, 255),
        "chip": (255, 255, 255), "sombra": 70,
    },
}

PASSOS = [
    ("passo-1", (0, 0, 348, 375), {
        "pt": ("Abrir a pasta", "Arquivo → Abrir pasta. O cofre do Obsidian serve como está."),
        "en": ("Open the folder", "Arquivo → Abrir pasta. Your Obsidian vault works as it is."),
    }),
    ("passo-2", (0, 34, 460, 529), {
        "pt": ("Escrever", "Markdown comum: a marcação só aparece na linha do cursor."),
        "en": ("Write", "Plain Markdown: the syntax shows only on the cursor line."),
    }),
    ("passo-3", (0, 34, 460, 529), {
        "pt": ("Ver", "Ctrl+E mostra a nota pronta, com callouts, tarefas e links."),
        "en": ("Read", "Ctrl+E shows the finished note: callouts, tasks and links."),
    }),
]

# (captura, recorte em pontos, textos). Proporção dos recortes: 16 por 10.
# O primeiro é o destaque: ocupa a largura toda.
FERRAMENTAS = [
    ("desenho", None, {
        "pt": ("Desenho", "Excalidraw criado e editado no app: setas presas, grupos, molduras, biblioteca, laço e minimapa."),
        "en": ("Drawing", "Excalidraw, created and edited in the app: bound arrows, groups, frames, library, lasso and minimap."),
    }),
    ("grafo", (334, 155, 1280, 746), {
        "pt": ("Grafo", "O cofre inteiro, com grupos, filtros e animação no tempo."),
        "en": ("Graph", "The whole vault, with groups, filters and time playback."),
    }),
    ("quadro", (225, 195, 1115, 751), {
        "pt": ("Quadro", "Cartões vivos de notas, com seções e mapa mental."),
        "en": ("Canvas", "Live note cards, with sections and mind map."),
    }),
    ("tarefas", None, {
        "pt": ("Tarefas", "Atrasadas, de hoje e dos próximos 7 dias, de todas as notas."),
        "en": ("Tasks", "Overdue, today and next 7 days, across all notes."),
    }),
    ("calendario", (350, 40, 1278, 620), {
        "pt": ("Calendário", "Notas diárias, semanais e mensais, com modelos."),
        "en": ("Calendar", "Daily, weekly and monthly notes, with templates."),
    }),
    ("dataview", (352, 120, 992, 520), {
        "pt": ("Dataview", "Tabelas montadas a partir das propriedades das notas."),
        "en": ("Dataview", "Tables built from the properties of your notes."),
    }),
    ("historico", (224, 53, 1056, 573), {
        "pt": ("Histórico", "Versões de cada nota, linha do tempo e restaurar."),
        "en": ("History", "Versions of every note, timeline and restore."),
    }),
    ("terminal", None, {
        "pt": ("Terminal", "`nota`: o mesmo cofre sem tela, para servidor e agentes."),
        "en": ("Terminal", "`nota`: the same vault headless, for servers and agents."),
    }),
    ("mais", None, {
        "pt": ("E mais", "No mesmo programa, sem plugin para instalar."),
        "en": ("And more", "In the same program, with no plugin to install."),
    }),
]

MAIS = {
    "pt": ["Busca no cofre", "Paleta de comandos", "Tela dividida", "Modo foco",
           "Vários cursores", "Propriedades", "Menções sem link", "Modelos",
           "Sync cifrado", "App Android", "Exportar PDF e HTML", "Corretor pt-BR",
           "Fórmulas e Mermaid", "Favoritos"],
    "en": ["Vault search", "Command palette", "Split view", "Focus mode",
           "Multiple cursors", "Properties", "Unlinked mentions", "Templates",
           "Encrypted sync", "Android app", "PDF and HTML export", "pt-BR spell check",
           "Math and Mermaid", "Bookmarks"],
}

TITULOS = {
    "simples": {
        "pt": ("Simples de usar", "Três passos, sem conta e sem importar nada."),
        "en": ("Simple to use", "Three steps, no account, nothing to import."),
    },
    "ferramentas": {
        "pt": ("Muitas ferramentas", "Tudo nativo, dentro do mesmo programa."),
        "en": ("Many tools", "All native, inside the same program."),
    },
}


def fonte(peso, tamanho):
    arquivo = "DejaVuSansMono.ttf" if peso == "Mono" else f"Inter-{peso}.otf"
    return ImageFont.truetype(str(RAIZ / "assets/fonts" / arquivo), tamanho)


def linhas(desenho, texto, letra, largura):
    saida, atual = [], ""
    for palavra in texto.split():
        tentativa = f"{atual} {palavra}".strip()
        if atual and desenho.textlength(tentativa, font=letra) > largura:
            saida.append(atual)
            atual = palavra
        else:
            atual = tentativa
    return saida + [atual]


def mascara(tamanho, raio):
    grande = Image.new("L", (tamanho[0] * 3, tamanho[1] * 3), 0)
    ImageDraw.Draw(grande).rounded_rectangle(
        (0, 0, grande.width - 1, grande.height - 1), radius=raio * 3, fill=255)
    return grande.resize(tamanho, Image.LANCZOS)


def colar_cartao(tela, imagem, posicao, tema, raio=16):
    """A imagem com cantos redondos, sombra e um fio de borda."""
    x, y = posicao
    folga = 48
    sombra = Image.new("RGBA", (imagem.width + 2 * folga, imagem.height + 2 * folga), (0, 0, 0, 0))
    ImageDraw.Draw(sombra).rounded_rectangle(
        (folga, folga + 12, folga + imagem.width, folga + 12 + imagem.height),
        radius=raio, fill=(0, 0, 0, tema["sombra"]))
    sombra = sombra.filter(ImageFilter.GaussianBlur(16))
    tela.alpha_composite(sombra, (x - folga, y - folga))
    tela.paste(imagem, (x, y), mascara(imagem.size, raio))
    ImageDraw.Draw(tela).rounded_rectangle(
        (x - 1, y - 1, x + imagem.width, y + imagem.height), radius=raio + 1,
        outline=tema["borda"], width=2)


def recortar(capturas, nome, caixa, tamanho):
    imagem = Image.open(capturas / f"{nome}.png").convert("RGB")
    caixa = tuple(v * ESCALA for v in caixa)
    if caixa[2] > imagem.width or caixa[3] > imagem.height:
        raise SystemExit(f"recorte {caixa} fora da captura {nome} {imagem.size}")
    return imagem.crop(caixa).resize(tamanho, Image.LANCZOS)


def janela(capturas, nome, tamanho):
    """Só a janela aberta no meio da captura, sem o fundo escurecido: a moldura é a área que tem
    a cor de fundo da janela (a cor mais comum do miolo)."""
    imagem = Image.open(capturas / f"{nome}.png").convert("RGB")
    l, a = imagem.size
    miolo = imagem.crop((l // 4, a * 3 // 8, l * 3 // 4, a * 5 // 8))
    fundo = max(miolo.getcolors(miolo.width * miolo.height))[1]
    diferenca = ImageChops.difference(imagem, Image.new("RGB", imagem.size, fundo))
    r, g, b = diferenca.split()
    igual = ImageChops.lighter(ImageChops.lighter(r, g), b).point(lambda v: 255 if v == 0 else 0)
    caixa = igual.getbbox()
    largura, altura = caixa[2] - caixa[0], caixa[3] - caixa[1]
    certa = largura * tamanho[1] // tamanho[0]
    if not 0.8 * certa <= altura <= 1.25 * certa:
        raise SystemExit(f"janela {largura}x{altura} em {nome}: longe do formato do cartão")
    # O que faltar embaixo é completado com o fundo da própria janela; o que sobrar é cortado.
    saida = Image.new("RGB", (largura, certa), fundo)
    saida.paste(imagem.crop((caixa[0], caixa[1], caixa[2], caixa[1] + min(altura, certa))), (0, 0))
    return saida.resize(tamanho, Image.LANCZOS)


def terminal(capturas, tamanho):
    """Uma janela de terminal com a saída real do `nota`."""
    texto = (capturas / "terminal.txt").read_text(encoding="utf-8").splitlines()
    imagem = Image.new("RGB", tamanho, (13, 17, 20))
    desenho = ImageDraw.Draw(imagem)
    desenho.rectangle((0, 0, tamanho[0], 40), fill=(30, 37, 41))
    for i, cor in enumerate(((237, 106, 94), (245, 191, 79), (98, 197, 84))):
        desenho.ellipse((18 + i * 24, 13, 32 + i * 24, 27), fill=cor)
    letra = fonte("Mono", 19)
    y = 58
    largura = desenho.textlength("m", font=letra)
    colunas = int((tamanho[0] - 44) // largura)
    for linha in texto:
        if y > tamanho[1] - 30:
            break
        if len(linha) > colunas:
            linha = linha[: colunas - 1] + "…"
        if linha.startswith("$ "):
            desenho.text((22, y), "$", font=letra, fill=(101, 183, 182))
            desenho.text((22 + 2 * largura, y), linha[2:], font=letra, fill=(240, 244, 244))
        else:
            desenho.text((22, y), linha, font=letra, fill=(160, 176, 180))
        y += 27
    return imagem


def cartao_mais(tamanho, tema, idioma):
    imagem = Image.new("RGB", tamanho, tema["chip"])
    desenho = ImageDraw.Draw(imagem)
    letra = fonte("SemiBold", 23)
    x, y = 30, 34
    for texto in MAIS[idioma]:
        largura = int(desenho.textlength(texto, font=letra)) + 40
        if x + largura > tamanho[0] - 30:
            x, y = 30, y + 68
        desenho.rounded_rectangle((x, y, x + largura, y + 50), radius=25, fill=tema["fundo"],
                                  outline=tema["borda"], width=2)
        desenho.text((x + 20, y + 25), texto, font=letra, fill=tema["texto"], anchor="lm")
        x += largura + 14
    return imagem


def cabecalho(tela, titulo, subtitulo, tema):
    desenho = ImageDraw.Draw(tela)
    desenho.rounded_rectangle((MARGEM, MARGEM + 2, MARGEM + 10, MARGEM + 98), radius=5,
                              fill=tema["destaque"])
    desenho.text((MARGEM + 34, MARGEM - 8), titulo, font=fonte("Bold", 62), fill=tema["texto"])
    desenho.text((MARGEM + 34, MARGEM + 70), subtitulo, font=fonte("Regular", 30),
                 fill=tema["fraco"])
    return MARGEM + 146


def tela_nova(altura, tema):
    tela = Image.new("RGBA", (LARGURA, altura), (0, 0, 0, 0))
    ImageDraw.Draw(tela).rounded_rectangle((0, 0, LARGURA - 1, altura - 1), radius=36,
                                           fill=tema["fundo"] + (255,), outline=tema["borda"],
                                           width=2)
    return tela


def simples(capturas, tema_nome, idioma):
    tema = TEMAS[tema_nome]
    coluna = (LARGURA - 2 * MARGEM - 2 * VAO) // 3
    foto = (coluna, coluna * 495 // 460)
    altura = 146 + MARGEM + 170 + foto[1] + MARGEM
    tela = tela_nova(altura, tema)
    y = cabecalho(tela, *TITULOS["simples"][idioma], tema)
    desenho = ImageDraw.Draw(tela)
    for i, (nome, caixa, textos) in enumerate(PASSOS):
        x = MARGEM + i * (coluna + VAO)
        titulo, descricao = textos[idioma]
        desenho.ellipse((x, y, x + 64, y + 64), fill=tema["destaque"])
        desenho.text((x + 32, y + 32), str(i + 1), font=fonte("Bold", 34), fill=tema["sobre"],
                     anchor="mm")
        desenho.text((x + 82, y + 32), titulo, font=fonte("Bold", 38), fill=tema["texto"],
                     anchor="lm")
        letra = fonte("Regular", 24)
        for n, linha in enumerate(linhas(desenho, descricao, letra, coluna)[:2]):
            desenho.text((x, y + 86 + n * 34), linha, font=letra, fill=tema["fraco"])
        # A proporção do recorte do passo 1 é um pouco diferente: corta a sobra de baixo.
        largura_recorte = caixa[2] - caixa[0]
        caixa = (caixa[0], caixa[1], caixa[2], caixa[1] + largura_recorte * 495 // 460)
        imagem = recortar(capturas, f"{nome}-{tema_nome}", caixa, foto)
        colar_cartao(tela, imagem, (x, y + 170), tema)
    return tela


def ferramentas(capturas, tema_nome, idioma):
    tema = TEMAS[tema_nome]
    coluna = (LARGURA - 2 * MARGEM - VAO) // 2
    foto = (coluna, coluna * 10 // 16)
    celula = foto[1] + 124
    fileiras = len(FERRAMENTAS) // 2
    destaque = (LARGURA - 2 * MARGEM, (LARGURA - 2 * MARGEM) * 560 // 1176)
    altura = 146 + MARGEM + destaque[1] + 124 + fileiras * celula + MARGEM - 20
    tela = tela_nova(altura, tema)
    y0 = cabecalho(tela, *TITULOS["ferramentas"][idioma], tema)
    desenho = ImageDraw.Draw(tela)
    for i, (nome, caixa, textos) in enumerate(FERRAMENTAS):
        if i == 0:
            x, y, tamanho = MARGEM, y0, destaque
        else:
            x = MARGEM + ((i - 1) % 2) * (coluna + VAO)
            y = y0 + destaque[1] + 124 + ((i - 1) // 2) * celula
            tamanho = foto
        titulo, descricao = textos[idioma]
        if nome == "desenho":
            imagem = Image.open(capturas / f"desenho-mosaico-{tema_nome}.png").convert("RGB")
            imagem = imagem.resize(tamanho, Image.LANCZOS)
        elif nome == "terminal":
            imagem = terminal(capturas, foto)
        elif nome == "mais":
            imagem = cartao_mais(foto, tema, idioma)
        elif nome == "tarefas":
            imagem = janela(capturas, f"tarefas-{tema_nome}", foto)
        elif nome == "calendario" and tema_nome == "escuro":
            imagem = recortar(capturas, "calendario-escuro", caixa, foto)
        else:
            imagem = recortar(capturas, nome, caixa, foto)
        colar_cartao(tela, imagem, (x, y), tema)
        desenho.text((x + 4, y + tamanho[1] + 22), titulo, font=fonte("Bold", 34), fill=tema["texto"])
        letra = fonte("Regular", 23)
        descricao = descricao.replace("`", "")
        desenho.text((x + 4, y + tamanho[1] + 68), linhas(desenho, descricao, letra, tamanho[0])[0],
                     font=letra, fill=tema["fraco"])
    return tela


def main():
    capturas, saida = map(pathlib.Path, sys.argv[1:3])
    saida.mkdir(parents=True, exist_ok=True)
    for nome, montar in (("simples", simples), ("ferramentas", ferramentas)):
        for idioma in ("pt", "en"):
            for tema in ("claro", "escuro"):
                sufixo = "" if idioma == "pt" else f"-{idioma}"
                arquivo = saida / f"{nome}{sufixo}-{tema}.webp"
                montar(capturas, tema, idioma).save(arquivo, quality=90, method=6)
                print(f"{arquivo.name}: {arquivo.stat().st_size // 1024} KB")


if __name__ == "__main__":
    main()
