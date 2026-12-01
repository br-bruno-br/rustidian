//! O envelope do `.excalidraw.md`: parte o texto do arquivo em pedaços e guarda a **faixa de bytes**
//! de cada um (frontmatter, as três seções de texto e o miolo do bloco `## Drawing`). O texto
//! original nunca é alterado: as fatias de escrita trocam só as faixas que precisarem.

use super::{ErroDesenho, ModoTexto, lz};
use std::borrow::Cow;
use std::ops::Range;
use std::path::Path;

/// Faixa de bytes dentro de `Envelope::original`.
pub type Faixa = Range<usize>;

/// O fim de linha do arquivo, o que vale para tudo o que gerarmos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FimDeLinha {
    Lf,
    Crlf,
}

/// Como o desenho vem no bloco cercado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoBloco {
    /// ```` ```json ````: o JSON em texto.
    Json,
    /// ```` ```compressed-json ````: o JSON em LZ-String base64, em pedaços de 256 caracteres.
    Comprimido,
}

/// O recuo do JSON em texto, para a escrita copiar o estilo do arquivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstiloJson {
    Compacto,
    Tabulacao,
    Espacos(usize),
}

#[derive(Debug, Clone)]
pub struct Envelope {
    /// O texto inteiro como veio. Nunca é alterado.
    pub original: String,
    pub fim_de_linha: FimDeLinha,
    pub modo: ModoTexto,
    pub abrir_md: bool,
    /// Corpo de `## Text Elements` (sem o título, com as linhas em branco do fim).
    pub secao_textos: Option<Faixa>,
    /// Corpo de `## Element Links`.
    pub secao_links: Option<Faixa>,
    /// Corpo de `## Embedded Files`.
    pub secao_arquivos: Option<Faixa>,
    /// O miolo do bloco, entre a cerca de abertura e a de fechamento, sem a quebra de linha que
    /// precede a cerca de fechamento.
    pub bloco: Faixa,
    pub tipo: TipoBloco,
    pub estilo_json: EstiloJson,
}

impl Envelope {
    /// Lê um `.excalidraw.md`.
    pub fn ler(texto: &str) -> Result<Envelope, ErroDesenho> {
        let linhas = Linhas::de(texto);
        let (titulo, abertura, tipo) = linhas.achar_bloco().ok_or(ErroDesenho::SemBloco)?;
        let fechamento = (abertura + 1..linhas.len())
            .find(|&k| linhas.conteudo(k).starts_with("```"))
            .ok_or(ErroDesenho::BlocoSemFim)?;
        let bloco = if fechamento == abertura + 1 {
            let ini = linhas.0[abertura].prox;
            ini..ini
        } else {
            linhas.0[abertura].prox..linhas.0[fechamento - 1].fim
        };

        // As seções vêm depois de `# Excalidraw Data` (se houver) e antes de `## Drawing`.
        let comeco = (0..titulo)
            .find(|&i| {
                linhas
                    .conteudo(i)
                    .trim_end()
                    .eq_ignore_ascii_case("# Excalidraw Data")
            })
            .map_or(0, |i| i + 1);
        let secao = |nomes: &[&str]| -> Option<Faixa> {
            let cabecalho = (comeco..titulo).find(|&i| {
                let linha = linhas.conteudo(i).trim_end();
                nomes.iter().any(|nome| linha.eq_ignore_ascii_case(nome))
            })?;
            let fim = (cabecalho + 1..titulo)
                .find(|&i| e_fim_de_secao(linhas.conteudo(i)))
                .unwrap_or(titulo);
            Some(linhas.0[cabecalho].prox..linhas.0[fim].ini)
        };
        let miolo = &texto[bloco.clone()];
        Ok(Envelope {
            original: texto.to_owned(),
            fim_de_linha: fim_de_linha(texto),
            modo: super::modo_texto(texto),
            abrir_md: super::abrir_como_markdown(texto),
            secao_textos: secao(&["## Text Elements", "# Text Elements"]),
            secao_links: secao(&["## Element Links", "# Element Links"]),
            secao_arquivos: secao(&["## Embedded Files", "# Embedded Files"]),
            estilo_json: if tipo == TipoBloco::Json {
                estilo_do_json(miolo)
            } else {
                EstiloJson::Compacto
            },
            bloco,
            tipo,
        })
    }

