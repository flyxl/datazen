"""Stock native SQLite Raw WHERE preview only: owned, rejected input, no grid execution."""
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
args = p.parse_args()
exe = args.binary.resolve(strict=True)
out = args.out.resolve()
out.mkdir(parents=True, exist_ok=False)
with tempfile.TemporaryDirectory(prefix='datazen-r41-raw-preview-') as d:
    root = Path(d)
    store, db = root/'profiles.json', root/'data.sqlite'
    fixture(store, db)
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
            '--theme',args.theme,'--size','1440x900' if args.theme=='light' else '960x760',
            '--at',str(stop),'--fps','15','--realtime'],env=env,cwd=root,capture_output=True,text=True,timeout=150)
        (out/f'{name}.log').write_text(runtime.stdout+runtime.stderr)
        assert runtime.returncode==0,(name,runtime.stderr)
        receipt['cases'][name]={'screen':sha(screen),'tree':sha(tree)}
        return json.loads(tree.read_bytes())
    baseline_db = sha(db)
    def key(at,name):
        return {'t':at,'type':'key','name':name,'cmd':False}
    raw, structured = 'filter-mode-rawSql', 'filter-mode-structured'
    inp, preview = 'raw-where-input', 'raw-where-preview'
    data = 'filter-sql-preview-data-text'
    base = [tap(.5,'conn-open-e2e-sqlite'),tap(3,'tree-table-customers'),tap(4.3,'table-filter-toggle')]
    applied = base+[tap(4.8,'filter-condition-column-trigger'),tap(5.1,'option1'),
        tap(5.4,'filter-condition-value'),type_text(5.65,'ada'),tap(6.05,'filter-apply')]
    raw_base=applied+[tap(7.1,raw)]
    empty = capture('empty-preview-only',raw_base,7.5)
    assert visible(empty,key='filter-raw-sql-pane') and not visible(empty,key='raw-where-apply')
    assert not nodes(empty,preview)[0]['focusable']
    assert 'Nothing runs' in text_at(empty,'raw-where-hint')
    def check_old_grid(tree):
        assert visible(tree,text='fixture-ada') and not visible(tree,text='fixture-lin')
    check_old_grid(empty)
    def typed(value):
        return raw_base+[tap(7.75,inp),{'t':8.05,'type':'paste','text':value}]
    draft=typed('id >= 2')
    check_old_grid(capture('typed-predicate-no-grid-fetch',draft,8.5))
    old = text_at(capture('structured-preview-before',draft+[tap(8.75,structured),
          tap(9.1,'filter-preview-sql')],9.8),data)
    legal=draft+[key(8.75,'Enter')]
    result=capture('raw-preview-generated',legal,9.55)
    statement=text_at(result,data)
    assert statement.startswith('SELECT ') and 'id >= 2' in statement and 'customer_name' in statement
    assert 'LIKE' not in statement
    after=capture('raw-preview-escape-focus',legal+[key(9.7,'Escape')],10.35)
    check_old_grid(after)
    assert not visible(after,key='filter-sql-preview-dialog')
    field_path = nodes(after, inp)[0]['path']
    assert any(row.get('key')=='input' and row.get('focused')
               and row.get('path','').startswith(field_path+'/') for row in after['elements'])
    pointer = draft+[tap(8.75,preview)]
    assert visible(capture('raw-pointer-preview-open',pointer,9.55),key=data)
    pointer_closed = capture('raw-pointer-preview-refocus',pointer+[key(9.7,'Escape')],10.35)
    assert not visible(pointer_closed,key='filter-sql-preview-dialog') and nodes(pointer_closed,preview)[0]['focused']
    keyboard = draft+[key(8.65,'Tab')]
    button = nodes(capture('raw-preview-button-tab-focus',keyboard,8.85),preview)[0]
    assert button['focusable'] and button['focused']
    keyboard += [key(9.1,'Enter')]
    assert visible(capture('raw-button-enter-preview',keyboard,9.95),key=data)
    keyboard_closed = capture('raw-button-enter-escape-refocus',keyboard+[key(10.1,'Escape')],10.75)
    assert not visible(keyboard_closed,key='filter-sql-preview-dialog') and nodes(keyboard_closed,preview)[0]['focused']

    final=text_at(capture('structured-preview-still-applied',legal+[key(9.7,'Escape'),
        tap(10.15,structured),tap(10.5,'filter-preview-sql')],11.2),data)
    assert old==final and ' LIKE ' in final
    for title,condition in [
        ('reject-multiple','id >= 2; SELECT 1'),
        ('reject-subquery','id IN (SELECT 1)'),
        ('reject-function','abs(id) >= 2'),
        ('reject-comment','id >= 2 -- note'),
        ('reject-malformed','id ='),
    ]:
        bad=capture(title,typed(condition)+[tap(8.75,preview)],9.6)
        assert visible(bad,key='filter-sql-preview-error')
        assert not visible(bad,key=data)
        assert not nodes(bad,'filter-sql-preview-copy')[0]['focusable']
    assert sha(db)==baseline_db
    with sqlite3.connect(db.as_uri()+'?mode=ro',uri=True) as oracle:
        assert oracle.execute('SELECT customer_name FROM customers ORDER BY id').fetchall()==[
            ('fixture-ada',),('fixture-lin',)]
    receipt.update(previewSql=statement,appliedSql=old,databaseUnchanged=True)
    (out/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
