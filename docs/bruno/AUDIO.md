# Áudio nas notas: gravar, tocar, transcrever e resumir

Pedido do dono em 10/12/2026, com o print do app de notas da Honor ("AI Minutes"). Este arquivo é o
estado da frente: cada fatia tem dono, critério de pronto e situação.

## Decisões do dono (10/12)

1. Nos **dois**: PC (egui) e Android (Dioxus, `android/`).
2. **Ok para mexer em `android/`** para este recurso.
3. Transcrição e resumo são **opção de configuração**: "no aparelho" ou "serviço da internet". O
   padrão é **desligado**; nada sai do aparelho sem o usuário ligar.

## O que o reconhecimento achou (10/12)

- **PC:** não há nada de áudio. Um `![[x.mp3]]` nem entra no índice (`vault.rs:495`, só texto e
  imagem). Embeds de imagem: reconhecidos em `assets.rs:71` (`embedded_images`), desenhados no
  editor em `editor_ui.rs:888` (`LiveImage`, ramo de nota em `:3500` como precedente de widget que
  não é imagem) e na prévia em `preview.rs:655` (`show_image`). Anexos vão para a raiz do cofre,
  sem sobrescrever (`vault.rs:1082`, `import_attachment`, só imagem). `is_image` é usado em 10
  lugares: criar `is_audio` à parte, não relaxar `is_image`. Configurações em
  `settings_ui.rs` (`EditorPreferences`, `toggle`). Já temos `keyring 4.2`, `ureq 3`, `serde_json`.
- **Android:** Dioxus 0.7.10 sobre WebView (wry 0.53.5). A WebView grava sozinha
  (`getUserMedia` + `MediaRecorder`, webm/opus). O wry já trata o pedido de microfone
  (`RustWebChromeClient.kt:94-119`): pede `RECORD_AUDIO` em tempo de execução, mas o manifesto
  gerado pelo `dx` só declara INTERNET; declarar `microphone` no `Dioxus.toml`. Bytes do JS para
  o Rust por `dioxus.send` (em pedaços). Leitura: Markdown → HTML com lista fixa de tags
  (`markdown.rs` ~645-680, sem `<audio>`); imagens só como `data:` (limite de 12 MiB por página),
  então o áudio precisa de um `use_asset_handler` com resposta Range (206). O `Cofre` do app só
  grava texto (`cofre.rs:148`): falta um método binário que passe pelo portão e agende o sync. O
  campo de edição não é controlado (`nota.rs:248`): o embed entra pelo JS no cursor.
- **Sync:** não filtra extensão (áudio sincroniza), mas **recusa arquivo acima de 50 MiB**
  (`nota-cripto/src/lib.rs:29`) e não aceita `:` no nome. Opus a 24 kbps dá ~11 MB por hora; MP3
  ou WAV passam do limite em menos de 1 h. **Formato: Opus** (`.webm` no celular, `.ogg` no PC).
  O Obsidian toca os dois.
- **Bibliotecas (conferidas com `cargo info` em 10/12):** `cpal 0.18.2` (Apache-2.0, captura e
  saída, WASAPI), `symphonia 0.6.1` (MPL-2.0; lê WebM/MKV e Ogg; **NÃO decodifica Opus** na versão
  publicada), `rodio 0.23` (MIT/Apache, opcional), Opus em Rust puro: `ruopus 0.1.2` (MIT, codifica
  e decodifica Ogg Opus; jul/2026), `rusty-opus 1.2.1` (BSD-3, codificador e decodificador),
  `opus-rs 0.1.42` (BSD-3). Todos os Opus em Rust são novos: **validar em protótipo**. O plano B é
  `opus 0.4` (libopus, exige CMake e C).
- **Transcrição e resumo:** a OpenAI tira `whisper-1` e `gpt-4o-*-transcribe` em 26/02/2027; o
  substituto é `gpt-transcribe` (25 MB por arquivo). O nome do modelo fica configurável. O Claude
  não ouve áudio: o resumo sai do texto transcrito. "Quem fala" precisa de um serviço com
  diarização (ex.: AssemblyAI); sem ele, o resumo sai sem nomes. Transcrição local: whisper.cpp
  (`whisper-rs`, compila C++ com CMake; modelo `small` ~466 MB, baixado sob demanda).

