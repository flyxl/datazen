//! Port of `packages/frontend/src/components/connection/ConnectionAdvancedSettings.tsx`.
//!
//! An accordion of advanced connection options: an "advanced" section (SSL mode,
//! read-only, colour tag and group) followed by a "tunnel" section (source,
//! saved/inline tunnel, save-as). Each section is a chevron toggle; the chevron
//! flips between `ICON_CHEVRON_RIGHT` (collapsed) and `ICON_CHEVRON_DOWN`
//! (expanded), exactly like React's `ChevronRight`/`ChevronDown`.
//!
//! ## Representable surface / boundary
//!
//! The React file depends on ports that are **separate tasks** and are not
//! ported here: `SshTunnelFields`, `HttpProxyTunnelFields`,
//! `WebSocketTunnelFields`, `SaveTunnelDialog`, `shared::{COLOR_KEYS, Label}`,
//! `openSettingsWindow` and `getDriverConnectionAdvanced`. They are modelled as
//! minimal view-model fields and callbacks:
//!
//! - the tunnel field body is represented by a zero-size, `a11y_hidden` marker
//!   `<key>-inline-fields-boundary` (the real field components will replace it);
//! - `openSettingsWindow('tunnels')` becomes `AdvancedAction::OpenSettings`;
//! - `setSaveDialogOpen(true)` becomes `AdvancedAction::SaveAs`;
//! - `getDriverConnectionAdvanced` is always `None` here, so the plain SSL-mode
//!   select is rendered whenever `vm.supports_ssl` (React's `else` branch);
//! - `COLOR_KEYS` and `Label` are local constants/kit tokens rather than imports.
//!
//! All state (which sections are expanded, which select is open, every field
//! value) lives in the owning `S` through [`AdvancedSettingsVm`]; every
//! interaction is funnelled through one [`on_action`](ConnectionAdvancedSettings::on_action)
//! callback so the caller's state stays the single source of truth.
//!
//! ## Key convention
//!
//! React `data-testid` values are kept verbatim with the default prefix
//! `new-conn` (override with [`key`](ConnectionAdvancedSettings::key)). Nested
//! kit selects derive `<key>-trigger` / `<key>-content` / `<key>-scrim` from the
//! field key, so the SSL select is `<prefix>-ssl-mode-field` and its trigger is
//! `<prefix>-ssl-mode-field-trigger`.
//!
//! | part                     | key                                  |
//! |--------------------------|--------------------------------------|
//! | root                     | `<prefix>`                           |
//! | advanced toggle/chevron  | `<prefix>-advanced-toggle[-chevron]` |
//! | advanced panel           | `<prefix>-advanced-panel`             |
//! | SSL block / select       | `<prefix>-ssl-mode` / `-ssl-mode-field` |
//! | read-only checkbox       | `<prefix>-read-only`                 |
//! | colour tag / group       | `<prefix>-color-tag` / `-group`      |
//! | tunnel toggle/chevron    | `<prefix>-tunnel-toggle[-chevron]`   |
//! | tunnel panel             | `<prefix>-tunnel-panel`              |
//! | tunnel-missing alert     | `<prefix>-tunnel-missing`            |
//! | tunnel source select     | `<prefix>-tunnel-source-field`       |
//! | tunnel empty / actions   | `<prefix>-tunnel-empty` / `-tunnel-create-entry` / `-tunnel-manage-entry` |
//! | saved tunnel summary     | `<prefix>-saved-tunnel-summary`      |
//! | unbind / save-as         | `<prefix>-tunnel-unbind` / `-tunnel-save-as` |
//! | error banners            | `<prefix>-tunnel-error-saved` / `-tunnel-error-inline` |
//!
//! No colour literal is authored here: chrome tones come from `kit(dark)`.
//! The seven colour-tag swatches parse the React hex **data** values with
//! `rune::color::hex`; they are option data, not style tokens.

use crate::ui::button::{self, KeyedButton};
use crate::ui::layout;
use crate::ui::typography::KitText;
use std::rc::Rc;

use rune::{col, el, icon, row, El};
use rune_kit::{ButtonVariant, Kit};

use crate::i18n::t;
use crate::icons::{ICON_CHEVRON_DOWN, ICON_CHEVRON_RIGHT};
use crate::ui::banner::{Banner, BannerElement, BannerVariant};
use crate::ui::bind_action as press;
use crate::ui::select::Select;
use crate::ui::toggle::Checkbox;

