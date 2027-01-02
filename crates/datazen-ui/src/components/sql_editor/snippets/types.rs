
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlSnippetItem {
    pub id: String,
    pub prefix: String,
    pub description_key: String,
    pub template: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_item_round_trips_the_react_field_names() {
        let item = SqlSnippetItem {
            id: "select-all".to_owned(),
            prefix: "sel*".to_owned(),
            description_key: "query.editor.snippet.selectAll".to_owned(),
            template: "SELECT *\nFROM ${1:table_name};${2}".to_owned(),
        };
        let wire = serde_json::to_value(&item).expect("serializes");
        assert_eq!(
            wire,
            serde_json::json!({
                "id": "select-all",
                "prefix": "sel*",
                "descriptionKey": "query.editor.snippet.selectAll",
                "template": "SELECT *\nFROM ${1:table_name};${2}",
            })
        );
        let back: SqlSnippetItem = serde_json::from_value(wire).expect("decodes");
        assert_eq!(back, item);
    }

    #[test]
    fn the_wire_shape_is_the_import_export_contract() {
        let full = serde_json::json!({
            "id": "x", "prefix": "p", "descriptionKey": "k", "template": "t"
        });
        assert!(serde_json::from_value::<SqlSnippetItem>(full).is_ok());
        for missing in ["id", "prefix", "descriptionKey", "template"] {
            let mut holed = serde_json::json!({
                "id": "x", "prefix": "p", "descriptionKey": "k", "template": "t"
            });
            holed.as_object_mut().unwrap().remove(missing);
            assert!(
                serde_json::from_value::<SqlSnippetItem>(holed).is_err(),
                "a payload without `{missing}` must not decode"
            );
        }
    }
}
