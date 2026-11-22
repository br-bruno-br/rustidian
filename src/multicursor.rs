//! R17: vários cursores (lógica pura, sem egui).
//!
//! Um [`Selections`] é um conjunto de seleções (`anchor..head`) em ÍNDICES DE CARACTERE, o mesmo
//! que o editor usa em `CCursor`; nunca em byte. O conjunto fica sempre normalizado: ordenado,
//! sem seleções que se tocam ou se sobrepõem (elas se fundem) e dentro do texto. Uma das seleções
//! é a principal (`primary`): é a que o `TextEdit` do egui enxerga.
//!
//! Cada operação recebe o texto e o conjunto e devolve o texto novo mais o conjunto novo. Elas
//! valem para todos os cursores de uma vez. As posições são recalculadas em uma passada só, da
//! esquerda para a direita, com o mesmo resultado de aplicar a edição da direita para a esquerda
//! (o teste de propriedade confere os dois caminhos).
//!
//! Limites conhecidos (a interface os repete na documentação):
//! - **Enter** só quebra a linha em cada cursor. A continuação de lista/citação/tarefa do
//!   `markdown_enter` vale só com um cursor.
//! - **Setas para cima/baixo, Home e End** andam por linha do texto (entre `\n`), não por linha
//!   desenhada: não há layout aqui. Também não há "coluna desejada": uma linha curta prende o
//!   cursor no fim dela e a coluna se perde.
//! - Palavra = letras, dígitos e `_`; pontuação em sequência conta como uma palavra só. É uma
//!   aproximação da regra do egui, sem a tabela do Unicode.
//! - `\r\n` conta como uma quebra só para andar e apagar.

use std::ops::Range;

/// Uma seleção: o `anchor` fica parado, o `head` é a ponta que anda (onde está o cursor).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sel {
    pub anchor: usize,
    pub head: usize,
}

impl Sel {
    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    /// Cursor sem seleção.
    pub fn cursor(at: usize) -> Self {
        Self::new(at, at)
    }

    pub fn start(&self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> usize {
        self.anchor.max(self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn range(&self) -> Range<usize> {
        self.start()..self.end()
    }

    fn spanning(start: usize, end: usize, forward: bool) -> Self {
        if forward {
            Self::new(start, end)
        } else {
            Self::new(end, start)
        }
    }

    fn clamped(self, len: usize) -> Self {
        Self::new(self.anchor.min(len), self.head.min(len))
    }
}

/// O conjunto normalizado de seleções, com a principal marcada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selections {
    items: Vec<Sel>,
    primary: usize,
}

impl Selections {
    /// Normaliza `items` (ordena, funde o que se toca, corta no tamanho do texto). `primary` é o
    /// índice, em `items`, da seleção principal; depois da fusão ela aponta para o grupo que a
    /// contém. Sem nenhuma seleção, devolve um cursor em 0.
    pub fn new(items: Vec<Sel>, primary: usize, len: usize) -> Self {
        let mut tagged: Vec<(Sel, bool)> = items
            .into_iter()
            .enumerate()
            .map(|(i, sel)| (sel.clamped(len), i == primary))
            .collect();
        if tagged.is_empty() {
            return Self::single(Sel::cursor(0));
        }
        tagged.sort_by_key(|(sel, _)| (sel.start(), sel.end()));
        struct Group {
            start: usize,
            end: usize,
            forward: bool,
            primary: bool,
        }
        let mut groups: Vec<Group> = Vec::new();
        for (sel, is_primary) in tagged {
            let forward = sel.head >= sel.anchor;
            match groups.last_mut() {
                Some(group) if sel.start() <= group.end => {
                    group.end = group.end.max(sel.end());
                    if is_primary {
                        group.primary = true;
                        group.forward = forward;
                    }
                }
                _ => groups.push(Group {
                    start: sel.start(),
                    end: sel.end(),
                    forward,
                    primary: is_primary,
                }),
            }
        }
        let primary = groups.iter().position(|g| g.primary).unwrap_or(0);
        Self {
            items: groups
                .into_iter()
                .map(|g| Sel::spanning(g.start, g.end, g.forward))
                .collect(),
            primary,
        }
    }

    /// Uma seleção só (a principal).
    pub fn single(sel: Sel) -> Self {
        Self {
            items: vec![sel],
            primary: 0,
        }
    }

    /// A principal mais as demais (os "extras").
    pub fn from_parts(primary: Sel, extras: &[Sel], len: usize) -> Self {
        let mut items = vec![primary];
        items.extend_from_slice(extras);
        Self::new(items, 0, len)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Nunca fica vazio; existe para o clippy.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Dois ou mais cursores.
    pub fn is_multi(&self) -> bool {
        self.items.len() > 1
    }

    pub fn items(&self) -> &[Sel] {
        &self.items
    }

    pub fn primary_index(&self) -> usize {
        self.primary
    }

    pub fn primary(&self) -> Sel {
        self.items[self.primary]
    }

    /// Todas menos a principal, em ordem.
    pub fn extras(&self) -> Vec<Sel> {
        self.items
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != self.primary)
            .map(|(_, sel)| *sel)
            .collect()
    }

    /// Volta a um cursor só: a seleção principal.
    pub fn collapse_to_primary(&self) -> Self {
        Self::single(self.primary())
    }

    /// Alt+clique: acrescenta um cursor em `at` (e ele passa a ser o principal). Se já há um
    /// cursor sem seleção exatamente ali e sobram outros, ele sai, como no VS Code.
    pub fn toggle_cursor(&self, at: usize, len: usize) -> Self {
        let at = at.min(len);
        if self.items.len() > 1
            && let Some(index) = self
                .items
                .iter()
                .position(|sel| sel.is_empty() && sel.head == at)
        {
            let mut items = self.items.clone();
            items.remove(index);
            let primary = if index == self.primary {
                index.saturating_sub(1).min(items.len() - 1)
            } else if index < self.primary {
                self.primary - 1
            } else {
                self.primary
            };
            return Self::new(items, primary, len);
        }
        let mut items = self.items.clone();
        items.push(Sel::cursor(at));
        let last = items.len() - 1;
        Self::new(items, last, len)
    }
}

/// O resultado de uma edição: o texto novo e as seleções novas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub text: String,
    pub selections: Selections,
}

/// Uma troca de `range` (em caracteres) por `insert`.
struct Splice {
    range: Range<usize>,
    insert: String,
}

/// Aplica as trocas (ordenadas por início) em uma passada. Devolve o texto novo e, para cada
/// troca, o índice de caractere logo depois do que ela inseriu. Trocas que se sobrepõem (um
/// Ctrl+Backspace de dois cursores vizinhos) apagam a união das faixas.
fn splice_all(chars: &[char], splices: &[Splice]) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(chars.len());
    let mut out_chars = 0;
    let mut consumed = 0;
    let mut carets = Vec::with_capacity(splices.len());
    for splice in splices {
        let start = splice.range.start.max(consumed);
        let end = splice.range.end.max(start);
        out.extend(&chars[consumed..start]);
        out_chars += start - consumed;
        out.push_str(&splice.insert);
        out_chars += splice.insert.chars().count();
        consumed = end;
        carets.push(out_chars);
    }
    out.extend(&chars[consumed..]);
    (out, carets)
}

