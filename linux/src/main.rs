//! Linux adapter for Axel Keys © 2026 Axel, https://github.com/axelsadovv/Axel-Keys (see LICENSE).
//! An offline process with one read-only model. Protocol is local to the parent.
use engine::{Before, Engine, Field, Lang, Lists, Options, Personal, personal::{Tuned, tune}};
use serde_json::{Value, json};
use std::io::{self, Read, Write, BufRead};

fn number(r: &mut impl Read, limit: usize) -> io::Result<usize> {
    let mut buf=[0;4]; r.read_exact(&mut buf)?;
    let n=u32::from_le_bytes(buf) as usize;
    if n>limit {return Err(io::ErrorKind::InvalidData.into())}
    Ok(n)
}
fn learn(e:&Engine, me:&Personal, r:&mut impl BufRead, w:&mut impl Write) -> io::Result<()> {
    let mut state=e.lm.state(); let mut ex=Vec::new();
    for _ in 0..number(r,200)? {
        let mut data=vec![0;number(r,1024)?];r.read_exact(&mut data)?;
        let s=std::str::from_utf8(&data).map_err(|_|io::ErrorKind::InvalidData)?;
        if ex.len()>4000 {continue}
        let (tokens,_)=e.tokens(&Field{before:s,from_start:true,troll:false});
        ex.extend(Engine::training_examples(&e.lm,&mut state,&tokens));
    }
    if let Some((report,t))=tune(&e.lm,me.tuned.as_ref(),&ex,||true) && report.kept {
        writeln!(w,"TRAIN 1 {}",ex.len())?; w.write_all(&t.to_bytes())?;
    }else{writeln!(w,"TRAIN 0 {}",ex.len())?;}
    Ok(())
}
fn flags(s:&str)->Option<Options>{
    if !s.starts_with('@') || !s.get(1..4)?.bytes().all(|c|c.is_ascii_digit()) {return None}
    let mut v=Options::default(); v.boldness=s[1..4].parse::<f32>().ok()?.min(100.)/100.;
    let fields=[&mut v.typos,&mut v.layout,&mut v.mixed_layout,&mut v.protect_names,&mut v.names,
        &mut v.caps_slip,&mut v.capitals,&mut v.split,&mut v.yo,&mut v.second_look,&mut v.doubles,
        &mut v.commas,&mut v.grammar,&mut v.common_short,&mut v.phrases,&mut v.troll,&mut v.hyphens,&mut v.ukrainian];
    for (slot,c) in fields.into_iter().zip(s.get(4..22)?.bytes()) { *slot=match c {48=>false,49=>true,_=>return None}; }
    Some(v)
}
fn live(e:&mut Engine, me:&Personal, feedback:&mut Personal, s:&str)->Option<Value>{
    let v:Value=serde_json::from_str(s).ok()?;
    if v["forget_feedback"]==true {*feedback=Personal::default();return Some(json!(true))}
    if let Some(pair)=v.get("returned") {
        let word=|i:usize|pair[i].as_str().filter(|s| (2..=34).contains(&s.chars().count()) && s.chars().all(char::is_alphabetic) && !engine::secrets::looks_secret(s)).map(str::to_owned);
        if feedback.habits.back.len()>=256 {*feedback=Personal::default();}
        e.lesson(&engine::Lesson::Returned{typed:word(0)?,offered:word(1)?},feedback);
        return Some(json!(true))
    }
    if let Some(l)=v.get("lists") {
        e.set_lists(&serde_json::from_value::<Lists>(l.clone()).ok()?);return Some(json!(true));
    }
    let word=v["word"].as_str()?;let before=v["ctx"].as_str()?;
    if before.len()>768 || word.chars().count()>34 || engine::secrets::looks_secret(word){return None}
    let f=Field{before,from_start:v["start"].as_bool()?,troll:false};
    let mut o=flags(v["options"].as_str()?)?;
    o.english_grammar=v["english_grammar"]==true;
    if v["suggest"]==true {return Some(json!(e.complete(&f,word,me,&o)?.rest))}
    if word.is_empty(){return None}
    let last=before.strip_suffix(' ').and_then(|t|t.split_whitespace().next_back())
        .filter(|s|s.chars().count()<=34 && s.chars().all(char::is_alphabetic))
        .map(|shown|Before{typed:v["previous"].as_str().unwrap_or(shown),shown});
    // Like app/src/input.rs: never let a trained suggestion force a replacement.
    let x=e.finish_word(&f,last,word,feedback,&o)?;
    Some(json!([x.back,x.text,x.kind,x.layout.map(|l|if l==Lang::Ru{"ru"}else{"us"})]))
}
fn replay(e:&mut Engine,me:&Personal,s:&str)->Option<String>{
    let (ctx,t)=s.split_once('\t').unwrap_or(("",s));let context=ctx.replace('\r',"\n");
    let f=Field{before:&context,from_start:false,troll:false};
    if t.starts_with(['!','?']) {let o=Options{phrases:t.starts_with('!'),..Options::default()};
        return Some(e.complete(&f,&t[1..],me,&o)?.rest)}
    let (o,word)=if t.starts_with('@'){(flags(t)?,t.get(22..)?)}else{(Options{capitals:false,..Options::default()},t)};
    let x=e.finish_word(&f,None,word,&Personal::default(),&o)?;
    (x.back==0).then_some(x.text)
}
fn main()->io::Result<()> {
    let data=std::fs::read("/compact.bin")?;
    let mut e=Engine::open(Box::leak(data.into_boxed_slice())).ok_or(io::ErrorKind::InvalidData)?;
    let mut me=Personal::default();let mut feedback=Personal::default();let mut r=io::stdin().lock();let mut w=io::stdout().lock();
    writeln!(w,"READY")?;let mut line=String::new();
    loop {
        w.flush()?;line.clear();if (&mut r).take(1<<20).read_line(&mut line)?==0{break}
        let Some(s)=line.strip_suffix('\n') else{break};
        match s {
            "#train"=>learn(&e,&me,&mut r,&mut w)?,
            "#layer"=>{let mut b=vec![0;8*engine::personal::RANK*e.lm.d];r.read_exact(&mut b)?;
                me.tuned=Some(Tuned::from_bytes(&b,e.lm.d).ok_or(io::ErrorKind::InvalidData)?);writeln!(w,"LAYER")?;},
            s if s.starts_with('{')=>writeln!(w,"{}",live(&mut e,&me,&mut feedback,s).unwrap_or(Value::Null))?,
            _=>writeln!(w,"{}",replay(&mut e,&me,s).unwrap_or_default())?,
        }
    }Ok(())
}
