# Plano: corrigir o que o original corrigiu e trazer os recursos escolhidos (relatório UPSTREAM-2026-12-27)

## Context

**O pedido.** O relatório `docs/bruno/UPSTREAM-2026-12-27.md` (53b38b5) achou 17 defeitos que o nosso código também tem. Alguns perdem ou estragam dado do usuário. Achou também recursos novos do original. O dono pediu "todo o restante", com estes pedidos:
- **Cartão de vídeo:** se der, com miniatura e descrição.
- **Fechar aba com o botão do meio:** pede confirmação antes de fechar, porque não é um gesto padrão.
- **Recursos "Talvez" escolhidos:** links `obsidian://`, notas periódicas, copiar e colar arquivos no explorador, blocos dataview.
- **Desenho:** só ver (F1 + F2).

**Restrições do momento:**
- **Não dá para compilar agora**, porque o PC está ocupado. Os executores só escrevem código e testes, sem cargo. A bateria completa roda numa fase posterior, quando o dono liberar.
- **Sala limpa reforçada:** "não copie código". Ninguém lê `upstream/*`. A fonte é só a especificação de conceito do relatório e deste plano.

**Resultado esperado:**
- os defeitos corrigidos, cada um com um teste que o reproduz;
- os recursos no nosso jeito: pt-BR via `src/i18n.rs`, e os `.md` sem mudar de formato;
- tudo num branch de integração que só vai para a main depois da bateria verde.

## Regras para todo executor

- **Sala limpa.** Proibido `git show upstream/...`, `git log upstream`, ler `upstream-ver/*` ou o GitHub do original. Só este plano e o relatório.
- **Não compilar, não rodar cargo.** O código precisa ser escrito com cuidado redobrado:
  - conferir assinaturas lendo o nosso código;
  - imitar padrões vizinhos;
  - nada de API inventada de egui/eframe: conferir em `vendor/egui` ou no `~/.cargo/registry`.
- **Testes:**
  - todo defeito ganha um teste que falharia antes da correção: teste de unidade no módulo, ou de tela em `src/app/gui_tests/<fatia>.rs` com os helpers de `src/app/gui_tests/mod.rs` (`Session`, `open_with`, `click_value`, `key`, `assert_saved`);
  - teste novo registrado no `mod.rs` dos gui_tests;
  - testes nunca abrem janela na tela do dono, só egui_kittest.
- **Textos.** Todo texto novo da interface passa por `src/i18n.rs`, em pt-BR. Cada fatia acrescenta as suas chaves num bloco comentado próprio (`// UPSTREAM-27 <fatia>`) no fim do `match`, para reduzir conflito.
- **Atalhos.** Nenhum atalho existente muda. Atalho novo só se estiver livre, conferido em `src/shortcuts*`/`commands.rs`; na dúvida, só comando na paleta.
- **Dependências.** Nenhuma nova. `ureq` 3 (já direto no Cargo.toml) e o carregador http do egui já existem.
- **Git.** Cada fatia roda numa worktree própria, criada pelo orquestrador a partir de `main`: branch `u27-<fatia>`, `CARGO_TARGET_DIR` exclusivo para depois. O executor não commita; deixa o diff e o relatório. O orquestrador lê o diff e commita como `br-bruno-br` com o trailer.

## Fatias (fan-out com /orquestra)

Fronteiras de arquivo pensadas para não se cruzarem. Onde todas tocam `app.rs`, a mudança fica num trecho localizado, e o orquestrador junta em sequência.

### F-A · Abas e cofres (s-h) — `app.rs` (abrir nota, faixa de abas), `session.rs`, `vaults.rs`, `main.rs`

- **D1, abas duplicadas.** Em `open_path`/abrir nota (`src/app.rs` ~1569-1590), se outra aba já mostra o caminho, ativar essa aba em vez de clonar o documento. A aba em branco continua sendo aproveitada como hoje.
  - Depois de `commit_saves`/`saved` (~1891-1957), atualizar o texto das demais abas *limpas* do mesmo caminho; nunca uma aba suja.
  - Teste de tela: nota A na aba 1, Ctrl+T, clicar A, editar e salvar; voltar à aba 1 mostra o texto novo e só existe uma aba com A.
- **Botão do meio fecha a aba, com confirmação.**
  - Na `tab_strip` (~5551): clique do meio sobre o título ou o × de uma aba não fixada abre um modal "Fechar a aba «nome»?" com Fechar e Cancelar.
  - Usar o mesmo estilo do modal "Sair do Rustidian?" (`src/app.rs` ~80, procurar a sua estrutura). Fechar segue a mesma rota do × (salva ou pergunta se houver edição).
  - Aba fixada ignora. O clique só vale dentro da faixa de abas. Teste de tela com `harness.event` de botão do meio.