fn finish(chars: &[char], splices: Vec<Splice>, selections: &Selections) -> Applied {
    let (text, carets) = splice_all(chars, &splices);
    let len = text.chars().count();
    let items = carets.into_iter().map(Sel::cursor).collect();
    Applied {
        text,
        selections: Selections::new(items, selections.primary, len),
    }
}

/// Digita `typed` em todos os cursores: troca a seleção de cada um pelo texto inteiro.
pub fn insert(text: &str, selections: &Selections, typed: &str) -> Applied {
    let chars: Vec<char> = text.chars().collect();
    let splices = selections
        .items
        .iter()
        .map(|sel| Splice {
            range: sel.range(),
            insert: typed.to_owned(),
        })
        .collect();
    finish(&chars, splices, selections)
}

/// Cola `pasted`. Com N cursores e exatamente N linhas, cada cursor recebe uma linha (como o
/// VS Code e o CodeMirror); senão cada um recebe o texto inteiro.
pub fn paste(text: &str, selections: &Selections, pasted: &str) -> Applied {
    let n = selections.len();
    if n > 1 {
        let lines: Vec<&str> = pasted
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .collect();
        if lines.len() == n {
            let chars: Vec<char> = text.chars().collect();
            let splices = selections
                .items
                .iter()
                .zip(lines)
                .map(|(sel, line)| Splice {
                    range: sel.range(),
                    insert: line.to_owned(),
                })
                .collect();
            return finish(&chars, splices, selections);
        }
    }
    insert(text, selections, pasted)
}

/// Enter: uma quebra de linha simples em cada cursor (sem continuar lista).
pub fn enter(text: &str, selections: &Selections) -> Applied {
    insert(text, selections, "\n")
}

/// Backspace em todos os cursores: apaga a seleção, ou o caractere (ou a palavra, com
/// `by_word`) antes do cursor.
pub fn backspace(text: &str, selections: &Selections, by_word: bool) -> Applied {
    let chars: Vec<char> = text.chars().collect();
    let splices = selections
        .items
        .iter()
        .map(|sel| {
            let range = if !sel.is_empty() {
                sel.range()
            } else if by_word {
                word_left(&chars, sel.head)..sel.head
            } else {
                step_left(&chars, sel.head)..sel.head
            };
            Splice {
                range,
                insert: String::new(),
            }
        })
        .collect();
    finish(&chars, splices, selections)
}

