"""Stock native, ordinary read-only SQLite: structured filter parity and fresh SQL."""
import argparse
import json
import os
import sqlite3
import subprocess
import tempfile
from pathlib import Path

from filter_sql_preview import nodes, sha, text_at
from scenarios import fixture, tap, type_text, visible

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--binary', required=True, type=Path)
p.add_argument('--out', required=True, type=Path)
p.add_argument('--theme', choices=['light', 'dark'], required=True)
mode = p.add_mutually_exclusive_group()
mode.add_argument('--global-logic', action='store_true')
mode.add_argument('--first-remove', action='store_true')
args = p.parse_args()
exe = args.binary.resolve(strict=True)
out = args.out.resolve()
out.mkdir(parents=True, exist_ok=False)
with tempfile.TemporaryDirectory(prefix='datazen-r41-structured-') as d:
    root = Path(d)
    store, db = root/'profiles.json', root/'data.sqlite'
    fixture(store, db)
    with sqlite3.connect(db) as conn:
        conn.executescript("""
        CREATE TABLE orders (id INTEGER PRIMARY KEY, status TEXT, amount INTEGER, marker TEXT,
                             nullable_note TEXT);
        INSERT INTO orders VALUES (1,'open',9,'delta91','note'),(2,'open',10,'alpha17',NULL),
            (3,'closed',11,'beta05',''),(4,'closed',9,'charlie21',NULL);
        """)
    profiles = json.loads(store.read_bytes())
    profiles['connections'][0]['readOnly'] = True
    store.write_text(json.dumps(profiles))
    (root/'runtime').mkdir(mode=0o700)
    (root/'settings.json').write_text(json.dumps({'ui':{'language':'en','themeMode':args.theme},
        'rowCountMode':'exact','defaultTableSort':'primaryKeyAsc'}))
    env = {k:v for k,v in os.environ.items() if not k.startswith('DATAZEN_')}
    env.update(DATAZEN_NATIVE_KEYRING='file',DATAZEN_NATIVE_CONNECTIONS=str(store),
        XDG_DATA_HOME=str(root/'data'),XDG_CACHE_HOME=str(root/'cache'),XDG_RUNTIME_DIR=str(root/'runtime'),
        XDG_CONFIG_HOME=str(root/'config'))
    receipt = {'binarySha256':sha(exe),'theme':args.theme,'cases':{}}
    def capture(name, script, stop):
        inp, tree, screen = (out/f'{name}.{suffix}' for suffix in ['script.json','tree.json','png'])
        inp.write_text(json.dumps(script))
        runtime = subprocess.run([str(exe),'--script',str(inp),'--tree',str(tree),'--snap',str(screen),
            '--theme',args.theme,'--size','1440x900' if args.theme=='light' else '960x640',
            '--at',str(stop),'--fps','15','--realtime'],env=env,cwd=root,capture_output=True,text=True,timeout=150)
        (out/f'{name}.log').write_text(runtime.stdout+runtime.stderr)
        assert runtime.returncode==0,(name,runtime.stderr)
        receipt['cases'][name]={'screen':sha(screen),'tree':sha(tree)}
        return json.loads(tree.read_bytes())
    def grid(tree, expected):
        actual = {name for name in ['delta91','alpha17','beta05','charlie21'] if visible(tree,text=name)}
        assert actual == set(expected), (actual,expected)
    def esc(at):
        return {'t':at,'type':'key','name':'Escape','cmd':False}
    base = [tap(.5,'conn-open-e2e-sqlite'),tap(3,'tree-table-orders'),tap(4.3,'table-filter-toggle')]
    def key(at, name):
        return {'t':at,'type':'key','name':name,'cmd':False}
    column_picker = 'filter-condition-column'
    if not args.global_logic and not args.first_remove:
        pointer_open = base + [tap(4.78,column_picker+'-trigger')]
        dismissed = capture('picker-escape-focus',pointer_open+[esc(5.25)],5.8)
        assert not visible(dismissed,key=column_picker+'-content')
        assert nodes(dismissed,column_picker+'-trigger')[0]['focused']
        keyboard = pointer_open+[esc(5.25),key(5.7,'Enter'),key(6.0,'Home'),key(6.3,'Down'),key(6.6,'Enter')]
        chosen = capture('picker-keyboard-selection',keyboard,7.2)
        assert not visible(chosen,key=column_picker+'-content')
        assert visible(chosen,text='status',within=column_picker+'-trigger')
        assert any(n.get('focused') and '/filter-condition-value/' in n.get('path','') for n in chosen['elements'])
    setup = base + [tap(4.78,'filter-condition-column-trigger'),tap(5.0,'option1'),
        tap(5.25,'filter-condition-operator-trigger'),tap(5.47,'option1'),
        tap(5.7,'filter-condition-value'),type_text(5.93,'open'),tap(6.25,'filter-add'),
        tap(6.6,'filter-condition-column-0-trigger'),tap(6.9,'option2'),
        tap(7.2,'filter-condition-operator-0-trigger'),tap(7.5,'option2'),
        tap(7.8,'filter-condition-value-0'),type_text(8.1,'10'),tap(8.5,'filter-apply')]
    if args.first_remove:
        sql_key, data_key = 'filter-preview-sql', 'filter-sql-preview-data-text'
        first_chips = setup+[tap(9.25,'filter-add'),tap(9.6,'filter-condition-operator-1-trigger'),
            tap(9.9,'option2'),tap(10.25,'filter-condition-value-1'),type_text(10.5,'3'),
            tap(10.9,'filter-logic-or')]
        chips = capture('draft-chips',first_chips,11.15)
        assert visible(chips,key='filter-chip-0-edit') and visible(chips,key='filter-chip-1-edit')
        assert visible(chips,text='status = open',within='filter-chip-0-edit')
        assert visible(chips,text='amount ≥ 10',within='filter-chip-1-edit')
        grid(chips,['alpha17'])
        edit = first_chips+[tap(11.45,'filter-chip-0-edit')]
        editing = capture('chip-edit-focus',edit,11.9)
        assert any(n.get('focused') and '/filter-condition-value/' in n.get('path','') for n in editing['elements'])
        completed_edit = edit+[{'t':11.95,'type':'key','name':'a','cmd':True},
            type_text(12.2,'closed'),key(12.7,'Enter')]
        staged = capture('chip-enter-only-stages',completed_edit,13.2)
        assert visible(staged,text='status = closed',within='filter-chip-0-edit')
        grid(staged,['alpha17'])
        one_override = first_chips+[tap(11.45,'filter-condition-or-0')]
        inherited_promoted = capture('first-promoted-inherited',one_override+[tap(11.7,'filter-chip-0-remove')],12.25)
        assert nodes(inherited_promoted,'filter-logic-or')[0]['focusable']
        assert not visible(inherited_promoted,key='filter-connector-reset')
        applied = one_override+[tap(11.7,'filter-condition-and-1'),tap(12,'filter-apply')]
        before = ['delta91','alpha17','beta05']
        grid(capture('mixed-in-effect',applied,12.8),before)
        old_sql = text_at(capture('original-mixed-preview',applied+[tap(12.95,sql_key)],13.55),data_key)
        removed = applied+[tap(12.95,'filter-chip-0-remove')]
        dirty = capture('draft-head-removed',removed,13.45)
        grid(dirty,before)
        assert visible(dirty,text='amount ≥ 10',within='filter-chip-0-edit')
        assert not visible(dirty,key='filter-condition-connector-1')
        assert not nodes(dirty,'filter-logic-or')[0]['focusable']
        hidden = capture('applied-summary-stays-applied',removed+[tap(13.6,'filter-collapse')],14.15)
        assert visible(hidden,text='status = open OR amount ≥ 10 AND id ≥ 3',within='filter-summary-toggle')
        still_applied = text_at(capture('draft-removal-preview',removed+[tap(13.6,sql_key)],14.15),data_key)
        assert still_applied == old_sql
        applied_removal = removed+[tap(13.6,'filter-apply')]
        grid(capture('head-removal-applied',applied_removal,14.35),['beta05'])
        after = text_at(capture('head-removal-preview',applied_removal+[tap(14.55,sql_key)],15.15),data_key)
        cleared = capture('clear-all',applied_removal+[tap(14.55,'filter-clear')],15.15)
        grid(cleared,['delta91','alpha17','beta05','charlie21'])
        assert visible(cleared,key='filter-no-active') and not visible(cleared,key='filter-chip-0-edit')
        with sqlite3.connect(db.as_uri()+'?mode=ro',uri=True) as oracle:
            assert [r[0] for r in oracle.execute(old_sql)] == [1,2,3], old_sql
            assert [r[0] for r in oracle.execute(after)] == [3], after
        receipt.update(originalSql=old_sql,promotedSql=after)
        (out/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
        raise SystemExit(0)
    if args.global_logic:
        sql_key, data_key = 'filter-preview-sql', 'filter-sql-preview-data-text'
        all_rows = ['delta91','alpha17','beta05','charlie21']
        mixed_rows = ['alpha17','beta05','charlie21']
        third = setup+[tap(9.25,'filter-add'),tap(9.6,'filter-condition-operator-1-trigger'),
            tap(9.9,'option2'),tap(10.25,'filter-condition-value-1'),type_text(10.5,'3')]
        inherited = third+[tap(10.9,'filter-logic-or')]
        draft = capture('global-or-draft',inherited,11.35)
        grid(draft,['alpha17'])
        assert nodes(draft,'filter-logic-and')[0]['focusable']
        global_or = inherited+[tap(11.55,'filter-apply')]
        grid(capture('global-or-applied',global_or,12.15),all_rows)
        same = capture('same-value-is-explicit',global_or+[tap(12.35,'filter-condition-or-0')],12.85)
        grid(same,all_rows)
        assert not nodes(same,'filter-logic-or')[0]['focusable']
        assert visible(same,key='filter-connector-reset')
        explicit = global_or+[tap(12.35,'filter-condition-and-0')]
        dirty = capture('mixed-draft',explicit,12.85)
        grid(dirty,all_rows)
        assert not nodes(dirty,'filter-logic-or')[0]['focusable']
        assert not nodes(dirty,'filter-logic-and')[0]['focusable']
        assert visible(dirty,key='filter-connector-reset')
        inherited_sql = text_at(capture('mixed-draft-preview',explicit+[tap(13.05,sql_key)],13.7),data_key)
        mixed = explicit+[tap(13.05,'filter-apply')]
        grid(capture('mixed-applied',mixed,13.8),mixed_rows)
        reset = mixed+[tap(14,'filter-connector-reset')]
        reset_tree = capture('reset-draft',reset,14.55)
        grid(reset_tree,mixed_rows)
        assert nodes(reset_tree,'filter-logic-and')[0]['focusable']
        assert not visible(reset_tree,key='filter-connector-reset')
        mixed_sql = text_at(capture('reset-draft-preview',reset+[tap(14.8,sql_key)],15.4),data_key)
        reset_apply = reset+[tap(14.8,'filter-apply')]
        grid(capture('reset-applied',reset_apply,15.5),all_rows)
        reset_sql = text_at(capture('reset-applied-preview',reset_apply+[tap(15.75,sql_key)],16.45),data_key)
        assert reset_sql == inherited_sql
        with sqlite3.connect(db.as_uri()+'?mode=ro',uri=True) as oracle:
            assert [r[0] for r in oracle.execute(inherited_sql)]==[1,2,3,4], inherited_sql
            assert [r[0] for r in oracle.execute(mixed_sql)]==[2,3,4], mixed_sql
        receipt.update(inheritedSql=inherited_sql,mixedSql=mixed_sql,resetSql=reset_sql)
        (out/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
        raise SystemExit(0)
    incomplete = capture('incomplete',setup[:12],7.64)
    assert visible(incomplete,key='filter-structured-error') and not nodes(incomplete,'filter-apply')[0]['focusable']
    grid(capture('and-grid',setup,9.1),['alpha17'])
    sql_key='filter-preview-sql'
    data_key='filter-sql-preview-data-text'
    and_sql = text_at(capture('and-preview',setup+[tap(9.3,sql_key)],10.0),data_key)
    dirty = setup+[tap(9.3,'filter-condition-or-0')]
    grid(capture('dirty-or-grid',dirty,10.05),['alpha17'])
    dirty_tree = capture('dirty-or-preview',dirty+[tap(10.2,sql_key)],10.95)
    assert text_at(dirty_tree,data_key)==and_sql
    apply_or = dirty+[tap(10.2,'filter-apply')]
    grid(capture('or-grid',apply_or,11.0),['delta91','alpha17','beta05'])
    or_preview = capture('or-preview',apply_or+[tap(11.2,sql_key)],12)
    or_sql = text_at(or_preview,data_key)
    with sqlite3.connect(db.as_uri()+'?mode=ro',uri=True) as oracle:
        assert [r[0] for r in oracle.execute(and_sql)]==[2],and_sql
        assert [r[0] for r in oracle.execute(or_sql)]==[1,2,3],or_sql
        assert oracle.execute(text_at(or_preview,'filter-sql-preview-exact-count-text')).fetchone()==(3,)
    close = capture('escape-focus',apply_or+[tap(11.2,sql_key),esc(12)],12.7)
    assert not visible(close,key='filter-sql-preview-dialog') and nodes(close,sql_key)[0]['focused']
    remove = apply_or+[tap(11.2,'filter-condition-remove-0')]
    grid(capture('dirty-remove',remove,11.9),['delta91','alpha17','beta05'])
    remove += [tap(12.1,'filter-apply')]
    grid(capture('remove-applied',remove,12.9),['delta91','alpha17'])
    grid(capture('clear',remove+[tap(13.1,'filter-clear')],13.9),['delta91','alpha17','beta05','charlie21'])
    nullary = base+[tap(4.78,column_picker+'-trigger'),tap(5.05,'option4'),
        tap(5.38,'filter-condition-operator-trigger'),key(5.74,'End'),key(6.05,'Up'),
        key(6.31,'Up'),key(6.57,'Up'),key(6.86,'Enter')]
    without_value = capture('picker-nullary-hides-value',nullary,7.25)
    assert not visible(without_value,key='filter-condition-value')
    null_applied = nullary+[tap(7.4,'filter-apply')]
    grid(capture('nullary-grid',null_applied,8.2),['alpha17','charlie21'])
    null_sql = text_at(capture('nullary-preview',null_applied+[tap(8.35,sql_key)],9.0),data_key)
    with sqlite3.connect(db.as_uri()+'?mode=ro',uri=True) as oracle:
        assert [r[0] for r in oracle.execute(null_sql)]==[2,4],null_sql
    receipt['nullSql'] = null_sql
    receipt['andSql'], receipt['orSql'] = and_sql,or_sql
    (out/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
