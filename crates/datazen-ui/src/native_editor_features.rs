use crate::query_tool::QueryToolScope;
use datazen_ui_api::BuiltinLanguage;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PasteInMode {
    #[default]
    AutoType,
    AllStrings,
}

#[derive(Clone, Copy)]
pub struct PasteInLabels {
    pub menu: &'static str,
    pub auto_type: &'static str,
    pub all_strings: &'static str,
    pub setting: &'static str,
    pub setting_hint: &'static str,
    pub unavailable: &'static str,
    pub conflict: &'static str,
    pub enable: &'static str,
    pub disable: &'static str,
    pub edit_failed: &'static str,
}

pub struct PasteInInput<'a> {
    pub scope: &'a QueryToolScope,
    pub document: &'a str,
    pub selection: Range<usize>,
    pub clipboard: &'a str,
    pub mode: PasteInMode,
}

#[derive(Debug, Eq, PartialEq)]
pub struct PasteInEdit {
    pub range: Range<usize>,
    pub insertion: String,
    pub caret: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PasteInFailure {
    Unsupported,
    Invalid,
    Limit,
    Empty,
}

pub trait NativeEditorFeatures {
    fn paste_in_labels(&self, language: BuiltinLanguage) -> PasteInLabels;
    fn supports_paste_in(&self, scope: &QueryToolScope) -> bool;
    fn plan_paste_in(&self, input: PasteInInput<'_>) -> Result<PasteInEdit, PasteInFailure>;
}