- **D10, preferências vazam entre cofres.** No ponto em que se zera o estado ao abrir outro cofre (onde `autosave_enabled = true`), repor também `confirm_trash = true`. A paleta fica global, porque é intencional; anotar isso no relatório final. Teste de unidade.
- **D17, "Remover da lista" no cofre fixado.**
  - Guardar em `vaults.json` os fixados dispensados (campo novo com `#[serde(default)]`, para ler o arquivo antigo); não fixar de novo os dispensados.
  - Abrir a pasta de propósito desfaz a dispensa. Teste em `vaults.rs`.
- **Links `obsidian://` e caminho absoluto.**
  - Em `src/app.rs` ~1654 (abrir link externo), interceptar `obsidian://open?vault=Nome&file=caminho` e `obsidian://open?path=absoluto`, mais `rustidian://` com a mesma forma:
    - aceitar `#Título` ou `heading=`, e `.md` opcional;
    - recusar `..` e caminho fora do cofre;
    - só abre, nunca cria;
    - cofre de outro nome dá aviso claro, a não ser que seja o cofre aberto.
  - Letra de unidade (`C:\…`, `C:/…`) não é esquema de URL. Se o arquivo está dentro do cofre, abrir como nota; se está fora, manter o comportamento atual.
  - `main.rs` ~135: aceitar uma URI `rustidian://…` como argumento de linha de comando e abri-la depois de carregar o cofre.
  - Registro do protocolo no Windows: uma linha opcional em `packaging/` (script `.reg` documentado, que nunca toma o `obsidian://`). Não mexer no registro do PC do dono.
  - Testes de unidade do analisador de URI, num módulo novo `src/uri.rs`.

### F-B · Renomear (s-h) — `vault.rs`, `operations.rs`, `paths.rs`, `unlinked.rs`, diálogo de renomear em `app.rs` (~6522-6545, ~6790, ~7497-7524)

- **D3, renomear mexe em código.** Trocar o recorte de `prose_lines` (`src/vault.rs:1636`) por faixas de código obtidas do nosso analisador Markdown (pulldown-cmark, já usado em `preview.rs`): blocos cercados, indentados e código em linha, também dentro de citação, callout e lista.
  - Links que cruzam essas faixas ficam intactos. Aplicar o mesmo recorte em `src/unlinked.rs:84`.
  - Testes: callout com `> ~~~` contendo `[[X]]`, bloco com 4 espaços, `` `[[X]]` `` em linha.
- **D4, nomes repetidos.** No plano de renomear/mover (`src/operations.rs` ~643-651), projetar o índice de nomes depois da operação, só para os nomes afetados.
  - Todo link curto, wiki ou Markdown, que passaria a resolver para outra nota ou ficaria ambíguo é reescrito com o menor caminho que desambigua, mesmo que aponte para uma nota que não se moveu.
  - A contagem do diálogo inclui esses links. Testes com o caso `A/Plano`, `B/Rascunho` → `Plano`, `[[Plano]]` em `C/n`.
- **D5, nome com `]` ou com "extensão".** Em `wiki_destination` (`src/paths.rs:120`), manter `.md` quando o nome sem `.md` terminar em `]` ou tiver extensão conhecida (usar `is_text_document`/`assets::is_image` existentes). O mesmo vale para o autocompletar (`editor_ui.rs` ~75, 111, 2049, 2079). Testes: `Reunião [2026]` e `Node.js`.
- **D11, renomear ignora "Atualizar links automaticamente".** Com a opção desligada e pelo menos um link afetado, abrir a mesma confirmação que o mover usa (`src/app.rs` ~7345). Ajustar o texto de ~6790.
- **Renomear com o nome selecionado.** Quando o diálogo ganha foco, selecionar uma única vez do último `/` até o último `.`; ponto na posição 0 não conta, e pasta seleciona tudo. Usar `TextEditState::set_ccursor_range`, conferido em vendor/egui. Teste de tela.

### F-C · Editor e tabela (s-h) — `editor.rs`, `editor_ui.rs` (exceto as linhas do autocompletar de F-B), `tables.rs`, `table_ui.rs`, `vendor/egui/.../text_edit/builder.rs`