## Fatias

| # | Fatia | Onde | Depende de | Situação |
|---|---|---|---|---|
| A0 | Protótipo descartável (fora do repo): decodificar `.webm` e `.ogg` Opus, codificar Ogg Opus 24 kbps mono, capturar 10 s e tocar, tudo em Rust puro no Windows com o 1.95. Escolher as crates. | `C:\dev\_trabalho\audio-prova` | — | pausado em 10/12 (protótipo em andamento) |
| A1 | Android: **tocar**. `![[x.webm/ogg/m4a/mp3/wav/flac/3gp]]` vira `<audio controls>` servido por um asset handler `cofre-audio` (Range 206, preso ao cofre, só extensões de áudio). | `android/` | — | pausado em 10/12 (branch `audio-a1`, falta corrigir o modo mobile) |
| A2 | Android: **gravar**. Permissão `microphone`; botão Gravar na nota; tela com cronômetro e Parar; JS `MediaRecorder` webm/opus 24 kbps em pedaços de 1 s; Rust grava em `.gravando-*.tmp` pelo portão do Cofre; ao parar, renomeia para `Gravação AAAA-MM-DD HHhMM.webm` e insere `![[...]]` no cursor. Ao ficar oculto, para e salva. | `android/` | A1 | pendente |
| P1 | PC: **tocar**. `is_audio`; índice de anexos de áudio; player (tocar/pausar, posição, tempo) no editor e na prévia; thread de áudio com `mpsc` + `request_repaint`. Saída de áudio atrás de um trait, para testar sem dispositivo. | `src/` | A0 | pendente |
| P2 | PC: **gravar**. Comando "Gravar áudio" na paleta e botão no cabeçalho do editor; `cpal` → 48 kHz mono → Opus → `.gravando.tmp` → `Gravação AAAA-MM-DD HHhMM.ogg` (sem sobrescrever) → embed no cursor; indicador com cronômetro e Parar; aviso perto de 45 MiB. | `src/` | A0, P1 | pendente |
| T1 | **Transcrever pela internet** (PC e Android). Configurações "Transcrição e resumo": Desligado (padrão) / No aparelho / Internet; endereço, modelo (`gpt-transcribe`), idioma; chave no chaveiro (nunca no cofre). Comando "Transcrever gravação": texto num callout `> [!note]- Transcrição` logo abaixo do embed. Aviso na primeira vez: o áudio sai do aparelho. | ambos | A2, P2 | pendente |
| T2 | **Resumo e quem fala** (internet): API do Claude (modelo configurável) gera a ata num callout "Resumo"; quem fala só com serviço de diarização escolhido pelo dono. | ambos | T1 | pendente |
| T3 | **Transcrever no aparelho** no PC: `whisper-rs` (exceção de C++/CMake, pedir ok), modelo baixado para a pasta de dados do app. Android local fica para depois (JNI exige tirar o `forbid(unsafe_code)`). | `src/` | T1 | pendente |

Ordem: A0 e A1 em paralelo; depois A2 e P1; depois P2; depois T1, T2 e T3.

## Regras que valem em todas as fatias

- Rust e egui no PC, Dioxus no Android. Nenhum toolkit novo. Toda crate nova com licença conferida
  e registrada em `THIRD_PARTY_NOTICES.txt` (MPL-2.0 do `symphonia`: registrar e manter o texto).
- Os `.md` não mudam de formato: o embed é o `![[arquivo]]` padrão do Obsidian; transcrição e
  resumo são callouts comuns.
- Texto novo de interface do PC passa por `src/i18n.rs`, em pt-BR. Atalho novo só se estiver livre.
- Testes de interface só com `egui_kittest`, sem janela. Nunca abrir o app na tela do dono.
- Nome de arquivo sem `:` (o sync recusa). Nunca sobrescrever um arquivo existente.
- Chave de API só no chaveiro do sistema; nunca em arquivo do cofre, log, sync ou JavaScript.
- Nada sai do aparelho sem a opção ligada pelo usuário.
