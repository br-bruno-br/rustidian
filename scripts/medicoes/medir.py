#!/usr/bin/env python3
"""Roda os benchmarks do nosso e do original em rodadas intercaladas e resume em medianas.

Só a biblioteca padrão. Um benchmark que não compilou ou falhou aparece como "-".
"""
import argparse
import json
import pathlib
import platform
import re
import statistics
import subprocess
import sys
import tempfile

LADOS = ("nosso", "original")


def rodar(comando):
    """Roda sob /usr/bin/time -v; devolve (JSON do stdout, pico de memória em MB) ou None."""
    with tempfile.NamedTemporaryFile("r", suffix=".txt") as tempos:
        resultado = subprocess.run(
            ["/usr/bin/time", "-v", "-o", tempos.name, *comando],
            capture_output=True,
            text=True,
        )
        if resultado.returncode != 0:
            print(f"FALHOU {comando}: {resultado.stderr[-2000:]}", file=sys.stderr)
            return None
        achado = re.search(r"Maximum resident set size \(kbytes\): (\d+)", tempos.read())
        pico = int(achado.group(1)) / 1024 if achado else None
    return json.loads(resultado.stdout), pico


def resumo(valores):
    if not valores:
        return None
    return {
        "mediana": statistics.median(valores),
        "min": min(valores),
        "max": max(valores),
        "n": len(valores),
    }


class Medidas:
    def __init__(self):
        # (chave, unidade) -> lado -> lista de amostras
        self.valores = {}
        self.ordem = []

    def anotar(self, chave, unidade, lado, valor):
        if (chave, unidade) not in self.valores:
            self.valores[(chave, unidade)] = {lado: [] for lado in LADOS}
            self.ordem.append((chave, unidade))
        self.valores[(chave, unidade)][lado].append(valor)


def editor(medidas, nome, lado, dados):
    for condicao in dados["conditions"]:
        blocos = condicao["blocks"]
        rotulo = f"{nome} {blocos} blocos" if blocos else f"{nome} {condicao['source_bytes'] // 1000} KB"
        for amostras, o_que in (("edited", "digitando"), ("stable", "parado")):
            soma = [a["ui_us"] + a["tessellate_us"] for a in condicao[amostras]]
            medidas.anotar(f"{rotulo}: {o_que}", "us/quadro", lado, statistics.median(soma))
            for parte in ("ui_us", "tessellate_us"):
                medidas.anotar(
                    f"detalhe {rotulo}: {o_que} {parte[:-3]}",
                    "us/quadro",
                    lado,
                    statistics.median(a[parte] for a in condicao[amostras]),
                )
        frio = condicao["cold"]
        medidas.anotar(f"{rotulo}: 1o quadro frio", "us", lado, frio["ui_us"] + frio["tessellate_us"])


def vault(medidas, lado, dados):
    for amostra in dados:
        medidas.anotar("cofre 5000: abrir/indexar", "ms", lado, amostra["index_us"] / 1000)
        medidas.anotar("cofre: parse de markdown 104 KB", "ms", lado, amostra["parse_us"] / 1000)
        for busca in amostra["searches"]:
            medidas.anotar(f"cofre 5000: busca \"{busca['query']}\"", "ms", lado, busca["us"] / 1000)


def backlink(medidas, lado, dados):
    for amostra in dados["samples"]:
        medidas.anotar("backlinks 2000: indexar", "ms", lado, amostra["index_us"] / 1000)
        # A primeira consulta monta o índice inteiro; as outras só o leem (a mediana a esconde).
        medidas.anotar(
            "backlinks 2000: primeira consulta", "ms", lado, amostra["queries"][0]["elapsed_us"] / 1000
        )
        for consulta in amostra["queries"]:
            medidas.anotar("backlinks 2000: consulta", "us", lado, consulta["elapsed_us"])


def explorer(medidas, lado, dados):
    for condicao in dados["conditions"]:
        notas = condicao["notes_in_bulk"]
        for parte in ("ui_us", "tessellate_us"):
            medidas.anotar(
                f"explorador {notas} notas: {parte[:-3]}",
                "us/quadro",
                lado,
                statistics.median(a[parte] for a in condicao["samples"]),
            )


def numero(valor):
    if valor >= 100:
        return f"{valor:.0f}"
    return f"{valor:.2f}" if valor < 10 else f"{valor:.1f}"


def celula(dados):
    if not dados:
        return "-"
    return f"{numero(dados['mediana'])} ({numero(dados['min'])}-{numero(dados['max'])}) n={dados['n']}"


def diferenca(nosso, original):
    if not nosso or not original or not original["mediana"]:
        return "-"
    return f"{(nosso['mediana'] / original['mediana'] - 1) * 100:+.0f}%"