    /// Lê o arquivo conforme o nome: `.excalidraw` é só JSON (sem seções); o resto é o do plugin.
    pub fn ler_arquivo(caminho: &Path, texto: &str) -> Result<Envelope, ErroDesenho> {
        if super::nome_de_desenho_puro(caminho) {
            Ok(Envelope::ler_json_puro(texto))
        } else {
            Envelope::ler(texto)
        }
    }

    /// O desenho antigo (`.excalidraw`): o arquivo inteiro é o JSON.
    pub fn ler_json_puro(texto: &str) -> Envelope {
        let comeco = if texto.starts_with('\u{feff}') { 3 } else { 0 };
        Envelope {
            original: texto.to_owned(),
            fim_de_linha: fim_de_linha(texto),
            modo: ModoTexto::Interpretado,
            abrir_md: false,
            secao_textos: None,
            secao_links: None,
            secao_arquivos: None,
            bloco: comeco..texto.len(),
            tipo: TipoBloco::Json,
            estilo_json: estilo_do_json(&texto[comeco..]),
        }
    }

    /// O miolo do bloco como está no arquivo.
    pub fn miolo(&self) -> &str {
        &self.original[self.bloco.clone()]
    }

    pub fn corpo_textos(&self) -> Option<&str> {
        self.secao_textos.clone().map(|f| &self.original[f])
    }

    pub fn corpo_links(&self) -> Option<&str> {
        self.secao_links.clone().map(|f| &self.original[f])
    }

    pub fn corpo_arquivos(&self) -> Option<&str> {
        self.secao_arquivos.clone().map(|f| &self.original[f])
    }

    /// O JSON do desenho em texto: descomprime se for preciso e corta no último `}` (o conserto
    /// do plugin para quando a sincronização junta dois arquivos).
    pub fn json(&self) -> Result<String, ErroDesenho> {
        let miolo = self.miolo();
        let texto: Cow<'_, str> = match self.tipo {
            TipoBloco::Json => Cow::Borrowed(miolo),
            TipoBloco::Comprimido => Cow::Owned(lz::descomprimir_base64(miolo)?),
        };
        match texto.rfind('}') {
            Some(fim) => Ok(texto[..=fim].to_owned()),
            None if texto.trim().is_empty() => {
                Err(ErroDesenho::JsonInvalido("o bloco está vazio".to_owned()))
            }
            None => Err(ErroDesenho::JsonInvalido(
                "não achei o fim do objeto (})".to_owned(),
            )),
        }
    }
}

/// Uma linha do arquivo: onde começa, onde acaba o conteúdo (sem o `\n` nem o `\r` antes dele) e
/// onde começa a próxima.
#[derive(Clone, Copy)]
struct Linha {
    ini: usize,
    fim: usize,
    prox: usize,
}

struct Linhas<'a>(Vec<Linha>, &'a str);

impl<'a> Linhas<'a> {
    fn de(texto: &'a str) -> Self {
        let mut linhas = Vec::new();
        let mut ini = 0;
        while ini < texto.len() {
            let (mut fim, prox) = match texto[ini..].find('\n') {
                Some(posicao) => (ini + posicao, ini + posicao + 1),
                None => (texto.len(), texto.len()),
            };
            if prox > fim && fim > ini && texto.as_bytes()[fim - 1] == b'\r' {
                fim -= 1;
            }
            linhas.push(Linha { ini, fim, prox });
            ini = prox;
        }
        Linhas(linhas, texto)
    }

    fn len(&self) -> usize {
        self.0.len()
    }

    /// O texto da linha, sem o fim de linha (e sem o BOM, na primeira).
    fn conteudo(&self, indice: usize) -> &'a str {
        let linha = self.0[indice];
        let mut ini = linha.ini;
        if ini == 0 && self.1.starts_with('\u{feff}') {
            ini = 3.min(linha.fim);
        }
        &self.1[ini..linha.fim]
    }

    /// O título `## Drawing` (ou `# Drawing`) em linha própria, seguido (só com texto sem crase no
    /// meio) da cerca `json` ou `compressed-json`: devolve a linha do título, a da cerca e o tipo.
    fn achar_bloco(&self) -> Option<(usize, usize, TipoBloco)> {
        (0..self.len()).find_map(|titulo| {
            let linha = self.conteudo(titulo).trim_end();
            if linha != "## Drawing" && linha != "# Drawing" {
                return None;
            }
            for indice in titulo + 1..self.len() {
                let conteudo = self.conteudo(indice);
                if conteudo.contains('`') {
                    return tipo_da_cerca(conteudo).map(|tipo| (titulo, indice, tipo));
                }
            }
            None
        })
    }
}

