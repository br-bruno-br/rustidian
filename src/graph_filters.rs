//! Filtros do grafo por pasta, tipo e autor: os valores que o cofre tem (com a contagem de notas),
//! a busca dentro da lista de valores e a regra que decide se uma nota passa.
//!
//! Tudo aqui é função pura sobre o texto das notas; o grafo calcula o catálogo uma vez por cofre
//! (ao montar o `Graph`), nunca a cada quadro.
use serde::{Deserialize, Serialize};
use serde_yaml_ng::Value as Yaml;
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facet {
    Folder,
    Type,
    Author,
}

/// O que um filtro olha em uma nota.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteFacets {
    /// A pasta da nota, com `/`; vazia para uma nota na raiz do cofre.
    pub folder: String,
    pub types: Vec<String>,
    pub authors: Vec<String>,
}

/// Um valor existente no cofre e quantas notas o têm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    pub name: String,
    pub count: usize,
    folded: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog {
    pub folders: Vec<Value>,
    pub types: Vec<Value>,
    pub authors: Vec<Value>,
}

impl Catalog {
    pub fn values(&self, facet: Facet) -> &[Value] {
        match facet {
            Facet::Folder => &self.folders,
            Facet::Type => &self.types,
            Facet::Author => &self.authors,
        }
    }
}

/// A escolha do usuário: dentro de uma lista vale OU, entre listas vale E. Lista vazia não filtra.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filters {
    pub folders: Vec<String>,
    pub types: Vec<String>,
    pub authors: Vec<String>,
}

impl Filters {
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty() && self.types.is_empty() && self.authors.is_empty()
    }

    pub fn selected(&self, facet: Facet) -> &[String] {
        match facet {
            Facet::Folder => &self.folders,
            Facet::Type => &self.types,
            Facet::Author => &self.authors,
        }
    }

    fn list(&mut self, facet: Facet) -> &mut Vec<String> {
        match facet {
            Facet::Folder => &mut self.folders,
            Facet::Type => &mut self.types,
            Facet::Author => &mut self.authors,
        }
    }

    pub fn is_selected(&self, facet: Facet, name: &str) -> bool {
        self.selected(facet).iter().any(|chosen| same(chosen, name))
    }

    /// Marca o valor, ou desmarca se já estava marcado.
    pub fn toggle(&mut self, facet: Facet, name: &str) {
        let list = self.list(facet);
        if list.iter().any(|chosen| same(chosen, name)) {
            list.retain(|chosen| !same(chosen, name));
        } else {
            list.push(name.to_owned());
        }
    }

    pub fn clear(&mut self, facet: Facet) {
        self.list(facet).clear();
    }

    /// Se a nota passa por todos os filtros que têm alguma escolha.
    pub fn allows(&self, note: &NoteFacets) -> bool {
        let folder = norm(&note.folder);
        let in_folder = self.folders.is_empty()
            || self.folders.iter().any(|chosen| {
                let chosen = norm(chosen);
                // A pasta marcada inclui as subpastas; a raiz (vazia) é só ela mesma.
                chosen == folder
                    || (!chosen.is_empty() && folder.starts_with(&format!("{chosen}/")))
            });
        let any = |chosen: &[String], have: &[String]| {
            chosen.is_empty()
                || chosen
                    .iter()
                    .any(|chosen| have.iter().any(|have| same(chosen, have)))
        };
        in_folder && any(&self.types, &note.types) && any(&self.authors, &note.authors)
    }
}

/// Maiúsculas e espaços nas pontas não distinguem dois valores.
fn norm(text: &str) -> String {
    text.trim().to_lowercase()
}

pub fn same(a: &str, b: &str) -> bool {
    norm(a) == norm(b)
}

/// Minúsculas e sem acento, para comparar o que se digita com o nome mostrado.
pub fn fold(text: &str) -> String {
    use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
    text.nfd()
        .filter(|character| !is_combining_mark(*character))
        .flat_map(char::to_lowercase)
        .collect()
}

const TYPE_KEYS: [&str; 2] = ["type", "tipo"];
const AUTHOR_KEYS: [&str; 2] = ["author", "autor"];

