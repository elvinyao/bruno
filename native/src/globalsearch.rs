//! B23: Bruno's GlobalSearchModal search (Cmd/Ctrl+K): collections,
//! folders and requests of the open collections, by name, URL or path,
//! and the "Bruno Documentation" entry. The search itself, without the
//! window, so it can be checked against Bruno's `searchInCollections`,
//! `normalizeQuery`, `isValidQuery` and `sortResults`.
use crate::workspace::Tree;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Documentation,
    Collection,
    Folder,
    Request,
}

impl Kind {
    /// Bruno's `getTypeLabel`: none for requests.
    pub fn label(self) -> &'static str {
        match self {
            Self::Documentation => "Documentation",
            Self::Collection => "Collection",
            Self::Folder => "Folder",
            Self::Request => "",
        }
    }

    fn order(self) -> u8 {
        match self {
            Self::Collection => 0,
            Self::Folder => 1,
            Self::Request => 2,
            Self::Documentation => 3,
        }
    }
}

/// What matched, in Bruno's sort priority.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Matched {
    Collection,
    Folder,
    Request,
    Url,
    Path,
    Documentation,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Hit {
    pub kind: Kind,
    pub matched: Matched,
    /// Index of the collection in the sources (none for documentation).
    pub collection: Option<usize>,
    /// The folder or request file, or the collection root.
    pub path: PathBuf,
    pub name: String,
    /// The second line: the item path (`collection/folder/name`), a
    /// request's URL, or the documentation entry's description.
    pub detail: String,
    /// A request's method badge (upper case, `-` as space).
    pub method: String,
}

impl Hit {
    fn documentation() -> Self {
        Self {
            kind: Kind::Documentation,
            matched: Matched::Documentation,
            collection: None,
            path: PathBuf::new(),
            name: "Bruno Documentation".into(),
            detail: "Browse the official Bruno documentation".into(),
            method: String::new(),
        }
    }

    fn collection(index: usize, source: &Source) -> Self {
        Self {
            kind: Kind::Collection,
            matched: Matched::Collection,
            collection: Some(index),
            path: source.root.to_owned(),
            name: source.name.to_owned(),
            detail: source.name.to_owned(),
            method: String::new(),
        }
    }
}

/// An open collection to search.
pub struct Source<'a> {
    pub name: &'a str,
    pub root: &'a Path,
    pub tree: &'a Tree,
}

/// Bruno's `normalizeQuery`: trimmed, runs of `/` as one.
pub fn normalize(query: &str) -> String {
    let mut out = String::new();
    for c in query.trim().chars() {
        if c == '/' && out.ends_with('/') {
            continue;
        }
        out.push(c);
    }
    out
}

/// Bruno's `isValidQuery`.
fn valid(query: &str) -> bool {
    let mut chars = query.chars();
    !query.is_empty()
        && query != "/"
        && !(chars.next().is_some_and(|c| !c.is_ascii_alphanumeric()) && chars.next().is_none())
}

