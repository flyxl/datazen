
use super::super::inputs::DriverMeta;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaTreeCategory {
    pub id: &'static str,
    pub label_key: &'static str,
}

pub const BASE_CATEGORIES: [SchemaTreeCategory; 2] = [
    SchemaTreeCategory {
        id: "tables",
        label_key: "schemaTree.tables",
    },
    SchemaTreeCategory {
        id: "views",
        label_key: "schemaTree.views",
    },
];

fn object_kind_category(kind: &str) -> Option<SchemaTreeCategory> {
    Some(match kind {
        "function" => SchemaTreeCategory {
            id: "function",
            label_key: "schemaTree.functions",
        },
        "procedure" => SchemaTreeCategory {
            id: "procedure",
            label_key: "schemaTree.procedures",
        },
        "trigger" => SchemaTreeCategory {
            id: "trigger",
            label_key: "schemaTree.triggers",
        },
        "sequence" => SchemaTreeCategory {
            id: "sequence",
            label_key: "schemaTree.sequences",
        },
        "type" => SchemaTreeCategory {
            id: "type",
            label_key: "schemaTree.types",
        },
        _ => return None,
    })
}

pub fn get_categories_for_driver(meta: Option<&DriverMeta>) -> Vec<SchemaTreeCategory> {
    let mut cats: Vec<SchemaTreeCategory> = BASE_CATEGORIES.to_vec();
    let Some(meta) = meta else { return cats };
    for kind in &meta.supported_object_kinds {
        if let Some(cat) = object_kind_category(kind) {
            cats.push(cat);
        }
    }
    cats
}