- **D7, autocompletar `[[`.** Em `src/editor.rs` ~194, o fim da troca vai até o `]]` da mesma linha, mantendo `|apelido` e `#título` que já existiam. Teste de unidade.
- **D8b, citação.** Enter numa linha `> ` vazia sai da citação: tira o marcador e deixa uma linha em branco antes do texto seguinte (`src/editor.rs` ~967). Teste.
- **D9, tabela sem `|` nas pontas.** Em `write_cell` (`src/tables.rs:197`), se a linha não tem `|` externo e a célula de borda fica vazia, reescrever a linha com `|` externos. Teste com `a|b / -|- / 1|2`.
- **D13, âncora da seleção.** No `vendor/egui` text_edit (~builder.rs:868) e em `table_ui.rs` ~1089, usar a posição do aperto (`press_origin`) como âncora, e não a posição atual, quando aperto e movimento chegam no mesmo quadro. Registrar o remendo em `vendor/UPSTREAM.md`.
- **D14, tabela.** O cursor exatamente antes da tabela não conta como dentro (`table_ui.rs:520`). Enquanto o botão estiver apertado, congelar o modo (fonte ou renderizada) de cada tabela.
- **D15.** Alt+↑/↓ e duplicar linha trocam só o conteúdo das linhas, deixando os separadores (CRLF/LF) no lugar, inclusive na última linha sem quebra (`editor.rs` ~1128). Teste com `a\r\nb`.
- **D16.** "Substituir tudo" numa passada só: copiar trechos e substituições a partir das faixas ordenadas, sem procurar de novo (`editor_ui.rs` ~1154-1220). Teste com 10 mil ocorrências comparando o resultado.
- **Contagem da seleção.** Com seleção, a barra de status (`src/app.rs` ~9119; função `contar_palavras` existente) mostra também "N palavras, M caracteres selecionados". Teste de tela. É o único toque desta fatia em `app.rs`, numa linha.

### F-D · Leitura (s-h) — `preview.rs`, `export.rs`, módulos novos `src/video_card.rs` e `src/dataview/`

- **D8a, quebra de linha simples.** Na Leitura (`src/preview.rs:435`) e na exportação (`src/export.rs:377`), `SoftBreak` vira quebra de linha. A exceção é `strictLineBreaks: true` em `.obsidian/app.json`, lido junto das outras opções do Obsidian (procurar onde se lê `app.json`). Teste de unidade com e sem a opção.
- **D12 + cartão de vídeo.** Só `<iframe src>`: um link solto para o YouTube continua link, para não mudar o comportamento das notas. Na Leitura, o iframe vira cartão em vez de mandar a nota inteira para o renderizador reserva (`preview.rs` ~622-624, 710).
  - O cartão tem título e endereço; o clique abre no navegador (rota de link externo existente).
  - YouTube (`/embed/ID`, `shorts/ID`, `youtu.be/ID`, `watch?v=ID`) abre `https://www.youtube.com/watch?v=ID`.
  - Só http/https.
  - **Miniatura e descrição, só com "imagens remotas" ligada** (`editor_preferences.remote_images`, `src/assets.rs:21`; padrão desligado, como hoje):
    - miniatura por `https://i.ytimg.com/vi/ID/hqdefault.jpg`, via o carregador de imagem do egui que já respeita a guarda;
    - título e canal pelo oEmbed público (`https://www.youtube.com/oembed?url=…&format=json`, sem chave), com `ureq` numa thread e cache em memória por ID, no molde de `historico_fundo.rs` (mpsc + `request_repaint`);
    - **a descrição completa do vídeo não vem do oEmbed** (exigiria a API com chave), então o cartão mostra título, canal e miniatura; dizer isso ao dono.
  - Desligado: cartão com o `title` do iframe ou a URL, sem rede.
  - Testes: cartão sem rede; ID extraído das 4 formas; a nota com iframe não cai no renderizador reserva.
- **Dataview `TABLE`.**
  - Módulo novo `src/dataview/` (analisador e avaliador), ligado na Leitura como o bloco `query` (molde: `src/app/gui_tests/query_leitura.rs` e o código que ele exercita).
  - Subconjunto aceito:
    - `TABLE [WITHOUT ID] col [as "Rótulo"], …`;
    - `FROM "pasta"` ou `[[nota]]` (notas que apontam para ela), unidos por `OR`;
    - `WHERE` com `= != < > <= >=`, `and`, `or`, `!`, `contains(campo, valor)`, `date(today)`, `dur(N days)`;
    - `SORT campo ASC|DESC, …`;
    - campos do frontmatter e `file.name`, `file.link`, `file.mtime`, `file.ctime`, `file.folder`, `file.tags`.
  - A coluna de arquivo vira link clicável.
  - O resto, e `dataviewjs`, mostra "Consulta Dataview não suportada: …" com o bloco como código.
  - Limites de tamanho e de aninhamento; datas absurdas não derrubam. Cache pela revisão do cofre, como o `query`.
  - Testes de unidade do analisador e do avaliador, mais um de tela.

