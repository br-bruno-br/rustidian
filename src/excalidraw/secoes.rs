//! As três seções de texto do `.excalidraw.md`: `## Text Elements`, `## Element Links` e
//! `## Embedded Files`. Funções puras que recebem o **corpo** da seção (sem o título) e devolvem
//! as entradas na ordem em que aparecem. Entrada que o plugin não entende é ignorada, como ele faz.

use std::borrow::Cow;
use std::ops::Range;

/// Um texto da seção `## Text Elements`: o `id` de 8 caracteres do elemento e o texto cru (com a
/// marcação, em várias linhas se for o caso). O fim de linha do texto é sempre `\n`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextoDaSecao {
    pub id: String,
    pub cru: String,
}

/// O que uma linha de `## Embedded Files` aponta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArquivoEmbutido {
    /// `[[caminho/no/cofre.png]]`, com o mapa de cores do SVG (JSON em texto) se houver.
    Cofre {
        caminho: String,
        mapa_cores: Option<String>,
    },
    /// Uma imagem da web (`https://...`). Nós não baixamos nada.
    Web(String),
    /// Uma equação: o LaTeX que estava entre `$$` e `$$`.
    Equacao(String),
}

/// Troca o CRLF por LF, para as entradas não dependerem do fim de linha do arquivo.
fn normalizar(corpo: &str) -> Cow<'_, str> {
    if corpo.contains('\r') {
        Cow::Owned(corpo.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(corpo)
    }
}

/// O espaço de largura zero: não aparece no Obsidian e não conta como espaço em branco.
const INVISIVEL: char = '\u{200B}';

/// Uma linha que, na seção, seria lida como o fim dela (ou como o começo do desenho).
fn e_marca(linha: &str) -> bool {
    let linha = linha.trim_end();
    linha == "%%"
        || [
            "# Excalidraw Data",
            "## Text Elements",
            "# Text Elements",
            "## Element Links",
            "# Element Links",
            "## Embedded Files",
            "# Embedded Files",
            "## Drawing",
            "# Drawing",
        ]
        .iter()
        .any(|titulo| linha.eq_ignore_ascii_case(titulo))
}

/// O `^` na posição `acento` de `linha` seria lido como o fim de uma entrada (` ^` + até 8
/// caracteres no fim da linha).
fn parece_id(linha: &str, acento: usize) -> bool {
    let branco = linha[..acento]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    let tamanho = linha[acento + 1..].chars().count();
    branco && (1..=8).contains(&tamanho)
}

/// O texto na forma em que entra em `## Text Elements`. O que a leitura confundiria com outra
/// coisa ganha um espaço de largura zero, que `ler_textos` tira: uma linha `%%` ou de título de
/// seção, um ` ^xxxx` no fim de uma linha e uma primeira linha vazia (a seção a tomaria pela
/// separação entre dois textos). Onde o texto já tinha esse caractere num desses lugares, entra
/// mais um: assim o que se escreveu volta igual. O JSON guarda o texto como foi digitado.
pub(crate) fn escapar(cru: &str) -> Cow<'_, str> {
    let precisa = |linha: &str| {
        e_marca(sem_invisiveis(linha))
            || linha
                .match_indices('^')
                .any(|(acento, _)| acento_de_id(linha, acento).is_some())
    };
    let comeco_vazio = cru.trim_start_matches(INVISIVEL).starts_with('\n');
    if !comeco_vazio && !cru.split('\n').any(precisa) {
        return Cow::Borrowed(cru);
    }
    let linhas: Vec<String> = cru
        .split('\n')
        .map(|linha| {
            let mut nova = linha.to_owned();
            // De trás para a frente, para os lugares da frente continuarem valendo.
            for (acento, _) in linha.match_indices('^').rev() {
                if acento_de_id(linha, acento).is_some() {
                    nova.insert(acento, INVISIVEL);
                }
            }
            if e_marca(sem_invisiveis(linha)) {
                nova.push(INVISIVEL);
            }
            nova
        })
        .collect();
    let mut saida = linhas.join("\n");
    if comeco_vazio {
        saida.insert(0, INVISIVEL);
    }
    Cow::Owned(saida)
}

/// A linha sem os espaços e os invisíveis do fim.
fn sem_invisiveis(linha: &str) -> &str {
    linha.trim_end_matches(|c: char| c == INVISIVEL || c.is_whitespace())
}

