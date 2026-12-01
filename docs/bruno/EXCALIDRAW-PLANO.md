# Excalidraw no Rustidian: plano detalhado

Escrito em 01/12/2026, no worktree `C:/dev/_wt/rustidian-dez` (branch `conceitos-dez`). Este documento é só o plano: nada foi compilado nem commitado e nenhum código mudou.

**Sala limpa.** O original (`upstream/main`, commit 505665d) foi lido só para entender o comportamento e os erros dele. Aqui só há conceitos e o nosso desenho: nenhum trecho de código dele nem nomes de funções privadas dele. Quem for implementar **não lê o original**; lê este documento.

**Fontes.** Tudo que vem do plugin do Obsidian ou do Excalidraw tem URL. Cada afirmação sobre o formato está marcada:
- **[C]** confirmado numa fonte primária: o código do plugin, o código do Excalidraw ou um arquivo real feito pelo plugin;
- **[S]** suposição, que precisa ser conferida com o arquivo real do dono.

Escala de esforço: **P** é menos de meio dia; **M** é um a dois dias; **G** são vários dias.

---

## 1. Resumo para o dono

1. Um arquivo `Nome.excalidraw.md` do seu cofre abre numa aba que mostra o **desenho**, e não o bloco de texto comprimido.
2. Na primeira etapa, o desenho só aparece: dá para dar zoom, arrastar a tela e ajustar à tela. **Nada é gravado**, então o arquivo não muda nem um byte.
3. O seletor de modo do cabeçalho troca entre "Excalidraw" e "Markdown". Em "Markdown" você vê o arquivo cru, como no Obsidian.
4. Numa nota, `![[Nome.excalidraw]]` aparece como uma figura do desenho, na Leitura e na pré-visualização ao vivo. Um clique abre o desenho.
5. Imagens que você colou no Obsidian aparecem, porque o Rustidian lê a seção `## Embedded Files` e acha o arquivo no cofre.
6. A edição (desenhar formas, setas, texto, mover, apagar, desfazer) só vem **depois** de você mandar um desenho real feito no seu Obsidian. Ele serve de prova de que o Obsidian continua abrindo o que o Rustidian gravar.
7. Quando a edição chegar, o arquivo é gravado só no fim de cada gesto (ao soltar o mouse ou confirmar um texto) e pelo autosave que já existe. Nunca é gravado a cada movimento.
8. O Rustidian mantém o formato que o arquivo já tem: o que veio comprimido sai comprimido. A seção `## Text Elements` é mantida em dia, senão o Obsidian desfaz os seus textos.
9. O texto fora do bloco do desenho (frontmatter, aviso e seções) nunca é reescrito, exceto a lista de textos quando um texto muda.
10. Um desenho novo sai pelo comando "Excalidraw: novo desenho", com a pasta e o nome que o plugin do seu Obsidian usa (lidos da configuração do plugin no cofre).

---

## 2. O formato `.excalidraw.md`

### 2.1 Fontes consultadas

| Fonte | O que confirma |
|---|---|
| https://github.com/zsviczian/obsidian-excalidraw-plugin/blob/master/src/shared/ExcalidrawData.ts | Seções, `^id`, prioridade do Text Elements, Embedded Files, Element Links, apagados e `files` esvaziado |
| https://github.com/zsviczian/obsidian-excalidraw-plugin/blob/master/src/shared/excalidrawMarkdownParsing.ts | Expressões que acham `## Drawing`, `json` e `compressed-json` e o molde do bloco com `%%` |
| https://github.com/zsviczian/obsidian-excalidraw-plugin/blob/master/src/utils/sceneDataUtils.ts | Compressão LZ-String em base64, em pedaços de 256 caracteres separados por linha em branco |
| https://github.com/zsviczian/obsidian-excalidraw-plugin/blob/master/src/shared/TextMode.ts | Significado de `parsed`, `raw` e `locked` |
| https://github.com/zsviczian/obsidian-excalidraw-plugin/blob/master/src/constants/constants.ts | Chaves de frontmatter (`excalidraw-plugin`, `excalidraw-open-md` etc.), frontmatter padrão, aviso e desenho em branco |
| https://github.com/zsviczian/obsidian-excalidraw-plugin/blob/master/src/core/settingsDefaults.ts | Configurações padrão: `compress: true`, pasta `Excalidraw`, prefixo `Drawing ` e data `YYYY-MM-DD HH.mm.ss` |
| https://github.com/zsviczian/obsidian-excalidraw-plugin/blob/master/tests/fixtures/2389.excalidraw.md | **Arquivo real** feito pelo plugin 2.12.4 (anexo de uma issue); decodificado por mim para conferir |
| https://github.com/excalidraw/excalidraw/blob/master/packages/element/src/types.ts | Campos de cada tipo de elemento |
| https://github.com/excalidraw/excalidraw/blob/master/packages/common/src/constants.ts | Números das fontes, arredondamento e versão do esquema (2) |
| https://plus.excalidraw.com/docs/sdk/codebase/json-schema | Topo do JSON (`type`, `version`, `source`, `elements`, `appState`, `files`) e forma de `files` |

O `package.json` do plugin no `master` usa `lz-string ^1.5.0` e `@zsviczian/excalidraw 0.18.150` **[C]**. Esse Excalidraw é uma cópia do plugin, um pouco atrás do `master` do Excalidraw. Isso importa para as ligações de seta (ver 2.5).

### 2.2 Estrutura do arquivo, de cima para baixo

1. **Frontmatter** **[C]**. O padrão do plugin é `---`, uma linha em branco, `excalidraw-plugin: parsed`, `tags: [excalidraw]`, uma linha em branco e `---`. O arquivo real 2389 é exatamente assim.
2. **Linha de aviso** **[C]**: `==⚠  Switch to EXCALIDRAW VIEW in the MORE OPTIONS menu of this document. ⚠== You can decompress Drawing data with the command palette: 'Decompress current Excalidraw file'. For more info check in plugin settings under 'Saving'`, seguida de duas linhas em branco. O usuário pode escrever Markdown livre entre o frontmatter e `# Excalidraw Data` (é o "lado nota" do desenho) **[S, forte]**.
3. **`# Excalidraw Data`** **[C]**, uma linha em branco e **`## Text Elements`** **[C]**.
   - Cada texto vivo do desenho vira `texto cru ^idDoElemento`, seguido de uma linha em branco **[C]**. O plugin escreve `${raw} ^${id}\n\n`.
   - O `id` tem **8 caracteres** **[C]**: a leitura usa `\s\^(.{8})\n+`. Ids maiores são trocados pelo plugin por um novo (nanoid) **[C]**.
   - O texto pode ter várias linhas; o `^id` fica no fim da última **[S, forte]**.
   - Textos apagados (`isDeleted: true`) não entram nessa seção, mas continuam no JSON **[C]**: o arquivo 2389 tem um texto apagado no JSON e fora da lista.
4. **`## Element Links`** **[C]**, opcional. São linhas `id: link`, com um id de 8 caracteres (a leitura usa `^(.{8}):\s*(.*)$`). Por exemplo, `Ab12Cd34: [[Outra nota]]`.
5. **`## Embedded Files`** **[C]**, opcional. São linhas `fileId: [[caminho/no/cofre.png]]`, com um sufixo opcional de mapa de cores. Também podem ser `fileId: https://...` (imagem da web) ou `fileId: $$latex$$` (equação). Versões antigas usavam `# Embedded files` e `# Element Links` com um `#` só; o plugin ainda lê esses nomes **[C]**.
6. **`%%`** numa linha **[C]**. Abre um comentário do Obsidian, para a Leitura do Obsidian não mostrar o bloco. Se o usuário comentou também a seção de textos, há um `%%` antes de `# Excalidraw Data` e nenhum aqui **[C]**.
7. **`## Drawing`** **[C]** e o bloco cercado:
   - `` ```json `` com o JSON em texto **[C]**; ou
   - `` ```compressed-json `` com o JSON comprimido em LZ-String base64 (`compressToBase64`) **[C]**. Ele é cortado em pedaços de **256 caracteres**, cada um seguido de `\n\n`, sem o `\n\n` final **[C]**. Para ler, tiram-se só `\n` e `\r` **[C]**.
8. Uma linha com `` ``` `` e, logo depois, uma linha com `%%` (fim do comentário) **[C]**. O plugin escreve `` ## Drawing\n```compressed-json\n<dados>\n```\n%% ``.

Como o plugin acha o bloco **[C]**: o título tem de estar numa linha própria (`\n##? Drawing\n`, isto é, `# Drawing` ou `## Drawing`), seguido da primeira cerca `json` ou `compressed-json`. Na leitura, o JSON é cortado no último `}` (um conserto para quando a sincronização junta dois arquivos).

**Modos de texto (`excalidraw-plugin`)** **[C]**:
- `parsed` e `locked` são o modo "interpretado": `[[link|apelido]]` aparece como "apelido" e `![[nota]]` é trocado pelo conteúdo;
- qualquer outro valor (`raw`) é o modo "cru": o texto aparece com a marcação.

**Nada disso é "abrir como texto".** Quem pede para abrir como Markdown é outra chave, `excalidraw-open-md: true` **[C]**.

**Outras chaves de frontmatter** **[C]**: `excalidraw-open-md`, `excalidraw-embed-md`, `excalidraw-default-mode`, `excalidraw-font`, `excalidraw-font-color`, `excalidraw-border-color`, `excalidraw-autoexport`, `excalidraw-export-*`, `excalidraw-link-prefix`, `excalidraw-url-prefix`, `excalidraw-link-brackets`, `excalidraw-onload-script`, `excalidraw-css`, `excalidraw-mask`, `excalidraw-thumbnail` e `excalidraw-anchors`. Nós lemos só `excalidraw-plugin` e `excalidraw-open-md`; as outras ficam intactas.

**Prioridade do texto** **[C]**: no código do plugin, "The Markdown # Text Elements take priority over the JSON text elements". Ao abrir, o texto de cada elemento vem da seção `## Text Elements`, e não do JSON. Consequências:
- um texto JSON sem entrada na seção é aceito (o plugin acrescenta a entrada);
- uma entrada sem elemento no JSON é ignorada;
- **mudar um texto só no JSON é desfeito pelo Obsidian.**

**Imagens** **[C]**: depois de sincronizar, o plugin esvazia `files` (`{}`) e grava cada imagem como arquivo no cofre, listado em `## Embedded Files`. O `fileId` do elemento `image` liga o elemento à linha da seção. A exceção é o "modo de compatibilidade" (arquivos `.excalidraw` puros), em que `files` guarda o `dataURL`.

### 2.3 O JSON (`type: "excalidraw"`)

Topo **[C]**:
- `type` vale `"excalidraw"`;
- `version` vale `2`;
- `source` é a URL de quem gravou; no plugin, a página da versão, por exemplo `https://github.com/zsviczian/obsidian-excalidraw-plugin/releases/tag/2.12.4`;
- `elements` é a lista na ordem de pintura (o primeiro fica no fundo);
- `appState` guarda o estado da tela;
- `files` vai de `fileId` para `{mimeType, id, dataURL, created, lastRetrieved}`.

O desenho em branco do plugin traz `appState: {gridSize: null, viewBackgroundColor: "#ffffff"}` **[C]**.

`appState` no arquivo real **[C]**: `theme`, `viewBackgroundColor`, os `currentItem*` (cor, preenchimento, fonte e ponta de seta atuais), `scrollX`, `scrollY`, `zoom: {value}`, `gridSize`, `gridStep`, `gridModeEnabled`, `gridColor`, `frameRendering`, `objectsSnapModeEnabled` e `activeTool`. **Nós não mexemos em `appState`**: zoom e posição ficam só na memória do Rustidian.

### 2.4 Campos comuns a todo elemento **[C]**

