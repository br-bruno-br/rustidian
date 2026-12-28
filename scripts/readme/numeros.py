#!/usr/bin/env python3
"""Conta os números do projeto e desenha os cartões do README, em claro e escuro, pt e en.

Uso: numeros.py <saida> [--medicoes medicoes.json]
Só a biblioteca padrão e o git. Os testes são as funções `#[test]` do nosso código (fora as
`#[ignore]`, que só geram capturas e medições); as linhas são as dos arquivos `.rs` versionados,
sem `vendor/` (cópias de terceiros), `prototipos/` e `experiments/`.
"""
import argparse
import json
import pathlib
import re
import subprocess

RAIZ = pathlib.Path(__file__).resolve().parents[2]
PASTAS = ["src", "tests", "crates", "xtask", "android", "examples", "build.rs"]
FONTE = "Inter, 'Segoe UI', system-ui, -apple-system, Helvetica, Arial, sans-serif"
TEMAS = {
    "claro": dict(fundo="#ffffff", borda="#d8dee4", texto="#181f21", fraco="#546467", destaque="#0e757c"),
    "escuro": dict(fundo="#161b22", borda="#30363d", texto="#eef3f3", fraco="#96a8aa", destaque="#65b7b6"),
}


def contar():
    arquivos = subprocess.run(["git", "-C", str(RAIZ), "ls-files", "-z", "--", *PASTAS],
                              check=True, capture_output=True).stdout.decode("utf-8").split("\0")
    linhas = testes = ignorados = 0
    for nome in arquivos:
        if not nome.endswith(".rs"):
            continue
        conteudo = (RAIZ / nome).read_text(encoding="utf-8")
        linhas += conteudo.count("\n")
        testes += len(re.findall(r"^\s*#\[test\]", conteudo, re.MULTILINE))
        ignorados += len(re.findall(r"^\s*#\[ignore\b", conteudo, re.MULTILINE))
    return {"testes": testes - ignorados, "linhas_de_rust": linhas}


def plataformas():
    """Cada uma só conta se o que a sustenta está no repositório."""
    fluxos = "".join(p.read_text(encoding="utf-8") for p in (RAIZ / ".github/workflows").glob("*.yml"))
    provas = [("Windows", "windows-" in fluxos), ("Linux", "ubuntu-" in fluxos),
              ("Android", (RAIZ / "android/Cargo.toml").exists()),
              ("Headless", (RAIZ / "src/bin/nota.rs").exists())]
    return [nome for nome, existe in provas if existe]


def binario(medicoes):
    for linha in json.loads(medicoes.read_text(encoding="utf-8"))["medidas"]:
        if linha["medida"] == "tamanho do binário release" and linha["nosso"]:
            return linha["nosso"]["mediana"]
    return None


def milhar(valor, idioma):
    return f"{valor:,}".replace(",", "." if idioma == "pt" else ",")


def cartao(dados, idioma, tema):
    t = TEMAS[tema]
    pt = idioma == "pt"
    nomes = ["servidor" if n == "Headless" and pt else n for n in dados["plataformas"]]
    blocos = [
        (milhar(dados["testes"], idioma), "testes automatizados" if pt else "automated tests"),
        (milhar(dados["linhas_de_rust"], idioma), "linhas de Rust" if pt else "lines of Rust"),
        (str(len(dados["plataformas"])), ("plataformas" if pt else "platforms")),
    ]
    if dados.get("binario_mb"):
        tamanho = f"{dados['binario_mb']:.0f} MB"
        blocos.append((tamanho, "o binário no Linux" if pt else "the Linux binary"))
    largura, vao = 900, 16
    bloco = (largura - vao * (len(blocos) - 1)) / len(blocos)
    partes = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{largura}" height="150" '
              f'viewBox="0 0 {largura} 150" font-family="{FONTE}" role="img" aria-label="'
              + ", ".join(f"{v} {r}" for v, r in blocos) + '">']
    for i, (valor, rotulo) in enumerate(blocos):
        x = i * (bloco + vao)
        meio = x + bloco / 2
        partes.append(f'<rect x="{x + 0.5:.1f}" y="0.5" width="{bloco - 1:.1f}" height="149" rx="14" '
                      f'fill="{t["fundo"]}" stroke="{t["borda"]}"/>')
        partes.append(f'<text x="{meio:.1f}" y="68" text-anchor="middle" font-size="40" font-weight="700" '
                      f'fill="{t["destaque"]}">{valor}</text>')
        partes.append(f'<text x="{meio:.1f}" y="100" text-anchor="middle" font-size="15" '
                      f'fill="{t["texto"]}">{rotulo}</text>')
        if i == 2:
            partes.append(f'<text x="{meio:.1f}" y="125" text-anchor="middle" font-size="12" '
                          f'fill="{t["fraco"]}">{" · ".join(nomes)}</text>')
    partes.append("</svg>\n")
    return "".join(partes)


def main():
    argumentos = argparse.ArgumentParser()
    argumentos.add_argument("saida", type=pathlib.Path)
    argumentos.add_argument("--medicoes", type=pathlib.Path)
    args = argumentos.parse_args()
    dados = contar()
    dados["plataformas"] = plataformas()
    if args.medicoes:
        dados["binario_mb"] = binario(args.medicoes)
    args.saida.mkdir(parents=True, exist_ok=True)
    (args.saida / "numeros.json").write_text(
        json.dumps(dados, ensure_ascii=False, indent=1) + "\n", encoding="utf-8", newline="\n")
    for idioma in ("pt", "en"):
        for tema in TEMAS:
            sufixo = "" if idioma == "pt" else f"-{idioma}"
            (args.saida / f"numeros{sufixo}-{tema}.svg").write_text(
                cartao(dados, idioma, tema), encoding="utf-8", newline="\n")
    print(json.dumps(dados, ensure_ascii=False))


if __name__ == "__main__":
    main()
