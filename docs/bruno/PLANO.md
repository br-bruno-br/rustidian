# Plano do fork (br-bruno-br/rustidian)

Objetivo do dono (15/11/2026): largar o Obsidian e usar um editor de notas em Rust no **Windows** (este PC), no **Android** e no **Linux**. As notas ficam sincronizadas entre os três, com o **re-servidor** (notebook HP com Ubuntu, sempre ligado, na Tailscale) como ponto de encontro. Se o re-servidor cair, ninguém perde acesso: cada aparelho guarda a cópia completa. Além disso, um **backup criptografado no Google Drive**.

Este repositório é **público**. Aqui entra só código e documentação. Nunca nota, chave, token ou senha.

## Princípios

1. **Nota nunca se perde.** Na dúvida, a sincronização guarda as duas versões. Nada apaga de vez: o que some vai para a lixeira do cofre.
2. **O servidor não lê as notas.** Ele guarda só conteúdo cifrado (criptografia de ponta a ponta). O Google só recebe o backup cifrado.
3. **Funciona sem rede.** Cada aparelho edita a sua cópia e acerta quando a rede volta.
4. **Arquivos comuns.** O cofre continua sendo uma pasta de Markdown. Isso permite voltar ao Obsidian a qualquer hora.
5. **Fatias pequenas, cada uma testável sozinha.** Um commit por peça, e o gate passa antes de juntar.

## Arquitetura

```
 Windows (app egui) ──┐                      ┌── backup diário (rustic, cifrado) ──► Google Drive
 Android (app)  ──────┼── HTTPS na Tailscale ─► re-servidor: nota-servidor (só cifrado)
 Linux (app egui) ────┘      (token por aparelho)
        └── todos usam o mesmo miolo: crates/nota-cripto + crates/nota-sync
```

### Crates novas
- `crates/nota-cripto`: chave do cofre e cifra de arquivo e nome. Sem rede e sem disco além do que receber.
- `crates/nota-sync`: protocolo, estado local, varredura do cofre, cliente HTTP, resolução de conflito. Testável com servidor em memória.
- `crates/nota-servidor`: binário axum que roda no re-servidor. Guarda blobs cifrados e o índice em SQLite.
- O app (raiz) continua sendo o pacote `rustidian` e ganha a integração do cliente de sync.

### Criptografia (`nota-cripto`)
- **Chave do cofre K:** 32 bytes aleatórios, criada uma vez.
- **Arquivo `cofre.chave`:** guarda K embrulhada por uma chave derivada da frase-senha. A derivação é Argon2id (m = 64 MiB, t = 3, p = 1, sal de 16 bytes), e o embrulho é XChaCha20-Poly1305. O arquivo fica no estado do app (fora do cofre) e no servidor, porque cifrado ele não serve a quem não tem a frase. Cada aparelho digita a frase uma vez e guarda K no cofre do sistema (Windows: DPAPI/Credential Manager; Android: Keystore). A frase-senha fica no gerenciador de senhas do dono, e só lá.
- **Subchaves por HKDF-SHA256:** `k_conteudo` e `k_nome`.
- **Id de arquivo:** HMAC-SHA256(k_nome, caminho normalizado: `/`, NFC, sem `./`) em hex. Determinístico, então os aparelhos concordam sem conversar.
- **Blob:** versão(1) ‖ nonce(24) ‖ XChaCha20-Poly1305(k_conteudo, AAD = id ‖ versão do formato, texto = caminho_len(u32) ‖ caminho ‖ conteúdo). O servidor vê só o id e o tamanho.
- **Teste obrigatório:** byte trocado, AAD trocado, frase errada e K errada falham, e o round-trip funciona com 0 bytes, 1 byte e 10 MB.

#### Desvios da R3
- **`id_de` devolve `Result<IdArquivo, Erro>`**, não `IdArquivo`: o caminho passa por `normalizar`, que recusa `..`, absoluto e vazio, e não dá para esconder isso num retorno sem erro.
- **Formato do `cofre.chave` v1** (o PLANO só dizia "versionado"): `versão(1) ‖ m_kib(u32 LE) ‖ t(u32 LE) ‖ p(u32 LE) ‖ sal(16) ‖ nonce(24) ‖ cifra de K + tag(16)`, 101 bytes. O cabeçalho (29 bytes) entra como AAD, então trocar um parâmetro invalida o arquivo. Ao ler, a crate recusa parâmetros acima de 1 GiB de memória, t > 64 ou p > 64 (`Adulterado`), para um arquivo adulterado não forçar alocação enorme.
- **Frase em NFC** antes do Argon2id, para teclados e sistemas que normalizam Unicode de jeitos diferentes abrirem o mesmo cofre.
- **API a mais:** `ChaveCofre::de_bytes(&[u8])` e `ChaveCofre::bytes() -> Zeroizing<[u8; 32]>`, para guardar K no cofre do sistema (Credential Manager, Keystore) sem passar pela frase. Tamanho diferente de 32 vira `Erro::Adulterado` (não criei variante nova). Também é público `TAMANHO_MAXIMO` (50 MiB).
- **Limite de 50 MiB vale para o conteúdo.** O blob fica até ~100 bytes maior (versão, nonce, tag, caminho): o servidor e o `nota-sync` devem aceitar essa folga ao aplicar o limite de blob. `decifrar` recusa blob acima de conteúdo máximo + 4 KiB de caminho + sobrecarga (`TamanhoExcedido`) antes de alocar.
- **Caminho:** máximo de 4096 bytes, sem NUL, sem letra de unidade (`C:`); barras repetidas e `.` somem. A crate **não** dobra maiúsculas/minúsculas: dois arquivos que só diferem na caixa têm ids diferentes (conflito no Windows é problema do `nota-sync`).
- **Frase errada e `cofre.chave` adulterado:** autenticação falhou com os parâmetros intactos é `FraseErrada`; tamanho errado, parâmetros fora do limite e sal/nonce trocados chegam como `FraseErrada` ou `Adulterado` (sem como distinguir de frase errada quando só a cifra mudou). Versão desconhecida é `FormatoDesconhecido`.
- **Vetor fixo conferido por implementação independente** (HKDF, HMAC e XChaCha20-Poly1305 refeitos em Python com HChaCha20 próprio): id e blob batem byte a byte. O vetor do `cofre.chave` (Argon2id) não foi conferido fora do Rust.

### Protocolo de sync (`nota-sync` ↔ `nota-servidor`)
- **Servidor:** tabela `itens(id PK, versao INTEGER, hash_blob TEXT, apagado INTEGER, seq INTEGER)`, blobs em `blobs/<sha256>` e um contador global `seq`. Só escuta no IP da Tailscale (100.x). Autenticação por `Authorization: Bearer <token do aparelho>`, com o servidor guardando só o SHA-256 dos tokens. Limite de tamanho por blob de 50 MB.
- **Rotas:** `GET /v1/mudancas?desde=<seq>`, `GET /v1/blob/<hash>`, `PUT /v1/blob` (corpo = blob; responde o hash) e `POST /v1/item/<id> {versao_base, hash_blob, apagado}`. A última responde 200 com a nova versão se `versao_base` for a atual, e **409** se não for.
- **Cliente:** banco local (redb) com uma linha por caminho: `id, versao_sinc, hash_texto_sinc (BLAKE3)`. Um ciclo:
  1. varre o cofre e acha as mudanças locais (`hash != hash_texto_sinc`);
  2. puxa as mudanças remotas desde o último `seq`;
  3. junta os dois lados:
     - mudou só do lado remoto: escreve o arquivo (escrita atômica; se o arquivo mudou no meio, vira conflito);
     - mudou só do lado local: envia;
     - **mudou nos dois lados:** a versão remota vira o arquivo principal, e a local é salva como `nome (conflito <aparelho> <AAAA-MM-DD HHmm>).md`. Nada se perde.
  - **Apagar:** vira lápide no servidor. No aparelho, o arquivo vai para a lixeira do cofre (`.trash/`), nunca para o `rm`.
- **Ignorados:** `.trash/`, `.rustidian/`, `.obsidian/workspace*`, arquivos temporários do editor.
- **Teste de propriedade obrigatório:** 3 aparelhos simulados com edições, criações, apagamentos e renomeações aleatórias, e quedas de rede injetadas no meio do envio. Ao fim, todos convergem e todo conteúdo que existiu aparece num arquivo ou na lixeira.

#### Desvios da R4
- **Cursor e caixa de entrada (buraco do desenho original).** Se o `seq` avançasse ao puxar e a mudança remota depois fosse adiada (arquivo mudou no meio, 409, queda), ela nunca mais voltaria. Agora o pull só grava o que o servidor disse numa tabela `remoto` (a caixa de entrada) e avança o cursor; a mudança está "pendente" enquanto `remoto.versao > base.versao`, e o motor decide sobre as pendentes a cada ciclo. Uma lápide de arquivo que o aparelho nunca viu também entra na base (`hash: None`) para o `versao_base` de uma criação posterior estar certo.
- **Corrida entre a varredura e a escrita.** O motor decide com o que viu na varredura; o executor confere de novo na hora do efeito. `Baixar`: se o arquivo não tem mais o hash da varredura, o que está lá é copiado para `nome (conflito ...)` antes de sobrescrever. `ApagarLocal`: só move para `.trash/` se o hash ainda for o da varredura; senão deixa o arquivo (a edição vence a lápide no ciclo seguinte). `Enviar`: relê o arquivo no envio e grava na base o hash do que foi de fato enviado. **Risco que sobra:** a janela entre conferir e o `rename` (microssegundos); no R5 o app deve segurar o salvar do editor durante o `ciclo`, ou salvar também de forma atômica.
- **409 traz o estado atual** (`versao_atual`, `hash_blob`, `apagado`). Serve para reconhecer a própria publicação cuja resposta se perdeu (mesmo `hash_blob`: conta como feita, sem duplicar) e para o cliente aprender a versão sem outra chamada. Por isso `Remoto::publicar` devolve `Result<Result<u64, Conflito409>, ErroRemoto>` (falha de transporte por fora, conflito de protocolo por dentro).
- **Motor puro com contexto.** O nome do aparelho e o carimbo `AAAA-MM-DD HHmm` viajam dentro de `EstadoBase`, para `reconciliar(local, base, remoto)` continuar sem relógio. O executor decifra o blob remoto **antes** de chamar o motor (o motor precisa do hash do texto para saber se "criado igual nos dois lados"). Ação a mais além das cinco do plano: `BaixarComo{id, nome}`, para um item remoto cujo caminho só difere na caixa de um arquivo daqui; o conteúdo vai para `nome (conflito ...)` e o id fica na base sem conteúdo.
- **Diário.** O plano inteiro vai para o diário (redb) antes do primeiro efeito; cada intenção termina na mesma transação que atualiza a base. `Enviar` tem duas fases (`Inicio`, `Enviado{hash_blob, hash_texto}`), gravadas antes de subir o blob e antes de publicar; repetir a publicação depois de uma queda cai no 409 com o mesmo hash e vira sucesso. Erro de disco numa intenção a encerra com registro (não trava o resto); erro de rede a mantém para o próximo ciclo.
- **Caminhos mais rígidos que `normalizar`.** Além do que a `nota-cripto` recusa, o sync recusa e registra (nunca escreve, nunca apaga) nomes que o Windows não aceita: `: * ? " < > | \`, controle, reservados (`CON`, `NUL`, `COM1`...), terminando em `.` ou espaço, e qualquer coisa em `.trash/`, `.rustidian/`, `.git/` ou `.obsidian/workspace*`. `.git/` é ignorada também (não estava na lista). Nome NFD em disco é achado por comparação em NFC antes de escrever (não cria um segundo arquivo ao lado).
- **Guarda contra exclusão em massa.** 20 ou mais lápides e metade ou mais dos arquivos sincronizados de uma vez (cofre vazio ou desmontado) dá `ErroSync::ExclusaoEmMassa` e nada é enviado, até `permitir_exclusao_em_massa(true)`.
- **Caixa (maiúsculas/minúsculas).** Entre dois caminhos que só diferem na caixa, o segundo (ordem de bytes) vira conflito com nome novo. Entre sistemas de arquivos diferentes isso não converge para o mesmo conjunto de nomes (um aparelho sensível à caixa terá os dois; um insensível terá uma cópia com nome de conflito), mas nada se perde. O teste de propriedade não usa nomes que só diferem na caixa; esse caso tem testes próprios no motor e no executor.
- **Servidor.** `PUT /v1/blob` aceita o cabeçalho `X-Hash-Sha256` e responde 400 se não bater (sem o cabeçalho, só devolve o hash calculado). `GET /v1/mudancas` é paginada (1000 itens; `{itens, seq, mais}`). Os tokens são relidos a cada pedido (token novo vale com o servidor no ar). `dados/config.json` pode trazer `escutar`. Blobs nunca são apagados (sem coleta de lixo; o R6 decide).
- **Cliente HTTP: `ureq` 3 sem TLS, trait `Remoto` síncrona.** O app roda o ciclo numa thread e o Android não precisa de runtime async; sem OpenSSL nem rustls. Só `http://`, sem redirecionamento, sem proxy do ambiente, tempos de 10 s (conectar) e 120 s (total). O tráfego já anda dentro da Tailscale (WireGuard) e o conteúdo é cifrado ponta a ponta; o token é o único segredo em claro no fio. Se um dia o servidor sair da Tailscale, falta TLS (reavaliar).
- **Lixeira do cofre.** `.trash/<pasta>/<nome> AAAA-MM-DD HHmmss.<ext>`. Hoje o app apaga pela lixeira do sistema (`trash`); o R5 tem de mandar o "apagar" do app para `.trash/` do cofre, senão uma exclusão feita no app não deixa cópia no cofre.