| Campo | Tipo | Para que serve |
|---|---|---|
| `id` | texto | Identidade (nanoid de 21 caracteres nas formas; 8 nos textos do plugin) |
| `type` | texto | `rectangle`, `diamond`, `ellipse`, `text`, `line`, `arrow`, `freedraw`, `image`, `frame`, `magicframe`, `embeddable`, `iframe` |
| `x`, `y`, `width`, `height` | número | Caixa sem rotação, em coordenadas da cena |
| `angle` | número (radianos) | Rotação em torno do centro da caixa |
| `strokeColor`, `backgroundColor` | texto | Cor CSS (`#1e1e1e`, `transparent`) |
| `fillStyle` | `hachure`, `cross-hatch`, `solid` ou `zigzag` | Preenchimento |
| `strokeWidth` | número | Espessura |
| `strokeStyle` | `solid`, `dashed` ou `dotted` | Estilo do traço |
| `roughness` | número (0 arquiteto, 1 artista, 2 cartunista) | Quanto o traço "treme" |
| `roundness` | `null` ou `{type, value?}` | 1 legado, 2 proporcional (25%), 3 adaptativo (raio até 32) |
| `opacity` | 0 a 100 | Opacidade |
| `seed` | inteiro | Semente do traço à mão (o mesmo desenho em toda pintura) |
| `version` | inteiro | Sobe 1 a cada mudança; serve para conciliar versões |
| `versionNonce` | inteiro aleatório | Trocado a cada mudança; desempata versões iguais |
| `index` | texto ou `null` | Índice fracionário de ordem (por exemplo `"a3G"`) |
| `isDeleted` | booleano | Apagado (fica no arquivo para conciliar) |
| `groupIds` | lista de texto | Grupos, do mais interno ao mais externo |
| `frameId` | texto ou `null` | Moldura que contém o elemento |
| `boundElements` | `null` ou lista de `{id, type}` | Textos e setas presos a este elemento |
| `updated` | inteiro (ms desde 1970) | Hora da última mudança |
| `link` | texto ou `null` | Link do elemento |
| `locked` | booleano | Travado |
| `customData` | objeto, opcional | Dados de terceiros |

O `types.ts` atual também tem `created`.

### 2.5 Campos por tipo **[C]**, salvo marcação

- **`rectangle`, `diamond`, `ellipse`:** só os comuns.
- **`text`:** `text` (já quebrado em linhas para caber), `originalText` (sem as quebras automáticas), `fontSize`, `fontFamily`, `textAlign` (`left`, `center` ou `right`), `verticalAlign` (`top`, `middle` ou `bottom`), `containerId` (a forma que contém o texto, ou `null`), `autoResize` e `lineHeight` (sem unidade; por exemplo `1.25`).
  - O plugin acrescenta **`rawText`** (o texto com a marcação Markdown) **[C, arquivo real]**.
  - O `master` do Excalidraw tem ainda `baseFontSize` e `labelPosition`.
- **`line` e `arrow`:** `points` (lista de `[x, y]` **relativos** a `x`,`y` do elemento; o primeiro é `[0,0]`), `startBinding`, `endBinding`, `startArrowhead` e `endArrowhead`.
  - Pontas possíveis: `arrow`, `bar`, `circle`, `circle_outline`, `triangle`, `triangle_outline`, `diamond`, `diamond_outline`, `cardinality_*`, e as antigas `dot` e `crowfoot_*`.
  - `arrow` tem ainda `elbowed`.
  - Que os pontos são relativos é **[S, forte]**: o `types.ts` não diz; o original trata assim e o Excalidraw sempre fez assim.
  - **Ligação de seta:** no `master` do Excalidraw ela é `{elementId, fixedPoint: [fx, fy], mode}` **[C]**. Em versões anteriores, que podem ser as do plugin do dono, é `{elementId, focus, gap}`, às vezes com `fixedPoint` **[S]**. **Ler as duas formas e preservar a que veio.**
- **`freedraw`:** `points`, `pressures`, `simulatePressure` e, no `master`, `strokeOptions`.
- **`image`:** `fileId`, `status` (`pending`, `saved` ou `error`), `scale` (`[sx, sy]`, espelhamento) e `crop` (`null` ou recorte).
- **`frame` e `magicframe`:** `name`.
- **`embeddable` e `iframe`:** só os comuns. O endereço fica no `link`.

**Números das fontes (`fontFamily`)** **[C]**:

| Número | Fonte | Observação |
|---|---|---|
| 1 | Virgil | A antiga, à mão |
| 2 | Helvetica | |
| 3 | Cascadia | Monoespaçada |
| 5 | Excalifont | Padrão atual, à mão |
| 6 | Nunito | |
| 7 | Lilita One | |
| 8 | Comic Shanns | |
| 9 | Liberation Sans | |
| 10 | Assistant | |

Tamanho padrão: 20 **[C]**. O arquivo real usa a fonte 5 e `lineHeight: 1.25` **[C]**.

### 2.6 Exemplo mínimo, escrito por mim

Uma caixa com o texto "Compras da semana" dentro, uma seta saindo dela e uma imagem do cofre. O bloco está em `json` só para dar para ler; o plugin, por padrão, grava `compressed-json`.

````markdown
---

excalidraw-plugin: parsed
tags: [excalidraw]

---
==⚠  Switch to EXCALIDRAW VIEW in the MORE OPTIONS menu of this document. ⚠== You can decompress Drawing data with the command palette: 'Decompress current Excalidraw file'. For more info check in plugin settings under 'Saving'


# Excalidraw Data

## Text Elements
Compras da semana ^Tq7mW2xa

## Element Links
Bx81kLmZ: [[Lista de compras]]

## Embedded Files
9f3e0c7a51d2: [[Anexos/recibo.png]]

%%
## Drawing
```json
{"type":"excalidraw","version":2,"source":"rustidian","elements":[
 {"id":"Bx81kLmZ","type":"rectangle","x":0,"y":0,"width":220,"height":90,"angle":0,
  "strokeColor":"#1e1e1e","backgroundColor":"#a5d8ff","fillStyle":"solid","strokeWidth":2,
  "strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":[],"frameId":null,"index":"a0",
  "roundness":{"type":3},"seed":40112,"version":3,"versionNonce":771203,"isDeleted":false,
  "boundElements":[{"id":"Tq7mW2xa","type":"text"},{"id":"Ar9pQ0zN","type":"arrow"}],
  "updated":1764590000000,"link":"[[Lista de compras]]","locked":false},
 {"id":"Tq7mW2xa","type":"text","x":20,"y":32,"width":180,"height":25,"angle":0,
  "strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,
  "strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":[],"frameId":null,"index":"a1",
  "roundness":null,"seed":9001,"version":2,"versionNonce":55120,"isDeleted":false,
  "boundElements":[],"updated":1764590000000,"link":null,"locked":false,
  "text":"Compras da semana","rawText":"Compras da semana","originalText":"Compras da semana",
  "fontSize":20,"fontFamily":5,"textAlign":"center","verticalAlign":"middle",
  "containerId":"Bx81kLmZ","autoResize":true,"lineHeight":1.25},
 {"id":"Ar9pQ0zN","type":"arrow","x":220,"y":45,"width":140,"height":0,"angle":0,
  "strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,
  "strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":[],"frameId":null,"index":"a2",
  "roundness":{"type":2},"seed":3141,"version":5,"versionNonce":90211,"isDeleted":false,
  "boundElements":null,"updated":1764590000000,"link":null,"locked":false,
  "points":[[0,0],[140,0]],"startBinding":{"elementId":"Bx81kLmZ","focus":0,"gap":1},
  "endBinding":null,"startArrowhead":null,"endArrowhead":"arrow","elbowed":false},
 {"id":"Im5cV3bn","type":"image","x":400,"y":0,"width":160,"height":120,"angle":0,
  "strokeColor":"transparent","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,
  "strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":[],"frameId":null,"index":"a3",
  "roundness":null,"seed":2718,"version":1,"versionNonce":1234,"isDeleted":false,
  "boundElements":null,"updated":1764590000000,"link":null,"locked":false,
  "fileId":"9f3e0c7a51d2","status":"saved","scale":[1,1],"crop":null}
],"appState":{"gridSize":null,"viewBackgroundColor":"#ffffff"},"files":{}}
```
%%
````

A forma comprimida do mesmo arquivo muda só o miolo. A cerca vira `` ```compressed-json ``, seguida de linhas de 256 caracteres base64 com uma linha em branco entre elas, e depois `` ``` `` e `%%`.

---

## 3. O que o original fez

### 3.1 Comportamento

Para o usuário, o original tem uma aba de desenho para `.excalidraw` e `.excalidraw.md`:
- formas com preenchimento sólido e hachura, traço contínuo, tracejado e pontilhado, opacidade e rotação;
- redimensionar, agrupar, copiar, recortar, colar, duplicar e ordem das camadas;
- texto dentro de forma e setas presas às formas;
- imagem colada, molduras e travar a ferramenta;
- desfazer e refazer, e um botão para ver o Markdown cru.

O desenho é limpo (`roughness` é ignorado). Há um comando e um botão "novo desenho", e um desenho de demonstração montado à mão.

### 3.2 O que funciona e vale como ideia

1. **Preservar o que não entende.** Ele guarda o JSON inteiro como valor genérico e só mexe nas chaves que conhece; tudo fora do bloco fica igual.
2. **Detectar desenho** pelo fim do nome (`.excalidraw` ou `.excalidraw.md`) ou pela chave `excalidraw-plugin` no frontmatter.
3. **Abrir e fechar sem mexer não grava nada.** Ele compara o texto novo com o atual antes de marcar a aba.
4. **Desfazer próprio do desenho,** separado do desfazer do editor, e zerado quando o arquivo muda por fora.
5. **Ajustar à tela ao abrir,** e zoom ancorado no ponteiro.
6. **Erros claros** (sem bloco, JSON inválido, sem `elements`), com uma saída para o Markdown cru.

### 3.3 Erros que **não** devemos repetir

| # | Erro do original | Consequência | O que fazemos |
|---|---|---|---|
| E1 | Lê `compressed-json` e **grava `json`** | O arquivo do dono muda de formato e cresce 3 a 5 vezes sem ele pedir | Gravar no mesmo formato que veio (seção 4.4) |
| E2 | Regrava o JSON **reformatado** (com recuo) | A diferença cobre o bloco inteiro; o histórico e o sync carregam tudo | Comprimido: formatação compacta, igual à do plugin. `json`: copiar o estilo de recuo do original |
| E3 | Atualiza o texto do documento **a cada mudança**, inclusive no meio do arrasto | Gravações e versões de histórico a cada pausa de 600 ms num arrasto longo | Só ao fim do gesto (soltar o mouse, Enter no texto, comando concluído) |
| E4 | **Relê o arquivo inteiro e copia todos os elementos a cada quadro** | Lento em desenhos grandes; o comprimido seria descomprimido 60 vezes por segundo | Ler uma vez por revisão do documento; guardar a cena na memória da aba |
| E5 | Não sobe `version` nem `versionNonce`, nem atualiza `updated`, ao editar | O Excalidraw concilia por versão e pode descartar a nossa mudança quando o mesmo desenho está aberto no Obsidian **[S, forte]** | Toda mudança de elemento: `version + 1`, `versionNonce` novo e `updated` = agora |
| E6 | **Não atualiza `## Text Elements`** | No modo `parsed`, o Obsidian dá prioridade à seção: **o texto editado volta ao antigo** ao abrir no Obsidian **[C]** | Regravar a seção quando algum texto muda (seção 4.4) |
| E7 | Imagem colada vai como `dataURL` dentro do JSON | O arquivo incha; o plugin depois a extrai para o cofre | Gravar a imagem como arquivo do cofre e uma linha em `## Embedded Files` |
| E8 | Ignora `## Embedded Files` | Imagens feitas no Obsidian (`files` vazio) não aparecem | Resolver `fileId` → `[[caminho]]` → arquivo do cofre |
| E9 | Acha o bloco procurando o texto `# Drawing` em **qualquer lugar** | Um texto do usuário com "# Drawing" confunde a leitura | Título numa linha própria, como o plugin (`^##? Drawing$`) |
| E10 | Fecha o bloco na **primeira** sequência de três crases | Um texto do desenho com três crases dentro do JSON corta o bloco | A cerca de fechamento é uma linha que começa com três crases (o JSON gravado pelo Excalidraw não tem quebra de linha crua dentro de texto) |
| E11 | Trata `.excalidraw` como documento de texto em geral | `[[X.excalidraw]]`, que no Obsidian aponta para `X.excalidraw.md`, pode deixar de resolver **[S]** | Não mexer em `is_text_document`; `.excalidraw` puro entra por uma regra própria |
| E12 | Validação só em ciclo interno; demonstração feita à mão com `# Drawing` e `json`, sem `# Excalidraw Data` | Nada foi provado contra o plugin | Provar com o arquivo real do dono (checklist da seção 6) |
| E13 | Desfazer guarda uma cópia de **todos** os elementos a cada passo | Muita memória em desenhos grandes | Desfazer guarda só os elementos que mudaram (antes e depois) |
| E14 | Não há desenho embutido numa nota nem na Leitura | `![[x.excalidraw]]` não aparece | Fatia 9d |
| E15 | Ignora as fontes à mão (`fontFamily` 1 e 5) e usa a fonte da interface | Aceitável; fica só registrado | A mesma escolha no começo (decisão 4) |

---