/// What the modal lists for `query`: with nothing typed, the
/// documentation entry and every collection by name.
pub fn search(query: &str, sources: &[Source]) -> Vec<Hit> {
    let query = normalize(query);
    if query.is_empty() {
        let mut collections: Vec<Hit> = sources
            .iter()
            .enumerate()
            .map(|(i, s)| Hit::collection(i, s))
            .collect();
        collections.sort_by(|a, b| compare(&a.name, &b.name));
        let mut hits = vec![Hit::documentation()];
        hits.extend(collections);
        return hits;
    }
    if !valid(&query) {
        return vec![];
    }
    let lower = query.to_lowercase();
    let terms: Vec<&str> = lower
        .split(|c: char| c.is_whitespace() || c == '/')
        .filter(|t| !t.is_empty())
        .collect();
    if terms.is_empty() {
        return vec![];
    }
    let path_match = query.contains('/');
    let all = |text: &str| {
        let text = text.to_lowercase();
        terms.iter().all(|t| text.contains(t))
    };
    let mut hits = vec![];
    let joined = terms.join(" ");
    if ["documentation", "docs", "bruno docs"]
        .iter()
        .any(|t| t.contains(&joined))
    {
        hits.push(Hit::documentation());
    }
    for (index, source) in sources.iter().enumerate() {
        if all(source.name) {
            hits.push(Hit::collection(index, source));
        }
        let folders: HashMap<&Path, &str> = source
            .tree
            .rows
            .iter()
            .filter(|r| r.directory)
            .map(|r| (r.path.as_path(), r.title.as_str()))
            .collect();
        for row in &source.tree.rows {
            let item_path = item_path(source, &folders, &row.path, &row.title);
            let by_path = path_match && all(&item_path);
            if row.directory {
                let by_name = all(&row.title);
                if by_name || by_path {
                    hits.push(Hit {
                        kind: Kind::Folder,
                        matched: if by_name {
                            Matched::Folder
                        } else {
                            Matched::Path
                        },
                        collection: Some(index),
                        path: row.path.clone(),
                        name: row.title.clone(),
                        detail: item_path,
                        method: String::new(),
                    });
                }
                continue;
            }
            let by_name = all(&row.title);
            let by_url = all(&row.url);
            if by_name || by_url || by_path {
                hits.push(Hit {
                    kind: Kind::Request,
                    matched: if by_name {
                        Matched::Request
                    } else if by_url {
                        Matched::Url
                    } else {
                        Matched::Path
                    },
                    collection: Some(index),
                    path: row.path.clone(),
                    name: row.title.clone(),
                    detail: row.url.clone(),
                    method: row.search_method.to_uppercase().replace('-', " "),
                });
            }
        }
    }
    // Bruno's sortResults (a stable sort).
    hits.sort_by(|a, b| {
        let doc = |h: &Hit| h.kind != Kind::Documentation;
        doc(a)
            .cmp(&doc(b))
            .then(a.matched.cmp(&b.matched))
            .then(a.kind.order().cmp(&b.kind.order()))
            .then_with(|| compare(&a.name.to_lowercase(), &b.name.to_lowercase()))
    });
    hits
}

/// Bruno's `getItemPath`: the collection's name, then each folder's and
/// the item's own, joined with `/`.
fn item_path(source: &Source, folders: &HashMap<&Path, &str>, path: &Path, title: &str) -> String {
    let mut parts = vec![title.to_owned()];
    for dir in path.ancestors().skip(1) {
        if dir == source.root {
            break;
        }
        match folders.get(dir) {
            Some(name) => parts.push((*name).to_owned()),
            None => break,
        }
    }
    parts.push(source.name.to_owned());
    parts.reverse();
    parts.join("/")
}

/// `localeCompare` as Electron's ICU root collation orders names: first
/// by base letter (whitespace, then punctuation, symbols, digits, letters;
/// case and accents ignored), then by accents, then lower case before
/// upper case, then code point.
pub(crate) fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    let primary = |s: &str| s.chars().map(primary_weight).collect::<Vec<_>>();
    let accents = |s: &str| s.chars().map(|c| fold_accent(c) != c).collect::<Vec<_>>();
    // Lower case sorts first (ICU's tertiary level, caseFirst off).
    let case = |s: &str| s.chars().map(char::is_uppercase).collect::<Vec<_>>();
    primary(a)
        .cmp(&primary(b))
        .then_with(|| accents(a).cmp(&accents(b)))
        .then_with(|| case(a).cmp(&case(b)))
        .then_with(|| a.cmp(b))
}

/// A character's place at ICU's primary level.
fn primary_weight(c: char) -> (u8, u32) {
    let base = fold_accent(c);
    let lower = base.to_lowercase().next().unwrap_or(base);
    let class = if c.is_whitespace() {
        0
    } else if c.is_ascii_punctuation() && !"$+<=>^`|~".contains(c) {
        1
    } else if c.is_alphabetic() {
        4
    } else if c.is_numeric() {
        3
    } else {
        2
    };
    // Punctuation keeps ICU's own order for the common ASCII marks.
    let order = if class == 1 {
        "_-,;:!?.'\"()[]{}@*/\\&#%"
            .find(c)
            .map_or(u32::from(c), |i| i as u32)
    } else {
        u32::from(lower)
    };
    (class, order)
}

