//! A formatação da barra do celular, sem Dioxus: texto e seleção entram, sai a menor troca.
//!
//! **Todas as posições de `aplicar`, `enter`, `inserir_anexo` e `Mudanca` são em unidades
//! UTF-16**, como o `selectionStart` da WebView (um emoji conta 2). A conversão para bytes fica
//! aqui dentro.
//!
//! As regras são as do app de mesa (`src/editor.rs`: `set_block_kind`, `apply_slash`, `wrap`,
//! `external_link`, `markdown_enter`, `markdown_indent`), para a mesma nota não mudar de forma
//! conforme o aparelho.
//!
//! O Enter no app é o `ui/enter.js` (aplicado na hora, onde foi dado); o `enter` daqui é a
//! referência dele nos testes. Onde o celular difere:
//!
//! - só com o cursor (sem seleção), transformar a linha deixa o **cursor** nela; a mesa
//!   selecionaria a linha, e no celular a tecla seguinte a apagaria;
//! - repetir o mesmo bloco (título, lista, numerada, tarefa, citação) volta a linha a texto
//!   (na mesa não muda nada);
//! - inserir um bloco numa linha com texto abre uma linha nova abaixo (a mesa só tem o menu `/`,
//!   que roda em linha vazia).

use std::ops::Range;

use chrono::NaiveDate;

use super::comentarios;
use super::markdown;

/// A menor troca a fazer no campo de texto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mudanca {
    /// O trecho do texto de antes que sai (UTF-16).
    pub trecho: Range<usize>,
    /// O que entra no lugar.
    pub novo: String,
    /// A seleção depois da troca, no texto novo (UTF-16).
    pub selecao: Range<usize>,
}

/// Um bloco: o que a linha vira ("Transformar em") ou o que o "+" insere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bloco {
    Texto,
    Titulo(u8),
    Lista,
    Numerada,
    Tarefa,
    Citacao,
    Codigo,
    Tabela,
    Divisor,
    Callout,
    Equacao,
    Mermaid,
    /// `[!multi-column]` com este número de colunas.
    Colunas(u8),
}

/// O que um botão da barra pede.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acao {
    Negrito,
    Italico,
    Tachado,
    Sublinhado,
    Codigo,
    MarcaTexto,
    Link,
    LinkInterno,
    Equacao,
    /// Muda o bloco das linhas tocadas pela seleção.
    Transformar(Bloco),
    /// Põe um bloco novo na linha vazia do cursor, ou numa linha nova logo abaixo.
    Inserir(Bloco),
    /// Diminui o recuo.
    Recuar,
    /// Aumenta o recuo.
    Avancar,
}

impl Bloco {
    fn de_codigo(codigo: &str) -> Option<Self> {
        Some(match codigo {
            "texto" => Self::Texto,
            "titulo1" => Self::Titulo(1),
            "titulo2" => Self::Titulo(2),
            "titulo3" => Self::Titulo(3),
            "titulo4" => Self::Titulo(4),
            "lista" => Self::Lista,
            "numerada" => Self::Numerada,
            "tarefa" => Self::Tarefa,
            "citacao" => Self::Citacao,
            "codigo" => Self::Codigo,
            "tabela" => Self::Tabela,
            "divisor" => Self::Divisor,
            "callout" => Self::Callout,
            "equacao" => Self::Equacao,
            "mermaid" => Self::Mermaid,
            "colunas2" => Self::Colunas(2),
            "colunas3" => Self::Colunas(3),
            _ => return None,
        })
    }

    /// Os blocos que são um prefixo na própria linha.
    fn de_linha(self) -> bool {
        matches!(
            self,
            Self::Titulo(_) | Self::Lista | Self::Numerada | Self::Tarefa | Self::Citacao
        )
    }
}

impl Acao {
    /// O `data-acao` do botão (ver `ui/barra.rs`).
    pub fn de_codigo(codigo: &str) -> Option<Self> {
        Some(match codigo {
            "negrito" => Self::Negrito,
            "italico" => Self::Italico,
            "tachado" => Self::Tachado,
            "sublinhado" => Self::Sublinhado,
            "codigo" => Self::Codigo,
            "marca" => Self::MarcaTexto,
            "link" => Self::Link,
            "link-interno" => Self::LinkInterno,
            "equacao" => Self::Equacao,
            "recuar" => Self::Recuar,
            "avancar" => Self::Avancar,
            outro => match outro.split_once('-')? {
                ("vira", bloco) => Self::Transformar(Bloco::de_codigo(bloco)?),
                ("novo", bloco) => Self::Inserir(Bloco::de_codigo(bloco)?),
                _ => return None,
            },
        })
    }
}

// ---------------------------------------------------------------- UTF-16

/// O byte onde começa a unidade UTF-16 `unidade`. No meio de um par substituto vale o começo do
/// caractere; além do fim é `None`.
fn byte_de(texto: &str, unidade: usize) -> Option<usize> {
    let mut visto = 0;
    for (byte, c) in texto.char_indices() {
        if unidade < visto + c.len_utf16() {
            return Some(byte);
        }
        visto += c.len_utf16();
    }
    (unidade == visto).then_some(texto.len())
}

fn unidade_de(texto: &str, byte: usize) -> usize {
    texto[..byte].encode_utf16().count()
}

/// A seleção em bytes, sempre do menor para o maior.
fn bytes_da_selecao(texto: &str, selecao: Range<usize>) -> Option<(usize, usize)> {
    let a = byte_de(texto, selecao.start.min(selecao.end))?;
    let b = byte_de(texto, selecao.start.max(selecao.end))?;
    Some((a, b))
}

/// O texto novo e a seleção nele, em bytes.
type Feito = (String, Range<usize>);

/// A diferença entre `antes` e `depois` como um trecho só. `dica` é o começo da seleção: entre
/// trocas equivalentes, fica a que começa ali.
fn mudanca(antes: &str, depois: String, selecao: Range<usize>, dica: usize) -> Mudanca {
    let (x, y) = (antes.as_bytes(), depois.as_bytes());
    let mut p = x
        .iter()
        .zip(y)
        .take_while(|(a, b)| a == b)
        .count()
        .min(dica);
    while !antes.is_char_boundary(p) || !depois.is_char_boundary(p) {
        p -= 1;
    }
    let mut s = x[p..]
        .iter()
        .rev()
        .zip(y[p..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    while !antes.is_char_boundary(antes.len() - s) || !depois.is_char_boundary(depois.len() - s) {
        s -= 1;
    }
    Mudanca {
        trecho: unidade_de(antes, p)..unidade_de(antes, antes.len() - s),
        novo: depois[p..depois.len() - s].to_string(),
        selecao: unidade_de(&depois, selecao.start)..unidade_de(&depois, selecao.end),
    }
}

// ---------------------------------------------------------------- entradas

/// Aplica a ação à seleção. `None` quando não há o que mudar (ou a ação não vale ali: bloco no
/// front matter ou dentro de código, por exemplo).
pub fn aplicar(texto: &str, selecao: Range<usize>, acao: Acao) -> Option<Mudanca> {
    let (a, b) = bytes_da_selecao(texto, selecao)?;
    let (depois, nova) = match acao {
        Acao::Negrito => marca(texto, a, b, "**", "**"),
        Acao::Italico => marca(texto, a, b, "*", "*"),
        Acao::Tachado => marca(texto, a, b, "~~", "~~"),
        Acao::Sublinhado => marca(texto, a, b, "<u>", "</u>"),
        Acao::Codigo => marca(texto, a, b, "`", "`"),
        Acao::MarcaTexto => marca(texto, a, b, "==", "=="),
        Acao::LinkInterno => marca(texto, a, b, "[[", "]]"),
        Acao::Equacao => marca(texto, a, b, "$", "$"),
        Acao::Link => link_externo(texto, a, b),
        Acao::Transformar(bloco) => transformar(texto, a, b, bloco)?,
        Acao::Inserir(bloco) => inserir(texto, a, b, bloco)?,
        Acao::Recuar => recuo(texto, a, b, true)?,
        Acao::Avancar => recuo(texto, a, b, false)?,
    };
    (depois != texto).then(|| mudanca(texto, depois, nova, a))
}

/// Enter em item de lista, tarefa ou citação: continua a marca; em item vazio, sai da lista.
/// `None` quando é um Enter comum (o campo faz o que sempre fez).
#[cfg(test)]
pub fn enter(texto: &str, selecao: Range<usize>) -> Option<Mudanca> {
    let (a, b) = bytes_da_selecao(texto, selecao)?;
    let (depois, nova) = continuar(texto, a, b)?;
    Some(mudanca(texto, depois, nova, a))
}

/// `![[nome]]` numa linha própria: na linha vazia do cursor ou logo abaixo dela. Nunca apaga a
/// seleção, nem entra no front matter ou no meio de um bloco de código.
pub fn inserir_anexo(texto: &str, selecao: Range<usize>, nome: &str) -> Option<Mudanca> {
    let (a, b) = bytes_da_selecao(texto, selecao)?;
    let frente = fim_do_front_matter(texto);
    let mut ponto = b.max(frente);
    // Dentro de código cercado a imagem apareceria como texto: vai para depois do bloco.
    let linha = inicio_da_linha(texto, ponto);
    if let Some(&(_, fim)) = blocos_de_codigo(texto, frente)
        .iter()
        .find(|&&(abre, fecha)| abre <= linha && linha < fecha)
    {
        ponto = fim;
    }
    let comeco = if ponto == b { a } else { ponto };
    let (mut depois, inicio, fim) = linha_para_bloco(texto, comeco, ponto, "");
    let quebra = nova_linha_em(&depois, fim);
    let bloco = format!("![[{nome}]]{quebra}");
    depois.replace_range(inicio..fim, &bloco);
    let cursor = inicio + bloco.len();
    Some(mudanca(texto, depois, cursor..cursor, a))
}

// ---------------------------------------------------------------- comentários

/// Por que o trecho escolhido não pode ser comentado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recusa {
    SemSelecao,
    Desenho,
    VariasLinhas,
    Lugar,
    JaComentado,
    SemTexto,
}

impl Recusa {
    pub fn aviso(self) -> &'static str {
        match self {
            Self::SemSelecao => "Selecione um trecho para comentar.",
            Self::Desenho => "Notas do Excalidraw não recebem comentários.",
            Self::VariasLinhas => "Para comentar, selecione um trecho de uma linha só.",
            Self::Lugar => {
                "Não dá para comentar esse trecho. Escolha palavras fora de código, fórmula, link e propriedades, sem cortar um negrito ou um marca-texto ao meio. Um %% solto antes do trecho também impede."
            }
            Self::JaComentado => "Esse trecho já tem um comentário.",
            Self::SemTexto => "O comentário ficou vazio.",
        }
    }
}

