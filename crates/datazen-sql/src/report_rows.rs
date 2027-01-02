#[derive(Clone, Debug, PartialEq)]
pub enum ReportNumber {
    Integer(i64),
    Real(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReportRow {
    pub label: String,
    pub value: ReportNumber,
}