## 4. A nossa arquitetura

### 4.1 Módulos e arquivos novos

Seguimos o molde do quadro (`src/canvas.rs` na biblioteca `rustidian`, e `src/canvas_ui.rs` no app): a lógica pura e testável fica na biblioteca e a tela fica no app.

| Arquivo | Onde | Responsabilidade |
|---|---|---|
| `src/excalidraw/mod.rs` | biblioteca (`rustidian::excalidraw`) | Detectar se um arquivo é desenho; tipos públicos; reexportações |
| `src/excalidraw/envelope.rs` | biblioteca | Partir o `.md` em pedaços com as **faixas de bytes** de cada um (frontmatter, Text Elements, Element Links, Embedded Files e bloco do desenho); tipo de bloco; fim de linha (LF ou CRLF); recompor só os pedaços trocados |
| `src/excalidraw/lz.rs` | biblioteca | LZ-String base64: descomprimir (9a) e comprimir (9f), sobre unidades UTF-16 como o JavaScript |
| `src/excalidraw/cena.rs` | biblioteca | Modelo em memória: cena, elementos e leitura tipada da geometria; o resto preservado |
| `src/excalidraw/secoes.rs` | biblioteca | Ler e escrever `## Text Elements`, `## Element Links` e `## Embedded Files` |
| `src/excalidraw/indice.rs` | biblioteca (9h) | Índice fracionário (`index`) para elementos novos e para mudar a ordem das camadas |
| `src/excalidraw/escrita.rs` | biblioteca (9f) | Cena → texto novo do arquivo, mexendo só nos pedaços necessários |
| `src/excalidraw/config_plugin.rs` | biblioteca (9g) | Ler `.obsidian/plugins/obsidian-excalidraw-plugin/data.json` (pasta, prefixo, data, compressão e modelo) |
| `src/excalidraw_pintura.rs` | app | Pintar a cena com o `Painter` do egui: formas, setas, texto, imagens, molduras, traço limpo (e à mão na 9m); cache de formas por versão |
| `src/excalidraw_ui.rs` | app | Aba de desenho: câmera (zoom e pan), barra mínima, erros e, a partir da 9h, ferramentas, seleção, alças e desfazer |
| `src/excalidraw_ferramentas.rs` | app (9h+) | Máquina de estados das ferramentas e gestos; funções puras de geometria (acerto, retângulo de seleção, redimensionar e girar) |
| `src/excalidraw_embed_ui.rs` | app (9d) | `![[x.excalidraw]]` numa nota: figura estática com cache e clique para abrir |
| `tests/fixtures/excalidraw/*.excalidraw.md` | testes | Amostras nossas (seção 6) |

O módulo da biblioteca é uma pasta (`src/excalidraw/`) porque terá seis arquivos. Ele entra em `src/lib.rs` como `pub mod excalidraw;`.

### 4.2 Tipos principais (em prosa e pseudo-assinatura)

**Detecção**
- `fn e_desenho(caminho, texto) -> bool`: verdadeiro se o nome termina em `.excalidraw.md` ou `.excalidraw`, ou se o frontmatter (entre o primeiro `---` e o seguinte, aceitando CRLF e BOM) tem a chave `excalidraw-plugin`.
- `fn abrir_como_markdown(texto) -> bool`: `excalidraw-open-md: true` no frontmatter.
- `enum ModoTexto { Interpretado, Cru }`: `parsed` e `locked` são `Interpretado`; qualquer outro valor é `Cru`, como o plugin.

**Envelope**
- `enum TipoBloco { Json, Comprimido }`.
- `struct Envelope`:
  - `original: String`, o texto inteiro como veio, nunca alterado;
  - `fim_de_linha: Lf | Crlf`;
  - `modo: ModoTexto`;
  - `abrir_md: bool`;
  - `secao_textos: Option<Faixa>`, `secao_links: Option<Faixa>` e `secao_arquivos: Option<Faixa>`, as faixas de bytes do **corpo** de cada seção (sem o título);
  - `bloco: Faixa`, a faixa do miolo entre a cerca de abertura e a de fechamento;
  - `tipo: TipoBloco`;
  - `estilo_json`, que no `json` guarda o recuo observado: compacto, tabulação ou N espaços.
- `fn Envelope::ler(texto) -> Result<Envelope, ErroDesenho>`.
- `fn Envelope::json(&self) -> Result<String, ErroDesenho>` descomprime se for preciso. Ela corta o JSON no último `}`, como o plugin.
- `.excalidraw` puro: um `Envelope` sem seções, em que o bloco é o arquivo inteiro (`TipoBloco::Json`).

**Erros** (`enum ErroDesenho`, cada um com uma mensagem pt-BR pelo `i18n`):
- `SemBloco`;
- `BlocoSemFim`;
- `ComprimidoInvalido` (caractere fora do alfabeto ou fluxo truncado);
- `TextoInvalido` (UTF-16 com metade de par substituto, possível no JavaScript e impossível em `String`);
- `JsonInvalido(detalhe)`;
- `SemElementos`;
- `Grande` (acima do limite de segurança, por exemplo 64 MB descomprimidos).

**Seções**
- `struct TextoDaSecao { id: String (8), cru: String }` e `fn ler_textos(corpo) -> Vec<TextoDaSecao>`, que respeita a ordem.
- `fn ler_links(corpo) -> Vec<(id, link)>`.
- `enum ArquivoEmbutido { Cofre { caminho, mapa_cores: Option<String> }, Web(url), Equacao(latex) }` e `fn ler_arquivos(corpo) -> Vec<(file_id, ArquivoEmbutido)>`.

**Cena**
- `struct Cena`:
  - `topo: Map<String, Value>`, o objeto inteiro do topo **menos** `elements` (fica `type`, `version`, `source`, `appState`, `files` e chaves futuras);
  - `elementos: Vec<Elemento>`, na ordem do arquivo;
  - `por_id: HashMap<String, usize>`, um índice reconstruído quando a lista muda;
  - `textos_md: HashMap<id, String>`, da seção Text Elements;
  - `links_md` e `arquivos_md`, das outras seções;
  - `revisao: u64`, que sobe a cada mudança e serve de chave de cache.
- `struct Elemento`:
  - `bruto: Map<String, Value>`, **a fonte da verdade**: o objeto JSON inteiro como veio, na ordem das chaves;
  - `geo: Geometria`, uma leitura tipada derivada do `bruto`, refeita quando o elemento muda;
  - `versao_lida: u64`, o `version` ao ler, para saber se mudou.
- `struct Geometria`: é a parte que a pintura e o acerto usam.
  - `tipo: Tipo`, um enum com os tipos conhecidos e `Desconhecido(String)`;
  - `x, y, largura, altura, angulo` (`f64`);
  - `traco: Cor`, `fundo: Option<Cor>`, `preenchimento`, `espessura`, `estilo_traco`, `aspereza`, `arredondamento`, `opacidade`, `semente`, `apagado` e `travado`;
  - `grupos: Vec<String>`, `moldura: Option<String>` e `link: Option<String>`;
  - e o que é específico do tipo: `pontos` relativos; `pressoes`; `ponta_inicio` e `ponta_fim`; `ligacao_inicio` e `ligacao_fim` (`elementId` e o resto bruto); o texto (`texto`, `tamanho_fonte`, `familia`, `alinhamento`, `alinhamento_vertical`, `altura_linha` e `container`); a imagem (`file_id`, `escala` e `recorte`); `nome` da moldura.
- Campos ausentes ou de tipo errado viram o padrão do Excalidraw (seção 2.4) **só na `Geometria`**. O `bruto` continua sem o campo.

**Edição** (9h em diante): a edição muda o `bruto` por funções da cena.
- `fn mover(id, dx, dy)`, `fn redimensionar(id, caixa_nova)`, `fn girar(id, angulo)`, `fn apagar(ids)`, `fn estilo(ids, chave, valor)`, `fn trocar_texto(id, cru)` e `fn inserir(elemento)`.
- Toda função que muda um elemento chama `fn carimbar(elemento)`: `version += 1`, `versionNonce` = novo `u32` aleatório (`fastrand`, que já está no projeto) e `updated` = agora em ms.
- Apagar **não remove**: marca `isDeleted: true` e carimba, como o Excalidraw faz.

### 4.3 Leitura

1. A aba abre o documento como hoje (`vault.open_document`). O texto inteiro está em `tab.document.text`.
2. Se `e_desenho`, o app lê **uma vez** `Envelope::ler` e depois `Cena::de(envelope)`, e guarda a cena num gerente por aba, como o `canvas_ui::Manager`. A chave é `(id da aba, revisão salva do documento)`. Lê de novo só quando a revisão muda (o arquivo mudou por fora ou o sync trouxe outra versão).
3. A descompressão roda **fora do quadro** se o bloco passar de 256 KB: numa thread, com "Abrindo desenho…" na tela. Abaixo disso, roda direto.
4. Texto exibido de cada elemento `text`:
   - no modo `Interpretado`, mostrar o `text` do JSON (é o que o Obsidian mostrou por último, já quebrado em linhas). Mas se a seção Text Elements tem esse `id` com um texto cru diferente do `rawText` (ou do `originalText`) do JSON, o usuário mexeu no Markdown: mostrar o texto da seção, com os links trocados pelo apelido (`[[a|b]]` → `b`, `[[a]]` → `a`) e com a quebra automática pela largura do contêiner;
   - no modo `Cru`, mostrar o `rawText` (ou o texto da seção), com a marcação.
   - As transclusões `![[nota]]` dentro de texto **não** são expandidas: aparecem como `![[nota]]`. É uma limitação registrada.
5. Elementos `isDeleted: true` não aparecem nem contam para o "ajustar à tela".

### 4.4 Escrita round-trip sem perder nada (9f em diante)

**Princípio:** o arquivo é o `original` com **no máximo dois pedaços trocados**: o corpo de `## Text Elements` e o miolo do bloco `## Drawing`. Em 9l entra um terceiro, o corpo de `## Embedded Files`. Todo o resto é copiado byte a byte do `original`: frontmatter, aviso, Markdown do usuário, `%%`, títulos, cercas e fim do arquivo.

1. **Se a cena não mudou** (nenhum elemento com `version` diferente do lido e a lista igual), não há texto novo. O documento não fica sujo. Abrir, dar zoom, selecionar e fechar não gravam nada.
2. **Miolo do bloco**:
   - JSON do topo = `topo` com `elements` reinserido **na mesma posição de chave em que estava** (guardar o índice da chave ao ler);
   - cada elemento = o seu `bruto`; `serde_json` com `preserve_order` (seção 8) mantém a ordem das chaves;
   - `Json`: serializar no mesmo estilo de recuo do original; se não der para saber, compacto;
   - `Comprimido`: JSON compacto → LZ-String `compressToBase64` sobre UTF-16 → pedaços de 256 caracteres unidos por `\n\n`, igual ao plugin;
   - o fim de linha do original (LF ou CRLF) vale para tudo que geramos.
3. **Text Elements**: só regravar o corpo se o conjunto `(id, texto cru)` dos textos vivos mudou.
   - O corpo novo tem, para cada texto vivo **na ordem dos elementos**: `cru ^id`, linha em branco.
   - O texto cru é o `rawText`, se houver, senão o `originalText`, senão o `text`.
   - Se a seção não existia e há textos, criar `# Excalidraw Data`, linha em branco, `## Text Elements` e o corpo logo antes da linha `%%` que precede `## Drawing`. Se não houver `# Excalidraw Data` nem `%%`, inserir os três antes de `## Drawing`, seguindo o molde do plugin (seção 2.2).
4. **Ids novos**: texto com **8 caracteres**, para o plugin não renomear. Forma com 21 caracteres, no alfabeto do nanoid (`A-Za-z0-9_-`). Testar se o id está livre.
5. **Nunca mexer** em `appState`, `files` (salvo 9l), `source` nem `version` do topo.
6. **Conferência antes de entregar o texto ao autosave**: reler o texto novo com `Envelope::ler` e `Cena::de` e comparar a cena (os mesmos ids, os mesmos `bruto`). Se der diferente, **não grava**, mostra "Não foi possível gravar o desenho com segurança" e mantém o texto anterior. É um seguro contra erro nosso no compressor ou nas faixas.
7. A gravação em disco é a de sempre: `tab.edited()` → autosave (600 ms) → `vault.save` com arquivo temporário e `persist` (atômico), e a recusa de sobrescrever mudança de fora (`conflito`). Nada novo aqui.