/// React `shared.tsx::COLOR_KEYS`: the tag value (a hex colour) and its i18n key.
pub const COLOR_TAGS: [(&str, &str); 7] = [
    ("#ef4444", "newConn.colorRed"),
    ("#f59e0b", "newConn.colorOrange"),
    ("#22c55e", "newConn.colorGreen"),
    ("#3b82f6", "newConn.colorBlue"),
    ("#8b5cf6", "newConn.colorPurple"),
    ("#ec4899", "newConn.colorPink"),
    ("#64748b", "newConn.colorGray"),
];

/// React `TunnelSource` union.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunnelSource {
    None,
    Saved,
    Inline,
}

impl TunnelSource {
    pub fn from_value(value: &str) -> Self {
        match value {
            "saved" => TunnelSource::Saved,
            "inline" => TunnelSource::Inline,
            _ => TunnelSource::None,
        }
    }

    fn value(self) -> &'static str {
        match self {
            TunnelSource::None => "none",
            TunnelSource::Saved => "saved",
            TunnelSource::Inline => "inline",
        }
    }
}

/// React `TunnelKind` union.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunnelKind {
    Ssh,
    HttpProxy,
    WebSocket,
}

impl TunnelKind {
    pub fn from_value(value: &str) -> Option<Self> {
        match value {
            "ssh" => Some(TunnelKind::Ssh),
            "httpProxy" => Some(TunnelKind::HttpProxy),
            "websocket" => Some(TunnelKind::WebSocket),
            _ => None,
        }
    }

    crate::ui::choice_labels! {
        fn value;
        /// React `tunnelBadge`: the short label on the tunnel toggle.
        pub fn badge;
        {
            Ssh => ("ssh", "SSH"),
            HttpProxy => ("httpProxy", "HTTP"),
            WebSocket => ("websocket", "WS"),
        }
    }
}

/// React `form.savedTunnels[i]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedTunnel {
    pub id: String,
    pub name: String,
    pub kind: String,
}

/// Which select currently owns the app's open state. React lets each `Select`
/// manage this internally; here it lives in `S` so tree/key probes can observe it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectKind {
    SslMode,
    Group,
    TunnelSource,
    SavedTunnel,
    TunnelKind,
}

/// Every interaction the widget can ask the host to apply to `S`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdvancedAction {
    ToggleAdvanced,
    ToggleTunnel,
    /// `None` closes whichever select is open.
    OpenSelect(Option<SelectKind>),
    /// The chosen option's stored value (not its label).
    SslMode(String),
    ReadOnly(bool),
    /// A colour-tag hex value.
    ColorTag(String),
    /// A group option's stored value.
    Group(String),
    TunnelSource(TunnelSource),
    TunnelKind(TunnelKind),
    /// `None` is React's `setTunnelId(value || null)` for the empty option.
    TunnelId(Option<String>),
    CreateEntry,
    /// React `openSettingsWindow('tunnels')`.
    OpenSettings,
    Unbind,
    /// React `setSaveDialogOpen(true)` (dialog is a separate task).
    SaveAs,
}

/// The view model. A caller stores this in its `S` and rebuilds it every frame;
/// the widget never owns state.
#[derive(Clone, Debug)]
pub struct AdvancedSettingsVm {
    pub show_advanced: bool,
    pub show_tunnel: bool,
    /// React `variant === 'window'`.
    pub is_window: bool,
    pub open: Option<SelectKind>,
    pub supports_ssl: bool,
    pub ssl_mode: String,
    /// `(value, label)` in listbox order.
    pub ssl_options: Vec<(String, String)>,
    pub driver_read_only: bool,
    pub read_only: bool,
    pub color_tag: String,
    /// `None` renders only the colour tag (React's non-grid branch).
    pub group_options: Option<Vec<(String, String)>>,
    pub group: String,
    pub tunnel_source: TunnelSource,
    pub tunnel_kind: TunnelKind,
    /// React `form.effectiveTunnelKind` (the badge source).
    pub effective_tunnel_kind: Option<TunnelKind>,
    pub saved_tunnels: Vec<SavedTunnel>,
    pub tunnel_id: Option<String>,
    pub saved_tunnel: Option<SavedTunnel>,
    pub tunnel_ref_missing: bool,
    pub tunnel_busy: bool,
    pub tunnel_error: String,
    pub tunnel_inline_valid: bool,
    pub supports_ssh: bool,
}

