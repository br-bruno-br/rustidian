#!/usr/bin/env python3
"""Gera as cargas dos benchmarks: o cofre de 5000 notas e a nota grande (~562 KB)."""
import pathlib
import sys


def cofre(destino: pathlib.Path, total: int = 5000) -> None:
    sub = destino / "Sub"
    sub.mkdir(parents=True, exist_ok=True)
    for i in range(total):
        pasta = destino if i < total // 2 else sub
        texto = (
            f"# Note {i:05}\n\n"
            f"This note is connected to [[Note {(i + 1) % total:05}]] and "
            f"[[Note {(i + 7) % total:05}]].\n\n"
            "你好，世界。 A short paragraph with **bold**, *italic* and `code`.\n\n"
            "- first item\n- second item\n- [ ] a task\n"
        )
        (pasta / f"Note {i:05}.md").write_text(texto, encoding="utf-8")


def nota(destino: pathlib.Path, secoes: int = 3000) -> None:
    partes = ["# Nota grande\n\n"]
    for i in range(secoes):
        partes.append(
            f"## Seção {i:04}\n\n"
            f"Parágrafo de número {i:04} com **negrito**, *itálico*, `código` e um link para [[Nota {i:04}]].\n\n"
            "- primeiro item da lista\n- segundo item da lista\n- [ ] uma tarefa aberta\n\n"
        )
    destino.write_text("".join(partes), encoding="utf-8")


if __name__ == "__main__":
    saida = pathlib.Path(sys.argv[1])
    saida.mkdir(parents=True, exist_ok=True)
    cofre(saida / "cofre")
    nota(saida / "grande.md")
    print(f"nota grande: {(saida / 'grande.md').stat().st_size} bytes")
