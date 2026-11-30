# Medicao: original x nosso (2026-11-29)

**Importante sobre o "original"**: `upstream/main` (1973f71) NAO compila no Windows (`src/terminal.rs` usa `std::os::unix` e `rustix::process`). Medi o ultimo commit do upstream anterior a esse arquivo, `86bd3ab` (2026-10-28), cerca de 1 mes e 193 commits mais velho que o main dele. Nesse commit o `explorer_benchmark` tambem nao compila (chama `tree.show` com 6 argumentos em vez de 7), entao o explorador so tem numeros do nosso. Os benchmarks de editor, vault e backlink tem a mesma carga e os mesmos argumentos nos dois lados (diff dos arquivos: so muda o explorer e a lista de `mod` do editor).

## Metodo
- `cargo build --release --examples`, CARGO_BUILD_JOBS=1, target-dirs separados. Cada executavel roda sem janela (egui headless, `Context::run_ui` + tessellate; so CPU, sem GPU/apresentacao).
- 5 rodadas intercaladas (nosso, original, nosso, original...) de cada benchmark. Tabela: mediana das medianas por rodada (vault e backlink: mediana de todas as amostras internas), com minimo-maximo.
- Cargas: editor sintetico `repeated` (20/200/500 blocos), `--diverse` (idem), e uma nota real-ish de 562 KB (3000 secoes) com `--note ... --edits 50`; vault de 5000 notas (2500 em subpasta) com wikilinks, CJK; backlink: 2000 notas, 8 links cada (gerado pelo proprio benchmark); explorer: 100/1000/5000 notas.
- Memoria: `PeakWorkingSet64` lido por polling a cada 20 ms de fora do processo.

## Condicoes
Maquina com CPU em 88-100% o tempo todo (outras frentes compilando, 7+ processos cargo/rustc). A intercalacao reparte o ruido, mas a variancia e alta (ver min-max). Tratar diferencas abaixo de ~20% como ruido.

## Resultados (nosso mediana (min-max) | original 86bd3ab mediana (min-max) | diferenca; + = nosso mais lento)
```
editor_repeated | 20: digitando (ui+tess), mediana/quadro us | 3192 (2884-3392) n=5 | 2811 (2738-3038) n=5 | +14%
editor_repeated | 20: parado (ui+tess), mediana/quadro us | 436 (394-502) n=5 | 152 (127-190) n=5 | +186%
editor_repeated | 20: 1o quadro frio us | 112118 (98040-130242) n=5 | 184448 (102971-194546) n=5 | -39%
editor_repeated | 200: digitando (ui+tess), mediana/quadro us | 14093 (11116-16839) n=5 | 8980 (7444-10506) n=5 | +57%
editor_repeated | 200: parado (ui+tess), mediana/quadro us | 2773 (2622-4354) n=5 | 799 (756-1064) n=5 | +247%
editor_repeated | 200: 1o quadro frio us | 124247 (117392-185742) n=5 | 155967 (123833-211068) n=5 | -20%
editor_repeated | 500: digitando (ui+tess), mediana/quadro us | 41090 (29016-54879) n=5 | 22900 (17298-28148) n=5 | +79%
editor_repeated | 500: parado (ui+tess), mediana/quadro us | 6742 (6210-6992) n=5 | 1898 (1693-2204) n=5 | +255%
editor_repeated | 500: 1o quadro frio us | 306469 (270242-505500) n=5 | 312372 (280417-388737) n=5 | -2%
editor_diverse | 20: digitando (ui+tess), mediana/quadro us | 3264 (2507-3537) n=5 | 2419 (2262-2967) n=5 | +35%
editor_diverse | 20: parado (ui+tess), mediana/quadro us | 428 (215-536) n=5 | 152 (138-164) n=5 | +182%
editor_diverse | 20: 1o quadro frio us | 116147 (83789-137803) n=5 | 120954 (82381-146806) n=5 | -4%
editor_diverse | 200: digitando (ui+tess), mediana/quadro us | 12730 (9875-19498) n=5 | 8630 (7387-9828) n=5 | +48%
editor_diverse | 200: parado (ui+tess), mediana/quadro us | 3029 (2274-3414) n=5 | 734 (711-1076) n=5 | +313%
editor_diverse | 200: 1o quadro frio us | 213414 (178321-540333) n=5 | 186871 (175676-263012) n=5 | +14%
editor_diverse | 500: digitando (ui+tess), mediana/quadro us | 32138 (25480-34558) n=5 | 22201 (18850-43670) n=5 | +45%
editor_diverse | 500: parado (ui+tess), mediana/quadro us | 7433 (5274-8487) n=5 | 1994 (1336-2215) n=5 | +273%
editor_diverse | 500: 1o quadro frio us | 490480 (470246-742334) n=5 | 462948 (426592-1403041) n=5 | +6%
editor_bignote | nota 562KB: digitando (ui+tess), mediana/quadro us | 312741 (233274-404028) n=5 | 186843 (138443-256352) n=5 | +67%
editor_bignote | nota 562KB: parado (ui+tess), mediana/quadro us | 86947 (80284-115390) n=5 | 24588 (20033-38948) n=5 | +254%
editor_bignote | nota 562KB: 1o quadro frio us | 5726156 (4361168-7053614) n=5 | 6083610 (4647463-10283214) n=5 | -6%
vault | abrir/indexar 5000 notas (ms) | 62 (42-91) n=25 | 1075 (744-2238) n=25 | -94%
vault | parse markdown 104KB (ms) | 14 (10-19) n=25 | 15 (11-101) n=25 | -8%
vault | busca "connected" (5000 hits) (ms) | 11 (9-17) n=25 | 13 (11-57) n=25 | -13%
vault | busca "note 04999" (3 hits) (ms) | 3 (2-39) n=25 | 3.05 (2.15-6.18) n=25 | +13%
vault | busca CJK (ms) | 1 (0-30) n=25 | 0.83 (0.68-4.36) n=25 | -7%
vault | busca "absent_query" (0 hits) (ms) | 3 (2-26) n=25 | 2.00 (1.50-4.94) n=25 | +31%
explorer | 100 notas: ui (us) | 351 (333-376) n=5 | - | 
explorer | 100 notas: tess (us) | 64 (54-67) n=5 | - | 
explorer | 1000 notas: ui (us) | 768 (637-1007) n=5 | - | 
explorer | 1000 notas: tess (us) | 85 (55-113) n=5 | - | 
explorer | 5000 notas: ui (us) | 2512 (2434-2959) n=5 | - | 
explorer | 5000 notas: tess (us) | 94 (81-109) n=5 | - | 
backlink | indexar 2000 notas (ms) | 92 (20-10231) n=15 | 364 (232-7846) n=15 | -75%
backlink | consulta backlinks mediana (us) | 2.00 (1.50-3.00) n=15 | 2.00 (1.50-3.00) n=15 | +0%
```
(unidades: us = microssegundos, ms = milissegundos; "editor" = ui + tessellate por quadro; n = numero de rodadas ou amostras)

