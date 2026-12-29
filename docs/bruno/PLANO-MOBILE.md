# Plano: app Android completo como o de Windows (28/12/2026)

Levantamento feito com /orquestra: três exploradores em paralelo, só leitura. Conferi por amostra os pontos centrais:
- `android/` não mudou desde a branch r7b3-sync;
- o exemplo de porta errado é o 8443;
- o desktop sincroniza a cada 60 s;
- não há CI de Android na main.

## Onde estamos

**O app.** O app Android é `android/`, em Dioxus 0.7 (WebView), com pacote `dev.rustidian.app` e cerca de 8,6 mil linhas. Ele tem um workspace próprio, fora do workspace principal.

**O que o app já faz:**
- lista de pastas e notas, criar nota e pasta;
- busca por nome e conteúdo, sem índice;
- editor de texto puro com salvamento automático;
- leitura Markdown segura: tabelas, tarefas, `[[links]]`, imagens;
- lixeira, mas sem restaurar;
- tema claro e escuro;
- sincronização cifrada ponta a ponta com o nota-servidor.

**Conexão ao cofre:**
- **Como conecta:** o desenho é o mesmo do desktop. O usuário informa endereço, nome, token e frase; o app baixa `cofre.chave` e abre K com a frase.
- **O APK de 20/11 que está no celular:**
  - Não tem as proteções de formato de 02/12.
  - Hoje não há risco, porque `VERSAO_BLOB` ainda é 1. Mesmo assim, convém recompilar antes de usar para valer; não precisa mudar código.
  - **A primeira conexão no aparelho de verdade ainda não foi feita.**
- **O que falta comparado ao Windows:**
  - ciclo periódico de 60 s com o app aberto;
  - sincronizar em segundo plano;
  - frase guardada: hoje ela é pedida a cada abertura;
  - token protegido: hoje fica em JSON 0600, sem Keystore, e é preciso conferir `allowBackup`.
- **Pendências do código:**
  - A39 (textos de versão nova);
  - A38 (`puxar` avança o cursor mesmo descartando itens, vale para todos os aparelhos);
  - o exemplo de porta é 8443, mas a real é 8765.

**Duplicação de código.** O Android reescreveu busca, Markdown e cofre em `android/src/logica/` e não usa a biblioteca `rustidian`. Por isso, backlinks, renomear atualizando links, tags, propriedades, nota diária, modelos e dataview, que já existem como lógica pura no app de Windows, não chegam ao celular.

**APK.** Só sai localmente, pelo `android/construir.sh`; o primeiro build levou cerca de 45 min. É assinado com a chave de debug e não há keystore de release. O `android.yml` (fmt, test, check) está só na branch `audio-a1`.

## Decisões do dono (antes de executar)

1. **Arquitetura (recomendo reaproveitar).** O app Android passa a depender da biblioteca `rustidian` com `default-features = false`. É a mesma lógica do Windows, sem egui, e cada recurso novo do desktop fica perto de chegar ao celular.
   - Custo: fazer a biblioteca compilar para Android. O `trash` não tem Android, então vai atrás de um `cfg`, e no celular a lixeira é `.trash/`.
   - A outra opção é continuar duplicando, o que dobra o trabalho a cada recurso.
2. **Frase do cofre (recomendo guardar).** Guardar a chave K no Keystore do Android, com desbloqueio por digital opcional, como o keyring do Windows. Sem isso, não há sincronização em segundo plano.
3. **APK na nuvem (recomendo).** Um workflow do GitHub gera o APK a cada push que mexe em `android/`, `crates/` ou na biblioteca, sem pesar o PC.
   - A chave de release fica num segredo do GitHub, criado pelo dono no terminal dele; eu nunca vejo a chave.
   - Enquanto não houver chave de release, sai com a chave de debug.
4. **Áudio continua pausado.** A `audio-a1`, que toca áudio na Leitura, só entra com o ok do dono.

## Fatias