// test/initial-state convenience
impl Default for AdvancedSettingsVm {
    fn default() -> Self {
        AdvancedSettingsVm {
            show_advanced: false,
            show_tunnel: false,
            is_window: false,
            open: None,
            supports_ssl: true,
            ssl_mode: "prefer".to_owned(),
            // React `useConnectionForm.ts:705-712` labels are "Disable — …" etc.
            ssl_options: vec![
                (
                    "disable".to_owned(),
                    format!("Disable — {}", t("newConn.sslNone")),
                ),
                (
                    "prefer".to_owned(),
                    format!("Prefer — {}", t("newConn.sslPrefer")),
                ),
                (
                    "require".to_owned(),
                    format!("Require — {}", t("newConn.sslRequire")),
                ),
            ],
            driver_read_only: false,
            read_only: false,
            color_tag: COLOR_TAGS[0].0.to_owned(),
            group_options: None,
            group: String::new(),
            tunnel_source: TunnelSource::None,
            tunnel_kind: TunnelKind::HttpProxy,
            effective_tunnel_kind: None,
            saved_tunnels: Vec::new(),
            tunnel_id: None,
            saved_tunnel: None,
            tunnel_ref_missing: false,
            tunnel_busy: false,
            tunnel_error: String::new(),
            tunnel_inline_valid: true,
            supports_ssh: true,
        }
    }
}

type ActionFn<S> = Rc<dyn Fn(&mut S, AdvancedAction) + 'static>;

/// Builder for the ported component.
pub struct ConnectionAdvancedSettings<S: 'static> {
    key: String,
    vm: AdvancedSettingsVm,
    on_action: Option<ActionFn<S>>,
}

