
use crate::ui::prelude::*;
use rune::TextCase;
use serde_json::Value;
use std::rc::Rc;

use crate::ui::toggle::Checkbox;

const GROUP_LABEL_TRACKING: f32 = 0.275;
const GROUP_MARGIN_BOTTOM: f32 = 12.0;
const GROUP_LABEL_GAP: f32 = 6.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivilegeGroup {
    pub label: String,
    pub privileges: Vec<String>,
}

impl PrivilegeGroup {
    pub fn new(
        label: impl Into<String>,
        privileges: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            label: label.into(),
            privileges: privileges.into_iter().map(Into::into).collect(),
        }
    }

    pub fn key(&self) -> &str {
        if self.label.is_empty() {
            "default"
        } else {
            &self.label
        }
    }
}

pub fn privilege_groups(input_schema: &Value) -> Vec<PrivilegeGroup> {
    let Some(raw) = input_schema
        .get("x-datazen")
        .and_then(Value::as_object)
        .and_then(|ext| ext.get("privilegeGroups"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut groups = Vec::new();
    for item in raw {
        let Some(record) = item.as_object() else {
            continue;
        };
        let privileges: Vec<String> = record
            .get("privileges")
            .and_then(Value::as_array)
            .map(|array| {
                array
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        if privileges.is_empty() {
            continue;
        }
        groups.push(PrivilegeGroup {
            label: record
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            privileges,
        });
    }
    groups
}

pub fn visible_privilege_groups<'a>(groups: &'a [PrivilegeGroup]) -> Vec<&'a PrivilegeGroup> {
    groups
        .iter()
        .filter(|group| !group.privileges.is_empty())
        .collect()
}

pub fn all_privileges(groups: &[PrivilegeGroup]) -> Vec<&str> {
    visible_privilege_groups(groups)
        .into_iter()
        .flat_map(|group| group.privileges.iter().map(String::as_str))
        .collect()
}

pub type IsPrivilegeSelectedFn<S> = fn(&S, &str) -> bool;

pub type TogglePrivilegeFn<S> = fn(&mut S, String);

pub struct PrivilegeSelector<S: 'static> {
    key: String,
    groups: Vec<PrivilegeGroup>,
    is_selected: Option<IsPrivilegeSelectedFn<S>>,
    selected_snapshot: Option<Vec<String>>,
    on_toggle: Rc<dyn Fn(&mut S, String)>,
    columns: usize,
    grid_gap: f32,
    item_font_size: f32,
    item_gap: f32,
}

impl<S: 'static> PrivilegeSelector<S> {
    pub fn new(
        groups: Vec<PrivilegeGroup>,
        is_selected: IsPrivilegeSelectedFn<S>,
        on_toggle: TogglePrivilegeFn<S>,
    ) -> Self {
        Self {
            key: "privilege-selector".to_string(),
            groups,
            is_selected: Some(is_selected),
            selected_snapshot: None,
            on_toggle: Rc::new(on_toggle),
            columns: 2,
            grid_gap: 8.0,
            item_font_size: 14.0,
            item_gap: 8.0,
        }
    }

    pub fn with_callbacks(
        groups: Vec<PrivilegeGroup>,
        selected: Vec<String>,
        on_toggle: Rc<dyn Fn(&mut S, String)>,
    ) -> Self {
        Self {
            key: "privilege-selector".to_string(),
            groups,
            is_selected: None,
            selected_snapshot: Some(selected),
            on_toggle,
            columns: 2,
            grid_gap: 8.0,
            item_font_size: 14.0,
            item_gap: 8.0,
        }
    }

    crate::ui::setters! {
        pub key: impl Into<String> => Into::into;
        pub columns: usize;
        pub grid_gap: f32;
        pub item_font_size: f32;
        pub item_gap: f32;
    }

    pub fn build(self, s: &S, dark: bool) -> El {
        self.build_with_state(Some(s), dark)
    }

    pub fn build_unbound(self, dark: bool) -> El {
        self.build_with_state(None, dark)
    }

    fn build_with_state(self, state: Option<&S>, dark: bool) -> El {
        let k = kit(dark);
        let mut root = layout::full_column(self.key.clone());
        for group in visible_privilege_groups(&self.groups) {
            root = root.child(self.group_el(state, group, &k));
        }
        root
    }

    fn group_el(&self, state: Option<&S>, group: &PrivilegeGroup, k: &Kit) -> El {
        let gkey = format!("{}-group-{}", self.key, group.key());
        let mut section = layout::full_column(gkey.clone()).gap(GROUP_LABEL_GAP);
        if !group.label.is_empty() {
            section = section.mb(GROUP_MARGIN_BOTTOM).child(
                text(group.label.clone())
                    .key(format!("{gkey}-label"))
                    .font(k.ty.small_medium.tracking(GROUP_LABEL_TRACKING))
                    .color(k.c.text_muted)
                    .text_case(TextCase::Uppercase),
            );
        }
        section.child(self.grid_el(state, group, &gkey, k))
    }

    fn grid_el(&self, state: Option<&S>, group: &PrivilegeGroup, gkey: &str, k: &Kit) -> El {
        let mut grid = layout::full_row(format!("{gkey}-grid"))
            .equal_columns(self.columns)
            .gap(self.grid_gap);
        for privilege in &group.privileges {
            grid = grid.child(self.item_el(state, group, privilege, k));
        }
        grid
    }

    fn item_el(&self, state: Option<&S>, group: &PrivilegeGroup, privilege: &str, k: &Kit) -> El {
        let base = format!("{}-group-{}-item-{}", self.key, group.key(), privilege);
        let checked = state
            .and_then(|state| {
                self.is_selected
                    .map(|is_selected| is_selected(state, privilege))
            })
            .or_else(|| {
                self.selected_snapshot
                    .as_ref()
                    .map(|selected| selected.iter().any(|item| item == privilege))
            })
            .unwrap_or(false);
        let checkbox_toggle = Rc::clone(&self.on_toggle);

        let name = privilege.to_string();
        let name_key = format!("{base}-name");
        let mut checkbox =
            Checkbox::new(format!("{base}-checkbox"), checked).labelled_by(name_key.clone());
        checkbox = checkbox.on_toggle(move |state: &mut S| checkbox_toggle(state, name.clone()));

        let name_toggle = Rc::clone(&self.on_toggle);
        let toggle_name = privilege.to_string();
        layout::aligned_row(base.clone(), self.item_gap)
            .child(checkbox.build(k))
            .child(
                text(privilege.to_string())
                    .key(name_key)
                    .font(TextStyle::new(self.item_font_size, 400.0))
                    .color(k.c.text_base)
                    .on_press(move |state: &mut S| name_toggle(state, toggle_name.clone())),
            )
    }
}
