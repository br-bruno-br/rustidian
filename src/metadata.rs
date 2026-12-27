use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use regex::Regex;
use serde_yaml_ng::{Mapping, Value};
use std::{collections::HashSet, ops::Range, sync::OnceLock};

pub struct Frontmatter {
    pub range: Range<usize>,
    pub values: Mapping,
}
#[derive(Clone, Debug, Default)]
pub struct Metadata {
    pub aliases: Vec<String>,
    pub tags: Vec<String>,
}

/// O leitor do cabeçalho; a conferência depois de editar usa o mesmo.
fn parse_yaml(yaml: &str) -> Result<Value, String> {
    let mut options = serde_saphyr::Options::default();
    options.strict_booleans = true;
    serde_saphyr::from_str_with_options(yaml, options).map_err(|error| error.to_string())
}

/// A marca de ordem de bytes que alguns editores do Windows põem no começo do arquivo.
const BOM: char = '\u{feff}';

/// O cabeçalho `---` do começo de `text`, com ou sem BOM antes. `range` começa sempre em 0 (inclui
/// o BOM), então `&text[range.end..]` é o corpo.
pub fn frontmatter(text: &str) -> Result<Option<Frontmatter>, String> {
    // As linhas são lidas sem o BOM; as posições abaixo contam sobre o texto inteiro.
    let mut lines = text.strip_prefix(BOM).unwrap_or(text).split_inclusive('\n');
    if lines
        .next()
        .is_none_or(|line| line.trim_end_matches(['\r', '\n']) != "---")
    {
        return Ok(None);
    }
    let first_end = text.find('\n').map_or(text.len(), |position| position + 1);
    let mut offset = first_end;
    for line in lines {
        if matches!(line.trim_end_matches(['\r', '\n']), "---" | "...") {
            let value = parse_yaml(&text[first_end..offset])
                .map_err(|error| format!("Propriedades YAML inválidas: {error}"))?;
            let values = match value {
                Value::Mapping(values) => values,
                Value::Null => Mapping::new(),
                _ => return Err("As propriedades devem ser um mapeamento YAML.".into()),
            };
            return Ok(Some(Frontmatter {
                range: 0..offset + line.len(),
                values,
            }));
        }
        offset += line.len();
    }
    Err("O bloco de propriedades iniciado não tem a linha --- de fechamento.".into())
}

pub fn set_property(text: &mut String, name: &str, value: Value) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.contains(['\r', '\n']) {
        return Err("Use um nome de propriedade não vazio, em uma só linha.".into());
    }
    rewrite_property(text, name, Some(value))
}

pub fn remove_property(text: &mut String, name: &str) -> Result<(), String> {
    rewrite_property(text, name, None)
}

/// A recusa: o cabeçalho tem uma forma que o painel não edita sem mexer no que não deve.
fn source_only() -> String {
    crate::i18n::t("Edit this property in Source mode").into()
}

/// Troca ou acrescenta (`Some`) ou remove (`None`) só as linhas daquela propriedade; o resto do
/// cabeçalho fica byte a byte. O resultado é relido e só é gravado se der o mapa esperado.
fn rewrite_property(text: &mut String, name: &str, value: Option<Value>) -> Result<(), String> {
    let properties = frontmatter(text)?;
    let key = Value::String(name.into());
    let current = properties
        .as_ref()
        .and_then(|properties| properties.values.get(&key));
    if current == value.as_ref() {
        return Ok(());
    }
    let mut expected = properties
        .as_ref()
        .map(|properties| properties.values.clone())
        .unwrap_or_default();
    match &value {
        Some(value) => {
            expected.insert(key.clone(), value.clone());
        }
        None => {
            expected.remove(&key);
        }
    }
    let candidate = match &properties {
        Some(properties) => edit_header(text, properties.range.end, name, current, value.as_ref())?,
        None => {
            let value = value.as_ref().ok_or_else(source_only)?;
            let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
            let line = entry(name, value)?.replace('\n', eol);
            // O BOM continua sendo o primeiro byte do arquivo.
            let body = text.strip_prefix(BOM).unwrap_or(text);
            let bom = &text[..text.len() - body.len()];
            format!("{bom}---{eol}{line}---{eol}{body}")
        }
    };
    match frontmatter(&candidate) {
        Ok(Some(written)) if written.values == expected => {
            *text = candidate;
            Ok(())
        }
        _ => Err(source_only()),
    }
}