### F-E · Propriedades (s-h) — `metadata.rs`, `properties_ui.rs`

- **D2, editar propriedade reescreve o YAML.** Em `src/metadata.rs` (`set_property`/`remove_property`/`write_properties`, ~48-80), trocar só as linhas da propriedade editada: a linha da chave mais as linhas seguintes indentadas ou com `- `.
  - O resto do cabeçalho fica byte a byte, com comentários e linhas em branco. O comentário na mesma linha fica; se a propriedade for removida, ele vira linha própria. O fim de linha é o do arquivo.
  - Depois, reinterpretar com `serde_yaml_ng` e comparar com o mapa esperado. Se divergir, não gravar e mostrar "Edite esta propriedade no modo Fonte".
  - Testes: comentário, lista `[a, b]`, CRLF, chave nova no fim, remoção.
- **Link clicável em propriedade.**
  - Em `properties_ui.rs` (~272, 372): valor ou item de lista que seja exatamente `[[Nota]]`, `[[Nota|apelido]]` ou `[[Nota#Título]]` aparece como link, com botão de editar ao lado.
  - O clique segue como link do corpo (Ctrl ou botão do meio abre em nova aba), pela rota de link existente.
  - Texto misto continua campo comum. Só exibir não muda o YAML. Teste de tela.

### F-F · Imagem gigante (h-xh) — `vendor/egui/.../load/texture_loader.rs`, `vendor/UPSTREAM.md`

- **D6.** Antes de enviar a textura, se um lado passar de `max_texture_side` (obtido do contexto), reduzir a imagem proporcionalmente, com um filtro simples de média de caixa já disponível ou escrito à mão, sem dependência nova.
  - O tamanho original fica para o layout. O remendo fica registrado em `vendor/UPSTREAM.md`.
  - Teste com o limite artificialmente pequeno.

### F-G · Periódicas e explorador (s-h) — `note_aids.rs`, `file_tree.rs`, `commands.rs`, entrada em `app.rs` só para os comandos

- **Notas periódicas.**
  - Ler `.obsidian/plugins/periodic-notes/data.json`: `weekly`, `monthly`, `quarterly`, `yearly`, cada um com `enabled`, `format`, `folder`, `template`.
  - Formatos padrão: `gggg-[W]ww`, `YYYY-MM`, `YYYY-[Q]Q`, `YYYY`. Conferir se o formatador de data atual (o da nota diária em `note_aids.rs`) aceita `gggg`, `ww` e `Q`, e acrescentar o que faltar.
  - Semana: começar na segunda-feira, que é o padrão do Obsidian com locale pt-BR. Anotar a dúvida no relatório.
  - Comandos na paleta: "Abrir nota semanal/mensal/trimestral/anual". A nota existente abre sem regravar; a que não existe é criada com o modelo (`render_template`/`expand` existentes); periodicidade desligada mostra aviso.
  - Reaproveitar `create_daily`/`daily_date` como molde. Testes de unidade de nome e caminho.
- **Copiar, recortar e colar no explorador.**
  - Área interna por cofre, limpa ao trocar de cofre. Ctrl+C, X e V só com o foco no explorador; nunca rouba o Ctrl+C do editor. Conferir que esses atalhos estão livres no contexto do explorador.
  - Colar cópia nunca sobrescreve: numera "nome 1". Colar recorte usa o mover existente, com atualização de links (`operations.rs`).
  - Menu de contexto com os três itens, ao lado de "Make a copy"/"Move file to" (`src/file_tree.rs:41`). Testes de tela.

### F-H · Desenho: só ver (F1 + F2) (s-h) — `src/excalidraw/` (módulo novo de tela), entrada em `app.rs` e em `preview.rs` para o embed

Seguir `docs/bruno/EXCALIDRAW-PLANO.md` (9b, 9c, 9d, 9e) e o leitor 9a existente (`src/excalidraw/`). **Nada de gravação.**

- **F1, aba de desenho.**
  - Ao abrir `*.excalidraw.md`, uma vista com retângulo, elipse, losango, linha, seta, texto e traço livre, pintada com o `Painter` do egui.
  - Zoom pela roda com Ctrl, pan arrastando com o botão do meio ou com Espaço, e "Ajustar".
  - Botão "Ver como Markdown" volta ao editor atual. A busca ignora o bloco do desenho.
  - Abrir, navegar e fechar deixa o arquivo igual byte a byte.
