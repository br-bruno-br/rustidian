//! Read-only graph snapshots built from the shared vault resolver and query language.
use crate::{
    graph_filters::{self, Catalog, Filters, NoteFacets},
    query::Query,
    vault::{Note, Vault, is_ignored_path, is_markdown},
};
use pulldown_cmark::{Event, Parser, Tag};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Note,
    Unresolved,
    Attachment,
    Tag,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub path: PathBuf,
    pub label: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// Pasta, tipo e autor de cada nó (só os de nota), na ordem de `nodes`.
    pub facets: Vec<Option<NoteFacets>>,
    /// Os valores que os filtros oferecem, calculados uma vez junto com o grafo.
    pub catalog: Catalog,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub query: String,
    pub color: [u8; 4],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub filter: String,
    /// Pasta, tipo e autor: só as notas que passam ficam (E entre filtros, OU dentro de um).
    pub filters: Filters,
    pub groups: Vec<Group>,
    pub tags: bool,
    pub attachments: bool,
    pub existing_only: bool,
    pub orphans: bool,
    pub depth: usize,
    pub incoming: bool,
    pub outgoing: bool,
    pub neighbor_links: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            filter: String::new(),
            filters: Filters::default(),
            groups: Vec::new(),
            tags: false,
            attachments: false,
            existing_only: false,
            orphans: true,
            depth: 1,
            incoming: true,
            outgoing: true,
            neighbor_links: false,
        }
    }
}

/// Indices refer to the original snapshot; filtering never renumbers a node.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub nodes: Vec<usize>,
    pub edges: Vec<Edge>,
    pub groups: BTreeMap<usize, usize>,
    pub orphans: Vec<usize>,
}

/// O que o grafo lê do texto de uma nota: com o mesmo valor antes e depois de uma gravação, nós,
/// ligações e filtros não mudam (o caminho e os anexos ficam por conta de quem compara).
#[derive(Debug, PartialEq, Eq)]
pub struct NoteShape {
    links: Vec<String>,
    tags: Vec<String>,
    facets: NoteFacets,
}

pub fn note_shape(note: &Note) -> NoteShape {
    NoteShape {
        links: links(&note.text),
        tags: note.tags.clone(),
        facets: graph_filters::read(&note.path, &note.text),
    }
}

// The tag namespace cannot collide with a real file that has the same path text.
type Key = (bool, PathBuf);

impl Graph {
    pub fn from_vault(vault: &Vault) -> Self {
        let mut nodes: BTreeMap<Key, Node> = BTreeMap::new();
        let mut edges = BTreeSet::new();
        for note in &vault.notes {
            if !is_ignored_path(&note.path) {
                insert(&mut nodes, note.path.clone(), Kind::Note);
            }
        }
        for path in &vault.attachments {
            if !is_ignored_path(path) {
                insert(&mut nodes, path.clone(), Kind::Attachment);
            }
        }
        for note in &vault.notes {
            if is_ignored_path(&note.path) {
                continue;
            }
            let from = (false, note.path.clone());
            for target in links(&note.text) {
                if external(&target) {
                    continue;
                }
                let destination = vault.resolve_destination(&note.path, &target);
                let (path, kind) = if let Some(path) = destination {
                    let kind = if is_markdown(&path) {
                        Kind::Note
                    } else {
                        Kind::Attachment
                    };
                    (path, kind)
                } else if let Some(path) = unresolved(&target) {
                    (path, Kind::Unresolved)
                } else {
                    continue;
                };
                if is_ignored_path(&path) || path == note.path {
                    continue;
                }
                let to = insert(&mut nodes, path, kind);
                edges.insert((from.clone(), to));
            }
            for tag in &note.tags {
                let path =
                    PathBuf::from(format!("#{}", tag.trim_start_matches('#').to_lowercase()));
                let to = insert(&mut nodes, path, Kind::Tag);
                edges.insert((from.clone(), to));
            }
        }
        let indices: BTreeMap<_, _> = nodes
            .keys()
            .cloned()
            .enumerate()
            .map(|(i, key)| (key, i))
            .collect();
        // Pasta, tipo e autor de cada nota: lidos uma vez aqui, nunca a cada quadro.
        let texts: HashMap<&Path, &str> = vault
            .notes
            .iter()
            .map(|note| (note.path.as_path(), note.text.as_str()))
            .collect();
        let nodes: Vec<Node> = nodes.into_values().collect();
        let facets: Vec<Option<NoteFacets>> = nodes
            .iter()
            .map(|node| {
                (node.kind == Kind::Note).then(|| {
                    graph_filters::read(
                        &node.path,
                        texts.get(node.path.as_path()).copied().unwrap_or(""),
                    )
                })
            })
            .collect();
        Self {
            catalog: graph_filters::catalog(facets.iter().flatten()),
            facets,
            nodes,
            edges: edges
                .into_iter()
                .map(|(from, to)| Edge {
                    from: indices[&from],
                    to: indices[&to],
                })
                .collect(),
        }
    }

