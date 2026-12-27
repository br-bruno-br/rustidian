# A amostra completa

`amostra-completa.excalidraw.md` (bloco `json`) e `amostra-completa-comprimida.excalidraw.md`
(bloco `compressed-json`) **são nossas**, montadas a partir da especificação (seção 2 do
`docs/bruno/EXCALIDRAW-PLANO.md`). **Nenhuma foi feita pelo plugin do Obsidian.** Passar nos testes
com elas mostra que lemos e gravamos o que supomos, não que o Obsidian aceita: isso só se confirma
abrindo no Obsidian uma cópia gravada pelo Rustidian (checklist item 11).

Quem gera: `scripts/excalidraw/gerar-amostra-completa.mjs`. As duas têm o mesmo JSON; o comprimido
saiu da `lz-string` 1.5.0 do npm, e um teste exige que o nosso compressor dê o mesmo texto.

## Conteúdo

| Elemento | id |
|---|---|
| Caixa com texto dentro (`boundElements` com o texto e a seta) | `cxEntradaAbc123_-XyZ9` |
| Texto na caixa (`containerId`) | `Tx1caixa` |
| Caixa de destino, com `link` `[[Lista de compras]]` | `Bx2destn` |
| Seta presa às duas caixas | `setaLigaCaixas_0001ab` |
| Texto solto de duas linhas | `Tx2solto` |
| Traço de lápis (`points` e `pressures`) | `lapisTracoLivre_00001` |
| Imagem (`Anexos/foto.png`) | `imagemColada_Foto_001` |
| Texto apagado (`isDeleted: true`) | `Tx3apagd` |

## Suposições de formato (checklist da seção 6, itens 1 a 10)

A conferir quando houver um arquivo real.

1. **Frontmatter:** há linha em branco depois do primeiro `---` e antes do último; chaves
   `excalidraw-plugin: parsed` e `tags: [excalidraw]`; sem `excalidraw-open-md`.
2. **Aviso:** a linha é igual à constante do plugin, seguida de duas linhas em branco. Há uma linha
   de texto do usuário antes de `# Excalidraw Data`, e supomos que o plugin a mantém.
3. **`%%`:** só antes de `## Drawing` e depois da cerca de fechamento (a seção de textos não está
   comentada).
4. **Text Elements:** `texto ^id`, id de 8 caracteres, linha em branco entre as entradas; num texto
   de várias linhas o `^id` fica no fim da última; o texto da caixa é listado; o apagado e o texto
   vazio não são.
5. **Element Links:** linha `id: [[link]]`; o elemento com link tem id de 8 caracteres; link que
   não é `[[...]]` não entra na seção.
6. **Embedded Files:** linha `fileId: [[Anexos/foto.png]]`, caminho relativo ao cofre; `fileId` é o
   SHA-1 do arquivo (40 letras); `files` do JSON é `{}`.
7. **Bloco:** pedaços de 256 caracteres separados por uma linha em branco, sem sobra antes da cerca.
   A amostra comprimida **não** tem quebra de linha depois do `%%` final; a `json` tem.
8. **Fim de linha:** LF, sem BOM (CRLF e BOM são cobertos por outros testes).
9. **JSON:**
   - recuo com tabulação, como `JSON.stringify(cena, null, "\t")`, também dentro do comprimido
     (a gravação mantém o que o arquivo tiver, então isso não muda o que escrevemos);
   - `source` é `rustidian`;
   - a ligação de seta é a forma antiga (`elementId`, `focus`, `gap`), não `fixedPoint`/`mode`;
   - `index` presente em todos (`a0` a `a7`); `rawText` em todos os textos;
   - `roundness` `{type: 3}` nas caixas e `{type: 2}` na seta; `elbowed: false`;
   - `points` relativos a `x`,`y`, começando em `[0,0]`;
   - o `appState` traz só uma parte das chaves que o plugin grava.
10. **Configuração do plugin:** não há `data.json` na amostra. Supomos os padrões (`compress:
    true`, pasta `Excalidraw`, `useExcalidrawExtension: true`).

Fora do checklist, a gravação também supõe que o Excalidraw aceita: elemento com
`isDeleted: true` mantido no arquivo, `boundElements` como lista vazia e `version` maior que a
anterior como sinal de mudança.