/// Se o `^` em `acento`, sem os invisíveis colados antes dele, seria lido como fim de entrada:
/// quantos são esses invisíveis.
fn acento_de_id(linha: &str, acento: usize) -> Option<usize> {
    let antes = linha[..acento].trim_end_matches(INVISIVEL);
    let invisiveis = (acento - antes.len()) / INVISIVEL.len_utf8();
    let sem = format!("{antes}{}", &linha[acento..]);
    parece_id(&sem, antes.len()).then_some(invisiveis)
}

/// O inverso de `escapar`: só sai o que ela poria.
fn desescapar(cru: &str) -> String {
    if !cru.contains(INVISIVEL) {
        return cru.to_owned();
    }
    // Uma primeira linha vazia protegida.
    let cru = match cru.strip_prefix(INVISIVEL) {
        Some(resto) if resto.trim_start_matches(INVISIVEL).starts_with('\n') => resto,
        _ => cru,
    };
    cru.split('\n')
        .map(|linha| {
            let mut nova = linha.to_owned();
            if let Some(sem) = nova.strip_suffix(INVISIVEL)
                && e_marca(sem_invisiveis(sem))
            {
                nova = sem.to_owned();
            }
            // De trás para a frente: o que vem depois já está como o original.
            let acentos: Vec<usize> = nova.match_indices('^').map(|(p, _)| p).collect();
            for acento in acentos.into_iter().rev() {
                if acento_de_id(&nova, acento).is_some_and(|n| n > 0) {
                    nova.remove(acento - INVISIVEL.len_utf8());
                }
            }
            nova
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Lê o corpo de `## Text Elements`.
///
/// Cada texto termina em ` ^` + 8 caracteres (o id do elemento) no fim da linha, seguido de uma ou
/// mais quebras de linha: é a regra do plugin. O texto vai do fim da entrada anterior até o
/// espaço em branco antes do `^`, e pode ter várias linhas. Uma linha que termina em ` ^` com um
/// id **curto** (1 a 7 caracteres) e fica sozinha antes de uma linha em branco é uma entrada
/// quebrada: é descartada, em vez de se fundir com o texto seguinte.
pub fn ler_textos(corpo: &str) -> Vec<TextoDaSecao> {
    let corpo = normalizar(corpo);
    let corpo: &str = &corpo;
    entradas_de_texto(corpo)
        .into_iter()
        .map(|entrada| TextoDaSecao {
            id: entrada.id,
            // Linhas em branco depois do título são da seção; as do texto vêm protegidas.
            cru: desescapar(corpo[entrada.cru].trim_start_matches('\n')),
        })
        .collect()
}

/// Onde está cada entrada de `## Text Elements`, para a escrita trocar só a que mudou.
pub(crate) struct EntradaDeTexto {
    pub id: String,
    /// A faixa do texto cru (pode começar em quebras de linha em branco).
    pub cru: Range<usize>,
    /// Onde a entrada acaba, com o `^id` e as quebras de linha depois dele.
    pub fim: usize,
}

/// As entradas de um corpo **já com fim de linha `\n`**, pela mesma regra de `ler_textos`.
pub(crate) fn entradas_de_texto(corpo: &str) -> Vec<EntradaDeTexto> {
    let mut textos = Vec::new();
    let mut inicio = 0;
    let mut busca = 0;
    while let Some(deslocamento) = corpo[busca..].find('^') {
        let acento = busca + deslocamento;
        busca = acento + 1;
        let Some(branco) = corpo[..acento]
            .chars()
            .next_back()
            .filter(|c| c.is_whitespace())
        else {
            continue;
        };
        let fim_do_branco = acento - branco.len_utf8();
        let resto = &corpo[acento + 1..];
        let fim_da_linha = resto.find('\n').unwrap_or(resto.len());
        let candidato = &resto[..fim_da_linha];
        let quebras =
            resto[fim_da_linha..].len() - resto[fim_da_linha..].trim_start_matches('\n').len();
        let proximo = acento + 1 + fim_da_linha + quebras;
        let tamanho = candidato.chars().count();
        if tamanho == 8 {
            let comeco = inicio.min(fim_do_branco);
            textos.push(EntradaDeTexto {
                id: candidato.to_owned(),
                cru: comeco..fim_do_branco,
                fim: proximo,
            });
        } else {
            let linha_em_branco_depois = quebras >= 2 || proximo >= corpo.len();
            let id_curto = (1..8).contains(&tamanho) && !candidato.contains(char::is_whitespace);
            if !(id_curto && linha_em_branco_depois) {
                continue;
            }
        }
        inicio = proximo;
        busca = proximo;
    }
    textos
}

/// Lê o corpo de `## Element Links`: pares (id do elemento, link). A linha é `id: link`, com o
/// id de exatamente 8 caracteres.
pub fn ler_links(corpo: &str) -> Vec<(String, String)> {
    corpo
        .lines()
        .filter_map(|linha| {
            let (dois_pontos, caractere) = linha.char_indices().nth(8)?;
            if caractere != ':' {
                return None;
            }
            let link = linha[dois_pontos + 1..].trim();
            Some((linha[..dois_pontos].to_owned(), link.to_owned()))
        })
        .collect()
}

/// Lê o corpo de `## Embedded Files`: pares (`fileId`, o que ele aponta). A linha é
/// `fileId: [[caminho]]` (com um mapa de cores opcional depois), `fileId: https://...` ou
/// `fileId: $$latex$$`. Linha de outro formato é ignorada.
pub fn ler_arquivos(corpo: &str) -> Vec<(String, ArquivoEmbutido)> {
    corpo
        .lines()
        .filter_map(|linha| {
            let (id, valor) = linha.split_once(':')?;
            let id = id.trim();
            if id.is_empty() || id.contains(char::is_whitespace) {
                return None;
            }
            let valor = valor.trim();
            let arquivo = if let Some(resto) = valor.strip_prefix("[[") {
                let fim = resto.find("]]")?;
                let caminho = resto[..fim].split('|').next().unwrap_or_default().trim();
                if caminho.is_empty() {
                    return None;
                }
                let mapa = resto[fim + 2..].trim();
                ArquivoEmbutido::Cofre {
                    caminho: caminho.to_owned(),
                    mapa_cores: (!mapa.is_empty()).then(|| mapa.to_owned()),
                }
            } else if ["http://", "https://"].iter().any(|prefixo| {
                valor
                    .get(..prefixo.len())
                    .is_some_and(|inicio| inicio.eq_ignore_ascii_case(prefixo))
            }) {
                ArquivoEmbutido::Web(valor.to_owned())
            } else if valor.len() >= 4 && valor.starts_with("$$") && valor.ends_with("$$") {
                ArquivoEmbutido::Equacao(valor[2..valor.len() - 2].to_owned())
            } else {
                return None;
            };
            Some((id.to_owned(), arquivo))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texto(id: &str, cru: &str) -> TextoDaSecao {
        TextoDaSecao {
            id: id.to_owned(),
            cru: cru.to_owned(),
        }
    }

    #[test]
    fn le_text_elements_multilinha() {
        let corpo = [
            "Primeiro",
            "com duas linhas",
            "",
            "e um parágrafo ^Ab12Cd34",
            "",
            "Compras 😀 [[Lista|lista]] ^Zz99Yy88",
            "",
            "",
            "Último ^Tq7mW2xa",
        ]
        .join("\n");
        assert_eq!(
            ler_textos(&corpo),
            vec![
                texto("Ab12Cd34", "Primeiro\ncom duas linhas\n\ne um parágrafo"),
                texto("Zz99Yy88", "Compras 😀 [[Lista|lista]]"),
                // O último pode vir sem a quebra de linha final.
                texto("Tq7mW2xa", "Último"),
            ]
        );
        // CRLF: o texto sai com `\n`.
        let crlf = corpo.replace('\n', "\r\n") + "\r\n";
        let lidos = ler_textos(&crlf);
        assert_eq!(lidos.len(), 3);
        assert_eq!(
            lidos[0],
            texto("Ab12Cd34", "Primeiro\ncom duas linhas\n\ne um parágrafo")
        );
        assert_eq!(lidos[2], texto("Tq7mW2xa", "Último"));
        // Um acento circunflexo no meio do texto não é id, e a seção vazia não dá nada.
        assert_eq!(
            ler_textos("a ^b c ^Ab12Cd34\n\n"),
            vec![texto("Ab12Cd34", "a ^b c")]
        );
        assert!(ler_textos("").is_empty());
        assert!(ler_textos("\n\n").is_empty());
    }

    #[test]
    fn ignora_entrada_com_id_curto() {
        let corpo = "Curto ^abc\n\nBom ^Tq7mW2xa\n\nOutro curto ^1234567\n\nFim ^Zz99Yy88\n\n";
        assert_eq!(
            ler_textos(corpo),
            vec![texto("Tq7mW2xa", "Bom"), texto("Zz99Yy88", "Fim")]
        );
        // Id comprido demais também não é entrada.
        assert!(ler_textos("Longo ^123456789\n\n").is_empty());
        // Links: o id tem de ter exatamente 8 caracteres.
        assert!(ler_links("abc: [[x]]\n123456789: [[y]]\n").is_empty());
        // Um "^id" no fim de uma linha do meio do texto não corta a entrada.
        assert_eq!(
            ler_textos("a ^foo\nb ^Ab12Cd34\n\n"),
            vec![texto("Ab12Cd34", "a ^foo\nb")]
        );
    }

    #[test]
    fn o_que_parece_marca_entra_escapado_e_sai_igual() {
        for cru in [
            "a ^abc",
            "x ^2\n\ny",
            "senha ^12345678\nfim",
            "^12345678",
            "antes\n## Drawing\ndepois",
            "a\n%%\nb",
            "a\n## Element Links \nb",
            "sem nada ^ demais aqui",
            "^a ^b",
            "\n\ndepois de duas linhas vazias",
            "\u{200B}\ncomeça com invisível",
            "a \u{200B}^b",
            "%%\u{200B}",
            "## Drawing\u{200B}",
        ] {
            let corpo = format!("{} ^Ab12Cd34\n\nOutro ^Zz99Yy88\n\n", escapar(cru));
            assert_eq!(
                ler_textos(&corpo),
                vec![texto("Ab12Cd34", cru), texto("Zz99Yy88", "Outro")],
                "{cru:?}"
            );
            assert!(!escapar(cru).split('\n').any(e_marca), "{cru:?}");
        }
    }

    #[test]
    fn le_element_links() {
        let corpo = "Bx81kLmZ: [[Lista de compras]]\nAb12Cd34:https://exemplo.com:8080/x?a=1\r\nZz99Yy88:   \nsem dois pontos\ncurto: [[x]]\n\n";
        assert_eq!(
            ler_links(corpo),
            vec![
                ("Bx81kLmZ".to_owned(), "[[Lista de compras]]".to_owned()),
                (
                    "Ab12Cd34".to_owned(),
                    "https://exemplo.com:8080/x?a=1".to_owned()
                ),
                ("Zz99Yy88".to_owned(), String::new()),
            ]
        );
        assert!(ler_links("").is_empty());
    }

    #[test]
    fn le_embedded_files_cofre_url_e_equacao() {
        let corpo = [
            "9f3e0c7a51d2: [[Anexos/recibo.png]]",
            "aa11: [[icone.svg]] {\"#000000\":\"#ff0000\"}",
            "bb22: https://exemplo.com/a.png",
            "cc33: $$\\frac{a}{b}$$",
            "dd44: [[Pasta/foto.png|alias]]",
            "lixo sem dois pontos",
            "ee55: algo que não é nada",
            ": [[sem id]]",
            "",
        ]
        .join("\r\n");
        assert_eq!(
            ler_arquivos(&corpo),
            vec![
                (
                    "9f3e0c7a51d2".to_owned(),
                    ArquivoEmbutido::Cofre {
                        caminho: "Anexos/recibo.png".to_owned(),
                        mapa_cores: None
                    }
                ),
                (
                    "aa11".to_owned(),
                    ArquivoEmbutido::Cofre {
                        caminho: "icone.svg".to_owned(),
                        mapa_cores: Some("{\"#000000\":\"#ff0000\"}".to_owned())
                    }
                ),
                (
                    "bb22".to_owned(),
                    ArquivoEmbutido::Web("https://exemplo.com/a.png".to_owned())
                ),
                (
                    "cc33".to_owned(),
                    ArquivoEmbutido::Equacao("\\frac{a}{b}".to_owned())
                ),
                (
                    "dd44".to_owned(),
                    ArquivoEmbutido::Cofre {
                        caminho: "Pasta/foto.png".to_owned(),
                        mapa_cores: None
                    }
                ),
            ]
        );
        assert!(ler_arquivos("").is_empty());
    }
}
