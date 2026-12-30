//! The DataZen select: a kit `Select` in its field appearance, with the app's own `key`,
//! options and `open` state.
//!
//! Everything visual and behavioural lives in `rune-kit`'s `Select` (the trigger, the anchored
//! listbox, the keyboard model: Down/Up open it and move the highlight, Enter chooses, Escape
//! closes). This wrapper only builds the kit component and names the state the app owns, so a
//! view never re-implements choosing: `on_choose` receives the kit's choice, and whether the
//! listbox closes afterwards is the app's decision in that handler.
//!
//! Give the select `on_close`: it is what mounts the kit's dismissal layer around the
//! listbox, and the keyboard only walks into the rows once that layer is up. A select with
//! `on_toggle` but no `on_close` is mouse-only, which no DataZen view wants.

use rune::{El, Tx};
use rune_kit::{Kit, Placement, Select as KitSelect, SelectAppearance};

/// The same empty-options feedback as the React Select. The caller mounts its
/// existing field as the trigger and supplies the dismissal handler.
pub(crate) fn empty_choices(key: &str, label: &str, open: bool) -> rune_kit::Menu {
    let trigger = format!("{key}-trigger");
    let width = rune::memo::layout_with(&trigger, |rect| rect[2]).unwrap_or(200.0);
    rune_kit::Menu::new(format!("{key}-choices"))
        .label(label)
        .open(open)
        .placement(Placement::BottomStart)
        .min_width(width)
        .gutter(2.0)
        .item(
            rune_kit::MenuItem::new(crate::i18n::t("select.noMatches"))
                .key(format!("{key}-empty"))
                .disabled(true),
        )
}

/// What the app's handlers configure on the kit select. `build` consumes the wrapper, so the
/// handlers are folded in last, once the static configuration is in place.
type Bind = Box<dyn FnOnce(KitSelect) -> KitSelect>;

/// A choice, rewritten to the option's value when the select carries a value per label.
type Choose = Box<dyn FnOnce(KitSelect, Option<Vec<(String, String)>>) -> KitSelect>;

/// A field that opens a listbox of options.
pub struct Select {
    key: String,
    options: Vec<String>,
    values: Option<Vec<String>>,
    current: Option<String>,
    placeholder: Option<String>,
    label: Option<String>,
    width: Option<f32>,
    height: Option<f32>,
    shrink: bool,
    placement: Option<Placement>,
    open: bool,
    disabled: bool,
    toggled: bool,
    binds: Vec<Bind>,
    choose: Option<Choose>,
}

/// Only one menu in a group can be open. A second press closes its trigger.
pub(crate) fn toggled_menu<T: Eq>(active: Option<T>, menu: T) -> Option<T> {
    (active.as_ref() != Some(&menu)).then_some(menu)
}

impl Select {
    /// `Select::new("engine", &["sqlite", "postgres"])`.
    pub fn new<S: AsRef<str>>(key: impl Into<String>, options: &[S]) -> Select {
        Select {
            key: key.into(),
            options: options.iter().map(|o| o.as_ref().to_owned()).collect(),
            values: None,
            current: None,
            placeholder: None,
            label: None,
            width: None,
            height: None,
            shrink: false,
            placement: None,
            open: false,
            disabled: false,
            toggled: false,
            binds: Vec::new(),
            choose: None,
        }
    }

    /// Build the visible options and their wire values together, in display order.
    pub(crate) fn from_pairs<V: Into<String>, L: Into<String>>(
        key: impl Into<String>,
        choices: impl IntoIterator<Item = (V, L)>,
    ) -> Self {
        let (values, options) = choices
            .into_iter()
            .map(|(value, label)| (value.into(), label.into()))
            .unzip();
        Self {
            values: Some(values),
            options,
            ..Self::new::<&str>(key, &[])
        }
    }

    /// Show the first matching label, keeping an unrecognized saved value visible.
    pub(crate) fn selected(self, value: &str) -> Self {
        self.selected_or(value, Some(value))
    }

    /// Select the first matching wire value. Missing values use the given
    /// caption, or leave the trigger empty so the placeholder is visible.
    pub(crate) fn selected_or(mut self, value: &str, fallback: Option<&str>) -> Self {
        self.current = self
            .values
            .as_ref()
            .and_then(|values| values.iter().position(|v| v == value))
            .and_then(|i| self.options.get(i))
            .cloned()
            .or_else(|| fallback.map(str::to_owned));
        self
    }

