
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum SqlNamespace {
    #[default]
    Empty,
    Branch(BTreeMap<String, SqlNamespace>),
    Leaf(Vec<String>),
}

impl SqlNamespace {
    pub fn is_leaf(&self) -> bool {
        matches!(self, SqlNamespace::Leaf(_))
    }

    pub fn entries(&self) -> Vec<(String, SqlNamespace)> {
        match self {
            SqlNamespace::Branch(map) => map
                .iter()
                .map(|(key, child)| (key.clone(), child.clone()))
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        match self {
            SqlNamespace::Branch(map) => map.len(),
            _ => 0,
        }
    }
}

pub fn path_key(segments: &[&str]) -> String {
    segments.join("/")
}