/// O texto com as linhas da propriedade trocadas; `header_end` é o fim do bloco `---`.
fn edit_header(
    text: &str,
    header_end: usize,
    name: &str,
    current: Option<&Value>,
    value: Option<&Value>,
) -> Result<String, String> {
    let header = &text[..header_end];
    let first = header
        .find('\n')
        .map_or(header_end, |position| position + 1);
    let close = header
        .trim_end_matches(['\r', '\n'])
        .rfind('\n')
        .map_or(first, |position| position + 1);
    let eol = if header[..first].ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let (range, replacement) = match current {
        // Propriedade nova: no fim, antes da linha que fecha.
        None => {
            let value = value.ok_or_else(source_only)?;
            (close..close, entry(name, value)?.replace('\n', eol))
        }
        Some(current) => {
            let lines: Vec<&str> = header[first..close].split_inclusive('\n').collect();
            let (range, replacement) = replace_lines(&lines, name, current, value, eol)?;
            (first + range.start..first + range.end, replacement)
        }
    };
    let mut candidate = text.to_owned();
    candidate.replace_range(range, &replacement);
    Ok(candidate)
}

/// Acha as linhas de `name` (a da chave e as recuadas ou com `- ` que a seguem) e devolve o
/// intervalo em bytes dentro do YAML e o que entra no lugar.
fn replace_lines(
    lines: &[&str],
    name: &str,
    current: &Value,
    value: Option<&Value>,
    eol: &str,
) -> Result<(Range<usize>, String), String> {
    let (first, token) = lines
        .iter()
        .enumerate()
        .find_map(|(index, &line)| {
            key_of(line)
                .filter(|(key, _)| key == name)
                .map(|(_, length)| (index, &line[..length]))
        })
        .ok_or_else(source_only)?;
    let mut end = first + 1;
    for (index, line) in lines.iter().enumerate().skip(first + 1) {
        let content = line.trim_end_matches(['\r', '\n']);
        let blank = content.trim().is_empty();
        if content == "-"
            || content.starts_with("- ")
            || (content.starts_with([' ', '\t']) && !blank)
        {
            end = index + 1;
        } else if !blank && !content.starts_with('#') {
            break;
        }
    }
    let expected = Value::Mapping(Mapping::from_iter([(
        Value::String(name.into()),
        current.clone(),
    )]));
    // Comentário recuado depois da última linha do valor é do resto do cabeçalho.
    let whole = &lines[first..end];
    while end > first + 1 {
        let last = lines[end - 1].trim();
        if last.is_empty()
            || (last.starts_with('#') && comment_start(whole, end - 1 - first, &expected).is_some())
        {
            end -= 1;
        } else {
            break;
        }
    }
    let block = &lines[first..end];
    // As linhas escolhidas, sozinhas, precisam dar exatamente o valor atual.
    if parse_yaml(&block.concat()).ok().as_ref() != Some(&expected) {
        return Err(source_only());
    }
    let comments: Vec<(usize, usize)> = (0..block.len())
        .filter_map(|index| {
            comment_start(block, index, &expected).map(|position| (index, position))
        })
        .collect();
    let replacement = match value {
        // Na remoção os comentários ficam, cada um na sua linha.
        None => comments
            .iter()
            .map(|&(index, position)| {
                let content = block[index].trim_end_matches(['\r', '\n']);
                let kept = if index > 0 && content[..position].trim().is_empty() {
                    content
                } else {
                    &content[position..]
                };
                format!("{kept}{eol}")
            })
            .collect::<String>(),
        Some(value) => {
            // Comentário no meio do valor se perderia na troca.
            if comments.iter().any(|&(index, _)| index > 0) {
                return Err(source_only());
            }
            let comment = comments.first().map_or("", |&(_, position)| {
                let content = block[0].trim_end_matches(['\r', '\n']);
                &content[content[..position].trim_end().len()..]
            });
            // Os itens da lista mantêm o recuo que tinham.
            let indent = block[1..]
                .iter()
                .find(|line| value.is_sequence() && line.trim_start().starts_with('-'))
                .map_or("", |line| &line[..line.len() - line.trim_start().len()]);
            // O nome fica escrito como estava (aspas inclusive): só entra o que vem depois dele.
            let serialized = entry("k", value)?;
            let rest = serialized.strip_prefix('k').ok_or_else(source_only)?;
            let mut output = String::new();
            for (index, line) in rest.lines().enumerate() {
                if index == 0 {
                    output.push_str(token);
                    output.push_str(line);
                    output.push_str(comment);
                } else {
                    if !line.is_empty() {
                        output.push_str(indent);
                    }
                    output.push_str(line);
                }
                output.push_str(eol);
            }
            output
        }
    };
    let start: usize = lines[..first].iter().map(|line| line.len()).sum();
    let length: usize = block.iter().map(|line| line.len()).sum();
    Ok((start..start + length, replacement))
}

