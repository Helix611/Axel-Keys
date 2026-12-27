"""Local adapter regression tests. No desktop, IBus activation or user data."""
import sys
from pathlib import Path
root = Path(__file__).resolve().parent
sys.path.insert(0, str(root))
import bridge

def main():
    bridge.SETTINGS = root / 'unused-test-pref'
    c = bridge.Channel()
    try:
        c.ready = c.receive(6) == 'READY'
        assert c.ready
        def output(w):
            fix = c.ask('', w)
            assert c.ready and not c.pending, w
            return fix[1] if fix else w
        pairs = [
            ('прододжай','продолжай'), ('совершенствоыать','совершенствовать'),
            ('автокорект','автокоррект'),
            ('пргрмирвание','программирование'), ('пажалутса','пожалуйста'),
            ('autocorect','autocorrect'),
            ('здрастувйте','здравствуйте'), ('авткорректу','автокорректу'),
            ('оптмзацию','оптимизацию'),
            ('интефрейса','интерфейса'),
            ('бессоница','бессонница'), ('щастья','счастья'),
            ('землетресение','землетрясение'), ('однокласника','одноклассника'),
            ('acomodation','accommodation'), ('pronounciation','pronunciation'),
            ('recomendation','recommendation'), ('embarasing','embarrassing'),
        ]
        for level in (25,60):
            c.options['boldness'] = level
            for a,b in pairs:
                result=output(a)
                assert result==b,(level,a,result,b)
            for word in ['неисходная','ландшафтик','микросервис','автодополнение','systemd',
                         'unwhitewashed','revealments','фризит','фризы','гераниума','подпарывает',
                         'автокоррекция','example.org','https://example.org','a_bcd','e@mail.test']:
                assert output(word)==word,(level,word)
        for context,word,expected in [
                ('он ','учиться','учиться'),('он хочет ','учится','учиться'),
                ('ему может не ','понравится','понравится'),('мне не ','нравиться!','нравится!'),
                ('он будет ','учиться','учиться'),('ему может не ','понравиться','понравиться'),
                ('может мне ','нравиться','нравиться'),('она ','торопится','торопится'),
                ('ли она ему ','жениться','жениться')]:
            fix=c.ask(context,word)
            assert not c.pending and c.ready
            assert (fix[1] if fix else word)==expected,(context,word,fix)
        c.options['typos']=False
        assert output('автокорект')=='автокорект'
        assert output('щастье')=='щастье'
        c.options['typos']=True
        c.index_lists({'own':[], 'banned':['автокоррект*']})
        assert output('автокорект')!='автокоррект'
        c.index_lists({'own':['щастье','ocured'], 'banned':['бессонниц*']})
        assert output('щастье')=='щастье' and output('ocured')=='ocured'
        assert output('бессоница')!='бессонница'
        print('Multi-error recovery and safeguards OK (25%, 60%, disabled, custom lists)')
    finally:
        c.stop()

def corpus():
    """Score public, locally supplied corpora. No prompts, examples or per-word logs."""
    import argparse, difflib, hashlib, json, re, subprocess
    import run
    parser=argparse.ArgumentParser()
    parser.add_argument('--ruspell',type=Path,required=True)
    parser.add_argument('--norvig',type=Path,nargs='+',required=True)
    parser.add_argument('--baseline',type=Path)
    args=parser.parse_args()

    def tokens(s):return re.findall('[а-яёa-z]+',s.lower())
    def canon(s):return ' '.join(tokens(s)).replace('ё','е')
    def cases():
        for path in args.norvig:
            with path.open(encoding='utf8') as source:
                for line in source:
                    if not line.strip():continue
                    target,errors=line.split(':')
                    for word in errors.split():yield 'en','',word,target
        with args.ruspell.open(encoding='utf8') as source:
            for line in source:
                pair=json.loads(line)
                a,b=tokens(pair['source']),tokens(pair['correction'])
                for op,i,j,u,v in difflib.SequenceMatcher(None,a,b,autojunk=False).get_opcodes():
                    if op!='equal' and not (op=='replace' and j-i==v-u==1):continue
                    for k in range(j-i):
                        word,target=a[i+k],b[u+k]
                        if not all(re.fullmatch('[а-яё]{1,34}',w) for w in (word,target)):continue
                        ctx=' '.join(a[max(0,i+k-3):i+k]);ctx+=' ' if ctx else ''
                        clean=canon(word)==canon(target)
                        yield ('control' if clean else 'ru'),ctx,word,target

    def score(binary,rows):
        command=run.command();command[command.index(root/'axel-linux')]=binary.resolve(strict=True)
        payload=b''.join((json.dumps(dict(word=w,ctx=c,start=False,suggest=False,
                     options='@060111011011111101010'),ensure_ascii=False)+'\n').encode()
                     for _,c,w,_ in rows)
        result=subprocess.run(command,input=payload,stdout=subprocess.PIPE,check=True,timeout=300)
        replies=result.stdout.splitlines()
        if replies[:1]!=[b'READY'] or len(replies)!=len(rows)+1:raise RuntimeError('Incomplete response')
        counts={}
        for (kind,c,w,t),reply in zip(rows,replies[1:]):
            fix=json.loads(reply)
            full=c[:len(c)-fix[0]]+fix[1] if fix else c+w
            # A second look can correct a previous typo, leaving this token intact.
            previous_only=(kind=='control' and fix and fix[0]>0 and canon(full).endswith(' '+canon(w))
                           and len(tokens(full))==len(tokens(c+w)))
            outcome=0 if previous_only or canon(full)==canon(c+t) else (1 if canon(full)==canon(c+w) else 2)
            part='dev' if hashlib.sha256(('Real2'+t).encode()).digest()[0]%2==0 else 'check'
            counts.setdefault(part+'_'+kind,[0,0,0])[outcome]+=1
        return counts

    rows=list(cases())
    if args.baseline:print('baseline',score(args.baseline,rows))
    print('current',score(root/'axel-linux',rows))

if __name__=='__main__':
    if len(sys.argv)>1:corpus()
    else:main()
