
#[derive(Clone, Debug, Default)]
pub struct Column {
    pub id: String,
    pub name: String,
    pub ty: Option<String>,
}

impl Column {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Column {
        Column {
            id: id.into(),
            name: name.into(),
            ty: None,
        }
    }

    pub fn ty(mut self, ty: impl Into<String>) -> Column {
        self.ty = Some(ty.into());
        self
    }
}
