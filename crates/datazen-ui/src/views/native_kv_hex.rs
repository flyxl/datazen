//! Presentation-only mode on one successfully selected Redis String detail.
//! Never ask for a second read or derive bytes from a display/edit string.
use super::{control, AppState, KvDetail, KvWorkbench};
use crate::ui::binary_viewer::BinaryViewer;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use datazen_ui_api::native_kv::KvStringHex;
use rune::{col, row, text, tok, El};
use serde_json::Value;

#[cfg(not(target_arch = "wasm32"))]
#[path = "native_kv_string_compress.rs"]
mod compress;
#[cfg(not(target_arch = "wasm32"))]
#[path = "native_kv_string_msgpack.rs"]
mod msgpack;
#[cfg(not(target_arch = "wasm32"))]
#[path = "native_kv_string_php.rs"]
mod php;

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Decode {
    #[default]
    None,
    Base64,
    #[cfg(not(target_arch = "wasm32"))]
    Gzip,
    #[cfg(not(target_arch = "wasm32"))]
    Zlib,
    #[cfg(not(target_arch = "wasm32"))]
    RawDeflate,
    #[cfg(not(target_arch = "wasm32"))]
    MessagePack,
    #[cfg(not(target_arch = "wasm32"))]
    PhpData,
}

enum Projection {
    Bytes(Vec<u8>),
    #[cfg(not(target_arch = "wasm32"))]
    StructuredJson(String),
}

impl Decode {
    const CHOICES: &'static [(&'static str, &'static str, Self)] = &[
        ("native-kv-string-decode-none", "None", Self::None),
        ("native-kv-string-decode-base64", "Base64", Self::Base64),
        #[cfg(not(target_arch = "wasm32"))]
        ("native-kv-string-decode-gzip", "GZip", Self::Gzip),
        #[cfg(not(target_arch = "wasm32"))]
        ("native-kv-string-decode-zlib", "Zlib", Self::Zlib),
        #[cfg(not(target_arch = "wasm32"))]
        (
            "native-kv-string-decode-raw-deflate",
            "Raw Deflate",
            Self::RawDeflate,
        ),
        #[cfg(not(target_arch = "wasm32"))]
        (
            "native-kv-string-decode-msgpack",
            "MessagePack",
            Self::MessagePack,
        ),
        #[cfg(not(target_arch = "wasm32"))]
        (
            "native-kv-string-decode-php-data",
            "PHP scalars and arrays",
            Self::PhpData,
        ),
    ];

    fn is_structured(self) -> bool {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::MessagePack | Self::PhpData => true,
            _ => false,
        }
    }

    fn caption(self) -> &'static str {
        match self {
            Self::None => "Stored bytes · read only",
            Self::Base64 => "Base64-decoded preview · read only",
            #[cfg(not(target_arch = "wasm32"))]
            Self::Gzip => "GZip-decoded preview · read only",
            #[cfg(not(target_arch = "wasm32"))]
            Self::Zlib => "Zlib-decoded preview · read only",
            #[cfg(not(target_arch = "wasm32"))]
            Self::RawDeflate => "Raw Deflate-decoded preview · read only",
            #[cfg(not(target_arch = "wasm32"))]
            Self::MessagePack => "MessagePack · structured JSON preview · read only",
            #[cfg(not(target_arch = "wasm32"))]
            Self::PhpData => "PHP scalars and arrays · JSON preview · read only",
        }
    }

    fn project(self, raw: Option<&KvStringHex>) -> Result<Projection, &'static str> {
        let bytes = match self {
            Self::None => Ok(complete_bytes(raw)?.to_vec()),
            Self::Base64 => decode_base64(raw),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Gzip => compress::Framing::Gzip.decode(complete_bytes(raw)?),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Zlib => compress::Framing::Zlib.decode(complete_bytes(raw)?),
            #[cfg(not(target_arch = "wasm32"))]
            Self::RawDeflate => compress::Framing::RawDeflate.decode(complete_bytes(raw)?),
            #[cfg(not(target_arch = "wasm32"))]
            Self::MessagePack => {
                return msgpack::preview(complete_bytes(raw)?).map(Projection::StructuredJson);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Self::PhpData => {
                return php::preview(complete_bytes(raw)?).map(Projection::StructuredJson);
            }
        }?;
        Ok(Projection::Bytes(bytes))
    }
}