/// Onde o texto da linha começa, depois de recuo, `>`, marcador, caixa, `#` e `[!tipo]`.
fn comeco_do_conteudo(linha: &str) -> usize {
    let p = partes(linha);
    let n = linha.len() - p.conteudo.len();
    if linha[..n].contains('>')
        && let Some(resto) = p.conteudo.strip_prefix("[!")
        && let Some((_, depois)) = resto.split_once(']')
    {
        let depois = depois.strip_prefix(['-', '+']).unwrap_or(depois);
        return linha.len() - depois.trim_start().len();
    }
    n
}

/// Há um endereço escrito solto na linha que toca `a..b` (posições na linha)?
fn toca_endereco(linha: &str, a: usize, b: usize) -> bool {
    let minuscula = linha.to_ascii_lowercase();
    ["http://", "https://"].iter().any(|esquema| {
        // Até onde o último endereço foi: o que começa dentro dele termina no mesmo lugar, e não
        // se procura o fim de novo.
        let mut visto = 0;
        minuscula.match_indices(esquema).any(|(inicio, _)| {
            if inicio < visto {
                return false;
            }
            visto = linha[inicio..]
                .find(|c: char| c.is_whitespace() || c == '<' || c == '>')
                .map_or(linha.len(), |f| inicio + f);
            inicio < b && a < visto
        })
    })
}

/// Comenta o trecho selecionado: `==trecho==%%[Autor ]AAAA-MM-DD: texto%%`. Um trecho já marcado
/// ganha só o `%%`. Antes de devolver, o resultado é relido: se o comentário não ficaria preso
/// ao trecho, ou se a nota mudaria de forma, nada é feito.
pub fn comentar(
    texto: &str,
    selecao: Range<usize>,
    caminho: &str,
    comentario: &str,
    autor: &str,
    data: NaiveDate,
) -> Result<Mudanca, Recusa> {
    let (a, b) = bytes_da_selecao(texto, selecao).ok_or(Recusa::Lugar)?;
    if comentarios::e_desenho(caminho, texto) {
        return Err(Recusa::Desenho);
    }
    let escolhido = &texto[a..b];
    if escolhido.trim().is_empty() {
        return Err(Recusa::SemSelecao);
    }
    let mut a = a + escolhido.len() - escolhido.trim_start().len();
    let b = a + escolhido.trim().len();
    if texto[a..b].contains('\n') {
        return Err(Recusa::VariasLinhas);
    }
    if a < fim_do_front_matter(texto) {
        return Err(Recusa::Lugar);
    }
    // Quem seleciona desde o começo da linha não leva o marcador da lista junto.
    let inicio = inicio_da_linha(texto, a);
    let linha = &texto[inicio..fim_da_linha(texto, a)];
    a = a.max(inicio + comeco_do_conteudo(linha));
    if a >= b {
        return Err(Recusa::Lugar);
    }
    a = b - texto[a..b].trim_start().len();
    let toca = |r: &Range<usize>| r.start < b && a < r.end;
    if texto[a..b].contains("%%")
        || toca_endereco(linha, a - inicio, b - inicio)
        || comentarios::achar(texto, caminho).iter().any(toca)
    {
        return Err(Recusa::Lugar);
    }
    let zonas = comentarios::zonas(texto);
    let antes = markdown::estrutura(texto, caminho);
    let tocadas: Vec<(usize, usize)> = antes
        .marcas
        .iter()
        .copied()
        .filter(|&(abre, fecha)| toca(&(abre..fecha + 2)))
        .collect();
    let marcado = match tocadas[..] {
        [] => None,
        [(abre, fecha)] if a >= abre && b <= fecha + 2 => Some((abre, fecha)),
        _ => return Err(Recusa::Lugar),
    };
    match marcado {
        Some((abre, fecha)) => {
            if antes.comentarios.iter().any(|c| c.fecha == fecha) {
                return Err(Recusa::JaComentado);
            }
            if zonas
                .links
                .iter()
                .any(|l| l.start < abre && l.end >= fecha + 2)
            {
                return Err(Recusa::Lugar);
            }
        }
        None => {
            if zonas.links.iter().chain(&zonas.literais).any(toca)
                || texto[..a].ends_with(['=', '\\'])
                || texto[b..].starts_with('=')
                || texto[a..b].starts_with('=')
                || texto[a..b].ends_with(['=', '\\'])
            {
                return Err(Recusa::Lugar);
            }
        }
    }
    // Numa tabela, um `|` digitado partiria a célula.
    let na_tabela = zonas.tabelas.iter().any(|t| t.contains(&a));
    let limpo = |s: &str| {
        if na_tabela {
            s.replace('|', "/")
        } else {
            s.to_string()
        }
    };
    let (comentario, autor) = (limpo(comentario), limpo(autor));
    // Uma crase solta no comentário pode prender o `%%` de fecho: vira apóstrofo.
    for tentativa in [comentario.clone(), comentario.replace('`', "'")] {
        let corpo = comentarios::montar(&autor, data, &tentativa).ok_or(Recusa::SemTexto)?;
        let mut t = texto.to_string();
        let (abre, fecha, cursor, marcas_novas) = match marcado {
            Some((abre, fecha)) => {
                t.insert_str(fecha + 2, &corpo);
                (abre, fecha, fecha + 2 + corpo.len(), 0)
            }
            None => {
                t.insert_str(b, &format!("=={corpo}"));
                t.insert_str(a, "==");
                (a, b + 2, b + 4 + corpo.len(), 1)
            }
        };
        let depois = markdown::estrutura(&t, caminho);
        if depois.forma == antes.forma
            && depois.marcas.len() == antes.marcas.len() + marcas_novas
            && depois.comentarios.len() == antes.comentarios.len() + 1
            && depois
                .comentarios
                .iter()
                .any(|c| c.abre == abre && c.fecha == fecha)
        {
            return Ok(mudanca(texto, t, cursor..cursor, a));
        }
    }
    Err(Recusa::Lugar)
}

// ---------------------------------------------------------------- marcas

/// Se `a..b` já está entre `abre` e `fecha`. O itálico (`*` sozinho) só conta com número ímpar
/// de `*` coladas de cada lado, para não confundir com o negrito.
fn envolvido(texto: &str, a: usize, b: usize, abre: &str, fecha: &str) -> bool {
    let italico = abre == "*" && fecha == "*";
    let ha_italico = !italico
        || (texto[..a].bytes().rev().take_while(|c| *c == b'*').count() % 2 == 1
            && texto[b..].bytes().take_while(|c| *c == b'*').count() % 2 == 1);
    texto[..a].ends_with(abre) && texto[b..].starts_with(fecha) && ha_italico
}

/// Põe as marcas em volta da seleção, ou tira se já estão lá.
fn marca(texto: &str, a: usize, b: usize, abre: &str, fecha: &str) -> Feito {
    let mut t = texto.to_string();
    if envolvido(texto, a, b, abre, fecha) {
        t.replace_range(b..b + fecha.len(), "");
        t.replace_range(a - abre.len()..a, "");
        (t, a - abre.len()..b - abre.len())
    } else {
        t.insert_str(b, fecha);
        t.insert_str(a, abre);
        (t, a + abre.len()..b + abre.len())
    }
}

/// `[seleção](|)`; se a seleção já é um endereço, `[|](endereço)`.
fn link_externo(texto: &str, a: usize, b: usize) -> Feito {
    let escolhido = &texto[a..b];
    let endereco = (escolhido.starts_with("http://") || escolhido.starts_with("https://"))
        && !escolhido.contains(char::is_whitespace);
    let mut t = texto.to_string();
    let cursor = if endereco {
        t.replace_range(a..b, &format!("[]({escolhido})"));
        a + 1
    } else {
        t.replace_range(a..b, &format!("[{escolhido}]()"));
        a + escolhido.len() + 3
    };
    (t, cursor..cursor)
}

// ---------------------------------------------------------------- linhas

fn inicio_da_linha(texto: &str, byte: usize) -> usize {
    texto[..byte].rfind('\n').map_or(0, |i| i + 1)
}

/// O fim do conteúdo da linha que passa por `byte`, sem a quebra (nem o `\r`).
fn fim_da_linha(texto: &str, byte: usize) -> usize {
    let fim = texto[byte..].find('\n').map_or(texto.len(), |i| byte + i);
    if fim < texto.len() && texto[..fim].ends_with('\r') {
        fim - 1
    } else {
        fim
    }
}

/// O fim de linha da linha que contém `byte`; a última, sem quebra, usa o da nota.
fn nova_linha_em(texto: &str, byte: usize) -> &'static str {
    let crlf = match texto[byte..].find('\n') {
        Some(i) => texto[..byte + i].ends_with('\r'),
        None => texto.contains("\r\n"),
    };
    if crlf { "\r\n" } else { "\n" }
}

/// As linhas que a seleção toca: do começo da primeira ao fim da última, sem o `\n`. Uma seleção
/// que termina no começo de uma linha não a inclui.
fn linhas_tocadas(texto: &str, a: usize, b: usize) -> (usize, usize) {
    let primeira = inicio_da_linha(texto, a);
    let b = if b > a && texto.as_bytes()[b - 1] == b'\n' {
        b - 1
    } else {
        b
    };
    let ultima = texto[b..].find('\n').map_or(texto.len(), |i| b + i);
    (primeira, ultima)
}

/// Fim do front matter YAML (depois da linha `---` que fecha), ou 0.
fn fim_do_front_matter(texto: &str) -> usize {
    let sem_marca = texto.strip_prefix('\u{feff}').unwrap_or(texto);
    let Some(corpo) = sem_marca
        .strip_prefix("---\n")
        .or_else(|| sem_marca.strip_prefix("---\r\n"))
    else {
        return 0;
    };
    let mut fim = texto.len() - corpo.len();
    for linha in corpo.split_inclusive('\n') {
        fim += linha.len();
        if linha.trim_end() == "---" {
            return fim;
        }
    }
    0
}

fn abre_cerca(linha: &str) -> Option<(u8, usize)> {
    let sem = linha.trim_start_matches(' ');
    if linha.len() - sem.len() > 3 {
        return None;
    }
    let marca = *sem.as_bytes().first()?;
    if marca != b'`' && marca != b'~' {
        return None;
    }
    let n = sem.bytes().take_while(|&c| c == marca).count();
    (n >= 3 && !(marca == b'`' && sem[n..].contains('`'))).then_some((marca, n))
}

fn fecha_cerca(linha: &str, marca: u8, n: usize) -> bool {
    let sem = linha.trim_start_matches(' ');
    let conta = sem.bytes().take_while(|&c| c == marca).count();
    linha.len() - sem.len() <= 3 && conta >= n && sem[conta..].trim().is_empty()
}

