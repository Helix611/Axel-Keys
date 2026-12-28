//! What the shell (desktop.py) knows about the system and the window shows: input to other programs,
//! updates, the person's own sound, short messages. The window answers with action codes.
use std::{sync::{Mutex,atomic::{AtomicBool,Ordering::Relaxed}},time::{Duration,Instant}};

/// Input to other programs: on or off.
pub const TOGGLE:u8=30;
pub const OWN_CHOOSE:u8=31;
pub const OWN_REMOVE:u8=32;
/// Look for a new version, or restart into the one that is ready.
pub const UPDATE:u8=33;
pub const QUIT:u8=34;
/// Connect input; never turns it off.
pub const ENABLE:u8=35;
/// How long a message stays.
const NOTE:Duration=Duration::from_secs(7);

/// Every text comes in the language of the window.
#[derive(Clone,Default)]
pub struct Host {
    /// "off", "on", "paused", "wait" (connecting again) or "no" (impossible here).
    pub state:String,
    pub text:String,
    /// What the system still lacks, and what to do about it.
    pub hint:String,
    /// The version that is ready to be started.
    pub news:String,
    pub update:String,
    /// Why there is no sound.
    pub sound:String,
    /// The suggestion for the practice line.
    pub suggest:String,
    /// The name of the person's own key sound.
    pub own:String,
    pub teaching:bool,
    note:String,
    note_seq:u64,
    own_seq:u64,
    at:Option<Instant>,
}
impl Host {
    /// The person wants input on, whether or not it is connected this second.
    pub fn wanted(&self)->bool {matches!(self.state.as_str(),"on"|"paused"|"wait")}
    /// The message on screen and how much longer it stays.
    pub fn note(&self)->Option<(&str,Duration)> {
        let left=NOTE.checked_sub(self.at?.elapsed())?;
        (!self.note.is_empty()).then_some((self.note.as_str(),left))
    }
    fn take(&mut self,data:&[u8])->bool {
        let Ok(v)=serde_json::from_slice::<serde_json::Value>(data) else {return false};
        let text=|k:&str|v.get(k).and_then(|v|v.as_str()).unwrap_or_default().to_owned();
        let number=|k:&str|v.get(k).and_then(|v|v.as_u64()).unwrap_or_default();
        let (seq,own)=(number("note_seq"),number("own_seq"));
        if seq!=self.note_seq {self.at=Some(Instant::now());}
        let chosen=own!=self.own_seq;
        (self.note_seq,self.own_seq)=(seq,own);
        (self.state,self.text,self.hint,self.news)=(text("state"),text("text"),text("hint"),text("news"));
        (self.update,self.sound,self.suggest,self.note)=(text("update"),text("sound"),text("suggest"),text("note"));
        self.own=text("own");
        self.teaching=v.get("teaching").and_then(|v|v.as_bool()).unwrap_or(false);
        chosen
    }
}
static HOST:Mutex<Option<Host>>=Mutex::new(None);
/// The person has just chosen a sound of their own: it becomes the chosen set.
pub static OWN_NEW:AtomicBool=AtomicBool::new(false);
pub fn read(data:&[u8]) {
    if crate::lock(&HOST).get_or_insert_default().take(data) {OWN_NEW.store(true,Relaxed);}
}
pub fn get()->Host {crate::lock(&HOST).clone().unwrap_or_default()}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packets() {
        let mut h=Host::default();
        assert!(!h.wanted() && h.note().is_none());
        assert!(h.take(br#"{"state":"wait","text":"t","note":"n","note_seq":1,"own":"a","own_seq":1}"#));
        assert!(h.wanted() && h.note().unwrap().0=="n" && h.own=="a");
        assert!(!h.take(br#"{"state":"off","own_seq":1,"note_seq":1}"#) && !h.wanted());
        // Rubbish changes nothing.
        assert!(!h.take(b"{") && h.state=="off");
    }
}