/// Delete em todos os cursores: apaga a seleção, ou o caractere (ou a palavra) depois do cursor.
pub fn delete_forward(text: &str, selections: &Selections, by_word: bool) -> Applied {
    let chars: Vec<char> = text.chars().collect();
    let splices = selections
        .items
        .iter()
        .map(|sel| {
            let range = if !sel.is_empty() {
                sel.range()
            } else if by_word {
                sel.head..word_right(&chars, sel.head)
            } else {
                sel.head..step_right(&chars, sel.head)
            };
            Splice {
                range,
                insert: String::new(),
            }
        })
        .collect();
    finish(&chars, splices, selections)
}

/// O texto das seleções que têm algo, uma por linha (Ctrl+C com vários cursores).
pub fn selected_text(text: &str, selections: &Selections) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let parts: Vec<String> = selections
        .items
        .iter()
        .filter(|sel| !sel.is_empty())
        .map(|sel| chars[sel.range()].iter().collect())
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// Para onde as setas, Home/End e Ctrl+setas levam cada cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    LineStart,
    LineEnd,
    WordLeft,
    WordRight,
}

/// Anda todos os cursores. Com `extend` (Shift) só o `head` anda; sem ele, uma seleção vira
/// cursor: ← e → vão para o começo e para o fim dela, as demais teclas saem do `head`.
pub fn move_selections(
    text: &str,
    selections: &Selections,
    motion: Motion,
    extend: bool,
) -> Selections {
    let chars: Vec<char> = text.chars().collect();
    let items = selections
        .items
        .iter()
        .map(|sel| {
            let target = match motion {
                Motion::Left if !extend && !sel.is_empty() => sel.start(),
                Motion::Right if !extend && !sel.is_empty() => sel.end(),
                Motion::Left => step_left(&chars, sel.head),
                Motion::Right => step_right(&chars, sel.head),
                Motion::Up => vertical(&chars, sel.head, true),
                Motion::Down => vertical(&chars, sel.head, false),
                Motion::LineStart => line_start(&chars, sel.head),
                Motion::LineEnd => line_end(&chars, sel.head),
                Motion::WordLeft => word_left(&chars, sel.head),
                Motion::WordRight => word_right(&chars, sel.head),
            };
            if extend {
                Sel::new(sel.anchor, target)
            } else {
                Sel::cursor(target)
            }
        })
        .collect();
    Selections::new(items, selections.primary, chars.len())
}

/// Ctrl+D. Com a principal sem seleção, cada cursor vazio seleciona a palavra sob ele. Com a
/// principal selecionada, acrescenta a próxima ocorrência igual (dando a volta no fim do texto,
/// sem repetir uma que já está selecionada); a nova vira a principal. Se a seleção é uma palavra
/// inteira, só palavras inteiras contam. Sem nada a fazer, devolve o conjunto como estava.
pub fn select_next_occurrence(text: &str, selections: &Selections) -> Selections {
    let chars: Vec<char> = text.chars().collect();
    let primary = selections.primary();
    if primary.is_empty() {
        if word_at(&chars, primary.head).is_none() {
            return selections.clone();
        }
        let items = selections
            .items
            .iter()
            .map(
                |sel| match word_at(&chars, sel.head).filter(|_| sel.is_empty()) {
                    Some(word) => Sel::new(word.start, word.end),
                    None => *sel,
                },
            )
            .collect();
        return Selections::new(items, selections.primary, chars.len());
    }
    let needle = &chars[primary.range()];
    let whole = is_whole_word(&chars, &primary.range());
    let width = needle.len();
    if chars.len() < width {
        return selections.clone();
    }
    let last = chars.len() - width;
    let found = (primary.end()..=last)
        .chain(0..primary.end().min(last + 1))
        .find(|&at| {
            chars[at..at + width] == *needle
                && (!whole || is_whole_word(&chars, &(at..at + width)))
                && !selections
                    .items
                    .iter()
                    .any(|sel| sel.start() < at + width && sel.end() > at)
        });
    let Some(at) = found else {
        return selections.clone();
    };
    let mut items = selections.items.clone();
    items.push(Sel::new(at, at + width));
    let last_item = items.len() - 1;
    Selections::new(items, last_item, chars.len())
}

/// Ctrl+Alt+↑ / ↓: acrescenta um cursor na mesma coluna (em caracteres) da linha de cima (ou de
/// baixo) do cursor mais alto (ou mais baixo). Linha curta prende no fim dela. O novo vira o
/// principal. Sem linha ali, não muda nada.
pub fn add_cursor_vertical(text: &str, selections: &Selections, up: bool) -> Selections {
    let chars: Vec<char> = text.chars().collect();
    let from = if up {
        selections.items[0].head
    } else {
        selections.items[selections.items.len() - 1].head
    };
    let start = line_start(&chars, from);
    let column = from - start;
    let target = if up {
        if start == 0 {
            return selections.clone();
        }
        let previous = line_start(&chars, start - 1);
        previous + column.min(line_end(&chars, previous) - previous)
    } else {
        let Some(newline) = chars[from..].iter().position(|c| *c == '\n') else {
            return selections.clone();
        };
        let next = from + newline + 1;
        next + column.min(line_end(&chars, next) - next)
    };
    let mut items = selections.items.clone();
    items.push(Sel::cursor(target));
    let last = items.len() - 1;
    Selections::new(items, last, chars.len())
}

