# Conceitos do original: rodada de dezembro

Fonte: `docs/bruno/UPSTREAM-2026-12-01.md`, com os 18 commits do original de `1973f71` a `6623326`.

**Regras da frente**
- **Sala limpa:** trazemos só o conceito. Quem implementa não lê `upstream/*`; lê a especificação de conceito do relatório.
- **Branch e pasta:** branch `conceitos-dez`, worktree `C:/dev/_wt/rustidian-dez`.
- **Build:** `CARGO_TARGET_DIR=C:/dev/_wt/target-headless` (o mesmo cache da headless, porque falta disco) e `CARGO_BUILD_JOBS=2`.
- **Um item por disparo, em mini commits.** Antes de juntar na main, a bateria inteira tem de passar.

**Pendentes nesta ordem.** Estados possíveis: pendente, em andamento, feito (com os hashes) ou adiado.

| # | Item | Estado |
|---|---|---|
| 1 | Blocos `query` na Leitura: lista clicável de notas que batem | feito (6c08da4, cfd74c9) |
| 2 | Setas Cima e Baixo entre células de tabela | feito (864d30c, 6ba7170) |
| 3 | Menu de formatação na seleção dentro da célula | pendente |
| 4 | Rolagem automática ao arrastar a seleção (primeiro um teste que reproduz o defeito) | pendente |
| 5 | Dependências seguras num commit: walkdir, regex, url, ureq, pulldown-cmark, rustix, base64 0.23 | pendente |
| 6 | Dependências com teste, uma por commit: serde-saphyr 2.2, ratex 0.1.16, trash 5.4, notify 9 | pendente |
| 7 | Excalidraw 9a: ler e mostrar `.excalidraw.md` (`json` e `compressed-json`), sem escrever | pendente |
| 8 | Excalidraw 9b: criar e gravar; só depois de o dono entregar um desenho do Obsidian dele | adiado (precisa do desenho) |
| 9 | Excalidraw 9c a 9f: ferramentas, seleção, estilo, imagens | adiado (depende do 9b) |
| 10 | Opcional: `rustfmt.toml` e um AGENTS.md nosso | pendente |
| 11 | Opcional: htmd 0.6.1 (com a correção do `&`) e two-face 0.5.2 | pendente |