/// The base letter of a Latin letter with a diacritic.
fn fold_accent(c: char) -> char {
    const FROM: &str = "ÀÁÂÃÄÅàáâãäåÇçÈÉÊËèéêëÌÍÎÏìíîïÑñÒÓÔÕÖØòóôõöøÙÚÛÜùúûüÝýÿ";
    const TO: &str = "AAAAAAaaaaaaCcEEEEeeeeIIIIiiiiNnOOOOOOooooooUUUUuuuuYyy";
    FROM.chars()
        .position(|f| f == c)
        .and_then(|i| TO.chars().nth(i))
        .unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn collection() -> (tempfile::TempDir, PathBuf, Tree) {
        let dir = tempfile::tempdir().unwrap();
        let root = bruno_files::paths::canonical(dir.path()).unwrap();
        fs::write(root.join("bruno.json"), r#"{"name":"Shop","version":"1"}"#).unwrap();
        fs::create_dir(root.join("users")).unwrap();
        fs::write(root.join("users/folder.bru"), "meta {\n  name: Users\n}\n").unwrap();
        fs::write(
            root.join("users/list.bru"),
            "meta {\n  name: List users\n  seq: 1\n}\n\nget {\n  url: https://api.test/users\n}\n",
        )
        .unwrap();
        fs::write(
            root.join("orders.bru"),
            "meta {\n  name: Orders\n  seq: 2\n}\n\npost {\n  url: https://api.test/orders\n}\n",
        )
        .unwrap();
        fs::write(
            root.join("hello.bru"),
            "meta {\n  name: Hello\n  type: grpc\n  seq: 3\n}\n\ngrpc {\n  url: localhost:50051\n  method: /hello.Greeter/SayHello\n  methodType: server_streaming\n}\n",
        )
        .unwrap();
        let tree = Tree::scan(&root).unwrap();
        (dir, root, tree)
    }

    #[test]
    fn empty_query_lists_documentation_then_collections_by_name() {
        let (_d, root, tree) = collection();
        let (_e, other, tree2) = collection();
        let sources = [
            Source {
                name: "zeta",
                root: &root,
                tree: &tree,
            },
            Source {
                name: "Alpha",
                root: &other,
                tree: &tree2,
            },
        ];
        let hits = search("  ", &sources);
        let names: Vec<_> = hits.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, ["Bruno Documentation", "Alpha", "zeta"]);
        assert_eq!(hits[0].detail, "Browse the official Bruno documentation");
        assert_eq!(hits[1].kind.label(), "Collection");
    }

    #[test]
    fn requests_match_by_name_then_url_and_folders_by_name() {
        let (_d, root, tree) = collection();
        let sources = [Source {
            name: "Shop",
            root: &root,
            tree: &tree,
        }];
        let hits = search("users", &sources);
        let got: Vec<_> = hits
            .iter()
            .map(|h| (h.name.as_str(), h.kind, h.matched))
            .collect();
        assert_eq!(
            got,
            [
                ("Users", Kind::Folder, Matched::Folder),
                ("List users", Kind::Request, Matched::Request)
            ]
        );
        assert_eq!(hits[0].detail, "Shop/Users");
        assert_eq!(hits[1].detail, "https://api.test/users");
        assert_eq!(hits[1].method, "GET");
        let by_url = search("api.test/orders", &sources);
        assert_eq!(by_url.len(), 1);
        assert_eq!(by_url[0].matched, Matched::Url);
        assert_eq!(by_url[0].method, "POST");
        // gRPC shows its method path, as Bruno's search does; the path
        // match needs a slash.
        let grpc = search("hello", &sources);
        assert_eq!(grpc[0].method, "/HELLO.GREETER/SAYHELLO");
        let path = search("shop/users/list", &sources);
        assert!(path.iter().any(|h| h.name == "List users"));
        assert!(search("shop users list", &sources).is_empty());
    }

    #[test]
    fn documentation_and_invalid_queries() {
        let (_d, root, tree) = collection();
        let sources = [Source {
            name: "Shop",
            root: &root,
            tree: &tree,
        }];
        assert_eq!(search("doc", &sources)[0].kind, Kind::Documentation);
        assert_eq!(search("bruno d", &sources)[0].kind, Kind::Documentation);
        assert!(search("/", &sources).is_empty());
        assert!(search("?", &sources).is_empty());
        assert!(search("//", &sources).is_empty());
        assert_eq!(normalize(" a//b/// "), "a/b/");
        // A collection name match comes before requests.
        let hits = search("o", &sources);
        assert_eq!(hits[0].kind, Kind::Documentation);
        assert_eq!(hits[1].kind, Kind::Collection);
    }
}
