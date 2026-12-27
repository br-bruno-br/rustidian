<div align="center">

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

</div>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/hero-claro.png">
  <img src="docs/images/readme/hero-escuro.png" alt="Rustidian com o explorador de arquivos, uma nota de projeto aberta e o sumário à direita">
</picture>

## O que é

O Rustidian guarda as notas em pastas comuns de arquivos Markdown. Não pede conta e abre cofres do Obsidian direto, sem importar nada: os `.md`, os `.canvas` e os desenhos `.excalidraw.md` continuam no mesmo formato. Tudo é nativo em Rust, da interface ao editor, sem navegador embutido.

Este repositório é um fork do [Rustidian de Masih Moafi](https://github.com/MasihMoafi/rustidian), feito para o dono largar o Obsidian e usar o mesmo editor no Windows, no Android e no Linux. Independente, sem ligação com o Obsidian.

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
    <td width="50%"><img src="docs/images/readme/desenho.png" alt="Desenho Excalidraw de um fluxo de pedido"><br><sub><b>Desenhos do Excalidraw</b> (<code>.excalidraw.md</code>) abertos numa aba, com zoom e exportação em SVG. O arquivo nunca é regravado só por ser aberto.</sub></td>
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
- **Android** (fase inicial, em Dioxus): lista, busca, editor com salvamento automático, leitura formatada, lixeira e sync com o mesmo motor do desktop. A frase secreta nunca vai para arquivo.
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
| Desenho Excalidraw | só ver | ✅ edita | plugin |
| Ler em voz alta e ditado | — | ✅ (Linux) | plugin |
| Plugins | — | plugins nativos próprios | ✅ comunidade |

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

As capturas deste README são geradas pelos testes de tela (`egui_kittest`) no GitHub Actions, pelo workflow [`prints.yml`](.github/workflows/prints.yml). As notas mostradas são de exemplo.

## Créditos e licença

- Original: [Rustidian, de Masih Moafi](https://github.com/MasihMoafi/rustidian). Nome e logo são dele.
- A ideia das menções sem link, da tela dividida e dos quadros vem do [RustSidian](https://github.com/siddarth1872004/RustSidian) (MIT); o código é nosso.
- Corretor: [spellbook](https://github.com/helix-editor/spellbook) com o dicionário VERO (LibreOffice).
- Bibliotecas de terceiros: [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).
- Licença: [MIT](LICENSE).

Plano e estado de cada frente: [docs/bruno/PLANO.md](docs/bruno/PLANO.md) e [docs/bruno/PENDENCIAS.md](docs/bruno/PENDENCIAS.md).

Correções que servem a todos saem em branches `upstream/<assunto>`, para virar Pull Request no original. Veja o [CONTRIBUTING.md](CONTRIBUTING.md).
