//! Count production Rust lines with the same rules on both trees.
use quote::ToTokens;
use std::{
    collections::HashSet,
    env,
    error::Error,
    fs,
    ops::Range,
    path::{Path, PathBuf},
};
use syn::{
    spanned::Spanned,
    visit::{self, Visit},
    Attribute, Item,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const CRATES: [&str; 3] = ["datazen-ui", "datazen-ui-api", "datazen-rune-host"];

fn test(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        let tag = a.meta.to_token_stream().to_string();
        tag == "test"
            || tag.starts_with("cfg (test")
            || tag.starts_with("cfg (all (test")
            || tag.ends_with(":: test")
    })
}

#[derive(Default)]
struct Exclusions {
    ranges: Vec<Range<usize>>,
    submodules: Vec<String>,
    seen: bool,
}
impl Exclusions {
    fn mark(&mut self, node: &impl ToTokens) {
        let span = node.span();
        self.ranges.push(span.start().line - 1..span.end().line)
    }
}

impl<'ast> Visit<'ast> for Exclusions {
    fn visit_item(&mut self, i: &Item) {
        let attrs = match i {
            Item::Mod(m) => &m.attrs,
            Item::Impl(m) => &m.attrs,
            Item::Fn(m) => &m.attrs,
            Item::Trait(m) => &m.attrs,
            Item::Enum(m) => &m.attrs,
            Item::Struct(m) => &m.attrs,
            Item::Static(m) => &m.attrs,
            Item::Const(m) => &m.attrs,
            Item::Use(m) => &m.attrs,
            Item::Macro(m) => &m.attrs,
            _ => return,
        };
        self.seen = true;
        if test(attrs) {
            self.mark(i);
            if let Item::Mod(m) = i {
                if m.content.is_none() {
                    self.submodules.push(m.ident.to_string())
                }
            }
        } else if matches!(i, Item::Impl(_) | Item::Mod(_) | Item::Trait(_)) {
            visit::visit_item(self, i);
        }
    }
    fn visit_impl_item_fn(&mut self, m: &syn::ImplItemFn) {
        if test(&m.attrs) {
            self.mark(m)
        }
    }
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        if entry.file_type()?.is_dir() {
            collect(&p, files)?;
        } else if p.extension().is_some_and(|ext| ext == "rs") {
            files.push(p);
        }
    }
    Ok(())
}

fn production(root: &Path, name: &str) -> Result<usize> {
    let dir = root.join("crates").join(name).join("src");
    let mut files = vec![];
    collect(&dir, &mut files)?;
    let mut excluded = HashSet::new();
    let mut counts = vec![];
    for path in files {
        let src = fs::read_to_string(&path)?;
        let file = syn::parse_file(&src).map_err(|e| format!("{} {e}", path.display()))?;
        let mut scan = Exclusions::default();
        scan.visit_file(&file);
        if !scan.seen {
            continue;
        }
        let module = match path.file_stem().and_then(|s| s.to_str()) {
            Some("lib" | "mod" | "main") => path.parent().ok_or("no parent")?.to_owned(),
            _ => path.with_extension(""),
        };
        for name in scan.submodules {
            let child = module.join(name);
            excluded.insert(child.with_extension("rs"));
            excluded.insert(child);
        }
        let n = src
            .lines()
            .enumerate()
            .filter(|(i, line)| {
                let s = line.trim();
                !s.is_empty() && !s.starts_with("//") && !scan.ranges.iter().any(|r| r.contains(i))
            })
            .count();
        counts.push((path, n));
    }
    let mut n = 0;
    for (path, count) in counts {
        let is_test = path.strip_prefix(&dir)?.ancestors().any(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| matches!(s, "tests" | "test") || s.ends_with("_tests"))
        });
        if !is_test && !path.ancestors().any(|p| excluded.contains(p)) {
            n += count
        }
    }
    Ok(n)
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let old = args.next().ok_or("expected baseline checkout")?;
    let new = args.next().ok_or("expected current checkout")?;
    let (mut a, mut b) = (0, 0);
    for name in CRATES {
        let from = production(&old, name)?;
        let to = production(&new, name)?;
        println!("{name:<20} {from:>8} -> {to:>8}");
        a += from;
        b += to;
    }
    if a == 0 {
        return Err("empty baseline".into());
    }
    let cap = (a - 1) / 2;
    println!(
        "Total {a} -> {b} ({:.2}% reduction)",
        100.0 * (1.0 - b as f64 / a as f64)
    );
    println!(
        "Target <= {cap}, {} further lines to remove",
        b.saturating_sub(cap)
    );
    Ok(())
}
