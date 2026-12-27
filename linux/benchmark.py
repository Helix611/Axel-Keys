"""Paired, reproducible synthetic spelling benchmark. No user files or text."""
import argparse, collections, hashlib, json, random, re, statistics, struct, subprocess, sys, time
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent))
import run

def distance(a,b):
    last=list(range(len(b)+1)); older=None
    for i,c in enumerate(a,1):
        row=[i]
        for j,d in enumerate(b,1):
            z=min(last[j]+1,row[-1]+1,last[j-1]+int(c!=d))
            if i>1 and j>1 and c==b[j-2] and d==a[i-2]:z=min(z,older[j-2]+1)
            row.append(z)
        older,last=last,row
    return last[-1]

def batch(dev):
    data=(run.BASE/'compact.bin').read_bytes()
    assert data[:8]==b'AXELKEY2'
    def section(i):
        a,n=struct.unpack_from('<QQ',data,8+16*i);return data[a:a+n]
    words,offsets,flags,freq,rank,marks=map(section,(1,2,3,4,5,17))
    offsets=memoryview(offsets).cast('I');rank=memoryview(rank).cast('I')
    exclude=set(re.findall('[а-яёa-z]+',(run.BASE/'gui/assets/texts.tsv').read_text().lower()))
    pool={'ru':[],'en':[]}
    for i,pos in enumerate(rank):
        if marks[i]&7!=2 or flags[pos]&3:continue
        w=words[offsets[i]:offsets[i+1]].decode()
        if not 10<=len(w)<=16 or w in exclude:continue
        lang='en' if w.isascii() else 'ru'
        if re.fullmatch('[a-z]+' if lang=='en' else '[а-я]+',w):pool[lang].append((freq[pos],w))
    for lang,abc in [('ru','йцукенгшщзхъфывапролджэячсмитьбю'),('en','qwertyuiopasdfghjklzxcvbnm')]:
        entries=sorted(pool[lang],reverse=True)[:5500]
        random.Random('Axel-2026-split-'+lang).shuffle(entries)
        sample=entries[:250] if dev else entries[250:2250]
        assert len(sample)==(250 if dev else 2000)
        for _,want in sample:
            yield lang,0,want,want
            rng=random.Random('Axel-2026-err-'+want)
            for n in range(1,6):
                for attempt in range(200):
                    a=list(want)
                    for i in sorted(rng.sample(range(len(a)),n),reverse=True):
                        k=rng.randrange(6)
                        if k==0:del a[i]
                        elif k==1:a.insert(i,a[i])
                        elif k==2:a.insert(i,rng.choice(abc))
                        elif k==3 and i+1<len(a):a[i],a[i+1]=a[i+1],a[i]
                        elif k==4:a[i]=abc[(abc.index(a[i])+rng.choice((-1,1)))%len(abc)]
                        else:a[i]=rng.choice(abc)
                    if distance(a,want)==n:break
                else:raise RuntimeError('generation failed')
                yield lang,n,''.join(a),want

def bench(exe,rows,details):
    cmd=run.command();cmd[cmd.index(run.BASE/'axel-linux')]=exe.resolve()
    p=subprocess.Popen(cmd,stdin=-1,stdout=-1)
    hits=collections.defaultdict(lambda:[0,0,0]);times=[]
    try:
        assert p.stdout.readline()==b'READY\n'
        for lang,n,w,want in rows:
            msg=(json.dumps(dict(ctx='',word=w,start=False,options='@060111011011111101010'))+'\n').encode()
            start=time.perf_counter();p.stdin.write(msg);p.stdin.flush();reply=json.loads(p.stdout.readline());times.append((time.perf_counter()-start)*1000)
            result=reply[1] if reply else w
            if details:print(n,w,want,result,file=sys.stderr)
            k=0 if result==want else 1 if result==w else 2
            for key in (lang+str(n),str(n),'typos' if n else 'correct'):hits[key][k]+=1
        p.stdin.close();assert p.wait(timeout=10)==0
    finally:
        if p.poll() is None:p.kill();p.wait()
    return dict(sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),cases=len(rows),
        sample=hashlib.sha256(json.dumps(rows).encode()).hexdigest(),fields=['correct','skipped','wrong'],scores=hits,
        ms=[round(x,3) for x in (statistics.median(times),sorted(times)[int(len(times)*.95)],max(times))])

if __name__=='__main__':
    ap=argparse.ArgumentParser();ap.add_argument('--dev',action='store_true');ap.add_argument('--details',action='store_true')
    ap.add_argument('--binary',type=Path,default=run.BASE/'axel-linux');args=ap.parse_args()
    print(json.dumps(bench(args.binary,list(batch(args.dev)),args.details)))
