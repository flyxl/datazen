//! Presentation-only mode on one successfully selected Redis String detail.
//! Never ask for a second read or derive bytes from a display/edit string.
use super::{control, AppState, KvDetail, KvWorkbench};
use crate::ui::binary_viewer::BinaryViewer;
use rune::{col, row, text, tok, El};

#[derive(Default)]
pub(super) struct State {
    owner: u64,
    hex: bool,
}

impl State {
    pub(super) fn new(owner: u64) -> Self {
        Self { owner, hex: false }
    }
}

#[derive(Clone)]
struct Route {
    connection: String,
    generation: u32,
    owner: u64,
}

impl Route {
    fn set(&self, vm: &mut KvWorkbench, hex: bool) {
        if vm.connection_id == self.connection
            && vm.session_generation == self.generation
            && vm.string_view.owner == self.owner
            && self.owner != 0
            && !vm.overview_visible
            && !vm.slowlog_visible
            && !vm.tools.open
            && vm.detail_request.is_none()
            && vm.detail_error.is_none()
            && vm.selected.is_some()
            && vm.detail.as_ref().is_some_and(|v| v.key_type.eq_ignore_ascii_case("string"))
        {
            vm.string_view.hex = hex;
        }
    }
}

pub(super) fn view(vm: &KvWorkbench, detail: &KvDetail, theme: tok::Theme, dark: bool) -> El {
    let route = Route {
        connection: vm.connection_id.clone(),
        generation: vm.session_generation,
        owner: vm.string_view.owner,
    };
    let kit = crate::ui::kit::kit(dark);
    let mut modes = row().role("tablist").focus_group().w_full().gap(4.0);
    for (key, label, hex) in [
        ("native-kv-string-text", "Text", false),
        ("native-kv-string-hex", "Hex", true),
    ] {
        let r = route.clone();
        let mut button = control(key, label, theme).role("tab").focus_selected(hex == vm.string_view.hex);
        if hex == vm.string_view.hex {
            button = button.border(1.0, kit.c.border_focus);
        }
        let activate = move |s: &mut AppState, _: &mut rune::Tx| {
            if let Some(active) = s.native_kv.as_mut() {
                r.set(active, hex);
            }
        };
        modes = modes.child(crate::ui::dialog::focused_enter(button.on_press_tx(activate.clone()), key.to_owned(), activate));
    }
    let body = col().w_full().min_w(0.0).gap(4.0).child(modes);
    if !vm.string_view.hex {
        return body.child(text(detail.preview.clone()).key("native-kv-value").color(theme.text));
    }
    let unavailable = |reason: &str| text(reason.to_owned()).key("native-kv-string-hex-unavailable").wrap();
    if !vm.lease_confirmed {
        return body.child(unavailable("Hex unavailable: this Redis session is no longer connected."));
    }
    let Some(raw) = &detail.string_hex else {
        return body.child(unavailable("Hex unavailable: the driver did not return a complete raw String value."));
    };
    let shown = raw.bytes.len();
    if shown != raw.byte_len.min(256) {
        return body.child(unavailable("Hex unavailable: the raw byte snapshot is inconsistent."));
    }
    let count = if shown < raw.byte_len {
        format!("Showing {shown} of {} bytes", raw.byte_len)
    } else {
        format!("{shown} bytes")
    };
    body.child(text(count).key("native-kv-string-byte-count"))
        .child(BinaryViewer::new("native-kv-string-dump", &raw.bytes)
            .height((shown.div_ceil(16) as f32 * 24.0 + 20.0).clamp(32.0, 300.0))
            .build(dark))
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::native_kv::{KvReply, NativeKvDriver};

    #[test]
    fn mode_belongs_to_one_successful_selection_not_a_key_name() {
        let mut vm = KvWorkbench::new(NativeKvDriver::Redis, "a".into(), 1);
        vm.overview_visible = false;
        let req = vm.select("same".into());
        let route = Route { connection: "a".into(), generation: 1, owner: req.request_id };
        let value = KvDetail {
            key_type: "string".into(), ttl: -1, preview: "summary only".into(),
            string_hex: None, string_edit: None, hash_fields: vec![], list_has_next: false, collection_preview: None, collection_edits: vec![],
        };
        route.set(&mut vm, true);
        assert!(!vm.string_view.hex);
        vm.receive(req, Ok(KvReply::Detail(value.clone())));
        route.set(&mut vm, true);
        assert!(vm.string_view.hex);
        assert!(!vm.writable);
        assert_eq!(vm.detail.as_ref().unwrap().preview, "summary only");
        let next = vm.select("same".into());
        vm.receive(next, Ok(KvReply::Detail(value)));
        route.set(&mut vm, true);
        assert!(!vm.string_view.hex);
        assert_eq!(vm.selected.as_deref(), Some("same"));
    }
}