#### Desvios da R5
- **O salvar do editor e o ciclo se revezam num portão (`SaveGate`), e o ciclo o solta durante cada chamada ao servidor.** O `Sincronizador::ciclo` mistura disco e rede, e uma chamada pode levar até 120 s. Segurar o mutex o ciclo inteiro congelaria o Ctrl+S com o servidor fora do ar. O `Remoto` do app é embrulhado em `Gated<R>`: antes de cada chamada ele solta o portão e, na volta, toma de novo. Assim o portão fica preso só nos trechos de disco entre duas chamadas (varredura, conferir o hash, escrever, mover para `.trash/`), que é exatamente a janela entre "conferir e `rename`" dos desvios da R4. Custo: a varredura (só leitura, milissegundos) também roda sob o portão. O autosave (`PendingSave::write`), o Ctrl+S de nota nova (`Vault::save`) e o apagar para `.trash/` tomam o portão global (`sync::gate::global()`). Renomear e mover não tomam (uma nota que some no meio da varredura vira "sumiu antes de enviar" e nada se perde). Teste de concorrência: preso num efeito de disco, o salvar espera; preso numa chamada ao servidor, o salvar passa.
- **`cofre.chave` no servidor:** `GET /v1/chave` (404 se não há) e `PUT /v1/chave` (200 se gravou, 409 se já existe, 400 vazio, 413 acima de 4 KiB). A gravação é atômica (temporário + `hard_link`, que falha se o nome existe), então dois primeiros aparelhos ao mesmo tempo não se sobrepõem: o que perde baixa a chave do vencedor e abre com a mesma frase. `Remoto` ganhou `baixar_chave()` e `enviar_chave()` (`EnvioChave::{Gravada, JaExiste}`).
- **Frase mínima de 8 caracteres só para criar a chave** (primeiro aparelho). Para entrar num cofre que já existe basta a frase certa. A frase nunca é guardada nem registrada.
- **Guarda de segredos pela crate `keyring` 4.2 com a feature `v1`** (a mais enxuta que existe: no Windows entra só o `windows-native-keyring-store`, o Credential Manager). No Linux a `v1` traz o Secret Service via `zbus`; o crate recomenda `keyring-core` + a loja certa para quem quer controlar isso, e fica como alternativa se o peso do `zbus` incomodar. K e o token entram como bytes (`set_secret`), com a conta `<8 bytes do SHA-256 da pasta do cofre>:key|token`. Atrás da trait `SecretStore` (`KeyringStore`, `MemoryStore` para os testes). Nenhum teste grava no Credential Manager real. Em `<estado>/rustidian/sync/<hash>.json` fica só endereço, nome do aparelho, `connected` e `enabled`; o banco do `nota-sync` fica ao lado (`.redb`).
- **Disconnect** apaga K e o token do keyring, apaga o banco de estado do sync (é só cache do que já foi sincronizado; as notas não estão nele) e marca `connected = false`. Conectar de novo começa com estado limpo, o que evita um cursor de outro servidor. Notas, servidor e a lixeira ficam como estão.
- **Recarregar depois do ciclo:** a thread compara uma impressão digital barata do cofre (nomes, tamanhos e datas, sem ler conteúdo) antes e depois do ciclo. Se mudou, o app marca `refresh_required`, o mesmo caminho de uma edição externa: reindexa em segundo plano e recarrega só as abas **sem texto não salvo**. Ciclo ocioso não reindexa nada.
- **Estado na barra:** `Syncing…`, `Sync error`, `Offline`, `N conflicts`, `Synced HH:MM`, nessa ordem de prioridade; o clique abre a janela "Sync" com a lista de conflitos (clicáveis), os recusados da varredura, a mensagem do erro e, se o ciclo parou na guarda de exclusão em massa, o botão "Allow this deletion once" (vale para um ciclo; depois a guarda volta).
- **Apagar com sync ligado:** `Vault::trash_entry_in_vault` move para `.trash/` no formato do `mover_para_lixeira`, arquivo por arquivo (pasta inteira: cada arquivo vai com o mesmo carimbo e as pastas vazias saem). Com sync desligado, `trash_entry` (lixeira do sistema) continua igual.
- **`file://` no Windows:** `paths::file_uri` tira o prefixo `\?\` e produz `file:///C:/...` (UNC vira `file://servidor/...`). O teste só de Linux ganhou um par para Windows.
- **Disparos do ciclo:** a cada 60 s, 5 s depois do último salvar (debounce, no máximo 30 s depois do primeiro de uma sequência) e no botão. Apagar pelo app também dispara. Sem rede o estado vira `Offline`, nada trava e o próximo ciclo tenta de novo.

### Backup
- No re-servidor, o **rustic** (Rust, compatível com restic) guarda todo dia a pasta de dados do `nota-servidor` no Google Drive. Ele grava por meio do **rclone** (backend `rclone:gdrive:...`), decisão do dono em 15/11: o rclone faz o login no Google sem precisar de um cliente OAuth próprio. É a única peça fora do Rust, e só faz o transporte, porque a cifra é do rustic. Essa pasta já está cifrada, e o rustic cifra de novo.
- Retenção: 7 diários, 4 semanais e 12 mensais.
- `rustic check` toda semana e teste de restauração todo mês, num diretório descartável.
- Para restaurar: rustic restore, depois o `nota-servidor`, depois o cliente com a frase-senha.
- **Duas senhas** ficam no gerenciador de senhas do dono: a do rustic e a do cofre.

## Fatias

