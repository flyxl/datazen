//! Resolve bare table names in the loaded catalog. Bound targets carry their
//! own identity and never use this fallback.
use datazen_ui_api::Catalog;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TableMatch {
    /// Repeated mentions inside the same schema denote one location.
    OneSchema,
    /// Exactly one table entry, regardless of views.
    OneTable,
    /// Exactly one table and no view of the same name.
    OnlyRelation,
}

impl TableMatch {
    pub(crate) fn locate<'a>(self, catalog: &'a Catalog, name: &str) -> Option<(&'a str, &'a str)> {
        let mut found = None;
        for db in &catalog.databases {
            for schema in &db.schemas {
                if self == Self::OnlyRelation && schema.views.iter().any(|v| v == name) {
                    return None;
                }
                for _ in schema.tables.iter().filter(|t| t.as_str() == name) {
                    if found.is_some() {
                        return None;
                    }
                    found = Some((db.name.as_str(), schema.name.as_str()));
                    if self == Self::OneSchema {
                        break;
                    }
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::{Catalog, TableMatch::*};
    use datazen_ui_api::{DatabaseNode, SchemaNode};

    #[test]
    fn table_lookup_preserves_exact_names_and_distinct_ambiguity_rules() {
        let mut catalog = Catalog {
            databases: vec![DatabaseNode {
                name: "main".into(),
                schemas: vec![SchemaNode {
                    name: "public".into(),
                    tables: vec![" t ".into()],
                    views: vec![],
                }],
            }],
        };
        let expected = Some(("main", "public"));
        for scope in [OneSchema, OneTable, OnlyRelation] {
            assert_eq!(scope.locate(&catalog, " t "), expected);
            assert_eq!(scope.locate(&catalog, "t"), None);
        }
        catalog.databases[0].schemas.push(SchemaNode {
            name: "other".into(),
            tables: vec![],
            views: vec![" t ".into()],
        });
        assert_eq!(OnlyRelation.locate(&catalog, " t "), None);
        assert_eq!(OneTable.locate(&catalog, " t "), expected);
        catalog.databases[0].schemas[0].tables.push(" t ".into());
        assert_eq!(OneTable.locate(&catalog, " t "), None);
        assert_eq!(OneSchema.locate(&catalog, " t "), expected);
        catalog.databases[0].schemas[1].tables.push(" t ".into());
        assert_eq!(OneSchema.locate(&catalog, " t "), None);
    }
}