#[derive(Default)]
pub(super) struct State {
    owner: u64,
    mode: Mode,
    decode: Decode,
}

impl State {
    pub(super) fn new(owner: u64) -> Self {
        Self {
            owner,
            mode: Mode::Text,
            decode: Decode::None,
        }
    }
}

#[derive(Clone)]
struct Route {
    connection: String,
    generation: u32,
    owner: u64,
}

impl Route {
    fn matches(&self, vm: &KvWorkbench) -> bool {
        vm.connection_id == self.connection
            && vm.session_generation == self.generation
            && vm.string_view.owner == self.owner
            && self.owner != 0
            && !vm.overview_visible
            && !vm.slowlog_visible
            && !vm.tools.open
            && vm.detail_request.is_none()
            && vm.detail_error.is_none()
            && vm.selected.is_some()
            && vm
                .detail
                .as_ref()
                .is_some_and(|v| v.key_type.eq_ignore_ascii_case("string"))
    }

    fn set(&self, vm: &mut KvWorkbench, mode: Mode) {
        if self.matches(vm) && (!vm.string_view.decode.is_structured() || mode == Mode::Json) {
            vm.string_view.mode = mode;
        }
    }

    fn set_decode(&self, vm: &mut KvWorkbench, decode: Decode) {
        if self.matches(vm) {
            vm.string_view.decode = decode;
            if decode.is_structured() {
                vm.string_view.mode = Mode::Json;
            }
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

fn decode_base64(raw: Option<&KvStringHex>) -> Result<Vec<u8>, &'static str> {
    let stored = complete_bytes(raw)?;
    // Decode literal stored bytes; do not strip whitespace or use a lossy
    // conversion. The existing complete-snapshot cap also bounds this output.
    STANDARD
        .decode(stored)
        .map_err(|_| "Stored bytes are not valid standard Base64.")
}

fn format_bytes(mode: Mode, bytes: &[u8]) -> Result<String, &'static str> {
    match mode {
        Mode::Text => std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| "Decoded bytes are not valid UTF-8. Choose Hex or Base64 view."),
        Mode::Base64 => Ok(STANDARD.encode(bytes)),
        Mode::Json => pretty_json(bytes),
        Mode::Hex => unreachable!("Hex is a binary view"),
    }
}

fn json_within_depth(value: &Value, budget: usize) -> bool {
    match value {
        Value::Array(values) => {
            budget > 0
                && values
                    .iter()
                    .all(|value| json_within_depth(value, budget - 1))
        }
        Value::Object(values) => {
            budget > 0
                && values
                    .values()
                    .all(|value| json_within_depth(value, budget - 1))
        }
        _ => true,
    }
}

