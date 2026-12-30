//! Text fields: the component that owns a field's height, its centred line and
//! the chrome around it.
//!
//! `TextField` is the app's stable builder over `rune-kit::TextInput`: callers
//! keep their builder chains, and `build` delegates focus, hit-testing and the
//! single-line editor to the kit while applying the app's chrome overrides on
//! top. Rune lays a field's line out from the top of its content box, so a
//! fixed-height field centres its text by structure rather than a top offset;
//! the kit's outer row (`role("textbox")`, `h`, `center_y`) owns that, and
//! clicking anywhere in the box — including the vertical padding — routes focus
//! to the inner editor (probed in `tests::field_kit`).

use rune::tok::type_;
use rune::{text_input, Color, El, TextEdit, TextStyle};

use super::kit::kit;
use rune_kit::TextInput;

/// Choose the editor only at build time. Each event owns one callback,
/// even when a later ink override selects the direct Rune editor.
enum Editor {
    Kit(TextInput),
    Direct(El),
}

type Binding = Option<Box<dyn FnOnce(Editor) -> Editor>>;

/// A single-line text field.
///
/// ```ignore
/// TextField::new("connection-name-input", &state.connection_name)
///     .height(36.0)
///     .pad_x(12.0)
///     .radius(8.0)
///     .fill(theme.card)
///     .border(1.0, theme.card_border)
///     .on_edit(|state: &mut AppState| &mut state.connection_name)
///     .build(dark)
/// ```
///
/// The kit supplies the default shell (fill, border, focus ring, hover); any
/// chrome a caller sets (`fill`/`border`/`radius`/`pad_x`) is applied on top
/// of the built element so the caller's intent wins. Placeholder colour and
/// the default text colour are decided by the kit; `.ink(...)` opts into the
/// direct-build path so the requested text colour reaches the editor.
pub struct TextField<'a> {
    key: String,
    edit: &'a TextEdit,
    style: TextStyle,
    height: f32,
    width: Option<f32>,
    grow: bool,
    min_width: Option<f32>,
    shrink: bool,
    pad_x: f32,
    radius: Option<f32>,
    fill: Option<Color>,
    border: Option<(f32, Color)>,
    placeholder: Option<String>,
    ink: Option<Color>,
    secure: bool,
    label: Option<String>,
    /// A disabled field keeps its box and text but cannot take a caret. Used by
    /// forms that disable an input while an async action is in flight.
    disabled: bool,
    on_edit: Binding,
    on_submit: Binding,
    on_key: Binding,
    on_change: Binding,
}

impl<'a> TextField<'a> {
    /// A field over `edit`, 28 points tall, set in the label type, filling the parent.
    pub fn new(key: impl Into<String>, edit: &'a TextEdit) -> TextField<'a> {
        TextField {
            key: key.into(),
            edit,
            style: type_::LABEL,
            height: 28.0,
            width: None,
            grow: false,
            min_width: None,
            shrink: false,
            pad_x: 0.0,
            radius: None,
            fill: None,
            border: None,
            placeholder: None,
            ink: None,
            secure: false,
            label: None,
            disabled: false,
            on_edit: None,
            on_submit: None,
            on_key: None,
            on_change: None,
        }
    }

    /// The text's type; the height keeps its line in the middle of it.
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.style = style;
        self
    }

    crate::ui::setters! {
        /// The box's height in points (default 28).
        pub height: f32;
        /// Horizontal padding inside the box, for a field that draws its own border (default 0).
        pub pad_x: f32;
        /// Refuse input and focus (React's `disabled`): the box is neither a
        /// tab stop nor editable and dims. T070's workflow form disables the id
        /// field while editing a saved workflow. T023-S1's column-mapping rows
        /// also honour it; the kit renders the disabled state and takes no caret.
        pub disabled: bool;
        /// A fixed width in points; without it the field fills its parent.
        pub width: f32 => Some;
        /// Let the field shrink below its width instead of pushing its row wider.
        pub min_width: f32 => Some;
        pub radius: f32 => Some;
        pub fill: Color => Some;
        /// The typed text's colour, in place of the kit/theme default. Setting
        /// this opts into the direct-build path so the colour reaches the editor.
        pub ink: Color => Some;
    }

    /// Fill the parent's width (the default; spelled out where it matters).
    pub fn w_full(mut self) -> Self {
        self.width = None;
        self
    }

