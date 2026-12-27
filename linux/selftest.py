"""Replay synthetic test vectors from the original 1.7.4 test field."""
import sys
from pathlib import Path
import json
import subprocess
sys.path.insert(0,str(Path(__file__).resolve().parent))
from run import BASE,command

options=json.loads((BASE/'defaults.json').read_text())['options']
def flags(caps):
    settings=dict(options,capitals=caps)
    return '@025'+''.join(str(int(v)) for v in list(settings.values())[1:])

for name,mode in [('cases',flags(False)),('caps',flags(True)),('suggest','!'),('next','!')]:
    rows=json.loads((BASE/(name+'.json')).read_text())
    data=''.join(c.replace('\n','\r')+'\t'+mode+w+'\n' for c,w,r in rows)
    p=subprocess.run(command(),input=data.encode(),capture_output=True,timeout=8,check=True)
    got=p.stdout.decode().splitlines()
    if not rows or got!=['READY']+[r for c,w,r in rows]:
        raise SystemExit('Ошибка: '+name)
    print(name,len(rows),'OK')
