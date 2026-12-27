"""Offline exercise of the original trainer, persistence and rollback."""
from pathlib import Path
import sys,subprocess,tempfile
sys.path.insert(0,str(Path(__file__).resolve().parent))
import learning as l

texts=['завтра утром мы поедем в магазин за продуктами',
       'вчера вечером мы ходили на прогулку в парк',
       'доброе утро сегодня прекрасная погода для прогулки',
       'ночью было очень холодно и пошел снег']
rows=list(dict.fromkeys(' '.join(t.split()[:i])+' \t!'+w[:j]
                      for t in texts for i,w in enumerate(t.split()) if i for j in range(len(w))))

def predict(layer):
    data=(b'#layer\n'+layer if layer else b'')+('\n'.join(rows)+'\n').encode()
    out=subprocess.check_output(l.command(),input=data,timeout=8).decode().splitlines()
    head=['READY','LAYER'] if layer else ['READY']
    assert out[:len(head)]==head and len(out)==len(head)+len(rows)
    return dict(zip(rows,out[len(head):]))

baseline=predict(None)
assert l.train(l.prepare('одна короткая фраза'))[0] is None
batch=l.prepare('\n'.join(texts*6))
layer,count=l.train(batch)
assert layer and count>0
new=predict(layer)
assert new['доброе утро сегодня прекрасная \t!']=='погода'
assert new['завтра утром мы поедем в \t!ма']=='газин'
assert baseline!=new
with tempfile.TemporaryDirectory() as folder:
    path=Path(folder)/'suggestions.layer'
    l.save(path,layer)
    assert path.stat().st_mode&0o777==0o600 and all(t.encode() not in path.read_bytes() for t in texts)
    assert predict(l.read(path))==new
    updated,_=l.train(batch,l.read(path));assert updated and updated!=layer
    l.save(path,updated);assert l.read(path.with_suffix('.prev'))==layer
    l.save(path,None);assert predict(l.read(path))==baseline
    assert l.read(path.with_suffix('.prev'))==updated
    bad=Path(folder)/'invalid';bad.write_bytes(path.read_bytes()[:-1])
    try:l.read(bad)
    except ValueError:pass
    else:raise AssertionError('checksum')
print('Predictions restored:',len(rows),'changed:',sum(new[k]!=baseline[k] for k in rows),'rollback OK')
