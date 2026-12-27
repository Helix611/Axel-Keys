"""Synthetic tests only. Do not open the X display or change the keyboard."""
import argparse,json,sys,subprocess,collections,hashlib,random,re,struct
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent))
from benchmark import run,batch
from layout import choose

en="qwertyuiop[]asdfghjkl;'zxcvbnm,."
ru='йцукенгшщзхъфывапролджэячсмитьбю'
translate=str.maketrans(en+ru,ru+en)

def samples(dev):
    # Two directions, no domain-like tokens; only words representable by the adapter.
    for lang,n,word,expected in batch(dev):
        if n>3:continue
        raw=word.translate(translate)
        if re.fullmatch(r"[а-я]+|\[?[a-z]+(?:[,;'][a-z]+){0,2}",raw):
            yield ('us' if lang=='en' else 'ru'),n,raw,expected

def everyday():
    # Separate population: shorter words used in ordinary text. One deletion,
    # transposition, duplicate, or neighbour key; ambiguity is intentionally kept.
    data=(run.BASE/'compact.bin').read_bytes()
    def section(i):
        off,n=struct.unpack_from('<QQ',data,8+16*i);return data[off:off+n]
    words,offsets,flags,freq,rank,marks=map(section,(1,2,3,4,5,17))
    offsets=memoryview(offsets).cast('I');rank=memoryview(rank).cast('I')
    pool={'ru':[],'us':[]}
    for i,pos in enumerate(rank):
        if marks[i]&7!=2 or flags[pos]&3:continue
        word=words[offsets[i]:offsets[i+1]].decode()
        if re.fullmatch('[a-z]{5,9}|[а-я]{5,9}',word):
            pool['us' if word.isascii() else 'ru'].append((freq[pos],word))
    for lang,abc in [('ru',ru),('us','qwertyuiopasdfghjklzxcvbnm')]:
        rng=random.Random('Axel-short-layout-v1-'+lang);n=0
        for _,want in sorted(pool[lang],reverse=True):
            if not want.translate(translate).isalpha():continue
            i=rng.randrange(len(want)-1);w=list(want);k=rng.randrange(4)
            if k==0:del w[i]
            elif k==1:w.insert(i,w[i])
            elif k==2 and w[i]!=w[i+1]:w[i],w[i+1]=w[i+1],w[i]
            else:w[i]=abc[(abc.index(w[i])+rng.choice((-1,1)))%len(abc)]
            noise=''.join(w);raw=noise.translate(translate)
            if not raw.isalpha():continue
            yield lang,'clean',want,want
            yield lang,'typo',noise,want
            yield lang,'layout',want.translate(translate),want
            yield lang,'both',raw,want
            n+=1
            if n==1500:break
        assert n==1500

def mixed():
    # Use ordinary words from trainer passages, not the model's frequency list.
    # Test both lookalikes and physical keys, including first/last positions.
    visual=str.maketrans('aceopxykmtbасеорхукмтв','асеорхукмтвaceopxykmtb')
    pools={'ru':set(),'us':set()}
    for line in (run.BASE/'gui/assets/texts.tsv').read_text().splitlines():
        for word in line.split('\t')[-1].split():
            if re.fullmatch(r'[а-яё]{5,16}|[a-z]{5,16}',word):
                pools['us' if word.isascii() else 'ru'].add(word)
    for lang,pool in pools.items():
        rng=random.Random('Axel-mix-trainer-v1-'+lang)
        words=sorted(pool);rng.shuffle(words)
        count=0
        for word in words:
            keys=[i for i,c in enumerate(word) if c.translate(translate).isalpha() and c.translate(translate)!=c]
            looks=[i for i,c in enumerate(word) if c.translate(visual)!=c]
            if not keys or not looks:continue
            yield lang,'clean',word,word
            for tag,indices,table in [('physical',keys,translate),('visual',looks,visual)]:
                i=rng.choice(indices)
                yield lang,tag,word[:i]+word[i].translate(table)+word[i+1:],word
            count+=1
            if count==1500:break
        assert count==1500

