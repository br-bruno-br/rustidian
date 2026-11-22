# UX v1 — lista única dos defeitos apontados pelos críticos

Legenda do estado:
- **corrigido**: o defeito foi corrigido (commit em ux-v1).
- **roteiro**: era artefato do roteiro de capturas, não do app; o roteiro foi corrigido.
- **recusado**: não foi corrigido; o motivo vem ao lado.
- **aberto**: ainda não foi tratado.

## Rodada 1 (crítico visual, capturas da linha de base)

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| 1 | grave | Configurações mostram "Claro" com o app escuro | roteiro | O roteiro trocava só a cor da tela, sem a preferência. O app real grava as duas coisas juntas. O roteiro agora usa o mesmo caminho das configurações |
| 2 | médio | Paleta sem item marcado | corrigido | O item da vez ganha fundo (paleta, abrir rápido, modelos) |
| 3 | médio | Aviso de erro cobre a barra da nota | corrigido | O aviso desce para o canto inferior direito, acima da barra de status |
| 4 | médio | "Salvar uma cópia…" não parece botão | corrigido | Agora tem moldura de botão |
| 5 | médio | Ações do histórico parecem rótulos; "Apagar" sem alerta | corrigido | "Restaurar" vira o botão principal, em destaque; "Copiar" e "Dar nome" ganham borda; "Apagar do histórico…" fica vermelho |
| 6 | médio | Diálogo do histórico sem título | corrigido | O cabeçalho diz "Histórico de versões · <nota>" |
| 7 | médio | Não se vê qual painel está ativo | corrigido | Com a tela dividida, a aba ativa do painel com o teclado ganha um traço de destaque |
| 8 | médio | Busca não mostra por que a nota apareceu | corrigido | Embaixo do nome vem o trecho com o termo destacado |
| 9 | médio | Barra do explorador continua na busca | corrigido | Os botões de arquivo somem durante a busca |
| 10 | médio | Corretor não marca "jardin" e "cafe" | recusado | O dicionário pt_BR (VERO) traz "cafe" e "jardin." como palavras válidas; o corretor segue o dicionário |
| 11 | médio | Menu do corretor longe do clique em 1280 | recusado | O menu tem mais altura do que cabe abaixo do clique, e o egui o sobe para caber na janela. Fica como sugestão: encurtar o menu |
| 12 | médio | Sublinhado do corretor aparece numa captura e some em outra | roteiro | Algumas capturas saíam antes de o dicionário carregar. O roteiro agora espera o corretor |
| 13 | médio | Página muda de forma entre leitura e edição | recusado | A leitura (preview.rs) e a edição ao vivo (editor_ui.rs) são dois desenhistas diferentes. Igualar os dois é reescrever um deles, o que o pedido não permite. Fica em UX-SUGESTOES |
| 14 | médio | Nota de boas-vindas em inglês | recusado | O cofre de exemplo (demo-vault) é o fixture do teste de fumaça do Linux (tests/gui_smoke.py, 226 referências a nomes e textos). Esse teste só roda em X11/CI e não pôde ser conferido aqui. Traduzir é uma frente própria: um cofre pt-BR à parte, com o teste ajustado no Linux (em UX-SUGESTOES) |
| 15 | menor | Textos em inglês ("4 notes", "Palette", "Original teal", "os error 5", "Link") | corrigido | "4 notas", "Paleta de cores", "Verde-azulado", o código do sistema sai da mensagem, "Criar link" e "Inserir link". Love Space, Elpis Gold e Signature são nomes próprios das paletas |
| 16 | menor | "1 menções com link" | corrigido | Agora concorda: "1 menção com link" |
| 17 | menor | Rótulo da paleta não diz qual está ativa | recusado | O card ativo diz "Selecionada" |
| 18 | menor | Glifo quebrado e recuo em "menções sem link" | corrigido | A seta agora é desenhada, sem recuo de botão |
| 19 | menor | Botões "Link" desalinhados | aberto | |
| 20 | menor | Número de linha sem explicação nos trechos | aberto | |
| 21 | menor | Título repetido (nome da nota e H1) | corrigido | O título embutido some quando a nota já abre com `# Nome` |
| 22 | menor | "---" aparece na pré-visualização | aberto | |
| 23 | menor | Tachado começa antes do texto | corrigido | O risco não pega mais a marca escondida `- [x] ` |
| 24 | menor | Sublinhado do link longe do texto | corrigido | No epaint copiado no projeto, o sublinhado vai para a base da fonte (vendor/patches/underline-at-font-baseline.patch) |
| 25 | menor | Lista numerada sem recuo | aberto | |
| 26 | menor | Link quebrado volta para baixo da caixa de seleção | aberto | |
| 27 | menor | Nome da nota cortado no cabeçalho do painel | aberto | |
| 28 | menor | Nome da nota muda de lugar com o painel direito aberto | aberto | |
| 29 | menor | Caminho técnico na busca | corrigido | Mostra a pasta com /, sem .md, mais o trecho |
| 30 | menor | "6 resultados" desalinhado | corrigido | Fica na margem dos nomes |
| 31 | menor | Ícone "X" ambíguo | recusado | É o ícone de recolher pastas, com a dica "Recolher todas as pastas", como no Obsidian |
| 32 | menor | "Nota" ambíguo na barra de status | aberto | |
| 33 | menor | "Não salvo" sem destaque | corrigido | Aparece na cor de alerta |
| 34 | menor | Pouco contraste no botão "Nota" selecionado (claro) | aberto | |
| 35 | menor | Pouco contraste em "Aparência" selecionado (escuro) | aberto | |
| 36 | menor | Pouco contraste em "Usar paleta" do Elpis Gold | aberto | |
| 37 | menor | Seletores com larguras diferentes | aberto | |
| 38 | menor | Barra de rolagem encosta no 4º card | aberto | |
| 39 | menor | Sugestões do corretor sem estilo próprio | aberto | |
| 40 | menor | Atalhos faltando no menu | aberto | |
| 41 | menor | Rótulos informais ("Achar o que apaguei", "Dar nome", "entrou/saiu") | recusado | São nomes de recursos já entregues e documentados no PLANO (H3/H4) |
| 42 | menor | Datas e tamanhos inconsistentes no histórico | recusado | As datas mudam de propósito com a distância ("há 2 h", "ontem", "19/11"). B e KB são as unidades usuais |
| 43 | menor | Pouco contraste em "saiu" (escuro) | aberto | |
| 44 | menor | Alinhamento no diálogo do histórico | aberto | |
| 45 | menor | 3ª ocorrência dos vários cursores diferente | aberto | |
| 46 | menor | Último item da paleta cortado | aberto | |
| 47 | menor | Prefixos irregulares na paleta | aberto | |
| 48 | menor | Mesmo ícone para paleta e atalhos | aberto | |
| 49 | menor | Nome do cofre repetido / ".tmp" | roteiro | O ".tmp" vinha do roteiro, e o cofre agora se chama "Meu cofre". A repetição (árvore e seletor) é a mesma do Obsidian |
| 50 | menor | Divisória do histórico termina antes | aberto | |
| 51–56 | mínimo | Ajustes de 1–2 px, cursor no texto de exemplo, cards ao rolar, amostra escura | aberto (polimento final) | |

