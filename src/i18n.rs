//! Portuguese (Brazil) text for labels whose English wording is also an identity: the screen test
//! finds those controls by `button:<English tooltip>` / `menu:<English label>` probe ids, so the
//! source keeps the English text and this table gives the text shown on screen.

/// The text shown for an English label; unknown labels are shown unchanged.
pub fn t(english: &str) -> &str {
    match english {
        // Barra de ferramentas e atalhos
        "Toggle left sidebar" => "Alternar painel lateral esquerdo",
        "Toggle right sidebar" => "Alternar painel lateral direito",
        "New note · Ctrl+N" => "Nova nota · Ctrl+N",
        "Open graph view" => "Abrir visão de grafo",
        "Open today's daily note" => "Abrir a nota diária de hoje",
        "Open local history" => "Abrir histórico local",
        "Insert template" => "Inserir modelo",
        "Command palette · Ctrl+P" => "Paleta de comandos · Ctrl+P",
        "File explorer" => "Explorador de arquivos",
        "Search notes" => "Buscar notas",
        "Bookmarks" => "Favoritos",
        "New folder" => "Nova pasta",
        "Change sort order" => "Alterar ordem de classificação",
        "Collapse all folders" => "Recolher todas as pastas",
        "Open settings · Ctrl+," => "Abrir configurações · Ctrl+,",
        "Navigate back · Alt+Left" => "Voltar · Alt+Esquerda",
        "Navigate forward · Alt+Right" => "Avançar · Alt+Direita",
        "More options" => "Mais opções",
        "Current view: reading\nClick to edit · Ctrl+E" => {
            "Modo atual: leitura\nClique para editar · Ctrl+E"
        }
        "Current view: editing\nClick to read · Ctrl+E" => {
            "Modo atual: edição\nClique para ler · Ctrl+E"
        }
        "New tab · Ctrl+T" => "Nova aba · Ctrl+T",
        "Dismiss" => "Dispensar",
        "Close local graph" => "Fechar grafo local",
        "Delete group" => "Excluir grupo",
        "Close" => "Fechar",
        "Restart" => "Reiniciar",
        "Delete layout" => "Excluir layout",
        // Menus
        "Rename or move…" => "Renomear ou mover…",
        "Delete file" => "Excluir arquivo",
        "Close others" => "Fechar as outras",
        "Close tabs to the right" => "Fechar abas à direita",
        "Split right" => "Dividir à direita",
        "Split down" => "Dividir abaixo",
        "Unpin" => "Desafixar",
        "Pin" => "Fixar",
        "Copy path" => "Copiar caminho",
        "Copy file name" => "Copiar nome do arquivo",
        "Make a copy" => "Fazer uma cópia",
        "Reveal in system file manager" => "Mostrar no gerenciador de arquivos",
        "Delete" => "Excluir",
        "Open in new tab" => "Abrir em nova aba",
        "Move file to..." => "Mover arquivo para…",
        "Bookmark…" => "Favoritar…",
        "Rename…" => "Renomear…",
        // Seletores de modo
        "Original teal" => "Verde-azulado",
        "Reading" => "Leitura",
        "Canvas" => "Desenho",
        "Board list" => "Lista",
        "Live preview" => "Pré-visualização ao vivo",
        "Live Preview" => "Pré-visualização ao vivo",
        "Source mode" => "Modo código-fonte",
        "Split view" => "Visão dividida",
        "Graph" => "Grafo",
        "Fit" => "Ajustar",
        "Close window" => "Fechar janela",
        "Restore window" => "Restaurar janela",
        "Maximize window" => "Maximizar janela",
        "Minimize window" => "Minimizar janela",
        // Tabelas
        "Insert row above" => "Inserir linha acima",
        "Insert row below" => "Inserir linha abaixo",
        "Delete row" => "Excluir linha",
        "Move row up" => "Mover linha para cima",
        "Move row down" => "Mover linha para baixo",
        "Insert column left" => "Inserir coluna à esquerda",
        "Insert column right" => "Inserir coluna à direita",
        "Delete column" => "Excluir coluna",
        "Delete columns" => "Excluir colunas",
        "Move column left" => "Mover coluna para a esquerda",
        "Move column right" => "Mover coluna para a direita",
        "Align left" => "Alinhar à esquerda",
        "Align center" => "Centralizar",
        "Align right" => "Alinhar à direita",
        "Sort ascending" => "Ordem crescente",
        "Sort descending" => "Ordem decrescente",
        "Clear contents" => "Limpar conteúdo",
        "Filters" => "Filtros",
        "Groups" => "Grupos",
        "Display" => "Exibição",
        "Forces" => "Forças",
        "Link direction" => "Direção dos links",
        "Topics" => "Assuntos",
        // Quadro do diagrama
        "Full screen" => "Tela cheia",
        "Rendering the diagram…" => "Renderizando o diagrama…",
        "Close full screen" => "Fechar tela cheia",
        "Zoom in" => "Aproximar",
        "Zoom out" => "Afastar",
        "Show the whole diagram" => "Mostrar o diagrama inteiro",
        "Drag to move · mouse wheel to zoom · Esc to close" => {
            "Arraste para andar · a roda do mouse dá zoom · Esc fecha"
        }
        "Arrangement" => "Organização",
        "By topic" => "Por assunto",
        "Free" => "Livre",
        "Each color is a set of notes with many links between them." => {
            "Cada cor é um conjunto de notas muito ligadas entre si."
        }
        "Linked notes follow the drag" => "Notas ligadas acompanham o arrasto",
        "Tags" => "Tags",
        // Menu de edição
        "Cut" => "Recortar",
        "Copy" => "Copiar",
        "Paste" => "Colar",
        "Select all" => "Selecionar tudo",
        "Bold" => "Negrito",
        "Italic" => "Itálico",
        "Strikethrough" => "Tachado",
        "Highlight" => "Destaque",
        "Code" => "Código",
        "Link" => "Inserir link",
        "Heading 1" => "Título 1",
        "Heading 2" => "Título 2",
        "Heading 3" => "Título 3",
        "Heading 4" => "Título 4",
        "Underline" => "Sublinhado",
        "Equation block" => "Equação em bloco",
        "Mermaid diagram" => "Diagrama Mermaid",
        "Embedded note" => "Nota incorporada",
        "Table of contents" => "Sumário",
        "Format" => "Formatar",
        "Insert" => "Inserir",
        // Colunas, comentários e cartões de link
        "2 columns" => "2 colunas",
        "3 columns" => "3 colunas",
        "Comment" => "Comentar",
        "Resolve" => "Resolver",
        "Resolve comment" => "Resolver comentário",
        "Write the comment" => "Escreva o comentário",
        "Write the comment." => "Escreva o comentário.",
        "This note changed: select the text again." => {
            "Esta nota mudou: selecione o trecho de novo."
        }
        "There is no comment here." => "Não há comentário aqui.",
        "Select the text to comment on." => "Selecione um trecho para comentar.",
        "A comment covers text on a single line." => {
            "O comentário vale para um trecho de uma linha só."
        }
        "Comments are not allowed here: code, formula, link, properties or HTML." => {
            "Aqui não dá para comentar: código, fórmula, link, propriedades ou HTML."
        }
        "The selection crosses a highlight. Select inside or outside it." => {
            "A seleção atravessa um destaque. Selecione dentro ou fora dele."
        }
        "This text already has a comment." => "Este trecho já tem um comentário.",
        "The selection cannot span table cells." => {
            "O trecho não pode passar de uma célula da tabela para outra."
        }
        "Commenting here would change the formatting. Select the whole word or passage." => {
            "Comentar aqui mudaria a formatação. Selecione a palavra ou o trecho inteiro."
        }
        "Open" => "Abrir",
        "Your name in comments" => "Seu nome nos comentários",
        "Goes with the comments you write. Empty: no name." => {
            "Vai junto dos comentários que você escrever. Vazio: sem nome."
        }
        "This note has no headings, so there is no table of contents to insert." => {
            "Esta nota não tem títulos, então não há sumário para inserir."
        }
        "Underline does not work here: code, properties, equations, rules, link definitions or HTML." => {
            "Aqui não dá para sublinhar: código, propriedades, equação, linha divisória, definição de link ou HTML."
        }
        "This code block was never closed. Close it before inserting a block." => {
            "Este bloco de código não foi fechado. Feche-o antes de inserir um bloco."
        }
        "The note changed while the image was being chosen. Nothing was inserted." => {
            "A nota mudou enquanto a imagem era escolhida. Nada foi inserido."
        }
        "Insert image" => "Inserir imagem",
        "Choose an image in the file browser." => "Escolha uma imagem no navegador de arquivos.",
        "Search for selection" => "Buscar a seleção",
        "Default" => "Padrão",
        "System" => "Sistema",
        "Dark" => "Escuro",
        "Light" => "Claro",
        "Editing view" => "Modo de edição",
        "Reading view" => "Modo de leitura",
        // Barra de formatação ao selecionar texto
        "Turn into" => "Transformar em",
        "Text" => "Texto",
        "Bulleted list" => "Lista com marcadores",
        "Numbered list" => "Lista numerada",
        "To-do list" => "Lista de tarefas",
        "Quote" => "Citação",
        "Code block" => "Bloco de código",
        "Bullets" => "Marcadores",
        "Numbered" => "Numerada",
        "To-dos" => "Tarefas",
        "Internal link" => "Link interno",
        "External link" => "Link externo",
        "Equation" => "Equação",
        "Color" => "Cor",
        "Clear formatting" => "Limpar formatação",
        "More" => "Mais",
        "Blue" => "Azul",
        "Green" => "Verde",
        "Orange" => "Laranja",
        "Purple" => "Roxo",
        "Red" => "Vermelho",
        "Yellow" => "Amarelo",
        // Meta de palavras por dia (barra de status e configurações)
        "Daily word goal" => "Meta de palavras por dia",
        "Words to write per day, across all notes. 0 turns the goal off." => {
            "Palavras para escrever por dia, somando todas as notas. 0 deixa a meta desligada."
        }
        "Writing" => "Escrita",
        "Today" => "Hoje",
        "of" => "de",
        "Goal reached" => "Meta atingida",
        "Words written today in all notes" => "Palavras escritas hoje em todas as notas",
        // Menu "/" de blocos
        "Task" => "Tarefa",
        "Table" => "Tabela",
        "Divider" => "Linha divisória",
        "Callout" => "Callout",
        // Tarefas com data (item 17)
        "Tasks with dates" => "Tarefas com data",
        "Overdue" => "Atrasadas",
        "Next 7 days" => "Próximos 7 dias",
        "Mark as done" => "Marcar como feita",
        "No open task with a date until the next 7 days." => {
            "Nenhuma tarefa aberta com data até os próximos 7 dias."
        }
        "Warn about the day's tasks in Windows" => "Avisar tarefas do dia no Windows",
        "At startup and once a day, a Windows notice tells how many dated tasks are due today or overdue. Off by default." => {
            "Ao abrir e uma vez por dia, o Windows avisa quantas tarefas com data vencem hoje ou estão atrasadas. Desligado por padrão."
        }
        // Filtros do grafo (pasta, tipo, autor)
        "Folder" => "Pasta",
        "Type" => "Tipo",
        "Author" => "Autor",
        "Search…" => "Buscar…",
        "Clear" => "Limpar",
        // Campo de busca do painel lateral
        "Clear search" => "Limpar busca",
        "Recent searches" => "Pesquisas recentes",
        "Clear history" => "Limpar histórico",
        "Remove “{}” from the history" => "Tirar “{}” do histórico",
        "No values" => "Nenhum valor",
        "Vault root" => "Raiz do cofre",
        // Exportar a nota (item 20)
        "Export as HTML…" => "Exportar como HTML…",
        "Export as PDF…" => "Exportar como PDF…",
        "Export note as HTML" => "Exportar nota como HTML",
        "Export note as PDF" => "Exportar nota como PDF",
        // Calendário das notas diárias (painel direito)
        "Calendar" => "Calendário",
        "Daily notes calendar" => "Calendário das notas diárias",
        "Previous month" => "Mês anterior",
        "Next month" => "Próximo mês",
        "Open the daily note" => "Abrir a diária",
        "Create the daily note" => "Criar a diária",
        "Daily note exists" => "com nota diária",
        "Configure daily notes to create from the calendar" => {
            "Configure as notas diárias para criar pelo calendário"
        }
        "Sun" => "D",
        "Mon" => "S",
        "Tue" => "T",
        "Wed" => "Q",
        "Thu" => "Q",
        "Fri" => "S",
        "Sat" => "S",
        "January" => "Janeiro",
        "February" => "Fevereiro",
        "March" => "Março",
        "April" => "Abril",
        "May" => "Maio",
        "June" => "Junho",
        "July" => "Julho",
        "August" => "Agosto",
        "September" => "Setembro",
        "October" => "Outubro",
        "November" => "Novembro",
        "December" => "Dezembro",
        // Alça de arrastar blocos (item 19)
        "Drag block" => "Arrastar bloco",
        // Atalhos configuráveis (item 21)
        "Press Set, then the new shortcut. It needs Ctrl or Alt, or a function key, and replaces the command's usual one." => {
            "Aperte Definir e depois o novo atalho. Ele precisa de Ctrl ou Alt, ou ser uma tecla de função, e vale no lugar do atalho de sempre do comando."
        }
        "Set" => "Definir",
        "Restore" => "Restaurar",
        "Remove the shortcut" => "Remover o atalho",
        "Back to the usual shortcut" => "Voltar ao atalho de sempre",
        "No shortcut" => "Sem atalho",
        "Fixed" => "Fixo",
        "Press the shortcut… (Esc cancels)" => "Pressione o atalho… (Esc cancela)",
        "Already used by" => "Já usado por",
        "Reserved by the editor" => "Reservado pelo editor",
        "Use Ctrl or Alt with another key, or a function key." => {
            "Use Ctrl ou Alt com outra tecla, ou uma tecla de função."
        }
        "This command has a fixed shortcut." => "O atalho deste comando é fixo.",
        "Unknown command." => "Comando desconhecido.",
        "This combination types a character on this keyboard (AltGr); pick another." => {
            "Essa combinação escreve um caractere neste teclado (AltGr); escolha outra."
        }
        "Fixed editor shortcuts" => "Atalhos fixos do editor",
        "These cannot be changed, and no command can take them." => {
            "Não podem ser trocados, e nenhum comando pode tomá-los."
        }
        "Open a link in a new tab" => "Abrir um link em outra aba",
        "Open a link in the other pane" => "Abrir um link no outro painel",
        "Follow a link in the same tab" => "Seguir o link na mesma aba",
        "Add a cursor" => "Adicionar um cursor",
        "Select the next occurrence" => "Selecionar a próxima ocorrência",
        "Add a cursor on the line above or below" => {
            "Adicionar um cursor na linha de cima ou de baixo"
        }
        "Back to one cursor, or close" => "Voltar a um cursor, ou fechar",
        "Cycle note, board and list" => "Alternar entre nota, quadro e lista",
        "Reserved for the board" => "Reservado para o quadro",
        "Undo and redo" => "Desfazer e refazer",
        "Copy, cut and paste" => "Copiar, recortar e colar",
        "Save the note" => "Salvar a nota",
        "Bold and italic" => "Negrito e itálico",
        "Highlight the selection" => "Destacar a seleção",
        "Turn the lines into a checklist" => "Transformar as linhas em lista de tarefas",
        "Open the command palette" => "Abrir a paleta de comandos",
        "Search in the note" => "Buscar na nota",
        "Search in all notes" => "Buscar em todas as notas",
        "Go back and forward" => "Voltar e avançar",
        "Move the lines up or down" => "Mover as linhas para cima ou para baixo",
        "Duplicate the lines up or down" => "Duplicar as linhas para cima ou para baixo",
        "Moving and editing text (arrows, Home, End, Backspace, Delete, Enter)" => {
            "Mover e editar o texto (setas, Home, End, Backspace, Delete, Enter)"
        }
        // Captura rápida (item 22)
        "Quick capture" => "Captura rápida",
        "Write a note" => "Escreva a anotação",
        "Enter saves · Shift+Enter new line · Esc cancels" => {
            "Enter grava · Shift+Enter quebra a linha · Esc cancela"
        }
        "Today's daily note" => "Nota diária de hoje",
        "Inbox (Inbox.md)" => "Caixa de entrada (Inbox.md)",
        "Inbox.md (daily notes are not set up)" => "Inbox.md (sem notas diárias configuradas)",
        "Quick capture shortcut" => "Atalho da captura",
        "Quick capture destination" => "Destino da captura",
        "A global shortcut opens a small window to jot a note, even when Rustidian is minimized. Off by default." => {
            "Um atalho global abre uma janelinha para anotar, mesmo com o Rustidian minimizado. Desligada por padrão."
        }
        "Written like Ctrl+Alt+Shift+Espaço. Needs Ctrl, Alt or Win. Applied when you leave the field." => {
            "Escrito como Ctrl+Alt+Shift+Espaço. Precisa de Ctrl, Alt ou Win. Vale ao sair do campo."
        }
        "Where the captured text is added, as a list item with the time." => {
            "Onde o texto capturado é acrescentado, como item de lista com a hora."
        }
        "Noted in {}" => "Anotado em {}",
        "Noted in {}. Daily notes are not set up in this vault." => {
            "Anotado em {}. As notas diárias não estão configuradas neste cofre."
        }
        "Open a vault to use quick capture" => "Abra um cofre para usar a captura rápida.",
        "The shortcut {} is already used by another program; choose another in Settings" => {
            "O atalho {} já é usado por outro programa; escolha outro nas Configurações"
        }
        "Could not register the quick capture shortcut" => {
            "Não foi possível registrar o atalho da captura rápida"
        }
        "Type a shortcut, such as Ctrl+Alt+Shift+Espaço" => {
            "Escreva um atalho, como Ctrl+Alt+Shift+Espaço"
        }
        "The shortcut needs a key besides Ctrl, Alt, Shift or Win" => {
            "O atalho precisa de uma tecla além de Ctrl, Alt, Shift ou Win"
        }
        "The shortcut takes only one key" => "O atalho leva uma só tecla",
        "Unknown key; use a letter, a digit, F1 to F24 or Espaço" => {
            "Tecla desconhecida; use uma letra, um dígito, F1 a F24 ou Espaço"
        }
        "Use Ctrl, Alt or Win together with the key" => "Use Ctrl, Alt ou Win junto com a tecla",
        // UPSTREAM-27 F-E
        "Edit this property in Source mode" => "Edite esta propriedade no modo Fonte",
        "Edit property link" => "Editar o link",
        // UPSTREAM-27 F-B
        "Type a new path inside this vault. If links are affected, you choose whether to update them." => {
            "Digite um novo caminho dentro deste cofre. Se houver links afetados, você decide se eles serão atualizados."
        }
        // UPSTREAM-27 F-D
        "Dataview unsupported" => "Consulta Dataview não suportada",
        "Dataview no results" => "Nenhum resultado",
        "Dataview file column" => "Arquivo",
        "dataview: too long" => "a consulta é grande demais",
        "dataview: too deep" => "parênteses demais uns dentro dos outros",
        "dataview: only TABLE" => "só `TABLE` é suportado",
        "dataview: command" => "comando não suportado",
        "dataview: function" => "função não suportada",
        "dataview: field" => "campo não suportado",
        "dataview: symbol" => "símbolo não suportado",
        "dataview: number" => "número não suportado",
        "dataview: expected" => "faltou",
        "dataview: unterminated" => "texto entre aspas ou link sem fim",
        "dataview: end" => "a consulta acabou antes da hora",
        "dataview: source" => "`FROM` aceita só \"pasta\" ou [[nota]], unidas por `OR`",
        "dataview: no columns" => "`WITHOUT ID` precisa de pelo menos uma coluna",
        "dataview: too many columns" => "colunas demais; o máximo é",
        // UPSTREAM-27 F-G
        "Weekly notes are turned off" => {
            "As notas semanais estão desligadas neste cofre (plugin Periodic Notes, weekly)."
        }
        "Monthly notes are turned off" => {
            "As notas mensais estão desligadas neste cofre (plugin Periodic Notes, monthly)."
        }
        "Quarterly notes are turned off" => {
            "As notas trimestrais estão desligadas neste cofre (plugin Periodic Notes, quarterly)."
        }
        "Yearly notes are turned off" => {
            "As notas anuais estão desligadas neste cofre (plugin Periodic Notes, yearly)."
        }
        "Items copied" => "Copiado",
        "Items cut" => "Recortado",
        "Items pasted" => "Colado",
        "The items are already in this folder" => "Os itens já estão nesta pasta.",
        "The copied items are no longer in the vault" => {
            "Os itens copiados não estão mais no cofre."
        }
        "A folder cannot be pasted into itself" => {
            "Uma pasta não pode ser colada dentro dela mesma."
        }
        "Some items were not pasted" => "Alguns itens não foram colados",
        "Choose visible files or folders inside this vault" => {
            "Escolha arquivos ou pastas visíveis dentro deste cofre."
        }
        "Links are not copied; nothing was pasted" => {
            "Há um atalho ou link no caminho; nada foi colado."
        }
        "The copy failed" => "Não foi possível copiar",
        // UPSTREAM-27 F-A
        "Close the tab «{}»?" => "Fechar a aba «{}»?",
        "Confirm closing the tab" => "Fechar",
        "Cancel closing the tab" => "Cancelar",
        "Only obsidian://open and rustidian://open links are supported." => {
            "Só os links obsidian://open e rustidian://open são aceitos."
        }
        "This link does not name a file." => "Este link não diz qual arquivo abrir.",
        "This link points outside the vault." => "Este link aponta para fora do cofre.",
        "This link has invalid encoding." => "Este link está com a codificação inválida.",
        "This link is for the vault «{}», which is not the open one." => {
            "Este link é do cofre «{}», que não é o aberto. Abra esse cofre e clique de novo."
        }
        "This link names a file that is not in the open vault: {}" => {
            "O arquivo deste link não existe no cofre aberto: {}"
        }
        "Open a vault first." => "Abra um cofre primeiro.",
        // UPSTREAM-27 F-H
        "View as Markdown" => "Ver como Markdown",
        "Export SVG…" => "Exportar SVG…",
        "Export drawing as SVG" => "Exportar desenho em SVG",
        "SVG image" => "Imagem SVG",
        "Exporting the drawing as SVG…" => "Exportando o desenho em SVG…",
        "An export is already running" => "Já há uma exportação em andamento",
        "Opening drawing…" => "Abrindo desenho…",
        "The drawing could not be opened" => "Não foi possível abrir o desenho",
        "Use View as Markdown to see the file as text." => {
            "Use Ver como Markdown para ver o arquivo como texto."
        }
        "Excalidraw drawing" => "Desenho do Excalidraw",
        "Drawing not found" => "Desenho não encontrado",
        "Empty drawing" => "Desenho vazio",
        "Only the whole drawing can be shown" => "Só o desenho inteiro pode ser mostrado",
        "Image not found" => "Imagem não encontrada",
        "Web image not loaded" => "Imagem da web não carregada",
        // U27B G4b
        "Select" => "Selecionar",
        "Rectangle" => "Retângulo",
        "Ellipse" => "Elipse",
        "Diamond" => "Losango",
        "Line" => "Linha",
        "Arrow" => "Seta",
        "Pencil" => "Lápis",
        "Image" => "Imagem",
        "Actions" => "Ações",
        "Undo drawing change" => "Desfazer no desenho",
        "Redo drawing change" => "Refazer no desenho",
        "Duplicate" => "Duplicar",
        "Delete elements" => "Apagar",
        "Bring to front" => "Trazer para a frente",
        "Send to back" => "Enviar para trás",
        "Flip horizontally" => "Espelhar na horizontal",
        "Flip vertically" => "Espelhar na vertical",
        "Align elements" => "Alinhar",
        "Distribute elements" => "Distribuir",
        "Align left edges" => "Alinhar à esquerda",
        "Align centers" => "Alinhar ao centro",
        "Align right edges" => "Alinhar à direita",
        "Align top edges" => "Alinhar ao topo",
        "Align middles" => "Alinhar ao meio",
        "Align bottom edges" => "Alinhar à base",
        "Distribute horizontally" => "Distribuir na horizontal",
        "Distribute vertically" => "Distribuir na vertical",
        "Image from the vault" => "Imagem do cofre",
        "Search images…" => "Buscar imagens…",
        "No images in the vault" => "Nenhuma imagem no cofre",
        "Cancel" => "Cancelar",
        "New drawing" => "Novo desenho",
        "Drawing created" => "Desenho criado",
        "Drawings" => "Desenhos",
        "Edit drawings" => "Editar desenhos",
        "Draw and change elements in drawing tabs. Off: drawing tabs are view only." => {
            "Desenhar e mudar elementos nas abas de desenho. Desligado: a aba de desenho é só para ver."
        }
        "No free drawing name was found." => "Não foi possível achar um nome de desenho livre.",
        "Open a vault before creating a drawing." => "Abra um cofre antes de criar um desenho.",
        // U27B G4d
        "Group" => "Agrupar",
        "Ungroup" => "Desagrupar",
        "Stroke" => "Traço",
        "Background" => "Fundo",
        "No background" => "Sem fundo",
        "Fill" => "Preenchimento",
        "Hachure" => "Hachura",
        "Solid" => "Sólido",
        "Cross-hatch" => "Cruzado",
        "Stroke width" => "Largura do traço",
        "Thin stroke" => "Fino",
        "Medium stroke" => "Médio",
        "Thick stroke" => "Grosso",
        "Stroke style" => "Estilo do traço",
        "Solid line" => "Contínuo",
        "Dashed" => "Tracejado",
        "Dotted" => "Pontilhado",
        "Opacity" => "Opacidade",
        "Round corners" => "Cantos arredondados",
        // U27B G4e
        "Lasso" => "Laço",
        "Find in drawing" => "Procurar no desenho",
        "Previous match" => "Achado anterior",
        "Next match" => "Próximo achado",
        "Close search" => "Fechar a busca",
        "No matches" => "Nada achado",
        "Minimap" => "Minimapa",
        "Drawing map" => "Mapa do desenho",
        "Library" => "Biblioteca",
        "Save to library…" => "Salvar na biblioteca…",
        "Item name" => "Nome do item",
        "Save" => "Salvar",
        "Saved to the library" => "Salvo na biblioteca",
        "The library is empty" => "A biblioteca está vazia",
        "Images cannot go into the library" => "Imagens não entram na biblioteca",
        "The library file could not be read" => "Não deu para ler o arquivo da biblioteca",
        "Add link…" => "Adicionar link…",
        "Remove link" => "Remover link",
        "Element link" => "Link do elemento",
        "Note or web address" => "[[Nota]] ou endereço",
        "Font size" => "Tamanho do texto",
        // U27B G4 verificação
        "Sharp corners" => "Cantos retos",
        "The drawing changed and the edit was not saved" => {
            "O desenho mudou e a edição não foi gravada"
        }
        "Open link" => "Abrir link",
        "This note does not exist" => "Esta nota não existe",
        "Create note" => "Criar nota",
        "Hide style panel" => "Recolher o painel de estilo",
        "Show style panel" => "Mostrar o painel de estilo",
        "Text S" => "Texto P",
        "Text M" => "Texto M",
        "Text L" => "Texto G",
        "Text XL" => "Texto GG",
        "Arrowheads" => "Pontas",
        "No start" => "Início liso",
        "Start arrow" => "Início em seta",
        "Start triangle" => "Início em triângulo",
        "Start dot" => "Início em bolinha",
        "Start bar" => "Início em barra",
        "No end" => "Fim liso",
        "End arrow" => "Fim em seta",
        "End triangle" => "Fim em triângulo",
        "End dot" => "Fim em bolinha",
        "End bar" => "Fim em barra",
        // Cor livre no Excalidraw
        "Stroke color code" => "Código da cor do traço",
        "Background color code" => "Código da cor do fundo",
        "Not a color" => "Não é uma cor",
        // README paletas
        "Midnight Ice" => "Gelo da meia-noite",
        "Forest" => "Floresta",
        // U27B G1
        "Select whole table" => "Selecionar tabela inteira",
        "Go to previous heading" => "Ir ao título anterior",
        "Go to next heading" => "Ir ao título seguinte",
        "There is no previous heading" => "Não há título anterior",
        "There is no next heading" => "Não há título seguinte",
        "When opening the vault" => "Ao abrir o cofre",
        "What appears in front when a vault opens." => {
            "O que aparece na frente quando um cofre abre."
        }
        "Restore the last session" => "Retomar a última sessão",
        "Open a note" => "Abrir uma nota",
        "Note to open" => "Nota a abrir",
        "Path inside the vault, such as Folder/Note." => {
            "Caminho dentro do cofre, como Pasta/Nota."
        }
        "The startup note was not found: {}" => "A nota de abertura não foi encontrada: {}",
        "Updating links… {} of {}" => "Atualizando links… {} de {}",
        "Updating links…" => "Atualizando links…",
        "Wait: links are still being updated." => {
            "Aguarde: os links ainda estão sendo atualizados."
        }
        "The rename was interrupted." => "O renomear foi interrompido.",
        // Revisão F3: quadro
        "The graph could not be computed; it will try again when something changes." => {
            "Não foi possível calcular o grafo; ele tenta de novo quando algo mudar."
        }
        "The board changed and the edit was not saved" => {
            "O quadro mudou e a edição não foi gravada"
        }
        // Revisão F5c
        "The text was also saved in" => "O texto também foi guardado em",
        "This card changed on disk; what you typed replaces it when you finish." => {
            "Este cartão mudou no disco; o que você digitou o substitui ao terminar."
        }
        // Andamento da sincronização
        "Asking the server what changed…" => "Perguntando ao servidor o que mudou…",
        "Reading the vault…" => "Lendo o cofre…",
        "Receiving notes" => "Recebendo notas",
        "Sending notes" => "Enviando notas",
        "Writing to the vault…" => "Gravando no cofre…",
        "sent" => "enviados",
        "received" => "recebidos",
        "Last sync" => "Última sincronização",
        "Last transfer" => "Última transferência",
        other => other,
    }
}