/// Nome e tamanho em bytes da chave escrita numa linha sem recuo.
fn key_of(line: &str) -> Option<(String, usize)> {
    let content = line.trim_end_matches(['\r', '\n']);
    if content.starts_with([' ', '\t', '#']) || content == "-" || content.starts_with("- ") {
        return None;
    }
    let length = match content.chars().next()? {
        quote @ ('"' | '\'') => content[1..]
            .match_indices(quote)
            .map(|(position, _)| position + 2)
            .find(|&end| {
                content[end..].trim_start().starts_with(':')
                    && matches!(parse_yaml(&content[..end]), Ok(Value::String(_)))
            })?,
        _ => content
            .match_indices(':')
            .find(|&(position, _)| {
                matches!(
                    content[position + 1..].chars().next(),
                    None | Some(' ' | '\t')
                )
            })
            .map(|(position, _)| content[..position].trim_end().len())?,
    };
    match parse_yaml(&content[..length]) {
        Ok(Value::String(name)) => Some((name, length)),
        _ => None,
    }
}

/// Onde começa o comentário da linha `index`: o primeiro `#` no começo ou depois de espaço cujo
/// corte não muda o valor lido (dentro de aspas ou de bloco `|` o corte muda).
fn comment_start(block: &[&str], index: usize, expected: &Value) -> Option<usize> {
    let content = block[index].trim_end_matches(['\r', '\n']);
    let eol = &block[index][content.len()..];
    content
        .match_indices('#')
        .map(|(position, _)| position)
        .filter(|&position| position == 0 || content[..position].ends_with([' ', '\t']))
        .find(|&position| {
            let before = block[..index].concat();
            let after = block[index + 1..].concat();
            let probe = [before.as_str(), &content[..position], eol, after.as_str()].concat();
            parse_yaml(&probe).ok().as_ref() == Some(expected)
        })
}

/// `nome: valor` em YAML, terminado em `\n`. Se o YAML de bloco fosse lido de volta como outro
/// valor (quem lê o cabeçalho não é quem escreve), usa a forma JSON, que também é YAML.
fn entry(name: &str, value: &Value) -> Result<String, String> {
    let single = Mapping::from_iter([(Value::String(name.into()), value.clone())]);
    let yaml = serde_yaml_ng::to_string(&single).map_err(|error| error.to_string())?;
    if parse_yaml(&yaml).ok() == Some(Value::Mapping(single)) {
        return Ok(yaml);
    }
    let key = serde_yaml_ng::to_string(name).map_err(|error| error.to_string())?;
    let json = serde_json::to_string(value).map_err(|error| error.to_string())?;
    Ok(format!("{}: {json}\n", key.trim_end()))
}

