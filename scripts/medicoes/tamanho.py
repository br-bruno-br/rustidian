#!/usr/bin/env python3
"""Onde estão os bytes de um binário com símbolos: seções, crates e os maiores símbolos."""
import collections
import re
import subprocess
import sys


def main(binario: str) -> None:
    print(subprocess.run(["size", "-A", binario], capture_output=True, text=True, check=True).stdout)
    nomes = subprocess.run(
        ["nm", "-S", "--radix=d", "-C", "--defined-only", binario],
        capture_output=True, text=True, check=True,
    ).stdout
    crates: collections.Counter = collections.Counter()
    maiores = []
    for linha in nomes.splitlines():
        partes = linha.split(" ", 3)
        if len(partes) != 4 or not partes[1].isdigit():
            continue
        tamanho, nome = int(partes[1]), partes[3]
        achado = re.search(r"[A-Za-z_][A-Za-z0-9_]*(?=::)", nome)
        crates[achado.group(0) if achado else "(sem crate)"] += tamanho
        maiores.append((tamanho, nome))
    print("== por crate (bytes)")
    for crate, tamanho in crates.most_common(45):
        print(f"{tamanho:>10}  {crate}")
    print("== maiores simbolos (bytes)")
    for tamanho, nome in sorted(maiores, reverse=True)[:60]:
        print(f"{tamanho:>10}  {nome[:170]}")


if __name__ == "__main__":
    main(sys.argv[1])