impl<S: 'static> ConnectionAdvancedSettings<S> {
    pub fn new(vm: AdvancedSettingsVm) -> Self {
        ConnectionAdvancedSettings {
            key: "new-conn".to_owned(),
            vm,
            on_action: None,
        }
    }

    crate::ui::setters! {
        /// Override the key prefix (defaults to the React test id prefix).
        pub key: impl Into<String> => Into::into;
    }

    pub fn on_action(mut self, f: impl Fn(&mut S, AdvancedAction) + 'static) -> Self {
        self.on_action = Some(Rc::new(f));
        self
    }

    /// Builds the whole accordion, pushing any open select listbox into `layer`.
    pub fn build(self, k: &Kit, layer: &mut Vec<El>) -> El {
        self.build_sections(k, layer, true)
    }

    pub(crate) fn build_advanced(self, k: &Kit, layer: &mut Vec<El>) -> El {
        self.build_sections(k, layer, false)
    }

    fn build_sections(self, k: &Kit, layer: &mut Vec<El>, include_tunnel: bool) -> El {
        let mut root = layout::stack(self.key.clone(), 8.0).child(self.toggle(
            k,
            "advanced",
            t("newConn.advanced"),
            self.vm.show_advanced,
            AdvancedAction::ToggleAdvanced,
        ));
        if self.vm.show_advanced {
            root = root.child(self.advanced(k, layer));
        }
        if !include_tunnel {
            return root;
        }
        let mut toggle = self.toggle(
            k,
            "tunnel",
            t("newConn.tunnel"),
            self.vm.show_tunnel,
            AdvancedAction::ToggleTunnel,
        );
        if let Some(kind) = self.vm.effective_tunnel_kind {
            toggle = toggle.child(self.badge(k, "tunnel-badge", kind.badge()));
        }
        root = root.child(toggle);
        if self.vm.show_tunnel {
            root = root.child(self.tunnel(k, layer));
        }
        root
    }

    fn toggle(
        &self,
        k: &Kit,
        section: &str,
        label: &str,
        open: bool,
        action: AdvancedAction,
    ) -> El {
        let key = format!("{}-{section}-toggle", self.key);
        let glyph = if open {
            &ICON_CHEVRON_DOWN
        } else {
            &ICON_CHEVRON_RIGHT
        };
        layout::aligned_row(&key, 8.0)
            .role("button")
            .focusable(true)
            .expanded(open)
            .fill(k.c.surface_base)
            .border(1.0, k.alpha(k.c.text_faint, 0.5))
            .radius(k.radius.md)
            .px(12.0)
            .py(10.0)
            .on_press(press(&self.on_action, action))
            .child(
                icon(glyph, 14.0)
                    .key(format!("{key}-chevron"))
                    .color(k.c.text_muted),
            )
            .child(
                k.muted_text(label, k.ty.text_small)
                    .key(format!("{key}-label")),
            )
    }

    fn panel(&self, k: &Kit, section: &str) -> El {
        let fill = if self.vm.is_window {
            k.c.surface_base
        } else {
            k.c.surface_weak
        };
        layout::stack(format!("{}-{section}-panel", self.key), 16.0)
            .fill(fill)
            .border(1.0, k.alpha(k.c.text_faint, 0.4))
            .radius(k.radius.md)
            .padding(16.0)
    }

    fn badge(&self, k: &Kit, key: &str, label: &str) -> El {
        k.accent_text(label, k.ty.text_xsmall_medium)
            .key(format!("{}-{key}", self.key))
            .fill(k.alpha(k.c.text_accent, 0.2))
            .radius(4.0)
            .px(6.0)
            .py(2.0)
    }

    fn picker(&self, k: &Kit, layer: &mut Vec<El>, kind: SelectKind) -> El {
        let vm = &self.vm;
        let p = &self.key;
        let (suffix, label) = match kind {
            SelectKind::SslMode => ("ssl-mode", t("newConn.sslMode")),
            SelectKind::Group => ("group", t("newConn.group")),
            SelectKind::TunnelSource => ("tunnel-source", t("newConn.tunnelSource")),
            SelectKind::SavedTunnel => ("saved-tunnel", t("newConn.savedTunnel")),
            SelectKind::TunnelKind => ("tunnel-kind", t("newConn.tunnelKind")),
        };
        let key = format!("{p}-{suffix}");
        let field = format!("{key}-field");
        let named = |rows: &[(String, String)], current: &str| {
            let selected = rows
                .iter()
                .find(|(value, _)| value == current)
                .map(|(_, label)| label.as_str());
            Select::from_pairs(&field, rows.iter().cloned()).current(selected)
        };
        let select = match kind {
            SelectKind::SslMode => named(&vm.ssl_options, &vm.ssl_mode),
            SelectKind::Group => named(vm.group_options.as_deref().unwrap_or_default(), &vm.group),
            SelectKind::SavedTunnel => {
                let choices = vm
                    .saved_tunnels
                    .iter()
                    .map(|tunnel| (&tunnel.id, format!("{} ({})", tunnel.name, tunnel.kind)));
                Select::from_pairs(&field, choices).current(vm.tunnel_id.as_deref())
            }
            SelectKind::TunnelSource => {
                // The kit has no disabled menu items. Hide the saved option until one exists.
                let mut options = vec![("none", t("newConn.tunnelNone"))];
                if !vm.saved_tunnels.is_empty() {
                    options.push(("saved", t("newConn.savedTunnel")));
                }
                options.push(("inline", t("newConn.savedTunnelNone")));
                choice(&field, options, vm.tunnel_source.value())
            }
            SelectKind::TunnelKind => {
                let mut options = Vec::new();
                if vm.supports_ssh {
                    options.push(("ssh", t("newConn.tunnelSsh")));
                }
                options.push(("httpProxy", t("newConn.tunnelHttpProxy")));
                options.push(("websocket", t("newConn.tunnelWebSocket")));
                choice(&field, options, vm.tunnel_kind.value())
            }
        };
        let select = super::shared::action_select(
            select.label(label),
            vm.open,
            kind,
            &self.on_action,
            AdvancedAction::OpenSelect,
            move |value| kind.action(value),
        );
        // The saved tunnel wrapper carries the key on its outer summary.
        let container = if kind == SelectKind::SavedTunnel {
            col()
        } else {
            col().key(key)
        };
        let label_suffix = if kind == SelectKind::SslMode {
            "ssl"
        } else {
            suffix
        };
        container
            .gap(6.0)
            .child(
                k.base_text(label, k.ty.text_small)
                    .key(format!("{p}-{label_suffix}-label")),
            )
            .child(select.build(k, layer))
    }

    fn advanced(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let vm = &self.vm;
        let p = &self.key;
        let mut panel = self.panel(k, "advanced");
        if vm.supports_ssl {
            panel = panel.child(self.picker(k, layer, SelectKind::SslMode));
        }
        // React's read-only checkbox: checked by the driver lock OR the user's
        // choice; a locked driver disables it and swaps the hint text.
        let hint = if vm.driver_read_only {
            t("newConn.driverReadOnlyLocked")
        } else {
            t("newConn.readOnlyHint")
        };
        panel = panel.child(
            Checkbox::new(
                format!("{p}-read-only"),
                vm.driver_read_only || vm.read_only,
            )
            .label(t("newConn.readOnly"))
            .description(hint)
            .disabled(vm.driver_read_only)
            .on_toggle(press(
                &self.on_action,
                AdvancedAction::ReadOnly(!vm.read_only),
            ))
            .build(k),
        );

        // Colour tag swatches (React maps over COLOR_KEYS).
        let mut swatches = row().gap(8.0).flex_wrap();
        for (i, (value, i18n_key)) in COLOR_TAGS.iter().enumerate() {
            let swatch_color = rune::color::hex(value).unwrap_or(k.c.text_muted);
            let selected = vm.color_tag == *value;
            let border = if selected {
                k.c.text_base
            } else {
                k.alpha(k.c.text_base, 0.0)
            };
            swatches = swatches.child(
                el().key(format!("{p}-color-{i}"))
                    .size(24.0, 24.0)
                    .shrink()
                    .radius(12.0)
                    .fill(swatch_color)
                    .border(2.0, border)
                    .label(t(i18n_key))
                    .on_press(press(
                        &self.on_action,
                        AdvancedAction::ColorTag((*value).to_owned()),
                    )),
            );
        }
        let colors = col()
            .key(format!("{p}-color-tag"))
            .gap(6.0)
            .child(
                k.base_text(t("newConn.colorTag"), k.ty.text_small)
                    .key(format!("{p}-color-tag-label")),
            )
            .child(swatches);

        if vm.group_options.is_some() {
            let group = self
                .picker(k, layer, SelectKind::Group)
                .grow(1.0)
                .min_w(160.0);
            // React uses a two-column grid at md and up; a wrapping row keeps both
            // blocks inside the minimum 960pt window.
            panel = panel.child(
                row()
                    .w_full()
                    .gap(16.0)
                    .flex_wrap()
                    .child(colors.grow(1.0).min_w(160.0))
                    .child(group),
            );
        } else {
            panel = panel.child(colors);
        }

        panel
    }
    fn tunnel(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let vm = &self.vm;
        let p = &self.key;
        let mut tpanel = self.panel(k, "tunnel");
        // Deliberately NOT an ErrorBanner: React uses an amber *warning* here
        // ("you picked a tunnel that no longer exists"). Routing it through the
        // error component would mislabel it. The second sentence only appears
        // when a saved tunnel is actually listed (React BUG-002).
        if vm.tunnel_ref_missing {
            let mut message = t("newConn.tunnelMissing").to_owned();
            if !vm.saved_tunnels.is_empty() {
                message.push(' ');
                message.push_str(t("newConn.tunnelMissingAlt"));
            }
            tpanel = tpanel.child(
                col()
                    .key(format!("{p}-tunnel-missing"))
                    .role("alert")
                    .gap(4.0)
                    .fill(k.alpha(k.c.warning.fg, 0.10))
                    .border(1.0, k.alpha(k.c.warning.fg, 0.30))
                    .radius(k.radius.sm)
                    .padding(10.0)
                    .child(
                        k.warning_text(message, k.ty.text_xsmall)
                            .key(format!("{p}-tunnel-missing-text"))
                            .wrap(),
                    ),
            );
        }

        tpanel = tpanel.child(self.picker(k, layer, SelectKind::TunnelSource));
        // Empty state: no saved tunnel and not yet configuring inline.
        if vm.tunnel_source != TunnelSource::Inline && vm.saved_tunnels.is_empty() {
            let create = button::small(t("newConn.tunnelCreateEntry"), ButtonVariant::Neutral)
                .on_press(press(&self.on_action, AdvancedAction::CreateEntry))
                .build_keyed(k, format!("{p}-tunnel-create-entry"));
            let manage = button::small(t("newConn.tunnelManage"), ButtonVariant::Ghost)
                .on_press(press(&self.on_action, AdvancedAction::OpenSettings))
                .build_keyed(k, format!("{p}-tunnel-manage-entry"));
            tpanel = tpanel.child(
                col()
                    .key(format!("{p}-tunnel-empty"))
                    .gap(8.0)
                    .border(1.0, k.alpha(k.c.text_faint, 0.5))
                    .radius(k.radius.sm)
                    .padding(12.0)
                    .child(
                        k.muted_text(t("newConn.tunnelEmptyHint"), k.ty.text_xsmall)
                            .key(format!("{p}-tunnel-empty-hint"))
                            .wrap(),
                    )
                    .child(row().gap(8.0).flex_wrap().child(create).child(manage)),
            );
        }

        match vm.tunnel_source {
            TunnelSource::None => tpanel,
            TunnelSource::Saved => tpanel.child(self.saved(k, layer)),
            TunnelSource::Inline => tpanel.child(self.inline(k, layer)),
        }
    }
    fn saved(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let p = &self.key;
        let vm = &self.vm;
        let mut saved = col()
            .key(format!("{p}-saved-tunnel"))
            .gap(12.0)
            .child(
                k.muted_text(t("newConn.tunnelSavedHint"), k.ty.text_xsmall)
                    .key(format!("{p}-saved-tunnel-hint"))
                    .wrap(),
            )
            .child(self.picker(k, layer, SelectKind::SavedTunnel));
        if let Some(st) = &vm.saved_tunnel {
            saved = saved.child(
                layout::control_group(format!("{p}-saved-tunnel-summary"), 8.0)
                    .flex_wrap()
                    .child(
                        k.base_text(st.name.clone(), k.ty.text_xsmall)
                            .key(format!("{p}-saved-tunnel-name")),
                    )
                    .child(self.badge(k, "saved-tunnel-kind", &st.kind)),
            );
        }
        // Unbinding would refill inline fields from the stored entity; when it is
        // gone there is nothing to refill, so the action is not offered (React
        // tunnel-form-BUG-002). "None (direct)" remains the reachable exit.
        if !vm.tunnel_ref_missing {
            saved = saved.child(
                button::small(t("newConn.tunnelUnbind"), ButtonVariant::Neutral)
                    .disabled(vm.tunnel_busy)
                    .on_press(press(&self.on_action, AdvancedAction::Unbind))
                    .build_keyed(k, format!("{p}-tunnel-unbind")),
            );
        }
        if let Some(banner) =
            Banner::new(format!("{p}-tunnel-error-saved"), vm.tunnel_error.clone())
                .variant(BannerVariant::Boxed)
                .build(k)
        {
            saved = saved.child(banner);
        }

        saved
    }
    fn inline(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let p = &self.key;
        let vm = &self.vm;
        let inline = col()
            .key(format!("{p}-inline-tunnel"))
            .gap(12.0)
            .child(self.picker(k, layer, SelectKind::TunnelKind))
            // Boundary marker for the not-yet-ported tunnel field components.
            .child(
                el().key(format!("{p}-inline-fields-boundary"))
                    .a11y_hidden(),
            );
        let save_as = button::small(t("newConn.tunnelSaveAs"), ButtonVariant::Neutral)
            .disabled(!vm.tunnel_inline_valid || vm.tunnel_busy)
            .on_press(press(&self.on_action, AdvancedAction::SaveAs))
            .build_keyed(k, format!("{p}-tunnel-save-as"));
        let mut actions = row().gap(8.0).flex_wrap().items_center().child(save_as);
        if let Some(banner) =
            Banner::new(format!("{p}-tunnel-error-inline"), vm.tunnel_error.clone())
                .variant(BannerVariant::Plain)
                .as_element(BannerElement::Span)
                .build(k)
        {
            actions = actions.child(banner);
        }

        inline.child(actions)
    }
}

fn choice(field: &str, options: Vec<(&str, &str)>, current: &str) -> Select {
    Select::from_pairs(field, options).current(Some(current))
}

impl SelectKind {
    fn action(self, value: &str) -> Option<AdvancedAction> {
        Some(match self {
            Self::SslMode => AdvancedAction::SslMode(value.to_owned()),
            Self::Group => AdvancedAction::Group(value.to_owned()),
            Self::TunnelSource => AdvancedAction::TunnelSource(TunnelSource::from_value(value)),
            Self::SavedTunnel => {
                AdvancedAction::TunnelId((!value.is_empty()).then(|| value.to_owned()))
            }
            Self::TunnelKind => AdvancedAction::TunnelKind(TunnelKind::from_value(value)?),
        })
    }
}