/// Uma contagem com o substantivo no singular ou no plural: "1 nota", "4 notas", "0 notas".
pub fn contagem(n: usize, singular: &str, plural: &str) -> String {
    format!("{n} {}", if n == 1 { singular } else { plural })
}

/// A contagem de cursores da barra de status: "2 cursores" (com um só, "1 cursor").
pub fn cursores(n: usize) -> String {
    contagem(n, "cursor", "cursores")
}

// UPSTREAM-27 F-C
/// A contagem da seleção na barra de status: "2 palavras, 11 caracteres selecionados".
pub fn selecionados(palavras: usize, caracteres: usize) -> String {
    format!(
        "{}, {} selecionados",
        contagem(palavras, "palavra", "palavras"),
        contagem(caracteres, "caractere", "caracteres")
    )
}

/// Um número de campo: sem casa quando é inteiro ("5") e com vírgula quando não ("1,5").
fn numero_do_campo_em_texto(n: f64) -> String {
    let arredondado = (n * 10.0).round() / 10.0;
    if arredondado.fract() == 0.0 {
        format!("{arredondado:.0}")
    } else {
        format!("{arredondado:.1}").replace('.', ",")
    }
}

/// Minutos para um campo numérico: "5 min", "1,5 min".
pub fn minutos(n: f64) -> String {
    format!("{} min", numero_do_campo_em_texto(n))
}

