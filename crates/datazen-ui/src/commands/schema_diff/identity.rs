use serde::{Deserialize, Serialize};

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SchemaDiffObjectKindVm {
        View => "view",
        Function => "function",
        Procedure => "procedure",
        Trigger => "trigger",
        Sequence => "sequence",
        Type => "type",
    }
    pub fn wire_str;
    pub fn from_wire_str;
}

impl serde::Serialize for SchemaDiffObjectKindVm {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.wire_str())
    }
}

impl<'de> serde::Deserialize<'de> for SchemaDiffObjectKindVm {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::from_wire_str(&value).ok_or_else(|| {
            serde::de::Error::custom(format!("unknown schema-diff object kind: {value}"))
        })
    }
}

pub const OBJECT_KINDS: [SchemaDiffObjectKindVm; 6] = [
    SchemaDiffObjectKindVm::View,
    SchemaDiffObjectKindVm::Type,
    SchemaDiffObjectKindVm::Sequence,
    SchemaDiffObjectKindVm::Function,
    SchemaDiffObjectKindVm::Procedure,
    SchemaDiffObjectKindVm::Trigger,
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaDiffObjectIdentityVm {
    pub kind: SchemaDiffObjectKindVm,
    pub schema: Option<String>,
    pub name: String,
    pub signature: Option<String>,
    pub target_schema: Option<String>,
    pub target_name: Option<String>,
}

pub fn schema_diff_object_identity_key(object: &SchemaDiffObjectIdentityVm) -> String {
    serde_json::to_string(&serde_json::json!([
        object.kind.wire_str(),
        object.schema.as_deref(),
        object.name.as_str(),
        object.signature.as_deref(),
        object.target_schema.as_deref(),
        object.target_name.as_deref(),
    ]))
    .unwrap_or_default()
}
