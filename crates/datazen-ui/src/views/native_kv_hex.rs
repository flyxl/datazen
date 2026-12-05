//! Presentation-only mode on one successfully selected Redis String detail.
//! Never ask for a second read or derive bytes from a display/edit string.
use super::{control, AppState, KvDetail, KvWorkbench};
use crate::ui::binary_viewer::BinaryViewer;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use datazen_ui_api::native_kv::KvStringHex;
use serde_json::Value;
use rune::{col, row, text, tok, El};

const MAX_FORMAT_BYTES: usize = 256;
const MAX_JSON_DEPTH: usize = 16;
const MAX_JSON_OUTPUT: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Text,
    Hex,
    Base64,
    Json,
}

#[derive(Default)]
pub(super) struct State {
    owner: u64,
    mode: Mode,
}

impl State {
    pub(super) fn new(owner: u64) -> Self {
        Self { owner, mode: Mode::Text }
    }
}

#[derive(Clone)]
struct Route {
    connection: String,
    generation: u32,
    owner: u64,
}

impl Route {
    fn set(&self, vm: &mut KvWorkbench, mode: Mode) {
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
            vm.string_view.mode = mode;
        }
    }
}

fn complete_bytes(raw: Option<&KvStringHex>) -> Result<&[u8], &'static str> {
    let raw = raw.ok_or("This view requires a complete raw Redis String.")?;
    if raw.byte_len > MAX_FORMAT_BYTES {
        return Err("This view supports complete Redis Strings up to 256 bytes.");
    }
    if raw.bytes.len() != raw.byte_len {
        return Err("The raw Redis String snapshot is inconsistent.");
    }
    Ok(&raw.bytes)
}

fn json_within_depth(value: &Value, budget: usize) -> bool {
    match value {
        Value::Array(values) => {
            budget > 0 && values.iter().all(|value| json_within_depth(value, budget - 1))
        }
        Value::Object(values) => {
            budget > 0 && values.values().all(|value| json_within_depth(value, budget - 1))
        }
        _ => true,
    }
}

fn pretty_json(bytes: &[u8]) -> Result<String, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| "JSON view requires valid UTF-8.")?;
    let parsed: Value = serde_json::from_str(text).map_err(|_| "This Redis String is not valid JSON.")?;
    if !json_within_depth(&parsed, MAX_JSON_DEPTH) {
        return Err("JSON view supports up to 16 nested containers.");
    }
    // Input and depth are independently bounded before generating indentation.
    let output = serde_json::to_string_pretty(&parsed).map_err(|_| "JSON preview is unavailable.")?;
    if output.len() > MAX_JSON_OUTPUT {
        return Err("Formatted JSON exceeds the 4096-byte preview limit.");
    }
    Ok(output)
}

pub(super) fn view(vm: &KvWorkbench, detail: &KvDetail, theme: tok::Theme, dark: bool) -> El {
    let route = Route {
        connection: vm.connection_id.clone(),
        generation: vm.session_generation,
        owner: vm.string_view.owner,
    };
    let kit = crate::ui::kit::kit(dark);
    let mut modes = row().role("tablist").focus_group().w_full().flex_wrap().gap(4.0);
    for (key, label, mode) in [
        ("native-kv-string-text", "Text", Mode::Text),
        ("native-kv-string-hex", "Hex", Mode::Hex),
        ("native-kv-string-base64", "Base64", Mode::Base64),
        ("native-kv-string-json", "JSON", Mode::Json),
    ] {
        let r = route.clone();
        let mut button = control(key, label, theme).role("tab").focus_selected(mode == vm.string_view.mode);
        if mode == vm.string_view.mode {
            button = button.border(1.0, kit.c.border_focus);
        }
        let activate = move |s: &mut AppState, _: &mut rune::Tx| {
            if let Some(active) = s.native_kv.as_mut() {
                r.set(active, mode);
            }
        };
        modes = modes.child(crate::ui::dialog::focused_enter(button.on_press_tx(activate.clone()), key.to_owned(), activate));
    }
    let body = col().w_full().min_w(0.0).gap(4.0).child(modes);
    if vm.string_view.mode == Mode::Text {
        return body.child(text(detail.preview.clone()).key("native-kv-value").color(theme.text));
    }
    if matches!(vm.string_view.mode, Mode::Base64 | Mode::Json) {
        let unavailable = |reason: &'static str| {
            text(reason).key("native-kv-string-format-unavailable").wrap()
        };
        if !vm.lease_confirmed {
            return body.child(unavailable("This Redis session is no longer connected."));
        }
        let bytes = match complete_bytes(detail.string_hex.as_ref()) {
            Ok(bytes) => bytes,
            Err(reason) => return body.child(unavailable(reason)),
        };
        let (caption, rendered) = if vm.string_view.mode == Mode::Base64 {
            ("Base64 encoding of the stored bytes", Ok(STANDARD.encode(bytes)))
        } else {
            ("Formatted JSON from the stored bytes", pretty_json(bytes))
        };
        let rendered = match rendered {
            Ok(value) => value,
            Err(reason) => return body.child(unavailable(reason)),
        };
        return body
            .child(text(caption).key("native-kv-string-format-caption").wrap())
            .child(text(rendered)
                .key("native-kv-string-format-value")
                .color(theme.text)
                .wrap_anywhere()
                .shrink());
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
        route.set(&mut vm, Mode::Base64);
        assert_eq!(vm.string_view.mode, Mode::Text);
        vm.receive(req, Ok(KvReply::Detail(value.clone())));
        for mode in [Mode::Hex, Mode::Base64, Mode::Json] {
            route.set(&mut vm, mode);
            assert_eq!(vm.string_view.mode, mode);
        }
        assert!(!vm.writable);
        assert_eq!(vm.detail.as_ref().unwrap().preview, "summary only");
        let next = vm.select("same".into());
        vm.receive(next, Ok(KvReply::Detail(value)));
        route.set(&mut vm, Mode::Json);
        assert_eq!(vm.string_view.mode, Mode::Text);
        assert_eq!(vm.selected.as_deref(), Some("same"));
    }

    #[test]
    fn base64_encodes_exact_bytes_and_refuses_partial_snapshots() {
        let raw = KvStringHex::from_bytes(&[0, 255, b'a']);
        assert_eq!(STANDARD.encode(complete_bytes(Some(&raw)).unwrap()), "AP9h");
        assert_eq!(complete_bytes(Some(&KvStringHex::from_bytes(&[]))).unwrap(), b"");
        assert!(complete_bytes(Some(&KvStringHex::from_bytes(&[0; 256]))).is_ok());
        assert!(complete_bytes(Some(&KvStringHex::from_bytes(&[0; 257]))).is_err());
        assert!(complete_bytes(Some(&KvStringHex { bytes: vec![0], byte_len: 2 })).is_err());
        assert!(complete_bytes(None).is_err());
    }

    #[test]
    fn json_is_strict_utf8_and_depth_bounded() {
        let rendered = pretty_json(r#"{"雪":[true,null,"<script>"]}"#.as_bytes()).unwrap();
        assert_eq!(rendered, "{\n  \"雪\": [\n    true,\n    null,\n    \"<script>\"\n  ]\n}");
        assert_eq!(pretty_json(b"42"), Ok("42".into()));
        assert!(pretty_json(&[255]).is_err());
        assert!(pretty_json(b"").is_err());
        assert!(pretty_json(b"true false").is_err());
        let nested = format!("{}0{}", "[".repeat(17), "]".repeat(17));
        assert!(pretty_json(nested.as_bytes()).is_err());
    }
}
