# Plano: edição completa no desktop e no celular (29/12/2026)

Pedido do dono, a partir das telas do Notion no celular: todos os recursos de edição nos dois
aplicativos, também em menus e atalhos. Só o conceito; nenhum código, ícone ou texto do Notion.

Regra que vale para tudo: o que o app escreve é Markdown que o Obsidian abre. Todo bloco novo
precisa continuar legível lá, mesmo sem plugin.

## Frente C · Celular (`edicao-celular`, só `android/`)

Hoje a nota é um `<textarea>` não controlado (`ui/nota.rs`) e a formatação é digitada à mão.

- **C1, lógica pura** em `android/src/logica/formatar.rs`:
  `aplicar(texto: &str, selecao: Range<usize>, acao: Acao) -> Option<Mudanca>`, com
  `Mudanca { trecho: Range<usize>, novo: String, selecao: Range<usize> }`. **Todas as posições são
  em unidades UTF-16**, como o `selectionStart` da WebView; a conversão para bytes fica dentro do
  módulo. A mudança é a menor possível. Ações: negrito, itálico, tachado, sublinhado (`<u>`),
  código, marca-texto, link, link interno, equação; Texto, Título 1 a 4, lista, numerada, tarefa,
  citação, bloco de código; tabela, divisor, callout, equação em bloco, Mermaid; recuar e avançar
  item. Repetir a ação desfaz a marca. Mesmo resultado do desktop (`set_block_kind`, `apply_slash`
  e as funções de marca em `src/editor.rs`): ler de lá as regras e os casos de teste.
- **C2, barra acima do teclado** em `android/src/ui/barra.rs`: `+` (blocos), `Aa` (marcas),
  Transformar em, imagem, desfazer, refazer, fechar teclado. Botões de 48 px, rolagem lateral,
  `aria_label`. O painel de `+` e o de Transformar em abrem no lugar do teclado. Tocar na barra
  **não pode tirar o foco nem a seleção** (`preventDefault` no `pointerdown`/`mousedown`).
- **Aplicar a mudança:** o JS manda texto e seleção, o Rust responde a `Mudanca`, o JS confere que
  o texto ainda é o mesmo e troca só o trecho por `document.execCommand('insertText')`, para o
  desfazer nativo continuar valendo. Se o texto mudou no meio, não aplica. O `oninput` de sempre
  segue avisando a `Edicao`. Nada de reescrever o valor inteiro do campo (cursor e Gboard).
- **C3, continuação de lista:** Enter em item de lista, tarefa ou citação continua a marca; Enter
  em item vazio sai da lista. Não atrapalhar a composição do teclado (`isComposing`).
- **C4, imagem** da galeria ou da câmera: `<input type="file" accept="image/*">` na WebView. Grava
  no cofre pela escrita atômica existente, nome que nunca sobrescreve, limite de tamanho com aviso
  claro, e insere `![[nome]]`. Conferir que a sincronização leva o arquivo e que a Leitura mostra.
  Pedir permissão nova no manifesto só se for indispensável, e dizer qual.
- **C5, leitura:** callout com título, cor e recolher (`[!note]-`), no lugar da citação crua.

Perigos: perder texto digitado; UTF-16 com emoji; CRLF; seleção invertida; conflito com a gravação
automática e com a recarga da sincronização.

## Frente D · Desktop (`edicao-desktop`, só `src/`)

- **D1, menu `/`** (`SlashItem` em `src/editor.rs`, tela em `src/slash_menu_ui.rs`): Título 4,
  Equação (`$$` em bloco), Diagrama Mermaid (modelo pequeno que já desenha), Imagem (seletor de
  arquivo que já existe no app; importa pelo `import_attachment`), Nota incorporada (`![[`, com o
  completar de notas que já existe), Sumário (lista de `[[#Título]]` com recuo por nível, tirada
  da nota na hora; não se atualiza sozinha). O menu rola se não couber.
- **D2, barra de formatação:** Sublinhado (`<u>…</u>`, que Obsidian e o nosso leitor entendem),
  Título 4 em "Transformar em". "Limpar formatação" também tira o `<u>`.
- **D3, menu do botão direito:** submenus "Formatar" e "Inserir" com os mesmos itens, chamando as
  mesmas funções. Os itens que já existem continuam.
- **D4, comandos:** tudo isso também na paleta (Ctrl+P) e, por isso, com atalho configurável.
  Atalho padrão novo só Ctrl+U para sublinhado, e só se estiver livre em `hotkeys.rs`, em
  `commands.rs` e no egui. Nenhum atalho existente muda.
- **D5, testes** de lógica e de tela (`egui_kittest`, sem janela), com CRLF, acento, emoji, front
  matter e bloco de código; um Ctrl+Z desfaz cada ação inteira.

Tachado, código e link ficam sem atalho padrão, mas passam a poder receber um.

## Regras das duas frentes

- `ESTADO-<FRENTE>.md` no primeiro minuto (fora do git), plano curto, avançar rápido.
- Sem compilar no PC do dono: só `cargo +1.95.0 fmt --all`. O resto no CI.
- Texto da tela em pt-BR (no desktop, por `src/i18n.rs`). Nenhuma dependência nova.
- Sala limpa. Nenhum `.md` existente muda de formato. Não juntar na main.
- Pronto: CI verde, testes de cada item e, nas telas, imagem conferida com os olhos.
