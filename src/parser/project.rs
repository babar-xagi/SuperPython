//! Resolve imports before type checking. Only explicitly public definitions
//! cross file boundaries. Each token keeps its original file and coordinates.
use super::*;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

type Names = HashMap<String, String>;

pub struct Source {
    pub path: PathBuf,
    pub text: String,
}

#[derive(Default)]
pub struct Project {
    pub files: Vec<Source>,
    pub imports: HashMap<usize, std::collections::BTreeSet<String>>,
    pub functions: Vec<Function>,
    pub catalog: Catalog,
    root: PathBuf,
    loaded: HashMap<PathBuf, Names>,
    active: Vec<PathBuf>,
    identities: HashSet<(u64, u64)>,
}

impl Project {
    pub fn parse(&mut self, path: &Path, source_dir: Option<&Path>) -> Checked<()> {
        let at = Pos {
            file: 0,
            line: 1,
            column: 1,
        };
        let resolved = path.canonicalize().map_err(|e| at.error(e.to_string()))?;
        self.root = match source_dir {
            None => resolved.parent().unwrap().to_owned(),
            Some(root) => root.canonicalize().map_err(|e| at.error(e.to_string()))?,
        };
        if !self.root.is_dir() || !resolved.starts_with(&self.root) {
            return Err(at.error("entry file must be under the source directory"));
        }
        self.load(resolved, path.to_owned(), at)?;
        Ok(())
    }

    fn load(&mut self, file: PathBuf, display: PathBuf, at: Pos) -> Checked<Names> {
        if let Some(exports) = self.loaded.get(&file) {
            return Ok(exports.clone());
        }
        if self.active.contains(&file) {
            let chain = self
                .active
                .iter()
                .chain([&file])
                .map(|p| {
                    p.strip_prefix(&self.root)
                        .unwrap_or(p)
                        .display()
                        .to_string()
                })
                .collect::<Vec<_>>()
                .join(" -> ");
            return Err(at.error(format!("import cycle: {chain}")));
        }
        if self.active.len() >= 64 {
            return Err(at.error("module depth limit exceeded"));
        }
        let meta = fs::metadata(&file).map_err(|e| at.error(e.to_string()))?;
        if !meta.is_file() {
            return Err(at.error("module must be a regular file"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if !self.identities.insert((meta.dev(), meta.ino())) {
                return Err(at.error("multiple module paths refer to the same file"));
            }
        }
        let text = fs::read_to_string(&file).map_err(|e| at.error(e.to_string()))?;
        let id = self.files.len();
        self.files.push(Source {
            path: display,
            text: text.clone(),
        });
        self.active.push(file.clone());
        let mut parser = Parser {
            tokens: lex(&text, id)?,
            index: 0,
            scope: Names::new(),
            modules: HashSet::new(),
            params: HashMap::new(),
            scalar_payload: false,
            extra: None,
            catalog: Catalog::default(),
        };
        while matches!(parser.current().text, "from" | "import") {
            let site = parser.current().at;
            let from = parser.take("from");
            if !from {
                parser.expect("import")?;
            }
            let mut parts = vec![parser.name()?];
            while parser.take(".") {
                parts.push(parser.name()?);
            }
            let member = if from {
                parser.expect("import")?;
                Some(parser.name()?)
            } else {
                None
            };
            let alias = if parser.take("as") {
                parser.binding_name()?
            } else {
                member.as_ref().unwrap_or(parts.last().unwrap()).clone()
            };
            parser.expect(NL)?;
            if Number::named(&alias).is_some()
                || alias == "str"
                || builtin(&alias)
                || matches!(
                    alias.as_str(),
                    "view"
                        | "edit"
                        | "unit"
                        | "len"
                        | "slice"
                        | "Buffer"
                        | "Option"
                        | "Result"
                        | "Allocator"
                        | "Arena"
                        | "Array"
                )
                || Atom::named(&alias).is_some()
                || parser.scope.contains_key(&alias)
                || parser.modules.contains(&alias)
            {
                return Err(site.error(format!("conflicting import {alias}")));
            }
            let import = if parts[0] == "std" {
                parts.join(".")
            } else {
                format!("{}.spy", parts.join("/"))
            };
            self.imports.entry(id).or_default().insert(import);
            let exports = if parts[0] == "std" {
                let mut names = Names::new();
                if parts.len() == 2 {
                    for &(module, member, symbol) in crate::library::ITERATORS {
                        if module == parts[1] {
                            names.insert(member.into(), symbol.into());
                        }
                    }
                    for f in crate::library::FUNCTIONS
                        .iter()
                        .filter(|f| f.module == parts[1])
                    {
                        names.insert(f.name.into(), f.symbol());
                    }
                }
                if names.is_empty() {
                    return Err(site.error("unknown standard module"));
                }
                names
            } else {
                let relative = PathBuf::from(parts.join("/")).with_extension("spy");
                let path = self.root.join(&relative);
                let resolved = path
                    .canonicalize()
                    .map_err(|e| site.error(format!("cannot import {}: {e}", parts.join("."))))?;
                if resolved != path || !resolved.starts_with(&self.root) {
                    return Err(site.error("module path aliases or escapes source root"));
                }
                self.load(resolved, relative, site)?
            };
            if let Some(member) = member {
                let symbol = exports
                    .get(&member)
                    .ok_or_else(|| site.error(format!("missing or private import {member}")))?;
                parser.scope.insert(alias, symbol.clone());
            } else {
                parser.modules.insert(alias.clone());
                for (name, symbol) in exports {
                    parser.scope.insert(format!("{alias}.{name}"), symbol);
                }
            }
        }
        parser.catalog = std::mem::take(&mut self.catalog);
        let module = if id == 0 {
            String::new()
        } else {
            self.files[id]
                .path
                .with_extension("")
                .iter()
                .map(|s| s.to_string_lossy())
                .collect::<Vec<_>>()
                .join(".")
        };
        let exports = parser.declarations(&module, &mut self.functions)?;
        self.catalog = parser.catalog;
        self.active.pop();
        self.loaded.insert(file, exports.clone());
        Ok(exports)
    }
}