/// Blocos de código cercados a partir de `desde`: (início da linha que abre, fim da que fecha,
/// sem a quebra). Sem fechamento, vai até o fim do texto.
fn blocos_de_codigo(texto: &str, desde: usize) -> Vec<(usize, usize)> {
    let mut blocos = Vec::new();
    let mut aberto = None;
    let mut inicio = desde;
    for linha in texto[desde..].split_inclusive('\n') {
        let conteudo = linha.trim_end_matches(['\r', '\n']).trim_start();
        match aberto {
            None => aberto = abre_cerca(conteudo).map(|(m, n)| (inicio, m, n)),
            Some((abriu, m, n)) if fecha_cerca(conteudo, m, n) => {
                blocos.push((abriu, inicio + linha.trim_end_matches(['\r', '\n']).len()));
                aberto = None;
            }
            _ => {}
        }
        inicio += linha.len();
    }
    if let Some((abriu, _, _)) = aberto {
        blocos.push((abriu, texto.len()));
    }
    blocos
}

/// A linha que começa em `inicio` está dentro de uma cerca (as cercas incluídas)?
fn em_codigo(texto: &str, inicio: usize) -> bool {
    blocos_de_codigo(texto, fim_do_front_matter(texto))
        .iter()
        .any(|&(abre, fecha)| {
            abre <= inicio && (inicio < fecha || (fecha == texto.len() && inicio == fecha))
        })
}

/// Se `primeira..ultima` está exatamente entre uma cerca de abertura e uma de fechamento,
/// devolve (início da linha de antes, fim da linha de depois).
fn cerca_em_volta(
    texto: &str,
    primeira: usize,
    ultima: usize,
    blocos: &[(usize, usize)],
) -> Option<(usize, usize)> {
    if primeira == 0 || ultima >= texto.len() {
        return None;
    }
    let antes = inicio_da_linha(texto, primeira - 1);
    let depois = texto[ultima + 1..]
        .find('\n')
        .map_or(texto.len(), |i| ultima + 1 + i);
    let depois = depois - usize::from(texto[..depois].ends_with('\r'));
    let (m, n) = abre_cerca(texto[antes..primeira - 1].trim_start())?;
    let fecha = fecha_cerca(texto[ultima + 1..depois].trim_start(), m, n);
    (fecha && blocos.contains(&(antes, depois))).then_some((antes, depois))
}

// ---------------------------------------------------------------- prefixos

fn prefixo_de_titulo(resto: &str) -> Option<(u8, &str)> {
    let cerquilhas = resto.bytes().take_while(|c| *c == b'#').count();
    let depois = resto[cerquilhas..].strip_prefix(' ')?;
    (1..=6)
        .contains(&cerquilhas)
        .then_some((cerquilhas as u8, depois))
}

fn prefixo_de_tarefa(resto: &str) -> Option<&str> {
    let b = resto.as_bytes();
    let marcador = b.len() >= 5
        && matches!(b[0], b'-' | b'*' | b'+')
        && b[1] == b' '
        && b[2] == b'['
        && matches!(b[3], b' ' | b'x' | b'X')
        && b[4] == b']';
    if !marcador {
        return None;
    }
    match b.get(5) {
        None => Some(""),
        Some(b' ') => Some(&resto[6..]),
        Some(_) => None,
    }
}

fn prefixo_de_marcador(resto: &str) -> Option<&str> {
    let b = resto.as_bytes();
    (matches!(b.first(), Some(b'-' | b'*' | b'+')) && b.get(1) == Some(&b' ')).then(|| &resto[2..])
}

fn prefixo_numerado(resto: &str) -> Option<&str> {
    let n = resto.bytes().take_while(|c| c.is_ascii_digit()).count();
    if !(1..=9).contains(&n) {
        return None;
    }
    let b = resto.as_bytes();
    (matches!(b.get(n), Some(b'.' | b')')) && b.get(n + 1) == Some(&b' ')).then(|| &resto[n + 2..])
}

/// As partes de uma linha: recuo, o prefixo de fora (o tipo), se há caixa de tarefa e o texto
/// (sempre um sufixo da linha).
struct Partes<'a> {
    recuo: &'a str,
    tipo: Option<Bloco>,
    tarefa: bool,
    conteudo: &'a str,
}

fn um_prefixo(resto: &str) -> Option<(Bloco, bool, &str)> {
    if let Some((nivel, depois)) = prefixo_de_titulo(resto) {
        Some((Bloco::Titulo(nivel), false, depois))
    } else if let Some(depois) = resto.strip_prefix('>') {
        Some((
            Bloco::Citacao,
            false,
            depois.strip_prefix(' ').unwrap_or(depois),
        ))
    } else if let Some(depois) = prefixo_de_tarefa(resto) {
        Some((Bloco::Tarefa, true, depois))
    } else if let Some(depois) = prefixo_de_marcador(resto) {
        Some((Bloco::Lista, false, depois))
    } else {
        prefixo_numerado(resto).map(|depois| (Bloco::Numerada, false, depois))
    }
}

fn partes(linha: &str) -> Partes<'_> {
    let n = linha.len() - linha.trim_start_matches([' ', '\t']).len();
    let mut resto = &linha[n..];
    let mut tipo = None;
    let mut tarefa = false;
    while let Some((achado, e_tarefa, depois)) = um_prefixo(resto) {
        tipo.get_or_insert(achado);
        tarefa |= e_tarefa;
        resto = depois;
        // Só a citação envolve outro bloco. Depois do marcador de lista, apenas um título ainda é
        // prefixo; o resto (`2024.`) é texto.
        match achado {
            Bloco::Citacao => {}
            Bloco::Titulo(_) => break,
            _ => {
                if let Some((_, depois)) = prefixo_de_titulo(resto) {
                    resto = depois;
                }
                break;
            }
        }
    }
    Partes {
        recuo: &linha[..n],
        tipo,
        tarefa,
        conteudo: resto,
    }
}

/// A linha nova para `bloco`. Título sai sem recuo; linha em branco fica como está, exceto na
/// citação, que vira `>`. `numero` conta as linhas numeradas.
fn linha_como(linha: &str, bloco: Bloco, numero: &mut usize) -> String {
    let p = partes(linha);
    if linha.trim().is_empty() {
        return if bloco == Bloco::Citacao {
            format!("{}>{}", p.recuo, &linha[p.recuo.len()..])
        } else {
            linha.to_string()
        };
    }
    let (recuo, conteudo) = (p.recuo, p.conteudo);
    match bloco {
        Bloco::Texto => format!("{recuo}{conteudo}"),
        Bloco::Titulo(nivel) => {
            format!("{} {conteudo}", "#".repeat(usize::from(nivel.clamp(1, 6))))
        }
        Bloco::Lista => format!("{recuo}- {conteudo}"),
        Bloco::Numerada => {
            *numero += 1;
            format!("{recuo}{numero}. {conteudo}")
        }
        Bloco::Tarefa if p.tarefa => linha.to_string(),
        Bloco::Tarefa => format!("{recuo}- [ ] {conteudo}"),
        Bloco::Citacao => format!("{recuo}> {conteudo}"),
        _ => linha.to_string(),
    }
}

/// `set_block_kind` da mesa: transforma cada linha tocada. Devolve o texto novo e a faixa das
/// linhas transformadas nele.
fn mudar_bloco(texto: &str, a: usize, b: usize, bloco: Bloco) -> Option<Feito> {
    let (primeira, fim) = linhas_tocadas(texto, a, b);
    let frente = fim_do_front_matter(texto);
    if primeira < frente {
        return None;
    }
    // O `\r` do fim de linha CRLF fica onde está.
    let ultima = fim - usize::from(texto[primeira..fim].ends_with('\r'));
    let blocos = blocos_de_codigo(texto, frente);
    let dentro = blocos
        .iter()
        .any(|&(abre, fecha)| abre <= ultima && fecha > primeira)
        || em_codigo(texto, primeira);
    let mut t = texto.to_string();
    if bloco == Bloco::Codigo {
        if let Some((abre, fecha)) = cerca_em_volta(texto, primeira, fim, &blocos) {
            let miolo = &texto[primeira..ultima];
            t.replace_range(abre..fecha, miolo);
            return Some((t, abre..abre + miolo.len()));
        }
        if dentro {
            return None;
        }
        let miolo = &texto[primeira..ultima];
        let nl = nova_linha_em(texto, primeira);
        t.replace_range(primeira..ultima, &format!("```{nl}{miolo}{nl}```"));
        let comeco = primeira + 3 + nl.len();
        return Some((t, comeco..comeco + miolo.len()));
    }
    if dentro {
        return None;
    }
    let mut numero = 0;
    let feito = texto[primeira..ultima]
        .split('\n')
        .map(|linha| {
            let (conteudo, cr) = linha.strip_suffix('\r').map_or((linha, ""), |c| (c, "\r"));
            format!("{}{cr}", linha_como(conteudo, bloco, &mut numero))
        })
        .collect::<Vec<_>>()
        .join("\n");
    if feito == texto[primeira..ultima] {
        return None;
    }
    t.replace_range(primeira..ultima, &feito);
    Some((t, primeira..primeira + feito.len()))
}

/// Todas as linhas com texto da faixa já são do tipo `bloco`?
fn ja_e(texto: &str, primeira: usize, ultima: usize, bloco: Bloco) -> bool {
    let mut alguma = false;
    for linha in texto[primeira..ultima].split('\n') {
        let linha = linha.strip_suffix('\r').unwrap_or(linha);
        if linha.trim().is_empty() {
            continue;
        }
        let p = partes(linha);
        let igual = match bloco {
            Bloco::Tarefa => p.tarefa,
            outro => p.tipo == Some(outro),
        };
        if !igual {
            return false;
        }
        alguma = true;
    }
    alguma
}

fn transformar(texto: &str, a: usize, b: usize, bloco: Bloco) -> Option<Feito> {
    if matches!(
        bloco,
        Bloco::Tabela
            | Bloco::Divisor
            | Bloco::Callout
            | Bloco::Equacao
            | Bloco::Mermaid
            | Bloco::Colunas(_)
    ) {
        return inserir(texto, a, b, bloco);
    }
    let (primeira, fim) = linhas_tocadas(texto, a, b);
    if primeira < fim_do_front_matter(texto) {
        return None;
    }
    let ultima = fim - usize::from(texto[primeira..fim].ends_with('\r'));
    // Linha vazia: é o `apply_slash` (a marca entra e o cursor fica depois dela).
    let uma_so = !texto[primeira..ultima].contains('\n');
    if uma_so && texto[primeira..ultima].trim().is_empty() && !em_codigo(texto, primeira) {
        if bloco == Bloco::Texto {
            return None;
        }
        let (t, cursor) = bloco_na_linha(texto, primeira, ultima, bloco)?;
        return Some((t, cursor..cursor));
    }
    let (bloco, (t, faixa)) = match mudar_bloco(texto, a, b, bloco) {
        Some(feito) => (bloco, feito),
        // A mesa não faz nada ao repetir o bloco; aqui o mesmo botão volta a linha a texto.
        None if bloco.de_linha() && ja_e(texto, primeira, ultima, bloco) => {
            (Bloco::Texto, mudar_bloco(texto, a, b, Bloco::Texto)?)
        }
        None => return None,
    };
    if a != b {
        return Some((t, faixa));
    }
    // Só o cursor: ele fica no mesmo lugar do texto, sem selecionar nada.
    let cursor = if bloco == Bloco::Codigo {
        (faixa.start + a.saturating_sub(primeira)).min(faixa.end)
    } else {
        let depois_do_cursor = ultima.saturating_sub(a);
        let linha = &t[faixa.clone()];
        let prefixo = linha.len() - partes(linha).conteudo.len();
        let mut c = faixa
            .end
            .saturating_sub(depois_do_cursor)
            .max(faixa.start + prefixo);
        while !t.is_char_boundary(c) {
            c -= 1;
        }
        c
    };
    Some((t, cursor..cursor))
}