Cada fatia compila e é testada sozinha. Uma worktree por fatia, CI verde antes de juntar, verificador independente, e o orquestrador olha as capturas.

### M0 · Base e conexão de verdade (primeiro)
- **CI:** `android.yml` na main (fmt, clippy, test, `check --features mobile`), mais um job que gera o APK e publica o artefato.
- **`allowBackup=false`:** ou excluir `files/sync` do backup.
- **Porta:** o exemplo passa a ser 8765, na tela e nos docs `R7B3-TESTE.md` e `FILA-ANDROID-SYNC.md`.
- **A39:** "Atualize o app" quando o estado ou `cofre.chave` forem de versão mais nova.
- **Ciclo periódico:** 60 s enquanto o app estiver visível, igual ao desktop.
- **Pronto quando:** APK novo baixável do CI. **O dono instala, conecta e passa o roteiro `R7B3-TESTE.md`, itens 4–13.**

### M1 · Sincronização como no Windows
- **A38** em `nota-sync`, com teste e valendo para todos os aparelhos.
- **K no Keystore** (JNI), com "Lembrar neste aparelho" e digital opcional. A frase deixa de ser pedida a cada abertura.
- **Segundo plano:** sincronizar com o WorkManager a cada ~15 min e ao salvar, mesmo com o app fechado.
- **Conflitos:** tela de conflitos com "ficar com esta" ou "juntar" (já existe a lista).

### M2 · Mesma lógica do Windows (se a decisão 1 for reaproveitar)
- **Biblioteca no Android:** compila para `aarch64-linux-android`, com `cfg` na lixeira do sistema e o vigia de arquivos testado.
- **Substituições:** trocar `logica/busca.rs` e o cofre próprio por `rustidian::{vault, search, metadata, operations}`, mantendo os testes do Android passando.
- **Leitura:** passa a usar o mesmo analisador do desktop, convertido para HTML como na exportação (`export.rs`).

### M3 · O essencial do dia a dia (★ do inventário)
- **Notas e links:** backlinks e menções; completar `[[link]]` no editor; renomear e mover atualizando links.
- **Lixeira:** restaurar.
- **Datas e modelos:** nota diária e periódicas, modelos.
- **Metadados:** tags e busca `tag:`; propriedades YAML editáveis.
- **Navegação:** sumário com rolagem até `#título`; favoritos e recentes.
- **Edição no toque:** barra de formatação tocável acima do teclado; checkboxes; toque longo no lugar do botão direito.
- **Aparência:** as 8 paletas.
- **Arquivos:** anexos na lista, não só `.md`.

### M4 · Leitura rica
Callouts, embeds de nota, realce de código, fórmulas e Mermaid. Biblioteca JS só com a licença conferida e registrada no THIRD_PARTY_NOTICES. Dataview e query.

### M5 · Recursos avançados (ver primeiro, editar depois)
- **Histórico de versões:** `nota-historico` (zstd e redb), com diff e restaurar.
- **Quadro:** `.canvas` só para ver, com zoom e pan pelo toque.
- **Desenho:** Excalidraw só para ver, pelo SVG que a biblioteca já gera.
- **Grafo local** da nota aberta.

### M6 · Cofre acessível a outros apps
Escolher a pasta do cofre pelo seletor do Android (SAF), para o Obsidian ou outro app ver os mesmos `.md`. Hoje o cofre fica em `Android/data`, invisível no Android 11+, e desinstalar o app apaga o cofre.

## Regras (de sempre)
- **Tecnologia:** Rust; Dioxus no Android, egui no desktop. Nenhuma dependência nova sem licença registrada.
- **Compatibilidade:** o cofre continua compatível com o Obsidian; os `.md` não mudam.
- **Textos:** pt-BR.
- **Sala limpa:** nada do original.
- **Nada local pesado:** build e testes no CI.
- **Celular:** nada é instalado no celular do dono por mim. Ele instala e conecta; a frase e o token nunca passam pela conversa.
- **Servidor:** nada muda no nota-servidor do HP sem ok do dono.