**Números:** um elemento que não mudou é reescrito a partir do `bruto`. O `serde_json` imprime o menor texto que volta ao mesmo `f64`, como o JavaScript, mas o expoente pode sair diferente em casos extremos (`1e-7`). No comprimido isso é invisível; no `json` é um ruído mínimo de diferença. **Não** usar `arbitrary_precision`: muda o `Value` no projeto inteiro.

### 4.5 Pintura no egui

**Câmera.** A câmera é `pan: Vec2` (posição da cena no canto) e `zoom: f32`, de 0,1 a 30. A conversão é `tela = origem_do_rect + (cena − pan) × zoom`.
- A roda rola na vertical, e com Shift na horizontal. Ctrl+roda e a pinça dão zoom ancorado no ponteiro.
- O botão do meio ou Espaço + arrastar movem a tela. Shift+1 ajusta à tela (atalho do Excalidraw, só com a aba de desenho focada).
- Ao abrir, ajustar à tela (o plugin faz isso por padrão, `zoomToFitOnOpen: true` **[C]**).
- A câmera **nunca** vai para o arquivo.

**Ordem de pintura.** A da lista. Molduras pintam a borda e o nome por cima; o recorte do conteúdo pela moldura fica para depois.

**Recorte por visibilidade.** Pular elementos cuja caixa (com rotação) não cruza o retângulo visível.

**Formas:**
- **retângulo:** com cantos arredondados conforme `roundness`. Tipo 3: raio = min(32, 25% do menor lado). Tipo 2 e tipo 1: 25% do menor lado;
- **losango:** os quatro pontos médios;
- **elipse:** um polígono de 64 a 128 lados, conforme o tamanho na tela;
- com `angle` diferente de 0, transformar os pontos em torno do centro.

**Preenchimento:**
- `solid`: polígono convexo preenchido. A tesselação do egui aceita polígono convexo; um losango e uma elipse são convexos;
- `hachure`: linhas paralelas a −41°, com espaço de 4 × espessura, recortadas pela forma;
- `cross-hatch`: hachura nos dois sentidos;
- `zigzag`: como hachura;
- os ângulos e espaços exatos do roughjs são **[S]**; aproximação aceita.

**Traço:**
- `solid`: contínuo;
- `dashed`: segmentos de 8 com espaço de 8 + espessura **[S]**;
- `dotted`: segmentos de 1,5 com espaço de 6 + espessura **[S]**.
- A espessura na tela = `strokeWidth × zoom`, com mínimo de 0,5 px.

**Linha e seta:**
- uma polilinha pelos `points` + `x`,`y`;
- com `roundness` não nulo, curva suave pelos pontos (Catmull-Rom convertida em Bézier cúbica, amostrada);
- seta "cotovelo" (`elbowed`) com segmentos retos;
- **pontas** calculadas pelo último segmento: `arrow` (dois traços a ±20°, comprimento = min(30, 4 × espessura + 10)), `triangle` (cheio), `triangle_outline`, `bar`, `circle`, `circle_outline`, `diamond`, `diamond_outline`, `dot` (como `circle`) e as de cardinalidade (traços simples);
- ponta desconhecida: nenhuma, sem erro.

**Traço livre:**
- com `simulatePressure` ou sem `pressures`, polilinha de espessura constante (`strokeWidth` × 1,5 **[S]**);
- com `pressures`, espessura variável por segmento;
- o contorno do perfect-freehand fica para a 9m.

**Texto:**
- linhas do texto a exibir (4.3), separadas por `\n`, uma embaixo da outra com `fontSize × lineHeight × zoom`;
- `textAlign` dentro da largura `width`; se tem `containerId`, centralizar na vertical conforme `verticalAlign` dentro da forma;
- fonte: 3 → monoespaçada do app; todas as outras → fonte proporcional do app, até a decisão 4;
- rotação: pintar com `TextShape` com ângulo (o epaint aceita `angle` em `TextShape`).

**Imagem:**
1. `fileId` → `## Embedded Files` → `[[caminho]]` → `vault.resolve` → arquivo;
2. senão, `files[fileId].dataURL` (modo de compatibilidade);
3. senão, uma caixa cinza com "Imagem não encontrada".

Detalhes da imagem:
- decodificar fora do quadro, com o carregador que o app já usa (`image`, `egui_extras`; SVG por `svg_loader`);
- textura no cache do egui pela chave `(caminho, data de modificação)`;
- `scale` negativo espelha; `crop` recorta pelo UV da textura;
- `Web(url)`: uma caixa com a URL, sem baixar, porque o app não busca nada da rede sozinho;
- `Equacao`: renderizar com o nosso `math` se for barato; senão, uma caixa com o LaTeX.

**Moldura:** retângulo de borda fina e o `name` em cima, à esquerda (o padrão "Frame" quando é `null`).

**`embeddable` e `iframe`:** uma caixa com o `link` e um ícone; clicar abre o link como os links da nota.

**Opacidade:** `opacity / 100` multiplicado no alfa da cor.

**Tema escuro:**
- o fundo da tela é o fundo do app;
- no tema escuro, as cores dos elementos passam pela mesma ideia do Excalidraw (inverter a claridade e manter o matiz); por exemplo, `#1e1e1e` vira um quase branco;
- a fórmula é **[S]**; o que vale é a legibilidade.

**Cache:** o `Vec<Shape>` de cada elemento é guardado pela chave `(id, version, zoom arredondado a 1/64)`. O pan só translada (um `Shape::transform` ou a translação na pintura). Meta: 60 quadros por segundo com 2.000 elementos e 50.000 pontos de traço livre na máquina do dono.

**Traço à mão (opcional, 9m):** imitação do roughjs com a `seed` do elemento.
- Cada lado vira duas curvas levemente desviadas, com amplitude proporcional a `roughness`, usando um gerador aleatório determinístico pela `seed`.
- O mesmo desenho sai sempre igual. **Não** é idêntico ao do Excalidraw (seria preciso o mesmo gerador e a mesma ordem de sorteios do roughjs).

### 4.6 Interação (9h em diante)

**Ferramentas.** Os atalhos de uma tecla valem **só com a aba de desenho focada e sem texto em edição**, e são os mesmos do Excalidraw:

| Tecla | Ferramenta |
|---|---|
| V ou 1 | Seleção |
| H | Mão |
| R ou 2 | Retângulo |
| D ou 3 | Losango |
| O ou 4 | Elipse |
| A ou 5 | Seta |
| L ou 6 | Linha |
| P ou 7 | Lápis |
| T ou 8 | Texto |
| E ou 0 | Borracha |
| Q | Travar a ferramenta |

Esses atalhos não chocam com os globais, que são todos com Ctrl. Antes de fixar cada um, conferir em `src/hotkeys.rs` que nenhum comando global usa tecla sem modificador. Registrar todos em `hotkeys.rs` como `fixed(...)`, com a descrição "No desenho do Excalidraw: …", para aparecerem na lista de atalhos.

