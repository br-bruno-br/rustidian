#!/usr/bin/env python3
"""Gráficos SVG "o nosso contra o original" a partir do `medicoes.json` do `medir.py`.

Uso: graficos.py <medicoes.json> <saida> [--readme README.md README.en.md]
Só a biblioteca padrão. Cada linha é desenhada contra o original valendo 100%, num eixo só, com o
valor medido ao lado de cada barra. Onde o nosso é maior, a linha leva o triângulo e o texto.
Com `--readme`, reescreve a tabela completa entre os marcadores `<!-- medicoes:inicio -->` e
`<!-- medicoes:fim -->`, para nenhum número ser copiado à mão.
"""
import argparse
import html
import json
import pathlib
import re

FONTE = "Inter, 'Segoe UI', system-ui, -apple-system, Helvetica, Arial, sans-serif"
LARGURA = 900
ROTULO = 318  # onde as barras começam
PLOTE = 360  # comprimento de 120%
TEMAS = {
    "claro": dict(fundo="#ffffff", borda="#d8dee4", texto="#191919", fraco="#666666",
                  nosso="#257de0", original="#f47230", guia="#d8dee4", aviso="#b87900",
                  realce="#fff6df"),
    "escuro": dict(fundo="#161b22", borda="#30363d", texto="#efefef", fraco="#9c9c9c",
                   nosso="#338ced", original="#e76624", guia="#30363d", aviso="#d28e05",
                   realce="#2b2414"),
}

# (chave no medicoes.json, rótulo pt, rótulo en)
PAINEIS = {
    "editor": {
        "pt": ("Editor: tempo de CPU por quadro", "menor é melhor"),
        "en": ("Editor: CPU time per frame", "lower is better"),
        "grupos": [
            (("Digitando", "Typing"), [
                ("editor repetido 20 blocos: digitando", "Nota de 20 blocos", "20-block note"),
                ("editor repetido 200 blocos: digitando", "Nota de 200 blocos", "200-block note"),
                ("editor repetido 500 blocos: digitando", "Nota de 500 blocos", "500-block note"),
                ("nota grande 564 KB: digitando", "Nota grande, 564 KB", "Big note, 564 KB"),
            ]),
            (("Parado (quadro sem mudança)", "Idle (frame with no change)"), [
                ("editor repetido 20 blocos: parado", "Nota de 20 blocos", "20-block note"),
                ("editor repetido 200 blocos: parado", "Nota de 200 blocos", "200-block note"),
                ("editor repetido 500 blocos: parado", "Nota de 500 blocos", "500-block note"),
                ("nota grande 564 KB: parado", "Nota grande, 564 KB", "Big note, 564 KB"),
            ]),
            (("Primeiro quadro, sem cache", "First frame, cold"), [
                ("editor repetido 500 blocos: 1o quadro frio", "Nota de 500 blocos", "500-block note"),
                ("nota grande 564 KB: 1o quadro frio", "Nota grande, 564 KB", "Big note, 564 KB"),
            ]),
        ],
    },
    "cofre": {
        "pt": ("Cofre, busca, links e explorador", "menor é melhor"),
        "en": ("Vault, search, links and explorer", "lower is better"),
        "grupos": [
            (("Cofre de 5000 notas", "Vault of 5000 notes"), [
                ("cofre 5000: abrir/indexar", "Abrir o cofre (sem foto do índice)", "Open vault (no index snapshot)"),
                ("cofre 5000: busca \"connected\"", "Primeira busca: “connected”", "First search: “connected”"),
                ("cofre 5000: busca \"note 04999\"", "Busca repetida: “note 04999”", "Repeated search: “note 04999”"),
                ("cofre 5000: busca \"你好\"", "Busca repetida: “你好”", "Repeated search: “你好”"),
                ("cofre 5000: busca \"absent_query_zzzz\"", "Busca repetida: termo que não existe", "Repeated search: absent term"),
                ("cofre: parse de markdown 104 KB", "Ler Markdown de 104 KB", "Parse 104 KB of Markdown"),
            ]),
            (("Backlinks, 2000 notas", "Backlinks, 2000 notes"), [
                ("backlinks 2000: indexar", "Indexar", "Index"),
                ("backlinks 2000: primeira consulta", "Primeira consulta", "First query"),
            ]),
            (("Explorador de arquivos, por quadro", "File explorer, per frame"), [
                ("explorador 100 notas: ui", "100 notas", "100 notes"),
                ("explorador 1000 notas: ui", "1000 notas", "1000 notes"),
                ("explorador 5000 notas: ui", "5000 notas", "5000 notes"),
            ]),
        ],
    },
    "memoria": {
        "pt": ("Memória de pico e tamanho", "menor é melhor"),
        "en": ("Peak memory and size", "lower is better"),
        "grupos": [
            (("Memória de pico de cada medição", "Peak memory of each benchmark"), [
                ("memória de pico: editor_repeated", "Editor, blocos repetidos", "Editor, repeated blocks"),
                ("memória de pico: editor_diverse", "Editor, blocos variados", "Editor, diverse blocks"),
                ("memória de pico: editor_bignote", "Editor, nota grande", "Editor, big note"),
                ("memória de pico: vault", "Cofre de 5000 notas", "Vault of 5000 notes"),
                ("memória de pico: backlink", "Backlinks", "Backlinks"),
                ("memória de pico: explorer", "Explorador", "Explorer"),
            ]),
            (("Programa", "Program"), [
                ("tamanho do binário release", "Binário release (Linux)", "Release binary (Linux)"),
            ]),
        ],
    },
}

