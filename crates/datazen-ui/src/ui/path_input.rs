//! Path picker input: a text field plus a ghost browse button.
//!
//! Owns the row layout, error border tinting, and the browse action wiring.
//! The edited value/state lives in the caller's [`rune::TextEdit`] and is
//! updated through `on_edit`, exactly as [`crate::ui::field::TextField`].
//!
//! A path input whose browse button cannot pick must not compile: `build` is
//! only available after [`PathInput::on_browse`] supplies the picker.
//!
//! ## Keys
//!
//! | part    | key             |
//! |---------|-----------------|
//! | wrapper | `{key}`         |
//! | input   | `{key}-input`   |
//! | browse  | `{key}-browse`  |

use crate::ui::button::KeyedButton;
use crate::ui::layout::Flexible;
use crate::ui::typography::styled_text;
use std::marker::PhantomData;
use std::rc::Rc;

use rune::{El, TextEdit};
use rune_kit::{ButtonVariant, State};

use crate::icons::ICON_FOLDER_OPEN;
use crate::ui::field::TextField;
use crate::ui::kit::kit;

/// Shared by the full PathInput and directory rows with an optional browse action.
pub(crate) fn path_field<'a>(
    key: impl Into<String>,
    edit: &'a TextEdit,
    height: f32,
    dark: bool,
    error: bool,
) -> TextField<'a> {
    let c = &kit(dark).c;
    let field = TextField::standard(key, edit)
        .height(height)
        .pad_x(12.0)
        .grow()
        .min_width(0.0);
    if error {
        field.fill(c.danger.bg).border(1.0, c.danger.border)
    } else {
        field
    }
}

/// Marker: the browse picker has not been provided yet.
pub struct NeedsBrowse;
/// Marker: the browse picker is set for state `S`.
pub struct HasBrowse<S: 'static>(PhantomData<S>);

type EditBind<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>;
type Browse<S> = Rc<dyn Fn(&mut S, &mut rune::Tx)>;

pub struct PathInput<'a, S: 'static, B> {
    key: String,
    edit: &'a TextEdit,
    height: f32,
    placeholder: Option<String>,
    disabled: bool,
    error: bool,
    label: Option<String>,
    on_edit: Option<EditBind<S>>,
    on_change: Option<Rc<dyn Fn(&mut S, &mut rune::Tx)>>,
    on_browse: Option<Browse<S>>,
    _marker: PhantomData<B>,
}

impl<'a> PathInput<'a, (), NeedsBrowse> {
    /// A path input over `edit`. Call [`PathInput::on_browse`] before `build`.
    pub fn new(key: impl Into<String>, edit: &'a TextEdit) -> Self {
        Self {
            key: key.into(),
            edit,
            height: 32.0,
            placeholder: None,
            disabled: false,
            error: false,
            label: None,
            on_edit: None,
            on_change: None,
            on_browse: None,
            _marker: PhantomData,
        }
    }
}

impl<'a, S: 'static, B> PathInput<'a, S, B> {
    crate::ui::setters! {
        pub height: f32;
        pub disabled: bool;
        pub error: bool;
        pub placeholder: impl Into<String> => Into::into => Some;
        /// Accessible name for the browse control (and input label) when no visible
        /// label names them.
        pub label: impl Into<String> => Into::into => Some;
    }

    /// Set the required browse picker. Without this, `build` is unavailable.
    pub fn on_browse<S2: 'static>(
        self,
        f: impl Fn(&mut S2) + 'static,
    ) -> PathInput<'a, S2, HasBrowse<S2>> {
        self.on_browse_tx(move |state, _| f(state))
    }

    pub fn on_browse_tx<S2: 'static>(
        self,
        f: impl Fn(&mut S2, &mut rune::Tx) + 'static,
    ) -> PathInput<'a, S2, HasBrowse<S2>> {
        PathInput {
            key: self.key,
            edit: self.edit,
            height: self.height,
            placeholder: self.placeholder,
            disabled: self.disabled,
            error: self.error,
            label: self.label,
            // on_browse establishes the state type; bind on_edit after this.
            on_edit: None,
            on_change: None,
            on_browse: Some(Rc::new(f)),
            _marker: PhantomData,
        }
    }
}

impl<'a, S: 'static> PathInput<'a, S, HasBrowse<S>> {
    crate::ui::callbacks! {
        /// Bind the edited text into app state for the browse state's type.
        on_edit<'b>(&'b mut S) -> &'b mut TextEdit;
        /// Run after a committed text edit, using the same change event as the
        /// shared text field so host settings can persist the selected path.
        on_change(&mut S, &mut rune::Tx);
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let c = &k.c;

        let mut field = path_field(
            format!("{}-input", self.key),
            self.edit,
            self.height,
            dark,
            self.error,
        );

        if let Some(ph) = &self.placeholder {
            field = field.placeholder(ph.clone());
        }
        if let Some(label) = &self.label {
            field = field.label(label.clone());
        }

        let field_el = if self.disabled {
            // Render as a non-interactive display so it is unfocusable.
            let display = if self.edit.text.is_empty() {
                self.placeholder.clone().unwrap_or_default()
            } else {
                self.edit.text.clone()
            };
            let text_color = if self.edit.text.is_empty() {
                c.text_faint
            } else {
                c.text_base
            };
            let mut e = rune::row()
                .key(format!("{}-input", self.key))
                .h(32.0)
                .w_full()
                .flex_width()
                .px(12.0)
                .radius(super::field::FIELD_RADIUS)
                .center_y()
                .fill(if self.error {
                    c.danger.bg
                } else {
                    c.surface_raised_base
                })
                .border(
                    1.0,
                    if self.error {
                        c.danger.border
                    } else {
                        c.border_base
                    },
                )
                .child(styled_text(display, rune::tok::type_::LABEL, text_color));
            if let Some(label) = &self.label {
                e = e.label(label.clone());
            }
            e.focusable(false).disabled(true)
        } else {
            if let Some(on_edit) = &self.on_edit {
                let on_edit = on_edit.clone();
                field = field.on_edit(move |s: &mut S| on_edit(s));
            }
            if let Some(on_change) = &self.on_change {
                let on_change = Rc::clone(on_change);
                field = field.on_change(move |s: &mut S, tx| on_change(s, tx));
            }
            field.build(dark)
        };

        let browse_label = self.label.clone().unwrap_or_else(|| "Browse".to_owned());
        let on_browse = self.on_browse.expect("browse handler set");

        let mut browse = crate::ui::button::regular("", ButtonVariant::Ghost)
            .icon(&ICON_FOLDER_OPEN)
            .help(browse_label);

        if self.disabled {
            browse = browse.state(State::Disabled).disabled(true);
        } else {
            let on_browse = on_browse.clone();
            browse = browse.on_press(move |s: &mut S, tx: &mut rune::Tx| {
                on_browse(s, tx);
            });
        }

        let mut browse_el = browse.build_keyed(&k, format!("{}-browse", self.key));
        browse_el = browse_el.w(36.0).h(36.0);
        if self.disabled {
            browse_el = browse_el.focusable(false).disabled(true);
        }

        crate::ui::layout::aligned_row(self.key, 4.0)
            .child(field_el)
            .child(browse_el)
    }
}