## Memoria de pico (MB, mediana, min-max) e tempo total do processo
| benchmark | nosso | original |
|---|---|---|
| editor repeated (500 blocos max) | 54.7 (54.2-55.4) | 54.8 (54.3-55.0) |
| editor diverse | 65.5 (65.0-65.8) | 64.9 (63.7-65.4) |
| editor nota 562 KB | 328.8 (327.2-329.4) | 329.3 (324.1-330.4) |
| vault 5000 notas | 19.0 (18.8-19.2) | 20.2 (19.3-20.5) |
| backlink | 6.9 (6.9-9.4) | 6.6 (6.5-9.1) |
| explorer | 12.9 (12.8-26.1) | nao compila |

## Leitura
- Abrir/indexar cofre: nosso ganha por larga margem (62 ms x 1075 ms em 5000 notas; backlink 2000 notas 92 x 364 ms). Buscas e parse de markdown empatam (dentro do ruido). Consulta de backlinks empata (2 us).
- Digitar/redesenhar no editor: o original ganha. Quadro parado custa ~3,5x mais no nosso (6,7 ms x 1,9 ms com 500 blocos; 87 ms x 25 ms na nota de 562 KB) e digitando ~+45% a +80%. O primeiro quadro (frio) empata dentro do ruido. Isso e custo de CPU por quadro que cresce com o tamanho da nota, sugerindo trabalho extra por quadro no nosso editor (barra de formatacao, multicursor, decoracoes/tachado etc. que o original dessa data nao tinha), nao cache de layout.  Nao li o codigo do original; e hipotese.
- Memoria de pico empata em todos os casos (diferenca < 6%).
- Ressalvas: original e 1 mes mais velho que o main dele (o main atual pode ter mudado o editor); CPU saturada por outras frentes; nao ha medida de GPU/apresentacao nem de abertura de janela.

## Correção do orquestrador (29/11)

O commit medido como "original" (`86bd3ab`, 28/10) **também está na nossa história**: ele vem
145 commits antes da bifurcação (`238960c`, 13/11), a base comum dos dois repositórios. Por isso
esta medição não compara o original com o nosso. Ela compara **o nosso de agora com a base comum
de um mês atrás**.

Leitura corrigida:
- O índice do cofre ficou ~17× mais rápido desde 28/10 (62 ms contra 1075 ms em 5000 notas), e
  o de backlinks ~4× mais rápido.
- O editor ficou mais lento no mesmo período: digitar custa +45 a +80% e o quadro parado custa
  ~3,5×. A diferença cresce com o tamanho da nota. Pode vir dos 145 commits comuns ou dos nossos
  452; a medição não separa os dois.
- Memória: igual.

Comparar com o original de hoje (`upstream/main`, 49 commits só dele depois da bifurcação) exige
compilar lá o `src/terminal.rs`, que é só de Unix: no Linux/WSL, ou numa cópia descartável com
esse módulo desligado.
