# Sugestões dos críticos da UX v1 (não aplicadas)

Cada rodada da UX v1 tem dois críticos, cada um um subagente novo. O crítico visual vê só as capturas. O crítico de uso vê as sequências de telas das tarefas e as contagens de teclas e cliques. Defeitos e sugestões vêm separados. Os defeitos foram corrigidos, ou recusados com motivo; a lista está no relatório da UX v1, no PLANO. **As sugestões ficam aqui, sem aplicar**, para o dono escolher.

## Rodada 1 (crítico visual, linha de base)

- **Botão "Nota" selecionado no tema claro:** fundo mais escuro e texto branco.
- **"Não salvo" e "Salvar uma cópia…":** "Não salvo" em âmbar ou vermelho, e "Salvar uma cópia…" como botão de verdade. *(Feito em parte: virou defeito 4/33 e foi corrigido.)*
- **Diálogo do histórico:** a altura poderia seguir o conteúdo; hoje sobram uns 260 px vazios embaixo.
- **Vários cursores:** a barra de status poderia mostrar quantos estão ativos, por exemplo "3 cursores".
- **Título repetido:** esconder o título da nota quando o primeiro H1 for igual a ele. *(Feito: virou defeito 21 e foi corrigido.)*
- **Letra pequena:** caminhos da busca e trechos do painel de links passariam de 10–12 px para 12–13 px.
- **Menu de contexto:** as sugestões do corretor poderiam ficar separadas dos comandos do menu, com um subtítulo "Sugestões".
- **Histórico:** trocar "B" por "bytes" ou por "caracteres".

## Vindas de defeitos recusados

- **Leitura e edição com a mesma forma (defeito 13).** Hoje são dois desenhistas, `preview.rs` e `editor_ui.rs`. Ao trocar de modo, mudam:
  - o filete do H2;
  - a cor e a posição do marcador de lista;
  - o alinhamento da coluna da tabela;
  - o espaço antes da tabela.

  Igualar os dois é uma frente própria: passar as medidas para um lugar só (a escala de `preview.rs`) e conferir nos dois modos com o mesmo roteiro de capturas.
- **Cofre de exemplo em português (defeito 14).** O `demo-vault` é o fixture do teste de fumaça do Linux, `tests/gui_smoke.py`: são 226 referências a "Home.md", "Notes/First steps.md" e outras, e ao texto das notas. Caminhos possíveis:
  - um segundo cofre `demo-vault-pt`, só para o pacote, com o teste continuando no inglês;
  - ou traduzir o cofre e o teste juntos, rodando o teste no Linux.
- **Menu do corretor longe do clique em 1280×800 (defeito 11).** O menu é mais alto do que o espaço abaixo da palavra, e o egui o sobe para caber na janela. Encurtar o menu resolveria, por exemplo:
  - pôr Negrito, Itálico, Tachado e o resto num submenu "Formatar";
  - deixar no primeiro nível só as sugestões, "Adicionar ao dicionário", Recortar, Copiar e Colar.

## Rodada 2 (crítico visual)

- **Não salvo:** um indicador forte e permanente, como um ícone na aba, uma faixa no topo do editor ou uma marca na árvore. No aviso de erro, oferecer também "Tentar de novo" e dizer o caminho do arquivo.
- **Botões secundários:** um estilo único (contorno ou fundo leve) para "Criar link", "Salvar uma cópia…", as listas das Configurações e o seletor do histórico.
- **Menu do corretor:** abrir abaixo da linha da palavra (ou acima, se não couber), sem nunca cobri-la.
- **Vários cursores:** mostrar "3 cursores" na barra de status e desenhar todas as seleções do mesmo jeito.
- **Tela dividida:** destacar de verdade o painel ativo (contorno ou cabeçalho) e esmaecer o outro.
- **Corretor:** desligar em notas que não estão em pt-BR, ou trocar a nota de exemplo.
- **Busca:**
  - destacar o termo com fundo, em todas as ocorrências;
  - mostrar os trechos sem a sintaxe Markdown.
- **Histórico:**
  - datas num formato só ("hoje 13:09", "ontem 13:09", "19 nov 15:09");
  - "+29 caracteres" no lugar de "+29 B";
  - marcar qual é a versão atual.
- **Paleta:** padronizar os prefixos (todos os comandos com área, ou nenhum).
- **Ícones:** dicas com o nome de cada ícone da faixa esquerda e da barra do explorador.
- **Cofre:** mostrar o nome só uma vez (hoje aparece no topo da árvore e no seletor do rodapé).
- **Janela:** centralizar o título ou completar os menus da barra de título.
- **Tabelas:** alinhar os números à direita também no modo leitura.

## Rodada 2 (crítico de uso)

- **Comandos destrutivos na paleta:** mandar para o fim da lista, com aviso, quando o termo não bater com o começo de uma palavra do nome. *(A Lixeira já não entra por letras soltas.)*
- **Desfazer uma exclusão grande:** deixar o cursor onde estava, sem seleção.
- **Comandos de histórico:** juntar sob um prefixo só, com nomes que digam a tarefa, por exemplo "Histórico: Versões da nota (restaurar)".
- **Busca:**
  - "Abrir no outro painel" no botão direito do resultado;
  - resultados com o termo no título vêm primeiro.
- **Sugestões do `[[`:** destacar o 1º item e dizer "Enter/Tab para inserir".
- **Seguir link:** na mesma aba, com o Voltar funcionando; Ctrl+clique abre em aba nova, como no Obsidian.
- **Depois de "Restaurar":**
  - fechar o diálogo, ou mostrar a versão sem a comparação em vermelho;
  - confirmar em destaque, com "Desfazer".
- **Comparação do histórico:** palavra a palavra, com a hora exata das versões recentes e "Apagar do histórico…" longe da navegação.
- **Menu do corretor:** só sugestões e dicionário quando o clique é numa palavra marcada, com o resto num submenu. Filtrar sugestões que não são palavras.
- **Contador de palavras:** não contar `-` e `#`.
- **Mensagens:** tirar "· 0 notas atualizadas".
- **Tema:** um atalho para alternar, ou um botão na barra.

## Rodada 3 (críticos visual e de uso)

- **Corretor e nota em outra língua:** não sublinhar uma nota em que quase toda palavra é desconhecida (provável outra língua), ou ler `lang:` das propriedades. Resolveria a tela inicial em inglês sem mexer no fixture do `gui_smoke.py`.
- **"Galhos do desfazer":** um subtítulo que explique ("versões que o desfazer deixou para trás"), mantendo o nome da H3.
- **Cabeçalho da nota:** levar Nota/Quadro/Lista para um menu ou ícone e dar ao título o espaço.
- **Menu do corretor:** sugestões em negrito, com título "Sugestões"; formatação num submenu.
- **Histórico:** abrir em "Comparar com o texto atual" ao escolher uma versão antiga; "Desfazer" junto do aviso de restaurada; trocar bytes por linhas.
- **Paleta:** mostrar o atalho de cada comando; abrir mais alta e mais perto do topo em telas grandes.
- **Busca:** ícone de lupa e botão de limpar no campo; marcar a nota aberta entre os resultados.
