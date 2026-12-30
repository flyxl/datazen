"""Run in a DataZen source checkout with Python 3.9+, Cargo, Git and tar."""
from pathlib import Path
import subprocess as sp
import tempfile
import re
import os

tool = Path(__file__).resolve().parent
root = Path(sp.check_output(['git', 'rev-parse', '--show-toplevel'], text=True).strip())
os.chdir(root)
base = '3ce27c4cf1d84862002c5a81d0bbaa983931fa4a'
crates = ['datazen-ui', 'datazen-ui-api', 'datazen-rune-host']
def git(*args):
    return sp.check_output(['git', *args])

def changed_sources():
    diff = git('diff','--no-renames','--name-only','-z',base,'--','crates/')
    other = git('ls-files','--others','--exclude-standard','-z','--','crates/')
    for entry in sorted(set((diff+other).split(b'\0'))):
        path = Path(os.fsdecode(entry))
        if path.suffix == '.rs' and 'src' in path.parts and path.parts[1] not in crates:
            yield path

def main(work):
    target = work / 'build'
    sp.run(['cargo','build','--locked','--quiet','--manifest-path',tool/'Cargo.toml',
            '--target-dir',target],check=True)
    exe = target / 'debug' / ('rune-loc.exe' if os.name == 'nt' else 'rune-loc')
    def count(old,new):
        output=sp.check_output([exe,old,new],text=True)
        totals=re.search(r'Total (\d+) ->\s+(\d+)',output)
        return output,int(totals[1]),int(totals[2])
    snapshot=work/'snapshot'
    snapshot.mkdir()
    data=git('archive',base,'--',*[f'crates/{c}/src' for c in crates])
    sp.run(['tar','-xf','-','-C',snapshot],input=data,check=True)
    raw,initial,now=count(snapshot,root)
    print('Baseline',base)
    print(raw.split('Target <=')[0].strip())
    old, new = work/'outside-before', work/'outside-now'
    for side in (old,new):
        for crate in crates:
            (side/'crates'/crate/'src').mkdir(parents=True)
    baseline=set(git('ls-tree','-r','--name-only','-z',base,'--','crates/').split(b'\0'))
    for path in changed_sources():
        sandbox_path=Path('crates/datazen-ui/src')/path
        if os.fsencode(path.as_posix()) in baseline:
            out=old/sandbox_path
            out.parent.mkdir(parents=True,exist_ok=True)
            out.write_bytes(git('show',base+':'+path.as_posix()))
        if path.is_file() and not path.is_symlink():
            out=new/sandbox_path
            out.parent.mkdir(parents=True,exist_ok=True)
            out.write_bytes(path.read_bytes())
    _,before,after=count(old,new)
    total=now+after-before
    cap=(initial-1)//2
    print(f'Other changed Rust sources {before} -> {after} ({after-before:+})')
    print(f'Adjusted {total}, removed {initial-total} ({100*(initial-total)/initial:.3f}%)')
    print(f'Limit {cap}, remaining {max(0,now-cap,total-cap)}')

with tempfile.TemporaryDirectory() as tmp:
    main(Path(tmp))