## Rodada 2: crítico visual (capturas depois das correções)

Nenhum grave.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| V1 | médio | "Não salvo" pouco visível depois do erro de gravação | corrigido | Com erro de gravação, "Não salvo" fica em negrito, maior e na cor de erro |
| V2 | médio | "Criar link" e "Salvar uma cópia…" sem cara de botão; seletor do histórico; listas das configurações | corrigido em parte | "Criar link" e "Salvar uma cópia…" ganharam borda. O seletor e as listas são o estilo padrão do egui no app inteiro e ficam em aberto |
| V3 | médio | Painel ativo na tela dividida ainda pouco visível | aberto | O traço de destaque da rodada 1 ajudou pouco. Precisa de um código visual único para "aba ativa" e "painel ativo" |
| V4 | médio | Menu do corretor cobre a palavra | recusado | É o mesmo caso do 11 da rodada 1: o egui sobe o menu para caber. A sugestão de encurtar o menu está em UX-SUGESTOES |
| V5 | médio | 3ª ocorrência dos vários cursores diferente das outras | aberto | O cursor principal usa a seleção do egui, e os extras são pintados pela R17. Igualar as duas mexe no desenho da R17 |
| V6 | médio | "Restaurar" com pouco contraste no escuro; "Nota" verde sobre verde | recusado / aberto | Na captura, "Restaurar" tem texto escuro sobre verde e se lê bem. O botão "Nota" é o menor 34 da rodada 1 e segue aberto |
| V7 | médio | Cofre de exemplo em inglês, todo sublinhado pelo corretor | recusado | Mesmo motivo do 14 da rodada 1 (fixture do gui_smoke.py) |
| V8 | médio | Ícone "X" parece fechar | recusado | Mesmo motivo do 31 da rodada 1 |
| V9 | menor | Título "Histórico de versões · Pl…" cortado | corrigido | O cabeçalho agora diz só "Histórico de versões"; o nome da nota já está no alto da lista |
| V10 | menor | Os outros menores (leitura x edição, painel de links, datas do histórico, prefixos da paleta, desalinhamentos das configurações, raiz da árvore) | aberto ou recusado | Os mesmos da rodada 1 (13, 19, 20, 37, 42, 47) |