TEXTOS = {
    "pt": dict(nosso="este fork", original="original", mais_lento="mais lento", mais_pesado="mais memória",
               maior="maior", base="Barra: proporção do original (= 100%). Medição de CPU em Linux no CI, sem GPU ({cpu}).",
               base2="Mediana de {rodadas} rodadas intercaladas. O original é o commit b13bc9d, só compilado e executado."),
    "en": dict(nosso="this fork", original="upstream", mais_lento="slower", mais_pesado="more memory",
               maior="larger", base="Bar: share of upstream (= 100%). CPU measurement on Linux in CI, no GPU ({cpu}).",
               base2="Median of {rodadas} interleaved runs. Upstream is commit b13bc9d, only built and executed."),
}


def numero(valor, idioma):
    if valor >= 100:
        texto = f"{valor:,.0f}".replace(",", " ")
    elif valor >= 10:
        texto = f"{valor:.1f}"
    else:
        texto = f"{valor:.2f}"
    return texto.replace(".", ",") if idioma == "pt" else texto


def com_unidade(valor, unidade, idioma):
    unidade = unidade.replace("/quadro", "").replace("us", "µs")
    if unidade == "µs" and valor >= 1000:
        valor, unidade = valor / 1000, "ms"
    return f"{numero(valor, idioma)} {unidade}"


def diferenca(linha, lado="original"):
    return (linha["nosso"]["mediana"] / linha[lado]["mediana"] - 1) * 100


def acima(valor):
    """Acima do original, mesmo que por uma fração: a linha é destacada e não some no arredondamento."""
    return round(valor, 1) > 0


def por_cento(valor, idioma):
    if acima(valor) and valor < 0.5:
        texto = f"{valor:+.1f}%"
        return texto.replace(".", ",") if idioma == "pt" else texto
    return f"{valor:+.0f}%"


def pior_em(linha, textos):
    if linha["unidade"] == "MB":
        return textos["maior"] if "binário" in linha["medida"] else textos["mais_pesado"]
    return textos["mais_lento"]


def barra(x, y, comprimento, altura, cor):
    """Barra com a ponta de dados arredondada e a base reta."""
    comprimento = max(comprimento, 3)
    r = min(4, comprimento / 2)
    return (f'<path d="M{x} {y}h{comprimento - r:.1f}a{r} {r} 0 0 1 {r} {r}v{altura - 2 * r}'
            f'a{r} {r} 0 0 1 -{r} {r}h-{comprimento - r:.1f}z" fill="{cor}"/>')


def texto(x, y, conteudo, cor, tamanho=14, peso=400, ancora="start", halo=None):
    # O halo da cor do fundo mantém o número legível quando a linha dos 100% passa por ele.
    halo = f'stroke="{halo}" stroke-width="4" paint-order="stroke" ' if halo else ""
    return (f'<text x="{x:.0f}" y="{y}" font-size="{tamanho}" font-weight="{peso}" fill="{cor}" '
            f'{halo}text-anchor="{ancora}">{html.escape(conteudo)}</text>')


