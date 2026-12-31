<div align="center">

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/capa-claro.svg">
  <img src="docs/images/readme/capa-escuro.svg" width="100%" alt="Rustidian: notas em Markdown, nativo em Rust. Camadas de notas ligadas num grafo, ao lado do logo.">
</picture>

# Rustidian

<table>
  <tr>
    <td align="center"><img src="docs/brand/themes/signature.png" width="96" height="96" alt="Logo Rustidian, tema Signature"><br><sub>Signature</sub></td>
    <td align="center"><img src="docs/brand/rustidian.png" width="96" height="96" alt="Logo Rustidian, verde-azulado"><br><sub>Teal</sub></td>
    <td align="center"><img src="docs/brand/themes/love-space.png" width="96" height="96" alt="Logo Rustidian, tema Love Space"><br><sub>Love Space</sub></td>
    <td align="center"><img src="docs/brand/themes/elpis-gold.png" width="96" height="96" alt="Logo Rustidian, tema Elpis Gold"><br><sub>Elpis Gold</sub></td>
  </tr>
</table>

**Um caderno de notas em Markdown, nativo em Rust. Seus arquivos, suas pastas, sem conta.**

Windows · Linux · Android · servidor sem tela

[![Rust checks](https://github.com/br-bruno-br/rustidian/actions/workflows/native.yml/badge.svg?branch=main)](https://github.com/br-bruno-br/rustidian/actions/workflows/native.yml)
[![Windows](https://github.com/br-bruno-br/rustidian/actions/workflows/plataformas.yml/badge.svg?branch=main)](https://github.com/br-bruno-br/rustidian/actions/workflows/plataformas.yml)

Português · [English](README.en.md)

<p align="center">
<a href="#simples-de-usar">Simples de usar</a> · <a href="#em-movimento">Vídeos</a> · <a href="#muitas-ferramentas">Ferramentas</a> · <a href="#desempenho">Desempenho</a> · <a href="#números-do-projeto">Números</a> · <a href="#como-compilar">Compilar</a>
</p>

</div>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/hero-claro.png">
  <img src="docs/images/readme/hero-escuro.png" alt="Rustidian com o explorador de arquivos, uma nota de projeto aberta e o sumário à direita">
</picture>

## O que é

O Rustidian guarda as notas em pastas comuns de arquivos Markdown. Não pede conta e abre cofres do Obsidian direto, sem importar nada: os `.md`, os `.canvas` e os desenhos `.excalidraw.md` continuam no mesmo formato. Tudo é nativo em Rust, da interface ao editor, sem navegador embutido.

Este repositório é um fork do [Rustidian de Masih Moafi](https://github.com/MasihMoafi/rustidian), feito para o dono largar o Obsidian e usar o mesmo editor no Windows, no Android e no Linux. Independente, sem ligação com o Obsidian.

## Simples de usar

Abra a pasta onde as notas já estão, escreva em Markdown e veja. Não há conta, importação nem banco de dados: cada nota continua um arquivo `.md`.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/telas/simples-claro.webp">
  <img src="docs/images/readme/telas/simples-escuro.webp" width="100%" alt="Três passos: abrir a pasta pelo menu Arquivo, escrever em Markdown e ver a nota pronta">
</picture>

## Em movimento

Gravados quadro a quadro pelo próprio app, sem tela, no CI. Cada um tem a versão em MP4.

<table>
  <tr>
    <td width="50%"><img src="docs/images/readme/video/escrever.gif" alt="Digitar Markdown e ver virar tela"><br><sub><b>Digitar Markdown e ver virar tela</b>. A marcação some das linhas em que o cursor não está; Ctrl+E mostra a nota pronta. <a href="docs/images/readme/video/escrever.mp4">MP4</a></sub></td>
    <td width="50%"><img src="docs/images/readme/video/paletas.gif" alt="Oito paletas, claro e escuro"><br><sub><b>Oito paletas, claro e escuro</b>. A mesma nota trocando de paleta, sem reiniciar. <a href="docs/images/readme/video/paletas.mp4">MP4</a></sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/readme/video/grafo.gif" alt="Grafo, animado no tempo"><br><sub><b>Grafo, animado no tempo</b>. As notas entram na ordem em que foram criadas, com os links junto. <a href="docs/images/readme/video/grafo.mp4">MP4</a></sub></td>
    <td width="50%"><img src="docs/images/readme/video/buscar.gif" alt="Buscar no cofre"><br><sub><b>Buscar no cofre</b>. Ctrl+Shift+F: o resultado aparece enquanto se digita. <a href="docs/images/readme/video/buscar.mp4">MP4</a></sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/readme/video/abrir.gif" alt="Ctrl+O"><br><sub><b>Ctrl+O</b>. Abrir qualquer nota pelo nome, sem tirar as mãos do teclado. <a href="docs/images/readme/video/abrir.mp4">MP4</a></sub></td>
    <td width="50%"><img src="docs/images/readme/video/arte.gif" alt="Uma paisagem de fim de tarde sendo desenhada no editor"><br><sub><b>Desenhar</b>. Do papel em branco: o céu, a serra, o lago e a margem em velocidade acelerada; depois o sol, o reflexo, a janela acesa, os pássaros, a grama e a assinatura. Tudo com as ferramentas do próprio editor. <a href="docs/images/readme/video/arte.mp4">MP4</a></sub></td>
  </tr>
</table>

## Muitas ferramentas

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/telas/ferramentas-claro.webp">
  <img src="docs/images/readme/telas/ferramentas-escuro.webp" width="100%" alt="Mosaico: em destaque um desenho Excalidraw sendo editado; depois grafo, quadro, tarefas com data, calendário, Dataview, histórico de versões, terminal com o nota e a lista das outras ferramentas">
</picture>

## Uma nota, do texto à tela

Isto é o arquivo, exatamente como fica no disco:

````markdown
---
matéria: Física
tema: Oscilações
revisado: 2026-12-20
---
# Movimento harmônico simples

Resumo da aula de quinta. Revisar junto com a [[Lei de Hooke]] antes da prova.

> [!tip] Ideia central
> A força sempre puxa o corpo de volta ao equilíbrio, proporcional ao deslocamento.

$$
x(t) = A \cos(\omega t + \varphi), \qquad T = 2\pi \sqrt{\frac{m}{k}}
$$

```mermaid
flowchart LR
    A[Deslocamento] --> B[Força restauradora]
    B --> C[Aceleração]
    C --> D[Nova posição]
    D --> A
```

| Grandeza | Símbolo | Unidade |
| --- | :---: | --- |
| Amplitude | A | metro |
| Período | T | segundo |
| Frequência angular | ω | radiano por segundo |

- [x] Rever a dedução do período
- [ ] Resolver a lista 4, exercícios 1 a 6

```rust
/// Período de um oscilador massa-mola, em segundos.
fn periodo(massa_kg: f64, constante: f64) -> f64 {
    2.0 * std::f64::consts::PI * (massa_kg / constante).sqrt()
}
```
````

E isto é o que o Rustidian mostra: propriedades, link, callout, fórmula, fluxograma, tabela, tarefas e código realçado, tudo desenhado no próprio app, sem internet.

<p align="center"><img src="docs/images/readme/leitura-completa.png" width="820" alt="A nota de física renderizada: propriedades, callout, fórmula, fluxograma Mermaid, tabela, tarefas e bloco Rust realçado"></p>

## Oito paletas, claro e escuro

A mesma nota (um roteiro de viagem) em cada paleta. Troca em **Configurações → Aparência**, sem reiniciar.

<table>
  <tr>
    <td align="center"><img src="docs/images/readme/paleta-teal-escuro.png" alt="Paleta Teal, escuro"><br><sub><b>Teal</b> · escuro</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-signature-escuro.png" alt="Paleta Signature, escuro"><br><sub><b>Signature</b> · escuro</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-love-space-claro.png" alt="Paleta Love Space, claro"><br><sub><b>Love Space</b> · claro</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-elpis-gold-claro.png" alt="Paleta Elpis Gold, claro"><br><sub><b>Elpis Gold</b> · claro</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/readme/paleta-kanagawa-escuro.png" alt="Paleta Kanagawa, escuro"><br><sub><b>Kanagawa</b> · escuro</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-midnight-ice-escuro.png" alt="Paleta Gelo da meia-noite, escuro"><br><sub><b>Gelo da meia-noite</b> · escuro</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-forest-claro.png" alt="Paleta Floresta, claro"><br><sub><b>Floresta</b> · claro</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-natal-escuro.png" alt="Paleta Natal, escuro"><br><sub><b>Natal</b> · escuro</sub></td>
  </tr>
</table>

<details>
<summary>As outras oito combinações</summary>

<table>
  <tr>
    <td align="center"><img src="docs/images/readme/paleta-teal-claro.png" alt="Paleta Teal, claro"><br><sub>Teal · claro</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-signature-claro.png" alt="Paleta Signature, claro"><br><sub>Signature · claro</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-love-space-escuro.png" alt="Paleta Love Space, escuro"><br><sub>Love Space · escuro</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-elpis-gold-escuro.png" alt="Paleta Elpis Gold, escuro"><br><sub>Elpis Gold · escuro</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/readme/paleta-kanagawa-claro.png" alt="Paleta Kanagawa, claro"><br><sub>Kanagawa · claro</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-midnight-ice-claro.png" alt="Paleta Gelo da meia-noite, claro"><br><sub>Gelo da meia-noite · claro</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-forest-escuro.png" alt="Paleta Floresta, escuro"><br><sub>Floresta · escuro</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-natal-claro.png" alt="Paleta Natal, claro"><br><sub>Natal · claro</sub></td>
  </tr>
</table>

</details>

## Escrever

<table>
  <tr>
    <td width="50%"><img src="docs/images/readme/codigo.png" alt="Nota com blocos de Rust e Python realçados"><br><sub><b>Código realçado</b> em dezenas de linguagens, com botão de copiar.</sub></td>
    <td width="50%"><img src="docs/images/readme/formulas-mermaid.png" alt="Fórmulas e um fluxograma Mermaid"><br><sub><b>Fórmulas e Mermaid</b> desenhados no app, sem internet.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/readme/tabelas-callouts.png" alt="Roteiro com callouts e tabelas"><br><sub><b>Tabelas e callouts</b>: inserir, colar da planilha, alinhar e editar célula por célula.</sub></td>
    <td width="50%"><img src="docs/images/readme/modo-foco.png" alt="Modo foco com a nota sozinha na tela"><br><sub><b>Modo foco</b>: só o texto, sem painéis.</sub></td>
  </tr>
</table>

- **Interface em português do Brasil** e **corretor ortográfico pt-BR** (dicionário baixado pelo botão "Baixar dicionário pt-BR" e conferido por sha256).
- **Vários cursores**: Alt+clique acrescenta um cursor, Ctrl+D seleciona a próxima ocorrência, Ctrl+Alt+↑/↓ sobe ou desce um cursor; o que se digita vale em todos, e um Ctrl+Z desfaz tudo junto.
- **Menu `/`, botão direito e paleta** inserem os mesmos blocos: títulos, listas, tarefa, tabela, callout, código, equação, Mermaid, imagem, nota incorporada e sumário clicável. A **barra de seleção** formata o texto, com sublinhado e destaque colorido.
- **Colunas, comentários e cartões de link**, no computador e no Android, em Markdown comum:

<p align="center"><img src="docs/images/readme/blocos.png" width="820" alt="Nota com três colunas de tarefas, um comentário na margem e cartões de link"></p>

```markdown
> [!multi-column]
>
> > [!todo] A fazer
> > - [ ] Comprar tinta
>
> > [!success] Feito
> > - [x] Visita do pintor

A obra deve durar ==duas semanas==%%Ana 2026-12-29: confirmar o prazo%%.

[Orçamento da obra](https://docs.google.com/spreadsheets/d/exemplo)
```

  Em tela estreita as colunas se empilham. O comentário aparece ao lado do trecho, com **Resolver**, e não sai na exportação. Uma linha só com um link vira cartão, sem buscar nada na internet.
- **Propriedades** editadas no painel sem reescrever o cabeçalho: comentários, ordem e fim de linha ficam como estavam. Um `[[link]]` numa propriedade é clicável.
- **Renomear com segurança**: links dentro de código não são tocados, notas com o mesmo nome em pastas diferentes são desambiguadas, e com "Atualizar links" desligado o app pergunta antes.
- **Menções sem link**: o painel de backlinks lista as notas que citam o título da nota aberta, e o botão **Link** transforma a menção em `[[link]]`.

## Organizar e ver

<table>
  <tr>
    <td width="50%"><img src="docs/images/readme/grafo.png" alt="Visão de grafo de um cofre com 43 notas"><br><sub><b>Grafo</b> com grupos, filtros e forças ajustáveis.</sub></td>
    <td width="50%"><img src="docs/images/readme/calendario.png" alt="Nota diária com o calendário ao lado"><br><sub><b>Calendário e notas periódicas</b>: diária, semanal, mensal, trimestral e anual, com os modelos do Obsidian.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/readme/dividir.png" alt="Duas notas lado a lado"><br><sub><b>Tela dividida</b>: cada painel com as suas abas; a mesma nota nos dois é uma só.</sub></td>
    <td width="50%"><img src="docs/images/readme/dataview.png" alt="Tabela Dataview de livros"><br><sub><b>Dataview</b>: blocos <code>TABLE</code> com <code>FROM</code>, <code>WHERE</code> e <code>SORT</code> viram tabela na Leitura.</sub></td>
  </tr>
</table>

## Quadro e desenho

<table>
  <tr>
    <td width="50%"><img src="docs/images/readme/quadro.png" alt="Quadro com cartões vivos de notas"><br><sub><b>Quadro estilo Heptabase</b> (arquivos <code>.canvas</code>): cada nota vira um cartão vivo, editável no lugar, com seções, quadro dentro de quadro, mapa mental e etiquetas.</sub></td>
    <td width="50%"><img src="docs/images/readme/video/desenho.gif" alt="Um fluxograma sendo editado: caixa nova, seta presa e cor trocada"><br><sub><b>Desenhos do Excalidraw</b> (<code>.excalidraw.md</code>): criar e editar na própria aba, com formas, texto, imagem, lápis (o traço fechado preenche a área), cor livre por código, setas presas (as de cotovelo que já estão no desenho se refazem quando a forma anda), grupos, biblioteca, laço, busca, minimapa e exportação em SVG. As molduras que vêm no arquivo se movem e se redimensionam com o conteúdo. O arquivo nunca é regravado só por ser aberto. <a href="docs/images/readme/video/desenho.mp4">MP4</a></sub></td>
  </tr>
  <tr>
    <td colspan="2"><img src="docs/images/readme/arte.png" width="100%" alt="Ilustração Fim de tarde na serra aberta no editor de desenho"><br><sub><b>Fim de tarde na serra</b>: a paisagem do vídeo, pronta, num <code>.excalidraw.md</code>. Áreas preenchidas, opacidade, lápis e formas, sem imagem importada.</sub></td>
  </tr>
  <tr>
    <td colspan="2"><img src="docs/images/readme/video/arte2.gif" width="100%" alt="Balões de ar quente sendo desenhados no editor, sobre um mar de nuvens"><br><sub><b>Balões sobre as nuvens</b>: o céu e o mar de nuvens saem primeiro, em velocidade acelerada; depois, elipses uma dentro da outra viram os gomos, o lápis puxa as cordas e a guirlanda, e o laço troca a cor do traço de tudo de uma vez. <a href="docs/images/readme/video/arte2.mp4">MP4</a></sub></td>
  </tr>
</table>

## Histórico das notas

<table>
  <tr>
    <td width="50%"><img src="docs/images/readme/historico.png" alt="Linha do tempo das versões de uma nota"></td>
    <td width="50%">

- Versões de cada nota, guardadas pela diferença (ocupa pouco espaço), com restaurar e ver a diferença.
- **Linha do tempo** com barra deslizante, **versões com nome** e **apagar do histórico**.
- **Desfazer que continua** depois de fechar a nota ou o app, com galhos.
- **Achar o que apaguei** e **histórico de um trecho**.
- Mudança feita por outro programa também vira versão.

</td>
  </tr>
</table>

## Vídeos e links

<table>
  <tr>
    <td width="50%"><img src="docs/images/readme/cartao-video.png" alt="Cartão de vídeo numa nota"></td>
    <td width="50%">

- Um `<iframe>` do YouTube vira um **cartão clicável** que abre no navegador.
- Com **imagens remotas** ligadas, o cartão mostra miniatura, título e canal. Desligado (o padrão), nada sai do computador.
- Links `obsidian://open?vault=…&file=…` e `rustidian://` abrem a nota dentro do app.
- Clique do meio numa aba fecha a aba, depois de confirmar.

</td>
  </tr>
</table>

## Sincronização cifrada, Android e servidor sem tela

```mermaid
flowchart LR
    PC["Rustidian no PC"] <-- "notas cifradas" --> S["nota-servidor<br/>guarda só o que não consegue ler"]
    A["App Android"] <-- "notas cifradas" --> S
    S --> D["cópia no servidor de casa<br/>e backup"]
```

- **Sync de ponta a ponta**: `nota-cripto` cifra no aparelho; o servidor (`nota-servidor`) guarda só conteúdo cifrado. Cada aparelho tem a cópia completa e funciona sem rede. Se a nota mudou nos dois lados, as duas versões ficam.
- **Android** (fase inicial, em Dioxus): lista, busca, editor com salvamento automático e barra de formatação acima do teclado, imagens da galeria, colunas, comentários e cartões de link, tema claro e escuro, leitura formatada, lixeira e sync com o mesmo motor do desktop. A frase secreta nunca vai para arquivo.
- **`nota`, o Rustidian sem tela**, para servidor e para agentes de IA:

```sh
cargo build --release --locked --no-default-features --bin nota

nota buscar "tag:projeto" --cofre ~/Notas
nota ler "Projeto Aurora" --cofre ~/Notas --json
nota acrescentar Diario/2026-12-27 --texto "Feito." --cofre ~/Notas

# como servidor MCP, para um agente ler e escrever no cofre
claude mcp add rustidian -- nota mcp --cofre ~/Notas
```

## Seus dados estão seguros

Garantias que existem no código e têm testes automatizados.

| Garantia | Como |
| --- | --- |
| Nota nunca é apagada de vez | O que some vai para `.trash/` do cofre (é um `rename`, nunca `rm`), com confirmação antes |
| Conflito não perde nada | Se a nota mudou nos dois lados, a outra versão é salva como `nome (conflito aparelho data).md` |
| Servidor não lê as notas | Cifra de ponta a ponta; o servidor guarda só conteúdo cifrado |
| Gravação sem arquivo pela metade | Arquivo temporário na mesma pasta, `sync_all` e `rename` por cima |
| Duas abas nunca divergem | Abrir, voltar ou reabrir uma nota que já está aberta leva à aba dela; as cópias limpas recebem o que foi gravado |
| Cabeçalho intacto | Editar uma propriedade troca só as linhas dela; se não der para fazer com segurança, nada é gravado |
| Nota que pode ser estragada não abre | Nota grande demais ou que não está em UTF-8 não é aberta |
| Vigia não perde nota | Uma nota que a varredura não achou só sai do índice depois de conferida duas vezes |
| Atualização é a que o dono assinou | O app só instala o que bate com a chave pública embutida (ed25519 e SHA256SUMS) |

## Comparação honesta

| | Este fork | [Original](https://github.com/MasihMoafi/rustidian) | Obsidian |
| --- | :---: | :---: | :---: |
| Nativo, sem navegador embutido | ✅ | ✅ | — |
| Foco no Windows | ✅ | Linux e macOS | ✅ |
| Interface e corretor em pt-BR | ✅ | — | interface sim |
| App Android | fase inicial | — | ✅ |
| Sync cifrado com servidor próprio | ✅ | — | pago, servidor deles |
| Histórico de versões e desfazer que continua | ✅ | — | recuperação de arquivo |
| Desenho Excalidraw | ✅ cria e edita | ✅ edita | plugin |
| Ler em voz alta e ditado | — | ✅ (Linux) | plugin |
| Plugins | — | plugins nativos próprios | ✅ comunidade |

## Desempenho

O nosso contra o [original](https://github.com/MasihMoafi/rustidian) (commit `b13bc9d`, só compilado e executado), no mesmo runner, em 5 rodadas intercaladas, mediana de cada uma. É **medição de CPU em Linux no CI, sem GPU**: compara o custo do código, não é a fluidez na sua máquina.

O nosso fica **abaixo do original em todas as linhas** desta medição. A primeira consulta de backlinks ficou 79% abaixo (3,22 contra 15,2 ms) e ler Markdown de 104 KB, 30% abaixo (2,97 contra 4,24 ms). O binário release tem 52,9 contra 54,1 MB (−2%). Abrir o cofre (−4%) e indexar backlinks (−5%) são praticamente um empate: a diferença é menor que a variação entre as rodadas. A tesselação do explorador de 100 e de 1000 notas também fica no limite da medida, que conta microssegundos inteiros (6 contra 7 µs). Abrir o cofre foi medido sem a foto do índice, que o original não tem.

A busca tem dois custos. A primeira depois de abrir o cofre prepara o texto em minúsculas: achando as 5000 notas (“connected”) ficou 38% abaixo. As buscas repetidas, marcadas assim nos gráficos, ficaram de 28% a 88% abaixo (termo que não existe: −53%).

A tabela completa traz também o [RustSidian](https://github.com/siddarth1872004/RustSidian) (commit `399a900`, só compilado e executado pela API pública, nas mesmas rodadas). Contra ele o nosso abre o cofre 32% mais rápido, busca de 23% a 89% mais rápido e usa menos memória (−19% no cofre, −11% nos backlinks). Ele ganha em três linhas: ler Markdown (o nosso leva 65% a mais), a primeira consulta de backlinks (1,32 contra 3,22 ms) e o binário (20,0 contra 52,9 MB). A linha de Markdown compara trabalhos diferentes: a nossa leitura já monta toda a decoração do editor, a dele monta só uma árvore de blocos. Na busca “你好” o RustSidian 0.6.1 para com panic no analisador de consulta, então essa linha fica sem número. O editor e o explorador dele não têm medida equivalente.

<p align="center">
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/medicoes/editor-claro.svg">
  <img src="docs/images/readme/medicoes/editor-escuro.svg" width="100%" alt="Gráfico do tempo de CPU por quadro no editor, este fork contra o original">
</picture>
</p>

<p align="center">
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/medicoes/cofre-claro.svg">
  <img src="docs/images/readme/medicoes/cofre-escuro.svg" width="100%" alt="Gráfico do tempo de abrir o cofre, buscar, indexar links e desenhar o explorador, este fork contra o original">
</picture>
</p>

<p align="center">
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/medicoes/memoria-claro.svg">
  <img src="docs/images/readme/medicoes/memoria-escuro.svg" width="100%" alt="Gráfico de memória de pico e tamanho do binário, este fork contra o original">
</picture>
</p>

<details>
<summary>Tabela completa da medição</summary>

<!-- medicoes:inicio -->
| Medida | Este fork | Original | Diferença | RustSidian | Nosso vs RustSidian |
| --- | ---: | ---: | ---: | ---: | ---: |
| Editor, 20 blocos iguais: digitando | 486 µs | 860 µs | -43% | - | - |
| Editor, 20 blocos iguais: parado | 30,0 µs | 154 µs | -81% | - | - |
| Editor, 20 blocos iguais: primeiro quadro | 22,7 ms | 24,9 ms | -9% | - | - |
| Editor, 200 blocos iguais: digitando | 1,33 ms | 4,23 ms | -69% | - | - |
| Editor, 200 blocos iguais: parado | 84,0 µs | 1,30 ms | -94% | - | - |
| Editor, 200 blocos iguais: primeiro quadro | 19,4 ms | 31,4 ms | -38% | - | - |
| Editor, 500 blocos iguais: digitando | 3,37 ms | 11,2 ms | -70% | - | - |
| Editor, 500 blocos iguais: parado | 190 µs | 3,21 ms | -94% | - | - |
| Editor, 500 blocos iguais: primeiro quadro | 43,2 ms | 71,0 ms | -39% | - | - |
| Editor, 20 blocos variados: digitando | 500 µs | 864 µs | -42% | - | - |
| Editor, 20 blocos variados: parado | 30,0 µs | 152 µs | -80% | - | - |
| Editor, 20 blocos variados: primeiro quadro | 25,0 ms | 27,3 ms | -9% | - | - |
| Editor, 200 blocos variados: digitando | 1,36 ms | 4,24 ms | -68% | - | - |
| Editor, 200 blocos variados: parado | 87,5 µs | 1,31 ms | -93% | - | - |
| Editor, 200 blocos variados: primeiro quadro | 40,4 ms | 59,5 ms | -32% | - | - |
| Editor, 500 blocos variados: digitando | 3,48 ms | 11,4 ms | -69% | - | - |
| Editor, 500 blocos variados: parado | 204 µs | 3,33 ms | -94% | - | - |
| Editor, 500 blocos variados: primeiro quadro | 80,1 ms | 117 ms | -32% | - | - |
| Editor, nota de 564 KB: digitando | 30,1 ms | 99,9 ms | -70% | - | - |
| Editor, nota de 564 KB: parado | 3,06 ms | 32,7 ms | -91% | - | - |
| Editor, nota de 564 KB: primeiro quadro | 376 ms | 592 ms | -37% | - | - |
| Abrir o cofre de 5000 notas, sem a foto do índice | 24,9 ms | 26,0 ms | -4% | 36,4 ms | -32% |
| Ler Markdown de 104 KB | 2,97 ms | 4,24 ms | -30% | 1,80 ms | **+65%** |
| Primeira busca (“connected”, 5000 notas) | 1,62 ms | 2,61 ms | -38% | 14,2 ms | -89% |
| Busca repetida: “note 04999” | 0,32 ms | 0,45 ms | -28% | 0,41 ms | -23% |
| Busca repetida: “你好” | 0,10 ms | 0,83 ms | -88% | - | - |
| Busca repetida: termo que não existe | 0,10 ms | 0,22 ms | -53% | 0,15 ms | -32% |
| Backlinks, 2000 notas: indexar | 8,83 ms | 9,31 ms | -5% | 9,00 ms | -2% |
| Backlinks: primeira consulta | 3,22 ms | 15,2 ms | -79% | 1,32 ms | **+143%** |
| Explorador, 100 notas: interface | 52,0 µs | 61,0 µs | -15% | - | - |
| Explorador, 100 notas: tesselação | 6,00 µs | 7,00 µs | -14% | - | - |
| Explorador, 1000 notas: interface | 56,0 µs | 90,0 µs | -38% | - | - |
| Explorador, 1000 notas: tesselação | 6,00 µs | 7,00 µs | -14% | - | - |
| Explorador, 5000 notas: interface | 71,0 µs | 236 µs | -70% | - | - |
| Explorador, 5000 notas: tesselação | 6,50 µs | 8,00 µs | -19% | - | - |
| Memória: editor, blocos iguais | 55,1 MB | 66,5 MB | -17% | - | - |
| Memória: editor, blocos variados | 63,3 MB | 76,7 MB | -17% | - | - |
| Memória: editor, nota grande | 190 MB | 238 MB | -20% | - | - |
| Memória: cofre de 5000 notas | 12,4 MB | 16,6 MB | -26% | 15,3 MB | -19% |
| Memória: backlinks | 6,18 MB | 7,25 MB | -15% | 6,96 MB | -11% |
| Memória: explorador | 15,6 MB | 21,1 MB | -26% | - | - |
| Binário release (Linux) | 52,9 MB | 54,1 MB | -2% | 20,0 MB | **+164%** |
<!-- medicoes:fim -->

</details>

Fonte: [run 52548308190](https://github.com/br-bruno-br/rustidian/actions/runs/52548308190) do workflow [`medicoes.yml`](.github/workflows/medicoes.yml); os dados estão em [`medicoes.json`](docs/images/readme/medicoes/medicoes.json).

### E o Obsidian? (fonte externa)

**Fonte externa: não medimos o Obsidian**, e estes números não se comparam com os de cima (instalador compactado não é binário, e memória relatada por um usuário não é a nossa medição).

| Obsidian (fonte externa) | Valor | De onde e quando |
| --- | ---: | --- |
| Instalador Windows (`.exe`, universal) | 250 MB | [release 1.16.2 no GitHub](https://github.com/obsidianmd/obsidian-releases/releases/tag/v1.16.2), 2026-12-22 |
| AppImage Linux (x86_64) | 135 MB | idem |
| Pacote `.deb` (amd64) | 108 MB | idem |
| APK Android | 22 MB | idem |
| Memória parado, sem plugins (Windows 11, versão 1.12.7) | 335 a 340 MB | [relato de um usuário](https://github.com/Automattic/harper/issues/3354), 2026-05-11 |

MB = 1.000.000 de bytes. Consultado em 2026-12-27.

## Números do projeto

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/numeros/numeros-claro.svg">
  <img src="docs/images/readme/numeros/numeros-escuro.svg" width="100%" alt="Testes automatizados, linhas de Rust, plataformas e tamanho do binário">
</picture>

Contados pelo workflow (`scripts/readme/numeros.py`), não digitados: testes são as funções `#[test]` do nosso código, sem as que só geram capturas; as linhas não incluem as cópias de terceiros em `vendor/`.

## Como compilar

Este fork ainda não tem release próprio. Release para Windows: em breve.

**Windows** (Rust com o alvo MSVC):

```powershell
cargo build --release --bin rustidian
.\target\release\rustidian.exe
```

**Linux** (x86_64, glibc 2.39 ou mais nova, como o Ubuntu 24.04; X11 ou Wayland; os diálogos usam o `zenity`):

```sh
cargo build --release --bin rustidian
./target/release/rustidian "/caminho/do/cofre"
```

Em **Arquivo → Abrir pasta...** escolha uma cópia do seu cofre.

<details>
<summary>Atalhos principais</summary>

| Atalho | Faz |
| --- | --- |
| Ctrl+P | paleta de comandos |
| Ctrl+O | troca rápida de nota |
| Ctrl+N | nova nota |
| Ctrl+E | alterna leitura e edição |
| Ctrl+Shift+F | busca no cofre |
| Ctrl+S | salva (o app também salva sozinho depois de 600 ms parado) |
| Ctrl+C / Ctrl+X / Ctrl+V no explorador | copia, recorta e cola arquivos |

</details>

<details>
<summary>Medir lentidão</summary>

Com `RUSTIDIAN_PERF=<arquivo>`, o app acrescenta uma linha JSON por ação (`abrir_cofre`, `salvar`, `buscar`, `trocar_aba`, `quadro_lento` e outras), com o tempo em ms e o tamanho do cofre. Sem a variável, não abre arquivo nem lê relógio.

```powershell
$env:RUSTIDIAN_PERF = "$env:TEMP\rustidian-perf.jsonl"; .\target\release\rustidian.exe
```

</details>

As capturas, os vídeos e as telas compostas deste README são geradas pelos testes de tela (`egui_kittest`) no GitHub Actions, pelo workflow [`prints.yml`](.github/workflows/prints.yml), com [`scripts/readme/`](scripts/readme). As notas mostradas são de exemplo.

## Créditos e licença

- Original: [Rustidian, de Masih Moafi](https://github.com/MasihMoafi/rustidian). Nome e logo são dele.
- A ideia das menções sem link, da tela dividida e dos quadros vem do [RustSidian](https://github.com/siddarth1872004/RustSidian) (MIT); o código é nosso.
- Corretor: [spellbook](https://github.com/helix-editor/spellbook) com o dicionário VERO (LibreOffice).
- Bibliotecas de terceiros: [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).
- Licença: [MIT](LICENSE).

Plano e estado de cada frente: [docs/bruno/PLANO.md](docs/bruno/PLANO.md) e [docs/bruno/PENDENCIAS.md](docs/bruno/PENDENCIAS.md).

Correções que servem a todos saem em branches `upstream/<assunto>`, para virar Pull Request no original. Veja o [CONTRIBUTING.md](CONTRIBUTING.md).
