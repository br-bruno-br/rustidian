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

## Rodada 3: correções dos abertos da rodada 2

Corrigidos (um commit cada): painel ativo (V3: a aba do outro painel fica rasa e cinza), botão "Nota" verde sobre verde (V6, 34), seleção da nota na cor de link, que destoava dos vários cursores (V5), tachado começando no espaço, comandos de histórico (U4: "Histórico: Versões da nota (restaurar)" vem primeiro ao buscar "histórico" ou "restaurar"), sugestão do [[ sem destaque (U6), ordem da busca (U8: nome que casa vem antes), termo da busca com fundo, menções com "linha 4 ·" e menção sem link sem cara de link, contador de palavras sem "-" e "#", "· 0 notas atualizadas".

## Rodada 3: crítico visual (nota 6,5/10)

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R3V1 | grave | Tela inicial em inglês, toda sublinhada pelo corretor | recusado | Mesmo motivo do 14 da rodada 1: o cofre de exemplo é o fixture do `tests/gui_smoke.py`, que só roda no Linux. Saída possível (corretor detectar nota em outra língua) fica em UX-SUGESTOES |
| R3V2 | médio | Botão principal ilegível no tema escuro | recusado | Medido na captura: texto (25,30,32) sobre (101,183,182), contraste de cerca de 7:1. O seletor deixou de usar a cor de destaque de qualquer jeito (R3V6) |
| R3V3 | médio | A nota muda de lugar entre edição e leitura | aberto | Dois desenhistas (`preview.rs` e `editor_ui.rs`); igualar é uma frente própria |
| R3V4 | médio | Sublinhado do link solto, longe do texto | corrigido (rodada 4) | O traço fica logo abaixo da linha de base (metade da descida da fonte), como nos navegadores. Patch do `vendor/epaint` atualizado |
| R3V5 | médio | Quebra da tarefa volta para a margem | aberto | Recuo pendurado no editor ao vivo: mexe no layout de linha do editor |
| R3V6 | médio | Seletor Nota/Quadro/Lista pesado, espreme o título | corrigido (rodada 4) | Selecionado com fundo neutro e texto cheio, os outros em cinza; segmentos de 64 para 56 px |
| R3V7 | médio | Na tela dividida não dá para saber o painel ativo | corrigido (rodada 4) | Além da aba rasa da rodada 3, o seletor do painel sem foco fica todo cinza |
| R3V8 | médio | "Comparar com o texto atual" parece texto; "Apagar…" em destaque | corrigido (rodada 4) | As duas opções ganharam borda; "Apagar do histórico…" fica separado por um divisor |
| R3V9 | médio | Erro de gravação não diz qual nota nem o que houve com o texto | corrigido (rodada 4) | "Não deu para salvar “Plano da vitrine”; suas alterações continuam abertas aqui. Motivo: Acesso negado." |
| R3V10 | médio | Nomes de paleta em inglês ("Love Space", "Elpis Gold", "Signature") | recusado | Nomes próprios das paletas, escolhidos pelo dono; só "Original teal" era descritivo e já virou "Verde-azulado" |
| R3V11 | médio | Ícone de recolher pastas parece "fechar" | aberto | O ícone vem da linha de arte registrada em `assets/icons/manifest.json`; trocar pede arte nova. A dica ao passar o mouse diz "Recolher todas as pastas" |
| R3V12 | menor | Parágrafos borrados | aberto | Texto em meia posição de pixel depois da rolagem, no renderizador |
| R3V13 | menor | Espaço em volta dos títulos na edição | aberto | Mesmo caso de R3V3 |
| R3V14 | menor | Menu do corretor comprido | aberto | Sugestão em UX-SUGESTOES ("cafe" está no dicionário pt_BR) |
| R3V15 | menor | Busca marca só a 1ª ocorrência; `[[ ]]` crus no trecho | corrigido (rodada 4) | Todas as ocorrências marcadas; os colchetes do link saem do trecho |
| R3V16–R3V23 | menor | "Criar link" desalinhado, três estilos de seleção, nomes da paleta de comandos, detalhes do histórico (bytes), configurações cortadas, 3º cursor, rodapé "Nota", seleção fraca no escuro | aberto | Registrados para as próximas rodadas |

## Rodada 3: crítico de uso

Notas de fluidez: criar nota 9, link 6, busca e outro painel 6, corretor 8, desfazer e histórico 6, tema 9.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R3U1 | médio | Seguir o link abre aba nova e o "voltar" não funciona | corrigido (rodada 4) | O roteiro usava Ctrl+Enter, que abre em aba nova (como no Obsidian). Faltava o Alt+Enter do Obsidian, que segue na mesma aba: agora existe (estava livre) e Alt+← volta. Teste novo |
| R3U2 | médio | Abrir no outro painel exige gesto escondido | corrigido (rodada 4) | Botão direito num resultado da busca: "Abrir em nova aba" e "Abrir no outro painel". A árvore de arquivos ganhou o mesmo item |
| R3U3 | médio | Depois de "Restaurar", a janela mostra o texto todo riscado | corrigido (rodada 4) | A versão restaurada aparece como texto, e o aviso em destaque diz "Nota restaurada. A versão de antes continua no histórico." |
| R3U4 | médio | "cafe" sem acento não é sublinhado | recusado | "cafe" está no dicionário pt_BR do corretor |
| R3U5 | menor | Ctrl+Z pula para o fim com tudo selecionado | recusado | Mesmo caso de U2 da rodada 2 |
| R3U6 | menor | "Galhos do desfazer" é jargão | recusado | É o nome da frente H3, escolhido pelo dono. Fica em UX-SUGESTOES |
| R3U7–R3U9 | menor | Bytes no histórico, diferença emendada, caminho cortado na tela dividida | aberto | Bytes e diferença: no histórico. Caminho cortado melhorou com o seletor mais estreito |
| R3U10 | menor | "Não salvo" laranja durante a digitação, num app que salva sozinho | corrigido (rodada 4) | Com o salvamento automático em dia, o rodapé diz "Salvando…", discreto. "Não salvo" em destaque fica para quando é preciso agir |

## Rodada 4: crítico visual (nota 7/10)

Nenhum grave.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R4V1 | médio | Tela inicial em inglês, toda sublinhada | corrigido (rodada 5) | O corretor não sublinha um trecho em outra língua: com 20 palavras conferidas ou mais e 40% delas fora do dicionário, nada é marcado. O cofre de exemplo (fixture do `gui_smoke.py`) não muda. Teste em `spell/tests.rs` |
| R4V2–R4V4 | médio | Leitura × edição, espaço dos títulos na edição, quebra da tarefa | aberto | Os mesmos R3V3, R3V13 e R3V5 |
| R4V5 | médio | Vermelho puro, 3,3:1 a 3,7:1 no tema claro | corrigido (rodada 5) | Erro e aviso com cores próprias do tema, todas acima de 4,5:1 (medido: 5,2 a 7,7:1) |
| R4V6 | médio | Seletor ainda corta o nome da nota com painel lateral | aberto | Ficou 24 px mais estreito na rodada 4; levá-lo para o menu "⋯" está em UX-SUGESTOES |
| R4V7 | menor | "Criar link" desalinhado e colado na borda | corrigido (rodada 5) | Encostado à direita numa coluna só, com 8 px de respiro |
| R4V9 | menor | Atalho cinza ilegível na linha escolhida da paleta (2,65:1) | corrigido (rodada 5) | Na linha escolhida o atalho fica na cor do texto |
| R4V8, R4V10–R4V20 | menor | Seções dos backlinks, nomes da paleta de comandos, hierarquia do histórico, configurações, menu do corretor, 3º cursor, busca sem item escolhido, rodapé, ícone de recolher, painel ativo | aberto ou recusado | Os mesmos da rodada 3 (R3V10, R3V11, R3V14, R3V16–R3V23) |

## Rodada 4: crítico de uso

Nenhum grave. Notas de fluidez: criar nota 9, link 8 (era 6), busca e outro painel 6, corretor 8, desfazer e histórico 6, tema 8. As contagens estão iguais ou abaixo das do Obsidian em todas as tarefas; o atrito está em descobrir os caminhos, não no número de passos.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R4U1 | médio | Abrir no outro painel não aparece na tela | corrigido (rodada 5) | O menu do botão direito já existia desde a rodada 4, mas captura não mostra menu fechado. Agora uma linha fixa embaixo dos resultados diz "Ctrl+clique: nova aba · Ctrl+Alt+clique: outro painel · botão direito: mais" |
| R4U2 | médio | Quatro comandos de histórico; "Galhos" é jargão | recusado em parte | "Versões da nota (restaurar)" já vem primeiro. "Galhos do desfazer" é o nome da H3 (R3U6) |
| R4U3 | médio | Duas versões "agora há pouco" iguais | corrigido (rodada 5) | Versões de menos de 45 s mostram a hora com segundos ("agora · 15:30:12") |
| R4U4, R4U5 | médio/menor | "cafe"; Ctrl+Z com tudo selecionado | recusado | R3U4 e U2 |
| R4U7 | menor | "Dar nome" não diz a quê | corrigido (rodada 5) | "Dar nome à versão" / "Mudar nome da versão" |
| R4U11 | — | Sugestão: dica no autocompletar do [[ | feito (rodada 5) | Linha "Enter ou Tab: inserir · Esc: fechar · depois, Alt+Enter segue o link" embaixo das sugestões |
| R4U6, R4U8–R4U10 | menor | Janela do histórico aberta depois de restaurar, menu do corretor, caminho cortado, "tema" traz "Inserir data atual" | aberto | A busca da paleta casa letras soltas do nome em inglês ("TEMplAtes"); mudar a regra mexe na ordem que os testes usam |

## Rodada 5: crítico visual (nota 6/10)

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R5V1 | grave | "Criar link" por cima do trecho da menção | corrigido (rodada 6) | **Regressão da rodada 5**: ao encostar o botão à direita, o trecho deixou de quebrar (numa linha horizontal o egui estica o texto). Agora o trecho quebra na largura que sobra ao lado do botão. Teste de tela novo: o trecho e o botão não se cruzam |
| R5V2 | médio | Título do histórico encosta em "Dar nome à versão"; divisor solto; barra em três linhas | corrigido (rodada 6) | O título reserva espaço para o botão mais longo; o divisor saiu (sobrava quando a linha quebrava) |
| R5V3 | médio | Dica da busca quebrada e cortada pelo divisor do rodapé | corrigido (rodada 6) | A dica foi para baixo da contagem de resultados, mais curta: "Ctrl+Alt+clique ou botão direito: outro painel" |
| R5V4, R5V5 | médio | Leitura × edição; quebra da tarefa | aberto | R3V3, R3V5 |
| R5V6 | médio | Cores de código no tema claro entre 2,3:1 e 3,8:1 | corrigido (rodada 6) | Os mesmos tons mais escuros: 4,3:1 (comentário) a 5,9:1 |
| R5V7 | médio | Barra de rolagem grossa e sempre visível | aberto | Trocar para a barra flutuante do egui muda a largura útil de todos os painéis; fica para uma rodada própria |
| R5V8 | médio | Texto secundário do tema claro em 4,2–4,3:1; ícones da faixa em 2,76:1 | corrigido (rodada 6) | O cinza secundário do claro escureceu: 5,2:1 no painel e 5,8:1 na página. Os ícones usam o mesmo cinza |
| R5V9 | menor | Item selecionado das Configurações quase invisível no escuro; estilos de seleção diferentes | aberto | |
| R5V10 | menor | Listas das Configurações desalinhadas | corrigido (rodada 6) | Todas as listas com 180 px; o 4º cartão de paleta ganhou folga da barra de rolagem |
| R5V11–R5V16 | menor | Aviso de erro (cores), 3º cursor, rodapé, nomes da paleta de comandos, seções dos backlinks, seletor na tela dividida | aberto / em parte | "Visão de grafo: Abrir visão de grafo" virou "Visão de grafo: Abrir grafo geral" e "Mover arquivo para..." ganhou reticência de verdade |

## Rodada 5: crítico de uso

Nenhum grave. Notas: criar nota 9, link 8, busca e outro painel 6, corretor 8, desfazer e histórico 7 (era 6), tema 8.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R5U1 | médio | Dica do outro painel longe dos resultados e cortada | corrigido (rodada 6) | R5V3 |
| R5U2 | médio | Seletor Nota/Quadro/Lista em toda nota | aberto | Recurso da H2b; esconder ou mover é decisão do dono (UX-SUGESTOES) |
| R5U3 | médio | "cafe" | recusado | R3U4 |
| R5U4 | menor | "Histórico deste trecho" no menu, "Versões deste trecho" na paleta | corrigido (rodada 6) | Um nome só: "Versões deste trecho" no menu e no título da tela |
| R5U5 | menor | Nada indica qual versão é a de agora | corrigido (rodada 6) | A mais nova leva "mais recente ·" no detalhe |
| R5U6–R5U10 | menor | Campo da nota no histórico, "Apagar" na barra, Ctrl+Z, "•" com autosave, menu do corretor | aberto / recusado | Ctrl+Z: U2. O "•" some quando o autosave grava (o roteiro captura antes) |
| R5U11 | menor | Dica do [[ quebra e deixa "link" sozinho | corrigido (rodada 6) | Mais curta: "Enter: inserir · Esc: fechar · Alt+Enter: seguir o link" |
| R5U12 | menor | "[ ]" cru no trecho da busca | corrigido (rodada 6) | A caixa da tarefa sai do trecho |
| — | — | Paleta: "tema" trazia "Modelos: Inserir data atual" (R4U10) | corrigido (rodada 6) | Comandos que só casam por letras soltas do nome em inglês vêm depois dos que casam com o nome mostrado |

## Rodada 6: crítico visual (nota 7/10)

Nenhum grave. O crítico mediu o texto secundário entre 5,2:1 e 7,3:1 nos dois temas: o contraste deixou de ser problema.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R6V1 | médio | No painel sem foco, o seletor não marca modo nenhum | corrigido (rodada 7) | O modo atual fica com fundo nos dois painéis; o painel com foco se distingue pelo texto cheio e pela aba |
| R6V2 | médio | Leitura × edição | aberto | R3V3 |
| R6V3 | médio | "Criar link" espreme o trecho numa coluna de 70 px; abas do painel direito em duas linhas | corrigido em parte (rodada 7) | O trecho ocupa a largura toda e o botão vai para baixo, à direita (o teste de não sobreposição continua). As abas do painel direito ficam abertas |
| R6V4 | médio | Menu do corretor cobre a palavra e chega à borda | corrigido em parte (rodada 7) | Ver R6U3: o menu numa palavra errada ficou curto. A posição é do egui (V4 da rodada 2) |
| R6V5 | médio | Título do histórico cortado ("Histórico de ...") | corrigido (rodada 7) | **Efeito da correção da rodada 6** (reserva de 440 px). O título agora ocupa o tamanho do próprio texto |
| R6V6 | médio | Dica fixa da busca é ruído | recusado em parte | O crítico de uso pediu a dica à vista (rodadas 3 a 5). Ficou mais curta e clara: "Ctrl+Alt+clique abre no outro painel" |
| R6V8 | menor | Cartões de paleta terminam antes do bloco de opções | corrigido (rodada 7) | **Efeito da correção da rodada 6**: a folga extra foi desfeita; cartões e bloco terminam na mesma borda |
| R6V12, R6V15 | menor | Barra de rolagem cheia em nota curta; 3º cursor sem barra | corrigido (rodada 7) | A alça em repouso ficou discreta (opacidade 0,28/0,22) e cheia ao passar o mouse. Com vários cursores, o principal não pisca, como os extras da R17 |
| R6V7, R6V9–R6V11, R6V13, R6V14, R6V16 | menor | Bytes no histórico, paletas com nomes próprios, lista numerada sem recuo, quebra da tarefa, rodapé, árvore, fundo dos diálogos no escuro | aberto / recusado | Nomes das paletas: R3V10 |

## Rodada 6: crítico de uso

Nenhum grave. Notas: criar nota 9, link 8, busca e outro painel 7 (era 6), corretor 6, desfazer e histórico 6, tema 8.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R6U1 | médio | "cafe" | recusado | R3U4 |
| R6U2 | médio | Quatro comandos de histórico | recusado em parte | R4U2 |
| R6U3 | médio | Menu do corretor com 25 itens, sugestões iguais aos comandos | corrigido (rodada 7) | Num clique em palavra errada: título "Sugestões", sugestões em negrito, Recortar/Copiar/Colar, e formatação, títulos e histórico num submenu "Formatar e mais". Fora de palavra errada o menu não muda |
| R6U5 | menor | Título do histórico cortado | corrigido (rodada 7) | R6V5 |
| R6U7 | menor | "botão direito: outro painel" sugere que o clique direito já abre | corrigido (rodada 7) | R6V6 |
| R6U4, R6U6, R6U8–R6U11 | menor | "caxo rro", bytes, seletor no painel, "tema" ainda lista "Modelos" (agora depois), "Abrir um arquivo", barra de rolagem | aberto / em parte | Sugestões partidas são de propósito ("derepente" → "de repente", teste do corretor). Barra: R6V12 |

## Rodada 7: crítico visual (nota 7/10)

Nenhum grave. O contraste foi medido de novo: "Não salvo" ficou em 5,0:1 no claro e 6,2:1 no escuro.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R7V1 | médio | Leitura × edição; pouco espaço depois dos títulos na edição | aberto | R3V3: são dois desenhistas diferentes, pede frente própria |
| R7V2 | médio | Menu do corretor sobre a linha; "Sugestões" desalinhado | corrigido em parte (rodada 8) | "Sugestões" alinhado com os itens e com respiro em cima. A posição do menu é do egui (V4 da rodada 2) |
| R7V3 | médio | Abas do painel direito em duas linhas; título repete a aba | corrigido (rodada 8) | Abas curtas ("Sumário", "Entrada", "Saída"), com o nome inteiro na dica e no título abaixo, que agora completa a aba em vez de repetir |
| R7V4 | médio | Configurações com cinzas neutros, fora da paleta | corrigido (rodada 8) | A coluna da esquerda usa o tom da barra lateral do app e os blocos ficam no meio-termo entre ele e o fundo, então acompanham a paleta escolhida |
| R7V5 | médio | Tarefa longa quebra a linha sem recuo | aberto | R5V8 |
| R7V6–R7V13 | menor | H2 sem cor no escuro, peso do histórico, recuo das listas numeradas, árvore, rodapé, nomes das paletas, aviso de erro discreto, "---" cru | aberto / recusado | Nomes das paletas: R3V10. O "---" é o fim do front matter da nota de exemplo |

## Rodada 7: crítico de uso

Nenhum grave. Notas: criar nota 9, link 8, busca e outro painel 7, corretor 7 (era 6), desfazer e histórico 6, tema 8.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R7U1 | médio | Quatro comandos de histórico | recusado em parte | R4U2 |
| R7U2 | médio | Depois de "Restaurar", a janela continua aberta e cobre a nota | corrigido (rodada 8) | A janela fecha (como no Obsidian), o editor volta ao foco e a barra de status diz "Nota restaurada. A versão de antes continua no histórico." O teste de tela passou a conferir isso |
| R7U3 | médio | "cafe" | recusado | R3U4 |
| R7U4 | médio | Seletor Nota/Quadro/Lista em toda nota | aberto | Decisão do dono (H2b) |
| R7U5 | menor | Ctrl+Z devolve tudo selecionado | recusado | U2 da rodada 1 |
| R7U6 | menor | Tamanhos em bytes no histórico | recusado | A versão guarda só o tamanho em bytes. Em "caracteres" o número ficaria errado (acento ocupa 2 bytes), e contar de verdade exigiria abrir o texto de cada versão |
| R7U7 | menor | A dica fala de "outro painel" quando só há um | corrigido (rodada 8) | "Ctrl+Alt+clique abre ao lado" |
| R7U8 | menor | "caxo rro"; "Sugestões" espremido | em parte (rodada 8) | Sugestões partidas: R6U4 |
| R7U9 | menor | "tema" lista "Modelos" | aberto | Os comandos de modelo vêm depois dos de tema |
| R6U10 | menor | "Abrir um arquivo" | recusado | A janela lista todos os arquivos do cofre, anexos inclusive: "arquivo" é o termo certo |

## Rodada 8: crítico visual (nota 7/10)

Nenhum grave.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R8V1 | médio | Abas do painel direito ainda em duas linhas | corrigido (rodada 9) | **A correção da rodada 8 não bastou** (os rótulos encurtaram, mas a folga dos botões continuou larga). Folga menor nessa linha e teste novo `as_abas_do_painel_direito_cabem_numa_linha_na_largura_padrao`, conferido falhando antes |
| R8V2, R8V3 | médio | Leitura × edição; espaço dos títulos | aberto | R3V3 |
| R8V4 | médio | Tarefa longa sem recuo | aberto | R5V8 |
| R8V5 | médio | No escuro, a janela tem o mesmo fundo do editor e só a borda a separa | corrigido (rodada 9) | No tema escuro, as janelas ficam um tom acima do editor (4% para o branco). No claro, o escurecimento já bastava |
| R8V6 | médio | "Mostrar alterações" ligado no mesmo verde de "Restaurar" | corrigido (rodada 9) | As opções de ver, quando ligadas, têm fundo neutro e texto cheio, como o seletor de modo. Só "Restaurar" fica em destaque |
| R8V7 | médio | Aviso de falha ao salvar parece aviso comum | corrigido (rodada 9) | Fundo e borda no tom de alerta |
| R8V8–R8V16 | menor | Contraste do modo atual no seletor, cabeçalho da tela dividida, barra de rolagem, margem da busca nas Configurações, nomes das paletas, bytes, rodapé, seções de menções, "caxo rro", recuo das listas numeradas | aberto / recusado | Bytes: R7U6. Paletas: R3V10. "caxo rro": R6U4 |

## Rodada 8: crítico de uso

Nenhum grave. Notas: criar nota 9, link 8, busca e outro painel 8 (era 7), corretor 7, desfazer e histórico 6, tema 9 (era 8). O crítico pediu para manter o aviso de restauração na barra de status.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R8U1–R8U3 | médio | Quatro comandos de histórico; "cafe"; seletor de modo em toda nota | recusado / aberto | R4U2, R3U4, H2b |
| R8U4–R8U6, R8U8 | menor | Ctrl+Z deixa tudo selecionado; caixa da nota no histórico; "caxo rro"; "tema" lista "Modelos" | recusado / aberto | U2 da rodada 1, R6U4 |
| R8U7 | menor | Barra de status mostra ".md" ("Receita de bolo.md salvo"), e o resto do app esconde a extensão | corrigido (rodada 9) | Os avisos de salvo e de criado usam o nome como a árvore o mostra (sem `.md`; outros tipos de arquivo mantêm a extensão) |

## Rodada 9: crítico visual (nota 7/10)

Nenhum grave. Texto secundário entre 5,1:1 e 7,3:1; realces acima de 6,9:1.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R9V2 | médio | No escuro, "Mostrar alterações" ligado quase não aparece (1,06:1) | corrigido (rodada 10) | **Efeito de duas correções da rodada 9 juntas**: o fundo neutro da opção ligada e a janela um tom acima no escuro. Também vi na minha conferência das capturas, antes do crítico. A opção ligada ganhou borda na cor de acento |
| R9V1 | médio | Menu do corretor sobre a linha | recusado em parte | A posição é do egui (V4 da rodada 2) |
| R9V3–R9V5 | médio | Leitura × edição; tarefa sem recuo; cabeçalho apertado na tela dividida | aberto | R3V3, R5V8, H2b |
| R9V6 | médio | Estilos diferentes para "ativo" | aberto | R3V9: pede frente própria (um padrão para abas, listas e seleção) |
| R9V7–R9V12 | menor | Hierarquia do histórico, Configurações, rodapé, realce no título da busca, triângulo das menções, lista numerada | aberto / recusado | Bytes: R7U6. Paletas: R3V10 |

## Rodada 9: crítico de uso

Nenhum grave. Notas: criar nota 9, link 8, busca e outro painel 8, corretor 7, desfazer e histórico 5 (era 6), tema 7 (era 9). Roteiro e contagem são iguais aos da rodada 8; a diferença é do crítico, que pesou mais o histórico e a falta de comandos recentes.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R9U1–R9U5 | médio | Quatro comandos de histórico; janela do histórico com muitos controles; bytes; Ctrl+Z deixa tudo selecionado; "cafe" | recusado / aberto | R4U2, R7U6, U2 da rodada 1, R3U4. Enxugar a janela do histórico pede frente própria |
| R9U8 | menor | A paleta não traz o último comando no topo: voltar o tema pedia digitar "tema" de novo | corrigido (rodada 10) | Com a busca vazia, os comandos usados nesta sessão vêm primeiro (o mais recente no topo), como no Obsidian: repetir é Ctrl+P, Enter. Teste novo `a_paleta_vazia_traz_primeiro_o_ultimo_comando_usado` |
| R9U6, R9U7, R9U9 | menor | Alt+Enter só aparece nas sugestões; barra repetida em cada painel; "N notas" some | aberto | |

## Rodada 10: crítico visual (nota 7/10), a última

Nenhum grave. O contraste foi medido de novo: "Restaurar" ficou em 5,45:1 no claro e 7,4:1 no escuro. Nenhuma falha de contraste em texto ativo. A opção ligada do histórico, que estava ruim no escuro na rodada 9, não foi mais apontada.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R10V1, R10V2 | médio | Leitura × edição; espaço dos títulos na edição | aberto | R3V3: dois desenhistas, pede frente própria |
| R10V3, R10V4 | médio | Cabeçalho apertado na tela dividida; tarefa sem recuo | aberto | H2b (decisão do dono sobre o seletor), R5V8 |
| R10V5 | médio | Menu do corretor sem folga abaixo da linha | recusado em parte | A posição é do egui (V4 da rodada 2) |
| R10V6 | médio | Sem padrão único para "selecionado" | aberto | R3V9 |
| R10V7 | médio | Histórico: título pequeno, ações em três linhas | aberto | Enxugar a janela do histórico pede frente própria (R9U2) |
| R10V8–R10V13 | menor | Listas suspensas sem caixa, recuo das listas numeradas, rodapé, bloco de código discreto, setas das menções, nomes das paletas | aberto / recusado | Paletas: R3V10 |

## Rodada 10: crítico de uso, o último

Nenhum grave. Notas: criar nota 9, link 8, busca e outro painel 8, corretor 7, desfazer e histórico 6, tema 9. O crítico sugeriu os comandos recentes no topo da paleta, que entraram nesta rodada. Ele não tinha como ver, porque o roteiro digita "tema" nas duas vezes.

| # | Grav. | Defeito | Estado | Como / por quê |
|---|---|---|---|---|
| R10U1, R10U2 | médio | "cafe"; quatro comandos de histórico | recusado / em parte | R3U4, R4U2 |
| R10U3–R10U10 | menor | Ctrl+Z deixa tudo selecionado; aviso de restauração só na barra de status; janela do histórico; Alt+Enter só nas sugestões; "•" junto de "Salvando…"; "Modelos" em "tema"; "Sem título criado"; seletor na tela dividida | aberto / recusado | U2 da rodada 1. O "•" marca a nota que ainda não foi gravada, como num editor comum |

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