def main():
    argumentos = argparse.ArgumentParser()
    for lado in LADOS:
        argumentos.add_argument(f"--{lado}", type=pathlib.Path, required=True, help="pasta target/release")
    argumentos.add_argument("--cargas", type=pathlib.Path, required=True)
    argumentos.add_argument("--saida", type=pathlib.Path, required=True)
    argumentos.add_argument("--rodadas", type=int, default=5)
    args = argumentos.parse_args()

    bases = {lado: getattr(args, lado) for lado in LADOS}
    nota = str(args.cargas / "grande.md")
    cofre = str(args.cargas / "cofre")
    execucoes = [
        ("editor_repeated", "editor_benchmark", [], lambda m, l, d: editor(m, "editor repetido", l, d)),
        ("editor_diverse", "editor_benchmark", ["--diverse"], lambda m, l, d: editor(m, "editor diverso", l, d)),
        (
            "editor_bignote",
            "editor_benchmark",
            ["--note", nota, "--edits", "50"],
            lambda m, l, d: editor(m, "nota grande", l, d),
        ),
        ("vault", "vault_benchmark", [cofre], vault),
        ("backlink", "backlink_benchmark", [], backlink),
        ("explorer", "explorer_benchmark", [], explorer),
    ]

    medidas = Medidas()
    memoria = {}
    falhas = set()
    brutos = {}
    for rodada in range(args.rodadas):
        for nome, exemplo, extras, ler in execucoes:
            for lado in LADOS:
                binario = bases[lado] / "examples" / exemplo
                if (nome, lado) in falhas or not binario.exists():
                    continue
                print(f"rodada {rodada + 1}: {nome} {lado}", flush=True)
                saida = rodar([str(binario), *extras])
                if saida is None:
                    falhas.add((nome, lado))
                    continue
                dados, pico = saida
                if nome == "explorer" and rodada == 0:
                    brutos[lado] = dados
                ler(medidas, lado, dados)
                if pico is not None:
                    memoria.setdefault(nome, {l: [] for l in LADOS})[lado].append(pico)

    linhas = []
    for chave, unidade in medidas.ordem:
        por_lado = medidas.valores[(chave, unidade)]
        linhas.append(
            {"medida": chave, "unidade": unidade, **{l: resumo(por_lado[l]) for l in LADOS}}
        )
    for nome, por_lado in memoria.items():
        linhas.append(
            {"medida": f"memória de pico: {nome}", "unidade": "MB", **{l: resumo(por_lado[l]) for l in LADOS}}
        )
    tamanhos = {}
    for lado in LADOS:
        binario = bases[lado] / "rustidian"
        tamanhos[lado] = [binario.stat().st_size / 1_000_000] if binario.exists() else []
    linhas.append(
        {"medida": "tamanho do binário release", "unidade": "MB", **{l: resumo(tamanhos[l]) for l in LADOS}}
    )

    args.saida.mkdir(parents=True, exist_ok=True)
    for lado, dados in brutos.items():
        (args.saida / f"bruto-explorer-{lado}.json").write_text(json.dumps(dados), encoding="utf-8")
    cpu = next(
        (
            linha.split(":", 1)[1].strip()
            for linha in pathlib.Path("/proc/cpuinfo").read_text().splitlines()
            if linha.startswith("model name")
        ),
        platform.processor(),
    )
    (args.saida / "medicoes.json").write_text(
        json.dumps(
            {
                "cpu": cpu,
                "rodadas": args.rodadas,
                "nota_grande_bytes": pathlib.Path(nota).stat().st_size,
                "falhas": sorted(f"{n}:{l}" for n, l in falhas),
                "medidas": linhas,
            },
            ensure_ascii=False,
            indent=1,
        ),
        encoding="utf-8",
    )
    tabela = [
        f"CPU: {cpu}. {args.rodadas} rodadas intercaladas; mediana (mínimo-máximo). "
        "Diferença positiva = o nosso maior (mais lento ou mais pesado).",
        "",
    ]
    for titulo, detalhe in (("## Medições", False), ("## Detalhe do editor (ui e tessellate)", True)):
        tabela += [titulo, "", "| medida | unidade | nosso | original | diferença |", "|---|---|---|---|---|"]
        for linha in linhas:
            if linha["medida"].startswith("detalhe ") != detalhe:
                continue
            tabela.append(
                f"| {linha['medida']} | {linha['unidade']} | {celula(linha['nosso'])} | "
                f"{celula(linha['original'])} | {diferenca(linha['nosso'], linha['original'])} |"
            )
        tabela.append("")
    texto = "\n".join(tabela)
    (args.saida / "medicoes.md").write_text(texto, encoding="utf-8")
    print(texto)


if __name__ == "__main__":
    main()