    /// Take the rest of the row, so a field among buttons shrinks with the window.
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }

    /// Allow the field to shrink when the row is tight.
    pub fn shrink(mut self) -> Self {
        self.shrink = true;
        self
    }

    pub fn border(mut self, width: f32, color: Color) -> Self {
        self.border = Some((width, color));
        self
    }

    crate::ui::setters! {
        /// Placeholder text shown until the field has a value. The colour is
        /// determined by the kit's theme tokens.
        pub placeholder: impl Into<String> => Into::into => Some;
        /// The accessible name, when no visible label names the field.
        pub label: impl Into<String> => Into::into => Some;
    }

    /// Protect the value like a password field.
    pub fn secure(mut self) -> Self {
        self.secure = true;
        self
    }

    pub fn on_edit<S: 'static>(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        self.on_edit = Some(Box::new(move |editor| match editor {
            Editor::Kit(input) => Editor::Kit(input.on_edit(f)),
            Editor::Direct(input) => Editor::Direct(input.on_edit(f)),
        }));
        self
    }

    pub fn on_submit<S: 'static>(mut self, f: impl Fn(&mut S, &mut rune::Tx) + 'static) -> Self {
        self.on_submit = Some(Box::new(move |editor| match editor {
            Editor::Kit(input) => Editor::Kit(input.on_submit(f)),
            Editor::Direct(input) => Editor::Direct(input.on_submit(f)),
        }));
        self
    }

    /// A key handler that runs while the field holds focus. Returning `true`
    /// consumes the key before Rune's focus traversal; this is how a field
    /// commits on `Tab` and moves focus itself. Rune routes keys typed into a
    /// focused text box through the input key (`on_input_key`), never the
    /// element key, so both build paths install this there.
    pub fn on_key<S: 'static>(
        mut self,
        f: impl Fn(&mut S, &rune::KeyEvent, &mut rune::Tx) -> bool + 'static,
    ) -> Self {
        self.on_key = Some(Box::new(move |editor| match editor {
            Editor::Kit(input) => Editor::Kit(input.on_key(f)),
            Editor::Direct(input) => Editor::Direct(input.on_input_key(f)),
        }));
        self
    }

    /// A change handler that runs after each committed edit into the bound
    /// `TextEdit` (the kit's `on_change`, installed on both build paths via
    /// the input change event). T070's workflow command-input fields coerce
    /// their typed text into the draft here.
    pub fn on_change<S: 'static>(mut self, f: impl Fn(&mut S, &mut rune::Tx) + 'static) -> Self {
        self.on_change = Some(Box::new(move |editor| match editor {
            Editor::Kit(input) => Editor::Kit(input.on_change(f)),
            Editor::Direct(input) => Editor::Direct(input.on_input_change(f)),
        }));
        self
    }

    pub fn build(self, dark: bool) -> El {
        // Rune focuses a text box only when it can reach the `TextEdit` it
        // edits (`can_focus` asks the input for its accessor), and that comes
        // from `on_edit`: a field without it never takes a caret.
        debug_assert!(
            self.on_edit.is_some() || self.disabled,
            "a text field without on_edit cannot take focus"
        );

        let mut editor = if let Some(ink) = self.ink {
            let mut input = text_input(self.edit, self.style)
                .key("input")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .disabled(self.disabled)
                .single_line()
                .color(ink);
            if let Some(text) = self.placeholder {
                let hint = if dark { Color::WHITE } else { Color::BLACK };
                input = input.placeholder(text, hint.alpha(0.45));
            }
            if self.secure {
                input = input.secure();
            }
            if let Some(label) = self.label {
                input = input.label(label);
            }
            Editor::Direct(input)
        } else {
            let mut input = TextInput::new(self.edit)
                .text_style(self.style)
                .height(self.height)
                .width(self.width)
                .disabled(self.disabled);
            // A search row with its own surface should not get a second shell.
            if self.border.is_none() && self.fill.as_ref().map_or(true, |c| c.a == 0.0) {
                input = input.plain();
            }
            if let Some(text) = self.placeholder {
                input = input.placeholder(text);
            }
            if self.secure {
                input = input.secure();
            }
            if let Some(label) = self.label {
                input = input.label(label);
            }
            Editor::Kit(input)
        };

        // Only the change observer is installed on disabled fields.
        if !self.disabled {
            for bind in [self.on_edit, self.on_submit, self.on_key]
                .into_iter()
                .flatten()
            {
                editor = bind(editor);
            }
        }
        if let Some(bind) = self.on_change {
            editor = bind(editor);
        }

        let mut e = match editor {
            Editor::Kit(input) => input.build(kit(dark)).key(self.key),
            Editor::Direct(input) => {
                let mut row = rune::row()
                    .key(self.key)
                    .h(self.height)
                    .center_y()
                    .child(input);
                if self.disabled {
                    row = row.layer_opacity(0.5);
                }
                match self.width {
                    Some(width) => row.w(width),
                    None => row.w_full(),
                }
            }
        };
        if self.disabled {
            e = e.disabled(true);
        }

        // Kit gives a default shell; callers' explicit chrome wins. For a
        // plain/embedded field there is no shell to fight, so only the
        // properties the caller actually set are applied.
        if let Some(fill) = self.fill {
            e = e.fill(fill);
        }
        if let Some((width, color)) = self.border {
            e = e.border(width, color);
        }
        if let Some(radius) = self.radius {
            e = e.radius(radius);
        }
        if self.pad_x > 0.0 {
            e = e.px(self.pad_x);
        }
        if self.grow {
            e = e.grow(1.0).min_w(0.0);
        }
        if let Some(min) = self.min_width {
            e = e.min_w(min);
        }
        if self.shrink {
            e = e.shrink();
        }
        e
    }
}

impl super::kit::KitBorder for TextField<'_> {
    fn outlined(self, kit: &rune_kit::Kit, radius: f32) -> Self {
        self.radius(radius).border(1.0, kit.c.border_base)
    }

    fn framed(self, kit: &rune_kit::Kit, radius: f32, fill: Color) -> Self {
        self.outlined(kit, radius).fill(fill)
    }
}