**Atalhos com Ctrl na aba de desenho:**
- Ctrl+Z, Ctrl+Y e Ctrl+Shift+Z: desfazer e refazer **do desenho**, como o quadro já faz (`canvas_ui`);
- Ctrl+C, Ctrl+X e Ctrl+V: copiar, recortar e colar como JSON `excalidraw/clipboard`, compatível com o Excalidraw;
- Ctrl+A: selecionar tudo;
- Ctrl+D: duplicar (no editor é "próxima ocorrência", mas aqui não há editor de texto);
- Ctrl+G e Ctrl+Shift+G: agrupar e desagrupar, **só se** `hotkeys.rs` não tiver Ctrl+G;
- Ctrl+] e Ctrl+[: ordem das camadas, **só se** estiverem livres;
- Delete e Backspace: apagar;
- setas: mover 1 px, e com Shift 10 px;
- Esc: cancelar o gesto ou soltar a seleção.

**Gestos:**
- **criar:** pressionar e arrastar até soltar. Com Shift, proporção 1:1. Uma forma com menos de 2 px em algum lado é descartada;
- **linha e seta de vários pontos:** um clique por ponto; Enter, Esc ou um duplo clique terminam;
- **lápis:** recolher pontos a cada movimento, com distância mínima de 1 px na cena;
- **texto:** clique abre um `TextEdit` sobreposto na posição; Enter + Ctrl ou clicar fora confirmam; Esc cancela. Duplo clique numa forma cria ou edita o texto dentro dela;
- **seleção:** clique (o elemento do topo sob o ponteiro, com tolerância de 6 px na tela) ou retângulo de seleção (tudo que **cruza** o retângulo, ignorando os apagados e os travados). Shift soma à seleção. Clicar num membro de grupo seleciona o grupo; duplo clique entra no grupo;
- **alças:** oito alças de redimensionar e uma de girar acima da caixa. Os pontos relativos de linhas e traços são escalados. Com Shift, mantém a proporção; com Alt, redimensiona a partir do centro;
- **mover:** arrastar a seleção. Setas presas acompanham, recalculando a ponta presa até a borda da forma. O texto preso acompanha o contêiner.

**Durante o gesto**, só a cena na memória muda, e a tela repinta. **No fim do gesto**:
1. um passo de desfazer;
2. `escrita` gera o texto novo;
3. conferência;
4. `tab.document.text` recebe o texto novo;
5. `tab.edited()`.

**Desfazer:** uma pilha de passos. Cada passo é uma lista de `(id, bruto_antes: Option, bruto_depois: Option)`; o `None` é para o elemento que não existia. Mais os textos da seção, se mudaram. Limite de 200 passos. Fica separado do desfazer do editor. A pilha é zerada se a revisão do documento muda por fora (sync, outro programa), como o original fazia bem.

### 4.7 Integração com o app

**Abas e visões:**
- não há visão nova no enum `View`. Uma aba é "de desenho" quando `e_desenho(caminho, texto)` e `view` não é `Source` nem `Graph`, o mesmo molde de `canvas_ui::is_canvas_tab`;
- o seletor de modo do cabeçalho ganha o item "Excalidraw" para esses arquivos. "Markdown" é a visão `Source` de hoje;
- ao abrir: `excalidraw-open-md: true` → `Source`; senão, desenho;
- o `Ctrl+Shift+B` (ciclo Nota, Quadro e Lista) ignora abas de desenho, porque sem isso procuraria `X.excalidraw.canvas`.

**Leitura (`View::Read`) de um desenho:** o desenho **sem ferramentas**, só zoom e pan. A Leitura também é o modo das fatias 9a a 9e.

**Nome na interface:** o `i18n` já usa "Desenho" para o Canvas do Obsidian (`"Canvas" => "Desenho"`). Para não confundir, o Excalidraw aparece como **"Excalidraw"** nos seletores, e as ações dizem "desenho do Excalidraw". Todos os textos novos passam por `i18n::t` (inglês → pt-BR), como o resto do app.

**Embutido numa nota (`![[X.excalidraw]]`, `![[X.excalidraw.md]]`, `![[X.excalidraw|400]]`):**
- hoje `note_embed_ui::is_note("X.excalidraw")` é falso (a extensão não é `md`). A 9d acrescenta a regra: o alvo termina em `.excalidraw` ou `.excalidraw.md`, **ou** o arquivo resolvido é desenho → embutido de desenho;
- a resolução de `[[X.excalidraw]]` já cai em `X.excalidraw.md`, porque `paths::markdown_name` acrescenta `.md`. Manter assim;
- o embutido mostra o desenho ajustado à largura disponível (ou à largura pedida em `|400`), com altura máxima de 600 px e sem interação além do clique, que abre a aba;
- cache pela chave `(caminho, revisão)`, para a Leitura não reler o arquivo a cada quadro;
- `#^group=`, `#^area=` e `#^frame=` (embutir uma parte, recurso do plugin **[S]**): mostrar o desenho inteiro e uma nota pequena "parte do desenho não suportada";
- um desenho que embute a si mesmo: parar no primeiro nível, como os embutidos de nota já fazem.

**Sync e histórico:**
- o desenho é um `.md` comum: o sync, o histórico (`historico.redb`), o servidor sem tela e o MCP já o tratam;
- com o comprimido, uma mudança pequena troca o bloco inteiro: cada versão no histórico e cada envio do sync levam o arquivo todo, que costuma ter de 10 a 300 KB. A gravação só no fim do gesto, mais os 600 ms do autosave, segura isso;
- se o histórico guarda versões inteiras, um dia de desenho pode somar alguns MB. Medir na 9h e, se for o caso, juntar as versões de desenho num intervalo maior (decisão futura, não agora);
- **conflito:** se o Obsidian de outro computador mudar o arquivo enquanto ele está aberto aqui, a regra que já existe vale: o Rustidian recusa sobrescrever e oferece "Salvar uma cópia". A cena é relida pela revisão nova e a pilha de desfazer é zerada.

**Índice, busca e grafo:**
- os links em `## Text Elements`, `## Element Links` e `## Embedded Files` já contam como links da nota, o mesmo comportamento do Obsidian (backlinks a partir de desenhos);
- o bloco `## Drawing` deve ficar **fora** da busca por conteúdo e da contagem de palavras, porque o comprimido é lixo para a busca (fatia 9e).

---

## 5. Decisões que o dono precisa tomar

**Decisões do dono (01/12/2026, nesta sessão), que valem para todas as fatias:**
1. **Traço:** limpo agora; o traço à mão entra depois, como opção nas Configurações (fatia 9m).
2. **Gravação:** mantém o formato que o arquivo já tem. Um desenho novo segue a opção `compress` do plugin no cofre; sem essa opção, vai em `compressed-json`.
3. **Fonte:** a Inter, que já temos, por enquanto. A Excalifont entra na 9m, depois de conferida a licença.
4. **Desenho novo:** pelo comando na paleta e pelo item no menu de pasta do explorador, sem atalho.
5. **Arquivo `raw`:** segue a recomendação do plano (abre como desenho e nunca troca a chave). O dono não escolheu outra coisa.


### Decisão 1: traço à mão ou limpo

- **Opções:**
  - (a) limpo sempre;
  - (b) à mão sempre, respeitando `roughness`;
  - (c) limpo agora e à mão depois, como opção em Configurações ("Traço à mão nos desenhos do Excalidraw").
- **Recomendação: (c).**
- **Por quê:**
  - o limpo é mais rápido de fazer e de pintar, e mais legível em zoom pequeno;
  - o à mão nunca vai ficar idêntico ao do Obsidian sem copiar o gerador do roughjs passo a passo, porque a mesma `seed` dá traços diferentes num algoritmo diferente;
  - o arquivo não muda em nenhum dos dois casos, porque `roughness` e `seed` são preservados;
  - a opção à mão (9m) entra quando o resto estiver firme.

### Decisão 2: gravar `compressed-json` ou `json`

- **Opções:**
  - (a) sempre `json` (diferença legível no git e no histórico);
  - (b) sempre `compressed-json`;
  - (c) **o mesmo que o arquivo já tem**; para um desenho novo, o que diz `compress` na configuração do plugin no cofre do dono (`.obsidian/plugins/obsidian-excalidraw-plugin/data.json`) e, sem essa configuração, `compressed-json`, que é o padrão do plugin (`compress: true` **[C]**).
- **Recomendação: (c).**
- **Por quê:**
  - o arquivo do dono nunca muda de formato sem ele pedir (o erro E1 do original);
  - o plugin também comprime por padrão, então o Obsidian dele vê o que espera;
  - quem quiser ler o JSON usa o comando do plugin "Decompress current Excalidraw file", e a escolha dele é respeitada daí em diante.

### Decisão 3: o que fazer quando o arquivo vier `raw`

**Fato novo [C]:** `excalidraw-plugin: raw` **não** é "abrir como texto". É o modo de texto cru: os textos do desenho aparecem com a marcação (`[[link]]` em vez do apelido). Quem manda abrir como Markdown é `excalidraw-open-md: true`.

- **Opções:**
  - (a) tratar `raw` como `parsed`;
  - (b) abrir `raw` como texto;
  - (c) abrir como desenho e mostrar o texto cru, como o Obsidian.
- **Recomendação: (c),** nunca trocar o valor da chave, e abrir em Markdown só com `excalidraw-open-md: true`.
- **Por quê:**
  - imita o Obsidian;
  - (b) seria um engano de leitura do formato, o mesmo que o relatório de 01/12 supunha;
  - ao editar um texto no modo cru, gravar o mesmo texto cru em `text`, `originalText`, `rawText` e na seção.

### Decisão 4: a fonte (Virgil ou Excalifont) e a licença

- **Opções:**
  - (a) nenhuma fonte nova: Inter para tudo e DejaVu Sans Mono para a família 3;
  - (b) embutir a **Excalifont** (a fonte à mão padrão desde 2024);
  - (c) embutir a **Virgil**.
- **Licenças:**
  - a Virgil está sob a SIL Open Font License 1.1 (repositório https://github.com/excalidraw/virgil) **[S, forte: o anúncio e o repositório dizem OFL]**;
  - a Excalifont é anunciada como OFL-1.1 em https://plus.excalidraw.com/excalifont, mas a mesma página fala em "MIT". **Não confirmado: conferir o arquivo de licença no repositório do Excalidraw antes de embutir**;
  - a OFL permite embutir num programa, com o aviso no `THIRD_PARTY_NOTICES` e sem vender a fonte sozinha.
- **Recomendação: (a) agora; (b) depois, na 9m,** com a licença conferida.
  - Carregar a Excalifont **só quando um desenho for aberto**, para não pesar a abertura do app.
  - Usá-la para as famílias 1 e 5.
  - Medir o tamanho que ela acrescenta ao executável.
- **Por quê:**
  - na leitura, a forma do desenho já está certa sem a fonte à mão: `width` e `height` vêm do arquivo e o texto só fica com outra cara;
  - na edição, o tamanho de um texto novo é medido com a nossa fonte, e o Obsidian o mostra com a Excalifont, com uma diferença pequena de largura. Embutir a fonte resolve isso.

### Decisão 5: como criar um desenho novo, e onde

- **Opções de comando:**
  - (a) só pela paleta;
  - (b) paleta + menu de contexto de pasta no explorador ("Novo desenho do Excalidraw");
  - (c) com um atalho global.
- **Opções de lugar e nome:**
  - (i) a pasta da nota ativa;
  - (ii) **o que a configuração do plugin do dono diz**: `folder` (padrão `Excalidraw`), `drawingFilenamePrefix` (padrão `Drawing `), `drawingFilenameDateTime` (padrão `YYYY-MM-DD HH.mm.ss`), `useExcalidrawExtension` (padrão `true`, que dá `.excalidraw.md`) e `templateFilePath` (padrão `Excalidraw/Template.excalidraw`, usado se existir) **[C, nas configurações padrão do plugin]**.
- **Recomendação: (b) + (ii),** sem atalho global (todos os Ctrl+letra úteis já estão tomados; quem quiser configura um pelos atalhos personalizáveis).
- **Por quê:**
  - o desenho nasce onde o Obsidian dele colocaria, com o mesmo nome;
  - o menu de pasta dá o "aqui" quando ele quiser outro lugar;
  - o conteúdo inicial: se houver o modelo, a cópia dele; senão, o frontmatter padrão do plugin, a linha de aviso, `# Excalidraw Data`, `## Text Elements` vazio, `%%`, `## Drawing` e o bloco com o desenho em branco, no formato da decisão 2;
  - o `source` vai como `"rustidian"`, para quem olhar o arquivo saber quem o criou. É inofensivo: o plugin só o lê como texto **[S]**.

---

## 6. Fatias de implementação

Regras para todas as fatias:
- cada fatia compila e passa a bateria inteira sozinha;
- testes de tela só com `egui_kittest` (sem janela), no molde de `src/app/gui_tests/`. Os ajudantes `Session::open`, `open_note`, `active_text`, `has_label`, `key`, `command` e `type_text` já existem, e os eventos de ponteiro seguem `src/app/gui_tests/canvas.rs`;
- textos de interface pelo `src/i18n.rs`;
- a tela de desenho registra o retângulo dela no `ui_probe` com o rótulo `"excalidraw-tela"`, e cada botão tem um rótulo, para o harness achar.

**Amostras nossas** (`tests/fixtures/excalidraw/`, feitas por nós e sem conteúdo do dono):
- `minimo-json.excalidraw.md`: o exemplo da seção 2.6;
- `minimo-comprimido.excalidraw.md`: o mesmo JSON comprimido **pela biblioteca LZ-String de referência** (Node, `lz-string` 1.5.0, MIT), com o comando anotado num comentário da amostra. É a prova de que o nosso compressor e o descompressor batem com o original;
- `crlf.excalidraw.md`: o mesmo, com fim de linha CRLF;
- `todos-os-tipos.excalidraw.md`: um de cada tipo, rotação, opacidade, tracejado, hachura, apagado, grupo, moldura e as duas formas de ligação de seta;
- `raw.excalidraw.md` e `abrir-md.excalidraw.md`;
- `sem-bloco.excalidraw.md`, `bloco-aberto.excalidraw.md`, `json-invalido.excalidraw.md`, `comprimido-truncado.excalidraw.md` e `sem-elements.excalidraw.md`;
- `texto-divergente.excalidraw.md`: Text Elements com um texto diferente do JSON;
- `com-imagem.excalidraw.md` + `Anexos/recibo.png`;
- `tres-crases.excalidraw.md`: um texto com três crases dentro do JSON.

**O arquivo real do dono** só entra no repositório se ele autorizar, porque é conteúdo pessoal. Senão, fica fora, num teste `#[ignore]` que lê o caminho da variável `RUSTIDIAN_EXCALIDRAW_REAL` e roda à mão.

### Fatias de leitura (podem começar já)

#### 9a. Codec de leitura (sem tela) — **M**

- **Objetivo:** do texto do arquivo até a `Cena`, sem gravar nada.
- **Arquivos:**
  - novos: `src/excalidraw/{mod,envelope,lz,cena,secoes}.rs` e as amostras;
  - alterado: `src/lib.rs`, uma linha.
- **Contrato:**
  - `e_desenho`, `abrir_como_markdown`, `Envelope::ler`, `Envelope::json`, `descomprimir_base64(&str) -> Result<String, ErroDesenho>`, `Cena::de(&Envelope) -> Result<Cena, ErroDesenho>`, `ler_textos`, `ler_links` e `ler_arquivos`;
  - funções puras e sem estado global;
  - a descompressão aceita espaços e quebras de linha no meio;
  - o fluxo é decodificado em unidades UTF-16 e depois `String::from_utf16`.
- **Casos de borda:**
  - BOM no começo e CRLF;
  - frontmatter sem a chave, mas o nome `.excalidraw.md` (é desenho);
  - a chave no corpo e não no frontmatter (não é desenho);
  - `# Drawing` com um `#` só;
  - um texto do usuário "# Drawing" no meio da frase (não confunde);
  - bloco `json` com três crases dentro de um texto;
  - comprimido vazio (o LZ-String devolve vazio → `JsonInvalido`);
  - caractere fora do alfabeto base64;
  - fluxo truncado;
  - dicionário que estoura (limitar a largura de código a 24 bits e o tamanho a 64 MB);
  - metade de par substituto;
  - lixo depois do último `}` (o conserto do sync, como o plugin);
  - `elements` ausente ou que não é lista;
  - elemento sem `id` (aceitar, com um id temporário **só na memória**);
  - `width` e `height` negativos (normalizar na `Geometria`, preservar no `bruto`);
  - campo de tipo errado (`"x": "3"` → 0 na `Geometria`);
  - texto de várias linhas na seção;
  - id da seção com menos de 8 caracteres (ignorar a entrada, como o plugin);
  - linhas de Embedded Files com mapa de cores, URL e `$$`.
- **Testes de unidade:**
  - `lz_descomprime_amostra_de_referencia`;
  - `lz_aceita_quebras_de_linha_e_cr`;
  - `lz_recusa_alfabeto_invalido`;
  - `lz_recusa_fluxo_truncado`;
  - `lz_vazio_vira_texto_vazio`;
  - `lz_par_substituto_sozinho_vira_erro`;
  - `detecta_por_nome_e_por_frontmatter`;
  - `chave_fora_do_frontmatter_nao_conta`;
  - `frontmatter_com_bom_e_crlf`;
  - `acha_drawing_com_um_ou_dois_cerquilhas`;
  - `titulo_drawing_no_meio_da_linha_nao_conta`;
  - `bloco_json_com_tres_crases_no_texto`;
  - `bloco_sem_fim_da_erro`;
  - `corta_lixo_depois_do_ultimo_fecha_chave`;
  - `modo_parsed_locked_e_raw`;
  - `open_md_verdadeiro_e_falso`;
  - `le_text_elements_multilinha`;
  - `ignora_entrada_com_id_curto`;
  - `le_element_links`;
  - `le_embedded_files_cofre_url_e_equacao`;
  - `cena_preserva_chaves_desconhecidas_e_ordem`;
  - `geometria_padroes_quando_falta_campo`;
  - `largura_negativa_normalizada_so_na_geometria`;
  - `apagados_ficam_na_cena_mas_marcados`;
  - `ligacao_antiga_e_nova_lidas`;
  - `faixas_de_bytes_apontam_para_o_texto_certo`, que confere que `&original[faixa]` é exatamente o corpo de cada seção.
- **Pronto quando:** todos passam; `cargo clippy` limpo; nenhuma dependência nova.

#### 9b. Visualizador somente leitura na aba — **G**

- **Objetivo:** abrir um `.excalidraw.md` e ver o desenho (formas, linhas, setas, traço livre e texto), com zoom, pan e ajustar à tela. **Nunca grava.**
- **Arquivos:**
  - novos: `src/excalidraw_ui.rs` e `src/excalidraw_pintura.rs`;
  - alterados: `src/app.rs` (despacho da aba e o seletor de modo "Excalidraw"/"Markdown"; ciclo `Ctrl+Shift+B` ignora o desenho), `src/main.rs` ou o `mod` do app (registrar os módulos), `src/i18n.rs`, `src/hotkeys.rs` (Shift+1, descrito como "No desenho do Excalidraw: ajustar à tela") e `src/app/gui_tests/mod.rs` (registrar o arquivo de teste novo).
- **Contrato:**
  - `fn e_aba_de_desenho(tab) -> bool`;
  - `struct GerenteDesenhos` com a cena e a câmera por aba;
  - `fn mostrar(ui, tab, gerente, somente_leitura: bool)`, que não recebe `&mut` no texto do documento nesta fatia. É a garantia, pelo compilador, de que não grava;
  - erros viram uma faixa no topo com a mensagem e o botão "Ver Markdown" (que troca para `Source`).
- **Casos de borda:**
  - arquivo vazio (é desenho pelo nome → erro "sem bloco" e Markdown);
  - desenho sem elementos vivos (o "ajustar" não quebra; zoom 1, centrado na origem);
  - um elemento gigante e um minúsculo;
  - rotação de 180°;
  - a aba trocada de modo várias vezes;
  - duas abas do mesmo desenho (câmeras separadas);
  - o arquivo mudou por fora (relê pela revisão);
  - tema claro e escuro;
  - zoom no limite;
  - um desenho de 5 MB comprimido (fica "Abrindo desenho…" e não trava o quadro).
- **Testes egui_kittest** (`src/app/gui_tests/excalidraw_leitura.rs`):
  - `abre_desenho_na_aba_de_excalidraw`, que procura o rótulo `excalidraw-tela`;
  - `abrir_e_fechar_nao_muda_um_byte`, com `std::fs::read` antes e depois, a aba fechada e o autosave esperado;
  - `zoom_pan_e_ajustar_nao_sujam_a_aba`;
  - `seletor_markdown_mostra_o_texto_cru`;
  - `open_md_abre_em_markdown`;
  - `raw_abre_como_desenho`;
  - `erro_sem_bloco_mostra_aviso_e_botao_markdown`;
  - `json_invalido_nao_derruba_o_app`;
  - `mudanca_externa_relida_pela_revisao`;
  - `ctrl_shift_b_ignora_aba_de_desenho`;
  - `leitura_mostra_desenho_sem_ferramentas`.
- **Testes de unidade:**
  - `camera_zoom_ancora_no_ponteiro`;
  - `ajustar_a_tela_centra_e_ignora_apagados`;
  - `ajustar_a_tela_sem_elementos`;
  - `arredondamento_tipo_2_e_3`;
  - `pontos_relativos_viram_absolutos`;
  - `rotacao_em_torno_do_centro`;
  - `ponta_de_seta_pelo_ultimo_segmento`;
  - `ponta_desconhecida_nao_pinta`;
  - `tracejado_e_pontilhado_tamanhos`;
  - `hachura_recortada_pela_forma`;
  - `texto_alinhado_no_container`;
  - `cor_hex_curta_longa_e_transparent`;
  - `cor_invalida_vira_padrao`;
  - `opacidade_multiplica_alfa`;
  - `recorte_por_visibilidade`.
- **Pronto quando:**
  - o exemplo da 2.6, a amostra `todos-os-tipos` e o arquivo real do plugin (fora do repositório, pelo teste `#[ignore]`) aparecem corretos a olho, em captura de tela pelo `kittest`;
  - nenhum byte muda;
  - 60 quadros por segundo na amostra grande.

#### 9c. Imagens, molduras, links e tema escuro — **M**

- **Objetivo:** completar a leitura com:
  - imagens (`## Embedded Files` → arquivo do cofre, `dataURL` no modo de compatibilidade);
  - molduras com nome;
  - `embeddable` e `iframe` como caixa com link;
  - o ícone de link nos elementos com `link`, e o clique abrindo o link na Leitura;
  - as cores no tema escuro.
- **Arquivos:** `src/excalidraw_pintura.rs`, `src/excalidraw_ui.rs` e `src/i18n.rs`.
- **Contrato:** `fn resolver_imagem(cena, file_id, vault) -> FonteImagem { Arquivo(PathBuf) | DataUrl(bytes, mime) | Web(String) | Equacao(String) | Ausente }`. Decodificação fora do quadro e textura em cache.
- **Casos de borda:**
  - imagem apagada do cofre (caixa "Imagem não encontrada");
  - SVG;
  - imagem espelhada (`scale` negativo);
  - `crop`;
  - `fileId` sem linha nem `files`;
  - `dataURL` quebrado;
  - imagem de 20 MB (reduzir a textura a 4096 px no maior lado);
  - link `[[nota]]`, `https://` ou `[[nota#título]]`.
- **Testes egui_kittest:**
  - `imagem_do_cofre_aparece`, que confere pela textura carregada no gerente (o caminho resolvido);
  - `imagem_ausente_mostra_aviso`;
  - `clique_no_link_do_elemento_abre_a_nota`.
- **Testes de unidade:**
  - `resolve_file_id_pela_secao`;
  - `resolve_data_url_no_modo_compatibilidade`;
  - `espelho_e_recorte_no_uv`;
  - `inversao_do_tema_escuro_mantem_matiz`.
- **Pronto quando:** a amostra `com-imagem` mostra a imagem; nenhum byte muda.

#### 9d. Desenho embutido numa nota — **M**

- **Objetivo:** `![[X.excalidraw]]`, `![[X.excalidraw.md]]` e `![[X.excalidraw|400]]` aparecem como figura na Leitura e na pré-visualização ao vivo; o clique abre a aba do desenho.
- **Arquivos:**
  - novo: `src/excalidraw_embed_ui.rs`;
  - alterados: `src/note_embed_ui.rs` (detecção), `src/preview.rs` (despacho do embutido) e `src/i18n.rs`.
- **Contrato:**
  - `fn e_embutido_de_desenho(alvo, resolvido: Option<&Path>, vault) -> bool`;
  - `fn mostrar_embutido(ui, caminho, largura_pedida: Option<f32>, cache) -> Response`;
  - o cache por `(caminho, revisão)` guarda a cena e as formas;
  - altura máxima de 600 px.
- **Casos de borda:**
  - desenho inexistente (o mesmo aviso de embutido quebrado de hoje);
  - desenho com erro (a caixa com a mensagem curta);
  - o desenho embute a si mesmo ou a outro em ciclo;
  - `#^group=` (desenho inteiro + nota);
  - muitos embutidos numa nota (o cache evita reler);
  - `|400` maior que a largura disponível;
  - o desenho aberto e editado noutra aba (o embutido acompanha a revisão).
- **Testes egui_kittest** (`excalidraw_embutido.rs`):
  - `embutido_aparece_na_leitura`;
  - `embutido_aparece_na_previa_ao_vivo`;
  - `clique_no_embutido_abre_o_desenho`;
  - `embutido_inexistente_mostra_aviso`;
  - `largura_pedida_respeitada`;
  - `nota_com_embutido_nao_muda_bytes`.
- **Testes de unidade:**
  - `detecta_alvo_excalidraw_com_e_sem_md`;
  - `link_x_excalidraw_resolve_para_x_excalidraw_md`, que trava o comportamento de `paths::markdown_name`.
- **Pronto quando:** uma nota com dois desenhos embutidos rola liso e nada é gravado.

#### 9e. Busca e contagem sem o bloco do desenho — **P**

- **Objetivo:** a busca por conteúdo e a contagem de palavras ignoram o miolo do bloco `## Drawing` dos desenhos. Os links das seções continuam contando.
- **Arquivos:**
  - `src/search.rs` e `src/word_goal.rs`, ou onde estiver a contagem;
  - `src/vault.rs`, se o índice de texto morar lá.
- **Contrato:** `fn texto_pesquisavel(caminho, texto) -> Cow<str>` devolve o texto sem a faixa do bloco quando é desenho.
- **Casos de borda:** desenho sem bloco (texto inteiro); bloco `json` (também sai).
- **Testes:**
  - de unidade: `busca_nao_acha_lixo_comprimido`, `busca_acha_texto_do_text_elements` e `backlink_de_element_links_conta`;
  - egui_kittest: `busca_global_nao_lista_desenho_por_lixo`.
- **Pronto quando:** pesquisar uma sequência do base64 não acha o desenho.

### Fatias de escrita — **só depois de validar com um arquivo real do Obsidian do dono**

#### Checklist do arquivo real (quando ele chegar)

Pedir ao dono:
- (1) um desenho feito no Obsidian dele, com: uma caixa com texto dentro, um texto solto, uma seta presa a duas caixas, um traço de lápis, uma imagem colada, um link num elemento e um elemento apagado (desfeito não serve: apagar mesmo);
- (2) o `data.json` do plugin, que fica em `.obsidian/plugins/obsidian-excalidraw-plugin/data.json`;
- (3) a versão do plugin.

Conferir:

1. **Frontmatter:** as linhas exatas (há linha em branco depois de `---`?), as chaves presentes e se há `excalidraw-open-md`.
2. **Aviso:** a linha está lá, igual à constante do plugin? Há Markdown do usuário antes de `# Excalidraw Data`?
3. **Posição dos `%%`:** só antes de `## Drawing`, ou também antes de `# Excalidraw Data` (seção de textos comentada)?
4. **Text Elements:** o formato `texto ^id` com o id de 8 caracteres e a linha em branco entre as entradas. Um texto de várias linhas: onde fica o `^id`? O texto dentro da caixa está listado? O apagado está fora?
5. **Element Links:** a seção existe? O formato `id: [[link]]`? O id do elemento com link tem 8 caracteres?
6. **Embedded Files:** o formato `fileId: [[caminho]]`? O caminho é relativo ao cofre? Em que pasta a imagem foi parar (configuração de anexos)? O `files` do JSON está `{}`?
7. **Bloco:** `compressed-json` ou `json`? Pedaços de 256 caracteres com uma linha em branco entre eles? A última linha do pedaço, a cerca e o `%%` final; há quebra de linha no fim do arquivo?
8. **Fim de linha:** LF ou CRLF? Há BOM?
9. **JSON** (descomprimir com a 9a):
   - o `source` (versão);
   - as chaves de cada tipo;
   - a forma de `startBinding` e `endBinding` (`focus`/`gap` ou `fixedPoint`/`mode`);
   - `index` presente em todos?
   - `rawText` nos textos?
   - `roundness` das formas e das setas;
   - `elbowed`;
   - as chaves de `appState`;
   - o recuo, se for `json`.
10. **Configuração do plugin:** `compress`, `folder`, `drawingFilenamePrefix`, `drawingFilenameDateTime`, `useExcalidrawExtension`, `templateFilePath` e a pasta de anexos.
11. **Teste de ida e volta no Obsidian.** Rodar sempre numa **cópia** do cofre, nunca no cofre real:
    - com a 9f pronta, abrir a cópia no Rustidian;
    - (a) mover uma caixa, (b) trocar um texto, (c) apagar a seta, cada um numa cópia diferente;
    - abrir cada cópia no Obsidian e conferir que: a mudança aparece; o texto trocado **não volta** ao antigo; nada sumiu (imagem, link, traço de lápis); o Obsidian não acusa erro.
12. **Volta do Obsidian:** depois de o Obsidian gravar de novo a cópia, o Rustidian relê sem erro, e o `git diff` entre a versão do Rustidian e a do Obsidian só mostra o que se espera (o bloco e, talvez, a ordem dos textos).

Se algum item der diferente do que este plano supõe, **atualizar a seção 2 deste documento antes** de seguir com a 9f.

#### 9f. Codec de escrita (compressor e regravação mínima) — **M**

- **Objetivo:** `Cena` → texto novo, trocando só o miolo do bloco e (se mudou) o corpo de `## Text Elements`, com a conferência de segurança.
- **Arquivos:**
  - novo: `src/excalidraw/escrita.rs`;
  - alterados: `src/excalidraw/lz.rs` (comprimir), `src/excalidraw/cena.rs` (`carimbar` e a marcação de mudança) e `Cargo.toml` (`serde_json` com `features = ["preserve_order"]` explícito, seção 8).
- **Contrato:**
  - `fn comprimir_base64(&str) -> String`, idêntica ao `compressToBase64`;
  - `fn texto_novo(envelope, cena) -> Result<Option<String>, ErroDesenho>`, que devolve `None` quando nada mudou;
  - `fn carimbar(elemento, agora_ms, nonce)`, com o relógio e o aleatório injetados para os testes.
- **Casos de borda:**
  - nada mudou (`None`, e o texto fica idêntico);
  - CRLF;
  - BOM;
  - seção de textos ausente e um texto novo (cria a seção no lugar certo);
  - seção de textos comentada (`%%` antes de `# Excalidraw Data`);
  - Markdown do usuário entre o frontmatter e `# Excalidraw Data` (intacto);
  - texto com `^` no meio;
  - texto vazio (o plugin o apaga? **[S]**; nós não listamos texto vazio);
  - caracteres fora do plano básico (emoji, que vira par substituto no UTF-16 e entra certo na compressão);
  - um arquivo `.excalidraw` puro (JSON inteiro; manter o recuo).
- **Testes de unidade:**
  - `lz_comprime_igual_a_referencia`, com a amostra feita pelo `lz-string` do Node;
  - `lz_ida_e_volta_com_emoji_e_acentos`;
  - `pedacos_de_256_com_linha_em_branco`;
  - `nada_mudou_devolve_none`;
  - `mudanca_troca_so_o_bloco_byte_a_byte`, que compara `original[..início]` e `original[fim..]` byte a byte;
  - `mudanca_de_texto_regrava_text_elements`;
  - `mudanca_de_posicao_nao_mexe_em_text_elements`;
  - `cria_secao_de_textos_quando_falta`;
  - `crlf_preservado`;
  - `bom_preservado`;
  - `comprimido_continua_comprimido`;
  - `json_continua_json_com_mesmo_recuo`;
  - `ordem_das_chaves_preservada`;
  - `chaves_desconhecidas_preservadas_no_topo_no_elemento_e_no_appstate`;
  - `carimbo_sobe_version_troca_nonce_e_updated`;
  - `conferencia_recusa_texto_que_nao_rele_igual`, que força uma falha simulada.
- **Pronto quando:**
  - todos passam;
  - o **checklist item 11** passa no Obsidian do dono, com a 9f usada por um teste que move um elemento e troca um texto sem tela.

#### 9g. Criar um desenho novo — **P**

- **Objetivo:** o comando "Excalidraw: novo desenho" (paleta) e o item "Novo desenho do Excalidraw" no menu de contexto de pasta.
- **Arquivos:**
  - novo: `src/excalidraw/config_plugin.rs`;
  - alterados: `src/commands.rs`, o menu do explorador (`src/file_tree.rs` ou onde está o menu de pasta), `src/vault.rs` (`criar_desenho`, que não sobrescreve, usando `persist_noclobber` como as notas novas) e `src/i18n.rs`.
- **Contrato:**
  - `fn config_do_plugin(raiz) -> ConfigPlugin` com os padrões do plugin;
  - `fn nome_novo(config, agora) -> String`, que converte o formato de data do moment.js (`YYYY`, `MM`, `DD`, `HH`, `mm`, `ss`) e cai no padrão se houver token desconhecido;
  - `fn conteudo_novo(config, modelo: Option<String>) -> String`.
- **Casos de borda:**
  - `data.json` ausente ou inválido (padrões);
  - a pasta `Excalidraw` não existe (criar);
  - o nome já existe (sufixo ` 1`, ` 2`…);
  - o modelo não existe;
  - o modelo é `.excalidraw` puro (envolver no envelope);
  - `useExcalidrawExtension: false` (`.md` simples com a chave no frontmatter).
- **Testes:**
  - de unidade: `config_padrao_sem_data_json`, `config_lida_do_data_json`, `formato_de_data_do_moment`, `nome_repetido_ganha_sufixo` e `conteudo_novo_rele_como_cena_vazia`;
  - egui_kittest (`excalidraw_novo.rs`): `comando_cria_e_abre_desenho_na_pasta_do_plugin`, `menu_de_pasta_cria_ali` e `desenho_novo_reaberto_sem_mudar_bytes`.
- **Pronto quando:** o desenho novo abre no Obsidian do dono sem aviso (checklist item 11, só com um desenho novo).

#### 9h. Ferramentas de criação e desfazer — **G**

- **Objetivo:** retângulo, losango, elipse, linha, seta (vários pontos), lápis, texto solto e borracha; travar a ferramenta; desfazer e refazer do desenho; gravar só no fim do gesto.
- **Arquivos:**
  - novos: `src/excalidraw_ferramentas.rs` e `src/excalidraw/indice.rs`;
  - alterados: `src/excalidraw_ui.rs` (barra de ferramentas com rótulos), `src/hotkeys.rs` (as teclas da 4.6 como `fixed`, depois de conferir que estão livres) e `src/i18n.rs`.
- **Contrato:**
  - `enum Ferramenta`;
  - `struct Gesto` (estado entre pressionar e soltar);
  - `fn ao_soltar(...) -> Option<Passo>`;
  - `struct Passo { mudancas: Vec<(id, Option<Map>, Option<Map>)>, textos_antes, textos_depois }`;
  - a pilha tem limite de 200;
  - `fn indice_entre(a: Option<&str>, b: Option<&str>) -> String`, um índice fracionário em base 62 compatível com o do Excalidraw **[S: conferir que o Excalidraw aceita; ele conserta índices inválidos ao abrir, também S]**;
  - o elemento novo nasce com todos os campos comuns (2.4) e os estilos atuais.
- **Casos de borda:**
  - forma de tamanho zero (descartada);
  - arrasto para a esquerda e para cima (largura positiva, `x` ajustado);
  - Esc no meio do gesto (nada muda);
  - perda de foco no meio do gesto (cancela);
  - lápis com um ponto só (vira um ponto, como o Excalidraw);
  - a borracha num elemento preso (apaga o texto preso junto);
  - desfazer depois de uma mudança externa (pilha zerada);
  - texto vazio confirmado (descartado);
  - **nenhuma escrita no meio do gesto.**
- **Testes egui_kittest** (`excalidraw_criar.rs`):
  - `arrastar_retangulo_cria_elemento`, que lê `session.active_text()`, descomprime pelo codec e confere o tipo e o tamanho;
  - `nada_gravado_antes_de_soltar`, que confere o texto do documento durante o arrasto;
  - `seta_de_tres_pontos_com_enter`;
  - `lapis_cria_freedraw_com_pontos`;
  - `texto_solto_entra_no_text_elements`;
  - `ctrl_z_desfaz_e_ctrl_y_refaz`;
  - `esc_cancela_o_gesto`;
  - `tecla_r_escolhe_retangulo_so_com_foco_no_desenho`;
  - `teclas_nao_vazam_para_o_editor`;
  - `comprimido_continua_comprimido_apos_desenhar`.
- **Testes de unidade:**
  - `indice_fracionario_depois_do_ultimo`;
  - `indice_entre_dois`;
  - `elemento_novo_tem_todos_os_campos`;
  - `id_de_texto_tem_8_caracteres`;
  - `passo_de_desfazer_guarda_so_o_que_mudou`.
- **Pronto quando:** desenhar cada ferramenta no Rustidian e abrir no Obsidian do dono mostra o mesmo desenho (checklist item 11).

#### 9i. Seleção e edição — **G**

- **Objetivo:**
  - clique, retângulo de seleção e Shift;
  - mover;
  - oito alças de redimensionar e uma de girar;
  - apagar;
  - copiar, recortar, colar e duplicar (JSON `excalidraw/clipboard` com ids novos e grupos remapeados);
  - ordem das camadas;
  - setas do teclado.
- **Arquivos:** `src/excalidraw_ferramentas.rs` e `src/excalidraw_ui.rs`.
- **Contrato:**
  - funções puras: `acerta(elemento, ponto, tolerancia)`, `selecao_por_retangulo(cena, ret)`, `redimensionar(caixa, alca, delta, proporcao, do_centro)`, `girar(...)`, `mover_presos(cena, ids)`, `colar(cena, json, posicao) -> Vec<id>` e `reordenar(cena, ids, acao)`, que recalcula `index`;
  - toda mudança carimba os elementos.
- **Casos de borda:**
  - elemento travado (não seleciona por retângulo; não move);
  - grupo aninhado;
  - redimensionar com largura negativa (espelhar como o Excalidraw);
  - girar um grupo;
  - colar um JSON que não é do Excalidraw (colar como texto solto);
  - colar com imagem (a 9l);
  - apagar a forma com texto e seta presos (apaga o texto; a seta fica e perde a ligação);
  - mover a seta presa (solta a ponta).
- **Testes egui_kittest** (`excalidraw_editar.rs`):
  - `clique_seleciona_e_delete_apaga`, que confere `isDeleted: true` e a versão subindo;
  - `arrastar_move_e_grava_no_fim`;
  - `alca_redimensiona`;
  - `alca_de_girar_muda_angle`;
  - `ctrl_c_ctrl_v_cola_com_ids_novos`;
  - `ctrl_d_duplica`;
  - `retangulo_de_selecao_ignora_travados`.
- **Testes de unidade:**
  - `acerto_de_linha_por_segmento`;
  - `acerto_com_rotacao`;
  - `redimensionar_escala_pontos_relativos`;
  - `tamanho_zero_fica_finito`;
  - `colar_remapeia_grupos_e_ligacoes`;
  - `reordenar_recalcula_indices`.
- **Pronto quando:** o checklist item 11 passa com mover, girar e apagar.

#### 9j. Estilo e grupos — **M**

- **Objetivo:**
  - um painel de estilo da seleção: cor do traço, cor de fundo, preenchimento (sólido, hachura e cruzado), espessura, estilo do traço, aspereza (o valor é gravado mesmo que a pintura seja limpa), arredondamento e opacidade;
  - agrupar e desagrupar.
- **Arquivos:** `src/excalidraw_ui.rs` e `src/i18n.rs`.
- **Contrato:**
  - `fn aplicar_estilo(cena, ids, Estilo) -> Passo`;
  - a paleta de cores = as cores do Excalidraw (`#1e1e1e`, `#e03131`, `#2f9e44`, `#1971c2`, `#f08c00` e as claras de fundo) **[S: conferir os valores na paleta do Excalidraw]**.
- **Casos de borda:** seleção mista (o controle mostra "vários"); texto (a cor do traço é a cor do texto); imagem (sem preenchimento).
- **Testes:**
  - egui_kittest: `trocar_cor_grava_strokecolor`, `tracejado_grava_strokestyle`, `opacidade_grava_opacity` e `agrupar_grava_groupids`;
  - de unidade: `estilo_misto_detectado`.
- **Pronto quando:** as mudanças aparecem iguais no Obsidian.

#### 9k. Texto completo e setas presas — **G**

- **Objetivo:**
  - editar texto existente (duplo clique);
  - texto dentro de forma, com quebra automática pela largura da forma e centralizado, e a forma crescendo na altura se for preciso;
  - tamanho e alinhamento do texto;
  - a seta presa nas duas pontas (`startBinding` e `endBinding` + `boundElements` da forma), acompanhando quando a forma se move;
  - `## Text Elements` sempre em dia;
  - o modo cru respeitado.
- **Arquivos:** `src/excalidraw_ferramentas.rs`, `src/excalidraw/escrita.rs` e `src/excalidraw_ui.rs`.
- **Contrato:**
  - `fn quebrar_texto(texto, fonte, largura) -> String`, que preenche `text`; o `originalText` e o `rawText` ficam sem as quebras;
  - `fn medir(texto, fonte) -> (largura, altura)`;
  - `fn ligar_seta(cena, seta, ponta, forma)`, que **grava a ligação na forma que o arquivo já usa** (`focus`/`gap` ou `fixedPoint`/`mode`, conforme o checklist item 9);
  - `fn acompanhar(cena, ids_movidos)`.
- **Casos de borda:**
  - texto com `[[link|apelido]]` no modo interpretado (exibe o apelido e grava o cru);
  - texto que vira vazio (apaga o elemento e tira o id do `boundElements` do contêiner);
  - forma apagada com texto;
  - seta presa a uma forma apagada (solta);
  - as duas pontas na mesma forma;
  - fonte diferente da do Obsidian (a largura medida difere um pouco; aceito, decisão 4).
- **Testes:**
  - egui_kittest: `duplo_clique_edita_texto_e_atualiza_text_elements`, `texto_na_forma_quebra_pela_largura`, `mover_forma_arrasta_seta_presa` e `modo_cru_grava_marcacao`;
  - de unidade: `quebra_respeita_palavras`, `ligacao_no_formato_do_arquivo`, `seta_acompanha_borda_da_forma` e `texto_vazio_apaga_e_desliga`.
- **Pronto quando:** no Obsidian do dono, o texto editado **não volta ao antigo** e a seta continua presa ao mover a caixa lá.

#### 9l. Imagens coladas — **M**

- **Objetivo:** colar uma imagem (Ctrl+V) ou arrastar um arquivo para o desenho:
  - grava a imagem como arquivo no cofre, na pasta de anexos que o Obsidian usa (configuração do Obsidian, `attachmentFolderPath` em `.obsidian/app.json`) **[S: conferir a chave]**;
  - acrescenta `fileId: [[caminho]]` em `## Embedded Files`;
  - cria o elemento `image` com `status: "saved"`;
  - **não** guarda `dataURL` no JSON.
- **Arquivos:** `src/excalidraw/escrita.rs` (o terceiro pedaço trocável), `src/excalidraw_ferramentas.rs` e `src/vault.rs` (gravar anexo sem sobrescrever).
- **Contrato:**
  - `fn colar_imagem(cena, bytes, mime, vault) -> Result<Passo, Erro>`;
  - o `fileId` é um hash (SHA-1 em hexadecimal, como o Excalidraw **[S]**) do conteúdo;
  - tamanho inicial com o maior lado de até 320 px, mantendo a proporção.
- **Casos de borda:**
  - colar a mesma imagem duas vezes (o mesmo `fileId` e o mesmo arquivo);
  - a pasta de anexos não existe;
  - imagem enorme;
  - formato não suportado (aviso);
  - desfazer a colagem (o elemento some; o arquivo fica, como no Obsidian).
- **Testes:**
  - egui_kittest: `colar_imagem_cria_arquivo_e_linha_embedded_files` e `colar_imagem_nao_poe_dataurl_no_json`;
  - de unidade: `file_id_estavel_pelo_conteudo` e `embedded_files_ganha_linha_sem_mexer_nas_outras`.
- **Pronto quando:** a imagem colada no Rustidian aparece no Obsidian do dono.

#### 9m. Opcional: traço à mão e fonte à mão — **M**

- **Objetivo:**
  - a opção "Traço à mão nos desenhos do Excalidraw" em Configurações, pintando com tremor determinístico pela `seed` e pela `roughness`;
  - o contorno de traço livre com pressão (ideia do perfect-freehand, MIT, reescrita nossa);
  - a Excalifont embutida, **depois** de conferir a licença, e carregada só quando um desenho abre.
- **Arquivos:**
  - `src/excalidraw_pintura.rs`, `src/settings_ui.rs`, `src/fonts.rs` e `assets/fonts/`;
  - `THIRD_PARTY_NOTICES.txt`, com a licença da fonte.
- **Casos de borda:**
  - a mesma `seed` dá o mesmo traço em todo quadro (sem tremer ao dar zoom);
  - `roughness` 0 dá traço limpo;
  - a fonte falha ao carregar (volta à Inter).
- **Testes:**
  - de unidade: `aspero_e_deterministico_pela_seed`, `aspereza_zero_igual_ao_limpo` e `contorno_de_pressao_tem_largura_variavel`;
  - egui_kittest: `opcao_traco_a_mao_liga_e_desliga` e `excalifont_carrega_so_ao_abrir_desenho`.
- **Pronto quando:** a opção funciona e o executável cresce dentro do que o dono aceitar.

### Resumo das fatias

| Fatia | O quê | Esforço | Grava? |
|---|---|---|---|
| 9a | Codec de leitura | M | Não |
| 9b | Visualizador na aba | G | Não |
| 9c | Imagens, molduras, links e tema escuro | M | Não |
| 9d | Embutido na nota | M | Não |
| 9e | Busca sem o bloco | P | Não |
| 9f | Codec de escrita | M | **Sim, depois do arquivo real** |
| 9g | Novo desenho | P | **Sim, depois do arquivo real** |
| 9h | Ferramentas e desfazer | G | **Sim, depois do arquivo real** |
| 9i | Seleção e edição | G | **Sim, depois do arquivo real** |
| 9j | Estilo e grupos | M | **Sim, depois do arquivo real** |
| 9k | Texto completo e setas presas | G | **Sim, depois do arquivo real** |
| 9l | Imagens coladas | M | **Sim, depois do arquivo real** |
| 9m | Traço e fonte à mão (opcional) | M | Não muda o formato |

Isso atualiza as fatias 9a a 9f de `UPSTREAM-2026-12-01.md`. A ordem nova põe a leitura inteira e o embutido antes de qualquer escrita. Os itens 7, 8 e 9 de `CONCEITOS-DEZ.md` passam a apontar para este documento.

---

## 7. Riscos: o que pode quebrar o cofre do dono, e a mitigação

| # | Risco | Mitigação |
|---|---|---|
| R1 | O Rustidian grava um desenho que o Obsidian não abre ou abre faltando coisa | Escrita só depois do checklist; teste de ida e volta **numa cópia do cofre**; a conferência de releitura antes de entregar o texto (4.4, item 6); se o Obsidian recusar, parar na leitura (9a a 9e já são úteis) |
| R2 | O texto editado volta ao antigo no Obsidian | Regravar `## Text Elements` sempre que um texto mudar (9f e 9k), com teste |
| R3 | Mudar o formato do arquivo (comprimido → json) | Gravar no mesmo tipo de bloco; teste `comprimido_continua_comprimido` |
| R4 | Reescrever o Markdown fora do bloco (frontmatter, notas do usuário) | Recomposição por faixas de bytes; o teste `mudanca_troca_so_o_bloco_byte_a_byte` compara prefixo e sufixo byte a byte |
| R5 | Gravar sem mudança (abrir já "suja" o arquivo) | A 9b não tem `&mut` no texto; `texto_novo` devolve `None` sem mudança; o teste `abrir_e_fechar_nao_muda_um_byte` |
| R6 | Arquivo cortado pela metade (queda de energia na gravação; aconteceu hoje com o PC) | A gravação atômica que já existe (temporário + `persist`); nada novo grava fora dela |
| R7 | Compressor diferente do LZ-String do JavaScript (o Obsidian lê lixo) | Teste com a amostra de referência gerada pelo `lz-string` do Node; ida e volta com emoji; conferência de releitura |
| R8 | Perder campos que não conhecemos (versões novas do Excalidraw) | O `bruto` é a fonte da verdade; teste de chaves desconhecidas no topo, no elemento e no `appState`; `preserve_order` explícito |
| R9 | Conflito com o Obsidian de outro computador (sync) | `version`, `versionNonce` e `updated` carimbados; a recusa de sobrescrever mudança externa (já existe); releitura pela revisão |
| R10 | Gravar a cada traço (histórico e sync inchados, disco gasto) | Escrita só no fim do gesto + autosave de 600 ms; medir o histórico na 9h |
| R11 | Desenho enorme trava o app | Descompressão fora do quadro acima de 256 KB; limite de 64 MB; cache de formas; recorte por visibilidade |
| R12 | Arquivo malicioso ou quebrado (base64 inválido, dicionário infinito) | Limites no descompressor; erros em vez de `panic`; teste de fluxo truncado |
| R13 | Mudar a resolução de `[[X.excalidraw]]` e quebrar links | Não mexer em `is_text_document`; o teste `link_x_excalidraw_resolve_para_x_excalidraw_md` |
| R14 | Ids longos de texto (o plugin os renomeia e a ligação muda) | Ids de texto novos com 8 caracteres |
| R15 | Índices fracionários inválidos | Gerar no formato do Excalidraw; o checklist confere; o Excalidraw conserta ao abrir **[S]** |
| R16 | Backup | Antes de liberar a escrita no cofre real: o histórico local já guarda a versão anterior de cada gravação. Recomendar ao dono um backup do cofre (ou commit, se o cofre estiver no git) antes do primeiro uso da edição |

---

## 8. Dependências

| Item | Versão | Licença | Já no `Cargo.lock`? | Precisa? | Alternativa |
|---|---|---|---|---|---|
| `serde_json` com `preserve_order` | 1.0.154 (já) | MIT OR Apache-2.0 | Sim, e o `indexmap` já aparece como dependência dele, então algum pacote já liga o recurso | **Sim, só tornar explícito** em `Cargo.toml` (`features = ["preserve_order"]`). Sem crate novo; ligado hoje só por tabela, pode sumir se outro pacote mudar | — |
| LZ-String (comprimir e descomprimir) | — | — | — | Sim | **Escrever nós mesmos** (recomendado): uns 150 linhas nos dois sentidos, algoritmo público, testado contra a amostra de referência. Ou o crate **`lz-str` 0.2.1** (MIT OR Apache-2.0; não está no lock; sem dependências obrigatórias, só `rustc-hash` opcional; última versão de 2022-10-29; promete compatibilidade com o JavaScript). O crate `lz-string` 0.1.1 (2019, MIT) está parado: não usar |
| `fastrand` | 2.5.0 (já) | MIT OR Apache-2.0 | Sim | `versionNonce`, `seed` e ids | — |
| `tempfile` | 3.27.0 (já) | MIT OR Apache-2.0 | Sim | Gravação atômica (já usada) | — |
| `image`, `egui_extras`, `usvg` | já | MIT/Apache | Sim | Imagens do desenho | — |
| `base64` | 0.22.1 (já) | MIT OR Apache-2.0 | Sim | `dataURL` no modo de compatibilidade | O alfabeto do LZ-String é o mesmo do base64, mas o fluxo de bits é outro: o crate `base64` **não** serve para o LZ-String |
| Hash para o `fileId` (9l) | `sha2` 0.10.9 e 0.11.1 (já no lock, por dependência) | MIT OR Apache-2.0 | `sha2` sim; `sha1` não | Só na 9l | Usar o `sha2` (SHA-256 truncado) se o Excalidraw aceitar qualquer id **[S]**: ele só compara o texto do `fileId` com a linha de `## Embedded Files`. Conferir o que o Excalidraw usa antes de decidir |
| Índice fracionário | — | — | — | 9h | Escrever nós mesmos (algoritmo público "fractional-indexing", base 62), umas 80 linhas |
| roughjs e perfect-freehand (ideia) | — | MIT | — | Só na 9m | Reescrita nossa a partir da descrição dos algoritmos; nenhuma dependência |
| Excalifont ou Virgil (fonte) | — | OFL-1.1 (Excalifont **a conferir**) | Não | Só na 9m | Ficar com a Inter (decisão 4) |

Nenhum toolkit novo: tudo é desenhado com o `Painter` do egui 0.37 (vendored).

---

## 9. O que ficou como suposição (conferir no arquivo real ou na fonte)

1. Os pontos de `line`, `arrow` e `freedraw` são relativos a `x`,`y`, com o primeiro em `[0,0]`. É o comportamento conhecido, mas o `types.ts` não diz.
2. A forma de `startBinding` e `endBinding` no plugin do dono: `focus`/`gap` (antiga) ou `fixedPoint`/`mode` (o `master` do Excalidraw).
3. Se o Excalidraw do plugin descarta uma mudança que não sobe `version`, e se conserta `index` inválido ao abrir.
4. O recuo do JSON quando o plugin grava `json` sem compressão.
5. Onde fica o `^id` num texto de várias linhas, e se texto vazio é listado.
6. As medidas exatas do roughjs (ângulo e espaço da hachura, tracejado, pontilhado e espessura do traço livre) e a fórmula de cores do tema escuro. Aproximações bastam.
7. A licença da Excalifont (OFL-1.1 ou MIT); a da Virgil é OFL segundo o anúncio, a conferir no arquivo do repositório.
8. A chave da pasta de anexos do Obsidian (`attachmentFolderPath`) e o hash usado no `fileId`.
9. Que o `source` `"rustidian"` não incomoda o plugin.
10. Que um arquivo com a chave `excalidraw-plugin` é desenho para o plugin, qualquer que seja o nome.
11. As referências a partes do desenho (`#^group=`, `#^area=` e `#^frame=`).
12. Que o Markdown livre do usuário entre o frontmatter e `# Excalidraw Data` é mantido pelo plugin.
13. A paleta exata de cores do Excalidraw para o painel de estilo.

Tudo o mais da seção 2 está confirmado no código do plugin e do Excalidraw, ou no arquivo real `tests/fixtures/2389.excalidraw.md` do plugin. Esse arquivo foi decodificado por mim para conferir, e **não** foi copiado para o repositório, porque não tem licença declarada.
