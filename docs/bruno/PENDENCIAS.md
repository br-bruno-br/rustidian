# Pendências do Rustidian: fila única (aberta em 01/12/2026)

O levantamento está conferido na main 64b751d. A fonte de cada item aparece no próprio item, como `PLANO.md:158`, `UX-V1-DEFEITOS.md` (`UXD`) e `UX-SUGESTOES.md` (`UXS`).

Para cada item, o fluxo é o da `/orquestra`:
1. O executor faz o item, com os testes escritos antes.
2. O orquestrador confere sozinho: roda os testes de novo, tenta quebrar e, se o item for visual, olha a captura.
3. Só depois disso faz o commit e marca o item aqui.

**Estados:** pendente · em andamento · feito (hash) · precisa do dono · área fechada (só com pedido) · descartado

**Regras:**
- Não mexer em `crates/`, `android/`, no quadro nem no servidor sem pedido do dono.
- Nada vai para a main ou para o GitHub sem pedido.
- Cada linha tem um arquivo principal. Dois itens que mexem no mesmo arquivo não rodam ao mesmo tempo.

## A. Sem decisão do dono: a fila anda sozinha

| # | Pendência | Linha (arquivo principal) | Tam. | Estado |
|---|---|---|---|---|
| A1 | Item 3 dez: formatar a seleção dentro da célula, com o ajuste de letra do bloco `query` | tabela (`table_ui.rs`) | M | feito (8f088d1, 3749e4d, d5763e9) |
| A2 | Tabela no modo fonte: alinhar ao sair, Tab célula a célula, CSV colado sem tab, colar coluna, números à direita na Leitura (`PLANO.md:117`, `UXS:51`) | tabela | M | pendente |
| A3 | Item 4 dez: rolagem automática ao arrastar a seleção (reproduzir o defeito antes) | editor (`editor_ui.rs`) | M | feito (7318a86) |
| A4 | Quebra de tarefa longa sem recuo no editor ao vivo (`UXD:108,234,262`) | editor | M | feito (4e646c4, o mesmo defeito da A7; listas comuns e numeradas que quebram ainda voltam à margem) |
| A5 | Listas numeradas sem recuo (`UXD:37,235,311`) | editor | P | feito (c97c8f2; só no ao vivo, a leitura já alinhava) |
| A6 | `---` do front matter aparecendo na pré-visualização (`UXD:34,235`); conferir antes | editor | P | já resolvido (teste `a6_o_front_matter_nao_aparece_na_leitura_nem_na_pre_visualizacao_ao_vivo`, e316919) |
| A7 | Link quebrado volta para baixo da caixa de seleção (`UXD:38`); conferir antes | editor | P | feito (4e646c4; era a tarefa longa que quebra a linha no ao vivo; recuo pendurado no epaint do projeto; a A4 é o mesmo defeito) |
| A8 | Vários cursores: "3 cursores" na barra de status; a 3ª ocorrência com outra cor (`UXS:10,37`, `UXD:57,119`) | editor | P | feito (6aab630; a barra de status diz "N cursores" a partir de 2; a "3ª ocorrência com outra cor" não reproduz: as três seleções têm o mesmo fundo e a mesma letra nos dois temas, conferido por pixel) |
| A9 | Alt+Enter só nas sugestões do `[[`; barra de status repetida em cada painel; "N notas" some (`UXD:298`) | editor | P | feito (2fe5001, cc61f38, b455697; Alt+Enter entra na lista de atalhos fixos, sem mudar o que ele faz; o total de notas fica no rodapé sem mensagem; a barra única com a tela dividida não reproduz e ganhou teste de guarda) |
| A10 | Limites do multicursor: Enter, ↑/↓ sem coluna, `[[` e pares, Ctrl+A/Z/B/I, IME, Ctrl+Alt+↑/↓ (`PLANO.md:118`) | editor | G | pendente |
| A11 | `after_note_saved` apaga o erro de um diálogo aberto (`HISTORICO-NOTAS.md:122`) | app (`app.rs`) | P | feito (b126b55) |
| A12 | O aviso "a nota ainda tem este trecho" lê o arquivo salvo, não o editor (`HISTORICO-NOTAS.md:121`) | app | P | feito (adb542c) |
| A13 | Histórico: o ponto semeado sem cursor exato; galhos só valem depois de reabrir; o diálogo mostra só 60 trechos (`HISTORICO-NOTAS.md:176,181`) | app | M | pendente |
| A14 | Acabamento do histórico: "1 dias", "5.0 min" e botões que parecem texto (`HISTORICO-NOTAS.md:125`) | app | P | feito (a86c594) |
| A15 | O nome da nota muda de lugar com o painel direito aberto (`UXD:40`); conferir antes | app | P | pendente |
| A16 | Busca: lupa e botão de limpar; marcar a nota aberta; "Apagar" perto da navegação (`UXS:80`, `UXD:93,190`) | busca | P | pendente |
| A17 | Rodapé: "Nota" ambíguo e rodapé repetido; contraste do "Usar paleta" no Elpis Gold (`UXD:44,48,119,288,311`) | tema | P | parcial (d3b1a2b): contraste do "Usar paleta" conferido (já passa, 6,77 a 8,63:1 no Elpis Gold) e travado por teste; "Nota" no rodapé e o rodapé repetido seguem pendentes (sem texto indicado nas fontes; a repetição por painel é a A9) |
| A18 | Polimento: ajustes de 1 a 2 px, cursor no texto de exemplo, cards ao rolar, amostra escura e raiz da árvore (`UXD:63,80`) | tema | P | pendente |
| A19 | Renomear ou mover pasta com subpastas dá "Acesso negado" no Windows com o vigia ligado (`PLANO.md:158`, teste ignorado em `navegacao.rs:2184`) | arquivos (`operations.rs`, `watcher.rs`) | M | feito (c32f7c4) |
| A20 | Trava do cofre contra dois programas abertos ao mesmo tempo (`COMPARACAO:175`) | arquivos | M | pendente |
| A21 | Testes instáveis sob carga: `copiar_pasta`, `folder_move_behavior`, `historico_h3h4`, autosave do quadro (só o teste), calendário e os de escrita do MCP (`nota_mcp`: crlf e oito acrescentos dão "resposta sem status" com a máquina carregada; passam 3/3 sozinhos), `conflito::decidir_depois...` (um quadro de 7 s) e dois do histórico que dão "Database already open" (`historico_que_nao_abre...` e `nota_alterada_fora_do_app...`, falham também na main 134e94a) | testes | M | pendente |
| A22 | Digitação em nota de 5.000 linhas leva de 73 a 86 ms por quadro; perfilar e baixar (`UXD:351`, `PLANO.md:353`) | desempenho | G | pendente |
| A23 | Parágrafos borrados depois da rolagem, por meio pixel (`UXD:115`) | desempenho | M | pendente |
| A24 | Dependências seguras num commit só: walkdir, regex, url, ureq, pulldown-cmark, rustix e base64 0.23 (item 5 dez) | dependências (`Cargo.toml`) | P | pendente (depois da 9a) |
| A25 | Dependências com teste, um commit cada: serde-saphyr 2.2, ratex 0.1.16, trash 5.4, notify 9 (item 6 dez) | dependências | M | pendente |
| A26 | Grafo: a biblioteca entra na build padrão, mas era para entrar só com a feature (`COMPARACAO:166`); conferir antes | dependências | P | pendente |
| A27 | R8b: tirar o Python que sobrou (8 `.py` rastreados e 4 workflows com python3, xvfb ou gui_smoke) (`PLANO.md:105,144-159`) | CI e testes | G | pendente |
| A28 | R8b-1: confirmar na CI Linux os ramos por sistema e o empacotamento pelo xtask | CI | P | pendente |
| A29 | Docs: o PLANO diz "H2 próximo", "H3 depois" e "falta a chave do dono", e isso está desatualizado (`PLANO.md:264,289,434`) | docs | P | feito (neste commit) |
| A30 | Excalidraw 9a a 9e: só mostrar, sem gravar (worktree `rustidian-excal`) | excalidraw | G | 9a feita (os 5 commits de "Excalidraw 9a" na main); 9b pendente |
| A31 | B1 decidido: o menu do corretor abre embaixo da linha da palavra; tirar as sugestões que não são palavras | editor | M | feito (ce4efd7, f951fd6; o menu ancora na linha da palavra: embaixo, ou em cima se não couber; o filtro tira hífen solto, dígito, pontuação, letra sozinha e pedaço partido que não é palavra) |
| A32 | B3 decidido: um ponto na aba e na barra de status enquanto não salvou; no erro, o caminho do arquivo e "Tentar de novo" | app | M | feito (d94f564; o botão cobre a nota aberta em aba; cartões do quadro e outros caminhos de gravação ficam sem ele) |
| A33 | B13 decidido: mais contraste na parte vazia da barrinha da meta; meta batida na cor de destaque do tema | tema | P | feito (079fbac): trilho a 3,21 a 3,31:1 contra o fundo; meta batida na cor de destaque |
| A34 | B9 decidido: comando "Alternar tema claro/escuro" na paleta, sem atalho novo | tema | P | feito (70b6b50): o comando já existia; agora grava a sessão na hora, como o seletor |
| A35 | No diálogo do histórico, o título "Histórico de versões" encosta no botão "Mudar nome da versão" com a janela de 1280x800 (visto na captura da A14) | app (histórico) | P | feito (3ccdefd) |
| A36 | Os testes `aparencia_clara_e_escura_alternam_e_ficam_gravadas` e `alternar_tema_na_paleta_grava_na_hora_e_respeita_a_paleta_escolhida` gravam a aparência no arquivo global de verdade (`%LOCALAPPDATA%`, via `palette::remember_appearance`) e o deixam em "Sistema": rodar os testes troca a aparência escolhida pelo dono, e os dois podem correr juntos. Isolar o `state_base` nos testes | testes | P | pendente (achado na verificação da A34) |
| A37 | Com o histórico indisponível por ser de uma versão mais nova (`Erro::FormatoNovo`), o "Limpar histórico" (e desligar o histórico) ainda apaga o `historico.redb`: deveria recusar ou avisar que o banco é de outra versão | app (histórico) | P | pendente (achado na verificação dos formatos) |
| A38 | `nota-sync`, `puxar`: itens do servidor que não passam no filtro (id/hash fora de hex64, `versao` 0) são descartados e o cursor `seq` avança; se um servidor futuro mudar o formato do hash, um cliente velho perde esses itens mesmo depois de atualizar. Segurar como o blob de versão mais nova | sync | P | FEITO em rev-f1-sync (2026-12-28): o cursor gravado não passa do primeiro item não entendido, que volta a ser pedido a cada ciclo |
| A39 | Android: para `ErroSync::Estado` com o aviso de estado mais novo (`AVISO_ESTADO_MAIS_NOVO`) o texto deve dizer "atualize o app", não "desconectar e conectar"; e `VERSAO_COFRE` maior no `cofre.chave` vira "arquivo de chave inválido" (`src/sync/connect.rs:84`, `android/src/logica/conexao.rs:80`) | sync/android | P | pendente (mexe em `android/`; precisa do ok do dono) |

