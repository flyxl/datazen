
use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::components::db_type_badge::{badge_tone_fill, corner_font_size, db_badge_meta};

use datazen_ui::components::export::export_column_picker::{
    ExportColumnPicker, ExportColumnPickerColumn,
};
use datazen_ui::ui::badge::BadgeTone;
use datazen_ui::ui::kit::kit;
use datazen_ui::views::db_badge_meta as backup_db_badge_meta;

const PREFIX: &str = "export-column-picker";

#[test]
fn the_backup_reexport_path_still_resolves_to_the_same_table() {
    for (db_type, label, tone) in [
        ("mysql", "My", BadgeTone::Warning),
        ("mariadb", "Ma", BadgeTone::Warning),
        ("doris", "Do", BadgeTone::Warning),
        ("starrocks", "Sr", BadgeTone::Warning),
        ("manticore", "Mc", BadgeTone::Warning),
        ("ob_oracle", "Ob", BadgeTone::Warning),
        ("postgresql", "Pg", BadgeTone::Accent),
        ("questdb", "Qd", BadgeTone::Accent),
        ("cloudberry", "Cb", BadgeTone::Accent),
        ("sqlite", "Lt", BadgeTone::Success),
        ("rqlite", "Rq", BadgeTone::Accent),
        ("turso", "Tu", BadgeTone::Success),
        ("sqlserver", "Ss", BadgeTone::Danger),
        ("clickhouse", "Ch", BadgeTone::Warning),
        ("duckdb", "Dk", BadgeTone::Accent),
        ("redis", "Rd", BadgeTone::Danger),
        ("mongodb", "Mb", BadgeTone::Success),
        ("elasticsearch", "Es", BadgeTone::Warning),
        ("hbase", "Hb", BadgeTone::Warning),
        ("influxdb", "If", BadgeTone::Warning),
        ("vector", "Vc", BadgeTone::Success),
        ("victoriametrics", "Vm", BadgeTone::Accent),
    ] {
        assert_eq!(
            backup_db_badge_meta(db_type),
            (label, tone),
            "{db_type} via the backup path"
        );
        assert_eq!(
            backup_db_badge_meta(db_type),
            db_badge_meta(db_type),
            "{db_type}: backup path and canonical home agree"
        );
    }
    for db_type in ["unknown", "", "kiwi", "presto", "trino", "superset"] {
        assert_eq!(
            backup_db_badge_meta(db_type),
            ("DB", BadgeTone::Neutral),
            "{db_type} falls back via the backup path"
        );
    }
}

#[test]
fn the_moved_tone_fill_matches_in_both_themes() {
    for tone in [
        BadgeTone::Neutral,
        BadgeTone::Success,
        BadgeTone::Warning,
        BadgeTone::Danger,
        BadgeTone::Accent,
    ] {
        for dark in [true, false] {
            let k = kit(dark);
            let expected = match tone {
                BadgeTone::Neutral => k.c.text_faint,
                BadgeTone::Success => k.c.success.fg,
                BadgeTone::Warning => k.c.warning.fg,
                BadgeTone::Danger => k.c.danger.fg,
                BadgeTone::Accent => k.c.bg_accent,
            };
            assert_eq!(
                badge_tone_fill(tone, dark),
                expected,
                "{tone:?} dark={dark}"
            );
        }
    }
    let k = kit(false);
    let fills = [
        (BadgeTone::Neutral, k.c.text_faint),
        (BadgeTone::Success, k.c.success.fg),
        (BadgeTone::Warning, k.c.warning.fg),
        (BadgeTone::Danger, k.c.danger.fg),
        (BadgeTone::Accent, k.c.bg_accent),
    ];
    let mut seen = Vec::new();
    for (tone, expected) in fills {
        assert_eq!(
            badge_tone_fill(tone, false),
            expected,
            "{tone:?} light fill"
        );
        assert!(!seen.contains(&expected), "two tones share a light fill");
        seen.push(expected);
    }
}

#[test]
fn corner_font_size_rounds_half_up_like_js_math_round() {
    assert_eq!(corner_font_size(25.0), 10.0);
    assert_eq!(corner_font_size(30.0), 11.0);
}

#[derive(Default)]
struct Scene {
    columns: Vec<ExportColumnPickerColumn>,
    selected: Vec<String>,
    toggled: Vec<String>,
    dark: bool,
}

fn view(scene: &Scene, _cx: &mut Cx<Scene>) -> El {
    col().w_full().h_full().child(
        ExportColumnPicker::<Scene>::new(
            scene.columns.clone(),
            |s: &Scene, name: &str| s.selected.iter().any(|n| n == name),
            |s: &mut Scene, name: String| {
                s.toggled.push(name.clone());
                if s.selected.iter().any(|n| *n == name) {
                    s.selected.retain(|n| *n != name);
                } else {
                    s.selected.push(name);
                }
            },
            |_s: &mut Scene| {},
            |_s: &mut Scene| {},
            |_s: &mut Scene| {},
        )
        .build(scene, scene.dark),
    )
}

fn click<S>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

#[test]
fn clicking_the_pk_chip_or_the_type_label_does_not_toggle() {
    let scene = Scene {
        columns: vec![
            ExportColumnPickerColumn::new("id")
                .with_type("integer")
                .primary_key(),
            ExportColumnPickerColumn::new("name").with_type("varchar"),
        ],
        selected: vec!["id".to_string()],
        dark: true,
        ..Scene::default()
    };
    let mut rt = Runtime::new(
        scene,
        view,
        (800.0, 600.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    click(&mut rt, &format!("{PREFIX}-column-id-pk"));
    click(&mut rt, &format!("{PREFIX}-column-id-pk-text"));
    click(&mut rt, &format!("{PREFIX}-column-id-type"));
    click(&mut rt, &format!("{PREFIX}-column-name-type"));
    assert!(
        rt.state.toggled.is_empty(),
        "chip/type presses toggled: {:?}",
        rt.state.toggled
    );
    assert_eq!(rt.state.selected, vec!["id".to_string()]);
    click(&mut rt, &format!("{PREFIX}-column-name-name"));
    assert_eq!(rt.state.toggled, vec!["name".to_string()]);
}