    /// Tira de `allowed` as notas que não passam em pasta, tipo e autor. Os nós que não são nota
    /// (tag, sem arquivo, anexo) só ficam se uma nota que passou liga a eles; assim nenhum fica
    /// solto por causa de um filtro.
    fn apply_filters(&self, mut allowed: Vec<bool>, filters: &Filters) -> Vec<bool> {
        if filters.is_empty() {
            return allowed;
        }
        let passes: Vec<bool> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, node)| {
                allowed[i]
                    && node.kind == Kind::Note
                    && self
                        .facets
                        .get(i)
                        .and_then(Option::as_ref)
                        .is_some_and(|facets| filters.allows(facets))
            })
            .collect();
        let mut linked = vec![false; self.nodes.len()];
        for edge in &self.edges {
            linked[edge.to] |= passes[edge.from];
            linked[edge.from] |= passes[edge.to];
        }
        for (i, node) in self.nodes.iter().enumerate() {
            allowed[i] &= if node.kind == Kind::Note {
                passes[i]
            } else {
                linked[i]
            };
        }
        allowed
    }

    pub fn node(&self, path: &Path) -> Option<usize> {
        self.nodes
            .iter()
            .position(|node| node.kind != Kind::Tag && node.path == path)
    }

    /// Use the same vault snapshot that produced this graph. Queries are evaluated
    /// before traversal; a hidden node cannot act as an invisible local bridge.
    pub fn visible(
        &self,
        vault: &Vault,
        options: &Options,
        root: Option<&Path>,
    ) -> Result<View, String> {
        let query = Query::parse(&options.filter)?;
        let groups = options
            .groups
            .iter()
            .enumerate()
            .map(|(i, group)| {
                Query::parse(&group.query).map_err(|error| format!("Group {}: {error}", i + 1))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let notes: HashMap<_, _> = vault
            .notes
            .iter()
            .map(|note| (note.path.as_path(), note))
            .collect();
        let allowed: Vec<_> = self
            .nodes
            .iter()
            .map(|node| {
                (options.tags || node.kind != Kind::Tag)
                    && (options.attachments || node.kind != Kind::Attachment)
                    && (!options.existing_only || node.kind != Kind::Unresolved)
                    && matches(&query, node, &notes)
            })
            .collect();
        let allowed = self.apply_filters(allowed, &options.filters);
        let eligible: Vec<_> = self
            .edges
            .iter()
            .copied()
            .filter(|edge| allowed[edge.from] && allowed[edge.to])
            .collect();
        let (mut selected, edges) = if let Some(path) = root {
            let Some(root) = self.node(path).filter(|&i| allowed[i]) else {
                return Ok(View::default());
            };
            let mut selected = BTreeSet::from([root]);
            let mut frontier = HashSet::from([root]);
            let mut traversed = BTreeSet::new();
            for _ in 0..options.depth.clamp(1, 5) {
                let mut next = HashSet::new();
                for edge in &eligible {
                    if options.outgoing && frontier.contains(&edge.from) {
                        next.insert(edge.to);
                        traversed.insert(*edge);
                    }
                    if options.incoming && frontier.contains(&edge.to) {
                        next.insert(edge.from);
                        traversed.insert(*edge);
                    }
                }
                next.retain(|node| !selected.contains(node));
                selected.extend(next.iter().copied());
                frontier = next;
                if frontier.is_empty() {
                    break;
                }
            }
            if options.neighbor_links {
                traversed.extend(
                    eligible
                        .iter()
                        .filter(|edge| selected.contains(&edge.from) && selected.contains(&edge.to))
                        .copied(),
                );
            }
            (selected, traversed.into_iter().collect::<Vec<_>>())
        } else {
            (
                allowed
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &allowed)| allowed.then_some(i))
                    .collect(),
                eligible,
            )
        };
        let connected: HashSet<_> = edges.iter().flat_map(|edge| [edge.from, edge.to]).collect();
        if root.is_none() && !options.orphans {
            selected.retain(|node| connected.contains(node));
        }
        let mut view = View {
            nodes: selected.iter().copied().collect(),
            orphans: selected
                .iter()
                .filter(|node| !connected.contains(*node))
                .copied()
                .collect(),
            edges,
            ..View::default()
        };
        for &index in &view.nodes {
            if let Some(group) = groups
                .iter()
                .position(|query| matches(query, &self.nodes[index], &notes))
            {
                view.groups.insert(index, group);
            }
        }
        Ok(view)
    }
}

