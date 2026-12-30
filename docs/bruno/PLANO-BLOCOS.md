# Plano: colunas, comentários, cartões de link e 2º APK (30/12/2026)

O dono aprovou o desenho e o 2º APK em 30/12/2026. Regra de sempre: a nota continua `.md` comum,
legível no Obsidian sem plugin. Só o conceito; nada copiado de outro programa.

## Contrato do formato (igual nos dois aplicativos)

### Colunas
```
> [!multi-column]
>
> > [!todo] A fazer
> > - [ ] Comprar tinta
>
> > [!note] Fazendo
> > texto
```
- Callout `multi-column` (maiúscula ou minúscula). Cada callout filho **direto** é uma coluna, na ordem.
  O que não for callout filho aparece em largura inteira, na ordem. Sem nenhum filho callout: callout comum.
- Computador: lado a lado, larguras iguais; se a coluna ficaria com menos de 180 pontos, quebra para a
  linha de baixo. Celular: sempre empilhadas. A moldura `multi-column` não mostra título nem ícone;
  se houver título escrito, ele aparece.
- Inserir oferece "2 colunas" e "3 colunas", com `[!note] Coluna 1`… e a linha `>` vazia entre elas.

### Comentários
- `%%…%%` some na Leitura (na linha ou em várias linhas), como no Obsidian. Dentro de código e de fórmula é
  texto. `%%` sem par continua aparecendo como texto: nunca esconder o resto da nota.
- Comentário preso a um trecho: `==trecho==` seguido **sem espaço** de `%%[Autor ]AAAA-MM-DD: texto%%`.
  Autor é opcional. Data inválida ou outro formato: é um `%%` comum, escondido.
- Leitura: trecho marcado, número em ordem na nota, cartão com autor, data (DD/MM, com ano se não for o
  atual), texto e "Resolver". Computador: na margem direita se couber, senão abaixo do parágrafo.
  Celular: abre ao tocar no número ou no trecho.
- Comentar: com seleção numa linha só, não vazia e fora de código, fórmula, link e propriedades. Trecho já
  marcado ganha só o `%%`. O texto digitado perde quebras de linha (viram espaço) e `%%` (vira `%`).
- Autor vem de um ajuste "Seu nome nos comentários", vazio por padrão. **Nunca** preencher sozinho com o
  nome do usuário do sistema ou da conta.
- Resolver apaga o `%%…%%` e tira o `==` daquele trecho. No computador, um Ctrl+Z desfaz tudo. Antes de gravar,
  conferir que o texto naquela posição ainda é o mesmo; se mudou, não fazer nada.
- Notas do Excalidraw usam `%%` na própria estrutura: não mudar nada nelas.

- **Regras fechadas na revisão (30/12), iguais nos dois aplicativos:**
  - Fórmula em linha segue a regra do computador (`src/math.rs`): `$` que fecha seguido de dígito não é
    fórmula. `De R$10 %%nota%% ou R$20` esconde a nota.
  - `%%` dentro de HTML (bloco, etiqueta ou `<!-- -->`) é texto e não abre nem fecha comentário.
  - **Endereço solto não protege `%%`** (muda a regra anterior, que adivinhava onde o endereço termina e
    fazia sumir texto visível). `%%` num endereço escrito solto abre e fecha comentário como em qualquer
    texto. Só é parte do endereço onde o Markdown delimita: destino `[texto](https://…)`, `<https://…>` e
    definição `[r]: https://…`. Tabela que os dois testam:

    | Entrada | Leitura |
    |---|---|
    | `https://a.com%%nota%% b` | `https://a.com b` |
    | `veja https://a.com.%%nota%% Pagar. %%outra%%` | `veja https://a.com. Pagar. ` |
    | `**https://a.com**%%nota%% Pagar até sexta. %%outra%%` | `**https://a.com** Pagar até sexta. ` |
    | `veja "https://a.com"%%nota%% fim` | `veja "https://a.com" fim` |
    | `%%ver https://a.com%%fim` | `fim` |
    | `https://a.com%% nota %% b` | `https://a.com b` |
    | `==https://a.com== e ==https://b.com==%%2026-12-30: x%% Pagar. %%y%%` | só `b.com` tem comentário; depois ` Pagar. ` |
    | `a == b ==https://a.com==%%2026-12-30: x%% c` | comentário some, ` c` fica |
    | `[t](https://a.com/1%%2)%%x%% b` | link inteiro, depois ` b` |
    | `<https://a.com/1%%2%%3>%%x%% b` | endereço inteiro, depois ` b` |

  - `%%…%%` sozinho na linha some com a linha inteira: não parte parágrafo nem tabela.
  - Comentar nunca muda a formatação em volta; se mudaria, recusa e mantém o que a pessoa digitou.
  - O custo cresce em linha reta com o tamanho da nota, também em entrada maldosa.

### Cartões de link
- Linha de parágrafo no nível da nota (fora de lista, citação e tabela) que tem **só** um link `http`/`https`:
  `https://…`, `<https://…>` ou `[texto](https://…)`. Várias linhas seguidas assim: um cartão cada.
  Se uma linha do parágrafo tiver outro texto, o parágrafo inteiro continua como hoje.