fn pretty_json(bytes: &[u8]) -> Result<String, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| "JSON view requires valid UTF-8.")?;
    let parsed: Value =
        serde_json::from_str(text).map_err(|_| "This Redis String is not valid JSON.")?;
    if !json_within_depth(&parsed, MAX_JSON_DEPTH) {
        return Err("JSON view supports up to 16 nested containers.");
    }
    // Input and depth are independently bounded before generating indentation.
    let output =
        serde_json::to_string_pretty(&parsed).map_err(|_| "JSON preview is unavailable.")?;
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
    let mut decoders = row()
        .role("tablist")
        .label("Decode")
        .focus_group()
        .w_full()
        .flex_wrap()
        .gap(4.0);
    for &(key, label, decode) in Decode::CHOICES {
        let r = route.clone();
        let mut button = control(key, label, theme)
            .role("tab")
            .focus_selected(decode == vm.string_view.decode);
        if decode == vm.string_view.decode {
            button = button.border(1.0, kit.c.border_focus);
        }
        let activate = move |s: &mut AppState, _: &mut rune::Tx| {
            if let Some(active) = s.native_kv.as_mut() {
                r.set_decode(active, decode);
            }
        };
        decoders = decoders.child(crate::ui::dialog::focused_enter(
            button.on_press_tx(activate.clone()),
            key.to_owned(),
            activate,
        ));
    }
    let mut modes = row()
        .role("tablist")
        .label("View")
        .focus_group()
        .w_full()
        .flex_wrap()
        .gap(4.0);
    for (key, label, mode) in [
        ("native-kv-string-text", "Text", Mode::Text),
        ("native-kv-string-hex", "Hex", Mode::Hex),
        ("native-kv-string-base64", "Base64", Mode::Base64),
        ("native-kv-string-json", "JSON", Mode::Json),
    ] {
        if vm.string_view.decode.is_structured() && mode != Mode::Json {
            continue;
        }
        let r = route.clone();
        let mut button = control(key, label, theme)
            .role("tab")
            .focus_selected(mode == vm.string_view.mode);
        if mode == vm.string_view.mode {
            button = button.border(1.0, kit.c.border_focus);
        }
        let activate = move |s: &mut AppState, _: &mut rune::Tx| {
            if let Some(active) = s.native_kv.as_mut() {
                r.set(active, mode);
            }
        };
        modes = modes.child(crate::ui::dialog::focused_enter(
            button.on_press_tx(activate.clone()),
            key.to_owned(),
            activate,
        ));
    }
    let body = col()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(text("Decode").color(kit.c.text_base))
        .child(decoders)
        .child(text("View").color(kit.c.text_base))
        .child(modes);
    if vm.string_view.decode != Decode::None {
        let unavailable = |reason: &'static str| {
            text(reason)
                .key("native-kv-string-decode-error")
                .color(kit.c.text_base)
                .wrap()
        };
        if !vm.lease_confirmed {
            return body.child(unavailable("This Redis session is no longer connected."));
        }
        let body = body.child(
            text(vm.string_view.decode.caption())
                .key("native-kv-string-decode-caption")
                .color(kit.c.text_muted)
                .wrap(),
        );
        let decoded = match vm.string_view.decode.project(detail.string_hex.as_ref()) {
            Ok(Projection::Bytes(bytes)) => bytes,
            #[cfg(not(target_arch = "wasm32"))]
            Ok(Projection::StructuredJson(rendered)) => {
                return body.child(
                    text(rendered)
                        .key("native-kv-string-decoded-value")
                        .color(kit.c.text_base)
                        .wrap_anywhere()
                        .shrink(),
                );
            }
            Err(reason) => return body.child(unavailable(reason)),
        };
        if vm.string_view.mode == Mode::Hex {
            return render_hex(body, &decoded, decoded.len(), kit.c.text_base, dark);
        }
        return match format_bytes(vm.string_view.mode, &decoded) {
            Ok(rendered) => body.child(
                text(rendered)
                    .key("native-kv-string-decoded-value")
                    .color(kit.c.text_base)
                    .wrap_anywhere()
                    .shrink(),
            ),
            Err(reason) => body.child(unavailable(reason)),
        };
    }
    if vm.string_view.mode == Mode::Text {
        return body.child(
            col()
                .key("native-kv-string-value-surface")
                .w_full()
                .min_w(0.0)
                .min_h(160.0)
                .padding(10.0)
                .radius(8.0)
                .fill(kit.c.layer_01)
                .border(1.0, kit.c.border_base)
                .child(
                    text(detail.preview.clone())
                        .key("native-kv-value")
                        .color(theme.text)
                        .min_w(0.0)
                        .wrap_anywhere(),
                ),
        );
    }
    if matches!(vm.string_view.mode, Mode::Base64 | Mode::Json) {
        let unavailable = |reason: &'static str| {
            text(reason)
                .key("native-kv-string-format-unavailable")
                .color(kit.c.text_base)
                .wrap()
        };
        if !vm.lease_confirmed {
            return body.child(unavailable("This Redis session is no longer connected."));
        }
        let bytes = match complete_bytes(detail.string_hex.as_ref()) {
            Ok(bytes) => bytes,
            Err(reason) => return body.child(unavailable(reason)),
        };
        let caption = if vm.string_view.mode == Mode::Base64 {
            "Base64 encoding of the stored bytes"
        } else {
            "Formatted JSON from the stored bytes"
        };
        let rendered = match format_bytes(vm.string_view.mode, bytes) {
            Ok(value) => value,
            Err(reason) => return body.child(unavailable(reason)),
        };
        return body
            .child(
                text(caption)
                    .key("native-kv-string-format-caption")
                    .color(kit.c.text_muted)
                    .wrap(),
            )
            .child(
                text(rendered)
                    .key("native-kv-string-format-value")
                    .color(theme.text)
                    .wrap_anywhere()
                    .shrink(),
            );
    }
    let unavailable = |reason: &str| {
        text(reason.to_owned())
            .key("native-kv-string-hex-unavailable")
            .color(kit.c.text_base)
            .wrap()
    };
    if !vm.lease_confirmed {
        return body.child(unavailable(
            "Hex unavailable: this Redis session is no longer connected.",
        ));
    }
    let Some(raw) = &detail.string_hex else {
        return body.child(unavailable(
            "Hex unavailable: the driver did not return a complete raw String value.",
        ));
    };
    let shown = raw.bytes.len();
    if shown != raw.byte_len.min(256) {
        return body.child(unavailable(
            "Hex unavailable: the raw byte snapshot is inconsistent.",
        ));
    }
    render_hex(body, &raw.bytes, raw.byte_len, kit.c.text_base, dark)
}

