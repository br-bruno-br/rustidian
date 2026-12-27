# Plano U27B: o resto do original, medições abaixo dele, README com vídeo e arte, desenho editável

Pedido do dono (2026-12-27):
- tudo o que o original tem e nós não;
- medições: velocidade do app, comparação com o Obsidian, números do projeto e comparação com o Rustidian original, **com o nosso abaixo dele**;
- README com vídeos curtos, arte de capa e telas bem elaboradas, mostrando a simplicidade de usar e a quantidade de ferramentas;
- desenho do Excalidraw: **edição completa**.

As regras do PLANO-U27 continuam valendo:
- sala limpa: ninguém lê `upstream/*`, e o original só entra como binário compilado para medir;
- nenhuma dependência nova sem licença registrada;
- os `.md` não mudam de formato;
- nenhum atalho existente muda;
- textos da interface pelo `src/i18n.rs`, em pt-BR;
- nada abre janela no PC do dono: testes e capturas só com egui_kittest;
- compilar e testar **só no CI na nuvem**, porque o PC do dono está ocupado; local, só `cargo fmt`;
- `gh` sempre com `-R br-bruno-br/rustidian`.

## Frente G1: o que falta do original (P)

Branch `u27b-g1`.
- **Selecionar tabela inteira:** item no menu da tabela.
- **Ir ao título anterior e ao seguinte:** dois comandos na paleta, sem atalho novo.
- **Nota inicial configurável:** nas Preferências, "Ao abrir o cofre", com as opções a última sessão (o padrão de hoje) ou uma nota escolhida. A nota que não existe cai no padrão, com aviso.
- **Nome longo cortado no meio no explorador:** mantém o começo e o final (a extensão e o número), com "…" no meio e o nome inteiro na dica.
- **Renomear fora da thread da tela:** o plano de links e a gravação rodam numa thread, com o molde `mpsc` e `request_repaint` do histórico. A tela mostra "Atualizando links… N de M". Enquanto roda, as abas afetadas ficam só leitura.
- **Testes:** um teste de tela por item. Renomear em cofre de 2000 notas não pode bloquear nenhum quadro por mais de 50 ms.

## Frente G2: desempenho e medições (o nosso abaixo do original)

A medição de 2026-11-29 (`MEDICAO-ORIGINAL-X-NOSSO.md`) mostrou o nosso mais rápido para abrir o cofre (−94%) e o índice de backlinks (−75%). Mostrou também o nosso **mais lento no editor**:
- digitando: +14% a +79%;
- parado: +180% a +310%;
- nota de 562 KB: +67% digitando e +254% parado.

Para a comparação mostrar o nosso abaixo, primeiro é preciso otimizar.

- **G2a, quadro parado.** Quadro sem entrada e sem mudança não refaz o layout, o realce, a análise de Markdown nem as decorações. Cache por revisão do documento, largura e tema. Achar o custo com o `editor_benchmark` (perfil por etapa) antes de mexer.
- **G2b, digitando.** Refazer só o bloco editado (layout incremental por parágrafo ou bloco), não a nota inteira.
- **G2c, workflow `medicoes.yml`** (manual e em `readme-*`):
  - compila no Ubuntu os exemplos de benchmark do nosso e do original (b13bc9d, só compilando e rodando o binário, sem ler o código);
  - 5 rodadas intercaladas;
  - gera `docs/images/readme/medicoes/*.svg` (gráficos de barras, nosso × original) e `medicoes.json`.
  - Também mede: abrir 5000 notas, buscar, digitar em nota grande, memória de pico, tamanho do binário e do instalador.
- **Obsidian:** tamanho do instalador e memória ao abrir, de fontes públicas com data e link, numa tabela marcada "fonte externa", nunca misturada com o que medimos.
- **Números do projeto:** quantidade de testes, linhas de Rust, plataformas e tamanho do binário, gerados pelo mesmo workflow.
- **Pronto quando:** em todas as linhas do editor, a mediana do nosso fica abaixo da do original no CI. Se alguma linha não chegar, o README mostra o número verdadeiro: **não maquiar**.

## Frente G3: README com vídeo, arte e telas elaboradas

Branch `readme-v2`. O logo fica como está.
- **Vídeos curtos:**
  - um teste `#[ignore]` grava sequências de quadros com egui_kittest, e o CI monta MP4 e GIF com `ffmpeg` (só no runner, não entra no app);
  - cenas: digitar Markdown virando tela; trocar as 8 paletas; abrir o grafo; buscar no cofre; Ctrl+O; desenho sendo editado (depois da G4);
  - cada vídeo com até 12 s e GIF com até 4 MB.