| # | Fatia | Pronto quando |
|---|---|---|
| R0 | Base: gate local no Windows e este plano | `cargo fmt --check`, `clippy -D warnings` e `cargo test` rodam (o que for Linux-only fica marcado) |
| R1 | Correções da revisão de segurança (15/11): imagem remota desligada por padrão (opção para ligar); aba do agente atrás da feature `agente` (desligada); `.rustidian/agent-context.md` fora do cofre; histórico de recuperação com padrão de 1 dia e chave para desligar | testes novos e nenhuma requisição de rede ao abrir uma nota com `![](http://…)` |
| R2 | Windows: seletor de arquivo com `rfd`, tema do sistema, fontes do sistema, instância única, terminal (ConPTY ou desligado) e `cfg` nos trechos Linux | `cargo test` no Windows verde, o app abre o demo-vault, edita e salva (captura conferida) |
| R3 | `nota-cripto` | testes do formato, adulteração, frase errada, vetores fixos |
| R4 | `nota-sync` + `nota-servidor` (em memória e em disco) | teste de propriedade com 3 aparelhos e quedas; servidor recusa sem token |
| R5 | Sync no app desktop: tela de configurar (endereço, token, frase), ícone de estado, ciclo em segundo plano | dois apps no mesmo PC com cofres diferentes convergem pelo servidor local |
| R6 | Implantar no re-servidor (systemd, só Tailscale) e backup rustic → Google Drive | serviço volta sozinho após reinício; backup e restauração testados |
| R8 | (R8a feita, R8b abaixo) Tudo em Rust: os scripts Python de empacotamento, benchmark e release viram um `xtask` (`cargo xtask ...`). O smoke de GUI (`tests/gui_smoke.py`, ~12 mil linhas, dirigido por X11) vira testes Rust com `egui_kittest`, que funcionam no Windows e no CI sem X11. O Python sai em fatias, só quando a cobertura equivalente existir | `git ls-files '*.py'` vazio; os mesmos fluxos cobertos por `cargo test` |
| R7 | Android: protótipo comparando egui (android-activity) e Dioxus para digitar acentos pelo Gboard, selecionar e rolar; depois o app com o mesmo miolo | APK instalado no celular do dono, sincronizando |
| R7b | App Android em Dioxus (decisão de 18/11), em fatias: **R7b-1** base do app (cofre em pasta comum, lista, busca, editor com salvamento automático, lixeira, Voltar do Android, tema claro/escuro); **R7b-2** visualização do Markdown; **R7b-3** sync (tela de configurar e estado, `nota-sync` como biblioteca). Detalhes na seção "R7b: app Android" | APK instalado no celular do dono, sincronizando |
| R15 | Tela dividida em dois painéis (código nosso; de fora só a ideia, nenhuma linha do RustSidian): "Dividir à direita" / "Dividir abaixo" (paleta e menu da aba), cada painel com as suas abas, o foco do teclado no painel ativo (paleta, busca, Ctrl+W e atalhos agem nele), clique em outro painel passa o foco, divisória arrastável (mínimo de 160 pt), "Fechar o painel dividido" (as abas passam para o outro painel, nenhuma nota fecha), "Ir para o outro painel". Ctrl+Alt+clique ou Ctrl+Alt+Enter num link abre a nota no outro painel (cria a divisão). **A mesma nota nos dois painéis é uma aba só**: um `Document`, um autosave, um portão do sync; o que se digita num painel aparece no outro e salva uma vez. O layout (orientação, pesos, abas de cada painel, foco) volta ao reabrir (`session.json`) e nos espaços de trabalho nomeados. Modelo sem tela em `src/panes.rs` (pronto para N painéis; a interface cria até 2). Fora: modos de leitura/edição por painel (o modo é da aba, os dois painéis da mesma nota mostram o mesmo), arrastar aba para criar painel, mais de dois painéis, Ctrl+clique sozinho segue abrindo aba nova (como no Obsidian) | testes em `src/panes.rs` (13), `src/app/gui_tests/dividir.rs` (17), `tests/workspaces_behavior.rs` e `src/commands.rs`; print headless em `gui_tests/prints.rs` (`print_da_tela_dividida`) |
| R16 | Conferir a assinatura das atualizações antes de instalar (só local, sem rede): `cargo xtask release` gera `SHA256SUMS` + assinatura ed25519; `rustidian --install` e `rustidian --verificar` só aceitam o que bate com a chave pública embutida | `cargo test` com assinatura válida, artefato trocado, lista editada, outra chave e arquivo faltando |
| R14 | Quadros `.canvas` (JSON Canvas 1.0, o formato aberto do Obsidian): abrir numa aba e ver/editar cartões de texto (Markdown simples), de nota (clique abre a nota), de link e grupos, arestas com seta e rótulo; arrastar, redimensionar, criar (duplo clique), ligar, apagar, zoom e pan, desfazer; "Novo quadro" na paleta e no menu de pasta. Salva pelo mesmo caminho das notas (autosave e portão do sync). Código nosso (`src/canvas.rs` sem tela, `src/canvas_ui.rs` com a tela); só a ideia veio do RustSidian | `.canvas` escrito pela spec abre, edita e volta ao disco com todos os campos desconhecidos preservados (testes de ida e volta e de GUI sem janela); JSON inválido mostra aviso e nunca é sobrescrito |
| H2a | "Onde esta nota aparece" (ideia do Heptabase; código nosso): painel de links da nota ganha a seção "Nos quadros (N)", uma linha por cartão com o nome do quadro e do grupo; clicar abre o quadro e centraliza/seleciona o cartão. Índice sem tela em `src/canvas_index.rs`: cartões `file` por quadro (caminho normalizado: `/`, sem `./`, `..` resolvido, acentos em NFC; cartão que aponta para outro `.canvas` conta), menor grupo com nome que contém o cartão, atualização incremental por carimbo (tamanho e hora) e pelo texto das abas abertas, no máximo uma vez por segundo com o painel aberto; `.canvas` inválido é ignorado. Fora: aviso ao apagar/renomear nota que está em quadro, contar `subpath`, grupo de grupo na linha | testes em `src/canvas_index.rs` (7) e `src/app/gui_tests/onde_aparece.rs` (2) |
| H2b | Trocar entre nota e quadro sem perder nada (ideia do Heptabase; código nosso). (1) **Atalho único** `Ctrl+Shift+B` (e o comando "Quadro: Alternar entre nota e quadro" na paleta): numa nota `X.md` abre o quadro par `X.canvas` da mesma pasta, na mesma aba (Alt+Seta volta); se não existe, **gera** a partir da nota sem tocar no `.md`: no centro um cartão vivo da própria nota e, em anel (cresce em anéis de até 10, sem sobreposição), um cartão vivo para cada nota ou imagem ligada por `[[link]]` ou `![[embed]]`, na ordem em que aparecem, com uma seta do centro para cada um; link quebrado e a própria nota não viram cartão; um `X.canvas` que já exista (gerado por nós ou não) é aberto como está, nunca refeito. O quadro só guarda **caminhos**: nenhum texto da nota é copiado (uma fonte de verdade). **(UX 18/11)** O mesmo atalho cicla **Nota → Quadro → Lista → Nota** na mesma aba (da Lista volta à nota par; sem nota par, ao quadro; do código-fonte volta ao quadro desenhado). `Ctrl+Alt+B` e o comando "Abrir a nota do quadro" saíram; a paleta ganhou "Ir para a nota", "Ir para o quadro" e "Ir para a lista". O rodapé mostra o modo (Nota, Quadro ou Lista). (2) **Lista** = o quadro lido como nota, gerada a cada desenho (não é arquivo, não diverge): grupos viram títulos aninhados pela geometria (menor grupo que contém o cartão por inteiro), cartões de nota viram link com o trecho do começo da nota (sem propriedades e sem título), de texto trazem o texto, de link o endereço, e as ligações viram "A → B (rótulo)" no fim (respeita a ponta da seta); ordem de leitura por fileiras, de cima para baixo e da esquerda para a direita, dentro de cada grupo; clicar num item volta ao quadro centralizando e selecionando o cartão (`focar_no`); "abrir nota" abre a nota. O modo é da aba e volta com a sessão (`session.json`, campo `board_lists`). (3) **Converter sem perder**: menu do cartão de texto > "Transformar em nota" cria `<primeira linha>.md` (ou "Nota N.md"; nome único, na pasta do quadro) com o texto exato do cartão e troca o cartão por um cartão vivo no mesmo id, posição, tamanho, cor e ligações; Ctrl+Z devolve o cartão de texto e a nota fica. "Quadro: Exportar a lista como nota (cópia)" (paleta e botão da Lista) grava um `.md` **novo** (`<Quadro> (lista).md`, nunca sobrescreve) com a Lista em Markdown (notas viram `[[links]]`) e um aviso no topo de que é cópia. (4) **Renomear/mover pelo app atualiza o campo `file`** dos cartões em todos os quadros (aba aberta: edita a aba; fechado: grava pelo caminho normal), também ao mover uma pasta inteira (pendência do H1). Fora: gerar cartões de seção com `subpath` (fica no H2 "seções melhores"); renomear `X.md` não renomeia `X.canvas` (o par é só por nome); pasta escolhida nas configurações para as notas nascidas de cartão (usa a do quadro); "Exportar" no menu do explorador | testes em `src/board_note.rs` (7), `src/board_list.rs` (7), `src/canvas.rs` e `src/canvas_index.rs` (texto vira arquivo; `retarget_files`), `src/commands.rs`, `src/session.rs` e `src/app/gui_tests/nota_quadro.rs` (8); prints headless `print_do_quadro_da_nota` e `print_da_lista_do_quadro` em `gui_tests/prints.rs` |
| H2c | Seção como cartão (ideia do Heptabase; código nosso): um cartão de nota com `subpath` (`#Cabeçalho`, `#A#B` para seção dentro de seção) mostra e edita **só aquele trecho**, do cabeçalho até o próximo de nível igual ou maior (cabeçalho em bloco de código e propriedades do topo não contam; `#^bloco` segue mostrando a nota inteira). O título do cartão vira "Nota › Seção". Editar no cartão escreve no **`Document` da nota inteira** (mesmo cartão aberto, autosave e portão do sync do H1; sem cópia): o trecho é trocado no lugar, o intervalo é guardado e conferido a cada tecla (se a nota mudou por fora a edição termina sem pisar em nada) e as linhas em branco do fim da seção ficam de fora da edição (digitar no fim não cola no cabeçalho seguinte). Renomear o cabeçalho dentro do cartão leva o `subpath` junto. Cabeçalho que sumiu ou mudou de nome: o cartão avisa "A seção … não existe mais na nota" e oferece "Mostrar a nota inteira"; nada é apagado. Criar: menu do cartão de nota > "Mostrar só uma seção…" (janela com os cabeçalhos da nota, caixa "Em um cartão novo", botão "Nota inteira") e "Mostrar a nota inteira"; o mesmo pela paleta. "Nos quadros" do painel de links conta o `subpath` e mostra "Quadro · Grupo › Seção". Fora: arrastar cabeçalho de um painel de estrutura (o app não tem esse painel no quadro), referência de bloco `#^`, cabeçalho Setext | testes em `src/canvas_section.rs` (8), `src/canvas.rs`, `src/canvas_index.rs` e `src/app/gui_tests/quadro_h2h3.rs` (7); print `print_do_quadro_h2h3` |
| H2d | Quadro dentro de quadro: o cartão `file` que aponta para outro `.canvas` desenha uma **miniatura** do quadro menor (cartões como retângulos com título, ligações como linhas, cores e grupos; sem interação) em vez de ficar vazio; lê o texto da aba aberta ou do cofre, no máximo uma vez por segundo, e só refaz quando o texto mudou. Duplo clique (ou clicar no título) abre o quadro menor na mesma aba, `Alt+Seta` volta. Guarda contra ciclo (A contém B contém A): a miniatura vai só até a profundidade 1 (dentro dela um cartão de quadro é só um retângulo com o nome) e um cartão que aponta para o quadro que já está aberto mostra "Quadro já aberto acima". Quadro menor ausente, vazio ou inválido diz isso no cartão. Lógica em `src/canvas_mini.rs` | testes em `src/canvas_mini.rs` (4) e `src/app/gui_tests/quadro_h2h3.rs` (4) |
| H3 | Organizar o quadro (ideia do Heptabase; código nosso). **(a)** Seleção múltipla já existia (Shift+clique, Ctrl+A); novo: **Shift+arrastar no fundo** faz o retângulo de seleção (soma ao que já estava selecionado; grupo só entra inteiro). Comandos na paleta (só em quadro), no botão "Organizar" da barra e no menu do cartão: alinhar (esquerda, centro, direita, topo, meio, base), distribuir na horizontal e na vertical (as pontas ficam, os vãos ficam iguais; três ou mais cartões), **espaçamento igual** (o primeiro cartão fica e os outros vêm em fila com vão de 40 no eixo mais comprido) e arrumar em grade (ordem de leitura, `ceil(raiz(n))` colunas, cada coluna e fileira do tamanho do maior cartão). Mover um grupo leva o que está dentro. Cada comando é uma gravação e **um passo de desfazer**; sem cartões suficientes aparece um aviso e nada grava. **(b)** Mapa mental a partir do cartão selecionado: os cartões ligados por setas (em qualquer direção, sem repetir; grupos e ciclos ficam de fora) viram árvore em colunas: o escolhido fica no lugar, os filhos vão à direita do pai na ordem de cima para baixo que já tinham, cada ramo na sua faixa (ninguém da árvore se sobrepõe), as setas da árvore passam a sair do lado direito do pai e entrar no esquerdo do filho; um desfazer. **(c)** Etiquetas no campo opcional `rustidianTags` (lista de textos, aparada, sem `#`, sem repetir; o campo some sem etiquetas; campos desconhecidos seguem preservados) pelo menu do cartão "Etiquetas…" ou pela paleta; as etiquetas aparecem em linha embaixo do cartão. **Filtro** (botão "Filtro" ou paleta): faixa com as cores em uso e as etiquetas do quadro; escolher cor e/ou etiqueta deixa em destaque só os cartões que casam (cor e etiqueta valem juntas) e esmaece o resto e as setas que não ligam dois cartões em destaque; é estado da tela, nada vai para o arquivo. Lógica em `src/canvas_layout.rs` e `src/canvas.rs` (`Filter`, `set_tags`) | testes em `src/canvas_layout.rs` (7), `src/canvas.rs` (3), `src/commands.rs` (1) e `src/app/gui_tests/quadro_h2h3.rs` (9); prints `print_do_quadro_h2h3` |
| H1 | Quadro estilo Heptabase, fatia 1 (de fora só a ideia, código nosso): o quadro vira o lugar de **organizar notas**. (1) **Nota = cartão vivo**: o cartão de uma nota `.md` mostra o texto formatado (Markdown simples) com rolagem própria (a roda sobre o cartão que não cabe rola o cartão; Ctrl+roda e pinça seguem dando zoom) e **edita a nota no lugar** (duplo clique no corpo ou Enter com o cartão selecionado; Esc ou clique fora termina). Uma nota tem um `Document` só: se está numa aba (qualquer painel) o cartão escreve nela; se não, o app guarda um cartão aberto sem aba (`NotesApp::card_tabs`, mesmo autosave e mesmo portão do sync, Ctrl+S salva também), e se a nota abrir numa aba depois o texto passa para a aba e o cartão fecha. Só marca editada se o texto mudou (entrar e sair, ou digitar e desfazer, não grava). Nota apagada/renomeada fora: o cartão mostra "Nota não encontrada no cofre" e segue no quadro. (2) **Recolher/expandir** pelo botão do cabeçalho (ou menu do botão direito): só o título; guardado no próprio nó nos campos opcionais `rustidianCollapsed` e `rustidianHeight` (o Obsidian ignora; os desconhecidos seguem preservados). (3) **Trazer notas**: arrastar do explorador e soltar no quadro cria o cartão onde soltou; **Biblioteca** lateral (botão da barra, comando "Quadro: Mostrar ou esconder a biblioteca de notas") lista as notas do cofre com busca (sem acento nem maiúsculas), marca as que já estão no quadro e põe no quadro por arrastar ou pelo botão +. A mesma nota em vários quadros segue um arquivo só. (4) **Painel lateral**: Ctrl+Alt+clique no cartão, o botão do cabeçalho ou o menu abrem a nota inteira no outro painel (cria a divisão à direita), com o quadro onde estava; o clique no título que abre a nota continua. Fora (feito no H2b): atualizar o campo `file` dos `.canvas` quando a nota é renomeada pelo app | testes em `src/canvas.rs` (recolher, grade, biblioteca, corpo do cartão) e `src/app/gui_tests/quadro_vivo.rs` (editar pela aba e pelo cartão aberto, salvar uma vez, nada de gravar sem mudança, nota sumida, soltar do explorador, biblioteca, rolagem, outro painel); print headless `print_do_quadro_vivo` em `gui_tests/prints.rs` |
| R13 | Edição de tabela (código nosso; de fora só a lista do que fazer). Já havia: Tab/Shift+Tab/Enter entre células, Tab na última célula cria linha, menu da célula, seleção de intervalo, desfazer do documento. Entrou: (1) `Tables: Insert table` (paleta, colunas x linhas, até 30x500); (2) colar intervalo de planilha (TSV, com aspas e quebra de linha) vira tabela com as barras alinhadas, e dentro de uma célula preenche a partir dela e cresce a tabela (`Action::Fill`); (3) `Convert selection to table` (tabulação, `;` ou `,`); (4) `Align the table at the cursor` / `Align all tables in the note` (barras alinhadas, separador e alinhamento por coluna, largura de CJK e emoji); o resto da edição segue compacta. Fora: alinhar sozinho ao sair da célula no modo fonte, Tab de célula em célula no modo fonte, CSV colado sem tabulação, colar coluna sem tabulação | testes em `src/tables.rs` (12) e `src/app/gui_tests/tabela.rs` (9), `cargo test` verde |
| R17 | Vários cursores no editor (código nosso; de fora só a lista do que fazer). **Atalhos:** Alt+clique acrescenta um cursor (no mesmo ponto, tira); Ctrl+D seleciona a palavra sob o cursor e, com seleção, a próxima ocorrência igual (dá a volta no fim, sem repetir; palavra inteira só casa palavra inteira); Ctrl+Alt+↑/↓ acrescenta um cursor na mesma coluna da linha de cima/baixo; Esc ou clique simples volta a um cursor. Com 2+ cursores o que se digita, cola, apaga (Backspace/Delete, e Ctrl+Backspace/Ctrl+Delete por palavra), Enter, Tab, setas, Home/End, Shift+setas, Ctrl+setas, Ctrl+C e Ctrl+X valem em todos; colar N linhas em N cursores põe uma linha em cada. Uma edição múltipla é um passo de desfazer (Ctrl+Z volta tudo, digitação seguida junta num grupo como no cursor único). Os cursores extras são pintados por cima com a cor da seleção; o `TextEditState` fica com o principal. Lógica sem tela em `src/multicursor.rs` (índices de caractere, conjunto sempre normalizado); eventos e estado em `src/multicursor_ui.rs`. **Limites conhecidos:** Enter só quebra a linha (a continuação de lista vale só com um cursor); ↑/↓/Home/End andam por linha do texto, não por linha desenhada, e não guardam coluna desejada; o autocompletar de `[[link]]` e o fechar pares ficam desligados com 2+ cursores; IME: só o texto final (`Commit`) entra, a pré-edição não aparece; Ctrl+A, Ctrl+Z/Y, Ctrl+B/I, PageUp/Down e Ctrl+Home/End voltam a um cursor e agem nele; palavra = letras, dígitos e `_` (aproximação da regra do egui); Ctrl+Alt+↑/↓ pode ser atalho de girar a tela em alguns drivers Intel no Windows. Sem conflito com atalhos existentes (Alt+clique e Ctrl+D estavam livres; Ctrl+clique e Ctrl+Alt+clique seguem abrindo links) | testes em `src/multicursor.rs` (27, com propriedade: 1 cursor = `String` editada à mão, N cursores = edição da direita para a esquerda, conjunto sempre normalizado, sementes fixas) e `src/app/gui_tests/multicursor.rs` (15) |

