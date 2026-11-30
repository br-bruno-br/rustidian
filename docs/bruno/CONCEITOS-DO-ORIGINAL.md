# Conceitos do original, feitos do nosso jeito

Pedido do dono (29/11/2026): trazer para o Rustidian o que o original (MasihMoafi/rustidian, MIT)
tem e nós não, **só o conceito, sem copiar código**. Cada item é escrito do zero, com testes
nossos, em mini commits, na branch `conceitos-original` (worktree `C:/dev/_wt/rustidian-conceitos`).
Sem merge na main sem o dono pedir.

## Regras do loop

- Um item por disparo. Sala limpa: o executor recebe só a descrição do comportamento, escrita
  por nós; não lê o código do original (`upstream/*`).
- Antes de qualquer correção, um teste que reproduz o defeito (e falha sem a correção).
- Barreira por item: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test --bin rustidian` e `cargo test --lib` (`CARGO_TARGET_DIR=C:/dev/_wt/target-ux`,
  `CARGO_BUILD_JOBS=1`, uma compilação por vez). `tests/folder_move_behavior.rs` é instável
  e anterior; `canvas::autosave_grava_o_quadro_sem_ctrl_s` falha às vezes sob carga (passa sozinho).
- Commits como br-bruno-br (`git -c user.name=... -c user.email=...`): não há identidade
  global do git nesta máquina (o dono removeu a `probe` que um teste deixou no `.git/config`).
- Nenhuma dependência nova sem licença conferida e registrada em `THIRD_PARTY_NOTICES`.
  Texto novo da interface pelo `src/i18n.rs`, em pt-BR. Cofre compatível com o Obsidian.
- Frentes em paralelo: cada item numa worktree e branch próprias, criadas de `conceitos-original`, com o `target-ux` compartilhado (o lock do cargo garante uma compilação por vez). Ao aprovar, os commits vão para `conceitos-original` e a worktree extra é removida.
- Parar quando não houver item pendente, ou quando o próximo precisar de decisão do dono.

## Itens

| # | item | estado | commits |
|---|---|---|---|
| 1 | SVG blindado: limites de tamanho e de pixels, sem DTD/entidades, poucas threads fixas | **feito** (antes: 1 thread por SVG, sem limites; entidades simples do Illustrator seguem aceitas) | ddb53b1, be20bf0, 83c02cc |
| 2 | Arquivo de fora do cofre continua salvável depois de reindexar o cofre | **feito** (a releitura automática ao abrir já perdia o convidado) | 829bb50 |
| 3 | Fonte do sistema que não abre cai na fonte padrão | **feito** (antes derrubava o app; patch `FontData::check`) | 7559a4f, 4ae4ccc |
| M | Medir qual é mais rápido, o original ou o nosso | **feito, com ressalva**: o original de hoje não compila no Windows (`terminal.rs` só Unix); medido contra a base comum de 28/10. Cofre ~17× mais rápido, editor +45 a 80% ao digitar e ~3,5× parado. Ver `MEDICAO-ORIGINAL-X-NOSSO.md` | af38043 |
| 4 | Quebra de linha dentro de célula de tabela (Shift+Enter, `<br>` no arquivo) | **feito** (antes o Shift+Enter só tirava o foco) | c572bc1, f794b9b |
| 5 | Links de saída contam também `[texto](nota.md)` | **feito** (o índice já resolvia quase tudo; faltavam o painel de saída, as definições `[ref]:` e o formato ao renomear) | 742cc29, 5629dde, 9d76e4b, ef49824 |
| 6 | Link para um dia que não existe cria a nota diária (com o modelo do dono) | **feito** (só com `.obsidian/daily-notes.json`; sem ele o link quebrado segue como antes) | 3773fa0, 2828750 |
| 7 | Conflito: arquivo mudou fora do app durante a edição → salvar a minha como cópia ou sobrescrever | **feito** (antes só o erro cru e o autosave travado) | 4913abf, 0d84120 |
| 8 | Filtros no grafo (autor, tipo, pasta; seleção múltipla com busca), sem perder `[[links]]` das propriedades | **feito** (o grafo pulava o front matter; agora `autor: "[[Fulano]]"` vira aresta; filtros salvos por cofre) | fb3fe4a, 8e785da |
| 9 | Desenho Excalidraw (`.excalidraw.md` do plugin do Obsidian): primeiro testar com um desenho feito no Obsidian do dono; não regravar a cada traço | aprovado pelo dono (29/11) | |
| 10 | Recursos novos nossos: o dono escolheu os 12 abaixo (29/11), a partir do levantamento do que já existe | escolhidos | |
| 11 | Notas recentes (Ctrl+O com busca vazia e comando "Abrir nota recente") | **feito** (lista no estado do cofre; o app não mexe no workspace.json) | d47c7c4, 2bedbfd |
| 12 | Meta de palavras do dia na barra de status | **feito** (pendente: no escuro a parte vazia da barrinha quase some; não há cor de sucesso no tema) | 5151fef, c957426 |
| 13 | Modo foco: esconde painéis e abas, linha atual no meio (máquina de escrever) | **feito** (comando da paleta, sem atalho; Esc sai quando nada mais o usa) | 561878d, da82bad |
| 14 | Dobrar itens de lista com os subitens (como já dobra seção) | **feito** | 2945e43, 24cd026 |
| 15 | Menu "/" de blocos no começo da linha (título, listas, tarefa, tabela, código, citação) | **feito** (popup sempre dentro do editor, com rolagem) | e1e8d0f, f11c2d4, 64a34c8 |
| 16 | Calendário das notas diárias no painel lateral (marca os dias; clicar abre/cria) | **feito** (aba só com ícone no painel direito; o Vault ganhou um contador de revisão para o cache dos dias) | b71421a, 7e5c5db, 6070ac0 |
| 17 | Tarefas com data (`📅 AAAA-MM-DD`, formato do plugin Tasks), painel de atrasadas/hoje, aviso do Windows | **feito** (vista pela paleta, sem atalho; aviso por balão do Windows com o `windows-sys` já existente, desligado por padrão; o balão não foi visto na tela) | a8144d4, 8366122 |
| 18 | Substituir no cofre inteiro, com prévia e desfazer | **feito** (painel de busca, um termo; nunca sobrescreve nota mudada fora; desfazer em lote só na sessão) | 5e2bd28, b004d65, 4020d21, 86e5e19 |
| 19 | Arrastar blocos com o mouse (parágrafo, item de lista) | **feito** (alça 10×16 na margem; na margem estreita fica no lugar da seta de dobra, e um clique sem arrastar ainda dobra) | d6ee7d8, 8007982, b54875c |
| 20 | Exportar nota em HTML e PDF (imagens e tabelas) | **feito** (HTML próprio sobre os eventos do pulldown, sem crate novo; PDF pelo Edge headless do Windows) | 4e3c138, d295ff8, a89e156 |
| 21 | Atalhos configuráveis nas configurações (sem quebrar os atuais; conflito avisado) | **feito** (o personalizado substitui o padrão; guardados por cofre na sessão; reservados do editor; Ctrl+Alt que escreve caractere pelo AltGr não dispara) | 5ef58ee, 3d133d4, 9f772c1 |
| 22 | Captura rápida: atalho global do Windows abre janelinha para anotar (diária ou caixa de entrada). Atalho livre conferido; dependência só com licença registrada | **feito** (Ctrl+Alt+Shift+Espaço, desligada por padrão; `RegisterHotKey` pelo `windows-sys` já existente; não verificado na tela: vir à frente com o app minimizado) | fd3c6d1, 4295cb1, 23bf136 |
| opc | Itálico verdadeiro, paletas novas, larguras de aba compactas | opcionais, sem pedido | |
| não | Voz e ditado (Linux/Python), chat de agentes (PTY Linux), README/empacotamento | recusado pelo relatório | |

## Situação em 30/11, 13h30

- Feitos todos os itens, menos o 9 (Excalidraw), que precisa de um desenho `.excalidraw.md` feito no Obsidian do dono.
- Última bateria (23bf136): fmt, clippy, 580 testes do app, 428 da lib e `spacing_scale` passando. A suíte de integração (`cargo test --tests`) passou em 9f772c1 (antes da captura rápida); com a captura rodou depois do `cargo clean`: todos os testes de integração passaram. No mesmo `cargo test --tests`, o teste de tela `calendario::clique_no_dia_vazio_cria_a_pasta_das_diarias_quando_nao_existe` falhou uma vez sob carga (a suíte levou 728 s, com outra compilação ao lado) e passou 3 de 3 sozinho: instável sob carga, como o do autosave do quadro.
