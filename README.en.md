<div align="center">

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

</div>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/readme/hero-claro.png">
  <img src="docs/images/readme/hero-escuro.png" alt="Rustidian with the file explorer, a project note open and the outline on the right">
</picture>

> The interface of this fork is in Brazilian Portuguese, so the screenshots are too.

## What it is

Rustidian keeps notes in plain folders of Markdown files. It needs no account and opens Obsidian vaults directly, with no import: `.md`, `.canvas` and `.excalidraw.md` drawings keep their format. Everything is native Rust, from the interface to the editor, with no embedded browser.

This repository is a fork of [Masih Moafi's Rustidian](https://github.com/MasihMoafi/rustidian), made so its owner can leave Obsidian and use the same editor on Windows, Android and Linux. Independent, not affiliated with Obsidian.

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
    <td width="50%"><img src="docs/images/readme/desenho.png" alt="Excalidraw drawing of an order flow"><br><sub><b>Excalidraw drawings</b> (<code>.excalidraw.md</code>) open in a tab, with zoom and SVG export. Opening a file never rewrites it.</sub></td>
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
- **Android** (early stage, Dioxus): list, search, autosaving editor, formatted reading, trash, and sync with the same engine as the desktop. The passphrase never goes to a file.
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
| Excalidraw drawings | view only | ✅ edits | plugin |
| Read aloud and dictation | — | ✅ (Linux) | plugin |
| Plugins | — | own native plugins | ✅ community |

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

The screenshots in this README are produced by the screen tests (`egui_kittest`) on GitHub Actions, through the [`prints.yml`](.github/workflows/prints.yml) workflow. The notes shown are examples.

## Credits and license

- Original: [Rustidian by Masih Moafi](https://github.com/MasihMoafi/rustidian). The name and logo are his.
- The ideas of unlinked mentions, split view and boards come from [RustSidian](https://github.com/siddarth1872004/RustSidian) (MIT); the code is ours.
- Spell checker: [spellbook](https://github.com/helix-editor/spellbook) with the VERO dictionary (LibreOffice).
- Third-party libraries: [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).
- License: [MIT](LICENSE).

Plan and status of each front (in Portuguese): [docs/bruno/PLANO.md](docs/bruno/PLANO.md) and [docs/bruno/PENDENCIAS.md](docs/bruno/PENDENCIAS.md).

Fixes that help everyone go to `upstream/<topic>` branches, to become Pull Requests to the original. See [CONTRIBUTING.md](CONTRIBUTING.md).