def painel(nome, idioma, tema, linhas, dados):
    t, x = TEMAS[tema], TEXTOS[idioma]
    definicao = PAINEIS[nome]
    titulo, sentido = definicao[idioma]
    corpo = [texto(24, 36, titulo, t["texto"], 19, 700), texto(24, 58, sentido, t["fraco"], 13)]
    # A legenda, no alto à direita.
    for i, (chave, cor) in enumerate((("nosso", t["nosso"]), ("original", t["original"]))):
        lx = 640 + i * 130
        corpo.append(f'<rect x="{lx}" y="26" width="12" height="12" rx="3" fill="{cor}"/>')
        corpo.append(texto(lx + 18, 37, x[chave], t["texto"], 13))
    y = 82
    referencia = ROTULO + PLOTE / 1.2
    guias = []
    for (grupo_pt, grupo_en), itens in definicao["grupos"]:
        corpo.append(texto(24, y + 12, grupo_pt if idioma == "pt" else grupo_en, t["texto"], 14, 700))
        y += 24
        inicio = y
        for chave, rotulo_pt, rotulo_en in itens:
            linha = linhas[chave]
            delta = diferenca(linha)
            pior = acima(delta)
            if pior:
                corpo.append(f'<rect x="12" y="{y - 2}" width="{LARGURA - 24}" height="40" rx="6" fill="{t["realce"]}"/>')
            corpo.append(texto(ROTULO - 14, y + 23, rotulo_pt if idioma == "pt" else rotulo_en,
                               t["texto"], 14, ancora="end"))
            razao = linha["nosso"]["mediana"] / linha["original"]["mediana"]
            for i, (lado, parte, cor) in enumerate((("nosso", razao, t["nosso"]), ("original", 1.0, t["original"]))):
                comprimento = parte * PLOTE / 1.2
                by = y + 4 + i * 16
                corpo.append(barra(ROTULO, by, comprimento, 14, cor))
                corpo.append(texto(ROTULO + max(comprimento, 3) + 8, by + 11,
                                   com_unidade(linha[lado]["mediana"], linha["unidade"], idioma),
                                   t["texto"] if i == 0 else t["fraco"], 12, 600 if i == 0 else 400,
                                   halo=t["realce"] if pior else t["fundo"]))
            if pior:
                corpo.append(f'<path d="M778 {y + 9}l7 12h-14z" fill="{t["aviso"]}"/>')
                corpo.append(texto(LARGURA - 24, y + 20, por_cento(delta, idioma), t["texto"], 16, 700, "end"))
                corpo.append(texto(LARGURA - 24, y + 34, pior_em(linha, x), t["texto"], 11, ancora="end"))
            else:
                corpo.append(texto(LARGURA - 24, y + 23, por_cento(delta, idioma), t["texto"], 16, 700, "end"))
            y += 44
        guias.append(f'<line x1="{referencia}" y1="{inicio - 2}" x2="{referencia}" y2="{y - 6}" '
                     f'stroke="{t["fraco"]}" stroke-width="1" stroke-dasharray="4 4"/>')
        y += 8
    corpo.append(texto(24, y + 12, x["base"].format(cpu=dados["cpu"]), t["fraco"], 12))
    corpo.append(texto(24, y + 30, x["base2"].format(rodadas=dados["rodadas"]), t["fraco"], 12))
    altura = y + 48
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{LARGURA}" height="{altura}" '
            f'viewBox="0 0 {LARGURA} {altura}" font-family="{FONTE}" role="img" aria-label="{html.escape(titulo)}">'
            f'<rect x="0.5" y="0.5" width="{LARGURA - 1}" height="{altura - 1}" rx="14" fill="{t["fundo"]}" '
            f'stroke="{t["borda"]}"/>' + "".join(guias) + "".join(corpo) + "</svg>\n")


def celula(lado, unidade, idioma):
    return com_unidade(lado["mediana"], unidade, idioma)


# Os nomes das linhas da tabela completa que não saem dos gráficos.
NOMES = {
    "cofre 5000: abrir/indexar": ("Abrir o cofre de 5000 notas, sem a foto do índice", "Open the 5000-note vault, no index snapshot"),
    "cofre: parse de markdown 104 KB": ("Ler Markdown de 104 KB", "Parse 104 KB of Markdown"),
    "cofre 5000: busca \"connected\"": ("Primeira busca (“connected”, 5000 notas)", "First search (“connected”, 5000 notes)"),
    "cofre 5000: busca \"note 04999\"": ("Busca repetida: “note 04999”", "Repeated search: “note 04999”"),
    "cofre 5000: busca \"你好\"": ("Busca repetida: “你好”", "Repeated search: “你好”"),
    "cofre 5000: busca \"absent_query_zzzz\"": ("Busca repetida: termo que não existe", "Repeated search: absent term"),
    "backlinks 2000: indexar": ("Backlinks, 2000 notas: indexar", "Backlinks, 2000 notes: index"),
    "backlinks 2000: primeira consulta": ("Backlinks: primeira consulta", "Backlinks: first query"),
    "memória de pico: editor_repeated": ("Memória: editor, blocos iguais", "Memory: editor, repeated blocks"),
    "memória de pico: editor_diverse": ("Memória: editor, blocos variados", "Memory: editor, diverse blocks"),
    "memória de pico: editor_bignote": ("Memória: editor, nota grande", "Memory: editor, big note"),
    "memória de pico: vault": ("Memória: cofre de 5000 notas", "Memory: 5000-note vault"),
    "memória de pico: backlink": ("Memória: backlinks", "Memory: backlinks"),
    "memória de pico: explorer": ("Memória: explorador", "Memory: explorer"),
    "tamanho do binário release": ("Binário release (Linux)", "Release binary (Linux)"),
}
CONDICOES = {"digitando": ("digitando", "typing"), "parado": ("parado", "idle"),
             "1o quadro frio": ("primeiro quadro", "first frame"), "ui": ("interface", "ui"),
             "tessellate": ("tesselação", "tessellation")}


