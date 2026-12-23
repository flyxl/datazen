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

// The views that call this land in later migration tasks; `tests/components.rs` is the only
// caller today, so the lib target would otherwise warn about every item.
#![allow(dead_code)]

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

    /// Shown while nothing is chosen.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Select {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// The accessible name ("Model"). The chosen option is the a11y value.
    pub fn label(mut self, label: impl Into<String>) -> Select {
        self.label = Some(label.into());
        self
    }

    /// A fixed width; without it the field fills its parent.
    pub fn width(mut self, width: f32) -> Select {
        self.width = Some(width);
        self
    }

    /// The trigger height, for a platform mapping of the shared React field.
    pub fn height(mut self, height: f32) -> Select {
        self.height = Some(height);
        self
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

    /// Whether the app's state has the listbox open.
    pub fn open(mut self, open: bool) -> Select {
        self.open = open;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Select {
        self.disabled = disabled;
        self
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
                        .map(|(_, value)| value.clone())
                        .unwrap_or_else(|| label.to_owned()),
                    None => label.to_owned(),
                };
                f(state, &picked, tx);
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
        let values = match (&self.values, self.options.len()) {
            (Some(values), options) => {
                debug_assert_eq!(values.len(), options, "a select needs one value per option");
                let pairs: Vec<(String, String)> = self
                    .options
                    .iter()
                    .cloned()
                    .zip(values.iter().cloned())
                    .collect();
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
