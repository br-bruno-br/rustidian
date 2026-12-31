<div align="center">

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/capa-en-claro.svg">
  <img src="docs/images/readme/capa-en-escuro.svg" width="100%" alt="Rustidian: Markdown notes, native in Rust. Layers of notes linked into a graph, next to the logo.">
</picture>

# Rustidian

<table>
  <tr>
    <td align="center"><img src="docs/brand/themes/signature.png" width="96" height="96" alt="Rustidian logo, Signature theme"><br><sub>Signature</sub></td>
    <td align="center"><img src="docs/brand/rustidian.png" width="96" height="96" alt="Rustidian logo, teal"><br><sub>Teal</sub></td>
    <td align="center"><img src="docs/brand/themes/love-space.png" width="96" height="96" alt="Rustidian logo, Love Space theme"><br><sub>Love Space</sub></td>
    <td align="center"><img src="docs/brand/themes/elpis-gold.png" width="96" height="96" alt="Rustidian logo, Elpis Gold theme"><br><sub>Elpis Gold</sub></td>
  </tr>
</table>

**A Markdown notebook, native in Rust. Your files, your folders, no account.**

Windows · Linux · Android · headless server

[![Rust checks](https://github.com/br-bruno-br/rustidian/actions/workflows/native.yml/badge.svg?branch=main)](https://github.com/br-bruno-br/rustidian/actions/workflows/native.yml)
[![Windows](https://github.com/br-bruno-br/rustidian/actions/workflows/plataformas.yml/badge.svg?branch=main)](https://github.com/br-bruno-br/rustidian/actions/workflows/plataformas.yml)

[Português](README.md) · English

<p align="center">
<a href="#simple-to-use">Simple to use</a> · <a href="#in-motion">Videos</a> · <a href="#many-tools">Tools</a> · <a href="#performance">Performance</a> · <a href="#project-numbers">Numbers</a> · <a href="#building">Build</a>
</p>

</div>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/hero-claro.png">
  <img src="docs/images/readme/hero-escuro.png" alt="Rustidian with the file explorer, a project note open and the outline on the right">
</picture>

> The interface of this fork is in Brazilian Portuguese, so the screenshots are too.

## What it is

Rustidian keeps notes in plain folders of Markdown files. It needs no account and opens Obsidian vaults directly, with no import: `.md`, `.canvas` and `.excalidraw.md` drawings keep their format. Everything is native Rust, from the interface to the editor, with no embedded browser.

This repository is a fork of [Masih Moafi's Rustidian](https://github.com/MasihMoafi/rustidian), made so its owner can leave Obsidian and use the same editor on Windows, Android and Linux. Independent, not affiliated with Obsidian.

## Simple to use

Open the folder where your notes already are, write Markdown and read it. No account, no import, no database: every note stays a `.md` file.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/telas/simples-en-claro.webp">
  <img src="docs/images/readme/telas/simples-en-escuro.webp" width="100%" alt="Three steps: open the folder from the File menu, write Markdown and read the finished note">
</picture>

## In motion

Recorded frame by frame by the app itself, with no screen, on CI. Each one also comes as MP4.

<table>
  <tr>
    <td width="50%"><img src="docs/images/readme/video/escrever.gif" alt="Type Markdown and watch it render"><br><sub><b>Type Markdown and watch it render</b>. The syntax hides on lines without the cursor; Ctrl+E shows the finished note. <a href="docs/images/readme/video/escrever.mp4">MP4</a></sub></td>
    <td width="50%"><img src="docs/images/readme/video/paletas.gif" alt="Eight palettes, light and dark"><br><sub><b>Eight palettes, light and dark</b>. The same note changing palette, with no restart. <a href="docs/images/readme/video/paletas.mp4">MP4</a></sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/readme/video/grafo.gif" alt="Graph, played back in time"><br><sub><b>Graph, played back in time</b>. Notes appear in the order they were created, links included. <a href="docs/images/readme/video/grafo.mp4">MP4</a></sub></td>
    <td width="50%"><img src="docs/images/readme/video/buscar.gif" alt="Vault search"><br><sub><b>Vault search</b>. Ctrl+Shift+F: results show up as you type. <a href="docs/images/readme/video/buscar.mp4">MP4</a></sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/readme/video/abrir.gif" alt="Ctrl+O"><br><sub><b>Ctrl+O</b>. Open any note by name without leaving the keyboard. <a href="docs/images/readme/video/abrir.mp4">MP4</a></sub></td>
    <td width="50%"><img src="docs/images/readme/video/arte.gif" alt="An evening landscape being drawn in the editor"><br><sub><b>Drawing</b>. From a blank page: sky, mountains, lake and shore sped up; then sun, reflection, lit window, birds, grass and signature. All drawn with the editor's own tools. <a href="docs/images/readme/video/arte.mp4">MP4</a></sub></td>
  </tr>
</table>

## Many tools

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/telas/ferramentas-en-claro.webp">
  <img src="docs/images/readme/telas/ferramentas-en-escuro.webp" width="100%" alt="Mosaic: a highlighted Excalidraw drawing being edited, then graph, canvas, dated tasks, calendar, Dataview, version history, terminal with nota and a list of the other tools">
</picture>

## One note, from text to screen

This is the file, exactly as it sits on disk:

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

And this is what Rustidian shows: properties, link, callout, formula, flowchart, table, tasks and highlighted code, all drawn by the app itself, offline.

<p align="center"><img src="docs/images/readme/leitura-completa.png" width="820" alt="The physics note rendered: properties, callout, formula, Mermaid flowchart, table, tasks and a highlighted Rust block"></p>

## Eight palettes, light and dark

The same note (a travel plan) in each palette. Switch in **Settings → Appearance**, no restart.

<table>
  <tr>
    <td align="center"><img src="docs/images/readme/paleta-teal-escuro.png" alt="Teal palette, dark"><br><sub><b>Teal</b> · dark</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-signature-escuro.png" alt="Signature palette, dark"><br><sub><b>Signature</b> · dark</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-love-space-claro.png" alt="Love Space palette, light"><br><sub><b>Love Space</b> · light</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-elpis-gold-claro.png" alt="Elpis Gold palette, light"><br><sub><b>Elpis Gold</b> · light</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/readme/paleta-kanagawa-escuro.png" alt="Kanagawa palette, dark"><br><sub><b>Kanagawa</b> · dark</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-midnight-ice-escuro.png" alt="Midnight Ice palette, dark"><br><sub><b>Midnight Ice</b> · dark</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-forest-claro.png" alt="Forest palette, light"><br><sub><b>Forest</b> · light</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-natal-escuro.png" alt="Christmas palette, dark"><br><sub><b>Natal</b> (Christmas) · dark</sub></td>
  </tr>
</table>

<details>
<summary>The other eight combinations</summary>

<table>
  <tr>
    <td align="center"><img src="docs/images/readme/paleta-teal-claro.png" alt="Teal palette, light"><br><sub>Teal · light</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-signature-claro.png" alt="Signature palette, light"><br><sub>Signature · light</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-love-space-escuro.png" alt="Love Space palette, dark"><br><sub>Love Space · dark</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-elpis-gold-escuro.png" alt="Elpis Gold palette, dark"><br><sub>Elpis Gold · dark</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/readme/paleta-kanagawa-claro.png" alt="Kanagawa palette, light"><br><sub>Kanagawa · light</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-midnight-ice-claro.png" alt="Midnight Ice palette, light"><br><sub>Midnight Ice · light</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-forest-escuro.png" alt="Forest palette, dark"><br><sub>Forest · dark</sub></td>
    <td align="center"><img src="docs/images/readme/paleta-natal-claro.png" alt="Christmas palette, light"><br><sub>Natal · light</sub></td>
  </tr>
</table>

</details>

## Writing

<table>
  <tr>
    <td width="50%"><img src="docs/images/readme/codigo.png" alt="Note with highlighted Rust and Python blocks"><br><sub><b>Highlighted code</b> in dozens of languages, with a copy button.</sub></td>
    <td width="50%"><img src="docs/images/readme/formulas-mermaid.png" alt="Formulas and a Mermaid flowchart"><br><sub><b>Formulas and Mermaid</b> drawn in the app, offline.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/readme/tabelas-callouts.png" alt="Travel plan with callouts and tables"><br><sub><b>Tables and callouts</b>: insert, paste from a spreadsheet, align and edit cell by cell.</sub></td>
    <td width="50%"><img src="docs/images/readme/modo-foco.png" alt="Focus mode with only the note on screen"><br><sub><b>Focus mode</b>: just the text, no panels.</sub></td>
  </tr>
</table>

- **Brazilian Portuguese interface** and **pt-BR spell checker** (dictionary downloaded on request and checked by sha256).
- **Multiple cursors**: Alt+click adds a cursor, Ctrl+D selects the next occurrence, Ctrl+Alt+Up/Down adds one above or below; typing applies to all of them, and one Ctrl+Z undoes it all.
- **`/` menu, right-click and palette** insert the same blocks: headings, lists, task, table, callout, code, equation, Mermaid, image, embedded note and a clickable table of contents. The **selection toolbar** formats text, including underline and coloured highlight.
- **Columns, comments and link cards**, on desktop and Android, in plain Markdown:

<p align="center"><img src="docs/images/readme/blocos.png" width="820" alt="Note with three task columns, a comment in the margin and link cards"></p>

```markdown
> [!multi-column]
>
> > [!todo] To do
> > - [ ] Buy paint
>
> > [!success] Done
> > - [x] Painter's visit

The work should take ==two weeks==%%Ana 2026-12-29: confirm the deadline%%.

[Renovation budget](https://docs.google.com/spreadsheets/d/example)
```

  On a narrow screen the columns stack. The comment shows beside the text, with **Resolve**, and is left out of exports. A line with only a link becomes a card, without fetching anything from the internet.
- **Properties** edited in the panel without rewriting the header: comments, order and line endings stay as they were. A `[[link]]` in a property is clickable.
- **Safe renaming**: links inside code are left alone, notes with the same name in different folders are disambiguated, and with "Update links" off the app asks first.
- **Unlinked mentions**: the backlinks panel lists notes that mention the open note's title, and **Link** turns the mention into a `[[link]]`.

## Organizing and seeing

<table>
  <tr>
    <td width="50%"><img src="docs/images/readme/grafo.png" alt="Graph view of a 43-note vault"><br><sub><b>Graph</b> with groups, filters and adjustable forces.</sub></td>
    <td width="50%"><img src="docs/images/readme/calendario.png" alt="Daily note with the calendar beside it"><br><sub><b>Calendar and periodic notes</b>: daily, weekly, monthly, quarterly and yearly, using Obsidian's settings and templates.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/readme/dividir.png" alt="Two notes side by side"><br><sub><b>Split view</b>: each pane has its own tabs; the same note in both is one document.</sub></td>
    <td width="50%"><img src="docs/images/readme/dataview.png" alt="Dataview table of books"><br><sub><b>Dataview</b>: <code>TABLE</code> blocks with <code>FROM</code>, <code>WHERE</code> and <code>SORT</code> become tables in Reading view.</sub></td>
  </tr>
</table>

## Boards and drawings

<table>
  <tr>
    <td width="50%"><img src="docs/images/readme/quadro.png" alt="Board with live note cards"><br><sub><b>Heptabase-style boards</b> (<code>.canvas</code> files): every note becomes a live card, editable in place, with sections, nested boards, mind maps and labels.</sub></td>
    <td width="50%"><img src="docs/images/readme/video/desenho.gif" alt="A flowchart being edited: new box, bound arrow and a new colour"><br><sub><b>Excalidraw drawings</b> (<code>.excalidraw.md</code>): create and edit them in their tab, with shapes, text, images, pencil (a closed stroke fills its area), any colour by its code, bound arrows (elbow arrows already in a drawing reroute when a shape moves), groups, library, lasso, search, minimap and SVG export. Frames already in the file move and resize with their contents. Opening a file never rewrites it. <a href="docs/images/readme/video/desenho.mp4">MP4</a></sub></td>
  </tr>
  <tr>
    <td colspan="2"><img src="docs/images/readme/arte.png" width="100%" alt="The illustration Evening in the hills open in the drawing editor"><br><sub><b>Evening in the hills</b> (<i>Fim de tarde na serra</i>): the landscape from the video, finished, in an <code>.excalidraw.md</code>. Filled areas, opacity, pencil and shapes, with no imported image.</sub></td>
  </tr>
  <tr>
    <td colspan="2"><img src="docs/images/readme/video/arte2.gif" width="100%" alt="Hot air balloons being drawn in the editor, above a sea of clouds"><br><sub><b>Balloons above the clouds</b> (<i>Balões sobre as nuvens</i>): the sky and the sea of clouds come first, sped up; then ellipses nested inside each other become the gores, the pencil pulls the ropes and the garland, and the lasso changes the stroke colour of everything at once. <a href="docs/images/readme/video/arte2.mp4">MP4</a></sub></td>
  </tr>
</table>

## Note history

<table>
  <tr>
    <td width="50%"><img src="docs/images/readme/historico.png" alt="Timeline of a note's versions"></td>
    <td width="50%">

- Versions of every note, stored as diffs (little disk space), with restore and compare.
- **Timeline** with a slider, **named versions** and **erase from history**.
- **Undo that survives** closing the note or the app, with branches.
- **Find what I deleted** and **history of a passage**.
- Changes made by another program become versions too.

</td>
  </tr>
</table>

## Videos and links

<table>
  <tr>
    <td width="50%"><img src="docs/images/readme/cartao-video.png" alt="Video card in a note"></td>
    <td width="50%">

- A YouTube `<iframe>` becomes a **clickable card** that opens in the browser.
- With **remote images** on, the card shows thumbnail, title and channel. Off (the default), nothing leaves your computer.
- `obsidian://open?vault=…&file=…` and `rustidian://` links open the note inside the app.
- Middle-click on a tab closes it, after asking.

</td>
  </tr>
</table>

## Encrypted sync, Android and headless server

```mermaid
flowchart LR
    PC["Rustidian on the PC"] <-- "encrypted notes" --> S["nota-servidor<br/>stores only what it cannot read"]
    A["Android app"] <-- "encrypted notes" --> S
    S --> D["copy on the home server<br/>and backup"]
```

- **End-to-end sync**: `nota-cripto` encrypts on the device; the server (`nota-servidor`) stores only ciphertext. Every device keeps a full copy and works offline. If a note changed on both sides, both versions are kept.
- **Android** (early stage, Dioxus): list, search, autosaving editor with a formatting bar above the keyboard, gallery images, columns, comments and link cards, light and dark theme, formatted reading, trash, and sync with the same engine as the desktop. The passphrase never goes to a file.
- **`nota`, Rustidian without a screen**, for servers and AI agents:

```sh
cargo build --release --locked --no-default-features --bin nota

nota buscar "tag:projeto" --cofre ~/Notas
nota ler "Projeto Aurora" --cofre ~/Notas --json
nota acrescentar Diario/2026-12-27 --texto "Feito." --cofre ~/Notas

# as an MCP server, so an agent can read and write the vault
claude mcp add rustidian -- nota mcp --cofre ~/Notas
```

## Your data is safe

Guarantees that exist in the code and have automated tests.

| Guarantee | How |
| --- | --- |
| A note is never deleted for good | What goes away moves to the vault's `.trash/` (a `rename`, never `rm`), after confirmation |
| Conflicts lose nothing | If a note changed on both sides, the other version is saved as `name (conflito device date).md` |
| The server cannot read notes | End-to-end encryption; the server stores only ciphertext |
| No half-written files | Temporary file in the same folder, `sync_all`, then `rename` over |
| Two tabs never diverge | Opening, going back to or reopening a note that is already open goes to its tab; clean copies get what was saved |
| Header kept intact | Editing a property changes only its lines; if that cannot be done safely, nothing is written |
| Risky notes do not open | Notes that are too large or not UTF-8 are not opened |
| The watcher does not lose notes | A note the scan missed leaves the index only after being checked twice |
| Updates are the ones the owner signed | The app only installs what matches the embedded public key (ed25519 and SHA256SUMS) |

## Honest comparison

| | This fork | [Original](https://github.com/MasihMoafi/rustidian) | Obsidian |
| --- | :---: | :---: | :---: |
| Native, no embedded browser | ✅ | ✅ | — |
| Windows first | ✅ | Linux and macOS | ✅ |
| pt-BR interface and spell checker | ✅ | — | interface only |
| Android app | early stage | — | ✅ |
| Encrypted sync with your own server | ✅ | — | paid, their server |
| Version history and undo that survives | ✅ | — | file recovery |
| Excalidraw drawings | ✅ creates and edits | ✅ edits | plugin |
| Read aloud and dictation | — | ✅ (Linux) | plugin |
| Plugins | — | own native plugins | ✅ community |

## Performance

This fork against [upstream](https://github.com/MasihMoafi/rustidian) (commit `b13bc9d`, only built and executed), on the same runner, 5 interleaved runs, median of each. It is a **CPU measurement on Linux on CI, with no GPU**: it compares the cost of the code, it is not how smooth it feels on your machine.

This fork is **below upstream on every row** of this run. The first backlinks query is 79% below (3.22 vs 15.2 ms) and reading 104 KB of Markdown is 30% below (2.97 vs 4.24 ms). The release binary is 52.9 vs 54.1 MB (−2%). Opening the vault (−4%) and indexing backlinks (−5%) are practically a tie: the difference is smaller than the variation between rounds. Tessellating the 100- and 1000-note explorer is also at the limit of the measurement, which counts whole microseconds (6 vs 7 µs). Opening the vault was measured without the index snapshot, which upstream does not have.

Search has two costs. The first one after opening the vault prepares the lowercase text: matching all 5000 notes (“connected”) it was 38% below. Repeated searches, labelled as such in the charts, were 28% to 88% below (absent term: −53%).

The full table also includes [RustSidian](https://github.com/siddarth1872004/RustSidian) (commit `399a900`, only built and run through its public API, in the same rounds). Against it, this fork opens the vault 32% faster, searches 23% to 89% faster and uses less memory (−19% for the vault, −11% for backlinks). It wins on three rows: reading Markdown (this fork takes 65% longer), the first backlinks query (1.32 vs 3.22 ms) and the binary (20.0 vs 52.9 MB). The Markdown row compares different work: this fork's read already builds all of the editor's decoration, RustSidian's only builds a tree of blocks. On the “你好” search RustSidian 0.6.1 panics in its query parser, so that row has no number. Its editor and explorer have no equivalent measurement.

<p align="center">
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/medicoes/editor-en-claro.svg">
  <img src="docs/images/readme/medicoes/editor-en-escuro.svg" width="100%" alt="Chart of editor CPU time per frame, this fork against upstream">
</picture>
</p>

<p align="center">
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/medicoes/cofre-en-claro.svg">
  <img src="docs/images/readme/medicoes/cofre-en-escuro.svg" width="100%" alt="Chart of opening the vault, searching, indexing links and drawing the explorer, this fork against upstream">
</picture>
</p>

<p align="center">
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/medicoes/memoria-en-claro.svg">
  <img src="docs/images/readme/medicoes/memoria-en-escuro.svg" width="100%" alt="Chart of peak memory and binary size, this fork against upstream">
</picture>
</p>

<details>
<summary>Full measurement table</summary>

<!-- medicoes:inicio -->
| Measurement | This fork | Upstream | Difference | RustSidian | This fork vs RustSidian |
| --- | ---: | ---: | ---: | ---: | ---: |
| Editor, 20 repeated blocks: typing | 486 µs | 860 µs | -43% | - | - |
| Editor, 20 repeated blocks: idle | 30.0 µs | 154 µs | -81% | - | - |
| Editor, 20 repeated blocks: first frame | 22.7 ms | 24.9 ms | -9% | - | - |
| Editor, 200 repeated blocks: typing | 1.33 ms | 4.23 ms | -69% | - | - |
| Editor, 200 repeated blocks: idle | 84.0 µs | 1.30 ms | -94% | - | - |
| Editor, 200 repeated blocks: first frame | 19.4 ms | 31.4 ms | -38% | - | - |
| Editor, 500 repeated blocks: typing | 3.37 ms | 11.2 ms | -70% | - | - |
| Editor, 500 repeated blocks: idle | 190 µs | 3.21 ms | -94% | - | - |
| Editor, 500 repeated blocks: first frame | 43.2 ms | 71.0 ms | -39% | - | - |
| Editor, 20 diverse blocks: typing | 500 µs | 864 µs | -42% | - | - |
| Editor, 20 diverse blocks: idle | 30.0 µs | 152 µs | -80% | - | - |
| Editor, 20 diverse blocks: first frame | 25.0 ms | 27.3 ms | -9% | - | - |
| Editor, 200 diverse blocks: typing | 1.36 ms | 4.24 ms | -68% | - | - |
| Editor, 200 diverse blocks: idle | 87.5 µs | 1.31 ms | -93% | - | - |
| Editor, 200 diverse blocks: first frame | 40.4 ms | 59.5 ms | -32% | - | - |
| Editor, 500 diverse blocks: typing | 3.48 ms | 11.4 ms | -69% | - | - |
| Editor, 500 diverse blocks: idle | 204 µs | 3.33 ms | -94% | - | - |
| Editor, 500 diverse blocks: first frame | 80.1 ms | 117 ms | -32% | - | - |
| Editor, 564 KB note: typing | 30.1 ms | 99.9 ms | -70% | - | - |
| Editor, 564 KB note: idle | 3.06 ms | 32.7 ms | -91% | - | - |
| Editor, 564 KB note: first frame | 376 ms | 592 ms | -37% | - | - |
| Open the 5000-note vault, no index snapshot | 24.9 ms | 26.0 ms | -4% | 36.4 ms | -32% |
| Parse 104 KB of Markdown | 2.97 ms | 4.24 ms | -30% | 1.80 ms | **+65%** |
| First search (“connected”, 5000 notes) | 1.62 ms | 2.61 ms | -38% | 14.2 ms | -89% |
| Repeated search: “note 04999” | 0.32 ms | 0.45 ms | -28% | 0.41 ms | -23% |
| Repeated search: “你好” | 0.10 ms | 0.83 ms | -88% | - | - |
| Repeated search: absent term | 0.10 ms | 0.22 ms | -53% | 0.15 ms | -32% |
| Backlinks, 2000 notes: index | 8.83 ms | 9.31 ms | -5% | 9.00 ms | -2% |
| Backlinks: first query | 3.22 ms | 15.2 ms | -79% | 1.32 ms | **+143%** |
| Explorer, 100 notes: ui | 52.0 µs | 61.0 µs | -15% | - | - |
| Explorer, 100 notes: tessellation | 6.00 µs | 7.00 µs | -14% | - | - |
| Explorer, 1000 notes: ui | 56.0 µs | 90.0 µs | -38% | - | - |
| Explorer, 1000 notes: tessellation | 6.00 µs | 7.00 µs | -14% | - | - |
| Explorer, 5000 notes: ui | 71.0 µs | 236 µs | -70% | - | - |
| Explorer, 5000 notes: tessellation | 6.50 µs | 8.00 µs | -19% | - | - |
| Memory: editor, repeated blocks | 55.1 MB | 66.5 MB | -17% | - | - |
| Memory: editor, diverse blocks | 63.3 MB | 76.7 MB | -17% | - | - |
| Memory: editor, big note | 190 MB | 238 MB | -20% | - | - |
| Memory: 5000-note vault | 12.4 MB | 16.6 MB | -26% | 15.3 MB | -19% |
| Memory: backlinks | 6.18 MB | 7.25 MB | -15% | 6.96 MB | -11% |
| Memory: explorer | 15.6 MB | 21.1 MB | -26% | - | - |
| Release binary (Linux) | 52.9 MB | 54.1 MB | -2% | 20.0 MB | **+164%** |
<!-- medicoes:fim -->

</details>

Source: [run 52548308190](https://github.com/br-bruno-br/rustidian/actions/runs/52548308190) of the [`medicoes.yml`](.github/workflows/medicoes.yml) workflow; data in [`medicoes.json`](docs/images/readme/medicoes/medicoes.json).

### And Obsidian? (external source)

**External source: we did not measure Obsidian**, and these numbers do not compare with the ones above (a compressed installer is not a binary, and memory reported by one user is not our measurement).

| Obsidian (external source) | Value | Where and when |
| --- | ---: | --- |
| Windows installer (`.exe`, universal) | 250 MB | [release 1.16.2 on GitHub](https://github.com/obsidianmd/obsidian-releases/releases/tag/v1.16.2), 2026-12-22 |
| Linux AppImage (x86_64) | 135 MB | same |
| `.deb` package (amd64) | 108 MB | same |
| Android APK | 22 MB | same |
| Idle memory, no plugins (Windows 11, version 1.12.7) | 335 to 340 MB | [one user's report](https://github.com/Automattic/harper/issues/3354), 2026-05-11 |

MB = 1,000,000 bytes. Checked on 2026-12-27.

## Project numbers

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/numeros/numeros-en-claro.svg">
  <img src="docs/images/readme/numeros/numeros-en-escuro.svg" width="100%" alt="Automated tests, lines of Rust, platforms and binary size">
</picture>

Counted by the workflow (`scripts/readme/numeros.py`), not typed: tests are the `#[test]` functions of our own code, without the ones that only render screenshots; lines exclude the third-party copies in `vendor/`.

## Building

This fork has no release of its own yet. A Windows release is coming.

**Windows** (Rust with the MSVC target):

```powershell
cargo build --release --bin rustidian
.\target\release\rustidian.exe
```

**Linux** (x86_64, glibc 2.39 or newer, such as Ubuntu 24.04; X11 or Wayland; dialogs use `zenity`):

```sh
cargo build --release --bin rustidian
./target/release/rustidian "/path/to/vault"
```

Use **Arquivo → Abrir pasta...** (File → Open folder) and pick a copy of your vault.

<details>
<summary>Main shortcuts</summary>

| Shortcut | Does |
| --- | --- |
| Ctrl+P | command palette |
| Ctrl+O | quick switcher |
| Ctrl+N | new note |
| Ctrl+E | toggle reading and editing |
| Ctrl+Shift+F | vault search |
| Ctrl+S | save (the app also autosaves after 600 ms idle) |
| Ctrl+C / Ctrl+X / Ctrl+V in the explorer | copy, cut and paste files |

</details>

<details>
<summary>Measuring slowness</summary>

With `RUSTIDIAN_PERF=<file>`, the app appends one JSON line per action (`abrir_cofre`, `salvar`, `buscar`, `trocar_aba`, `quadro_lento` and others) with the time in ms and the vault size. Without the variable it opens no file and reads no clock.

```powershell
$env:RUSTIDIAN_PERF = "$env:TEMP\rustidian-perf.jsonl"; .\target\release\rustidian.exe
```

</details>

The screenshots, videos and composed screens in this README are generated by screen tests (`egui_kittest`) on GitHub Actions, by the [`prints.yml`](.github/workflows/prints.yml) workflow, with [`scripts/readme/`](scripts/readme). The notes shown are examples.

## Credits and license

- Original: [Rustidian by Masih Moafi](https://github.com/MasihMoafi/rustidian). The name and logo are his.
- The ideas of unlinked mentions, split view and boards come from [RustSidian](https://github.com/siddarth1872004/RustSidian) (MIT); the code is ours.
- Spell checker: [spellbook](https://github.com/helix-editor/spellbook) with the VERO dictionary (LibreOffice).
- Third-party libraries: [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).
- License: [MIT](LICENSE).

Plan and status of each front (in Portuguese): [docs/bruno/PLANO.md](docs/bruno/PLANO.md) and [docs/bruno/PENDENCIAS.md](docs/bruno/PENDENCIAS.md).

Fixes that help everyone go to `upstream/<topic>` branches, to become Pull Requests to the original. See [CONTRIBUTING.md](CONTRIBUTING.md).