R2 e R3 tocam arquivos diferentes e podem correr em paralelo.

## R8a: xtask e primeiros testes de GUI em Rust (feito)

**Linhas de Python: 14.781 → 13.343** (`git ls-files '*.py'`: 23 arquivos → 8).

### O que virou `cargo xtask` (crate `xtask/`, alias em `.cargo/config.toml`)
| Antes | Agora |
|---|---|
| `scripts/benchmark-vault.py`, `benchmark-editor.py`, `check-editor-timings.py` | `cargo xtask benchmark-vault`, `benchmark-editor`, `check-editor-timings` |
| `scripts/package-linux.py`, `package-deb.py`, `package-appimage.py` | `cargo xtask package-linux`, `package-deb`, `package-appimage` |
| `scripts/install-linux.py` (o `install.py` do tar.gz) | `rustidian --install` (`src/install_linux.rs`, só biblioteca padrão); o pacote não precisa mais de Python |
| `tests/linux_bundle.py`, `tests/debian_package.py` | `cargo xtask test-bundle`, `test-deb` (só Linux) |
| `tests/launcher_path.py` | teste unitário em `src/install_linux.rs` (roda o lançador no Unix) |
| `scripts/lint-packaging.py` | `cargo xtask lint-packaging` (roda no Windows; usa o bash do Git) |
| `scripts/language-notices.py` | `cargo xtask language-notices` |
| `scripts/preflight-release.py`, `publish-checked-release.py`, `reuse-actions-candidate.py` | `cargo xtask preflight-release`, `publish-release`, `reuse-candidate` |

Mudanças de comportamento de propósito: o lançador do `.deb` virou shell e o pacote deixou de depender de `python3`; o tar.gz sai reprodutível (data de `SOURCE_DATE_EPOCH`, dono `root`, modos explícitos); `START_HERE.txt` e o README mandam rodar `./rustidian --install`; a regra `python-syntax` do lint sumiu (o compilador confere). O que não deu para rodar no Windows (`package-deb`, `package-appimage`, `test-bundle`, `test-deb`, `preflight-release`, `publish-release`, `reuse-candidate`, `language-notices`) está compilado, com testes unitários das partes puras, mas só roda de verdade no Linux/Actions: a primeira rodada do CI é o teste real.

### Testes de GUI com `egui_kittest` (`src/app/gui_tests.rs`, `cargo test --bin rustidian`)
O app inteiro roda dentro do harness em memória (sem janela, sem X11, sem mexer na tela do dono). Cobertos: abrir o cofre e listar no explorador; abrir nota pelo Abrir rápido (Ctrl+O); editar, Ctrl+S com bytes exatos e desfazer; leitura que não aceita digitação; busca lateral (Ctrl+Shift+F) com e sem resultado; painel de links de entrada nas duas direções.
Achado do harness: o editor de texto não tem nome acessível (desligado com `with_accessibility_check(false)` até alguém decidir se vale consertar).

## R8b: o que falta para `git ls-files '*.py'` ficar vazio
Sobram 13.343 linhas, todas dirigidas por X11 (`xdotool`, `Xvfb`, Pillow) ou presas a elas:
- `tests/gui_smoke.py` (11.852 linhas, ~120 seções): migrar seção a seção para o `egui_kittest`, começando pelas que não dependem de pixel nem de janela real (palette, undo, tabs, tabelas, tarefas, backlinks com contexto, workspaces, recovery, settings, bookmarks, navegação). Seções que dependem do sistema (system-open, system-theme, instance, reveal, vault-switch com seletor nativo, agent-terminal) ficam por último, ou viram teste de integração do crate, ou saem se a função já tiver cobertura.
- `scripts/native_input.py`, `scripts/record-keyboard.py` (ajudantes do X11), `tests/vault_loading_checks.py` e `tests/agent_terminal_checks.py` (módulos do gui_smoke): saem junto com ele.
- `scripts/compare-editors.py`: comparação externa com o editor Ferrite por xdotool; decidir se ainda interessa (se sim, vira medição Rust sem X11; se não, apagar).
- `tests/emoji_font_asset.py` (FontTools/HarfBuzz): as conferências de hash das partes podem virar teste Rust; a de shaping depende de HarfBuzz.
- `experiments/html-host/verify.py`: experimento CEF abandonado; decidir se apaga.
- Depois disso, tirar `python3`/`xvfb`/`xdotool` dos workflows `identity.yml`, `ux.yml`, `syntax.yml` e trocar `gui_smoke` por `cargo test`.

### R8b-1 (17/11): 38 seções migradas para o egui_kittest
Os testes de GUI viraram a pasta `src/app/gui_tests/` (ajudantes em `mod.rs`, `edicao.rs` com 42 testes, `navegacao.rs` com 74). `cargo test --bin rustidian`: 205 testes, 1 ignorado, verde 3 vezes seguidas no Windows (~100 s).
- **Edição:** undo, list-indent, list-enter, delimiter-pairs, unicode-queued, tasks, tables, table-input, table-links, table-edit, folding, inline-styles (parcial), callouts, note-aids, external-rename, block-completion.
- **Navegação:** tab-state, tab-actions, tab-restore, tab-close-menu, navigation, quick-create, quick-ranking, bookmarks, workspaces, note-dialogs, folders, folder-create, file-copy, folder-copy, file-move, trash-options, explorer, palettes, settings, recovery, backlink-context, link-fragments.
- **Ficou de fora de propósito:** medição de pixel/cor/geometria, arrastar com mouse real, seletor nativo, reinício do processo, `chmod`, lixeira do sistema (os testes nunca usam), botão de dobra da leitura (sem nome acessível).
- **Achados:** o harness não chama `raw_input_hook` (Tab/Enter enfileirados no mesmo quadro se perdiam; `edicao.rs` tem `Session::frame()` e `queued()`). **Bug do app no Windows:** renomear/mover pasta com subpastas dá "Acesso negado" com o vigia de arquivos ligado (teste `renomear_pasta_com_subpastas_com_o_vigia_ligado` com `#[ignore]`).
- **Ainda não feito:** tirar essas seções do `gui_smoke.py` e das listas dos workflows. Primeiro ver o `cargo test` passar no CI Linux (cópia de pasta e mover pasta têm ramo por sistema).

## R7a: protótipos Android (egui × Dioxus)

Pergunta que decide o caminho: **qual toolkit digita bem pelo Gboard** (acentos, autocorretor, sugestões, apagar, selecionar com o dedo, rolar, teclado sem cobrir o texto). Dois protótipos mínimos em `prototipos/android-egui` e `prototipos/android-dioxus`, fora do workspace (`exclude` no `Cargo.toml` da raiz e `[workspace]` vazio em cada um; o gate `cargo test --workspace` do app não os vê). Tela igual nos dois: campo multilinha grande, botão Salvar (grava `nota.md` na pasta interna do app) e rótulo de status. Roteiro do dono: `docs/bruno/R7-TESTE.md`. Não houve emulador nem aparelho neste PC: o que se diz abaixo sobre o comportamento no celular vem do teste do dono ou é inferência marcada como tal.

### O que funcionou no build
- **Ferramentas instaladas (além de JDK 21, SDK e NDK):** `cargo-ndk` 4.1.2, `dioxus-cli` 0.7.10 (`dx`), `cargo-apk` 0.10.0 (instalado, **não usado**) e o Gradle 8.14.3 em `C:\dev\_ferramentas\gradle-8.14.3` (distribuição oficial; o projeto do egui usa AGP 8.13 e `androidx.games:games-activity:4.4.0`).
- **egui:** `eframe =0.37.0` com `glow` + `android-game-activity`. `cargo ndk -t arm64-v8a -P 26 ... build --release` gera `librustidian_proto_egui.so` (5 MB; só liga em `liblog`, `libandroid`, `libdl`, `libm` e `libc`, sem `libc++_shared`), e o Gradle empacota com `GameActivity` como `MainActivity`. APK ~4,8 MB, `minSdk 26`, `targetSdk 34`, arm64-v8a, assinado com a chave de debug do Android (`signingConfig signingConfigs.debug`). `prototipos/android-egui/construir.sh` repete o processo.
  - `targetSdk 34` de propósito: a partir do 35 o Android força tela de ponta a ponta e ignora `adjustResize`, o que faria o teclado cobrir o texto.
  - **NativeActivity (cargo-apk) descartada:** o README da `android-activity` 0.6.1 diz que ela só dá texto básico, "unlikely to be sufficient for production applications". Texto composto exige GameActivity, e esta exige Gradle (a classe Java vem de um AAR do AndroidX).