def nome_da_linha(chave, idioma):
    i = 0 if idioma == "pt" else 1
    if chave in NOMES:
        return NOMES[chave][i]
    alvo, _, condicao = chave.partition(": ")
    condicao = CONDICOES[condicao][i]
    achado = re.fullmatch(r"editor (repetido|diverso) (\d+) blocos", alvo)
    if achado:
        tipo, blocos = achado.groups()
        if i == 0:
            return f"Editor, {blocos} blocos {'iguais' if tipo == 'repetido' else 'variados'}: {condicao}"
        return f"Editor, {blocos} {'repeated' if tipo == 'repetido' else 'diverse'} blocks: {condicao}"
    achado = re.fullmatch(r"explorador (\d+) notas", alvo)
    if achado:
        return (f"Explorador, {achado[1]} notas: {condicao}" if i == 0
                else f"Explorer, {achado[1]} notes: {condicao}")
    if alvo.startswith("nota grande"):
        return f"Editor, nota de 564 KB: {condicao}" if i == 0 else f"Editor, 564 KB note: {condicao}"
    raise SystemExit(f"linha sem nome: {chave}")


def comparacao(linha, lado, idioma):
    """As duas células de um lado: o valor dele e a diferença do nosso contra ele, ou "-"."""
    outro = linha.get(lado)
    if not outro or not outro["mediana"]:
        return ["-", "-"]
    delta = por_cento(diferenca(linha, lado), idioma)
    if acima(diferenca(linha, lado)):
        delta = f"**{delta}**"
    return [celula(outro, linha["unidade"], idioma), delta]


def tabela(dados, idioma):
    # A coluna do RustSidian só existe quando a medição o incluiu.
    lados = ["original"] + (["rustsidian"] if any(l.get("rustsidian") for l in dados["medidas"]) else [])
    cabeca = (["Medida", "Este fork", "Original", "Diferença"] if idioma == "pt"
              else ["Measurement", "This fork", "Upstream", "Difference"])
    if "rustsidian" in lados:
        cabeca += ["RustSidian", "Nosso vs RustSidian" if idioma == "pt" else "This fork vs RustSidian"]
    saida = ["| " + " | ".join(cabeca) + " |", "| --- |" + " ---: |" * (len(cabeca) - 1)]
    for linha in dados["medidas"]:
        chave = linha["medida"]
        # "consulta" (mediana 0: o índice já montado) esconde a primeira, que é a que se sente.
        if chave.startswith("detalhe ") or chave == "backlinks 2000: consulta":
            continue
        if not linha["nosso"] or not any(linha.get(lado) and linha[lado]["mediana"] for lado in lados):
            continue
        celulas = [nome_da_linha(chave, idioma), celula(linha["nosso"], linha["unidade"], idioma)]
        for lado in lados:
            celulas += comparacao(linha, lado, idioma)
        saida.append("| " + " | ".join(celulas) + " |")
    return "\n".join(saida)


def reescrever(readme, bloco):
    inicio, fim = "<!-- medicoes:inicio -->", "<!-- medicoes:fim -->"
    conteudo = readme.read_text(encoding="utf-8")
    antes, _, resto = conteudo.partition(inicio)
    _, marca, depois = resto.partition(fim)
    if not marca:
        raise SystemExit(f"{readme}: marcadores de medições não encontrados")
    readme.write_text(f"{antes}{inicio}\n{bloco}\n{fim}{depois}", encoding="utf-8", newline="\n")


def main():
    argumentos = argparse.ArgumentParser()
    argumentos.add_argument("medicoes", type=pathlib.Path)
    argumentos.add_argument("saida", type=pathlib.Path)
    argumentos.add_argument("--readme", type=pathlib.Path, nargs=2, help="o README em pt e o em inglês")
    args = argumentos.parse_args()
    dados = json.loads(args.medicoes.read_text(encoding="utf-8"))
    linhas = {l["medida"]: l for l in dados["medidas"]}
    args.saida.mkdir(parents=True, exist_ok=True)
    for nome in PAINEIS:
        for idioma in ("pt", "en"):
            for tema in TEMAS:
                sufixo = "" if idioma == "pt" else f"-{idioma}"
                svg = painel(nome, idioma, tema, linhas, dados)
                (args.saida / f"{nome}{sufixo}-{tema}.svg").write_text(svg, encoding="utf-8", newline="\n")
    if args.readme:
        for readme, idioma in zip(args.readme, ("pt", "en")):
            reescrever(readme, tabela(dados, idioma))
    print(f"gráficos em {args.saida}")


if __name__ == "__main__":
    main()
