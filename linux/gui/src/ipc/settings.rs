//! Stable byte offsets from screen.py. Never expose Rust object layout, padding or pointers.
use super::*;
use hotkey::Chord;
use std::sync::Mutex;
const SIG:&[u8;4]=b"AK18";
const LANG:[UiLang;3]=[UiLang::Auto,UiLang::Ru,UiLang::En];
const MODE:[DrillMode;9]=[DrillMode::Time,DrillMode::Words,DrillMode::Sayings,DrillMode::Duel,DrillMode::Weak,DrillMode::Rain,DrillMode::Clean,DrillMode::Zen,DrillMode::Custom];
const BACK:[&str;4]=["","builtin:flat","builtin:gradient","own"];
fn flags(o:&mut engine::Options)->[&mut bool;19] {
    [&mut o.typos,&mut o.layout,&mut o.mixed_layout,&mut o.protect_names,&mut o.names,&mut o.caps_slip,
     &mut o.capitals,&mut o.split,&mut o.yo,&mut o.second_look,&mut o.doubles,&mut o.commas,&mut o.grammar,
     &mut o.common_short,&mut o.phrases,&mut o.troll,&mut o.hyphens,&mut o.ukrainian,&mut o.english_grammar]
}
fn drill_flags(d:&mut DrillSet)->[&mut bool;12] {
    [&mut d.signs,&mut d.digits,&mut d.caps,&mut d.text_signs,&mut d.text_caps,&mut d.help,&mut d.shadow,
     &mut d.keys,&mut d.no_backspace,&mut d.need_yo,&mut d.smooth,&mut d.one_line]
}
fn get<T:Copy>(a:&[T],k:u8)->io::Result<T>{a.get(k as usize).copied().ok_or_else(invalid)}
fn decode(b:&[u8;432])->io::Result<Settings>{
    let mut s=Settings::default();
    let word=|i:usize|u16::from_le_bytes([b[i],b[i+1]]);
    let f=|i:usize,min:f32,max:f32|->io::Result<f32>{
        let v=f32::from_le_bytes(b[i..i+4].try_into().unwrap());
        if (min..=max).contains(&v){Ok(v)}else{Err(invalid())}
    };
    let chord=|i:usize| (b[i]==1 && (1..=255).contains(&word(i+2)) && b[i+4]<=15).then_some(Chord{key:word(i+2),mods:b[i+4]});
    let color=|i:usize|(b[i]==1).then_some([b[i+1],b[i+2],b[i+3]]);
    s.welcomed=WELCOME;
    if &b[2..6]==SIG {
        s.welcomed=b[6] as u32;
        s.spaces=get(&[Spaces::Keep,Spaces::One,Spaces::Stop],b[7])?;
        s.learn=b[8]!=0;s.tune=b[9]!=0;s.clock_check=b[10]!=0;
        s.layout_key=get(&[LayoutKey::Off,LayoutKey::LeftCtrl,LayoutKey::RightCtrl],b[11])?;
        s.games=get(&[GameMode::Off,GameMode::Sound,GameMode::Chat],b[12])?;
        s.game_overlay=b[13]!=0;s.graphics_mid=b[14]!=0;s.auto_light=b[15]!=0;
        s.caps_hotkey=chord(16);
        s.effect=get(&[Effect::Aurora,Effect::Flourish,Effect::Watercolor,Effect::Echo,Effect::Off],b[21])?;
        s.background=get(&BACK,b[22])?.to_owned();
        s.accent=color(24);s.tint=color(28);s.bg_base=color(32);s.bg_silk=color(36);
        s.effect_speed=f(40,0.5,4.)?;s.effect_bright=f(44,0.2,1.)?;s.effect_size=f(48,0.6,1.5)?;
        s.effect_hue=f(52,0.,360.)?;s.effect_sat=f(56,0.,1.)?;s.effect_shift=f(60,-1.,1.)?;
        s.effect_trail=f(64,0.3,2.)?;s.effect_density=f(68,0.3,2.)?;s.effect_glow=f(72,0.,2.)?;
        s.bg_dim=f(76,0.,0.9)?;s.bg_blur=f(80,0.,1.)?;
    }
    let d=&mut s.drill;
    d.seconds=word(168).clamp(1,3600);d.words=word(170).clamp(1,1000);
    for (p,&v) in drill_flags(d).into_iter().zip(&b[172..184]) {*p=v!=0;}
    d.lang=get(&LANG,b[184])?;d.mode=get(&MODE,b[185])?;
    d.level=b[186];d.length=b[187].min(2);d.rain_speed=b[188].min(2);d.rain_lives=b[189].clamp(1,10);
    d.dict=b[190].min(4);d.stop=b[191].min(2);d.caret=b[192].min(3);d.font=b[193].min(2);
    s.options.boldness=f(224,0.,1.)?;
    for (p,&v) in flags(&mut s.options).into_iter().zip(&b[228..247]) {*p=v!=0;}
    s.suggest_delay=f(360,0.,3000.)?;s.keys_volume=f(364,0.,1.)?;s.keys_tone=f(368,0.1,3.)?;
    s.keys_length=f(372,0.,2.)?;s.keys_vary=f(376,0.,1.)?;s.hotkey=chord(388);
    s.full_screen=b[400]!=0;s.suggest=b[401]!=0;s.undo_on_backspace=b[402]!=0;s.fix_on_enter=b[403]!=0;s.confirm_fixes=b[404]!=0;
    s.eco=b[407]!=0;s.sound=b[408]!=0;s.keys_on=b[409]!=0;s.keys_raw=b[410]!=0;s.keys_large=b[411]!=0;s.paused=b[412]!=0;
    s.accept=get(&[AcceptKey::Tab,AcceptKey::Right,AcceptKey::RightAlt],b[418])?;
    s.theme=get(&[Theme::Dark,Theme::Light,Theme::System],b[419])?;s.lang=get(&LANG,b[420])?;
    s.undo=get(&[UndoKey::DoubleShift,UndoKey::CtrlAltZ,UndoKey::CtrlAltBackspace,UndoKey::Off],b[423])?;
    // One past the ready sets: the person's own sound.
    s.keys_set=b[425].min(crate::keysound::SETS as u8);
    Ok(s)
}
fn encode(s:&Settings)->[u8;432] {
    let mut b=[0u8;432];
    b[2..6].copy_from_slice(SIG);
    b[6..16].copy_from_slice(&[s.welcomed as u8,s.spaces as u8,s.learn as u8,s.tune as u8,s.clock_check as u8,s.layout_key as u8,s.games as u8,s.game_overlay as u8,s.graphics_mid as u8,s.auto_light as u8]);
    for (i,c) in [(16,s.caps_hotkey),(388,s.hotkey)] {if let Some(c)=c { b[i]=1;b[i+2]=c.key as u8;b[i+4]=c.mods; }}
    b[21]=s.effect as u8;b[22]=BACK.iter().position(|v|*v==s.background).unwrap_or(0) as u8;
    for (i,c) in [(24,s.accent),(28,s.tint),(32,s.bg_base),(36,s.bg_silk)] {if let Some(c)=c {b[i]=1;b[i+1..i+4].copy_from_slice(&c);}}
    for (i,v) in [(40,s.effect_speed),(44,s.effect_bright),(48,s.effect_size),(52,s.effect_hue),(56,s.effect_sat),(60,s.effect_shift),(64,s.effect_trail),(68,s.effect_density),(72,s.effect_glow),(76,s.bg_dim),(80,s.bg_blur),(224,s.options.boldness),(360,s.suggest_delay),(364,s.keys_volume),(368,s.keys_tone),(372,s.keys_length),(376,s.keys_vary)] { b[i..i+4].copy_from_slice(&v.to_le_bytes()); }
    let d=&s.drill;
    b[168..170].copy_from_slice(&d.seconds.to_le_bytes());b[170..172].copy_from_slice(&d.words.to_le_bytes());
    b[172..184].copy_from_slice(&drill_flags(&mut d.clone()).map(|p|*p as u8));
    b[184..194].copy_from_slice(&[d.lang as u8,d.mode as u8,d.level,d.length,d.rain_speed,d.rain_lives,d.dict,d.stop,d.caret,d.font]);
    b[228..247].copy_from_slice(&flags(&mut s.options.clone()).map(|p|*p as u8));
    b[400..405].copy_from_slice(&[s.full_screen,s.suggest,s.undo_on_backspace,s.fix_on_enter,s.confirm_fixes].map(u8::from));
    b[407..413].copy_from_slice(&[s.eco,s.sound,s.keys_on,s.keys_raw,s.keys_large,s.paused].map(u8::from));
    b[418..421].copy_from_slice(&[s.accept as u8,s.theme as u8,s.lang as u8]);b[423]=s.undo as u8;b[425]=s.keys_set;
    b
}
fn string(r:&mut impl Read)->io::Result<String> {
    let text=String::from_utf8(bytes(r,4096)?).map_err(|_|invalid())?;
    if text.is_empty() || text.chars().any(char::is_control){return Err(invalid())} Ok(text)
}
pub(super) fn load(r: &mut impl Read)->io::Result<Settings>{
    let mut b=[0;432];r.read_exact(&mut b)?;let mut s=decode(&b)?;
    for _ in 0..size(r,4096)? {s.lists.own.push(string(r)?);}
    for _ in 0..size(r,4096)? {s.lists.banned.push(string(r)?);}
    for _ in 0..size(r,4096)? {s.lists.short.push((string(r)?,string(r)?));}
    for _ in 0..size(r,4096)? {s.lists.tab_only.push(string(r)?);}
    read_look(&bytes(r,LOOK_MOST)?,&mut s);
    s.drill.custom=String::from_utf8(bytes(r,CUSTOM_MOST)?).map_err(|_|invalid())?;
    Ok(s)
}
/// The person's own training text: at most 5000 characters.
const CUSTOM_MOST:usize=40000;
static SENT_CUSTOM:Mutex<Option<String>>=Mutex::new(None);
/// One byte and the text when it differs from the last one sent, otherwise nothing.
pub(super) fn custom(s:&Settings)->Vec<u8> {
    let mut sent=lock(&SENT_CUSTOM);
    if sent.as_ref()==Some(&s.drill.custom) || s.drill.custom.len()>=CUSTOM_MOST {return Vec::new();}
    *sent=Some(s.drill.custom.clone());
    [&[1],s.drill.custom.as_bytes()].concat()
}
/// Glass, shapes, movement and the person's own looks: one text, read number by number.
const LOOK_MOST:usize=256<<10;
static SENT:Mutex<Option<(skin::Skin,Vec<views::View>)>>=Mutex::new(None);
fn read_look(text:&[u8],s:&mut Settings) {
    let Ok(v)=serde_json::from_slice::<serde_json::Value>(text) else {return};
    if let Some(l)=v.get("skin") {s.skin=views::skin_from(l);}
    s.views=views::kept(v.get("views").cloned().unwrap_or_default()).unwrap_or_default();
}
/// The text when it differs from the last one sent, otherwise nothing.
pub(super) fn look(s:&Settings)->Vec<u8> {
    let mut sent=lock(&SENT);
    if sent.as_ref().is_some_and(|(a,b)|*a==s.skin && *b==s.views) {return Vec::new();}
    *sent=Some((s.skin,s.views.clone()));
    look_text(s)
}
fn look_text(s:&Settings)->Vec<u8> {
    let views:Vec<_>=s.views.iter().map(|v|v.to_value()).collect();
    serde_json::to_vec(&serde_json::json!({"skin":views::skin_to(&s.skin),"views":views})).unwrap_or_default()
}
pub(super) fn send(w:&mut impl Write,s:&Settings)->io::Result<()> {
    let mut b=encode(s);
    b[0]=sound::PREVIEW.swap(false,Relaxed) as u8;b[1]=hotkey::RECORDING.load(Relaxed) as u8;
    b[84]=ACTION.swap(0,Relaxed);
    b[85]=window::PRACTICE.load(Relaxed) as u8;
    b[86]=SHARED.get().map_or(0,|s|lock(&s.live).next.len().min(255) as u8);
    w.write_all(&b)?;
    let lists=&s.lists;
    for (i,l) in [&lists.own,&lists.banned,&lists.tab_only].into_iter().enumerate(){
        if i==2 {
            w.write_all(&(lists.short.len() as u32).to_le_bytes())?;
            for (a,b) in &lists.short {put(w,a.as_bytes())?;put(w,b.as_bytes())?;}
        }
        w.write_all(&(l.len() as u32).to_le_bytes())?;
        for text in l {put(w,text.as_bytes())?;}
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let mut s=Settings::default();s.lang=UiLang::En;s.theme=Theme::Light;s.accent=Some([0,1,2]);s.caps_hotkey=s.hotkey;s.keys_on=true;
        s.skin=skin::Skin{bend:1.5,near_colour:Some([1,2,3]),glass:false,..skin::Skin::soft()};s.views=vec![views::View::of(&s,"Ночь")];
        s.lists.short.push(("спс".into(),"спасибо".into()));s.lists.own.push("Linux".into());s.lists.tab_only.push("спс".into());s.lists.banned.push("xyz".into());
        s.drill.custom="мама мыла раму\nsecond line".into();s.keys_set=crate::keysound::SETS as u8;
        for m in MODE {s.drill.mode=m;let mut bytes=vec![];send(&mut bytes,&s).unwrap();put(&mut bytes,&look_text(&s)).unwrap();put(&mut bytes,s.drill.custom.as_bytes()).unwrap();assert_eq!(load(&mut &bytes[..]).unwrap(),s);}
        // Sent once, then only when it changes; an emptied text is a change too.
        assert_eq!(custom(&s)[1..],*s.drill.custom.as_bytes());
        assert!(custom(&s).is_empty());
        s.drill.custom.clear();
        assert_eq!(custom(&s),[1]);
    }
}