fn render_hex(body: El, bytes: &[u8], byte_len: usize, ink: rune::Color, dark: bool) -> El {
    let shown = bytes.len();
    let count = if shown < byte_len {
        format!("Showing {shown} of {byte_len} bytes")
    } else {
        format!("{shown} bytes")
    };
    body.child(text(count).key("native-kv-string-byte-count").color(ink))
        .child(
            BinaryViewer::new("native-kv-string-dump", bytes)
                .height((shown.div_ceil(16) as f32 * 24.0 + 20.0).clamp(32.0, 300.0))
                .build(dark),
        )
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
        let route = Route {
            connection: "a".into(),
            generation: 1,
            owner: req.request_id,
        };
        let value = KvDetail {
            key_type: "string".into(),
            ttl: -1,
            preview: "summary only".into(),
            string_hex: None,
            string_edit: None,
            hash_fields: vec![],
            list_has_next: false,
            collection_preview: None,
            collection_edits: vec![],
        };
        route.set(&mut vm, Mode::Base64);
        route.set_decode(&mut vm, Decode::Base64);
        assert_eq!(vm.string_view.mode, Mode::Text);
        assert_eq!(vm.string_view.decode, Decode::None);
        vm.receive(req, Ok(KvReply::Detail(value.clone())));
        route.set_decode(&mut vm, Decode::Base64);
        assert_eq!(vm.string_view.mode, Mode::Text);
        assert_eq!(vm.string_view.decode, Decode::Base64);
        for mode in [Mode::Hex, Mode::Base64, Mode::Json] {
            route.set(&mut vm, mode);
            assert_eq!(vm.string_view.mode, mode);
            assert_eq!(vm.string_view.decode, Decode::Base64);
        }
        assert!(!vm.writable);
        assert_eq!(vm.detail.as_ref().unwrap().preview, "summary only");
        let next = vm.select("same".into());
        vm.receive(next, Ok(KvReply::Detail(value)));
        route.set(&mut vm, Mode::Json);
        route.set_decode(&mut vm, Decode::Base64);
        assert_eq!(vm.string_view.mode, Mode::Text);
        assert_eq!(vm.string_view.decode, Decode::None);
        assert_eq!(vm.selected.as_deref(), Some("same"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn messagepack_selects_json_and_rejects_stale_non_json_controls() {
        let mut vm = KvWorkbench::new(NativeKvDriver::Redis, "a".into(), 1);
        vm.overview_visible = false;
        let req = vm.select("same".into());
        let route = Route {
            connection: "a".into(),
            generation: 1,
            owner: req.request_id,
        };
        let value = KvDetail {
            key_type: "string".into(),
            ttl: -1,
            preview: "stored".into(),
            string_hex: Some(KvStringHex::from_bytes(&[0x81, 0xa1, b'x', 0x01])),
            string_edit: None,
            hash_fields: vec![],
            list_has_next: false,
            collection_preview: None,
            collection_edits: vec![],
        };
        vm.receive(req, Ok(KvReply::Detail(value.clone())));
        route.set(&mut vm, Mode::Hex);
        route.set_decode(&mut vm, Decode::MessagePack);
        assert_eq!(vm.string_view.mode, Mode::Json);
        route.set(&mut vm, Mode::Hex);
        assert_eq!(vm.string_view.mode, Mode::Json);
        let projection = vm
            .string_view
            .decode
            .project(value.string_hex.as_ref())
            .unwrap();
        assert!(matches!(projection, Projection::StructuredJson(ref data)
            if data == "{\n  \"x\": 1\n}"));
        route.set_decode(&mut vm, Decode::None);
        route.set(&mut vm, Mode::Hex);
        assert_eq!(vm.string_view.mode, Mode::Hex);
        let next = vm.select("same".into());
        vm.receive(next, Ok(KvReply::Detail(value)));
        route.set_decode(&mut vm, Decode::MessagePack);
        assert_eq!(vm.string_view.mode, Mode::Text);
        assert_eq!(vm.string_view.decode, Decode::None);
    }

    #[test]
    fn base64_encodes_exact_bytes_and_refuses_partial_snapshots() {
        let raw = KvStringHex::from_bytes(&[0, 255, b'a']);
        assert_eq!(STANDARD.encode(complete_bytes(Some(&raw)).unwrap()), "AP9h");
        assert_eq!(
            complete_bytes(Some(&KvStringHex::from_bytes(&[]))).unwrap(),
            b""
        );
        assert!(complete_bytes(Some(&KvStringHex::from_bytes(&[0; 256]))).is_ok());
        assert!(complete_bytes(Some(&KvStringHex::from_bytes(&[0; 257]))).is_err());
        assert!(complete_bytes(Some(&KvStringHex {
            bytes: vec![0],
            byte_len: 2
        }))
        .is_err());
        assert!(complete_bytes(None).is_err());
    }

    #[test]
    fn base64_decode_precedes_view_projection() {
        let stored = KvStringHex::from_bytes(b"eyJ4IjoxfQ==");
        let decoded = decode_base64(Some(&stored)).unwrap();
        assert_eq!(format_bytes(Mode::Text, &decoded), Ok(r#"{"x":1}"#.into()));
        assert_eq!(
            format_bytes(Mode::Json, &decoded),
            Ok("{\n  \"x\": 1\n}".into())
        );
        assert_eq!(
            format_bytes(Mode::Base64, &decoded),
            Ok("eyJ4IjoxfQ==".into())
        );
        assert!(format_bytes(Mode::Json, &stored.bytes).is_err());
        assert_ne!(
            format_bytes(Mode::Base64, &stored.bytes).unwrap(),
            "eyJ4IjoxfQ=="
        );
    }

    #[test]
    fn base64_decode_refuses_malformed_or_incomplete_input_but_keeps_binary() {
        let binary = KvStringHex::from_bytes(b"AP8=");
        let decoded = decode_base64(Some(&binary)).unwrap();
        assert_eq!(decoded, [0, 255]);
        assert!(format_bytes(Mode::Text, &decoded).is_err());
        assert_eq!(format_bytes(Mode::Base64, &decoded), Ok("AP8=".into()));
        for bytes in [b"AP8!".as_slice(), b" AP8=", b"AP8", b"AP8=\n"] {
            assert!(decode_base64(Some(&KvStringHex::from_bytes(bytes))).is_err());
        }
        let too_large = KvStringHex::from_bytes(&[b'A'; 260]);
        assert!(decode_base64(Some(&too_large)).is_err());
        let inconsistent = KvStringHex {
            bytes: b"AP8=".to_vec(),
            byte_len: 8,
        };
        assert!(decode_base64(Some(&inconsistent)).is_err());
        assert!(decode_base64(None).is_err());
        assert!(decode_base64(Some(&KvStringHex::from_bytes(&[])))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn json_is_strict_utf8_and_depth_bounded() {
        let rendered = pretty_json(r#"{"雪":[true,null,"<script>"]}"#.as_bytes()).unwrap();
        assert_eq!(
            rendered,
            "{\n  \"雪\": [\n    true,\n    null,\n    \"<script>\"\n  ]\n}"
        );
        assert_eq!(pretty_json(b"42"), Ok("42".into()));
        assert!(pretty_json(&[255]).is_err());
        assert!(pretty_json(b"").is_err());
        assert!(pretty_json(b"true false").is_err());
        let nested = format!("{}0{}", "[".repeat(17), "]".repeat(17));
        assert!(pretty_json(nested.as_bytes()).is_err());
    }
}
