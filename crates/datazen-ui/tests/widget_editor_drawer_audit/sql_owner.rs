use super::{press, runtime, type_into, AuditState, Key, KeyEvent, Mods};
use rune::Ime;

#[test]
fn editing_composing_and_undoing_sql_use_the_same_mounted_save_buffer() {
    let mut rt = runtime(AuditState::hidden());
    let edited = "SELECT '确切 SQL' AS v";
    type_into(&mut rt, "sql-editor", edited);
    assert!(rt.state.drawer.is_dirty());
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(1.0 / 60.0);
    rt.ime(Ime::Preedit("未确认".to_owned(), None, Vec::new()));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.drawer.hidden_sql_edit.text, edited);
    assert!(rt.state.drawer.hidden_sql_edit.preedit().is_some());
    assert!(rt.state.saves.is_empty());
    rt.ime(Ime::Commit("SELECT '已确认' AS v".to_owned()));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.drawer.hidden_sql_edit.text, "SELECT '已确认' AS v");

    rt.key(KeyEvent {
        key: Key::Command('z'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.drawer.hidden_sql_edit.text, edited);
    press(&mut rt, "widget-editor-save");
    assert_eq!(rt.state.saves.len(), 1);
    assert_eq!(rt.state.saves[0].hidden_sql.as_ref().unwrap().sql, edited);
    assert_eq!(
        rt.state.saves[0].hidden_sql.as_ref().unwrap().connection_id,
        "c1"
    );
}