## B. Precisa de decisão ou ação do dono (perguntar em lote)

| # | Pendência | O que o dono decide |
|---|---|---|
| B1 | Menu do corretor cobre a palavra; filtrar sugestões que não são palavras (`UXD:74,205,285,308`) | decidido em 01/12 → A31 |
| B2 | Leitura e edição desenham a nota de formas diferentes (`UXD:106…`, `UXS:18-24`) | aprovar uma frente própria (G) |
| B3 | "Não salvo" sem indicador forte; erro sem "Tentar de novo" (`UXS:34`) | decidido em 01/12 → A32 |
| B4 | O seletor Nota/Quadro/Lista espreme o cabeçalho (quadro) | esconder, mover ou pôr num menu |
| B5 | Um padrão único de "selecionado"; o selecionado das Configurações some no escuro | aprovar o padrão |
| B6 | Botões secundários sem estilo único | aprovar o estilo |
| B7 | Ícone de recolher pastas, ícones repetidos e dicas | arte nova |
| B8 | Paleta: prefixos e nomes, mostrar o atalho, destrutivos no fim | o padrão dos nomes |
| B9 | Atalho para alternar o tema | decidido em 01/12 → A34 |
| B10 | Cofre de exemplo em inglês | cofre pt-BR separado ou traduzir |
| B11 | Nome do cofre repetido; título da janela | hoje está recusado; reabrir? |
| B12 | Histórico: textos e layout; juntar os 4 comandos em "Histórico: …" | aprovar os textos e os nomes |
| B13 | Meta de palavras quase invisível no escuro | decidido em 01/12 → A33 |
| B14 | Opcionais: itálico verdadeiro, paletas novas, abas compactas | pedir |
| B15 | htmd 0.6.1 e two-face 0.5.2; `rustfmt.toml` e AGENTS.md | só se quiser |
| B16 | Favoritos do Obsidian, PDF na nota e modo Vim | se quer |
| B17 | Captura rápida e balão do Windows nunca vistos na tela | o dono testa |
| B18 | Excalidraw 9f em diante (criar e editar) | mandar um desenho feito no Obsidian dele |
| B19 | Headless: instalar e testar no HP | dar o ok para mexer no HP |
| B20 | Juntar `conceitos-dez` na main | pedir, depois da bateria |
| B21 | Reavaliar SoloMD e RustSidian em fevereiro de 2027 | agendado |

## C. Áreas fechadas: só com pedido do dono

- **Quadro:**
  - o `.canvas` fica fora do histórico;
  - não há aviso ao apagar ou renomear uma nota que está num quadro;
  - não dá para pôr grupo dentro de grupo;
  - falta escolher a pasta das notas criadas de um cartão;
  - falta "Exportar";
  - H2c.
- **`crates/`:**
  - teto de espaço do histórico;
  - H4 do histórico (variantes, escritor, replay);
  - histórico local sem cifra;
  - vetor do `cofre.chave` fora do Rust;
  - coleta de blobs no servidor;
  - CRDT de texto;
  - ideias SoloMD/Onyx.
- **Servidor e re-servidor:**
  - R6 tem estado conflitante entre `SERVIDOR.md` e o PLANO;
  - reimplantar depois da R5;
  - teste de restauração;
  - token do celular;
  - OpenDAL;
  - SilverBullet.
- **Release:** pacote da CI sem assinatura e sem vínculo de versão (R16).
- **Android:**
  - testes R7b-1, R7b-2 e R7b-3 no celular;
  - a frase-senha;
  - a pasta no Android 11+;
  - a keystore de release;
  - o que está fora de escopo;
  - comparação com o Gboard.
