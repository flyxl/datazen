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

/// A choice, rewritten to the option's value when the select carries a value per label.
type Choose = Box<dyn FnOnce(KitSelect, Option<Vec<(String, String)>>) -> KitSelect>;

/// A field that opens a listbox of options.
pub struct Select {
    inner: KitSelect,
    options: Vec<String>,
    values: Option<Vec<String>>,
    current: Option<String>,
    width: Option<f32>,
    height: Option<f32>,
    shrink: bool,
    disabled: bool,
    toggled: bool,
    choose: Option<Choose>,
}

/// Only one menu in a group can be open. A second press closes its trigger.
pub(crate) fn toggled_menu<T: Eq>(active: Option<T>, menu: T) -> Option<T> {
    (active.as_ref() != Some(&menu)).then_some(menu)
}

/// A settings section's exclusive select slot: the enum of which select is
/// open plus the `toggle_select`/`close_select` pair on the state that
/// carries `open_select: Option<that enum>`. Every section states which of
/// its selects is open the same way, so the pair is written once here.
macro_rules! select_slot {
    (
        $(#[$doc:meta])*
        $vis:vis enum $id:ident { $($variant:ident),+ $(,)? }
        on $state:ty;
    ) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        $vis enum $id { $($variant),+ }

        impl $state {
            /// The select's trigger press: open it (one at a time).
            pub fn toggle_select(&mut self, which: $id) {
                self.open_select = $crate::ui::select::toggled_menu(self.open_select, which);
            }

            /// The open listbox's dismissal (outside press / Escape).
            pub fn close_select(&mut self) {
                self.open_select = None;
            }
        }
    };
}
pub(crate) use select_slot;

/// Return opens a closed select whose trigger has focus, without moving the
/// highlight (the kit already opens it on Space and the arrows). `owns` is the
/// route guard — a stray Enter in another section must not move this state —
/// and `blocked` covers the no-op cases (a choice the host cannot offer right
/// now, or another listbox already open).
pub(crate) fn open_on_enter<S: 'static>(
    trigger: El,
    key: &'static str,
    owns: impl Fn(&S) -> bool + 'static,
    blocked: impl Fn(&S) -> bool + 'static,
    toggle: impl Fn(&mut S) + 'static,
) -> El {
    trigger.on_key(move |state: &mut S, event, tx| {
        if event.key != rune::Key::Enter
            || event.mods != rune::Mods::default()
            || tx.focused() != Some(key)
            || !owns(state)
            || blocked(state)
        {
            return false;
        }
        if !tx.key_repeat() {
            toggle(state);
        }
        true
    })
}

impl Select {
    /// `Select::new("engine", &["sqlite", "postgres"])`.
    pub fn new<S: AsRef<str>>(key: impl Into<String>, options: &[S]) -> Select {
        Self::from_options(
            key,
            options.iter().map(|v| v.as_ref().to_owned()).collect(),
            None,
        )
    }

