"""Installed CLI handoff, isolated state, no model endpoint."""
import os, pathlib, subprocess, tempfile, json, shutil, sys, secrets
from pathlib import Path

def cli(*args):
    return subprocess.check_output(args, text=True, timeout=20).strip()

code = shutil.which('pbraincode')
assert code and shutil.which('pbrain'), 'install both clients with pbrain v1'
assert 'bs protocol' in cli('bs','--help')
assert json.loads(cli('bs','protocol'))['version']==1
with tempfile.TemporaryDirectory() as tmp:
    base=Path(tmp)
    root=base/'project'
    root.mkdir()
    os.chdir(root)
    os.environ.update(HOME=tmp, OMARCHYCODE_HOME=str(base/'app'), BS_TRACE='off', BS_REVIEW='off', BS_COLD='1')
    for key in ['XDG_STATE_HOME','XDG_DATA_HOME','XDG_CONFIG_HOME','XDG_CACHE_HOME','PBRAIN_HOME']:
        os.environ.pop(key,None)
    helper=base/'counter.py'
    helper.write_text("""import sys,pathlib
with open('calls','a') as log: log.write('called\\n')
name=sys.stdin.read().strip().split()[-1]
print(len(pathlib.Path(name).read_text().splitlines()))
""")
    cli(code,'provider','Counter',sys.executable,str(helper))
    thread=cli(code,'new','1','Counter')
    def brain(op,*args):
        return json.loads(cli(code,'brain',op,thread,*args,'--consent'))
    for name,n in [('a.txt',3),('b.txt',2)]:
        Path(name).write_text('line\n'*n)
        cli(code,'send',thread,'count lines in '+name)
        brain('observe','lines',name)
    n=10+secrets.randbelow(100)
    Path('fresh.txt').write_text('hello\n'*n)
    assert cli('bs','do','--','how many lines in fresh.txt?')==str(n)
    assert Path('calls').read_text().splitlines()==['called','called']
    for name,n in [('first.txt',3),('second.txt',7)]:
        Path(name).write_text('a'*n)
        cli('bs','pbrain','observe','bytes',name,str(n),'--consent')
    r=brain('run','count bytes in fresh.txt')
    assert r['text']==str(Path('fresh.txt').stat().st_size) and r['inference']==r['tokens']==0,r
    assert Path('calls').read_text().splitlines()==['called','called']
    print('Both directions passed with a fresh argument, changed wording and no additional provider calls.')