// ---------------------------------------------------------------- blocos novos

/// Uma linha vazia para o bloco novo: a do cursor, se já está vazia, ou uma aberta logo abaixo
/// (depois da tabela inteira, se o cursor está numa). Devolve o texto e os limites da linha.
fn linha_para_bloco(texto: &str, a: usize, b: usize, recuo_novo: &str) -> (String, usize, usize) {
    let (_, fim) = linhas_tocadas(texto, a, b);
    let mut inicio = inicio_da_linha(texto, fim);
    let mut conteudo = fim_da_linha(texto, inicio);
    if texto[inicio..conteudo].trim().is_empty() {
        return (texto.to_string(), inicio, conteudo);
    }
    if texto[inicio..conteudo].trim_start().starts_with('|') {
        while let Some(quebra) = texto[conteudo..].find('\n') {
            let proxima = conteudo + quebra + 1;
            let fim_da_proxima = fim_da_linha(texto, proxima);
            if !texto[proxima..fim_da_proxima].trim_start().starts_with('|') {
                break;
            }
            inicio = proxima;
            conteudo = fim_da_proxima;
        }
    }
    let nl = nova_linha_em(texto, inicio);
    let mut t = texto.to_string();
    t.insert_str(conteudo, &format!("{nl}{recuo_novo}"));
    let novo_inicio = conteudo + nl.len();
    (t, novo_inicio, novo_inicio + recuo_novo.len())
}

/// Os fins de linha em branco antes e depois de um bloco que precisa ficar separado.
fn folga(texto: &str, inicio: usize, fim: usize) -> (&'static str, &'static str) {
    let antes = &texto[..inicio];
    let depois = &texto[fim..];
    let a = if antes.is_empty() || antes.ends_with("\n\n") || antes.ends_with("\n\r\n") {
        ""
    } else if antes.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let d = if depois.is_empty() {
        "\n"
    } else if depois.starts_with("\n\n") || depois.starts_with("\r\n\r\n") {
        ""
    } else if depois.starts_with('\n') || depois.starts_with("\r\n") {
        "\n"
    } else {
        "\n\n"
    };
    (a, d)
}

/// `apply_slash` da mesa sobre a linha vazia `inicio..fim`. Devolve o texto e o cursor.
fn bloco_na_linha(texto: &str, inicio: usize, fim: usize, bloco: Bloco) -> Option<(String, usize)> {
    let recuo = &texto[inicio..fim];
    let anterior = match inicio.checked_sub(1) {
        Some(i) => texto[..i].rsplit('\n').next().unwrap_or(""),
        None => "",
    };
    let anterior_tem_texto = !anterior.trim().is_empty();
    let anterior_e_citacao = anterior.trim_start().starts_with('>');
    let nl = nova_linha_em(texto, fim);
    // A linha de baixo com texto continuaria a citação ou o callout ("continuação preguiçosa").
    let abaixo = texto[fim..]
        .strip_prefix("\r\n")
        .or_else(|| texto[fim..].strip_prefix('\n'))
        .is_some_and(|d| !d.split('\n').next().unwrap_or("").trim().is_empty());
    let mut t = texto.to_string();
    let cursor = match bloco {
        Bloco::Texto => return None,
        Bloco::Titulo(_) | Bloco::Lista | Bloco::Numerada | Bloco::Tarefa | Bloco::Citacao => {
            let mut linha = linha_como(&format!("{recuo}x"), bloco, &mut 0);
            linha.pop();
            let cursor = inicio + linha.len();
            if bloco == Bloco::Citacao && abaixo {
                linha.push_str(nl);
            }
            t.replace_range(inicio..fim, &linha);
            cursor
        }
        Bloco::Codigo | Bloco::Equacao => {
            let cerca = if bloco == Bloco::Codigo { "```" } else { "$$" };
            t.replace_range(
                inicio..fim,
                &format!("{recuo}{cerca}{nl}{recuo}{nl}{recuo}{cerca}"),
            );
            inicio + recuo.len() + cerca.len() + nl.len() + recuo.len()
        }
        Bloco::Mermaid => {
            let desenho = format!(
                "{recuo}```mermaid{nl}{recuo}flowchart LR{nl}{recuo}    A[Início] --> B[Fim]"
            );
            t.replace_range(inicio..fim, &format!("{desenho}{nl}{recuo}```"));
            inicio + desenho.len()
        }
        Bloco::Tabela => {
            let tabela = ["|     |     |", "| --- | --- |", "|     |     |"].join(nl);
            let (antes, depois) = folga(texto, inicio, fim);
            let (antes, depois) = (antes.replace('\n', nl), depois.replace('\n', nl));
            t.replace_range(inicio..fim, &format!("{antes}{tabela}{depois}"));
            // O cursor entra na primeira célula do cabeçalho.
            inicio + antes.len() + 2
        }
        Bloco::Divisor => {
            // `---` na primeira linha abriria um front matter.
            let marca = if inicio == 0 { "***" } else { "---" };
            let antes = if anterior_tem_texto { nl } else { "" };
            let pronto = format!("{antes}{marca}{nl}");
            t.replace_range(inicio..fim, &pronto);
            inicio + pronto.len()
        }
        Bloco::Callout => {
            let antes = if anterior_e_citacao { nl } else { "" };
            let mut pronto = format!("{antes}{recuo}> [!note]{nl}{recuo}> ");
            let cursor = inicio + pronto.len();
            if abaixo {
                pronto.push_str(nl);
            }
            t.replace_range(inicio..fim, &pronto);
            cursor
        }
        Bloco::Colunas(colunas) => {
            // O formato de docs/bruno/PLANO-BLOCOS.md: a linha `>` vazia separa as colunas.
            // Como no computador, um parágrafo acima fica separado por uma linha em branco.
            let antes = if anterior_tem_texto { nl } else { "" };
            let mut pronto = format!("{antes}{recuo}> [!multi-column]{nl}{recuo}>{nl}");
            let mut cursor = 0;
            for i in 1..=colunas {
                if i > 1 {
                    pronto.push_str(&format!("{nl}{recuo}>{nl}"));
                }
                pronto.push_str(&format!("{recuo}> > [!note] Coluna {i}{nl}{recuo}> > "));
                if i == 1 {
                    cursor = inicio + pronto.len();
                }
            }
            if abaixo {
                pronto.push_str(nl);
            }
            t.replace_range(inicio..fim, &pronto);
            cursor
        }
    };
    Some((t, cursor))
}

fn inserir(texto: &str, a: usize, b: usize, bloco: Bloco) -> Option<Feito> {
    let (_, fim) = linhas_tocadas(texto, a, b);
    let inicio = inicio_da_linha(texto, fim);
    if inicio < fim_do_front_matter(texto) || em_codigo(texto, inicio) || bloco == Bloco::Texto {
        return None;
    }
    // Um item novo abaixo de outro item fica no mesmo nível dele.
    let atual = partes(&texto[inicio..fim_da_linha(texto, inicio)]);
    let e_lista = |b: Bloco| matches!(b, Bloco::Lista | Bloco::Numerada | Bloco::Tarefa);
    let recuo = if e_lista(bloco) && atual.tipo.is_some_and(e_lista) {
        atual.recuo
    } else {
        ""
    };
    let (preparado, inicio, fim) = linha_para_bloco(texto, a, b, recuo);
    let (t, cursor) = bloco_na_linha(&preparado, inicio, fim, bloco)?;
    Some((t, cursor..cursor))
}

// ---------------------------------------------------------------- recuo

/// Quantos bytes de prefixo de citação (`> > `) a linha tem.
fn prefixo_de_citacao(linha: &str) -> usize {
    let mut fim = 0;
    loop {
        let resto = &linha[fim..];
        let espacos = resto.bytes().take_while(|c| *c == b' ').count();
        if espacos > 3 || !resto[espacos..].starts_with('>') {
            return fim;
        }
        fim += espacos + 1;
        if linha[fim..].starts_with(' ') {
            fim += 1;
        }
    }
}

/// A linha é um item de lista (depois da citação e do recuo)?
fn e_item(linha: &str) -> bool {
    let resto = linha[prefixo_de_citacao(linha)..]
        .trim_start_matches([' ', '\t'])
        .trim_end_matches('\r');
    matches!(resto, "-" | "*" | "+")
        || prefixo_de_marcador(resto).is_some()
        || prefixo_numerado(resto).is_some()
}

/// `markdown_indent` da mesa: um tab a mais, ou um tab (ou até 4 espaços) a menos, em cada linha
/// tocada. Só o cursor avança apenas item de lista.
fn recuo(texto: &str, a: usize, b: usize, diminuir: bool) -> Option<Feito> {
    let primeira = inicio_da_linha(texto, a);
    let fim_primeira = fim_da_linha(texto, primeira);
    if a == b
        && !diminuir
        && (em_codigo(texto, primeira) || !e_item(&texto[primeira..fim_primeira]))
    {
        return None;
    }
    let (primeira, ultima) = linhas_tocadas(texto, a, b);
    let mut trocas: Vec<(usize, usize)> = Vec::new();
    let mut inicio = primeira;
    for linha in texto[primeira..ultima].split_inclusive('\n') {
        // O `>` de uma citação fica fora do recuo; dentro de código ele é texto.
        let prefixo = if em_codigo(texto, inicio) {
            0
        } else {
            prefixo_de_citacao(linha)
        };
        let tirar = if !diminuir {
            0
        } else if linha.as_bytes().get(prefixo) == Some(&b'\t') {
            1
        } else {
            linha[prefixo..]
                .bytes()
                .take(4)
                .take_while(|c| *c == b' ')
                .count()
        };
        if !diminuir || tirar > 0 {
            trocas.push((inicio + prefixo, tirar));
        }
        inicio += linha.len();
    }
    let mut selecao = a..b;
    for &(posicao, tirar) in trocas.iter().rev() {
        for ponta in [&mut selecao.start, &mut selecao.end] {
            if *ponta >= posicao {
                *ponta =
                    posicao + (*ponta - posicao).saturating_sub(tirar) + usize::from(!diminuir);
            }
        }
    }
    let mut t = String::with_capacity(texto.len() + trocas.len());
    let mut copiado = 0;
    for &(posicao, tirar) in &trocas {
        t.push_str(&texto[copiado..posicao]);
        if !diminuir {
            t.push('\t');
        }
        copiado = posicao + tirar;
    }
    t.push_str(&texto[copiado..]);
    Some((t, selecao))
}