- **Dioxus:** 0.7.10 (estável; a 0.8 ainda é alfa). `dx bundle --android --release --target aarch64-linux-android --features mobile --package-types apk` gerou o APK (~12,6 MB, `minSdk 24`, `targetSdk 34`, arm64-v8a, chave de debug). Primeira compilação ~19 min neste PC (465 crates e o Gradle, que o `dx` baixa sozinho). O `dx` gera o projeto Gradle e os arquivos Kotlin da WebView (wry/tao). O `<textarea>` é **não controlado** (sem `value` reescrito pelo Rust a cada tecla), senão o cursor pula e a composição do teclado quebra.
- Testes no PC: `cargo test --lib` do egui, 17 testes (tradução do IME e filtro de toque). O gate do app não foi alterado.

### O que se sabe do IME de cada toolkit
**egui / winit 0.30 (o do eframe 0.37).** No Android o winit só liga e desliga o teclado: `set_ime_allowed` chama `show_soft_input`/`hide_soft_input`; `set_ime_cursor_area` e `set_ime_purpose` não fazem nada; e ele **nunca emite `WindowEvent::Ime`**. O `TextEvent` que o GameActivity entrega cai no ramo `_ => warn!("Unknown android_activity input event")` (fonte: `winit-0.30.13/src/platform_impl/android/mod.rs`). Sem `Ime`, o egui só recebe teclas físicas: acento composto, autocorretor e sugestões não chegam. O suporte de IME no Android é trabalho em aberto no winit: PR rascunho [winit#4451](https://github.com/rust-windowing/winit/pull/4451) (IME básico no Android, só GameActivity, apoiado em [android-activity#214](https://github.com/rust-mobile/android-activity/pull/214)); o winit 0.31 tem uma API de IME mais difícil de mapear no Android porque não altera o texto em volta, só apaga; e o PR [winit#3787](https://github.com/rust-windowing/winit/pull/3787) já notava que o egui espera `KeyEvent::text` preenchido. O egui 0.37 já tem `ImeEvent::{Preedit, Commit, DeleteSurrounding}` no `TextEdit`; só falta o backend entregá-los.
- **Conserto feito no protótipo (sem mexer no winit):** `src/ime.rs` lê `AndroidApp::text_input_state()` a cada ~30 ms enquanto o editor tem foco, compara com o estado anterior e injeta `Preedit`/`DeleteSurrounding`/`Commit` no egui. O teclado é configurado com `set_ime_editor_info` (texto livre, multilinha, autocorreção). Custo: sondagem em vez de evento (acorda o app a cada 30 ms com o teclado aberto) e o cursor/seleção do Gboard não são espelhados (o app zera a memória do teclado a cada toque no campo).
- Pegadinhas que o código já trata: o `TextEdit` **ignora `Commit` de quebra de linha** (ela tem de entrar como tecla Enter) e os índices do GameTextInput vêm em bytes do UTF-8 modificado do Java (emoji ocupa 6 bytes, não 4).

**Dioxus (renderer mobile = wry/tao + WebView do Android).** O texto é editado pelo próprio motor do Chrome (`<textarea>`): o Gboard conversa com a WebView como em qualquer página, então acento, autocorretor, sugestões, lupa e alças de seleção vêm prontos. Não achei issue específico de Dioxus sobre textarea no Android; a conclusão é inferência (mesmo mecanismo das páginas no Chrome) e depende do teste do dono. Pontos de atenção conhecidos de WebView: o teclado cobrir o campo (mitigado com `interactive-widget=resizes-content` e `height: 100dvh`; o `dx` não expõe `windowSoftInputMode`) e a composição quebrar se o Rust reescrever o valor.

### Resultado do primeiro teste do dono (egui v1, Gboard)
Acentos funcionaram (a tradução do IME serve). Falhas: (1) Enter não pulava linha; (2) tocar e arrastar o cursor selecionava texto sem toque longo e "travava" na seleção, ou seja, o dedo virava mouse; (3) emoji do Gboard não aparecia.

**Consertos da v2 (`rustidian-proto-egui-v2.apk`, ainda não testada no aparelho):**
1. **Enter:** o `Commit` de quebra de linha agora vira a tecla Enter (pressionar e soltar), e a ação do teclado passou a `TextInputAction::None` (a doc da `android-activity` diz que o receptor pode tratar como Enter que insere linha nova). Se o Enter estiver chegando como "ação do editor" (`InputEvent::TextAction`), o winit também o descarta e a sondagem não o vê; por isso a linha de diagnóstico mostra a última tecla recebida, para o dono relatar.
2. **Toque:** `src/toque.rs` reescreve os eventos brutos em `App::raw_input_hook`: toque curto = cursor; arrastar mais de 10 pt = rolar (`MouseWheel`); parado por 0,45 s = duplo clique sintético (seleciona a palavra, e arrastar em seguida estende). Sem alças de seleção, sem lupa e sem inércia: ficam fora do protótipo.
3. **Emoji (pergunta sobre a fonte do sistema):** dá para carregar a fonte do sistema, e o egui 0.37 desenha emoji colorido **se** o `epaint` for compilado com `color_fonts` (COLR, sbix e CBDT/EBDT via skrifa; não vem ligado por padrão) e a fonte entrar como reserva. A v2 tenta `/system/fonts/NotoColorEmoji.ttf`, `SamsungColorEmoji.ttf` e `ColorEmoji.ttf` (o Android permite ler `/system/fonts`), põe a primeira achada logo depois da fonte principal e escreve o resultado na linha de diagnóstico. **Não testado em aparelho:** falta confirmar que sai colorido e que emoji de sequência (bandeira, família) apagam inteiros. A fonte tem ~10 MB e é lida inteira na memória ao abrir. Sem ela, o egui só mostra o emoji de uma cor que vem embutido.

### Palpite
**O Dioxus deve ganhar na digitação e na sensação de edição** (alças de seleção, lupa, menu copiar/colar, rolagem com inércia, emoji, ditado: tudo do motor do Chrome). O egui só chegou ao mínimo (acentos) depois de duas pontes escritas à mão (IME e toque), e ainda sem alças nem lupa. O argumento a favor do egui é reaproveitar o app inteiro (renderização de Markdown, abas, tela de sync, patches de bidi); mas o editor do Rustidian é um `TextEdit` do egui, e é justamente ele que não tem experiência móvel pronta. Recomendação provisória: **no Android, UI em Dioxus (ou WebView) e o miolo em Rust (`nota-cripto`, `nota-sync`) reaproveitado como biblioteca**; o egui só volta à mesa se a v2 passar nos passos 3 a 10 do roteiro e o dono achar a sensação aceitável. A decisão final sai do teste do dono com `rustidian-proto-dioxus.apk` e `rustidian-proto-egui-v2.apk`.

### Decisão do dono (18/11/2026)
**Fica o Dioxus.** No teste no celular dele o `rustidian-proto-dioxus.apk` se saiu melhor que o egui v2. O app Android (R7b) sai em Dioxus, com o miolo em Rust (`nota-cripto`, `nota-sync`) como biblioteca. Referência para montar o Android: o SoloMD (MIT, Tauri 2, já na Play Store; ver `COMPARACAO-2026-11.md`), o plano B se o caminho do Dioxus emperrar. Do Onyx (AGPL) só ideias, nenhum código.

### Riscos e pendências
- O Dioxus ainda não foi executado em lugar nenhum: só se sabe que compila e empacota. A pasta `/data/data/dev.rustidian.protodioxus/files` é escrita pelo caminho fixo do pacote.
- O APK do Dioxus sai da variante `debug` do Gradle do `dx` (com o Rust em `--release`) e é assinado com a chave de debug do Android, a mesma do egui. Não há keystore de release.
- A sondagem a cada 30 ms do egui gasta bateria com o teclado aberto; a solução de verdade é um evento (winit#4451) ou um loop de eventos próprio.
- Outros teclados (Samsung, SwiftKey) estão fora desta fatia.

## R7b: app Android (Dioxus)

O app Android é o projeto `android/` (pacote `rustidian-android`, `dev.rustidian.app`, nome "Rustidian"), Dioxus 0.7.10 com o renderer mobile (WebView do Android). Ele tem o próprio `[workspace]` e está no `exclude` do `Cargo.toml` da raiz, como os protótipos: o gate e o CI do desktop não compilam o Dioxus. Do SoloMD (MIT) e do Onyx (AGPL) só ideias; o código é nosso.

### Desenho (R7b-1)
- **Cofre:** pasta de Markdown comum em `/storage/emulated/0/Android/data/dev.rustidian.app/files/Cofre` (a área do app que gerenciador de arquivos e Syncthing alcançam, sem permissão de armazenamento amplo). O caminho é fixo a partir do pacote (com `$EXTERNAL_STORAGE` como segunda tentativa) e o app confere que consegue criar e gravar ali; se não, cai em `/data/data/<pacote>/files/Cofre` e a tela inicial mostra uma faixa de aviso. Não usei JNI para pedir `getExternalFilesDir`: a conta fixa é a mesma que ele devolve para o usuário 0 e evita código JNI/`unsafe` sem aparelho para testar. Perfil de trabalho ou multiusuário (usuário diferente de 0) fica fora.
- **Reuso do miolo:** a lógica de disco usa `nota-sync` por dependência de caminho (`caminho_dentro`, `escrever_atomico`, `mover_para_lixeira`, `caminhos::eh_ignorado` e `dobrar`) e `nota-cripto::normalizar` (nomes em NFC). Nenhum arquivo de `crates/` mudou. A escolha também prepara a R7b-3 (as mesmas regras de ignorados e de lixeira que o sincronizador usa).
- **Módulos sem Dioxus (`android/src/logica/`)**, com testes que rodam no Windows: `cofre` (listar, ler, salvar, criar nota e pasta, renomear sem colidir, lixeira), `busca` (nome e conteúdo, sem índice, todas as palavras, no máximo 100 resultados e 20 mil itens vistos), `nomes` (limpeza, `.md`, `Sem título`, `Sem título 2`), `ordem` (ordem natural, sem distinguir caixa), `rascunho` (salvamento automático com relógio injetado), `local` (onde fica o cofre).
- **Estado e rotas:** `rota.rs` (enum `Rota`, pilha pura e `Navegacao`), `servicos.rs` (o cofre aberto, em contexto), `edicao.rs` (a nota aberta, em contexto; casca de sinal sobre o `Rascunho`). `ui/mod.rs` tem o **único** `match` rota → tela; telas em `ui/lista.rs`, `ui/nota.rs` e `ui/dialogo.rs`; ponte JavaScript em `ui/ponte.rs`; CSS em `estilo.css` (um arquivo, claro e escuro por `prefers-color-scheme`).
- **Voltar do Android:** o Dioxus mobile usa a `WryActivity`, que chama `webView.goBack()` quando `canGoBack()`. Cada tela nova faz `history.pushState` e o `popstate` tira a tela da pilha do Rust; o botão ← usa `history.back()`, então os dois caminhos andam juntos. Na lista da raiz não há histórico e o Voltar fecha o app.
- **Editor:** `<textarea>` **não controlado** (como o protótipo que o dono aprovou): o texto inicial entra uma vez e nada reescreve o valor. Cada tecla vai para o `Rascunho`; um tique de 600 ms (JavaScript, só com o app visível) manda gravar quando passou 1 s sem digitar; também grava ao sair da nota (`use_drop`), ao perder o foco, ao ir para segundo plano (`visibilitychange` e `pagehide`) e antes do Voltar. Gravação atômica (`escrever_atomico`). Indicador "Salvo" / "Salvando…" / "Não salvou: motivo". Só grava se o dono digitou: abrir uma nota nunca a regrava, e uma edição feita por fora (Syncthing, PC) não é pisada.
- **Lixeira:** apagar nota ou pasta (com confirmação) é `mover_para_lixeira` para `.trash/<pasta>/<nome> <AAAA-MM-DD HHMMSS>`; nada é apagado de vez (princípio 1). A lista e a busca não mostram `.trash`, `.obsidian`, nomes com ponto, temporários, links simbólicos nem arquivos que não são `.md`.
- **Nomes:** nota nova nasce `Sem título` (depois `Sem título 2`...), na pasta aberta; renomear (tocar no título) e criar pasta nunca colidem (a caixa conta como colisão, como no Android e no Windows): vira `nome 2`. Nome com barra, dois-pontos, asterisco, interrogação, aspas, menor, maior ou barra vertical troca o caractere por `-`; o nome é cortado em 180 bytes sem quebrar caractere.
- **Limites de segurança:** nota maior que 2 MB ou que não seja UTF-8 não abre (abrir e salvar de volta estragaria o arquivo); a tela explica.
- **Layout:** toques de 48 px ou mais, `100dvh` com `interactive-widget=resizes-content` e `targetSdk 34` (como o protótipo) para o teclado não cobrir o texto; as ações da lista somem enquanto a busca está em foco.

### Verificação e build
- Gate em `android/`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (a feature `mobile` fica desligada: no Windows o `dioxus::launch` não abre janela).
- Prints sem celular: `src/prints.rs` renderiza as telas reais com `dioxus-ssr` (testes comuns conferem o conteúdo; o teste `#[ignore]` `gravar_html_das_telas` grava os HTML) e o Chrome headless do Playwright fotografa em 390x844, claro e escuro. Nunca abre janela nem clica na tela do dono. O que o print **não** prova: o comportamento do teclado e do Voltar no aparelho.
- APK: `android/construir.sh` (`dx bundle --android --release --target aarch64-linux-android --features mobile --package-types apk`, com `JAVA_HOME`, `ANDROID_HOME` e `ANDROID_NDK_HOME` de `C:\dev\_ferramentas`), assinado com a chave de debug do Android (sem keystore de release). Primeiro build (18/11, PC carregado): 503 crates em ~35 min mais ~9 min do Gradle; APK de 13,7 MB, `minSdk 24`, `targetSdk 34`, só `arm64-v8a`, rótulo "Rustidian", pacote `dev.rustidian.app` (conferido com `aapt dump badging`). O `nota-sync` (blake3, redb, ureq sem TLS) compila para Android sem ajuste.
- Crates novas, só para teste: `dioxus-ssr =0.7.10` (mesmo número do Dioxus) e `tempfile`. `chrono` (já no lock do app) dá a data da lixeira.

### Fatias
| # | Fatia | Pronto quando |
|---|---|---|
| R7b-1 | Base: cofre, lista, busca, editor com salvamento automático, lixeira, Voltar, tema | APK instala e passa `docs/bruno/R7B-TESTE.md` no celular do dono |
| R7b-2 | Visualização do Markdown (rota nova `Leitura`, botão no topo da nota; código nosso, só as ideias do SoloMD e do Onyx) | **Pronta no código (branch `r7b2-markdown`, 20/11):** gate verde, testes de segurança do HTML, prints olhados e APK gerado; falta o dono passar `docs/bruno/R7B2-TESTE.md` no celular. Nota com título, lista, tabela, tarefa e código se lê bem; o texto continua sendo o arquivo |
| R7b-3 | Sync: tela de configurar (endereço, token, frase) e estado; `Servicos` ganha o sincronizador; ciclo ao abrir, ao salvar e ao voltar para o app | dois aparelhos convergem pelo servidor; conflito mostra as duas cópias. **Pronta no código (branch `r7b3-sync`, 20/11):** gate verde (fmt, clippy, 145 testes e 1 ignorado), testes de integração contra o `nota-servidor` local (convergência, conflito com as duas cópias, lixeira nos dois lados, renomear esperando o ciclo, frase errada sem gravar nada, reabrir pede a frase, servidor fora do ar, editor contra o sync), prints olhados e APK gerado. **Falta o teste no celular, que depende da R6** (servidor no re-servidor): `docs/bruno/R7B3-TESTE.md` |

Pontos de encaixe deixados limpos: `Rota` (uma variante por tela nova), `ui::tela` (um braço por tela), `Servicos` (campos novos) e `ui/ponte.rs` (mensagens novas da WebView). A R7b-3 acrescentou `Rota::Sincronizar` (o plano dizia `Sincronizacao`) e o campo `sync` em `Servicos`.

### Desenho (R7b-2: Leitura)
- **Rota e tela:** `Rota::Leitura { caminho }`, braço no `match` único de `ui/mod.rs`, tela `ui/leitura.rs`. O topo da nota ganhou o botão **Ler** e o da leitura o botão **Editar**; os dois usam `Navegacao::substituir` (a pilha e o histórico da WebView não crescem, o Voltar do Android continua voltando para a lista). Abrir uma nota continua caindo no editor. Antes de ir para a Leitura o texto digitado é gravado (e se não gravar, a troca não acontece).
- **Markdown sem Dioxus:** `logica/markdown.rs` (`pulldown-cmark` 0.13.4, a mesma do app de mesa, **sem** o gerador de HTML dela) e `logica/leitura.rs` (o que precisa do cofre). Tabelas, tarefas, tachado, notas de rodapé e `[[wikilinks]]` ligados; as propriedades do início (`---`) aparecem recolhidas.
- **HTML seguro (a regra de ouro):** as notas chegarão pelo sync de outro aparelho e a WebView tem ponte para o Rust, então todo o HTML sai de uma lista fixa de tags e atributos (`so_marcacao_permitida`, nos testes, confere isso em cada saída). HTML cru da nota (`Html` e `InlineHtml`, em qualquer bloco, citação, tabela ou texto de imagem) vira **texto escapado**; texto, `alt` e nomes são escapados; **nenhum `href` é gerado**. Só `http(s)` é aceito como endereço externo, e `javascript:`, `data:`, `vbscript:`, `file:`, `intent:` etc. são descartados (o esquema é lido depois de tirar controles e espaços do meio, então `JaVa<TAB>Script:` e `&#106;avascript:` também caem; esquema mal formado também é recusado). Link recusado fica só como texto.
- **Toques sem navegação:** um link é `<a data-a="N">` sem endereço e uma caixa é `<span data-t="N">`; `Pagina::alvos` e `Pagina::tarefas` (no Rust) guardam o destino. `ponte::SCRIPT_LEITURA` (só enquanto a Leitura está aberta; desligado no `use_drop`) captura o clique, faz `preventDefault` e manda `aN` ou `tN`; o Rust valida o índice. Qualquer `<a href>` que escapasse também é barrado. Testado no Chrome headless com `dioxus.send` falso (mensagens `t1,t0,a0,a2`, nenhuma navegação).
- **Links:** `[[nota]]`, `[[nota|texto]]`, `[[nota#cabeçalho]]` e `[texto](Nota.md)` abrem a nota na Leitura (empilham). Resolução em `MundoDoCofre`: pelo nome em qualquer pasta (vence a da mesma pasta, depois a mais rasa), por caminho relativo à pasta da nota, a partir da raiz ou só pelo fim do caminho (como o Obsidian); caixa e acento (NFC) não contam; `.trash` fica de fora. Nota inexistente aparece tracejada e não clica. O `#cabeçalho` é ignorado (abre a nota, não rola até ele). **`http(s)`:** sem JNI, abre pelo `am start -a android.intent.action.VIEW -d URL` (utilitário do sistema, URL como argumento, nunca por shell); o servidor aparece ao lado do texto do link e, se o `am` falhar, a tela mostra um aviso com o endereço inteiro. Não foi testado em aparelho.
- **Imagens:** só arquivos de **dentro do cofre** (`caminho_dentro` recusa `..`, symlink e caminho absoluto), por caminho relativo à nota ou a partir da raiz; png, jpg, gif e webp (SVG não), conferidos pelos primeiros bytes, até 3 MB cada e 12 MB por nota, embutidos como `data:` gerado por nós. Remota, de fora do cofre ou recusada vira o texto "imagem: nome". `![[foto.png]]` só acha a imagem se o caminho valer (não procura o nome pelo cofre).
- **Caixa de tarefa:** tocar marca ou desmarca; a página guarda o byte do `[` de cada caixa e `markdown::alternar_tarefa` troca só o espaço ou o `x` entre os colchetes (um byte). A gravação (`leitura::alternar_tarefa`) relê o arquivo e compara com o texto que a tela mostra: se mudou por fora (sync, outro app), **não grava**, recarrega a versão nova e avisa. Grava com o mesmo `Cofre::salvar_nota` (`escrever_atomico`) do editor; a janela entre conferir e gravar é de milissegundos, como no renomear. Não passa pelo `Rascunho` (ele é do editor); o resultado é o mesmo arquivo.
- **Limites da R7b-1:** os 2 MB e o "só UTF-8" valem (a Leitura abre pelo mesmo `ler_nota`).
- **Fora da R7b-2:** rolar até o cabeçalho de `[[nota#cabeçalho]]`, backlinks, anexos que não são imagem, realce de sintaxe no código, matemática, lembrar a última escolha Editar/Ler por nota, procurar `![[imagem]]` só pelo nome.

### Desenho (R7b-3: Sync)
- **`nota-sync` como biblioteca, sem mudar `crates/` nem `src/`.** O ciclo é o `Sincronizador::ciclo` de sempre sobre o `RemotoHttp` (ureq sem TLS). Módulos novos sem Dioxus em `android/src/logica/`: `agenda` (quando rodar um ciclo, com `Instant` passado por quem chama), `ajustes` (configuração em disco), `conexao` (primeiro aparelho cria a chave, os outros a abrem; cópia do desenho de `src/sync/connect.rs` com as mensagens em português), `portao` (a trava e o `Gated`, cópia do desenho de `src/sync/gate.rs`) e `sincronia` (o estado que a tela mostra, a thread do ciclo e a ponta que a tela chama). `Servicos` ganha `sync: Sincronia`.
- **Decisão da frase (o pedido era "faça igual ao desktop, ou peça a cada abertura").** O desktop guarda a chave derivada K e o token no cofre de credenciais do sistema (Credential Manager) e **nunca** a frase. O Android não tem cofre de credenciais sem JNI/Keystore (e sem aparelho para testar JNI). Então: **a frase nunca vai para arquivo e a chave K também não: K fica só na memória do app, e a frase é pedida a cada vez que o app é aberto** (a tela diz isso; o rótulo da lista vira "Digite a frase para sincronizar" até o dono digitar). **O token é a única coisa secreta em disco**: fica em `config.json` na pasta **interna** do app (`/data/data/dev.rustidian.app/files/sync`, fora do cofre, só o app a enxerga, modo 0600). Ele sozinho não lê nota nenhuma (o servidor só guarda blobs cifrados que só a frase abre); no pior caso alguém com o token baixa blobs cifrados e o dono o revoga no servidor. A alternativa, se pedir a frase a cada abertura cansar: guardar K nessa mesma pasta interna (protegida pelo sandbox do Android e pela cifra de disco do aparelho, mas sem Keystore) ou fazer a ponte JNI com o Keystore; fica como decisão do dono depois do teste no celular.
- **Onde fica o quê.** `config.json` (endereço, nome do aparelho, token, `conectado`) e `estado.redb` (o banco do `nota-sync`) em `/data/data/<pacote>/files/sync`. Conectar de novo apaga o `estado.redb` (é cache; o estado antigo é de outro servidor); reabrir o app com a mesma conexão **não** apaga (não recomeça do zero). Desconectar apaga o token e o `estado.redb`, mantém endereço e nome, e não toca nas notas, no servidor nem na lixeira. Frase errada, token errado ou endereço ruim **não gravam nada** (nem configuração, nem banco) e voltam o app ao estado em que estava.
- **Ciclo numa thread, um por vez.** A thread é dona do `Sincronizador` (e do redb) e recebe mensagens; a tela nunca espera por ela. A `Agenda` decide: **ao abrir** (assim que a frase abre a chave), **depois de salvar** com folga de 5 s (uma sequência de gravações empurra o ciclo, nunca além de 30 s depois da primeira), **ao voltar para o app** (`visibilitychange` visível, só se o último ciclo começou há mais de 15 s) e **"Sincronizar agora"** (sempre). Pedidos que já chegaram viram um ciclo só. Depois de uma falha de rede, até 3 novas tentativas, de 60 em 60 s; depois só um novo gatilho do dono. **Não há ciclo periódico** (poupa bateria e rede; o PC o tem de 60 s). O "salvou" é visto por um contador de gravações do portão (toda gravação do app o soma) que o tique da ponte (0,6 s) confere, então nenhum ponto do app precisa avisar o sync.
- **Portão (renomear × ciclo).** Todas as gravações do app (`salvar`, nota nova, pasta nova, **renomear**, lixeira e a caixa de tarefa da Leitura) tomam um portão; o ciclo também, e o `Gated` o **solta durante cada chamada ao servidor** (até 120 s), então um servidor morto nunca congela o salvamento; o portão fica preso só nos trechos de disco (varredura, conferir o hash, escrever, mover para `.trash/`). Isso fecha o risco anotado na R7b-1 (renomear confere o nome e depois faz `rename`). Teste: preso num efeito de disco, o renomear espera; solto, os dois terminam e nada se perde.
- **Editor × sync.** O `Rascunho` guarda o hash do arquivo que abriu ou gravou por último. Ao gravar (com o portão preso), se o arquivo no disco já é outro, **o editor não pisa nele**: o texto do dono vai para `nome (conflito <aparelho> <data>).md` (o mesmo nome do `nota-sync`) e o rascunho passa a editar essa cópia; a nota mostra "Esta nota mudou em outro aparelho enquanto você escrevia…" com **Abrir a cópia**. Se o arquivo mudou para o mesmo texto do dono, não é conflito; se sumiu (apagado em outro aparelho), é recriado com o texto do dono (a edição vence a lápide, como no motor). Sem texto digitado, quando um ciclo muda o arquivo da nota aberta o editor (ou a Leitura) se relê; com texto pendente nada muda na tela e o conflito é resolvido na gravação. Risco que sobra: uma tecla digitada nos milissegundos entre o tique que decide reler e a tela se refazer.
- **Conflito do próprio sync:** o motor de sempre (a versão remota vira a nota, a local vira `(conflito ...)`; as duas se espalham). A tela lista as cópias `(conflito ...)` do cofre (nome em cima, carimbo embaixo) e tocar abre a cópia no editor; **nada é apagado**. Apagar é sempre a lixeira `.trash/` do cofre, nos dois lados.
- **Rede.** `http://` só (ureq sem TLS): funciona pela Tailscale ou na rede de casa; a tela diz isso numa linha amarela. Erros em linguagem simples (`explicar_erro`): sem rede ("confira se a Tailscale está ligada neste celular"), 401 ("desconecte e conecte de novo"), disco, estado interno, guarda de exclusão em massa (com "Permitir uma vez").
- **Telas.** `Rota::Sincronizar`, `ui/sincronizar.rs` (formulário, só a frase quando já conectado, ou estado com Sincronizar agora e Desconectar) e um rótulo no topo da lista ("Sincronizado 14:32", "2 conflitos", "Sem conexão", "Digite a frase para sincronizar"). Um número de versão do estado (`vista.rs`) é comparado a cada tique; só as telas que o leem se redesenham.
- **Testes.** 145 no gate do Android (mais 1 ignorado, o que grava os HTML dos prints). Integração em `android/src/testes_sync.rs`: `nota-servidor` de verdade na porta 0 (dev-dependency; só os testes a compilam) e celulares em pastas temporárias usando a lógica do app. Unidade: `agenda` (gatilhos e folga, sem esperar), `portao`, `ajustes`, `conexao`, `sincronia` (rótulos, erros, varredura), `rascunho` (conflito do editor) e os testes de conteúdo das telas em `prints.rs`.
- **Fora da R7b-3:** ciclo periódico, serviço em segundo plano (o ciclo só roda com o app vivo), guardar K no aparelho (veja a decisão da frase), qualquer tela para escolher conflitos lado a lado, restaurar da lixeira, mover o ciclo para um `WorkManager`.

### O que ficou de fora da R7b-1
Restaurar da lixeira (copie de `.trash`), mover ou copiar nota entre pastas, backlinks, anexos (links `[[ ]]` e imagens entraram na R7b-2), outros arquivos além de `.md` (aparecem só no gerenciador), escolher outra pasta para o cofre, serviço em segundo plano, segundo usuário ou perfil de trabalho, ícone próprio (usa o padrão do `dx`), keystore de release e `windowSoftInputMode` explícito (o `dx` não expõe; se o teclado cobrir o texto, o caminho é um `AndroidManifest` próprio em `Dioxus.toml`).

### Riscos
- Nada foi executado em aparelho. Dependem do teste do dono: a pasta `Android/data/<pacote>/files` ser criada pelo app, o Voltar do Android consumir as entradas do `pushState`, a visibilidade da WebView avisar a ida para segundo plano e o teclado não cobrir o texto.
- No Android 11 ou mais novo o app Arquivos do Google não mostra `Android/data`: o dono precisa de outro gerenciador (ou cabo no PC). O Syncthing precisa de acesso a essa pasta no aparelho dele. Se isso incomodar, a saída é uma pasta pública via SAF (outra fatia), não permissão de armazenamento amplo.
- Renomear confere o nome antes e depois faz `rename` (sem checagem atômica de "não substituir"): a janela era de milissegundos e só importava com o sync gravando o mesmo nome. **Resolvido na R7b-3:** renomear e o ciclo se revezam num portão (ver "Desenho (R7b-3)").
- R7b-3 ainda não rodou em aparelho nem contra o servidor do re-servidor (R6). Dependem do teste do dono: o `visibilitychange` disparar o ciclo ao voltar para o app, a pasta `/data/data/<pacote>/files/sync` ser gravável, o ureq alcançar o IP da Tailscale pela VPN do Android, e a frase a cada abertura ser aceitável.

## R16: assinatura das atualizações (feito; a chave pública do dono entrou em 4a4fb09)

Só a ideia veio do opensidian (SHA256SUMS assinado, chave pública no app); o código é nosso e do zero. **Não existe auto-update nem rede nova**: é só a conferência local do que o dono baixou.

**Desenho.** O release tem `SHA256SUMS` (formato do `sha256sum`) e `SHA256SUMS.sig` (assinatura ed25519 da lista, texto fixo `rustidian-release-v1\n` + a lista, em hexadecimal). O app embute só a chave pública (`src/atualizacao/chave-publica.txt`, `include_str!`; em 01/12/2026 já tem a chave do dono, desde 4a4fb09). O módulo `src/atualizacao.rs` serve ao app e ao `xtask` (incluído por `#[path]`), então quem assina e quem confere usam o mesmo formato.
- **Crate:** `ed25519-dalek` 2.2 (BSD-3-Clause, compatível com MIT; Rust puro, assina e verifica, do RustCrypto/dalek, a mais usada), com `default-features = false`; `sha2` já estava no lock. Fica de fora a `minisign-verify` (só verifica, e não teríamos o `minisign` para assinar).
- **`cargo xtask release --dir PASTA [--chave ARQUIVO]`:** gera `SHA256SUMS` de todos os arquivos da pasta e assina. A chave vem de `--chave` ou do CAMINHO em `RUSTIDIAN_CHAVE_PRIVADA` (nunca a chave em argumento ou variável). Sem chave: o release sai, avisa em voz alta e apaga qualquer `.sig` velho. Recusa uma chave que não seja a par da pública embutida, e confere o resultado do mesmo jeito que o app.
- **`cargo xtask package-linux ... [--chave ARQUIVO]`:** põe `SHA256SUMS` (+ `.sig`) dentro do tar.gz, cobrindo todos os arquivos do pacote.
- **`rustidian --install`:** antes de copiar qualquer coisa confere a assinatura e o hash de todos os arquivos da pasta do pacote, e recusa arquivo que esteja na pasta mas não na lista (ninguém planta um arquivo que o instalador copiaria), link simbólico, caminho com `..`. Falhou: mensagem em pt-BR, exit 2, nada instalado. `--sem-assinatura` (só desenvolvedor) pula a conferência e avisa.
- **`rustidian --verificar PASTA_OU_ARQUIVO`:** confere um download (a lista assinada fica na mesma pasta) sem instalar nada; funciona no Windows também. Não criei `--atualizar`: o app não extrai tar.gz nem baixa nada, então "atualizar" seria só instalar; o caminho é verificar → extrair → `./rustidian --install` (que confere de novo).
- **Limites conhecidos:** a assinatura não carrega número de versão, então um pacote antigo (assinado) ainda passa (sem proteção contra voltar de versão); trocar a chave invalida tudo que já saiu (`chave-nova` exige `--trocar` quando já há chave embutida). Os pacotes feitos pelo CI não têm a chave privada e saem sem assinatura: até existir um segredo no Actions (decisão do dono), o tar.gz do CI só instala com `--sem-assinatura`, ou o dono assina o pacote no PC.

**Passo a passo do dono (ele roda; nenhuma chave real foi gerada):**
1. Escolher uma pasta FORA do repositório para a chave, por exemplo `C:\Users\<voce>\.rustidian\assinatura.chave` (a pasta precisa existir).
2. No repositório: `cargo xtask chave-nova C:\Users\<voce>\.rustidian\assinatura.chave`. Ele escreve a privada nesse arquivo (e não imprime) e troca a linha de `src/atualizacao/chave-publica.txt`.
3. Guardar uma cópia da privada num lugar seguro (gerenciador de senhas ou pen drive). Se perder, é preciso gerar outra chave e publicar um app novo; se vazar, qualquer um assina por ele.
4. Fazer commit só de `src/atualizacao/chave-publica.txt` e recompilar o app (a chave é embutida na compilação).
5. A cada release: `cargo xtask release --dir <pasta dos arquivos do release> --chave C:\Users\<voce>\.rustidian\assinatura.chave`, e publicar `SHA256SUMS` e `SHA256SUMS.sig` junto. Para o pacote portátil assinado: `cargo xtask package-linux --binary ... --output ... --chave <arquivo>`.
6. Quem baixa: `rustidian --verificar <pasta dos downloads>` antes de instalar.

## Quadro estilo Heptabase (H1–H3)

O dono quer o quadro como no Heptabase: um lugar de **organizar** as notas, não só de desenhar. Só a ideia vem de fora; o código é nosso. O formato continua JSON Canvas 1.0 puro (o Obsidian abre o mesmo arquivo): o que o app grava a mais são campos opcionais e ignoráveis (`rustidianCollapsed`, `rustidianHeight`), e os campos desconhecidos seguem preservados como no R14.

- **H1 (feito):** nota = cartão vivo (mostra, rola e edita a nota de verdade, um `Document` só), recolher/expandir, trazer notas por arrastar do explorador e pela Biblioteca, abrir a nota no outro painel. Detalhes na linha H1 da tabela de fatias.
- **H2 (código em `canvas_section.rs` e `canvas_mini.rs`; ver `QUADRO-H2H3.md`):** *onde esta nota aparece* (índice dos quadros que citam cada nota e uma seção no painel de links da nota, em andamento em outra frente), seções melhores (cartão mostra e edita só um trecho: `subpath` por cabeçalho), **quadro dentro de quadro** (cartão de `.canvas` que abre e mostra o quadro menor) e (feito no H2b) atualizar o `file` dos cartões quando a nota é renomeada ou movida pelo app.
- **H3 (código em `canvas_layout.rs`; ver `QUADRO-H2H3.md`):** *organizar sozinho*: alinhar, espaçar e distribuir os cartões, e arrumar em mapa mental a partir de um cartão; etiquetas e cores com **filtro** (mostrar só os cartões de uma cor ou etiqueta).

## UX v1: interface e editor (branch `ux-v1`, 22/11/2026)

O objetivo era escrever nota sem atrito no Windows, com a interface toda em português e o estado da nota à vista. Nada foi reescrito, e não entrou dependência nova. O formato dos `.md` não mudou, e os atalhos antigos continuam iguais. Tudo foi conferido sem janela, pelo `egui_kittest`.

**O que entrou**
- **Editor** (atalhos do Obsidian que faltavam; todos estavam livres no código):
  - Alt+↑/↓ move a linha ou as linhas selecionadas;
  - Shift+Alt+↑/↓ duplica a linha;
  - Ctrl+L cria, marca e desmarca a tarefa.

  Cada um é um passo de desfazer, e todos ficam de fora com vários cursores. Fechar pares, envolver a seleção ao digitar `*` `_` etc. e recuar a lista com Tab **já existiam**: o ponto de partida do pedido estava desatualizado nisso.
- **Título:** o nome da nota não aparece duas vezes quando ela abre com `# Nome`.
- **Navegação:**
  - Ctrl+Alt+clique na busca ou no explorador abre a nota no outro painel;
  - "tema" na paleta acha "Alternar tema claro/escuro" e não traz mais a Lixeira;
  - a paleta marca o item que o Enter vai rodar.
- **Busca:**
  - cada resultado mostra a pasta e o trecho com o termo destacado;
  - a barra do explorador some durante a busca;
  - passar o mouse num resultado mostra os cliques com Ctrl e Ctrl+Alt.
- **Estado da nota:**
  - "Não salvo" na cor de alerta, ou em destaque de erro quando a gravação falhou;
  - "<nota> salvo" sai do rodapé quando a nota muda de novo;
  - o aviso de erro foi para o canto de baixo, sem cobrir a barra da nota, e sem o código "(os error 5)";
  - "Salvar uma cópia…" ganhou cara de botão.
- **Histórico:**
  - "Restaurar" é o botão principal;
  - "Apagar do histórico…" fica em vermelho;
  - o diálogo tem título.
- **Português:**
  - contagens com plural certo ("1 menção com link", "4 notas");
  - "Sem título";
  - "Paleta de cores" e "Verde-azulado";
  - "Criar link" e "Inserir link".
- **Acabamento:**
  - o sublinhado do link fica na base da fonte (patch no `vendor/epaint`, registrado em `vendor/UPSTREAM.md`);
  - o tachado da tarefa não pega mais a marca escondida;
  - a seta das menções sem link agora é desenhada;
  - a aba do painel ativo ganha um traço de destaque.

**Como foi conferido**
- **Linha de base:** as 13 telas do pedido em 1280×800 e 1920×1080, claro e escuro, mais as 6 tarefas de uso. Ficam em `src/app/gui_tests/ux.rs` (`ux_telas`, `ux_tarefas`, `ux_medir`, todos `#[ignore]`).
- **Testes de tela dos recursos novos:** `src/app/gui_tests/editor_ux.rs` (6), com teclas reais e bytes conferidos no disco.
- **Críticos:** duas rodadas, cada uma com subagentes novos:
  - o visual só via as capturas;
  - o de uso via as sequências de telas e as contagens.

  A lista única de defeitos, com o motivo de cada recusa, está em `docs/bruno/UX-V1-DEFEITOS.md`. As sugestões, não aplicadas, estão em `docs/bruno/UX-SUGESTOES.md`.
- **Comparação:** não houve capturas do Obsidian para comparar ("crítico sem referência").

**Teclas e cliques nas 6 tarefas (antes → depois)**

| Tarefa | Teclas | Caracteres | Cliques | Telas intermediárias |
|---|---|---|---|---|
| 1. Criar nota com título e 3 itens | 5 → 5 | 31 → 31 | 0 → 0 | 2 → 2 |
| 2. Ligar com `[[...]]` e seguir | 9 → 9 | 20 → 20 | 0 → 0 | 3 → 3 |
| 3. Achar pela busca e abrir no outro painel | 8 → 5 | 23 → 6 | 1 → 1 | 3 → 2 |
| 4. Corrigir uma palavra pelo corretor | 3 → 3 | 7 → 7 | 2 → 2 | 2 → 2 |
| 5. Desfazer exclusão grande e restaurar versão | 11 → 11 | 14 → 14 | 2 → 2 | 5 → 5 |
| 6. Trocar o tema e voltar | 6 → 6 (**falhava**) | 8 → 8 | 0 → 0 | 2 → 2 |

**Desempenho:** a UX v1 não piorou nada (antes × depois nas mesmas condições). O cofre de 10.000 notas abre em 0,15–0,29 s em release (meta: 2 s). **A digitação numa nota de 5.000 linhas não cumpre a meta de 16 ms, nem antes nem depois:** 73–86 ms de média em release. É problema anterior, que pede uma frente própria. Números em `UX-V1-DEFEITOS.md`.

**Rodadas 3 a 10 (o dono pediu "+8 rodadas")**

Mesmo ciclo em cada rodada: corrigir, rodar `fmt`, `clippy` e `test`, fazer commits pequenos, capturar de novo e chamar dois críticos novos, sem a lista anterior. Ao todo foram 63 commits. O que entrou:

- **Editor:**
  - Alt+Enter segue o link na mesma aba (estava livre no código);
  - o texto selecionado fica na cor do texto, não na de link;
  - o tachado da tarefa não pega o espaço;
  - com vários cursores, o principal não pisca, como os extras.
- **Corretor:**
  - o menu numa palavra errada ficou curto: título "Sugestões", sugestões em negrito e "Formatar e mais" num submenu;
  - um texto em outra língua não fica todo sublinhado (cofre de exemplo).
- **Links e busca:**
  - "Abrir no outro painel" no botão direito da busca e da árvore;
  - o trecho da busca mostra todas as ocorrências destacadas, sem `[[ ]]` nem `[ ]`;
  - as notas com o termo no nome vêm primeiro;
  - "Criar link" fica embaixo do trecho da menção (teste de não sobreposição);
  - as abas do painel direito cabem numa linha (com teste).
- **Paleta:**
  - o atalho aparece legível na linha escolhida;
  - os casamentos por letras soltas do nome em inglês vêm depois;
  - com a busca vazia, os comandos usados por último vêm primeiro: repetir é Ctrl+P, Enter (com teste).
- **Histórico:**
  - "Versões da nota (restaurar)" vem primeiro;
  - restaurar fecha a janela e avisa na barra de status;
  - a versão mais recente é marcada;
  - "Dar nome à versão";
  - as opções de ver não competem com "Restaurar".
- **Estado e avisos:**
  - "Salvando…" com o salvamento automático;
  - a falha ao salvar diz qual nota, que o texto continua aberto e o motivo, em tom de alerta;
  - a barra de status mostra os nomes sem `.md`.
- **Visual:**
  - cores de erro e de aviso legíveis nos dois temas;
  - texto secundário com 5:1 ou mais;
  - cores de código do tema claro com contraste;
  - Configurações nas cores da paleta;
  - janelas um tom acima do editor no escuro;
  - barra de rolagem discreta em repouso;
  - seletor Nota/Quadro/Lista com o modo atual marcado nos dois painéis.

**Notas dos críticos** (visual; fluidez das 6 tarefas, de 0 a 10)

| Rodada | Visual | 1 criar | 2 link | 3 busca | 4 corretor | 5 histórico | 6 tema |
|---|---|---|---|---|---|---|---|
| 3 | 6,5 | | | | | | |
| 4 | 7 | | | | | | |
| 5 | 6 | 9 | 8 | 6 | 8 | 7 | 8 |
| 6 | 7 | 9 | 8 | 7 | 6 | 6 | 8 |
| 7 | 7 | 9 | 8 | 7 | 7 | 6 | 8 |
| 8 | 7 | 9 | 8 | 8 | 7 | 6 | 9 |
| 9 | 7 | 9 | 8 | 8 | 7 | 5 | 7 |
| 10 | 7 | 9 | 8 | 8 | 7 | 6 | 9 |

A rodada 5 caiu para 6 por uma regressão minha ("Criar link" cobria o trecho), corrigida com teste na rodada 6. Outras duas correções de layout causaram defeito na rodada seguinte, e as duas foram desfeitas ou corrigidas em seguida. Nenhum crítico achou defeito grave desde a rodada 4. A contagem de teclas e cliques das tarefas não mudou desde a rodada 2. As capturas de cada rodada estão em `C:/dev/_wt/prints-ux/r3` … `r10`.

**O que ficou aberto** (com motivo, no `UX-V1-DEFEITOS.md`)
- **Pedem frente própria:**
  - leitura e edição desenham a nota de formas diferentes (são dois desenhistas, e igualar é reescrever um deles);
  - um padrão único para "selecionado" em abas, listas e seleção;
  - recuo na quebra de linha da tarefa;
  - enxugar a janela do histórico;
  - a digitação em nota grande (problema anterior, 73–86 ms por quadro).
- **Decisão do dono (H2b):** o seletor Nota/Quadro/Lista em toda nota, que aperta o cabeçalho na tela dividida.
- **Recusados com motivo:**
  - "cafe" está no dicionário pt_BR;
  - o Ctrl+Z devolve a seleção, como no VS Code e no Obsidian;
  - "Galhos do desfazer" é o nome da H3, dado pelo dono;
  - os nomes próprios das paletas;
  - tamanhos em bytes no histórico (a versão só guarda bytes, e "caracteres" sairia errado);
  - a posição do menu de contexto (é do egui).
- **Testes instáveis:** falham uma vez em algumas rodadas sob carga e passam quando rodados de novo. A UX v1 não tocou nenhuma das áreas:
  - `tests/folder_move_behavior.rs` (mover pasta);
  - `historico_h3h4::desfazer_e_digitar_outra_coisa…` (espera do diálogo).

## O que depende do dono
- **R6:** login no Google pelo `rclone config` (no re-servidor, com o navegador do PC), e criar e guardar as duas senhas.
- **R7:** ok para instalar o Android SDK e o NDK (~5–8 GB) no PC; instalar o APK no celular.
- Escolher a frase-senha do cofre (só ele digita).
- **R16:** a chave já foi gerada (4a4fb09). Falta decidir se o Actions ganha um segredo para assinar o pacote do CI.

## Contribuir com o original (MasihMoafi/rustidian)

Um fork só: este. Há dois tipos de branch.
- **`main` (nosso produto):** Windows, criptografia, sync, Android e backup. O que é pessoal (servidor do Bruno, rclone) fica aqui e não sobe para o original.
- **`upstream/<assunto>`:** correções gerais que servem a todos, como a imagem remota opcional, o histórico configurável, o suporte a Windows e os testes em Rust. Cada uma nasce do `main` do original (`git remote add original https://github.com/MasihMoafi/rustidian`), tem um commit limpo em inglês e vira Pull Request no original. **Abrir PR é publicar: só com o ok do dono para cada um.**
- **Puxar novidades do original:** `git fetch original && git merge original/main` no nosso `main`, com o gate rodando depois. Quanto mais o nosso código ficar em crates separadas e atrás de `cfg`, menos conflito.

## R18: correções vindas do original (guardado para depois, 25/11/2026)

Comparação completa em `docs/bruno/UPSTREAM-2026-11-25.md` (upstream/main 6b13e20, 16 commits). **Não fazer merge**: dá 30 conflitos e quase tudo é Linux, empacotamento, voz ou testes em Python. A regra "puxar novidades por merge" da seção anterior deixa de valer: daqui em diante, só cherry-pick do que nos serve.

Pendente, num ramo `upstream-sync`, um commit por peça, com fmt + clippy + test e a origem citada (MIT):
1. **SVG blindado** (`src/svg_loader.rs` + testes do original): limite de tamanho e de pixels, sem DTD, cache e threads fixas. O nosso abre uma thread por SVG, sem limite, e um SVG "bomba" vindo do sync trava o app. Falta `resvg = "=0.45.1"` direto no Cargo.toml.
2. **`keep_guests`**: arquivo aberto de fora do cofre perde a permissão de salvar quando o cofre é reindexado (`src/app.rs`, ramo da reindexação). Escrever um teste que reproduz antes de corrigir.
3. **Fonte validada** (`validated_font` + `is_parseable` em `vendor/epaint`): fonte do sistema que não abre cai na padrão.

Opcional depois: link para dia que não existe cria a nota do dia (`linked_daily_date`); grafo com filtros por autor, tipo e pasta. Mensagens novas do original vêm em inglês: traduzir.