    /// A named default is always the first menu item. Only data entries
    /// participate in matching, even when an ID equals the default's ID.
    pub(crate) fn with_default_choice<V: Into<String>, L: Into<String>>(
        key: impl Into<String>,
        default: (&str, &str),
        choices: impl IntoIterator<Item = (V, L)>,
        selected: Option<&str>,
    ) -> Self {
        let mut field = Self::from_pairs(key, choices);
        field = match selected {
            Some(value) => field.selected_or(value, Some(default.1)),
            None => field.current(Some(default.1)),
        };
        field.options.insert(0, default.1.to_owned());
        if let Some(values) = &mut field.values {
            values.insert(0, default.0.to_owned());
        }
        field
    }

    /// Start with a choice for "no selection", then add the available values and
    /// their labels together. Only a real choice can match the selected value.
    pub(crate) fn with_choices<V: Into<String>, L: Into<String>>(
        key: impl Into<String>,
        empty_label: &str,
        choices: impl IntoIterator<Item = (V, L)>,
        selected: Option<&str>,
    ) -> Self {
        let mut field = Self::new(key, &[empty_label]);
        let mut values = vec![String::new()];
        for (value, label) in choices {
            let value = value.into();
            let label = label.into();
            if selected == Some(value.as_str()) {
                field.current = Some(label.clone());
            }
            values.push(value);
            field.options.push(label);
        }
        field.values = Some(values);
        field
    }

    /// Keep one listbox open for a group of controlled selects. Read the current
    /// owner again on a toggle, since another control may have opened this frame.
    pub(crate) fn exclusive<S: 'static, Id: Copy + Eq + 'static>(
        self,
        state: &S,
        id: Id,
        owner: fn(&S) -> Option<Id>,
        set_owner: fn(&mut S, Option<Id>),
        choose: impl Fn(&mut S, &str) + Clone + 'static,
    ) -> Self {
        let open = !self.disabled && owner(state) == Some(id);
        self.open(open)
            .on_toggle(move |s: &mut S| set_owner(s, toggled_menu(owner(s), id)))
            .on_close(move |s: &mut S| set_owner(s, None))
            .on_choose(move |s: &mut S, value, _| {
                choose(s, value);
                set_owner(s, None);
            })
    }

    /// The value behind each label, in the same order as the options: a listbox shows the
    /// label but `on_choose` hands back the value (`{value: "558:presto", label: "presto"}`).
    /// Labels must be unique, since the kit answers with the label.
    pub fn values<S: AsRef<str>>(mut self, values: &[S]) -> Select {
        self.values = Some(values.iter().map(|v| v.as_ref().to_owned()).collect());
        self
    }

    /// The chosen option, or `None` for the placeholder.
    pub fn current(mut self, current: Option<&str>) -> Select {
        self.current = current.map(str::to_owned);
        self
    }

    crate::ui::setters! {
        /// Shown while nothing is chosen.
        pub placeholder: impl Into<String> => Into::into => Some;
        /// The accessible name ("Model"). The chosen option is the a11y value.
        pub label: impl Into<String> => Into::into => Some;
        /// A fixed width; without it the field fills its parent.
        pub width: f32 => Some;
        /// The trigger height, for a platform mapping of the shared React field.
        pub height: f32 => Some;
    }

    /// Allow a full-width field to shrink beside a label in a horizontal row.
    pub fn shrink(mut self) -> Select {
        self.shrink = true;
        self
    }

    pub(crate) fn placement(mut self, placement: Placement) -> Select {
        self.placement = Some(placement);
        self
    }

    crate::ui::setters! {
        /// Whether the app's state has the listbox open.
        pub open: bool;
        pub disabled: bool;
    }

    /// The trigger's press: open or close the listbox.
    pub fn on_toggle<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Select {
        self.toggled = true;
        self.binds.push(Box::new(move |s| s.on_toggle(f)));
        self
    }

    /// Presses outside and Escape close the listbox.
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Select {
        self.binds.push(Box::new(move |s| s.on_close(f)));
        self
    }