fn insert(nodes: &mut BTreeMap<Key, Node>, path: PathBuf, kind: Kind) -> Key {
    let key = (kind == Kind::Tag, path.clone());
    nodes.entry(key.clone()).or_insert_with(|| Node {
        label: if kind == Kind::Tag {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            crate::vault::file_title(&path)
        },
        path,
        kind,
    });
    key
}

fn links(text: &str) -> Vec<String> {
    let offset = crate::metadata::frontmatter(text)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    let body = &text[offset..];
    // Um `[[link]]` no valor de uma propriedade (`autor: "[[Fulano]]"`, ou numa lista) é uma
    // aresta, como no painel de links de entrada, que já lê o texto todo. Os links Markdown e
    // as imagens só valem no corpo.
    let mut links: Vec<String> = crate::vault::wiki_spans_outside(&text[..offset], &[])
        .into_iter()
        .map(|(_, target)| target)
        .collect();
    let mut blocked = Vec::new();
    for (event, range) in Parser::new(body).into_offset_iter() {
        match event {
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                links.push(dest_url.into_string());
                blocked.push(range);
            }
            Event::Start(Tag::CodeBlock(_))
            | Event::Code(_)
            | Event::Html(_)
            | Event::InlineHtml(_) => blocked.push(range),
            _ => {}
        }
    }
    blocked.sort_by_key(|range| range.start);
    let mut literal = 0;
    let mut literal_end = 0;
    for (range, target) in crate::vault::wiki_spans(body) {
        while let Some(literal_range) = blocked
            .get(literal)
            .filter(|blocked| blocked.start < range.end)
        {
            literal_end = literal_end.max(literal_range.end);
            literal += 1;
        }
        if literal_end <= range.start {
            links.push(target);
        }
    }
    links
}

fn external(target: &str) -> bool {
    let target = target.trim();
    target.starts_with("//")
        || target.split_once(':').is_some_and(|(scheme, _)| {
            scheme
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
                && scheme
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'+' | b'-' | b'.'))
        })
}

fn unresolved(target: &str) -> Option<PathBuf> {
    let target = target.split('|').next()?.split('#').next()?.trim();
    let target = crate::paths::decode(target)?;
    let path = crate::paths::normalise(Path::new(&target))?;
    if path.as_os_str().is_empty()
        || external(&target)
        || target
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '[' | ']' | '<' | '>'))
        // Unindexed attachments cannot be resolved by the current vault index.
        // A missing dotted note needs an explicit .md suffix to distinguish it.
        || (path.extension().is_some() && !is_markdown(&path))
    {
        return None;
    }
    let path = crate::paths::markdown_name(&path);
    crate::paths::wiki_path_supported(&path).then_some(path)
}

fn matches(query: &Query, node: &Node, notes: &HashMap<&Path, &Note>) -> bool {
    if query.source().trim().is_empty() {
        return true;
    }
    if node.kind == Kind::Note
        && let Some(note) = notes.get(node.path.as_path())
    {
        return query.matches(note);
    }
    let text = if node.kind == Kind::Tag {
        node.path.to_string_lossy().into_owned()
    } else {
        String::new()
    };
    let mut note = Note::new(node.path.clone(), text);
    if node.kind == Kind::Tag {
        note.tags = vec![
            node.path
                .to_string_lossy()
                .trim_start_matches('#')
                .to_owned(),
        ];
    }
    query.matches(&note)
}
