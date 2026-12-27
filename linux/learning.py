"""Manually supplied examples only. No keyboard or clipboard access here."""
import hashlib, math, os, select, struct, subprocess, tempfile, time
from run import command

MAGIC=b'AxelKeys-174-744aab73-f32\n'
SIZE=8192*4

def validate(data):
    if len(data)!=SIZE or any(not math.isfinite(v) or abs(v)>1000 for v, in struct.iter_unpack('<f',data)):
        raise ValueError('layer')
    return data

def read(path):
    if not path.exists():return None
    with path.open('rb') as f:blob=f.read(len(MAGIC)+33+SIZE)
    data=blob[len(MAGIC)+32:]
    if blob!=MAGIC+hashlib.sha256(data).digest()+data:raise ValueError('layer checksum')
    return validate(data) if data else None

def store(path,data):
    data=validate(data) if data is not None else b''
    blob=MAGIC+hashlib.sha256(data).digest()+data
    with tempfile.NamedTemporaryFile(dir=path.parent,delete=False) as f:
        f.write(blob);f.flush();os.fsync(f.fileno())
    os.replace(f.name,path)

def save(path,data):
    old=read(path)
    if old is not None:store(path.with_suffix('.prev'),old)
    store(path,data)

def install(channel,data):
    if data is None:return
    # The pipe can be smaller than the layer. Never wait forever on a stopped engine.
    view=memoryview(b'#layer\n'+validate(data));pipe=channel.proc.stdin
    end=time.monotonic()+3
    while view:
        if not select.select([],[pipe],[],max(0,end-time.monotonic()))[1]:raise TimeoutError
        view=view[os.write(pipe.fileno(),view[:4096]):]
    if channel.receive(2)!='LAYER':raise OSError('layer')

def prepare(text):
    lines=[' '.join(t.split()).encode() for t in text.splitlines() if t.strip()]
    if not lines or len(lines)>200 or any(len(t)>1024 or b'\0' in t for t in lines) or sum(map(len,lines))>32768:
        raise ValueError('examples')
    return b'#train\n'+struct.pack('<I',len(lines))+b''.join(struct.pack('<I',len(t))+t for t in lines)

def train(batch,old=None):
    prefix=b'#layer\n'+validate(old) if old is not None else b''
    header=b'READY\n'+(b'LAYER\n' if prefix else b'')
    result=subprocess.run(command(),input=prefix+batch,stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL,timeout=60,check=True).stdout
    if not result.startswith(header):raise ValueError('startup')
    row,sep,raw=result[len(header):].partition(b'\n')
    tag,status,count=row.split()
    if not sep or tag!=b'TRAIN' or status not in (b'0',b'1'):raise ValueError('training')
    return (validate(raw) if status==b'1' else None),int(count)