// ---------------------------------------------------------------- posições no texto

fn step_left(chars: &[char], at: usize) -> usize {
    if at >= 2 && chars[at - 1] == '\n' && chars[at - 2] == '\r' {
        at - 2
    } else {
        at.saturating_sub(1)
    }
}

fn step_right(chars: &[char], at: usize) -> usize {
    if at + 1 < chars.len() && chars[at] == '\r' && chars[at + 1] == '\n' {
        at + 2
    } else {
        (at + 1).min(chars.len())
    }
}

/// O índice logo depois do `\n` anterior (ou 0).
fn line_start(chars: &[char], at: usize) -> usize {
    let mut i = at.min(chars.len());
    while i > 0 && chars[i - 1] != '\n' {
        i -= 1;
    }
    i
}

/// O fim do conteúdo da linha de `at`: antes do `\n` (e do `\r` que o precede).
fn line_end(chars: &[char], at: usize) -> usize {
    let mut i = at.min(chars.len());
    while i < chars.len() && chars[i] != '\n' {
        i += 1;
    }
    if i < chars.len() && i > 0 && chars[i - 1] == '\r' && i - 1 >= at.min(chars.len()) {
        i -= 1;
    }
    i
}

/// ↑ e ↓ mantendo a coluna; na primeira linha ↑ vai ao começo do texto, na última ↓ ao fim.
fn vertical(chars: &[char], at: usize, up: bool) -> usize {
    let start = line_start(chars, at);
    let column = at - start;
    if up {
        if start == 0 {
            return 0;
        }
        let previous = line_start(chars, start - 1);
        previous + column.min(line_end(chars, previous) - previous)
    } else {
        match chars[at..].iter().position(|c| *c == '\n') {
            None => chars.len(),
            Some(newline) => {
                let next = at + newline + 1;
                next + column.min(line_end(chars, next) - next)
            }
        }
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_blank(c: char) -> bool {
    c.is_whitespace() && c != '\n' && c != '\r'
}

/// Início da palavra anterior: pula espaços, depois uma sequência de letras (ou de pontuação).
/// Logo depois de uma quebra de linha, anda só a quebra.
fn word_left(chars: &[char], at: usize) -> usize {
    let mut i = at.min(chars.len());
    while i > 0 && is_blank(chars[i - 1]) {
        i -= 1;
    }
    if i == 0 {
        return 0;
    }
    if chars[i - 1] == '\n' || chars[i - 1] == '\r' {
        return if i == at { step_left(chars, i) } else { i };
    }
    let word = is_word(chars[i - 1]);
    while i > 0
        && !is_blank(chars[i - 1])
        && chars[i - 1] != '\n'
        && chars[i - 1] != '\r'
        && is_word(chars[i - 1]) == word
    {
        i -= 1;
    }
    i
}

/// Fim da próxima palavra: pula espaços, depois uma sequência de letras (ou de pontuação).
fn word_right(chars: &[char], at: usize) -> usize {
    let len = chars.len();
    let mut i = at.min(len);
    while i < len && is_blank(chars[i]) {
        i += 1;
    }
    if i == len {
        return len;
    }
    if chars[i] == '\n' || chars[i] == '\r' {
        return if i == at { step_right(chars, i) } else { i };
    }
    let word = is_word(chars[i]);
    while i < len
        && !is_blank(chars[i])
        && chars[i] != '\n'
        && chars[i] != '\r'
        && is_word(chars[i]) == word
    {
        i += 1;
    }
    i
}

/// A palavra (letras, dígitos e `_`) que toca `at`, se houver.
fn word_at(chars: &[char], at: usize) -> Option<Range<usize>> {
    let at = at.min(chars.len());
    let mut start = at;
    while start > 0 && is_word(chars[start - 1]) {
        start -= 1;
    }
    let mut end = at;
    while end < chars.len() && is_word(chars[end]) {
        end += 1;
    }
    (start < end).then_some(start..end)
}

/// `range` é uma palavra inteira: só letras e a vizinhança não é letra.
fn is_whole_word(chars: &[char], range: &Range<usize>) -> bool {
    !range.is_empty()
        && chars[range.clone()].iter().all(|c| is_word(*c))
        && (range.start == 0 || !is_word(chars[range.start - 1]))
        && (range.end >= chars.len() || !is_word(chars[range.end]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sel(a: usize, h: usize) -> Sel {
        Sel::new(a, h)
    }

    fn set(items: &[(usize, usize)], len: usize) -> Selections {
        Selections::new(items.iter().map(|&(a, h)| sel(a, h)).collect(), 0, len)
    }

    fn carets(selections: &Selections) -> Vec<usize> {
        selections.items().iter().map(|s| s.head).collect()
    }

    #[test]
    fn normaliza_ordena_funde_e_corta_no_texto() {
        let s = Selections::new(vec![sel(9, 9), sel(2, 5), sel(4, 7), sel(7, 7)], 1, 8);
        // 2..5 e 4..7 se sobrepõem; 7 toca o fim de 4..7; 9 é cortado em 8 e fica à parte.
        assert_eq!(s.items(), [sel(2, 7), sel(8, 8)]);
        assert_eq!(s.primary_index(), 0);
        let s = Selections::new(vec![sel(5, 5), sel(5, 5), sel(1, 1)], 2, 10);
        assert_eq!(s.items(), [sel(1, 1), sel(5, 5)]);
        assert_eq!(s.primary(), sel(1, 1), "a principal sobrevive à fusão");
        let vazio = Selections::new(vec![], 0, 3);
        assert_eq!(vazio.items(), [sel(0, 0)]);
    }

    #[test]
    fn a_fusao_guarda_a_direcao_da_principal() {
        let s = Selections::new(vec![sel(2, 5), sel(6, 3)], 1, 10);
        assert_eq!(
            s.items(),
            [sel(6, 2)],
            "cabeça à esquerda, como a principal"
        );
    }

    #[test]
    fn cursores_vizinhos_nao_se_fundem() {
        let s = Selections::new(vec![sel(3, 3), sel(4, 4)], 0, 10);
        assert_eq!(s.len(), 2);
    }

    #[test]
    fn digitar_troca_a_selecao_de_cada_cursor() {
        let s = set(&[(0, 0), (4, 6), (9, 9)], 12);
        let r = insert("abc def ghi!", &s, "XY");
        assert_eq!(r.text, "XYabc XYf gXYhi!");
        assert_eq!(carets(&r.selections), [2, 8, 13]);
    }

    #[test]
    fn digitar_com_acento_e_emoji_conta_caracteres() {
        let text = "ação 😀 é";
        let s = set(&[(1, 1), (5, 5)], text.chars().count());
        let r = insert(text, &s, "✅ ");
        assert_eq!(r.text, "a✅ ção ✅ 😀 é");
        assert_eq!(carets(&r.selections), [3, 9]);
    }

    #[test]
    fn colar_n_linhas_em_n_cursores_vai_uma_por_cursor() {
        let s = set(&[(0, 0), (2, 2), (4, 4)], 5);
        let r = paste("ab\ncd", &s, "1\r\n2\n3");
        assert_eq!(r.text, "1ab2\nc3d");
        assert_eq!(carets(&r.selections), [1, 4, 7]);
    }

    #[test]
    fn colar_n_linhas_distribui_e_outro_numero_repete_o_texto() {
        let text = "aa bb cc";
        let s = set(&[(0, 0), (3, 3), (6, 6)], 8);
        assert_eq!(paste(text, &s, "1\n2\n3").text, "1aa 2bb 3cc");
        assert_eq!(paste(text, &s, "1\n2").text, "1\n2aa 1\n2bb 1\n2cc");
        // Um cursor só: o texto inteiro, mesmo com linhas.
        let um = set(&[(2, 2)], 8);
        assert_eq!(paste(text, &um, "x\ny").text, "aax\ny bb cc");
    }

    #[test]
    fn backspace_apaga_selecao_ou_o_caractere_anterior() {
        let text = "abc déf";
        let s = set(&[(0, 0), (2, 2), (6, 6), (4, 6)], 7);
        // 4..6 e 6 se tocam e fundem em 4..6.
        let r = backspace(text, &s, false);
        assert_eq!(r.text, "ac f");
        assert_eq!(carets(&r.selections), [0, 1, 3]);
    }

    #[test]
    fn backspace_no_inicio_nao_faz_nada_e_apaga_crlf_inteiro() {
        let s = set(&[(0, 0)], 3);
        assert_eq!(backspace("abc", &s, false).text, "abc");
        let text = "a\r\nb";
        let s = set(&[(3, 3)], 4);
        let r = backspace(text, &s, false);
        assert_eq!(r.text, "ab");
        assert_eq!(carets(&r.selections), [1]);
    }

    #[test]
    fn delete_apaga_o_caractere_seguinte_e_a_selecao() {
        let text = "abcdef";
        let s = set(&[(0, 0), (2, 4), (6, 6)], 6);
        let r = delete_forward(text, &s, false);
        assert_eq!(r.text, "bef");
        assert_eq!(carets(&r.selections), [0, 1, 3]);
    }

    #[test]
    fn por_palavra_apaga_ate_a_borda_e_une_faixas_que_se_sobrepoem() {
        let text = "uma frase boa";
        let s = set(&[(8, 8), (13, 13)], 13);
        let r = backspace(text, &s, true);
        assert_eq!(r.text, "uma e ");
        // Dois cursores cuja faixa se sobrepõe apagam a união, sem duplicar nem entrar em pânico.
        let text = "ab cd";
        let s = set(&[(4, 4), (5, 5)], 5);
        let r = backspace(text, &s, true);
        assert_eq!(r.text, "ab ");
        assert_eq!(r.selections.len(), 1);
        let r = delete_forward("ab cd ef", &set(&[(0, 0), (1, 1)], 8), true);
        assert_eq!(r.text, " cd ef");
    }

    #[test]
    fn enter_quebra_a_linha_em_cada_cursor_sem_continuar_lista() {
        let text = "- a\n- b";
        let s = set(&[(3, 3), (7, 7)], 7);
        let r = enter(text, &s);
        assert_eq!(r.text, "- a\n\n- b\n");
        assert_eq!(carets(&r.selections), [4, 9]);
    }

    #[test]
    fn mover_com_setas_e_seleciona_com_shift() {
        let text = "abc\nde\nfghij";
        let s = set(&[(1, 1), (5, 5)], 12);
        assert_eq!(
            carets(&move_selections(text, &s, Motion::Right, false)),
            [2, 6]
        );
        assert_eq!(
            carets(&move_selections(text, &s, Motion::Left, false)),
            [0, 4]
        );
        // Para baixo: coluna 1 -> coluna 1 da linha de baixo; "de" tem coluna 1 -> "fghij" col 1.
        assert_eq!(
            carets(&move_selections(text, &s, Motion::Down, false)),
            [5, 8]
        );
        // Para cima: da primeira linha vai ao começo do texto.
        assert_eq!(
            carets(&move_selections(text, &s, Motion::Up, false)),
            [0, 1]
        );
        let r = move_selections(text, &s, Motion::Right, true);
        assert_eq!(r.items(), [sel(1, 2), sel(5, 6)]);
        // Uma seleção vira cursor no começo (←) ou no fim (→).
        let s = set(&[(2, 4)], 12);
        assert_eq!(carets(&move_selections(text, &s, Motion::Left, false)), [2]);
        assert_eq!(
            carets(&move_selections(text, &s, Motion::Right, false)),
            [4]
        );
    }

    #[test]
    fn linha_curta_prende_o_cursor_no_fim_ao_subir_e_descer() {
        let text = "abcdef\nab\nabcdef";
        let s = set(&[(5, 5)], text.chars().count());
        let r = move_selections(text, &s, Motion::Down, false);
        assert_eq!(carets(&r), [9]);
        let r = move_selections(text, &s, Motion::Down, false);
        assert_eq!(
            carets(&move_selections(text, &r, Motion::Down, false)),
            [12]
        );
    }

    #[test]
    fn home_end_e_palavras() {
        let text = "um dois\r\nsete";
        let s = set(&[(3, 3), (10, 10)], text.chars().count());
        assert_eq!(
            carets(&move_selections(text, &s, Motion::LineStart, false)),
            [0, 9]
        );
        // O End para antes do \r\n.
        assert_eq!(
            carets(&move_selections(text, &s, Motion::LineEnd, false)),
            [7, 13]
        );
        assert_eq!(
            carets(&move_selections(text, &s, Motion::WordRight, false)),
            [7, 13]
        );
        assert_eq!(
            carets(&move_selections(text, &s, Motion::WordLeft, false)),
            [0, 9]
        );
        let r = move_selections(text, &s, Motion::LineEnd, true);
        assert_eq!(r.items(), [sel(3, 7), sel(10, 13)]);
    }

    #[test]
    fn seta_direita_atravessa_o_crlf_de_uma_vez() {
        let text = "a\r\nb";
        let s = set(&[(1, 1)], 4);
        assert_eq!(
            carets(&move_selections(text, &s, Motion::Right, false)),
            [3]
        );
        let s = set(&[(3, 3)], 4);
        assert_eq!(carets(&move_selections(text, &s, Motion::Left, false)), [1]);
    }

    #[test]
    fn ctrl_d_seleciona_a_palavra_e_depois_cada_ocorrencia_dando_a_volta() {
        let text = "foo bar foo baz foo";
        let s = set(&[(9, 9)], 19);
        let s = select_next_occurrence(text, &s);
        assert_eq!(s.items(), [sel(8, 11)], "a palavra sob o cursor");
        let s = select_next_occurrence(text, &s);
        assert_eq!(s.items(), [sel(8, 11), sel(16, 19)]);
        assert_eq!(s.primary(), sel(16, 19));
        // Volta ao começo: a ocorrência de 0..3.
        let s = select_next_occurrence(text, &s);
        assert_eq!(s.items(), [sel(0, 3), sel(8, 11), sel(16, 19)]);
        // Nada mais para acrescentar: o conjunto fica como está.
        assert_eq!(select_next_occurrence(text, &s), s);
    }

    #[test]
    fn ctrl_d_numa_palavra_inteira_nao_pega_o_meio_de_outra() {
        let text = "a casa a";
        let s = select_next_occurrence(text, &set(&[(0, 0)], 8));
        assert_eq!(s.items(), [sel(0, 1)]);
        let s = select_next_occurrence(text, &s);
        assert_eq!(
            s.items(),
            [sel(0, 1), sel(7, 8)],
            "o `a` de `casa` não conta"
        );
        // Uma seleção que não é palavra inteira acha o trecho em qualquer lugar.
        let text = "casa casa";
        let s = select_next_occurrence(text, &set(&[(1, 3)], 9));
        assert_eq!(s.items(), [sel(1, 3), sel(6, 8)]);
    }

    #[test]
    fn ctrl_d_sem_palavra_sob_o_cursor_nao_muda() {
        let text = "a  b";
        let s = set(&[(2, 2)], 4);
        assert_eq!(select_next_occurrence(text, &s), s);
    }

    #[test]
    fn ctrl_d_com_acento_e_emoji_conta_caracteres() {
        let text = "ação 😀 ação";
        let s = select_next_occurrence(text, &set(&[(1, 1)], 10));
        assert_eq!(s.items(), [sel(0, 4)]);
        let s = select_next_occurrence(text, &s);
        assert_eq!(s.items(), [sel(0, 4), sel(7, 11)]);
    }

    #[test]
    fn cursor_acima_e_abaixo_na_mesma_coluna() {
        let text = "abcdef\nab\nabcdef";
        let n = text.chars().count();
        let s = set(&[(5, 5)], n);
        let s = add_cursor_vertical(text, &s, false);
        assert_eq!(carets(&s), [5, 9], "linha curta prende no fim");
        let s = add_cursor_vertical(text, &s, false);
        // O da linha 3 parte do cursor mais baixo (coluna 2 da linha 2) e vai à coluna 2.
        assert_eq!(carets(&s), [5, 9, 12]);
        // Para cima parte do mais alto; na primeira linha não há nada acima.
        assert_eq!(add_cursor_vertical(text, &s, true), s);
        let de_baixo = set(&[(14, 14)], n);
        assert_eq!(carets(&add_cursor_vertical(text, &de_baixo, true)), [9, 14]);
        // Última linha: nada abaixo.
        assert_eq!(add_cursor_vertical(text, &de_baixo, false), de_baixo);
    }

    #[test]
    fn alt_clique_acrescenta_e_de_novo_no_mesmo_ponto_tira() {
        let s = set(&[(2, 2)], 10);
        let s = s.toggle_cursor(6, 10);
        assert_eq!(carets(&s), [2, 6]);
        assert_eq!(s.primary(), sel(6, 6));
        let s = s.toggle_cursor(2, 10);
        assert_eq!(carets(&s), [6]);
        // O último cursor não sai (e um cursor no mesmo ponto se funde com ele).
        assert_eq!(s.toggle_cursor(6, 10).len(), 1);
    }

    #[test]
    fn copiar_junta_as_selecoes_com_quebra_de_linha() {
        let text = "um dois tres";
        let s = set(&[(0, 2), (3, 7), (9, 9)], 12);
        assert_eq!(selected_text(text, &s).as_deref(), Some("um\ndois"));
        assert_eq!(selected_text(text, &set(&[(1, 1)], 12)), None);
    }

    // ------------------------------------------------------------ teste de propriedade

    const PEDACOS: [&str; 14] = [
        "a", "b", "ç", "é", "e\u{301}", "ñ", "😀", "漢", " ", "  ", "\n", "\r\n", ".", "_",
    ];

    fn texto_aleatorio(rng: &mut fastrand::Rng) -> String {
        (0..rng.usize(0..40))
            .map(|_| PEDACOS[rng.usize(0..PEDACOS.len())])
            .collect()
    }

    fn selecoes_aleatorias(rng: &mut fastrand::Rng, len: usize) -> Selections {
        let n = rng.usize(1..6);
        let items: Vec<Sel> = (0..n)
            .map(|_| {
                let a = rng.usize(0..=len);
                let h = if rng.bool() { a } else { rng.usize(0..=len) };
                sel(a, h)
            })
            .collect();
        let primary = rng.usize(0..n);
        Selections::new(items, primary, len)
    }

    fn normalizada(s: &Selections, len: usize) -> bool {
        !s.items().is_empty()
            && s.primary_index() < s.len()
            && s.items().iter().all(|x| x.anchor <= len && x.head <= len)
            && s.items().windows(2).all(|w| w[0].end() < w[1].start())
    }

    /// A referência: a mesma edição aplicada em cada posição, da direita para a esquerda, num
    /// `Vec<char>`, mais as posições esperadas dos cursores.
    fn referencia(text: &str, items: &[Sel], inserido: &str) -> (String, Vec<usize>) {
        let mut chars: Vec<char> = text.chars().collect();
        for s in items.iter().rev() {
            chars.splice(s.range(), inserido.chars());
        }
        let largura = inserido.chars().count();
        let mut deslocamento = 0isize;
        let mut caretas = Vec::new();
        for s in items {
            let nova = s.start() as isize + deslocamento + largura as isize;
            caretas.push(nova as usize);
            deslocamento += largura as isize - s.range().len() as isize;
        }
        (chars.into_iter().collect(), caretas)
    }

    #[test]
    fn propriedade_um_cursor_igual_a_string_editada_a_mao() {
        let mut rng = fastrand::Rng::with_seed(0x5EED_0001);
        for _ in 0..2000 {
            let text = texto_aleatorio(&mut rng);
            let len = text.chars().count();
            let a = rng.usize(0..=len);
            let h = rng.usize(0..=len);
            let s = Selections::new(vec![sel(a, h)], 0, len);
            let inserido = ["", "x", "é😀", "a\nb", "\r\n"][rng.usize(0..5)];
            let r = insert(&text, &s, inserido);
            // Na mão: bytes via char_indices.
            let mut manual = text.clone();
            let byte = |c: usize| text.char_indices().nth(c).map_or(text.len(), |(b, _)| b);
            manual.replace_range(byte(a.min(h))..byte(a.max(h)), inserido);
            assert_eq!(
                r.text, manual,
                "texto {text:?} sel {a}..{h} inserido {inserido:?}"
            );
            let depois = a.min(h) + inserido.chars().count();
            assert_eq!(r.selections.items(), [Sel::cursor(depois)]);
        }
    }

    #[test]
    fn propriedade_n_cursores_igual_a_edicao_da_direita_para_a_esquerda() {
        let mut rng = fastrand::Rng::with_seed(0x5EED_0002);
        for _ in 0..3000 {
            let text = texto_aleatorio(&mut rng);
            let len = text.chars().count();
            let s = selecoes_aleatorias(&mut rng, len);
            assert!(normalizada(&s, len));
            let inserido = ["", "x", "é😀", "✅ ", "a\nb", "e\u{301}"][rng.usize(0..6)];
            let r = insert(&text, &s, inserido);
            let (esperado, caretas) = referencia(&text, s.items(), inserido);
            assert_eq!(r.text, esperado, "texto {text:?} sels {:?}", s.items());
            let nova_len = r.text.chars().count();
            assert!(normalizada(&r.selections, nova_len), "{:?}", r.selections);
            // As posições esperadas, fundidas como o conjunto faz.
            let esperado_sel = Selections::new(
                caretas.into_iter().map(Sel::cursor).collect(),
                s.primary_index(),
                nova_len,
            );
            assert_eq!(r.selections, esperado_sel);
        }
    }

    #[test]
    fn propriedade_toda_operacao_deixa_o_conjunto_dentro_do_texto_e_normalizado() {
        let mut rng = fastrand::Rng::with_seed(0x5EED_0003);
        let movimentos = [
            Motion::Left,
            Motion::Right,
            Motion::Up,
            Motion::Down,
            Motion::LineStart,
            Motion::LineEnd,
            Motion::WordLeft,
            Motion::WordRight,
        ];
        for _ in 0..3000 {
            let text = texto_aleatorio(&mut rng);
            let len = text.chars().count();
            let s = selecoes_aleatorias(&mut rng, len);
            let por_palavra = rng.bool();
            for r in [
                backspace(&text, &s, por_palavra),
                delete_forward(&text, &s, por_palavra),
                enter(&text, &s),
                paste(&text, &s, "p\nq"),
            ] {
                let nova_len = r.text.chars().count();
                assert!(
                    normalizada(&r.selections, nova_len),
                    "{text:?} {:?}",
                    s.items()
                );
                // O texto só muda onde havia seleção ou vizinhança: nunca cresce além do inserido.
                assert!(nova_len <= len + 3 * s.len());
            }
            let motion = movimentos[rng.usize(0..movimentos.len())];
            let m = move_selections(&text, &s, motion, rng.bool());
            assert!(normalizada(&m, len), "{motion:?} {text:?} {:?}", s.items());
            for novo in [
                select_next_occurrence(&text, &s),
                add_cursor_vertical(&text, &s, rng.bool()),
                s.toggle_cursor(rng.usize(0..=len), len),
            ] {
                assert!(normalizada(&novo, len), "{text:?} {:?}", s.items());
            }
        }
    }

    #[test]
    fn propriedade_backspace_apaga_so_o_que_estava_marcado() {
        let mut rng = fastrand::Rng::with_seed(0x5EED_0004);
        for _ in 0..2000 {
            let text = texto_aleatorio(&mut rng);
            let len = text.chars().count();
            let s = selecoes_aleatorias(&mut rng, len);
            let r = backspace(&text, &s, false);
            // Cada cursor vazio apaga no máximo 2 caracteres (o \r\n) e cada seleção a sua faixa.
            let teto: usize = s
                .items()
                .iter()
                .map(|x| if x.is_empty() { 2 } else { x.range().len() })
                .sum();
            let apagados = len - r.text.chars().count();
            assert!(apagados <= teto, "{text:?} {:?}", s.items());
            // O que sobrou é uma subsequência do original.
            let mut original = text.chars();
            assert!(r.text.chars().all(|c| original.any(|o| o == c)));
        }
    }
}