    /// A choice, from the keyboard (Enter) or the pointer (a press on the row): both arrive
    /// here. `f(state, option, tx)`; closing the listbox is the app's call.
    pub fn on_choose<S: 'static>(
        mut self,
        f: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
    ) -> Select {
        self.choose = Some(Box::new(move |kit, values| {
            kit.on_choose(move |state: &mut S, label: &str, tx: &mut Tx| {
                let picked = match &values {
                    Some(values) => values
                        .iter()
                        .find(|(shown, _)| shown == label)
                        .map_or(label, |(_, value)| value.as_str()),
                    None => label,
                };
                f(state, picked, tx);
            })
        }));
        self
    }

    /// Builds the trigger, pushing the listbox into `layer` while `open`.
    pub fn build(self, k: &Kit, layer: &mut Vec<El>) -> El {
        // An enabled field with no toggle is a dead control: focusable, pressable, and inert.
        // A disabled one never opens, so it needs none.
        debug_assert!(
            self.disabled || self.toggled,
            "an enabled select without on_toggle cannot open"
        );
        let mut kit = KitSelect::new(&self.key, &self.options)
            .appearance(SelectAppearance::Field)
            .open(self.open)
            .disabled(self.disabled);
        if let Some(placement) = self.placement {
            kit = kit.placement(placement);
        }
        if let Some(current) = self.current.as_deref() {
            kit = kit.current(Some(current));
        }
        if let Some(placeholder) = self.placeholder.as_deref() {
            kit = kit.placeholder(placeholder);
        }
        if let Some(label) = self.label.as_deref() {
            kit = kit.label(label);
        }
        let values = match (self.values, self.options.len()) {
            (Some(values), options) => {
                debug_assert_eq!(values.len(), options, "a select needs one value per option");
                let pairs: Vec<(String, String)> = self.options.into_iter().zip(values).collect();
                debug_assert_eq!(
                    pairs.len(),
                    pairs
                        .iter()
                        .map(|(shown, _)| shown)
                        .collect::<std::collections::BTreeSet<_>>()
                        .len(),
                    "a select with values needs unique labels: the kit answers with the label"
                );
                Some(pairs)
            }
            (None, _) => None,
        };
        let mut kit = self.binds.into_iter().fold(kit, |kit, bind| bind(kit));
        if let Some(choose) = self.choose {
            kit = choose(kit, values);
        }
        let trigger = kit.build(k, layer);
        // The kit field is 280 points wide by default; DataZen fields fill their parent unless
        // a width is asked for (`El::w`/`w_full` are last-write-wins).
        let trigger = match self.width {
            Some(width) => trigger.w(width),
            None if self.shrink => trigger.w_full().shrink(),
            None => trigger.w_full(),
        };
        match self.height {
            Some(height) => trigger.h(height),
            None => trigger,
        }
    }
}

#[cfg(test)]
mod paired_choices {
    use super::*;

    #[test]
    fn saved_values_keep_the_first_matching_label_and_unknown_values_stay_visible() {
        let field = Select::from_pairs("mode", [("one", "一"), ("two", "二"), ("one", "其他")])
            .selected("one");
        assert_eq!(field.options, ["一", "二", "其他"]);
        assert_eq!(field.values.as_ref().unwrap(), &["one", "two", "one"]);
        assert_eq!(field.current.as_deref(), Some("一"));
        assert_eq!(field.selected("new").current.as_deref(), Some("new"));
        let empty = Select::from_pairs("empty", Vec::<(String, String)>::new());
        assert_eq!(empty.current, None);
        assert_eq!(empty.selected("old").current.as_deref(), Some("old"));
    }

    #[test]
    fn missing_choices_keep_the_requested_fallback_and_default_order() {
        let choices = [("first", "First"), ("first", "Duplicate"), ("*", "Real")];
        let field = Select::from_pairs("mode", choices);
        assert_eq!(field.selected_or("old", None).current, None);
        let picker = |current| Select::with_default_choice("mode", ("*", "All"), choices, current);
        let empty = picker(None);
        assert_eq!(empty.current.as_deref(), Some("All"));
        assert_eq!(empty.options, ["All", "First", "Duplicate", "Real"]);
        assert_eq!(empty.values.unwrap(), ["*", "first", "first", "*"]);
        assert_eq!(picker(Some("old")).current.as_deref(), Some("All"));
        assert_eq!(picker(Some("first")).current.as_deref(), Some("First"));
        assert_eq!(picker(Some("*")).current.as_deref(), Some("Real"));
    }
}