/// O valor como o filtro o mostra: `[[Pessoas/Fulano|Fulano Silva]]` vira `Fulano`.
fn plain(value: &str) -> String {
    let value = value.trim();
    let Some(inner) = value
        .strip_prefix("[[")
        .and_then(|inner| inner.strip_suffix("]]"))
    else {
        return value.to_owned();
    };
    let target = inner.split('|').next().unwrap_or(inner);
    let target = target.split('#').next().unwrap_or(target).trim();
    let name = target.rsplit('/').next().unwrap_or(target).trim();
    name.strip_suffix(".md").unwrap_or(name).trim().to_owned()
}

fn collect(value: &Yaml, found: &mut Vec<String>) {
    let text = match value {
        Yaml::String(text) => plain(text),
        Yaml::Number(number) => number.to_string(),
        // Um link sem aspas (`autor: [[Fulano]]`) chega do YAML como lista de lista.
        Yaml::Sequence(items) => {
            for item in items {
                collect(item, found);
            }
            return;
        }
        _ => return,
    };
    if !text.is_empty() && !found.iter().any(|have| same(have, &text)) {
        found.push(text);
    }
}

/// Os valores de pasta, tipo e autor de uma nota.
pub fn read(path: &Path, text: &str) -> NoteFacets {
    let mut facets = NoteFacets {
        folder: path.parent().map(crate::paths::slashed).unwrap_or_default(),
        ..NoteFacets::default()
    };
    if let Some(properties) = crate::metadata::frontmatter(text).ok().flatten() {
        for (name, value) in &properties.values {
            let Some(name) = name.as_str().map(str::to_lowercase) else {
                continue;
            };
            if TYPE_KEYS.contains(&name.as_str()) {
                collect(value, &mut facets.types);
            } else if AUTHOR_KEYS.contains(&name.as_str()) {
                collect(value, &mut facets.authors);
            }
        }
    }
    facets
}

type Tally = BTreeMap<String, (String, usize)>;

fn count(tally: &mut Tally, name: &str) {
    let entry = tally
        .entry(norm(name))
        .or_insert_with(|| (name.trim().to_owned(), 0));
    entry.1 += 1;
    // Escritas que só diferem na caixa viram um valor; fica a primeira em ordem alfabética.
    if name.trim() < entry.0.as_str() {
        entry.0 = name.trim().to_owned();
    }
}

fn values(tally: Tally) -> Vec<Value> {
    let mut values: Vec<Value> = tally
        .into_values()
        .map(|(name, count)| Value {
            folded: fold(&name),
            name,
            count,
        })
        .collect();
    values.sort_by(|a, b| (&a.folded, &a.name).cmp(&(&b.folded, &b.name)));
    values
}

/// Os valores do cofre, em ordem alfabética sem acento, com a contagem de notas de cada um. Uma
/// pasta conta também as notas das subpastas dela; a raiz do cofre (nome vazio) só as soltas.
pub fn catalog<'a>(notes: impl IntoIterator<Item = &'a NoteFacets>) -> Catalog {
    let (mut folders, mut types, mut authors) = (Tally::new(), Tally::new(), Tally::new());
    for note in notes {
        if note.folder.is_empty() {
            count(&mut folders, "");
        }
        for (position, _) in note.folder.match_indices('/') {
            count(&mut folders, &note.folder[..position]);
        }
        if !note.folder.is_empty() {
            count(&mut folders, &note.folder);
        }
        for (tally, found) in [(&mut types, &note.types), (&mut authors, &note.authors)] {
            for name in found {
                count(tally, name);
            }
        }
    }
    Catalog {
        folders: values(folders),
        types: values(types),
        authors: values(authors),
    }
}