def bench(path,dev,short,mix=False):
    rows=list(mixed() if mix else everyday() if short else samples(dev))
    cmd=run.command();cmd[cmd.index(run.BASE/'axel-linux')]=path.resolve()
    counts=collections.defaultdict(lambda:[0,0,0])
    with subprocess.Popen(cmd,stdin=-1,stdout=-1) as p:
        assert p.stdout.readline()==b'READY\n'
        for lang,n,w,want in rows:
            p.stdin.write((json.dumps(dict(ctx='',word=w,start=False,options='@060111011011111101010'))+'\n').encode());p.stdin.flush()
            result=json.loads(p.stdout.readline())
            local=mix or n in ('clean','typo')
            good=(result[3]==(None if local else lang) and result[1].replace('ё','е')==want.replace('ё','е')) if result else w==want
            k=0 if good else 1 if not result else 2
            for key in ([lang+str(n),str(n)] if short or mix else [lang+str(n),str(n),'typos' if n else 'layout']):counts[key][k]+=1
            if local and result and result[3]:counts['unexpected_layout_on_'+n][2]+=1
        p.stdin.close();assert p.wait(timeout=5)==0
    print(json.dumps(dict(sha256=hashlib.sha256(path.read_bytes()).hexdigest(),sample=hashlib.sha256(json.dumps(rows).encode()).hexdigest(),cases=len(rows),fields=['correct_with_group','skipped','wrong'],scores=counts)))

def check():
    from bridge import Channel
    c=Channel();c.ready=c.receive(4)=='READY';assert c.ready
    try:
        for amount in (25,60):
            c.options['boldness']=amount
            for w,expected,lang in [('ghtdtn','привет','ru'),('ghbdn','привет','ru'),('ghdbtn!','привет!','ru'),
                   ('рудщ','hello','us'),('рудддщ','hello','us'),('цкщдв','world','us'),('сщкусешщт','correction','us'),
                   ('Ghtdtn,','Привет,','ru'),('hfcrlflrf','раскладка','ru'),('fdnjrjhtrn','автокоррект','ru'),('руддщ...','hello...','us'),
                   ('ghbdtn?!','привет?!','ru'),('руддщ:','hello:','us'),('vbh,','мир,','ru'),(',eltn?','будет?','ru'),
                   (';bpym','жизнь','ru'),('hf,jfnm','работать','ru'),('[jhij','хорошо','ru')]:
                got=c.ask('',w);assert got==(w,expected,lang),(amount,w,expected,got)
        for w in ('Hello','привет','github.com','https://ghtdtn','user@ghbdtn.com','СПб','API','my_ghtdtn','UNIX','Bluetooth','legth','внутпь','доьлше'):
            got=c.ask('',w);assert not got or not got[2],(w,got)
        c.options.update(capitals=False,boldness=60)
        for word,want,lang in [('сиьаня','сильная',None),('exetnt','extent',None),('heprt','heart',None),
                               ('yjuj','много','ru'),('Cовместимость','Совместимость',None),('motheкhood','motherhood',None)]:
            assert c.ask('',word)==(word,want,lang),word
        for word in ('Vesktop','Pабота','user@preеends.test','/tmp/preеends'):
            assert c.ask('',word) is None,word
        for opt in ('layout','typos'):
            c.options[opt]=False
            got=c.ask('','ghtdtn');assert not got or got[1]!='привет'
            c.options[opt]=True
        assert choose(['ru','gb'],0,'us',None)==1
        assert choose(['us','ru','ru'],0,'ru',2)==2
        assert choose(['us','ru','ru'],2,'ru',1) is None
        assert choose(['us','ru','fr'],2,'us',None) is None
        print('Layout, typos, punctuation, language selection and safeguards: OK')
    finally:c.stop()

if __name__=='__main__':
    ap=argparse.ArgumentParser();ap.add_argument('--bench',action='store_true');ap.add_argument('--dev',action='store_true')
    group=ap.add_mutually_exclusive_group();group.add_argument('--short',action='store_true');group.add_argument('--mixed',action='store_true')
    ap.add_argument('--binary',type=Path,default=run.BASE/'axel-linux');args=ap.parse_args()
    if args.bench:bench(args.binary,args.dev,args.short,args.mixed)
    else:check()