// ---------------------------------------------------------------- Enter

/// O começo de uma linha de lista ou citação.
#[cfg(test)]
struct Comeco<'a> {
    recuo: &'a str,
    citacao: &'a str,
    /// `-`, `*` ou `+`.
    marcador: Option<char>,
    /// O número e o `.` ou `)`.
    numero: Option<(&'a str, char)>,
    tarefa: bool,
    /// Bytes até o texto do item.
    fim: usize,
}

#[cfg(test)]
fn comeco_de_item(linha: &str) -> Comeco<'_> {
    let branco = |c: &char| *c == ' ' || *c == '\t';
    let n = linha.len() - linha.trim_start_matches([' ', '\t']).len();
    let mut i = n;
    while linha[i..].starts_with('>') {
        i += 1;
        if linha[i..].starts_with(' ') {
            i += 1;
        }
    }
    let citacao = &linha[n..i];
    let resto = &linha[i..];
    let mut marcador = None;
    let mut numero = None;
    let digitos = resto.bytes().take_while(u8::is_ascii_digit).count();
    let depois_do_sinal = if let Some(c @ ('-' | '*' | '+')) = resto.chars().next() {
        Some((1, Some(c), None))
    } else if digitos > 0 {
        match resto[digitos..].chars().next() {
            Some(d @ ('.' | ')')) => Some((digitos + 1, None, Some((&resto[..digitos], d)))),
            _ => None,
        }
    } else {
        None
    };
    if let Some((tamanho, m, num)) = depois_do_sinal {
        let espacos = resto[tamanho..].chars().take_while(branco).count();
        if espacos > 0 {
            marcador = m;
            numero = num;
            i += tamanho + espacos;
        }
    }
    let mut tarefa = false;
    let caixa = linha.as_bytes();
    if caixa.get(i) == Some(&b'[')
        && matches!(caixa.get(i + 1), Some(b' ' | b'x' | b'X'))
        && caixa.get(i + 2) == Some(&b']')
    {
        let espacos = linha[i + 3..].chars().take_while(branco).count();
        if espacos > 0 {
            tarefa = true;
            i += 3 + espacos;
        }
    }
    Comeco {
        recuo: &linha[..n],
        citacao,
        marcador,
        numero,
        tarefa,
        fim: i,
    }
}