- **Arte de capa:** faixa em SVG feita à mão (camadas de notas, links e o logo atual), em versão clara e escura com `<picture>`.
- **Telas elaboradas:** composições montadas no CI a partir das capturas:
  - "Simples de usar": três passos grandes, abrir pasta, escrever e ver;
  - "Muitas ferramentas": um mosaico com grafo, quadro, tarefas, calendário, Dataview, desenho, histórico e terminal, com legendas.
- **Medições** da G2 com os gráficos e **números do projeto**.
- PT e EN.

## Frente G4: Excalidraw, edição completa

Segue `docs/bruno/EXCALIDRAW-PLANO.md` (9f em diante) e os erros E1–E15 que não podemos repetir.

**Decisões 1–5 do plano**, aplicando as recomendações dele (o dono pode trocar):
1. traço limpo agora, com opção de traço à mão depois;
2. gravar no mesmo formato que veio (comprimido continua comprimido);
3. `raw` nunca troca o valor da chave;
4. a fonte da interface agora, e a Excalifont depois com a licença conferida;
5. desenho novo pela paleta e pelo menu do explorador, sem atalho global.

**Fatias:**
- **G4a (9f), codec de escrita.**
  - Compressor LZ-String igual ao do JavaScript, conferido contra amostras geradas pelo `lz-string` do Node no CI.
  - Regravação mínima, que troca só o bloco e mantém o resto byte a byte.
  - `## Text Elements` em dia; `version`, `versionNonce` e `updated` carimbados.
  - Sem mudança, não grava.
- **G4b, editar o básico:** selecionar, mover, redimensionar, girar, apagar, duplicar, camadas, alinhar, distribuir e espelhar. Desfazer guarda só o que mudou. Grava ao fim do gesto.
- **G4c, criar:** retângulo, elipse, losango, linha, seta, texto, lápis, imagem (arquivo do cofre e `## Embedded Files`), e "Novo desenho".
- **G4d, estilo e ligações:**
  - setas presas às formas, com rótulo, que seguem quando a forma se move;
  - grupos;
  - texto dentro da forma;
  - curvas;
  - cor, traço, preenchimento e opacidade.
- **G4e, extras:** laço, busca no desenho, minimapa, biblioteca de formas e link em elemento.

**Atualização (2026-12-27):** o dono não vai mandar amostra do Obsidian e pediu que montemos a nossa. A G4a cria `tests/fixtures/excalidraw/amostra-completa*.excalidraw.md` pela especificação, com as suposições listadas em `AMOSTRA.md`. Com a ida e volta verde nessa amostra, a gravação fica **ligada por padrão**. A segurança vem do histórico de versões (qualquer gravação ruim volta pelo histórico da nota) e da regra "sem mudança, não grava". A opção continua existindo para desligar.

**Trava de segurança (texto original, substituído pela atualização acima):** até o dono mandar a amostra, **a gravação fica atrás de uma opção desligada**, "Editar desenhos (experimental)". Com a opção desligada, o desenho continua só para ver. A edição em memória, o desfazer e a exportação funcionam, mas Ctrl+S e o autosave não gravam o bloco.

**Amostra pedida ao dono** (checklist do EXCALIDRAW-PLANO, seção 6):
- um desenho feito no Obsidian com caixa com texto, texto solto, seta presa a duas caixas, traço de lápis, imagem colada, link num elemento e um elemento apagado;
- o `data.json` do plugin;
- a versão do plugin.

Com a amostra, roda a ida e volta numa cópia do cofre, e só depois a opção pode ficar ligada por padrão.

## Orquestração

- **Ondas:**
  - onda 1, em paralelo: G1, G2a/G2b e G4a. Arquivos separados: o editor fica com a G2, e `src/excalidraw/` com a G4. G1 toca `app.rs` só nos pontos que listar.
  - onda 2: G4b e G4c, depois G4d e G4e, em sequência, porque é o mesmo módulo.
  - onda 3: G2c, as medições, depois que a G2a/b estiver na main.
  - onda 4: G3, o README, quando G2c e G4c estiverem prontas, para os vídeos mostrarem a edição.
- **Executores:** Sonnet, em worktrees `C:/dev/_wt/u27b-*`, que codam **sem compilar**. O orquestrador revisa o diff, commita e manda o CI na nuvem compilar e testar.
- **Verificador:** independente, com contexto limpo, em cada frente. Na G4, a lente principal é "o arquivo continua aberto no Obsidian sem perder nada"; na G2, "o número é real e reproduzível".
- **Main:** só com CI verde (Rust checks e Windows), em micro commits com push.

## Riscos

- G2 pode não alcançar o original em todas as linhas. O README mostra a verdade, com a explicação.
- G4 é grande, com várias rodadas. Nada grava no cofre do dono sem a opção ligada por ele.
- Os vídeos dependem de `ffmpeg` no runner do Ubuntu (já vem instalado). O app não ganha dependência.