    fn from_options(
        key: impl Into<String>,
        options: Vec<String>,
        values: Option<Vec<String>>,
    ) -> Self {
        Self {
            inner: KitSelect::new(key, &options).appearance(SelectAppearance::Field),
            options,
            values,
            current: None,
            width: None,
            height: None,
            shrink: false,
            disabled: false,
            toggled: false,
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
        Self::from_options(key, options, Some(values))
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
        Self::prefixed(key, default, choices, |values| {
            let index = values.iter().position(|v| selected == Some(v.as_str()));
            Some(index.map_or(0, |i| i + 1))
        })
    }

    /// An empty selector starts unselected. For repeated values the last real
    /// entry wins, as when the menu was built row by row.
    pub(crate) fn with_choices<V: Into<String>, L: Into<String>>(
        key: impl Into<String>,
        empty_label: &str,
        choices: impl IntoIterator<Item = (V, L)>,
        selected: Option<&str>,
    ) -> Self {
        Self::prefixed(key, ("", empty_label), choices, |values| {
            values
                .iter()
                .rposition(|v| selected == Some(v.as_str()))
                .map(|i| i + 1)
        })
    }

    // Only actual choices participate in lookup; index zero is the prefix.
    fn prefixed<V: Into<String>, L: Into<String>>(
        key: impl Into<String>,
        prefix: (&str, &str),
        choices: impl IntoIterator<Item = (V, L)>,
        selection: impl FnOnce(&[String]) -> Option<usize>,
    ) -> Self {
        let mut labels = vec![prefix.1.to_owned()];
        let mut values = vec![prefix.0.to_owned()];
        for (value, label) in choices {
            values.push(value.into());
            labels.push(label.into());
        }
        let current = selection(&values[1..]).and_then(|i| labels.get(i)).cloned();
        Self {
            current,
            ..Self::from_options(key, labels, Some(values))
        }
    }

    /// Keep one listbox open for a group of controlled selects. Read the current
    /// owner again on a toggle, since another control may have opened this frame.
    /// `owner` and `set_owner` accept closures as well as plain functions, so
    /// a section that reaches its open slot through a lens (an `Rc` accessor)
    /// shares the same wiring as one that owns the slot outright.
    pub(crate) fn exclusive<S: 'static, Id: Copy + Eq + 'static>(
        self,
        state: &S,
        id: Id,
        owner: impl Fn(&S) -> Option<Id> + Clone + 'static,
        set_owner: impl Fn(&mut S, Option<Id>) + Clone + 'static,
        choose: impl Fn(&mut S, &str) + Clone + 'static,
    ) -> Self {
        let open = !self.disabled && owner(state) == Some(id);
        let toggle_owner = owner.clone();
        let close_set = set_owner.clone();
        let choose_set = set_owner.clone();
        self.open(open)
            .on_toggle(move |s: &mut S| set_owner(s, toggled_menu(toggle_owner(s), id)))
            .on_close(move |s: &mut S| close_set(s, None))
            .on_choose(move |s: &mut S, value, _| {
                choose(s, value);
                choose_set(s, None);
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

    crate::ui::kit_methods! {
        /// Shown while nothing is chosen.
        pub placeholder: impl Into<String>;
        /// The accessible name ("Model"). The chosen option is the a11y value.
        pub label: impl Into<String>;
        pub(crate) placement: Placement;
        /// Whether the app's state has the listbox open.
        pub open: bool;
    }

    crate::ui::setters! {
        pub disabled: bool;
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

    /// The trigger's press: open or close the listbox.
    pub fn on_toggle<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Select {
        self.toggled = true;
        self.inner = self.inner.on_toggle(f);
        self
    }

    /// Presses outside and Escape close the listbox.
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Select {
        self.inner = self.inner.on_close(f);
        self
    }

    /// A choice, from the keyboard (Enter) or the pointer (a press on the row): both arrive
    /// here. `f(state, option, tx)`; closing the listbox is the app's call.
    pub fn on_choose<S: 'static>(
        mut self,
        f: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
    ) -> Select {
        self.choose = Some(Box::new(move |kit, values| {
            // Rune clones the handler for each option. Share the label lookup
            // so a long menu never copies all its strings for every row.
            let values = values.map(std::rc::Rc::new);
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
        let mut kit = self
            .inner
            .current(self.current.as_deref())
            .disabled(self.disabled);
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
        if let Some(choose) = self.choose {
            kit = choose(kit, values);
        }
        let start = layer.len();
        let trigger = kit.build(k, layer);
        // Keep pointer-open lists at the top with the first arrow revealing
        // focus. Rune's mount-only reveal node otherwise moves both the
        // viewport and the keyboard cursor before the first interaction.
        fn preserve_pointer_open(node: &mut El, has_selection: bool) {
            node.children
                .retain(|child| child.key.as_deref() != Some("reveal"));
            for child in &mut node.children {
                if !has_selection && child.key.as_deref() == Some("option0") {
                    *child = std::mem::replace(child, rune::el()).focus_selected(false);
                }
                preserve_pointer_open(child, has_selection);
            }
        }
        for popup in &mut layer[start..] {
            preserve_pointer_open(popup, self.current.is_some());
        }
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
    fn optional_choices_keep_the_blank_entry_separate_from_duplicate_wire_values() {
        let options = [("", "Named empty"), ("a", "First"), ("a", "Last")];
        let picker = |selected| Select::with_choices("mode", "None", options, selected);
        assert_eq!(picker(None).current, None);
        assert_eq!(picker(Some("")).current.as_deref(), Some("Named empty"));
        assert_eq!(picker(Some("a")).current.as_deref(), Some("Last"));
        assert_eq!(picker(Some("x")).current, None);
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