/// `markdown_enter` da mesa.
#[cfg(test)]
fn continuar(texto: &str, a: usize, b: usize) -> Option<Feito> {
    if texto[a..b].contains('\n') {
        return None;
    }
    // Entre o `\r` e o `\n` não há onde escrever: vale o antes do `\r`.
    let entre = |i: usize| {
        i > 0
            && texto.as_bytes().get(i - 1) == Some(&b'\r')
            && texto.as_bytes().get(i) == Some(&b'\n')
    };
    let a = a - usize::from(entre(a));
    let b = b - usize::from(entre(b));
    let inicio = inicio_da_linha(texto, a);
    let fim = texto[b..].find('\n').map_or(texto.len(), |i| b + i);
    if inicio < fim_do_front_matter(texto) || em_codigo(texto, inicio) {
        return None;
    }
    let linha = &texto[inicio..fim];
    let c = comeco_de_item(linha);
    let item = c.marcador.is_some() || c.numero.is_some();
    if (!item && c.citacao.is_empty()) || a < inicio + c.fim {
        return None;
    }
    let mut t = texto.to_string();
    if linha[c.fim..].trim().is_empty() {
        let mut sobra = if item {
            format!("{}{}", c.recuo, c.citacao)
        } else {
            format!(
                "{}{}",
                c.recuo,
                c.citacao
                    .strip_suffix("> ")
                    .or_else(|| c.citacao.strip_suffix('>'))
                    .unwrap_or("")
            )
        };
        let mut cursor = inicio + sobra.len();
        // Sair de uma citação pede uma linha em branco: a de baixo ainda pertenceria a ela.
        let saiu_da_citacao = !item
            && !sobra.contains('>')
            && texto[..inicio]
                .lines()
                .next_back()
                .is_some_and(|anterior| anterior.trim_start().starts_with('>'));
        if saiu_da_citacao {
            let nl = if texto[..inicio].ends_with("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            cursor += nl.len();
            sobra.insert_str(0, nl);
        }
        if linha.ends_with('\r') {
            sobra.push('\r');
        }
        t.replace_range(inicio..fim, &sobra);
        return Some((t, cursor..cursor));
    }
    let mut segue = format!("{}{}{}", nova_linha_em(texto, b), c.recuo, c.citacao);
    let mut renumerar_depois = None;
    if let Some((numero, ponto)) = c.numero {
        let numero: u64 = numero.parse().ok()?;
        segue.push_str(&format!("{}{ponto} ", numero.checked_add(1)?));
        renumerar_depois = Some((numero, format!("{}{}", c.recuo, c.citacao), ponto));
    } else if let Some(m) = c.marcador {
        segue.push(m);
        segue.push(' ');
    }
    if item && c.tarefa {
        segue.push_str("[ ] ");
    }
    let cursor = a + segue.len();
    t.replace_range(a..b, &segue);
    if let Some((numero, frente, ponto)) = renumerar_depois {
        let cauda = fim + segue.len() - (b - a);
        let nova = renumerar(&t[cauda..], &frente, ponto, numero);
        t.replace_range(cauda.., &nova);
    }
    Some((t, cursor..cursor))
}

/// Os itens abaixo que continuavam a sequência antiga andam um número. Linhas aninhadas e texto
/// entre itens ficam; o primeiro item fora da sequência (ou menos recuado) encerra.
#[cfg(test)]
fn renumerar(cauda: &str, frente: &str, ponto: char, inserido_depois_de: u64) -> String {
    let mut esperado = inserido_depois_de.saturating_add(1);
    let mut na_cerca = false;
    let mut andando = true;
    let mut pronto = String::with_capacity(cauda.len() + 8);
    for linha in cauda.split_inclusive('\n') {
        let sem = linha.trim_start();
        if sem.starts_with("```") || sem.starts_with("~~~") {
            na_cerca = !na_cerca;
        }
        if andando && !na_cerca {
            let c = comeco_de_item(linha.trim_end_matches(['\r', '\n']));
            if c.marcador.is_some() || c.numero.is_some() {
                let lead = format!("{}{}", c.recuo, c.citacao);
                if lead == frente {
                    match c.numero {
                        Some((velho, p)) if p == ponto && velho.parse().ok() == Some(esperado) => {
                            pronto.push_str(&lead);
                            pronto.push_str(&esperado.saturating_add(1).to_string());
                            pronto.push_str(&linha[lead.len() + velho.len()..]);
                            esperado = esperado.saturating_add(1);
                            continue;
                        }
                        _ => andando = false,
                    }
                } else if lead.len() < frente.len() {
                    andando = false;
                }
            }
        }
        pronto.push_str(linha);
    }
    pronto
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Os exemplos marcam a seleção com `¦` (um = cursor, dois = seleção). A posição é contada
    /// em UTF-16, como a WebView manda.
    const M: char = '¦';

    fn ler(marcado: &str) -> (String, Range<usize>) {
        let mut pontas = Vec::new();
        let mut texto = String::new();
        for c in marcado.chars() {
            if c == M {
                pontas.push(texto.encode_utf16().count());
            } else {
                texto.push(c);
            }
        }
        match pontas[..] {
            [a] => (texto, a..a),
            [a, b] => (texto, a..b),
            _ => panic!("uma ou duas marcas em {marcado:?}"),
        }
    }

    /// Aplica a mudança como a WebView faz (em UTF-16) e marca a seleção nova.
    fn refeito(texto: &str, m: &Mudanca) -> String {
        let mut u: Vec<u16> = texto.encode_utf16().collect();
        u.splice(m.trecho.clone(), m.novo.encode_utf16());
        let mut partes: Vec<u16> = u.clone();
        let marca = u16::try_from(u32::from(M)).unwrap();
        partes.insert(m.selecao.end, marca);
        if m.selecao.start != m.selecao.end {
            partes.insert(m.selecao.start, marca);
        }
        String::from_utf16(&partes).expect("a seleção não parte um par substituto")
    }

    fn faz(marcado: &str, acao: Acao) -> String {
        let (texto, sel) = ler(marcado);
        match aplicar(&texto, sel, acao) {
            Some(m) => refeito(&texto, &m),
            None => "nada".to_string(),
        }
    }

    fn entra(marcado: &str) -> String {
        let (texto, sel) = ler(marcado);
        match enter(&texto, sel) {
            Some(m) => refeito(&texto, &m),
            None => "nada".to_string(),
        }
    }

    use Acao::{Inserir, Transformar};

    #[test]
    fn marcas_poem_e_tiram() {
        for (acao, abre, fecha) in [
            (Acao::Negrito, "**", "**"),
            (Acao::Italico, "*", "*"),
            (Acao::Tachado, "~~", "~~"),
            (Acao::Sublinhado, "<u>", "</u>"),
            (Acao::Codigo, "`", "`"),
            (Acao::MarcaTexto, "==", "=="),
            (Acao::LinkInterno, "[[", "]]"),
            (Acao::Equacao, "$", "$"),
        ] {
            let com = format!("um {abre}¦dois¦{fecha} três");
            assert_eq!(faz("um ¦dois¦ três", acao), com, "{acao:?}");
            assert_eq!(faz(&com, acao), "um ¦dois¦ três", "{acao:?} de novo");
            // Cursor sem seleção: o par nasce vazio e, repetindo, some.
            let vazio = format!("a {abre}¦{fecha}");
            assert_eq!(faz("a ¦", acao), vazio, "{acao:?}");
            assert_eq!(faz(&vazio, acao), "a ¦", "{acao:?}");
        }
        // Itálico dentro de negrito soma, não desfaz o negrito.
        assert_eq!(faz("**¦x¦**", Acao::Italico), "***¦x¦***");
        assert_eq!(faz("***¦x¦***", Acao::Italico), "**¦x¦**");
    }

    #[test]
    fn marcas_com_emoji_acento_varias_linhas_e_selecao_invertida() {
        assert_eq!(
            faz("🦀 ¦ação 🎉¦ fim", Acao::Negrito),
            "🦀 **¦ação 🎉¦** fim"
        );
        assert_eq!(faz("👨‍👩‍👧¦👍🏽¦", Acao::Tachado), "👨‍👩‍👧~~¦👍🏽¦~~");
        assert_eq!(faz("a¦b\nc¦d", Acao::Negrito), "a**¦b\nc¦**d");
        assert_eq!(faz("¦tudo¦", Acao::Italico), "*¦tudo¦*");
        assert_eq!(faz("¦", Acao::Negrito), "**¦**");
        // Invertida: vale como normal.
        let m = aplicar("um dois", Range { start: 7, end: 3 }, Acao::Negrito).unwrap();
        assert_eq!(refeito("um dois", &m), "um **¦dois¦**");
        // Além do fim: nada.
        assert_eq!(aplicar("ab", 0..3, Acao::Negrito), None);
        assert_eq!(aplicar("🦀", 3..3, Acao::Negrito), None);
        // No meio do par substituto vale o começo do emoji.
        let m = aplicar("🦀", 1..1, Acao::Codigo).unwrap();
        assert_eq!(refeito("🦀", &m), "`¦`🦀");
    }

    #[test]
    fn a_mudanca_e_a_menor_e_conta_em_utf16() {
        let texto = "🦀 antes dois depois 🎉";
        let m = aplicar(texto, 9..13, Acao::Negrito).unwrap();
        assert_eq!(
            m,
            Mudanca {
                trecho: 9..13,
                novo: "**dois**".into(),
                selecao: 11..15
            }
        );
        // Uma linha no meio de muitas: só ela muda.
        let m = aplicar("a\nb\nc", 2..2, Transformar(Bloco::Lista)).unwrap();
        assert_eq!(
            m,
            Mudanca {
                trecho: 2..2,
                novo: "- ".into(),
                selecao: 4..4
            }
        );
    }

    #[test]
    fn link_externo_com_texto_e_com_endereco() {
        assert_eq!(faz("veja ¦aqui¦", Acao::Link), "veja [aqui](¦)");
        assert_eq!(
            faz("veja ¦https://x.com¦", Acao::Link),
            "veja [¦](https://x.com)"
        );
        assert_eq!(faz("¦http://a b¦", Acao::Link), "[http://a b](¦)");
        assert_eq!(faz("🦀¦", Acao::Link), "🦀[](¦)");
    }

    #[test]
    fn transformar_uma_linha_deixa_o_cursor_no_lugar() {
        let t = |b| Transformar(b);
        assert_eq!(faz("com¦prar pão", t(Bloco::Lista)), "- com¦prar pão");
        assert_eq!(faz("¦comprar", t(Bloco::Tarefa)), "- [ ] ¦comprar");
        assert_eq!(faz("comprar¦", t(Bloco::Titulo(2))), "## comprar¦");
        assert_eq!(faz("## com¦prar", t(Bloco::Titulo(4))), "#### com¦prar");
        assert_eq!(faz("#¦# comprar", t(Bloco::Texto)), "¦comprar");
        assert_eq!(faz("- a¦b", t(Bloco::Numerada)), "1. a¦b");
        assert_eq!(faz("- [x] fe¦ito", t(Bloco::Citacao)), "> fe¦ito");
        assert_eq!(faz("é 🦀\nbé¦", t(Bloco::Titulo(1))), "é 🦀\n# bé¦");
        assert_eq!(faz("a\n  b¦\nc", t(Bloco::Lista)), "a\n  - b¦\nc");
    }

    #[test]
    fn repetir_o_bloco_volta_a_texto() {
        assert_eq!(faz("- a¦", Transformar(Bloco::Lista)), "a¦");
        assert_eq!(faz("### a¦", Transformar(Bloco::Titulo(3))), "a¦");
        assert_eq!(faz("> a¦", Transformar(Bloco::Citacao)), "a¦");
        assert_eq!(faz("- [x] a¦", Transformar(Bloco::Tarefa)), "a¦");
        assert_eq!(faz("1. a¦", Transformar(Bloco::Numerada)), "a¦");
        // Numeração fora do lugar: primeiro acerta (como na mesa), depois tira.
        assert_eq!(faz("7. a¦", Transformar(Bloco::Numerada)), "1. a¦");
        assert_eq!(faz("a¦", Transformar(Bloco::Texto)), "nada");
    }

    #[test]
    fn transformar_varias_linhas_seleciona_todas_como_na_mesa() {
        let t = |b| Transformar(b);
        assert_eq!(faz("¦a\nb\nc¦", t(Bloco::Lista)), "¦- a\n- b\n- c¦");
        assert_eq!(faz("3) ¦x\n9. y¦", t(Bloco::Numerada)), "¦1. x\n2. y¦");
        assert_eq!(faz("¦a\n\nb¦", t(Bloco::Numerada)), "¦1. a\n\n2. b¦");
        assert_eq!(faz("¦a\n\nb¦", t(Bloco::Citacao)), "¦> a\n>\n> b¦");
        assert_eq!(
            faz("¦a\n- [x] b\n* c¦", t(Bloco::Tarefa)),
            "¦- [ ] a\n- [x] b\n- [ ] c¦"
        );
        assert_eq!(faz("¦## Oi\n- x¦", t(Bloco::Texto)), "¦Oi\nx¦");
        // Terminar no começo da linha seguinte não a leva.
        assert_eq!(faz("¦a\n¦b", t(Bloco::Lista)), "¦- a¦\nb");
    }

    #[test]
    fn transformar_em_linha_vazia_poe_a_marca() {
        assert_eq!(faz("¦", Transformar(Bloco::Titulo(1))), "# ¦");
        assert_eq!(faz("a\n¦\nb", Transformar(Bloco::Lista)), "a\n- ¦\nb");
        assert_eq!(
            faz("- a\n  ¦", Transformar(Bloco::Tarefa)),
            "- a\n  - [ ] ¦"
        );
        assert_eq!(faz("¦", Transformar(Bloco::Citacao)), "> ¦");
        assert_eq!(faz("¦", Transformar(Bloco::Numerada)), "1. ¦");
        assert_eq!(faz("¦", Transformar(Bloco::Texto)), "nada");
        assert_eq!(faz("a\n¦", Transformar(Bloco::Codigo)), "a\n```\n¦\n```");
    }

    #[test]
    fn bloco_de_codigo_cerca_e_tira_a_cerca() {
        let cod = Transformar(Bloco::Codigo);
        assert_eq!(faz("¦a\nb¦", cod), "```\n¦a\nb¦\n```");
        assert_eq!(faz("x\ny¦", cod), "x\n```\ny¦\n```");
        assert_eq!(faz("```\n¦a\nb¦\n```", cod), "¦a\nb¦");
        assert_eq!(faz("```\n¦\n```", cod), "¦");
        // Só uma linha de dentro: nem alterna, nem põe cerca dentro de cerca.
        assert_eq!(faz("```\na¦\nb\n```", cod), "nada");
    }

    #[test]
    fn dentro_de_codigo_e_no_front_matter_os_blocos_nao_mexem() {
        for acao in [
            Transformar(Bloco::Lista),
            Transformar(Bloco::Titulo(1)),
            Inserir(Bloco::Tabela),
            Inserir(Bloco::Tarefa),
            Inserir(Bloco::Callout),
            Transformar(Bloco::Divisor),
        ] {
            for marcado in [
                "```\nfn¦ a()\n```",
                "```rust\n¦\n```",
                "~~~\n# a¦\n~~~",
                "````\n```¦\n````",
                "```\nsem fim¦",
                "---\ntitle: x¦\n---\n# a",
                "---\r\ntitle: x\r\n-¦--\r\n",
                "\u{feff}---\nk: v¦\n---\n",
            ] {
                assert_eq!(faz(marcado, acao), "nada", "{acao:?} em {marcado:?}");
            }
        }
        // Depois do front matter vale.
        assert_eq!(
            faz("---\nk: v\n---\na¦", Transformar(Bloco::Lista)),
            "---\nk: v\n---\n- a¦"
        );
        // Marca continua valendo dentro do código (como na mesa).
        assert_eq!(faz("```\n¦x¦\n```", Acao::Negrito), "```\n**¦x¦**\n```");
    }

    #[test]
    fn crlf_guarda_os_fins_de_linha() {
        let t = |b| Transformar(b);
        assert_eq!(faz("¦a\r\nb¦\r\nc", t(Bloco::Lista)), "¦- a\r\n- b¦\r\nc");
        assert_eq!(
            faz("x\r\ny¦\r\nz", t(Bloco::Codigo)),
            "x\r\n```\r\ny¦\r\n```\r\nz"
        );
        assert_eq!(
            faz("x\r\n```\r\ny¦\r\n```\r\nz", t(Bloco::Codigo)),
            "x\r\ny¦\r\nz"
        );
        assert_eq!(faz("a¦\r\nb", Inserir(Bloco::Tarefa)), "a\r\n- [ ] ¦\r\nb");
        assert_eq!(
            faz("¦\r\nresto\r\n", t(Bloco::Titulo(1))),
            "# ¦\r\nresto\r\n"
        );
        assert_eq!(
            faz("¦\r\nresto\r\n", Inserir(Bloco::Callout)),
            "> [!note]\r\n> ¦\r\n\r\nresto\r\n"
        );
        let tabela = faz("a\r\n¦\r\nb", Inserir(Bloco::Tabela));
        assert_eq!(tabela.matches('\n').count(), tabela.matches("\r\n").count());
    }

    #[test]
    fn inserir_na_linha_vazia_e_igual_ao_menu_barra() {
        let n = |b| Inserir(b);
        assert_eq!(faz("¦", n(Bloco::Titulo(1))), "# ¦");
        assert_eq!(faz("antes\n\n¦", n(Bloco::Titulo(3))), "antes\n\n### ¦");
        assert_eq!(faz("- a\n  ¦", n(Bloco::Citacao)), "- a\n  > ¦");
        assert_eq!(faz("a\n¦\nb", n(Bloco::Codigo)), "a\n```\n¦\n```\nb");
        assert_eq!(faz("- a\n  ¦", n(Bloco::Codigo)), "- a\n  ```\n  ¦\n  ```");
        assert_eq!(
            faz("¦", n(Bloco::Tabela)),
            "| ¦    |     |\n| --- | --- |\n|     |     |\n"
        );
        assert_eq!(
            faz("antes\n¦\ndepois", n(Bloco::Tabela)),
            "antes\n\n| ¦    |     |\n| --- | --- |\n|     |     |\n\ndepois"
        );
        assert_eq!(faz("texto\n¦", n(Bloco::Divisor)), "texto\n\n---\n¦");
        assert_eq!(faz("a\n\n¦\nb", n(Bloco::Divisor)), "a\n\n---\n¦\nb");
        assert_eq!(faz("¦", n(Bloco::Divisor)), "***\n¦");
        assert_eq!(faz("¦", n(Bloco::Callout)), "> [!note]\n> ¦");
        assert_eq!(faz("> x\n¦", n(Bloco::Callout)), "> x\n\n> [!note]\n> ¦");
        assert_eq!(faz("¦", n(Bloco::Equacao)), "$$\n¦\n$$");
        assert_eq!(
            faz("¦", n(Bloco::Mermaid)),
            "```mermaid\nflowchart LR\n    A[Início] --> B[Fim]¦\n```"
        );
    }

    #[test]
    fn inserir_numa_linha_com_texto_abre_outra_sem_partir_a_frase() {
        let n = |b| Inserir(b);
        assert_eq!(
            faz("uma fra¦se\nfim", n(Bloco::Tarefa)),
            "uma frase\n- [ ] ¦\nfim"
        );
        assert_eq!(faz("  - a¦", n(Bloco::Lista)), "  - a\n  - ¦");
        assert_eq!(faz("a¦", n(Bloco::Divisor)), "a\n\n---\n¦");
        assert_eq!(faz("a¦", n(Bloco::Codigo)), "a\n```\n¦\n```");
        // Numa tabela, o bloco vai para depois dela.
        assert_eq!(
            faz("| a¦ |\n| --- |\n| 1 |\nfim", n(Bloco::Lista)),
            "| a |\n| --- |\n| 1 |\n- ¦\nfim"
        );
        // Com seleção, nada do que estava escolhido se perde.
        assert_eq!(faz("¦um\ndois¦", n(Bloco::Lista)), "um\ndois\n- ¦");
    }

    #[test]
    fn recuar_e_avancar_itens() {
        assert_eq!(faz("- a\n- b¦", Acao::Avancar), "- a\n\t- b¦");
        assert_eq!(faz("- a\n\t- b¦", Acao::Recuar), "- a\n- b¦");
        assert_eq!(faz("    - b¦", Acao::Recuar), "- b¦");
        assert_eq!(faz("> - b¦", Acao::Avancar), "> \t- b¦");
        assert_eq!(faz("¦- a\n- b¦", Acao::Avancar), "\t¦- a\n\t- b¦");
        // Só o cursor numa linha comum: nada a avançar.
        assert_eq!(faz("texto¦", Acao::Avancar), "nada");
        assert_eq!(faz("texto¦", Acao::Recuar), "nada");
        assert_eq!(faz("```\n- a¦\n```", Acao::Avancar), "nada");
    }

    #[test]
    fn enter_continua_lista_tarefa_e_citacao() {
        assert_eq!(entra("- a¦"), "- a\n- ¦");
        assert_eq!(entra("* a¦"), "* a\n* ¦");
        assert_eq!(entra("1. a¦"), "1. a\n2. ¦");
        assert_eq!(entra("- [x] feito¦"), "- [x] feito\n- [ ] ¦");
        assert_eq!(entra("> citação¦"), "> citação\n> ¦");
        assert_eq!(entra("  - 🦀 aç¦ão"), "  - 🦀 aç\n  - ¦ão");
        assert_eq!(entra("1. a¦\n2. b\n3. c"), "1. a\n2. ¦\n3. b\n4. c");
        assert_eq!(entra("- a¦¦"), "- a\n- ¦");
        assert_eq!(entra("- ¦abc¦"), "- \n- ¦");
    }

    #[test]
    fn enter_em_item_vazio_sai_da_lista() {
        assert_eq!(entra("- a\n- ¦"), "- a\n¦");
        assert_eq!(entra("- a\n- [ ] ¦"), "- a\n¦");
        assert_eq!(entra("1. a\n2. ¦"), "1. a\n¦");
        assert_eq!(entra("> a\n> ¦"), "> a\n\n¦");
        assert_eq!(entra("> > a\n> > ¦"), "> > a\n> ¦");
        assert_eq!(entra("- a\r\n- ¦\r\nfim"), "- a\r\n¦\r\nfim");
    }

    #[test]
    fn enter_comum_fica_com_o_campo() {
        for marcado in [
            "texto¦",
            "¦",
            "¦- a",
            "-¦ a",
            "-a¦",
            "```\n- a¦\n```",
            "---\n- a¦\n---\n",
            "- ¦a\nb¦",
        ] {
            assert_eq!(entra(marcado), "nada", "{marcado:?}");
        }
    }

    #[test]
    fn enter_em_crlf_usa_crlf() {
        assert_eq!(entra("- a¦\r\n- b"), "- a\r\n- ¦\r\n- b");
        assert_eq!(entra("x\r\n- a¦"), "x\r\n- a\r\n- ¦");
        assert_eq!(entra("1. a¦\r\n2. b"), "1. a\r\n2. ¦\r\n3. b");
    }

    #[test]
    fn citacao_e_callout_no_meio_do_paragrafo_nao_engolem_a_linha_de_baixo() {
        let n = Inserir;
        assert_eq!(faz("um¦\ndois", n(Bloco::Citacao)), "um\n> ¦\n\ndois");
        assert_eq!(
            faz("um¦\ndois", n(Bloco::Callout)),
            "um\n> [!note]\n> ¦\n\ndois"
        );
        // Já separado, ou no fim: nada a mais.
        assert_eq!(faz("um¦\n\ndois", n(Bloco::Citacao)), "um\n> ¦\n\ndois");
        assert_eq!(faz("um¦", n(Bloco::Callout)), "um\n> [!note]\n> ¦");
    }

    /// A tabela do Enter vale para cá e para o `ui/enter.js` (android/testes/js.mjs).
    #[test]
    fn a_tabela_do_enter_vale_no_rust() {
        let casos: Vec<(String, Option<String>)> =
            serde_json::from_str(include_str!("casos_enter.json")).unwrap();
        assert!(casos.len() >= 30);
        for (entrada, saida) in casos {
            let esperado = saida.unwrap_or_else(|| "nada".to_string());
            assert_eq!(entra(&entrada), esperado, "{entrada:?}");
        }
    }

    /// Sorteio para o `android/testes/js.mjs` comparar o `enter.js` com este `enter` (o CI roda
    /// os dois; `RUSTIDIAN_CASOS` diz onde gravar).
    #[test]
    #[ignore = "grava um arquivo; é o CI que roda"]
    fn gravar_casos_do_enter() {
        const PEDACOS: [&str; 26] = [
            "- ", "1. ", "9) ", "> ", "* ", "+ ", "```", "~~~", "---", "\n", "\n", "\n", "a", "bc",
            " ", "  ", "\t", "[ ] ", "[x] ", "🦀", "é", "2. ", "> > ", "\u{feff}", "\u{85}",
            "\u{a0}",
        ];
        let destino = std::env::var("RUSTIDIAN_CASOS").expect("RUSTIDIAN_CASOS");
        let mut x = 0x2545_f491_u64;
        let mut sorteia = move |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        let mut casos = Vec::new();
        for _ in 0..30_000 {
            let mut texto = String::new();
            for _ in 0..sorteia(14) {
                texto.push_str(PEDACOS[sorteia(PEDACOS.len() as u64) as usize]);
            }
            // O cursor quase sempre no fim de uma linha, que é onde o Enter é dado.
            let n = texto.encode_utf16().count() as u64;
            let ponta = |s: &mut dyn FnMut(u64) -> u64| {
                if s(2) == 0 {
                    n as usize
                } else {
                    s(n + 1) as usize
                }
            };
            let a = ponta(&mut sorteia);
            let b = if sorteia(5) == 0 {
                ponta(&mut sorteia)
            } else {
                a
            };
            let saida = enter(&texto, a..b).map(|m| {
                let mut u: Vec<u16> = texto.encode_utf16().collect();
                u.splice(m.trecho.clone(), m.novo.encode_utf16());
                serde_json::json!({"t": String::from_utf16(&u).unwrap(), "c": m.selecao.end})
            });
            casos.push(serde_json::json!({"t": texto, "a": a, "b": b, "s": saida}));
        }
        std::fs::write(destino, serde_json::to_string(&casos).unwrap()).unwrap();
    }

    fn anexa(marcado: &str) -> String {
        let (texto, sel) = ler(marcado);
        refeito(&texto, &inserir_anexo(&texto, sel, "f.jpg").unwrap())
    }

    #[test]
    fn imagem_entra_numa_linha_propria() {
        assert_eq!(anexa("¦"), "![[f.jpg]]\n¦");
        assert_eq!(anexa("oi¦\nfim"), "oi\n![[f.jpg]]\n¦\nfim");
        assert_eq!(anexa("o¦i 🦀"), "oi 🦀\n![[f.jpg]]\n¦");
        assert_eq!(anexa("¦um¦"), "um\n![[f.jpg]]\n¦");
        assert_eq!(anexa("a\r\n¦\r\nb"), "a\r\n![[f.jpg]]\r\n¦\r\nb");
        // Nunca no meio do código nem do front matter.
        assert_eq!(
            anexa("```\nx¦\n```\nfim"),
            "```\nx\n```\n![[f.jpg]]\n¦\nfim"
        );
        assert_eq!(
            anexa("---\nk:¦ v\n---\ncorpo"),
            "---\nk: v\n---\ncorpo\n![[f.jpg]]\n¦"
        );
        assert_eq!(anexa("---\nk:¦ v\n---"), "---\nk: v\n---\n![[f.jpg]]\n¦");
    }

    #[test]
    fn inserir_duas_e_tres_colunas() {
        let n = |b| Inserir(b);
        let duas =
            "> [!multi-column]\n>\n> > [!note] Coluna 1\n> > ¦\n>\n> > [!note] Coluna 2\n> > ";
        assert_eq!(faz("¦", n(Bloco::Colunas(2))), duas);
        assert_eq!(
            faz("¦", n(Bloco::Colunas(3))),
            format!("{duas}\n>\n> > [!note] Coluna 3\n> > ")
        );
        assert_eq!(
            faz("texto¦", n(Bloco::Colunas(2))),
            format!("texto\n\n{duas}")
        );
        assert_eq!(
            faz("antes¦\n\nfim", n(Bloco::Colunas(2))),
            format!("antes\n\n{duas}\n\nfim")
        );
        assert_eq!(
            faz("texto\n¦", n(Bloco::Colunas(2))),
            format!("texto\n\n{duas}")
        );
        assert_eq!(
            faz("> x\n¦", n(Bloco::Colunas(2))),
            format!("> x\n\n{duas}")
        );
        assert_eq!(
            faz("um¦\r\ndois", n(Bloco::Colunas(2))),
            format!("um\r\n\r\n{}\r\n\r\ndois", duas.replace('\n', "\r\n"))
        );
        assert_eq!(faz("```\n¦\n```", n(Bloco::Colunas(2))), "nada");
        assert_eq!(faz("---\nk: v¦\n---\n", n(Bloco::Colunas(2))), "nada");
        assert_eq!(
            Acao::de_codigo("novo-colunas3"),
            Some(Inserir(Bloco::Colunas(3)))
        );
    }

    fn dia() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 30).unwrap()
    }

    fn comenta_com(marcado: &str, comentario: &str, autor: &str) -> Result<String, Recusa> {
        let (texto, sel) = ler(marcado);
        comentar(&texto, sel, "n.md", comentario, autor, dia()).map(|m| refeito(&texto, &m))
    }

    fn comenta(marcado: &str) -> Result<String, Recusa> {
        comenta_com(marcado, "ver", "")
    }

    #[test]
    fn comentar_marca_o_trecho_e_cola_o_comentario() {
        const C: &str = "%%2026-12-30: ver%%";
        assert_eq!(
            comenta("deve durar ¦duas semanas¦, sim"),
            Ok(format!("deve durar ==duas semanas=={C}¦, sim"))
        );
        assert_eq!(
            comenta_com("🦀 ¦ação¦\r\nfim", "a\nb %% c", "Ana"),
            Ok("🦀 ==ação==%%Ana 2026-12-30: a b % c%%¦\r\nfim".to_string())
        );
        // Espaços nas pontas e o marcador da linha ficam de fora.
        assert_eq!(comenta("a¦ b ¦c"), Ok(format!("a ==b=={C}¦ c")));
        assert_eq!(comenta("¦- [ ] pão¦"), Ok(format!("- [ ] ==pão=={C}¦")));
        assert_eq!(comenta("¦## Título¦"), Ok(format!("## ==Título=={C}¦")));
        assert_eq!(
            comenta("> [!note] ¦oi¦"),
            Ok(format!("> [!note] ==oi=={C}¦"))
        );
        assert_eq!(
            comenta("> > ¦em coluna¦"),
            Ok(format!("> > ==em coluna=={C}¦"))
        );
        assert_eq!(
            comenta("| ¦a¦ | b |\n|---|---|\n"),
            Ok(format!("| ==a=={C}¦ | b |\n|---|---|\n"))
        );
        assert_eq!(comenta("**¦forte¦**"), Ok(format!("**==forte=={C}¦**")));
        assert_eq!(comenta("¦**forte**¦"), Ok(format!("==**forte**=={C}¦")));
        // Trecho já marcado ganha só o `%%`, escolhido por dentro ou com os `==`.
        for marcado in ["a ==¦duas¦== b", "a ¦==duas==¦ b", "a ==du¦as¦== b"] {
            assert_eq!(
                comenta(marcado),
                Ok(format!("a ==duas=={C}¦ b")),
                "{marcado}"
            );
        }
        assert_eq!(
            comenta_com("¦x¦ e `y`", "usa `z", ""),
            Ok("==x==%%2026-12-30: usa 'z%%¦ e `y`".to_string())
        );
        let tabela = comenta_com("| ¦a¦ |\n|---|\n", "x|y", "").unwrap();
        assert!(tabela.contains("%%2026-12-30: x/y%%"), "{tabela}");
    }

    #[test]
    fn comentar_nunca_muda_a_formatacao_em_volta() {
        for marcado in [
            "**¦Im¦**portante",
            "*¦ab¦*cd",
            "~~¦ab¦~~cd",
            "um **¦dois¦**três",
        ] {
            assert_eq!(comenta(marcado), Err(Recusa::Lugar), "{marcado:?}");
        }
        const C: &str = "%%2026-12-30: ver%%";
        assert_eq!(comenta("**¦Im¦**"), Ok(format!("**==Im=={C}¦**")));
        assert_eq!(comenta("¦**Im**¦"), Ok(format!("==**Im**=={C}¦")));
        assert_eq!(comenta("**a ¦b¦ c**"), Ok(format!("**a ==b=={C}¦ c**")));
    }

    #[test]
    fn comentar_ao_lado_de_precos() {
        assert_eq!(
            comenta_com("de ¦R$10¦", "era R$12", ""),
            Ok("de ==R$10==%%2026-12-30: era R$12%%¦".to_string())
        );
        assert_eq!(
            comenta("de R$10 por ¦hoje¦ R$20"),
            Ok("de R$10 por ==hoje==%%2026-12-30: ver%%¦ R$20".to_string())
        );
    }

    #[test]
    fn comentar_com_endereco_no_fim_do_texto() {
        // O formato não muda por causa do endereço.
        assert_eq!(
            comenta_com("¦x¦ fim", "ver https://a.com", ""),
            Ok("==x==%%2026-12-30: ver https://a.com%%¦ fim".to_string())
        );
        // Colado numa letra, o `%%` seria do endereço e o comentário não fecharia: recusa.
        assert_eq!(
            comenta_com("¦x¦fim", "ver https://a.com", ""),
            Err(Recusa::Lugar)
        );
    }

    /// Endereços colados numa linha só: o fim é procurado uma vez para todos.
    #[test]
    fn comentar_numa_linha_cheia_de_enderecos() {
        let linha = "http://".repeat(100_000) + " x";
        assert!(!toca_endereco(&linha, linha.len() - 1, linha.len()));
        assert!(toca_endereco(&linha, 700, 701));
        assert!(toca_endereco("a https://b.com c", 2, 3));
        assert!(!toca_endereco("a https://b.com c", 16, 17));
    }

    #[test]
    fn comentar_recusa_o_que_estragaria_a_nota() {
        assert_eq!(comenta("a¦b"), Err(Recusa::SemSelecao));
        assert_eq!(comenta("a¦ ¦b"), Err(Recusa::SemSelecao));
        assert_eq!(comenta("¦a\nb¦"), Err(Recusa::VariasLinhas));
        assert!(comenta("==a==%%2026-01-01: x%% ¦b¦").is_ok());
        assert_eq!(
            comenta("==¦a¦==%%2026-01-01: x%%"),
            Err(Recusa::JaComentado)
        );
        assert_eq!(comenta_com("¦a¦", " \n ", ""), Err(Recusa::SemTexto));
        for marcado in [
            "`¦x¦`",
            "a `b¦c` d¦",
            "```\n¦x¦\n```",
            "$¦x¦$",
            "---\nk: ¦v¦\n---\n",
            "[¦texto¦](https://a.com)",
            "[texto](https://¦a¦.com)",
            "[[¦Nota¦]]",
            "veja https://¦a¦.com/x",
            "<¦div¦>",
            "¦- ¦item",
            "**a ¦b** c¦",
            "==a ¦b== c¦",
            "¦a ==b== c¦",
            "a %%¦escondido¦%% b",
            "a =¦b¦ c",
            "| a |\n|¦---¦|\n",
            "100%% certo\n\n¦a¦",
            "# t\n¦---¦\n",
        ] {
            assert_eq!(comenta(marcado), Err(Recusa::Lugar), "{marcado:?}");
        }
        let (texto, sel) = ler("---\nexcalidraw-plugin: parsed\n---\n¦a¦");
        assert_eq!(
            comentar(&texto, sel, "n.md", "x", "", dia()),
            Err(Recusa::Desenho)
        );
    }

    /// Em qualquer seleção, comentar ou recusa ou só acrescenta `==` e um `%%…%%`.
    #[test]
    fn comentar_em_qualquer_selecao_nunca_perde_texto() {
        for texto in [
            "",
            "a",
            "🦀é **n** ==m== `c` [l](https://a.com) $f$\r\n- [ ] 🎉 100%%\r\n",
            "---\nk: v\n---\n> [!note] T\n> x %%y%% z\n\n| a | b |\n|---|---|\n",
        ] {
            let n = texto.encode_utf16().count();
            for a in 0..=n {
                for b in a..=n {
                    let Ok(m) = comentar(texto, a..b, "n.md", "c", "", dia()) else {
                        continue;
                    };
                    let mut u: Vec<u16> = texto.encode_utf16().collect();
                    u.splice(m.trecho.clone(), m.novo.encode_utf16());
                    let novo = String::from_utf16(&u).unwrap();
                    let sem = novo.replacen("%%2026-12-30: c%%", "", 1);
                    assert_ne!(sem, novo);
                    assert_eq!(sem.replace("==", ""), texto.replace("==", ""), "{a}..{b}");
                }
            }
        }
    }

    #[test]
    fn codigos_dos_botoes() {
        assert_eq!(Acao::de_codigo("negrito"), Some(Acao::Negrito));
        assert_eq!(Acao::de_codigo("link-interno"), Some(Acao::LinkInterno));
        assert_eq!(
            Acao::de_codigo("vira-titulo4"),
            Some(Transformar(Bloco::Titulo(4)))
        );
        assert_eq!(
            Acao::de_codigo("novo-mermaid"),
            Some(Inserir(Bloco::Mermaid))
        );
        for ruim in ["", "vira", "vira-x", "novo-", "x-lista", "Negrito"] {
            assert_eq!(Acao::de_codigo(ruim), None, "{ruim:?}");
        }
    }

    /// Qualquer ação, em qualquer seleção, nunca entra em pânico e a troca devolvida é coerente.
    #[test]
    fn qualquer_selecao_em_qualquer_texto() {
        let textos = [
            "",
            "\n",
            "\r\n",
            "a",
            "🦀é\n- [ ] 🎉\n",
            "---\nk: v\n---\n# T\n\n```\nx\n```\n> c\n1. um\n",
            "- a\r\n- \r\n> \r\n| a |\r\n```",
        ];
        let codigos = [
            "negrito",
            "italico",
            "tachado",
            "sublinhado",
            "codigo",
            "marca",
            "link",
            "link-interno",
            "equacao",
            "recuar",
            "avancar",
            "vira-texto",
            "vira-titulo1",
            "vira-lista",
            "vira-numerada",
            "vira-tarefa",
            "vira-citacao",
            "vira-codigo",
            "novo-titulo2",
            "novo-lista",
            "novo-numerada",
            "novo-tarefa",
            "novo-citacao",
            "novo-codigo",
            "novo-tabela",
            "novo-divisor",
            "novo-callout",
            "novo-equacao",
            "novo-mermaid",
            "novo-colunas2",
            "novo-colunas3",
        ];
        for texto in textos {
            let n = texto.encode_utf16().count();
            for a in 0..=n {
                for b in 0..=n {
                    let conferir = |m: Option<Mudanca>| {
                        if let Some(m) = m {
                            assert!(m.trecho.start <= m.trecho.end && m.trecho.end <= n);
                            let _ = refeito(texto, &m);
                        }
                    };
                    for codigo in codigos {
                        let acao = Acao::de_codigo(codigo).unwrap();
                        conferir(aplicar(texto, a..b, acao));
                    }
                    conferir(enter(texto, a..b));
                    conferir(inserir_anexo(texto, a..b, "x.png"));
                }
            }
        }
    }
}