fn strings(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::String(value)) => vec![value.clone()],
        Some(Value::Sequence(values)) => values
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

pub fn analyze(text: &str) -> Metadata {
    let properties = frontmatter(text).ok().flatten();
    let mut metadata = Metadata::default();
    let mut body = text;
    if let Some(properties) = &properties {
        metadata.aliases = strings(properties.values.get(Value::String("aliases".into())));
        metadata.tags = strings(properties.values.get(Value::String("tags".into())))
            .into_iter()
            .map(|tag| tag.trim_start_matches('#').to_owned())
            .collect();
        body = &text[properties.range.end..];
    }
    static TAG: OnceLock<Regex> = OnceLock::new();
    let tag = || {
        TAG.get_or_init(|| {
            Regex::new(r"(?:^|[^\p{L}\p{N}\p{M}_/:-])#([\p{L}\p{N}\p{M}\p{S}_/-]+)").unwrap()
        })
    };
    // Most notes have no hashtags; avoid parsing all Markdown just to establish that. Without a
    // `#` before something a tag can start with (headings have a space) there is nothing to find,
    // and the Unicode expression, with its megabytes of tables per thread, is not even built.
    if may_have_tags(body) && tag().is_match(body) {
        let mut in_code = false;
        for event in Parser::new(body) {
            match &event {
                Event::Start(Tag::CodeBlock(_)) => in_code = true,
                Event::End(TagEnd::CodeBlock) => in_code = false,
                _ => {}
            }
            if let Event::Text(value) = event
                && !in_code
            {
                for captures in tag().captures_iter(&value) {
                    let value = captures[1].to_owned();
                    if value.chars().any(|character| !character.is_numeric()) {
                        metadata.tags.push(value);
                    }
                }
            }
        }
    }
    let mut seen = HashSet::new();
    metadata.tags.retain(|tag| seen.insert(tag.to_lowercase()));
    metadata
}

