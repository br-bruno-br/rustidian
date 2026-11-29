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
- Commits como br-bruno-br (`git -c user.name=... -c user.email=...`): o `.git/config` do
  repositório está com uma identidade `probe` deixada por algum teste.
- Nenhuma dependência nova sem licença conferida e registrada em `THIRD_PARTY_NOTICES`.
  Texto novo da interface pelo `src/i18n.rs`, em pt-BR. Cofre compatível com o Obsidian.
- Parar quando não houver item pendente, ou quando o próximo precisar de decisão do dono.

## Itens

| # | item | estado | commits |
|---|---|---|---|
| 1 | SVG blindado: limites de tamanho e de pixels, sem DTD/entidades, poucas threads fixas | em andamento | |
| 2 | Arquivo de fora do cofre continua salvável depois de reindexar o cofre | pendente | |
| 3 | Fonte do sistema que não abre cai na fonte padrão | pendente | |
| 4+ | Recursos do relatório `UPSTREAM-2026-11-29.md`, na ordem recomendada, depois do ok do dono | aguardando relatório | |