/// Os valores cujo nome contém `query`, sem diferenciar maiúsculas nem acentos.
pub fn search<'a>(values: &'a [Value], query: &str) -> Vec<&'a Value> {
    let query = fold(query.trim());
    values
        .iter()
        .filter(|value| value.folded.contains(&query))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facets(path: &str, text: &str) -> NoteFacets {
        read(Path::new(path), text)
    }

    #[test]
    fn le_pasta_tipo_e_autor_do_front_matter() {
        let nota = facets(
            "Livros/Dom Casmurro.md",
            "---\ntype: Livro\nauthor: Machado de Assis\n---\n# Dom\n",
        );
        assert_eq!(nota.folder, "Livros");
        assert_eq!(nota.types, ["Livro"]);
        assert_eq!(nota.authors, ["Machado de Assis"]);
    }

    #[test]
    fn aceita_as_chaves_em_portugues_e_em_qualquer_caixa() {
        let nota = facets("A.md", "---\nTipo: Ata\nAutor: Maria\n---\n");
        assert_eq!(nota.types, ["Ata"]);
        assert_eq!(nota.authors, ["Maria"]);
    }

    #[test]
    fn nota_na_raiz_tem_pasta_vazia_e_sem_propriedades_nao_tem_valores() {
        let nota = facets("Solta.md", "# Solta\n");
        assert_eq!(nota.folder, "");
        assert!(nota.types.is_empty() && nota.authors.is_empty());
    }

    #[test]
    fn autor_em_link_aparece_como_o_nome_da_nota() {
        for texto in [
            "---\nautor: \"[[Fulano]]\"\n---\n",
            "---\nautor: \"[[Pessoas/Fulano|Fulano Silva]]\"\n---\n",
            "---\nautor: \"[[Fulano#Bio]]\"\n---\n",
            "---\nautor: [[Fulano]]\n---\n",
        ] {
            assert_eq!(facets("A.md", texto).authors, ["Fulano"], "{texto}");
        }
    }

    #[test]
    fn lista_yaml_de_valores_e_de_links_vira_varios_valores() {
        let nota = facets(
            "A.md",
            "---\nauthor:\n  - \"[[Ana]]\"\n  - Beto\ntype: [livro, \"[[Ensaio]]\"]\n---\n",
        );
        assert_eq!(nota.authors, ["Ana", "Beto"]);
        assert_eq!(nota.types, ["livro", "Ensaio"]);
    }

    #[test]
    fn front_matter_invalido_ou_valor_vazio_nao_quebra() {
        assert!(facets("A.md", "---\ntype: [\n---\n").types.is_empty());
        assert!(
            facets("A.md", "---\ntype:\nauthor: \"  \"\n---\n")
                .types
                .is_empty()
        );
        assert!(
            facets("A.md", "---\nauthor: \"\"\n---\n")
                .authors
                .is_empty()
        );
    }

    #[test]
    fn catalogo_conta_notas_por_valor_e_une_caixas_diferentes() {
        let notas = [
            facets("Home.md", "# Home\n"),
            facets("Livros/A.md", "---\ntype: Livro\nauthor: Ana\n---\n"),
            facets(
                "Livros/B.md",
                "---\ntype: livro\nauthor: \"[[Ana]]\"\n---\n",
            ),
            facets("Projetos/C.md", "---\ntipo: projeto\n---\n"),
        ];
        let catalogo = catalog(&notas);
        let ver = |valores: &[Value]| -> Vec<(String, usize)> {
            valores
                .iter()
                .map(|valor| (valor.name.clone(), valor.count))
                .collect()
        };
        assert_eq!(
            ver(&catalogo.types),
            [("Livro".to_owned(), 2), ("projeto".to_owned(), 1)]
        );
        assert_eq!(ver(&catalogo.authors), [("Ana".to_owned(), 2)]);
        assert_eq!(
            ver(&catalogo.folders),
            [
                (String::new(), 1),
                ("Livros".to_owned(), 2),
                ("Projetos".to_owned(), 1)
            ]
        );
    }

    #[test]
    fn pasta_pai_conta_as_notas_das_subpastas() {
        let notas = [
            facets("Projetos/A.md", ""),
            facets("Projetos/2026/B.md", ""),
            facets("Projetos/2026/C.md", ""),
        ];
        let catalogo = catalog(&notas);
        let nomes: Vec<_> = catalogo
            .folders
            .iter()
            .map(|valor| (valor.name.as_str(), valor.count))
            .collect();
        assert_eq!(nomes, [("Projetos", 3), ("Projetos/2026", 2)]);
    }

    #[test]
    fn busca_na_lista_ignora_acento_e_caixa() {
        let notas = [
            facets("A.md", "---\nauthor: João da Silva\n---\n"),
            facets("B.md", "---\nauthor: Joana\n---\n"),
            facets("C.md", "---\nauthor: Zélia\n---\n"),
        ];
        let catalogo = catalog(&notas);
        let nomes = |consulta: &str| -> Vec<String> {
            search(&catalogo.authors, consulta)
                .into_iter()
                .map(|valor| valor.name.clone())
                .collect()
        };
        assert_eq!(nomes("joao"), ["João da Silva"]);
        assert_eq!(nomes("JOÃO"), ["João da Silva"]);
        assert_eq!(nomes("zelia"), ["Zélia"]);
        assert_eq!(nomes("jo"), ["Joana", "João da Silva"]);
        assert_eq!(nomes("").len(), 3);
        assert!(nomes("xyz").is_empty());
    }

    #[test]
    fn e_entre_filtros_e_ou_dentro_de_cada_um() {
        let projeto_ana = facets("Projetos/A.md", "---\ntype: projeto\nauthor: Ana\n---\n");
        let projeto_beto = facets("Projetos/B.md", "---\ntype: projeto\nauthor: Beto\n---\n");
        let livro_ana = facets("Livros/C.md", "---\ntype: livro\nauthor: Ana\n---\n");
        let solta = facets("Solta.md", "");
        let mut filtros = Filters::default();
        assert!(filtros.allows(&solta), "sem escolha, tudo passa");
        filtros.toggle(Facet::Folder, "Projetos");
        assert!(filtros.allows(&projeto_ana) && filtros.allows(&projeto_beto));
        assert!(!filtros.allows(&livro_ana) && !filtros.allows(&solta));
        // OU dentro do mesmo filtro.
        filtros.toggle(Facet::Folder, "Livros");
        assert!(filtros.allows(&livro_ana) && filtros.allows(&projeto_beto));
        // E entre filtros diferentes.
        filtros.toggle(Facet::Author, "ana");
        assert!(filtros.allows(&projeto_ana) && filtros.allows(&livro_ana));
        assert!(!filtros.allows(&projeto_beto));
        filtros.toggle(Facet::Type, "livro");
        assert!(filtros.allows(&livro_ana));
        assert!(!filtros.allows(&projeto_ana));
        // Desmarcar e limpar.
        filtros.toggle(Facet::Type, "livro");
        assert!(filtros.allows(&projeto_ana));
        filtros.clear(Facet::Folder);
        filtros.clear(Facet::Author);
        assert!(filtros.is_empty());
    }

    #[test]
    fn pasta_marcada_inclui_as_subpastas_e_a_raiz_so_a_ela_mesma() {
        let sub = facets("Projetos/2026/A.md", "");
        let raiz = facets("Solta.md", "");
        let parecida = facets("Projetos2/A.md", "");
        let mut filtros = Filters::default();
        filtros.toggle(Facet::Folder, "Projetos");
        assert!(filtros.allows(&sub));
        assert!(!filtros.allows(&parecida), "Projetos2 não é Projetos");
        assert!(!filtros.allows(&raiz));
        filtros.clear(Facet::Folder);
        filtros.toggle(Facet::Folder, "");
        assert!(filtros.allows(&raiz));
        assert!(!filtros.allows(&sub), "a raiz não inclui as pastas");
    }

    #[test]
    fn o_estado_dos_filtros_volta_do_json_e_aceita_json_antigo() {
        let mut filtros = Filters::default();
        filtros.toggle(Facet::Type, "livro");
        filtros.toggle(Facet::Folder, "Livros");
        let json = serde_json::to_string(&filtros).unwrap();
        assert_eq!(serde_json::from_str::<Filters>(&json).unwrap(), filtros);
        assert_eq!(
            serde_json::from_str::<Filters>("{}").unwrap(),
            Filters::default()
        );
    }
}