/// Whether some `#` of `text` is followed by what can be the first character of a tag.
fn may_have_tags(text: &str) -> bool {
    text.match_indices('#').any(|(at, _)| {
        text.as_bytes()
            .get(at + 1)
            .is_some_and(|&next| next != b'#' && !next.is_ascii_whitespace())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tag_shortcut_never_hides_a_tag() {
        for (text, tags) in [
            ("# Título\n\n## Outro\n", &[][..]),
            ("#\n# \n#\tx\n###", &[]),
            ("#começo", &["começo"]),
            ("fim #a", &["a"]),
            ("##dois", &["dois"]),
            ("# Título com #标签 e #✓\n", &["标签", "✓"]),
            ("a#grudada", &[]),
        ] {
            assert_eq!(analyze(text).tags, tags, "{text:?}");
        }
    }

    fn text_value(value: &str) -> Value {
        Value::String(value.into())
    }

    fn list(items: &[&str]) -> Value {
        Value::Sequence(items.iter().map(|item| text_value(item)).collect())
    }

    #[test]
    fn editar_troca_so_a_linha_e_preserva_comentarios_e_lista_em_fluxo() {
        let mut text =
            "---\n# topo\n\nstatus: aberto # por quê\ntags: [a, b]\n---\nCorpo\n".to_owned();
        set_property(&mut text, "status", text_value("fechado")).unwrap();
        assert_eq!(
            text,
            "---\n# topo\n\nstatus: fechado # por quê\ntags: [a, b]\n---\nCorpo\n"
        );
    }

    #[test]
    fn crlf_recuo_da_lista_e_chave_nova_no_fim() {
        let mut text =
            "---\r\nlista:\r\n  - um\r\n  - dois\r\n# fim\r\nn: 1\r\n---\r\nCorpo\r\n".to_owned();
        set_property(&mut text, "lista", list(&["um", "três"])).unwrap();
        assert_eq!(
            text,
            "---\r\nlista:\r\n  - um\r\n  - três\r\n# fim\r\nn: 1\r\n---\r\nCorpo\r\n"
        );
        set_property(&mut text, "novo", text_value("x")).unwrap();
        assert_eq!(
            text,
            "---\r\nlista:\r\n  - um\r\n  - três\r\n# fim\r\nn: 1\r\nnovo: x\r\n---\r\nCorpo\r\n"
        );
    }

    #[test]
    fn remover_deixa_os_comentarios_em_linhas_proprias() {
        let mut text =
            "---\na: 1\n# fica\nlista:\n- x # item\n\nb: 2 # nota\n---\nCorpo\n".to_owned();
        remove_property(&mut text, "lista").unwrap();
        assert_eq!(
            text,
            "---\na: 1\n# fica\n# item\n\nb: 2 # nota\n---\nCorpo\n"
        );
        remove_property(&mut text, "b").unwrap();
        assert_eq!(text, "---\na: 1\n# fica\n# item\n\n# nota\n---\nCorpo\n");
        let before = text.clone();
        remove_property(&mut text, "não existe").unwrap();
        assert_eq!(text, before);
    }

    #[test]
    fn chaves_com_aspas_ficam_escritas_como_estavam() {
        let mut text = "---\n\"chave: dois pontos\": velho\n'outra chave': 2\n---\n".to_owned();
        set_property(&mut text, "chave: dois pontos", text_value("novo")).unwrap();
        assert_eq!(
            text,
            "---\n\"chave: dois pontos\": novo\n'outra chave': 2\n---\n"
        );
        remove_property(&mut text, "outra chave").unwrap();
        assert_eq!(text, "---\n\"chave: dois pontos\": novo\n---\n");
    }

    #[test]
    fn cerquilha_dentro_de_bloco_ou_de_aspas_nao_e_comentario() {
        let mut text =
            "---\ntexto: |\n  linha # valor\n\n  fim\naspas: \"a # b\"\n---\n".to_owned();
        set_property(&mut text, "texto", text_value("novo")).unwrap();
        assert_eq!(text, "---\ntexto: novo\naspas: \"a # b\"\n---\n");
        set_property(&mut text, "aspas", text_value("c")).unwrap();
        assert_eq!(text, "---\ntexto: novo\naspas: c\n---\n");
    }

    #[test]
    fn gravar_o_mesmo_valor_nao_mexe_no_texto() {
        let original = "---\ntags: [a, b]\n---\n";
        let mut text = original.to_owned();
        set_property(&mut text, "tags", list(&["a", "b"])).unwrap();
        assert_eq!(text, original);
    }

    #[test]
    fn o_que_divergiria_e_recusado_sem_gravar() {
        for (original, name) in [
            // Comentário no meio da lista.
            ("---\nlista:\n- a\n# meio\n- b\n---\n", "lista"),
            // Cabeçalho em fluxo: não há linha só daquela propriedade.
            ("---\n{a: 1, b: 2}\n---\n", "a"),
            // Outra propriedade depende da âncora desta.
            ("---\na: &x 1\nb: *x\n---\n", "a"),
        ] {
            let mut text = original.to_owned();
            let error = set_property(&mut text, name, text_value("z")).unwrap_err();
            assert_eq!(error, "Edite esta propriedade no modo Fonte", "{original}");
            assert_eq!(text, original);
        }
    }

    #[test]
    fn nota_sem_cabecalho_ganha_um_com_o_fim_de_linha_dela() {
        let mut text = "Corpo\r\n".to_owned();
        set_property(&mut text, "a", text_value("b")).unwrap();
        assert_eq!(text, "---\r\na: b\r\n---\r\nCorpo\r\n");
    }
}

/// Verificação independente do PLANO-U27 (D2): só as linhas da propriedade mudam; se não der,
/// recusa sem gravar.
#[cfg(test)]
mod u27_verif {
    use super::*;

    fn s(value: &str) -> Value {
        Value::String(value.into())
    }

    #[test]
    fn um_arquivo_com_bom_nao_ganha_um_segundo_cabecalho() {
        let original = "\u{feff}---\na: 1\n---\nCorpo\n";
        for (name, expected) in [
            ("b", "\u{feff}---\na: 1\nb: x\n---\nCorpo\n"),
            ("a", "\u{feff}---\na: x\n---\nCorpo\n"),
        ] {
            let mut text = original.to_owned();
            match set_property(&mut text, name, s("x")) {
                Ok(()) => assert_eq!(text, expected, "{name}"),
                Err(_) => assert_eq!(text, original, "{name}: recusou e mesmo assim mexeu"),
            }
        }
    }

    #[test]
    fn blocos_dobrado_e_literal_em_crlf_saem_inteiros_sem_tocar_nos_vizinhos() {
        let mut text = "---\r\nd: >-\r\n  uma\r\n  duas\r\n\r\nt: |\r\n  # não é comentário\r\n  - nem item\r\nz: 1\r\n---\r\nCorpo\r\n"
            .to_owned();
        set_property(&mut text, "d", s("nova")).unwrap();
        assert_eq!(
            text,
            "---\r\nd: nova\r\n\r\nt: |\r\n  # não é comentário\r\n  - nem item\r\nz: 1\r\n---\r\nCorpo\r\n"
        );
        remove_property(&mut text, "t").unwrap();
        assert_eq!(text, "---\r\nd: nova\r\n\r\nz: 1\r\n---\r\nCorpo\r\n");
    }

    #[test]
    fn chave_de_mapa_aninhado_nao_se_confunde_com_a_de_fora() {
        let mut text = "---\nmapa:\n  nome: dentro\n  lista:\n    - a\n    - - b\n      - c\nnome: fora # nota\n---\n"
            .to_owned();
        set_property(&mut text, "nome", s("novo")).unwrap();
        assert_eq!(
            text,
            "---\nmapa:\n  nome: dentro\n  lista:\n    - a\n    - - b\n      - c\nnome: novo # nota\n---\n"
        );
        remove_property(&mut text, "mapa").unwrap();
        assert_eq!(text, "---\nnome: novo # nota\n---\n");
    }

    #[test]
    fn unicode_tab_cerquilha_em_aspas_e_fecho_sem_fim_de_linha() {
        let mut text = "---\ntítulo: \"Ação # 1\"\t# ç\nfim: velho\n---".to_owned();
        set_property(&mut text, "título", s("Novo")).unwrap();
        assert_eq!(text, "---\ntítulo: Novo\t# ç\nfim: velho\n---");
        set_property(&mut text, "fim", s("x")).unwrap();
        assert_eq!(text, "---\ntítulo: Novo\t# ç\nfim: x\n---");
        set_property(&mut text, "z", s("w")).unwrap();
        assert_eq!(text, "---\ntítulo: Novo\t# ç\nfim: x\nz: w\n---");
    }

    #[test]
    fn chave_repetida_recusa_sem_gravar() {
        let original = "---\na: 1\nb: 2\na: 3\n---\n";
        let mut text = original.to_owned();
        assert!(set_property(&mut text, "b", s("x")).is_err());
        assert!(remove_property(&mut text, "a").is_err());
        assert_eq!(text, original);
    }

    #[test]
    fn bloco_que_guarda_as_linhas_em_branco_do_fim() {
        let original = "---\nk: |+\n  a\n\nn: 1\n---\n";
        let mut text = original.to_owned();
        set_property(&mut text, "n", s("dois")).unwrap();
        assert_eq!(text, "---\nk: |+\n  a\n\nn: dois\n---\n");
        let before = text.clone();
        match set_property(&mut text, "k", s("b")) {
            Ok(()) => {
                assert!(text.starts_with("---\nk: b\n"), "{text:?}");
                assert!(text.ends_with("n: dois\n---\n"), "{text:?}");
            }
            Err(_) => assert_eq!(text, before),
        }
    }
}
