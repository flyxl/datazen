"""Stock native ordinary SQLite: Any Column typing, literal LIKE and shared SQL preview."""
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
p.add_argument('--structured-ops', action='store_true')
args = p.parse_args()
exe = args.binary.resolve(strict=True)
out = args.out.resolve()
out.mkdir(parents=True, exist_ok=False)
with tempfile.TemporaryDirectory(prefix='datazen-r41-any-column-') as d:
    root = Path(d)
    store, db = root/'profiles.json', root/'data.sqlite'
    fixture(store, db)
    with sqlite3.connect(db) as conn:
        conn.executescript("""
        CREATE TABLE typed_search (id INTEGER PRIMARY KEY, marker TEXT, subject TEXT,
            amount INTEGER, happened DATETIME, odd MYSTERY, artifact BLOB, enabled BOOLEAN,
            document JSON, identifier UUID);
        INSERT INTO typed_search VALUES
          (1,'text-hit','contains 722',10,'2025-03-01',NULL,NULL,1,NULL,NULL),
          (2,'number-hit','ordinary',722,'2025-03-01',NULL,NULL,1,NULL,NULL),
          (3,'date-hit','ordinary',10,'1722-03-01',NULL,NULL,1,NULL,NULL),
          (4,'unknown-hit','ordinary',10,'2025-03-01','found 722',NULL,1,NULL,NULL),
          (5,'excluded-hit','matches a%_bcut without the slash',10,'2025-03-01',NULL,X'373232',1,'{"note":"722"}','u722'),
          (6,'literal-hit','matches a%_b\\cut only',10,'2025-03-01',NULL,NULL,1,NULL,NULL),
          (7,'wildcard-decoy','matches aQQXb\\cut only',10,'2025-03-01',NULL,NULL,1,NULL,NULL);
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
            '--theme',args.theme,'--size','1440x900' if args.theme=='light' else '960x760',
            '--at',str(stop),'--fps','15','--realtime'],env=env,cwd=root,capture_output=True,text=True,timeout=150)
        (out/f'{name}.log').write_text(runtime.stdout+runtime.stderr)
        assert runtime.returncode==0,(name,runtime.stderr)
        receipt['cases'][name]={'screen':sha(screen),'tree':sha(tree)}
        return json.loads(tree.read_bytes())
    labels = ['text-hit','number-hit','date-hit','unknown-hit','excluded-hit','literal-hit','wildcard-decoy']
    def grid(tree, expected):
        actual = [label for label in labels if visible(tree,text=label)]
        assert actual == expected, (actual,expected)
    def key(at, name, cmd=False):
        return {'t':at,'type':'key','name':name,'cmd':cmd}
    any_mode, structured = 'filter-mode-anyColumn', 'filter-mode-structured'
    inp, apply = 'any-column-input', 'any-column-apply'
    preview, sql = 'filter-preview-sql', 'filter-sql-preview-data-text'
    base = [tap(.5,'conn-open-e2e-sqlite'),tap(3,'tree-table-typed_search'),tap(4.3,'table-filter-toggle')]
    if args.structured_ops:
        value = r'a%_b\cut'
        choose_column = base+[tap(4.8,'filter-condition-column-trigger'),tap(5.1,'option2')]
        contains = choose_column+[tap(5.45,'filter-condition-value'),type_text(5.85,value),
            tap(6.4,'filter-apply')]
        grid(capture('contains-applied',contains,7.15),['literal-hit'])
        contains_sql = text_at(capture('contains-preview',contains+[tap(7.35,preview)],8.05),sql)
        like = choose_column+[tap(5.45,'filter-condition-operator-trigger'),key(5.75,'Home')]
        like += [key(6.05 + i * .24,'Down') for i in range(7)]
        like += [key(7.85,'Enter'),tap(8.15,'filter-condition-value'),
                 type_text(8.5,"%" + value + "%"),tap(9.1,'filter-apply')]
        grid(capture('like-pattern-applied',like,9.85),['literal-hit','wildcard-decoy'])
        like_sql = text_at(capture('like-pattern-preview',like+[tap(10.05,preview)],10.75),sql)
        with sqlite3.connect(db.as_uri()+'?mode=ro',uri=True) as oracle:
            assert [r[0] for r in oracle.execute(contains_sql)]==[6],contains_sql
            assert [r[0] for r in oracle.execute(like_sql)]==[6,7],like_sql
        assert ' ESCAPE ' in contains_sql and ' ESCAPE ' not in like_sql
        receipt.update(containsSql=contains_sql,likeSql=like_sql)
        (out/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
        raise SystemExit(0)
    empty = base+[tap(4.85,any_mode)]
    pane = capture('empty-any-column',empty,5.4)
    assert not nodes(pane,apply)[0]['focusable']
    assert '6 column(s); 4 skipped' in text_at(pane,'any-column-scope')
    assert visible(pane,key='filter-mode-rawSql') and not visible(pane,key='raw-where-apply')
    first = empty+[tap(5.6,inp),type_text(5.95,'722')]
    grid(capture('first-draft',first,6.35),labels)
    initial_sql = text_at(capture('pre-apply-sql',first+[tap(6.6,structured),tap(6.95,preview)],7.6),sql)
    assert ' WHERE ' not in initial_sql.upper(), initial_sql
    first_apply = first+[key(6.6,'Enter')]
    grid(capture('applied-typed-scope',first_apply,7.4),labels[:4])
    a = text_at(capture('applied-typed-sql',first_apply+[tap(7.65,structured),tap(8.05,preview)],8.7),sql)
    draft = first_apply+[tap(7.65,inp),key(7.95,'a',True),type_text(8.2,r'  a%_b\cut  ')]
    grid(capture('second-draft',draft,8.7),labels[:4])
    b = text_at(capture('second-draft-old-sql',draft+[tap(8.95,structured),tap(9.3,preview)],9.95),sql)
    assert a == b
    literal_apply = draft+[tap(8.95,apply)]
    grid(capture('literal-applied',literal_apply,9.75),['literal-hit'])
    c = text_at(capture('literal-preview',literal_apply+[tap(10,structured),tap(10.35,preview)],11.0),sql)
    with sqlite3.connect(db.as_uri()+'?mode=ro',uri=True) as oracle:
        assert [row[0] for row in oracle.execute(a)] == [1,2,3,4],a
        assert [row[0] for row in oracle.execute(c)] == [6],c
        where = c.partition(' WHERE ')[2].partition(' ORDER BY ')[0]
        for name in ('id','marker','subject','amount','happened','odd'): assert f'"{name}" LIKE ' in where,where
        for name in ('artifact','enabled','document','identifier'): assert f'"{name}" LIKE ' not in where,where
        assert ' ESCAPE ' in where and 'a%_b' not in where,where
    clear = capture('clear-and-reset-mode',literal_apply+[tap(10,'filter-clear')],10.8)
    grid(clear,labels)
    assert not visible(clear,key='filter-any-column-pane')
    receipt.update(typedSql=a,literalSql=c)
    (out/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