- **F2, ver por inteiro.**
  - Imagens de `## Embedded Files` (arquivo do cofre), molduras, tema escuro, `![[x.excalidraw]]` renderizado na Leitura.
  - Exportar SVG e PNG para um arquivo escolhido pelo usuário. O PNG usa o `resvg` que já está no lock: conferir que está no Cargo.toml antes; se não estiver, exportar só SVG e anotar.
  - Criar o fixture `tests/fixtures/excalidraw/com-imagem.excalidraw.md` à mão.
- **Testes:** os fixtures existentes renderizam ou mostram erro claro; teste de que não há escrita; teste de tela da troca de modo.

## Orquestração (/orquestra)

1. **Preparação (orquestrador, Opus).**
   - Criar as 8 worktrees `C:/dev/_wt/u27-<fatia>` a partir da main atual.
   - Grep em `aprendizados.md` da skill (`worktree`, `commit`, `vendor`, `egui`).
   - Escrever os briefs no formato da skill (Contexto, Objetivo, Ler antes, Escrever, Contrato, Passos, Armadilhas, Não fazer, Pronto quando, Devolva), copiando a seção da fatia deste plano e as "Regras para todo executor".
2. **Fan-out, em duas ondas de 4**, para não pesar o PC: só leitura e escrita de arquivo, mas são 8 agentes.
   - Onda 1: F-B, F-C, F-E, F-F.
   - Onda 2: F-A, F-D, F-G, F-H.
   - Modelos: s-h para todas, exceto F-F (h-xh).
3. **Verificação por fatia (orquestrador, sem compilar).**
   - Ler o diff inteiro contra a régua: sala limpa (nenhum nome privado do original), i18n, sem atalho tomado, sem dependência nova, teste que reproduz.
   - Conferir 3 a 5 chamadas de API contra `vendor/egui`.
   - Reprovado volta ao executor com a lista.
   - Commitar na branch da fatia.
4. **Integração.**
   - Branch `upstream-dez27` a partir da main.
   - Juntar as 8 branches em sequência (F-F, F-E, F-C, F-B, F-D, F-G, F-A, F-H), resolvendo os conflitos de `app.rs` e `i18n.rs` à mão.
   - Push só da branch (não da main), para guardar o trabalho.
5. **Bateria (quando o dono liberar o PC).**
   - Na worktree da integração, com `CARGO_TARGET_DIR` exclusivo e `CARGO_BUILD_JOBS` baixo: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo test --tests`.
   - Corrigir os erros de compilação (esperados, porque nada foi compilado) em micro commits.
   - Depois, um verificador independente (Opus ou Sonnet, com contexto limpo) tenta quebrar D1, D2, D3 e D4 com casos próprios.
6. **Main.** Avanço da main para `upstream-dez27` só com a bateria verde. Depois push e conferência do CI. Atualizar `UPSTREAM-2026-12-27.md` com o estado item a item e a memória `upstream-dez27`.

## Verificação

- **Antes da bateria:** revisão de diff por fatia (passo 3). Nada é declarado pronto sem compilar.
- **Na bateria:**
  - fmt, clippy e todos os testes, incluindo os de tela novos, um por defeito;
  - teste manual nenhum na tela do dono, só egui_kittest;
  - o cartão de vídeo com rede só é testado com a URL do oEmbed falsa (servidor local no teste) ou por injeção do resultado, sem sair para a internet no CI.
- **Ida e volta com o Obsidian:**
  - D2: arquivo com comentários e CRLF fica idêntico fora da propriedade editada;
  - F-H: um `.excalidraw.md` aberto e fechado continua com o mesmo hash.

## Arquivos críticos

`src/app.rs`, `src/vault.rs`, `src/operations.rs`, `src/paths.rs`, `src/unlinked.rs`, `src/editor.rs`, `src/editor_ui.rs`, `src/tables.rs`, `src/table_ui.rs`, `src/preview.rs`, `src/export.rs`, `src/metadata.rs`, `src/properties_ui.rs`, `src/session.rs`, `src/vaults.rs`, `src/main.rs`, `src/note_aids.rs`, `src/file_tree.rs`, `src/commands.rs`, `src/i18n.rs`, `src/excalidraw/`, `vendor/egui/` (text_edit e texture_loader) e `vendor/UPSTREAM.md`.

Novos: `src/uri.rs`, `src/video_card.rs`, `src/dataview/`, a vista do desenho em `src/excalidraw/` e `src/app/gui_tests/u27_*.rs`.
