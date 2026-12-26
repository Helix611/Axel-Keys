import re,collections,subprocess,sys
voc={l.split('\t')[0]:int(l.split('\t')[1]) for l in open('train/out/final/vocab.tsv',encoding='utf-8')}
val={l.strip() for l in open('train/out/final/valid.txt',encoding='utf-8')}
for s in sys.argv[2:]:
    t=subprocess.run([sys.executable,'train/score.py',sys.argv[1],s,'SHOW=miss','N=3000'],capture_output=True,text=True,encoding='utf-8').stdout.splitlines()
    print('==',t[0]); c=collections.Counter(); ex=collections.defaultdict(list)
    for l in t[1:]:
        m=re.search(r'\| (.+?) -> (.+)$',l)
        if not m: continue
        x=l.split('  |')[0].split(); x=re.sub(r"^\W+|\W+$","",x[-1]) if x else ''; w=x.lower().replace('ё','е'); out=m.group(2).strip()
        k=('vocab ' if w in voc else '')+('valid' if w in val else 'unknown')+(' kept' if out.lower().replace('ё','е')==w else ' wrong')
        c[k]+=1; ex[k].append(f"{x}>{m.group(1)}"+(f"({voc[w]})" if w in voc else '')+('' if 'kept' in k else f"[{out}]"))
    for k,n in c.most_common(): print(n,k,' '.join(ex[k][::max(1,len(ex[k])//45)][:45]))
