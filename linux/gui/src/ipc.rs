//! Local request/response protocol, compatible with screen.py. No direct system input.
use crate::{*,store::*,ui::{Events,Ui},pages::{Page,Pages}};
use std::{io::{self,BufRead,Read,Write},time::Instant};
mod easel;
mod settings;
use easel::Easel;
const W:usize=1080;
const H:usize=740;
/// The picture both processes see: the shell made the file and hands it over as an open number.
fn shared_picture(fd:i32)->io::Result<&'static mut [u32]> {
    unsafe extern "C" {fn mmap(at:*mut u8,size:usize,prot:i32,flags:i32,fd:i32,from:i64)->*mut u8;}
    // Read and write, shared.
    let p=unsafe {mmap(std::ptr::null_mut(),W*H*4,3,1,fd,0)};
    if p as isize==-1 || p.is_null() {return Err(io::Error::last_os_error());}
    Ok(unsafe {std::slice::from_raw_parts_mut(p.cast(),W*H)})
}
const MAX_DRILL:usize=16<<20;
fn invalid()->io::Error {io::Error::new(io::ErrorKind::InvalidData,"invalid UI packet")}
fn size(r:&mut impl Read,max:usize)->io::Result<usize>{
    let mut n=[0;4];r.read_exact(&mut n)?;
    let n=u32::from_le_bytes(n) as usize;
    if n>max {return Err(invalid())} Ok(n)
}
fn bytes(r:&mut impl Read,max:usize)->io::Result<Vec<u8>> {
    let mut data=vec![0;size(r,max)?];r.read_exact(&mut data)?; Ok(data)
}
fn put(w:&mut impl Write, data:&[u8])->io::Result<()> {
    w.write_all(&(data.len() as u32).to_le_bytes())?; w.write_all(data)
}
pub fn paste()->io::Result<String> {
    let mut out=io::stdout().lock();out.write_all(&u32::MAX.to_le_bytes())?;out.flush()?;
    String::from_utf8(bytes(&mut io::stdin().lock(),40000)?).map_err(|_|invalid())
}
static CARDS:AtomicBool=AtomicBool::new(false);
pub static ACTION:std::sync::atomic::AtomicU8=std::sync::atomic::AtomicU8::new(0);
pub static INPUT:AtomicBool=AtomicBool::new(false);
pub static MEMORY:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
pub fn action(id:u8){ACTION.store(id,Relaxed);}
pub fn copy_card(c:&fx::Canvas)->bool {
    if !CARDS.load(Relaxed) {return false;}
    let mut w=io::stdout().lock();
    w.write_all(&0xfffffffeu32.to_le_bytes()).and_then(|_|put(&mut w,bytemuck::cast_slice(&c.bytes()))).and_then(|_|w.flush()).is_ok()
}
fn request()->io::Result<Option<[i32;5]>> {
    let mut line=String::new();
    if io::stdin().lock().take(128).read_line(&mut line)?==0 {return Ok(None);}
    if !line.ends_with('\n') {return Err(invalid());}
    let mut fields=line.split_whitespace();let mut result=[0;5];
    for i in &mut result {*i=fields.next().ok_or_else(invalid)?.parse().map_err(|_|invalid())?;}
    if fields.next().is_some(){return Err(invalid());} Ok(Some(result))
}
fn key(e:&mut Events,k:i32) {
    let code=k.unsigned_abs();
    let (mods,vk)=if (-8191..=-4096).contains(&k) {(((code>>8)&15) as u8,code&255)} else {(0,code)};
    if vk==27 {e.escape=true;}
    else if hotkey::RECORDING.load(Relaxed) {
        if k<0 && (1..=255).contains(&vk) { e.chord=Some((mods,vk as u16)); }
    } else if k==6 || k<0 && mods==2 && vk==70 {e.find=true;}
    else if k==-38 {e.arrows=-1;}
    else if k==-40 {e.arrows=1;}
    else if k>0 && let Some(c)=char::from_u32(k as u32) {
        typing::stamp(c);e.chars.push(c);
    }
}
fn setup(s:Settings)->io::Result<()> {
    set_lang(s.lang);
    let model=std::fs::read("/compact.bin")?;
    let mut engine=engine::Engine::open(Box::leak(model.into_boxed_slice())).ok_or_else(invalid)?;
    engine.set_lists(&s.lists);
    let shared=Shared { settings:s.into(),engine:engine.into(),me:Default::default(),live:Default::default(),stats:Default::default(),front:Default::default(),worker:std::sync::mpsc::channel().0 };
    SHARED.set(shared).map_err(|_|invalid())
}
fn response(ui:&mut Ui,painted:u32)->io::Result<()> {
    let f=&ui.last.quads;
    if f.is_empty() || f.len()>30000 {return Err(invalid());}
    let mut w=io::BufWriter::with_capacity(131072,io::stdout().lock());
    w.write_all(&(f.len() as u32).to_le_bytes())?;
    w.write_all(&(ui.g.dirty as u32).to_le_bytes())?;
    w.write_all(&(ui.silk as f32).to_le_bytes())?;
    w.write_all(&ui.light.to_le_bytes())?;
    w.write_all(&painted.to_le_bytes())?;
    settings::send(&mut w,&read(&shared().settings))?;
    put(&mut w,&settings::look(&read(&shared().settings)))?;
    put(&mut w,&store::take_drill())?;
    w.write_all(bytemuck::cast_slice(f))?;
    if ui.g.dirty {w.write_all(&ui.g.atlas)?;ui.g.dirty=false;}
    w.flush()
}
fn theme(s:&Settings)->f32 {
    (s.theme==Theme::Light || s.theme==Theme::System && std::env::var("AXEL_UI_THEME").as_deref()==Ok("light")) as u8 as f32
}
pub fn run()->io::Result<()> {
    let mut cfg=Settings::default();cfg.welcomed=WELCOME;
    cfg.learn=false;cfg.tune=false;
    let mut easel=None;
    for arg in std::env::args().skip(1) {match arg.as_str(){
        "config"=>cfg=settings::load(&mut io::stdin().lock())?,
        "--welcome"=>cfg.welcomed=0,
        a if a.starts_with("--picture=")=>{
            let fd=a[10..].parse().map_err(|_|invalid())?;
            easel=Some(Easel::new(shared_picture(fd)?)?);
        }
        "--cards"=>CARDS.store(true,Relaxed),
        _=>return Err(invalid()),
    }}
    let mut ui=Ui::new(gfx::Gfx::new(),1.,theme(&cfg),cfg.eco);
    setup(cfg)?;
    let mut pages=Pages::new(Page::Home);
    let mut last=Instant::now(); let mut held=false;
    while let Some([x,y,button,scroll,k])=request()? {
        match k {
            -1000 | -1003=>{
                let mut r=io::stdin().lock();let day=size(&mut r,100000)? as u32;
                if day<10000 {return Err(invalid());}
                let mut count=|| size(&mut r,u32::MAX as usize).map(|n|n as u32);
                let d=Day{ fixed:count()?,undone:count()?,completed:count()?,saved:count()?,words:if k==-1003 {count()?} else {0} };
                lock(&shared().stats).days.insert(day,d);continue;
            }
            -1001=>{store::init_drill(&bytes(&mut io::stdin().lock(),MAX_DRILL)?)?;continue;}
            -1002=>{let mut s=write(&shared().settings); s.paused=!s.paused;}
            -1004=>{
                window::FOCUSED.store(button!=0,Relaxed);
                window::LARGE.store(x!=0,Relaxed);
                window::LIGHTENED.store(y!=0,Relaxed);continue;
            }
            -1007=>{
                let mut r=io::stdin().lock();
                let (w,h)=(size(&mut r,4096)?,size(&mut r,4096)?);
                let data=bytes(&mut r,2048*2048*4)?;
                if let Some(e)=&mut easel {e.photo(w,h,data);}
                continue;
            }
            -1008=>{viewfile::read(&bytes(&mut io::stdin().lock(),views::FILE_MOST as usize)?);continue;}
            -1009=>{viewfile::done(button as u8);continue;}
            -1006=>{*lock(&backdrop::COLOUR)=Some((scroll as u8,[x as u8,y as u8,button as u8]));continue;}
            -1005=>{
                INPUT.store(button!=0,Relaxed);MEMORY.store(scroll.max(0) as u64,Relaxed);
                backdrop::HAS_FILE.store(x!=0,Relaxed);
                if y==1 {write(&shared().settings).background="own".to_owned();}
                continue;
            }
            _=>{}
        }
        let down=button!=0;
        let mut events=Events{mouse:[x as f32,y as f32],down,pressed:down&&!held,released:!down&&held,wheel:scroll as f32,..Default::default()};held=down;
        if k!=-1002 {key(&mut events,k);}
        let dt=last.elapsed().as_secs_f32();last=Instant::now();
        let to={let s=read(&shared().settings);
            ui.set_eco(s.eco);
            let color=|c:Option<[u8;3]>| c.map(|p|p.map(|v|v as f32/255.));
            ui.skin=s.skin;
            let over=(s.skin.back_bright-1.).max(0.);
            ui.halo=if s.background=="own" {0.62*(1.-s.bg_dim)+over*0.4} else {over*0.8}.min(0.7);
            ui.tint=color(s.tint);ui.accent_color=color(s.accent);theme(&s)};
        ui.begin(1080.,740.,events,dt);
        ui.light=ui.spring_from(ui::id("theme"),to,60.,ui.light).clamp(0.,1.);
        let act=pages.show(&mut ui);
        match act { window::Act::Minimize=>action(8),window::Act::Close=>action(9),_=>{} }
        ui.end();
        let painted=match &mut easel {
            Some(e)=>{let s=read(&shared().settings).clone();e.draw(&mut ui,&s,[x as f32,y as f32])}
            None=>0,
        };
        if let Some((name,text))=lock(&viewfile::OUT).take() {
            let mut w=io::stdout().lock();
            w.write_all(&0xfffffffdu32.to_le_bytes())?;put(&mut w,name.as_bytes())?;put(&mut w,&text)?;w.flush()?;
        }
        response(&mut ui,painted)?;
    }
    Ok(())
}