- Título: o texto do link; sem texto, o endereço sem `https://`. Abaixo: `Serviço · tipo` para site conhecido,
  ou o servidor para os outros. Quadrado colorido com a letra do serviço; **nenhum logotipo**.
- Serviço reconhecido pelo servidor exato ou subdomínio verdadeiro (`docs.google.com.golpe.com` não é
  Google). Lista: Google Drive/Docs/Planilhas/Apresentações/Formulários, Maps, Agenda, GitHub, GitLab, Figma,
  Notion, Trello, Dropbox, OneDrive, Spotify, Vimeo, Loom, Miro, Canva, Slack, Discord, WhatsApp, Instagram,
  Wikipédia. YouTube fica com o cartão de vídeo que já existe onde ele já existe.
- **Sem internet**: nada é buscado para montar o cartão. Clicar abre pelo mesmo caminho e com as mesmas
  checagens dos links de hoje. O endereço inteiro aparece ao passar o mouse (computador).

## Frente A · 2º APK (`apk-tema-memoria`; só `android/AndroidManifest.xml`, `android/src/logica/local.rs`, quem o chama e o workflow)
- **Tema escuro.** Hipótese: `@style/AppTheme` é claro, e por isso a WebView informa sempre claro. Provar
  primeiro (o que o modelo do dioxus-cli 0.7.10 gera), depois usar um tema DayNight sem barra que exista no
  APK. A atividade do wry é AppCompat: tema que não descende de AppCompat derruba o app ao abrir.
- **Memória interna.** Não mover, copiar nem apagar arquivo nenhum. Regra: só a interna tem notas → interna;
  só a externa tem → externa; nenhuma → como hoje; as duas têm → fica a externa, que é a que o app mostra hoje,
  com aviso de que há notas também na interna. "Ter notas" = algum arquivo do usuário, em qualquer subpasta,
  sem contar pastas ocultas e temporários da sincronização. Erro ao ler a interna não é "vazia": avisar.
  Não deixar pasta externa vazia criada quando a interna for escolhida.
- **Conferir o perigo maior:** o estado da sincronização fica fora do cofre. Se a raiz trocar, a
  sincronização pode entender "tudo foi apagado" e apagar no servidor? Responder com o código e com um
  teste. Se puder, barrar.
- Emulador (branch `edicao-celular-emulador` tem o workflow e o roteiro): captura com o sistema claro, escuro e
  trocando com o app aberto; notas na interna com `Android/data/…` criada depois, e continuam na lista.

## Frente B · Blocos no celular (`blocos-celular`; `android/`, menos os arquivos da frente A)
Leitura (`logica/markdown.rs`, `ui/leitura.rs`, `estilo.css`), inserir colunas e comentar pela barra
(`logica/formatar.rs`, `ui/barra.rs`, `barra.js`), ajuste do nome (`logica/ajustes.rs`). Todo texto da nota continua
escapado; o teste de entrada hostil cobre os três blocos. Tarefas dentro de colunas continuam marcáveis.
Claro e escuro. Capturas do Chrome sem tela para eu olhar.

## Frente C · Blocos no computador (`blocos-desktop`; só `src/`)
- Leitura (`preview.rs`, `callout_ui.rs`, `video_card.rs` como exemplo): os três blocos como no desenho.
- Editor ao vivo: colunas, comentários e cartões seguem o costume da casa para blocos (fora do cursor,
  desenhado; no cursor, texto cru). Se lado a lado ao vivo exigir refazer o editor, fica empilhado ali e lado a
  lado na Leitura: **dizer isso**, sem fingir. `%%` ao vivo fica visível, apagado, nunca escondido no cursor.
- Menu `/`, Inserir, botão direito, paleta e barra de seleção: "2 colunas", "3 colunas", "Comentar" e
  "Resolver comentário". Sem atalho padrão novo.
- Exportar (`export.rs`): comentário não sai no arquivo exportado; colunas e cartões continuam legíveis.
- Velocidade: nenhuma linha acima do original; o caminho sem `%%`, sem `multi-column` e sem link sozinho não
  pode custar mais. O resumo fixado dos campos de `Markdown` só muda em campo novo.

## Regras das três frentes
- `ESTADO-<FRENTE>.md` no primeiro minuto (em `.git/info/exclude`), plano curto, avançar rápido.
- Sem compilar no PC do dono: só `cargo +1.95.0 fmt`. Testes no CI, com `-R br-bruno-br/rustidian`.
- Nenhuma janela na tela do dono. pt-BR (no computador, por `src/i18n.rs`). Nenhuma dependência nova.
- Testes com CRLF, acento, emoji, código, fórmula, propriedades, `%%` sem par e texto vazio.
- Sala limpa: não ler `upstream*` nem o GitHub do original. Não juntar na main.
- Pronto: CI verde, casos do contrato testados, imagens entregues para conferência. Depois, revisor
  Opus independente por frente, com ordem de refutar.