## Rodada 2: crítico de uso (sequências das 6 tarefas e contagens)

Nenhum grave. As 6 tarefas se completam (a 6 falhava na linha de base).

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| U1 | médio | "tema" na paleta traz "Mover arquivo para a Lixeira" | corrigido | A lixeira não entra mais por letras soltas do nome em inglês ("sysTEM trAsh"). Entra por "lixeira", "mover" ou "trash" |
| U2 | médio | Depois do Ctrl+Z, o texto volta todo selecionado | recusado | É o comportamento do VS Code e do Obsidian: desfazer devolve a seleção que existia antes da exclusão |
| U3 | médio | "…salvo" e "Não salvo" ao mesmo tempo | corrigido | "<nota> salvo" sai do rodapé assim que a nota muda de novo |
| U4 | médio | Quatro comandos de "histórico" parecidos | aberto | Renomear muda a ordem da paleta, que o roteiro de uso e os testes usam. Fica em UX-SUGESTOES |
| U5 | médio | Ctrl+Alt+clique não aparece em nenhuma tela | corrigido | Passar o mouse num resultado da busca mostra "Clique: abrir · Ctrl+clique: nova aba · Ctrl+Alt+clique: outro painel" |
| U6–U15 | menor | Sugestão do [[ sem destaque, link abre em aba nova, ordem dos resultados, painel ativo, "cafe", menu longo, versões "agora há pouco", "Apagar" perto da navegação, modal depois de restaurar, comparação letra a letra | aberto | Registrados; vários repetem itens visuais |
| U16–U25 | mínimo | Contador de palavras conta "-" e "#", "0 notas atualizadas", título muda de lugar, etc. | aberto | |

## Desempenho

Medido com `ux_medir` (`src/app/gui_tests/ux.rs`), sem janela, em 1280×800, 3 rodadas.
- **Digitação:** 200 letras no começo de uma nota de 5.010 linhas (64 KB), no modo padrão (pré-visualização ao vivo). O explorador está aberto e só essa nota está aberta numa aba. O tempo é por passo do app, com `RUSTIDIAN_PERF` ligado.
- **Cofre:** um cofre de 10.000 notas aberto do zero. A 1ª abertura cria a foto do índice e as rodadas seguintes a usam.

**Release, depois da UX v1**

| Rodada | Média (ms) | p95 (ms) | Pior (ms) | Quadros > 50 ms |
| --- | ---: | ---: | ---: | ---: |
| 1 | 73,1 | 100,6 | 117,9 | 188 de 200 |
| 2 | 86,2 | 100,6 | 130,6 | 200 de 200 |
| 3 | 78,1 | 106,1 | 153,4 | 193 de 200 |

O `quadro_lento` que o próprio app registra confirma o tempo do quadro do app, e não do harness: 530 quadros, média de 76 ms.

Cofre de 10.000 notas: 5,38 s na 1ª abertura (sem foto) e 0,15, 0,29 e 0,17 s com a foto. **Dentro da meta de 2 s.**

**Antes × depois, nas mesmas condições (debug)**

O release da linha de base não foi compilado: a compilação em release levou 55 min, e o teto de 5 h não comportava outra. Na comparação em debug os números absolutos não valem; só a diferença conta.

| | Média por rodada, digitação (ms) | Pior (ms) | Cofre com foto (s) |
|---|---|---|---|
| Antes (b955a6d) | 693 / 613 / 510 | 4404 / 4045 / 905 | 0,46 / 0,57 / 0,78 |
| Depois (ux-v1) | 511 / 489 / 526 | 756 / 815 / 871 | 0,50 / 0,49 / 0,60 |

**Conclusão**
- A UX v1 não piorou a digitação nem a abertura do cofre.
- **A meta de digitação (média ≤ 16 ms e nenhum quadro acima de 50 ms) não é cumprida, nem antes nem depois.** Numa nota de 5.000 linhas, cada quadro custa 65 a 100 ms em release. O problema já existia e não vem desta frente.
- O próximo passo é perfilar onde o quadro gasta. A suspeita é o desenho da nota inteira a cada tecla, mas ela não foi confirmada.