/// Dias para um campo numérico, com o plural certo: "1 dia", "2 dias", "1,5 dias".
pub fn dias(n: f64) -> String {
    let unidade = if n == 1.0 { "dia" } else { "dias" };
    format!("{} {unidade}", numero_do_campo_em_texto(n))
}

/// O número que a pessoa digitou num campo com unidade ("10", "10 dias", "1,5 min"): vale o
/// começo do texto, com vírgula ou ponto como separador decimal.
pub fn numero_do_campo(texto: &str) -> Option<f64> {
    let texto = texto.trim_start();
    let fim = texto
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .unwrap_or(texto.len());
    texto[..fim].replace(',', ".").parse().ok()
}

/// A mensagem sem o código técnico que o sistema põe no fim ("Acesso negado. (os error 5)").
pub fn sem_codigo_do_sistema(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(start) = rest.find(" (os error ") {
        out.push_str(&rest[..start]);
        let after = &rest[start + " (os error ".len()..];
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && after.as_bytes().get(digits) == Some(&b')') {
            rest = &after[digits + 1..];
        } else {
            out.push_str(" (os error ");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// O ponto de "não gravado" e o aviso de falha ao gravar (pendência A32).
pub mod salvar {
    /// Nome acessível e dica do ponto na aba.
    pub const PONTO_DA_ABA: &str = "Aba com mudanças não gravadas";
    /// Nome acessível e dica do ponto na barra de status.
    pub const PONTO_DA_BARRA: &str = "Nota com mudanças não gravadas";
    pub const TENTAR_DE_NOVO: &str = "Tentar de novo";
    pub const TENTAR_DE_NOVO_DICA: &str = "Grava a nota outra vez no mesmo arquivo.";

    /// O arquivo que não pôde ser gravado, no aviso de erro.
    pub fn arquivo(caminho: &str) -> String {
        format!("Arquivo: {caminho}")
    }
}

/// O aviso de conflito: a nota mudou fora do app com edição não salva.
pub mod conflito {
    pub const TITULO: &str = "Esta nota mudou fora do Rustidian";
    pub const MANTER: &str = "Manter as duas";
    pub const MANTER_DICA: &str =
        "Guarda a sua versão numa cópia ao lado e mostra aqui a versão do disco.";
    pub const MINHA: &str = "Usar a minha";
    pub const MINHA_DICA: &str = "Grava a sua versão por cima do arquivo no disco.";
    pub const DISCO: &str = "Usar a do disco";
    pub const DISCO_DICA: &str = "Descarta as suas edições que ainda não foram salvas.";
    pub const DEPOIS: &str = "Decidir depois";
    /// No rodapé, no lugar de "Salvando…", enquanto a aba tem conflito aberto ou adiado.
    pub const RODAPE: &str = "Conflito: escolha o que fazer";
    pub const DESCARTAR_TITULO: &str = "Descartar as suas edições?";
    pub const DESCARTAR_SIM: &str = "Sim, descartar a minha";
    pub const DESCARTAR_VOLTAR: &str = "Voltar";
    pub const STATUS_MINHA: &str = "Sua versão foi gravada por cima do arquivo";
    pub const STATUS_DISCO: &str =
        "A aba mostra a versão do disco; as suas edições foram descartadas";

    pub fn corpo(nome: &str) -> String {
        format!(
            "O arquivo de «{nome}» foi alterado por outro programa (a sincronização, o Obsidian \
             ou outro editor) e você tem edições que ainda não foram salvas. Nada foi \
             sobrescrito: escolha o que fazer."
        )
    }

    pub fn descartar_corpo(nome: &str) -> String {
        format!(
            "As edições não salvas de «{nome}» serão trocadas pela versão do disco. Elas só \
             voltam pelo Ctrl+Z."
        )
    }

    pub fn status_manter(copia: &str) -> String {
        format!("Sua versão ficou em «{copia}»; a aba mostra a versão do disco")
    }

    /// No rodapé, depois de "Decidir depois".
    pub fn pendente(nome: &str) -> String {
        format!(
            "«{nome}» mudou fora do Rustidian e nada é salvo até você escolher. \
             Ctrl+S mostra as opções."
        )
    }
}

/// Substituir no cofre inteiro (item 18): o painel de busca, a prévia e o aviso de desfazer.
pub mod substituir {
    use super::contagem;

    pub const ABRIR: &str = "Substituir";
    pub const CAMPO: &str = "Substituir por…";
    pub const TUDO: &str = "Substituir tudo";
    pub const MAIUSCULAS: &str = "Maiúsculas";
    pub const PALAVRA_INTEIRA: &str = "Palavra inteira";
    pub const UM_TERMO: &str =
        "Para substituir, busque um só termo, uma frase entre aspas ou uma /expressão/.";
    pub const SEM_OCORRENCIA: &str = "Nenhuma ocorrência no texto das notas.";
    pub const TITULO: &str = "Prévia da substituição";
    pub const CANCELAR: &str = "Cancelar";
    pub const DESFAZER: &str = "Desfazer";
    pub const FECHAR_AVISO: &str = "Fechar o aviso";
    pub const DICA_REGEX: &str = "Na busca /expressão/, $1 e $2 usam os grupos da expressão.";
    pub const MUDOU_NA_ABA: &str = "mudou na aba depois da prévia";
    pub const MUDOU_NO_DISCO: &str = "mudou fora do Rustidian depois da prévia";
    pub const ABERTA_NO_QUADRO: &str = "aberta num cartão do quadro; feche o cartão";

    /// "5 ocorrências em 3 notas".
    pub fn resumo(ocorrencias: usize, notas: usize) -> String {
        format!(
            "{} em {}",
            contagem(ocorrencias, "ocorrência", "ocorrências"),
            contagem(notas, "nota", "notas")
        )
    }

    /// O botão que grava: "Substituir em 2 notas".
    pub fn confirmar(notas: usize) -> String {
        format!("Substituir em {}", contagem(notas, "nota", "notas"))
    }

    /// O aviso depois de gravar: "Substituído em 2 notas".
    pub fn feito(notas: usize) -> String {
        format!("Substituído em {}", contagem(notas, "nota", "notas"))
    }

    pub fn desfeito(notas: usize) -> String {
        format!("Desfeito em {}", contagem(notas, "nota", "notas"))
    }

    pub fn linhas_a_mais(linhas: usize) -> String {
        format!("e mais {}", contagem(linhas, "linha", "linhas"))
    }

    /// Quem ficou de fora e por quê: "Ficaram de fora: Nota C.md (mudou…)".
    pub fn ficaram_de_fora(itens: &[(String, String)], desfazendo: bool) -> String {
        let lista: Vec<String> = itens
            .iter()
            .map(|(nota, motivo)| format!("{nota} ({motivo})"))
            .collect();
        let inicio = if desfazendo {
            "Não foi desfeito em"
        } else {
            "Ficaram de fora"
        };
        format!(
            "{inicio}: {}. Nada foi sobrescrito nelas.",
            lista.join("; ")
        )
    }
}

/// Bloco `query` na Leitura (conceitos dez, item 1): a lista das notas que batem com a busca.
pub mod busca_na_nota {
    pub const NENHUMA: &str = "Nenhuma nota encontrada";
    pub const INVALIDA: &str = "Busca inválida";

    /// "1 nota encontrada" / "4 notas encontradas".
    pub fn encontradas(n: usize) -> String {
        if n == 1 {
            "1 nota encontrada".to_owned()
        } else {
            format!("{n} notas encontradas")
        }
    }

    /// O que sobra depois do limite da lista.
    pub fn mais(n: usize) -> String {
        format!("e mais {n}")
    }
}

#[cfg(test)]
mod tests {
    use super::{contagem, dias, minutos, numero_do_campo, sem_codigo_do_sistema, t};

    #[test]
    fn o_codigo_do_sistema_sai_da_mensagem() {
        assert_eq!(
            sem_codigo_do_sistema("Não salvou: Acesso negado. (os error 5)"),
            "Não salvou: Acesso negado."
        );
        assert_eq!(sem_codigo_do_sistema("sem código"), "sem código");
        assert_eq!(sem_codigo_do_sistema("a (os error x)"), "a (os error x)");
    }

    #[test]
    fn contagem_concorda_o_plural() {
        assert_eq!(contagem(1, "nota", "notas"), "1 nota");
        assert_eq!(contagem(0, "nota", "notas"), "0 notas");
        assert_eq!(contagem(4, "nota", "notas"), "4 notas");
    }

    #[test]
    fn minutos_e_dias_saem_sem_casa_inutil_e_no_plural_certo() {
        assert_eq!(minutos(5.0), "5 min");
        assert_eq!(minutos(0.0), "0 min");
        assert_eq!(minutos(1.5), "1,5 min");
        assert_eq!(dias(1.0), "1 dia");
        assert_eq!(dias(2.0), "2 dias");
        assert_eq!(dias(30.0), "30 dias");
        assert_eq!(dias(1.5), "1,5 dias");
    }

    #[test]
    fn o_campo_com_unidade_le_o_numero_do_comeco() {
        assert_eq!(numero_do_campo("10"), Some(10.0));
        assert_eq!(numero_do_campo("5 min"), Some(5.0));
        assert_eq!(numero_do_campo("  1,5 dias"), Some(1.5));
        assert_eq!(numero_do_campo("2.5"), Some(2.5));
        assert_eq!(numero_do_campo("dias"), None);
        assert_eq!(numero_do_campo(""), None);
    }

    #[test]
    fn a_busca_na_nota_concorda_o_plural() {
        use super::busca_na_nota::{encontradas, mais};
        assert_eq!(encontradas(1), "1 nota encontrada");
        assert_eq!(encontradas(2), "2 notas encontradas");
        assert_eq!(mais(5), "e mais 5");
    }
    #[test]
    fn unknown_labels_are_shown_unchanged() {
        assert_eq!(t("Nothing to translate"), "Nothing to translate");
        assert_eq!(t("Close"), "Fechar");
    }
}
