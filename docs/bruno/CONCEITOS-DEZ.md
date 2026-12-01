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
| 1 | Blocos `query` na Leitura: lista clicável de notas que batem | feito (daec890, 5a1e624; ajuste d5763e9) |
| 2 | Setas Cima e Baixo entre células de tabela | feito (483c538, 2050bd0) |
| 3 | Menu de formatação na seleção dentro da célula | feito (8f088d1, 3749e4d) |
| 4 | Rolagem automática ao arrastar a seleção (primeiro um teste que reproduz o defeito) | feito (7318a86) |
| 5 | Dependências seguras num commit: walkdir, regex, url, ureq, pulldown-cmark, rustix, base64 0.23 | pendente |
| 6 | Dependências com teste, uma por commit: serde-saphyr 2.2, ratex 0.1.16, trash 5.4, notify 9 | pendente |
| 7 | Excalidraw 9a: ler e mostrar `.excalidraw.md` (`json` e `compressed-json`), sem escrever | feito (codec de leitura, sem tela; ver PENDENCIAS A30) |
| 8 | Excalidraw 9b: criar e gravar; só depois de o dono entregar um desenho do Obsidian dele | adiado (precisa do desenho) |
| 9 | Excalidraw 9c a 9f: ferramentas, seleção, estilo, imagens | adiado (depende do 9b) |
| 10 | Opcional: `rustfmt.toml` e um AGENTS.md nosso | pendente |
| 11 | Opcional: htmd 0.6.1 (com a correção do `&`) e two-face 0.5.2 | pendente |

**Notas do item 3 (formatar a seleção na célula)**
- Menu da célula com seleção de texto: Negrito, Itálico, Tachado, Destaque, Código e Inserir link (mesmos marcadores do menu da nota, `editor_ui::FORMATS`) e uma fileira com as seis cores de realce (`highlight::toggle_native`), antes das ações de linha e coluna. Sem seleção, sem foco ou com bloco de células selecionado, o menu é o de antes.
- O botão direito dentro da seleção de uma célula com foco a mantém; fora da seleção, move o cursor (o menu vem sem formatação). A seleção é congelada quando o menu abre.
- Aplicar grava pela ação de editar célula (a barra vertical continua escapada), com ponto de desfazer antes e depois: um Ctrl+Z desfaz tudo. A célula volta ao foco com o trecho formatado selecionado. Aplicar o mesmo marcador de novo remove (a regra de `editor::wrap`).
- Ctrl+B e Ctrl+I dentro da célula **não fazem nada hoje** (o atalho do editor só vale para o texto da nota); não foram ligados, fica como pedido à parte. Há um teste que documenta isso.

**Notas do item 4 (rolagem automática ao arrastar a seleção)**
- Defeito reproduzido antes da correção (nota de 300 linhas em Fonte, arrasto até a borda de baixo): o deslocamento ficava em 0 e a seleção parava na última linha da tela (linha 20).
- Condição: botão primário apertado e o arrasto começou no editor (Fonte ou Live Preview). Fora do editor (barra lateral, cabeçalho, alça de bloco) não aciona; o arrasto de bloco continua com a rolagem própria dele.
- Velocidade (`src/selection_scroll.rs`, função pura `deslocamento`): zero na faixa segura; começa a 30 px por dentro de cada borda e cresce em linha reta até a velocidade cheia 100 px além da borda; tampa em 600 px/s; o tempo do quadro é tampado em 50 ms. Área visível com 60 px ou menos não rola. As faixas são em pixels da tela (zoom e fonte grande valem igual).
- O pedido do quadro N vale no quadro N+1, antes de desenhar a área de rolagem, e o novo deslocamento fica entre 0 e (conteúdo menos área visível). Só pede repintura enquanto o deslocamento muda: parado na borda do fim, não repinta. Soltar o botão para no mesmo quadro.
- Nada é gravado na memória do egui: o sinal "arrastando a seleção do editor" é lido do próprio egui (`dragged_id`) a cada quadro. A ponta da seleção acompanha o texto com o ponteiro parado sem movimento sintético (o teste confere).
- Fora do escopo: Modo de Leitura (texto de etiquetas, não `TextEdit`) e arrasto dentro de célula de tabela (a célula tem o próprio campo de texto).