fn tipo_da_cerca(linha: &str) -> Option<TipoBloco> {
    match linha.strip_prefix("```")?.trim_end() {
        "json" => Some(TipoBloco::Json),
        "compressed-json" => Some(TipoBloco::Comprimido),
        _ => None,
    }
}

/// O corpo de uma seção acaba num título conhecido ou na linha `%%` (que abre o comentário do
/// Obsidian em volta do desenho). Um `# Algo` qualquer dentro de um texto não conta.
fn e_fim_de_secao(linha: &str) -> bool {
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

/// CRLF se a primeira quebra de linha do arquivo vem com `\r` antes.
fn fim_de_linha(texto: &str) -> FimDeLinha {
    match texto.find('\n') {
        Some(posicao) if posicao > 0 && texto.as_bytes()[posicao - 1] == b'\r' => FimDeLinha::Crlf,
        _ => FimDeLinha::Lf,
    }
}

/// O recuo do JSON em texto, pela primeira linha recuada depois da primeira.
fn estilo_do_json(miolo: &str) -> EstiloJson {
    for linha in miolo.lines().skip(1) {
        if linha.trim().is_empty() {
            continue;
        }
        if linha.starts_with('\t') {
            return EstiloJson::Tabulacao;
        }
        let espacos = linha.len() - linha.trim_start_matches(' ').len();
        return if espacos > 0 {
            EstiloJson::Espacos(espacos)
        } else {
            EstiloJson::Compacto
        };
    }
    EstiloJson::Compacto
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excalidraw::{lz, secoes};

    fn doc(linhas: &[&str]) -> String {
        let mut texto = linhas.join("\n");
        texto.push('\n');
        texto
    }

    /// Um desenho pequeno no molde do plugin, com o miolo e a cerca dados.
    fn desenho(cerca: &str, miolo: &str) -> String {
        let abertura = format!("```{cerca}");
        doc(&[
            "---",
            "",
            "excalidraw-plugin: parsed",
            "tags: [excalidraw]",
            "",
            "---",
            "==aviso==",
            "",
            "",
            "# Excalidraw Data",
            "",
            "## Text Elements",
            "Olá ^Tq7mW2xa",
            "",
            "%%",
            "## Drawing",
            &abertura,
            miolo,
            "```",
            "%%",
        ])
    }

    #[test]
    fn acha_drawing_com_um_ou_dois_cerquilhas() {
        let dois = doc(&[
            "# Excalidraw Data",
            "",
            "%%",
            "## Drawing",
            "```json",
            "{\"elements\":[]}",
            "```",
            "%%",
        ]);
        let um = doc(&[
            "# Excalidraw Data",
            "",
            "%%",
            "# Drawing",
            "```json",
            "{\"elements\":[]}",
            "```",
            "%%",
        ]);
        let espaco = doc(&["## Drawing  ", "```json", "{\"elements\":[]}", "```"]);
        for texto in [dois, um, espaco] {
            let envelope = Envelope::ler(&texto).unwrap();
            assert_eq!(envelope.json().unwrap(), "{\"elements\":[]}");
            assert_eq!(envelope.tipo, TipoBloco::Json);
        }
        // Três cerquilhas, recuo, ou sem espaço: não é o título.
        for titulo in [
            "### Drawing",
            " ## Drawing",
            "##Drawing",
            "## Drawings",
            "## drawing",
        ] {
            let texto = doc(&[titulo, "```json", "{\"elements\":[]}", "```"]);
            assert_eq!(
                Envelope::ler(&texto).unwrap_err(),
                ErroDesenho::SemBloco,
                "{titulo:?}"
            );
        }
        // Texto livre entre o título e a cerca (sem crase) é aceito, como no plugin.
        let livre = doc(&["## Drawing", "", "```compressed-json", "Q===", "```"]);
        assert_eq!(Envelope::ler(&livre).unwrap().tipo, TipoBloco::Comprimido);
    }

    #[test]
    fn titulo_drawing_no_meio_da_linha_nao_conta() {
        let so_no_meio = doc(&[
            "Veja o # Drawing do meu amigo",
            "e também ## Drawing aqui",
            "```json",
            "{\"x\":1}",
            "```",
        ]);
        assert_eq!(
            Envelope::ler(&so_no_meio).unwrap_err(),
            ErroDesenho::SemBloco
        );
        // Com o título de verdade depois, vale o de verdade (e o bloco `json` de exemplo do
        // usuário, antes dele, não é tomado pelo desenho).
        let texto = doc(&[
            "Veja o # Drawing do meu amigo",
            "```json",
            "{\"exemplo\":true}",
            "```",
            "# Excalidraw Data",
            "%%",
            "## Drawing",
            "```json",
            "{\"elements\":[]}",
            "```",
            "%%",
        ]);
        let envelope = Envelope::ler(&texto).unwrap();
        assert_eq!(envelope.json().unwrap(), "{\"elements\":[]}");
        // Um título "## Drawing" do usuário seguido de outro tipo de bloco também não confunde.
        let com_codigo = doc(&[
            "## Drawing",
            "```python",
            "print(1)",
            "```",
            "## Drawing",
            "```json",
            "{\"elements\":[]}",
            "```",
        ]);
        assert_eq!(
            Envelope::ler(&com_codigo).unwrap().json().unwrap(),
            "{\"elements\":[]}"
        );
        // Título sem cerca depois, ou com cerca de outra linguagem: sem bloco.
        for texto in [
            doc(&["## Drawing", "só texto"]),
            doc(&["## Drawing", "```python", "x", "```"]),
            doc(&["## Drawing", "```", "{}", "```"]),
            String::new(),
        ] {
            assert_eq!(Envelope::ler(&texto).unwrap_err(), ErroDesenho::SemBloco);
        }
    }

    #[test]
    fn bloco_json_com_tres_crases_no_texto() {
        // O texto do desenho tem três crases no meio da linha: o bloco não fecha ali.
        let miolo = [
            "{",
            "  \"elements\": [",
            "    {\"id\":\"a\",\"type\":\"text\",\"text\":\"antes ``` depois\\n```js\\nx```\"}",
            "  ]",
            "}",
        ]
        .join("\n");
        let texto = desenho("json", &miolo);
        let envelope = Envelope::ler(&texto).unwrap();
        assert_eq!(envelope.miolo(), miolo);
        assert_eq!(envelope.json().unwrap(), miolo);
        assert_eq!(envelope.estilo_json, EstiloJson::Espacos(2));
        // Uma linha da seção de textos que começa com crases também não fecha nada.
        let com_secao = texto.replace("Olá ^Tq7mW2xa", "```js\nOlá ^Tq7mW2xa");
        let envelope = Envelope::ler(&com_secao).unwrap();
        assert_eq!(envelope.json().unwrap(), miolo);
        assert!(envelope.corpo_textos().unwrap().starts_with("```js"));
        // E o arquivo da amostra.
        let amostra = Envelope::ler(amostra!("tres-crases.excalidraw.md")).unwrap();
        assert!(amostra.json().unwrap().contains("antes ``` depois"));
    }

    #[test]
    fn bloco_sem_fim_da_erro() {
        let aberto = doc(&["## Drawing", "```json", "{\"elements\":[]}"]);
        assert_eq!(
            Envelope::ler(&aberto).unwrap_err(),
            ErroDesenho::BlocoSemFim
        );
        // Termina logo depois da cerca de abertura, com ou sem quebra de linha.
        assert_eq!(
            Envelope::ler("## Drawing\n```json\n").unwrap_err(),
            ErroDesenho::BlocoSemFim
        );
        assert_eq!(
            Envelope::ler("## Drawing\n```json").unwrap_err(),
            ErroDesenho::BlocoSemFim
        );
        assert_eq!(
            Envelope::ler(amostra!("bloco-aberto.excalidraw.md")).unwrap_err(),
            ErroDesenho::BlocoSemFim
        );
        assert_eq!(
            Envelope::ler(amostra!("sem-bloco.excalidraw.md")).unwrap_err(),
            ErroDesenho::SemBloco
        );
    }

    #[test]
    fn corta_lixo_depois_do_ultimo_fecha_chave() {
        // A sincronização que junta dois arquivos deixa restos depois do JSON.
        let texto = desenho("json", "{\"elements\":[]}<<<<<<< lixo ======= mais lixo");
        assert_eq!(
            Envelope::ler(&texto).unwrap().json().unwrap(),
            "{\"elements\":[]}"
        );
        let espacos = desenho("json", "  {\"elements\":[]}  \n\n   ");
        assert_eq!(
            Envelope::ler(&espacos).unwrap().json().unwrap(),
            "  {\"elements\":[]}"
        );
        // Sem nenhum fecha-chaves, ou vazio: JSON inválido.
        for miolo in ["[1,2,3", "", "   "] {
            let texto = desenho("json", miolo);
            assert!(
                matches!(
                    Envelope::ler(&texto).unwrap().json(),
                    Err(ErroDesenho::JsonInvalido(_))
                ),
                "{miolo:?}"
            );
        }
        // Comprimido que descomprime para nada.
        let vazio = desenho("compressed-json", "Q===");
        assert!(matches!(
            Envelope::ler(&vazio).unwrap().json(),
            Err(ErroDesenho::JsonInvalido(_))
        ));
        // Comprimido com lixo depois do último `}`: `{"elements":[]}lixo<<<` no JavaScript.
        let b64 = "N4IgpgNmC2YHYBcDOIBcBtAugXwgSwA8B7AHjKA=";
        assert_eq!(
            lz::descomprimir_base64(b64).unwrap(),
            "{\"elements\":[]}lixo<<<"
        );
        let com_lixo = desenho("compressed-json", b64);
        assert_eq!(
            Envelope::ler(&com_lixo).unwrap().json().unwrap(),
            "{\"elements\":[]}"
        );
    }

    #[test]
    fn faixas_de_bytes_apontam_para_o_texto_certo() {
        for (nome, texto) in [
            ("minimo-json", amostra!("minimo-json.excalidraw.md")),
            ("crlf", amostra!("crlf.excalidraw.md")),
            (
                "minimo-comprimido",
                amostra!("minimo-comprimido.excalidraw.md"),
            ),
        ] {
            let envelope = Envelope::ler(texto).unwrap();
            let nl = if envelope.fim_de_linha == FimDeLinha::Crlf {
                "\r\n"
            } else {
                "\n"
            };
            let original = &envelope.original;
            assert_eq!(original, texto, "{nome}");
            assert_eq!(
                envelope.corpo_textos().unwrap(),
                format!("Compras da semana ^Tq7mW2xa{nl}{nl}"),
                "{nome}"
            );
            assert_eq!(
                envelope.corpo_links().unwrap(),
                format!("Bx81kLmZ: [[Lista de compras]]{nl}{nl}"),
                "{nome}"
            );
            assert_eq!(
                envelope.corpo_arquivos().unwrap(),
                format!("9f3e0c7a51d2: [[Anexos/recibo.png]]{nl}{nl}"),
                "{nome}"
            );
            // O miolo do bloco: cercado pelas cercas, sem a quebra antes da de fechamento.
            let antes = &original[..envelope.bloco.start];
            let depois = &original[envelope.bloco.end..];
            let cerca = if envelope.tipo == TipoBloco::Json {
                "```json"
            } else {
                "```compressed-json"
            };
            assert!(
                antes.ends_with(&format!("## Drawing{nl}{cerca}{nl}")),
                "{nome}"
            );
            assert_eq!(depois, format!("{nl}```{nl}%%{nl}"), "{nome}");
            let miolo = envelope.miolo();
            assert!(!miolo.ends_with('\n') && !miolo.ends_with('\r'), "{nome}");
            if envelope.tipo == TipoBloco::Json {
                assert!(miolo.starts_with("{\"type\":\"excalidraw\"") && miolo.ends_with('}'));
                assert_eq!(envelope.tipo, TipoBloco::Json);
            } else {
                assert!(miolo.starts_with("N4Ig") && miolo.contains("\n\n"));
            }
        }
        // O texto que vem antes das seções (frontmatter, aviso e nota do usuário) fica fora de
        // todas as faixas.
        let envelope = Envelope::ler(amostra!("minimo-json.excalidraw.md")).unwrap();
        let primeira = envelope.secao_textos.clone().unwrap().start;
        assert!(envelope.original[..primeira].starts_with("---\n"));
        assert!(
            envelope.secao_textos.clone().unwrap().end
                <= envelope.secao_links.clone().unwrap().start
        );
        assert!(
            envelope.secao_links.clone().unwrap().end
                <= envelope.secao_arquivos.clone().unwrap().start
        );
        assert!(envelope.secao_arquivos.clone().unwrap().end <= envelope.bloco.start);
    }

    #[test]
    fn bloco_vazio_tem_faixa_vazia_no_lugar_certo() {
        let texto = doc(&["## Drawing", "```json", "```", "%%"]);
        let envelope = Envelope::ler(&texto).unwrap();
        assert!(envelope.bloco.is_empty());
        assert_eq!(&texto[..envelope.bloco.start], "## Drawing\n```json\n");
        assert_eq!(&texto[envelope.bloco.end..], "```\n%%\n");
        assert!(matches!(envelope.json(), Err(ErroDesenho::JsonInvalido(_))));
    }

    #[test]
    fn amostras_json_comprimido_e_crlf_dao_o_mesmo_json() {
        let json = Envelope::ler(amostra!("minimo-json.excalidraw.md")).unwrap();
        let comprimido = Envelope::ler(amostra!("minimo-comprimido.excalidraw.md")).unwrap();
        let crlf = Envelope::ler(amostra!("crlf.excalidraw.md")).unwrap();
        assert_eq!(json.tipo, TipoBloco::Json);
        assert_eq!(comprimido.tipo, TipoBloco::Comprimido);
        assert_eq!(json.fim_de_linha, FimDeLinha::Lf);
        assert_eq!(crlf.fim_de_linha, FimDeLinha::Crlf);
        assert_eq!(json.modo, ModoTexto::Interpretado);
        let esperado = json.json().unwrap();
        assert!(esperado.starts_with("{\"type\":\"excalidraw\""));
        assert_eq!(comprimido.json().unwrap(), esperado);
        // O CRLF do arquivo só entra nas quebras de linha entre elementos.
        assert_eq!(crlf.json().unwrap().replace("\r\n", "\n"), esperado);
        assert_eq!(
            Envelope::ler(amostra!("comprimido-truncado.excalidraw.md"))
                .unwrap()
                .json(),
            Err(ErroDesenho::ComprimidoInvalido)
        );
        // Modo e abrir-como-Markdown vêm do frontmatter.
        let raw = Envelope::ler(amostra!("raw.excalidraw.md")).unwrap();
        assert_eq!(raw.modo, ModoTexto::Cru);
        assert!(!raw.abrir_md);
        let abrir = Envelope::ler(amostra!("abrir-md.excalidraw.md")).unwrap();
        assert!(abrir.abrir_md);
        assert_eq!(abrir.modo, ModoTexto::Interpretado);
    }

    #[test]
    fn estilo_do_json_e_fim_de_linha() {
        let compacto = Envelope::ler(&desenho("json", "{\"elements\":[]}")).unwrap();
        assert_eq!(compacto.estilo_json, EstiloJson::Compacto);
        assert_eq!(compacto.fim_de_linha, FimDeLinha::Lf);
        let tab = Envelope::ler(&desenho("json", "{\n\t\"elements\": []\n}")).unwrap();
        assert_eq!(tab.estilo_json, EstiloJson::Tabulacao);
        let quatro = Envelope::ler(&desenho("json", "{\n    \"elements\": []\n}")).unwrap();
        assert_eq!(quatro.estilo_json, EstiloJson::Espacos(4));
        // Um elemento por linha, sem recuo (como as amostras): compacto.
        let por_linha = Envelope::ler(&desenho("json", "{\"a\":[\n{\"b\":1}\n]}")).unwrap();
        assert_eq!(por_linha.estilo_json, EstiloJson::Compacto);
        // Comprimido não tem recuo para copiar.
        let comp = Envelope::ler(&desenho("compressed-json", "Q===")).unwrap();
        assert_eq!(comp.estilo_json, EstiloJson::Compacto);
    }

    #[test]
    fn secoes_com_titulos_antigos_e_ausentes() {
        // Os nomes de versões antigas, com um `#` só e "files" minúsculo.
        let antigo = doc(&[
            "# Excalidraw Data",
            "## Text Elements",
            "Olá ^Tq7mW2xa",
            "",
            "# Element Links",
            "Bx81kLmZ: [[Nota]]",
            "",
            "# Embedded files",
            "9f3e0c7a51d2: [[a.png]]",
            "",
            "%%",
            "## Drawing",
            "```json",
            "{\"elements\":[]}",
            "```",
            "%%",
        ]);
        let envelope = Envelope::ler(&antigo).unwrap();
        assert_eq!(envelope.corpo_textos().unwrap(), "Olá ^Tq7mW2xa\n\n");
        assert_eq!(envelope.corpo_links().unwrap(), "Bx81kLmZ: [[Nota]]\n\n");
        assert_eq!(
            envelope.corpo_arquivos().unwrap(),
            "9f3e0c7a51d2: [[a.png]]\n\n"
        );
        // Sem seções nenhuma.
        let sem = Envelope::ler(&doc(&["## Drawing", "```json", "{}", "```"])).unwrap();
        assert!(
            sem.secao_textos.is_none() && sem.secao_links.is_none() && sem.secao_arquivos.is_none()
        );
        // Uma linha "# Algo" dentro de um texto não termina a seção de textos.
        let com_titulo = doc(&[
            "# Excalidraw Data",
            "## Text Elements",
            "# Título do texto",
            "continua ^Tq7mW2xa",
            "",
            "%%",
            "## Drawing",
            "```json",
            "{}",
            "```",
        ]);
        let envelope = Envelope::ler(&com_titulo).unwrap();
        let textos = secoes::ler_textos(envelope.corpo_textos().unwrap());
        assert_eq!(textos.len(), 1);
        assert_eq!(textos[0].cru, "# Título do texto\ncontinua");
        // Comentário também em volta dos textos (sem `%%` antes do `## Drawing`).
        let sem_comentario = doc(&[
            "%%",
            "# Excalidraw Data",
            "## Text Elements",
            "Olá ^Tq7mW2xa",
            "",
            "## Drawing",
            "```json",
            "{}",
            "```",
            "%%",
        ]);
        let envelope = Envelope::ler(&sem_comentario).unwrap();
        assert_eq!(envelope.corpo_textos().unwrap(), "Olá ^Tq7mW2xa\n\n");
    }

    #[test]
    fn json_puro_e_bom() {
        let json = "{\n  \"type\": \"excalidraw\",\n  \"elements\": []\n}\n";
        let envelope = Envelope::ler_arquivo(Path::new("antigo.excalidraw"), json).unwrap();
        assert_eq!(envelope.tipo, TipoBloco::Json);
        assert!(envelope.secao_textos.is_none());
        assert_eq!(envelope.estilo_json, EstiloJson::Espacos(2));
        assert_eq!(envelope.json().unwrap(), json.trim_end());
        // O BOM do começo não entra no JSON.
        let com_bom = format!("\u{feff}{json}");
        let envelope = Envelope::ler_arquivo(Path::new("antigo.excalidraw"), &com_bom).unwrap();
        assert_eq!(envelope.bloco.start, 3);
        assert!(envelope.json().unwrap().starts_with('{'));
        // `.excalidraw.md` segue o formato do plugin.
        let md = amostra!("minimo-json.excalidraw.md");
        assert!(
            Envelope::ler_arquivo(Path::new("x.excalidraw.md"), md)
                .unwrap()
                .secao_textos
                .is_some()
        );
    }

    #[test]
    fn arquivo_com_bom_e_crlf_no_envelope() {
        let texto = format!("\u{feff}{}", amostra!("crlf.excalidraw.md"));
        let envelope = Envelope::ler(&texto).unwrap();
        assert_eq!(envelope.fim_de_linha, FimDeLinha::Crlf);
        assert_eq!(envelope.modo, ModoTexto::Interpretado);
        assert!(
            envelope
                .corpo_textos()
                .unwrap()
                .starts_with("Compras da semana")
        );
        assert!(envelope.json().unwrap().starts_with('{'));
    }
}
