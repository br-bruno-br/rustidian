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
  e anterior.
- Commits como br-bruno-br (`git -c user.name=... -c user.email=...`): não há identidade
  global do git nesta máquina (o dono removeu a `probe` que um teste deixou no `.git/config`).
- Nenhuma dependência nova sem licença conferida e registrada em `THIRD_PARTY_NOTICES`.
  Texto novo da interface pelo `src/i18n.rs`, em pt-BR. Cofre compatível com o Obsidian.
- Frentes em paralelo: cada item numa worktree e branch próprias, criadas de `conceitos-original`, com o `target-ux` compartilhado (o lock do cargo garante uma compilação por vez). Ao aprovar, os commits vão para `conceitos-original` e a worktree extra é removida.
- Parar quando não houver item pendente, ou quando o próximo precisar de decisão do dono.

## Itens

| # | item | estado | commits |
|---|---|---|---|
| 1 | SVG blindado: limites de tamanho e de pixels, sem DTD/entidades, poucas threads fixas | em andamento | |
| 2 | Arquivo de fora do cofre continua salvável depois de reindexar o cofre | em andamento (worktree `rustidian-conceitos-convidado`, branch `conceitos-convidado`) | |
| 3 | Fonte do sistema que não abre cai na fonte padrão | em andamento (worktree `rustidian-conceitos-fonte`, branch `conceitos-fonte`) | |
| M | Medir qual é mais rápido, o original ou o nosso (pedido do dono): mesmo cofre e mesma máquina, sem abrir janela. Tempo por quadro ao digitar em nota grande (`examples/editor_benchmark`, que os dois têm), tempo para abrir e indexar um cofre grande, memória. Original compilado numa worktree à parte, só para rodar, sem ler o código. Fazer depois dos 3 primeiros itens | pendente | |
| 4 | Quebra de linha dentro de célula de tabela (Shift+Enter, `<br>` no arquivo) | em andamento (worktree `rustidian-conceitos-tabela`) | |
| 5 | Links de saída contam também `[texto](nota.md)` | pendente: depois do item 2 (mesmos arquivos) | |
| 6 | Link para um dia que não existe cria a nota diária (com o modelo do dono) | aprovado pelo dono (29/11) | |
| 7 | Conflito: arquivo mudou fora do app durante a edição → salvar a minha como cópia ou sobrescrever | aprovado pelo dono (29/11) | |
| 8 | Filtros no grafo (autor, tipo, pasta; seleção múltipla com busca), sem perder `[[links]]` das propriedades | aprovado pelo dono (29/11) | |
| 9 | Desenho Excalidraw (`.excalidraw.md` do plugin do Obsidian): primeiro testar com um desenho feito no Obsidian do dono; não regravar a cada traço | aprovado pelo dono (29/11) | |
| 10 | Recursos novos nossos (pedido do dono: "pensar em alguns recursos a mais"): propor uma lista curta ao dono, ele escolhe | a propor | |
| opc | Itálico verdadeiro, paletas novas, larguras de aba compactas | opcionais, sem pedido | |
| não | Voz e ditado (Linux/Python), chat de agentes (PTY Linux), README/empacotamento | recusado pelo relatório | |
