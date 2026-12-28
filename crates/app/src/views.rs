//! Looks of the person's own: kept with the settings, shared as a small text file. A file from
//! somebody else is read number by number: what is missing, damaged or unknown stays as usual, and
//! nothing in it can name a file or start anything.
use crate::skin::{Quality, Skin};
use crate::store::{Settings, Theme};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value, json};

/// A look file says so in this field, with the version of its form.
const MARK: &str = "axel-keys-look";
/// Far above any look; the most looks that are kept and the longest name.
pub const FILE_MOST: u64 = 64 << 10;
pub const MOST: usize = 24;
pub const NAME_MOST: usize = 28;

const QUALITIES: [(&str, Quality); 4] =
    [("Auto", Quality::Auto), ("Full", Quality::Full), ("Medium", Quality::Medium), ("Simple", Quality::Simple)];
const BACKS: [&str; 4] = ["", "builtin:flat", "builtin:gradient", "own"];

fn colour(v: Option<&Value>) -> Option<[u8; 3]> {
    let a = v?.as_array().filter(|a| a.len() == 3)?;
    let mut c = [0; 3];
    for (to, from) in c.iter_mut().zip(a) {
        *to = u8::try_from(from.as_u64()?).ok()?;
    }
    Some(c)
}

pub fn skin_to(s: &Skin) -> Value {
    let mut s = *s;
    let mut m = Map::new();
    m.insert("glass".into(), s.glass.into());
    m.insert("classic".into(), s.classic.into());
    m.insert("motion".into(), s.motion.into());
    m.insert("quality".into(), QUALITIES.iter().find(|q| q.1 == s.quality).map_or("Auto", |q| q.0).into());
    m.insert("colour".into(), json!(s.colour));
    m.insert("near_colour".into(), json!(s.near_colour));
    for n in s.numbers() {
        // Four digits say all there is to see.
        m.insert(n.name.into(), json!((f64::from(*n.value) * 1e4).round() / 1e4));
    }
    Value::Object(m)
}

pub fn skin_from(v: &Value) -> Skin {
    let mut s = Skin::default();
    let flag = |name: &str, usual: bool| v.get(name).and_then(Value::as_bool).unwrap_or(usual);
    (s.glass, s.classic, s.motion) = (flag("glass", s.glass), flag("classic", s.classic), flag("motion", s.motion));
    (s.colour, s.near_colour) = (colour(v.get("colour")), colour(v.get("near_colour")));
    if let Some(q) = v.get("quality").and_then(Value::as_str) {
        s.quality = QUALITIES.iter().find(|x| x.0 == q).map_or(Quality::Auto, |x| x.1);
    }
    for n in s.numbers() {
        if let Some(x) = v.get(n.name).and_then(Value::as_f64) {
            *n.value = x.clamp(-1e9, 1e9) as f32;
        }
    }
    s.tidy()
}

impl Serialize for Skin {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        skin_to(self).serialize(s)
    }
}
impl<'de> Deserialize<'de> for Skin {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Skin, D::Error> {
        Ok(skin_from(&Value::deserialize(d)?))
    }
}

/// Everything about how the window looks, under a name.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub name: String,
    pub skin: Skin,
    pub theme: Theme,
    pub accent: Option<[u8; 3]>,
    pub tint: Option<[u8; 3]>,
    pub background: String,
    pub dim: f32,
    pub blur: f32,
    pub base: Option<[u8; 3]>,
    pub silk: Option<[u8; 3]>,
}

/// A name as it may be shown: one short line.
pub fn tidy_name(s: &str) -> String {
    let line: String = s.chars().map(|c| if c.is_control() || c.is_whitespace() { ' ' } else { c }).collect();
    let words: Vec<&str> = line.split(' ').filter(|w| !w.is_empty()).collect();
    words.join(" ").chars().take(NAME_MOST).collect::<String>().trim().to_string()
}

impl View {
    pub fn of(s: &Settings, name: &str) -> View {
        View {
            name: tidy_name(name),
            skin: s.skin,
            theme: s.theme,
            accent: s.accent,
            tint: s.tint,
            background: s.background.clone(),
            dim: s.bg_dim,
            blur: s.bg_blur,
            base: s.bg_base,
            silk: s.bg_silk,
        }
    }

    /// `picture`: there is a picture of the person's own to show.
    pub fn put_on(&self, s: &mut Settings, picture: bool) {
        s.skin = self.skin;
        (s.theme, s.accent, s.tint) = (self.theme, self.accent, self.tint);
        s.background = if self.background == "own" && !picture { String::new() } else { self.background.clone() };
        (s.bg_dim, s.bg_blur, s.bg_base, s.bg_silk) = (self.dim, self.blur, self.base, self.silk);
    }

    /// The window looks like this now.
    pub fn is_on(&self, s: &Settings) -> bool {
        // Compared as they are written down: a kept look has its numbers rounded, the settings do not.
        self.to_value() == View { name: self.name.clone(), ..View::of(s, "") }.to_value()
    }

    pub fn to_value(&self) -> Value {
        json!({
            MARK: 1,
            "name": self.name,
            "skin": skin_to(&self.skin),
            "theme": match self.theme { Theme::Dark => "Dark", Theme::Light => "Light", Theme::System => "System" },
            "accent": self.accent,
            "tint": self.tint,
            "background": self.background,
            "dim": (f64::from(self.dim) * 1e4).round() / 1e4,
            "blur": (f64::from(self.blur) * 1e4).round() / 1e4,
            "base": self.base,
            "silk": self.silk,
        })
    }

    pub fn from_value(v: &Value) -> Option<View> {
        v.get(MARK)?.as_u64()?;
        let usual = Settings::default();
        let part = |name: &str, most: f32, usual: f32| {
            v.get(name).and_then(Value::as_f64).map_or(usual, |x| x.clamp(0.0, f64::from(most)) as f32)
        };
        let name = tidy_name(v.get("name").and_then(Value::as_str).unwrap_or_default());
        Some(View {
            name: if name.is_empty() { crate::tr("Без названия", "Unnamed").into() } else { name },
            skin: v.get("skin").map(skin_from).unwrap_or_default(),
            theme: match v.get("theme").and_then(Value::as_str) {
                Some("Light") => Theme::Light,
                Some("System") => Theme::System,
                _ => Theme::Dark,
            },
            accent: colour(v.get("accent")),
            tint: colour(v.get("tint")),
            background: v
                .get("background")
                .and_then(Value::as_str)
                .and_then(|b| BACKS.iter().find(|x| **x == b))
                .map_or(String::new(), |b| b.to_string()),
            dim: part("dim", 0.9, usual.bg_dim),
            blur: part("blur", 1.0, usual.bg_blur),
            base: colour(v.get("base")),
            silk: colour(v.get("silk")),
        })
    }
}

impl Serialize for View {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.to_value().serialize(s)
    }
}
/// The kept looks. One that cannot be read is left out, the settings around it stay.
pub fn kept<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<View>, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(v.as_array().map(|a| a.iter().filter_map(View::from_value).take(MOST).collect()).unwrap_or_default())
}

/// Keep a look under its name: the same name replaces the old one, a full list drops nothing.
pub fn keep(all: &mut Vec<View>, v: View) -> bool {
    if let Some(old) = all.iter_mut().find(|x| x.name.to_lowercase() == v.name.to_lowercase()) {
        *old = v;
        return true;
    }
    if v.name.is_empty() || all.len() >= MOST {
        return false;
    }
    all.push(v);
    true
}

/// A name nobody has yet, for a look that came from a file.
fn free_name(all: &[View], name: &str) -> String {
    let taken = |n: &str| all.iter().any(|v| v.name.to_lowercase() == n.to_lowercase());
    if !taken(name) {
        return name.to_string();
    }
    (2..).map(|i| format!("{} {i}", name.chars().take(NAME_MOST - 3).collect::<String>().trim())).find(|n| !taken(n)).unwrap_or_default()
}
pub fn bring(all: &mut Vec<View>, mut v: View) -> bool {
    v.name = free_name(all, &v.name);
    keep(all, v)
}

/// The text of a look file, and back.
pub fn from_text(text: &[u8]) -> Option<View> {
    if text.len() as u64 > FILE_MOST {
        return None;
    }
    View::from_value(&serde_json::from_slice(text).ok()?)
}
/// The picture behind the window is the person's own and stays out of the file.
pub fn to_text(v: &View) -> Vec<u8> {
    let mut v = v.clone();
    if v.background == "own" {
        v.background.clear();
    }
    serde_json::to_vec_pretty(&v.to_value()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there_and_back(s: &Settings) -> Settings {
        serde_json::from_str(&serde_json::to_string(s).unwrap()).unwrap()
    }

    #[test]
    fn a_kept_look_is_still_on_after_a_restart() {
        let mut s = Settings::default();
        (s.bg_dim, s.bg_blur) = (0.473_126_9, 0.312_345_6);
        let v = View::of(&s, "Вечер");
        assert!(keep(&mut s.views, v));
        let back = there_and_back(&s);
        assert!(back.views[0].is_on(&back) && back.views[0].is_on(&s));
    }

    #[test]
    fn looks_are_kept_with_the_settings() {
        let mut s = Settings::default();
        assert_eq!(there_and_back(&s), s);
        s.skin = Skin { bend: 1.35, colour: Some([1, 2, 3]), near_colour: Some([4, 5, 6]), quality: Quality::Medium, motion: false, ..Skin::soft() };
        s.background = "builtin:gradient".into();
        let v = View::of(&s, "  Мой\n вид ");
        assert_eq!(v.name, "Мой вид");
        assert!(keep(&mut s.views, v.clone()) && v.is_on(&s));
        assert_eq!(there_and_back(&s), s);
        // Put on over other settings it brings the same look, and nothing else changes.
        let mut other = Settings::default();
        other.sound = true;
        v.put_on(&mut other, false);
        assert!(v.is_on(&other) && other.sound && other.views.is_empty());
        // Same name: replaced. From a file: a name of its own.
        assert!(keep(&mut s.views, View { name: "мой ВИД".into(), ..v.clone() }));
        assert_eq!(s.views.len(), 1);
        assert!(bring(&mut s.views, v));
        assert_eq!(s.views[1].name, "Мой вид 2");
    }

    #[test]
    fn settings_of_older_versions_get_the_usual_look() {
        let s: Settings = serde_json::from_str(r#"{"sound":true,"graphics_mid":true,"bg_dim":0.2}"#).unwrap();
        assert_eq!(s.skin, Skin::default());
        assert!(s.sound && s.graphics_mid && s.views.is_empty() && s.bg_dim == 0.2);
        // Damaged parts take nothing else with them.
        for bad in [r#""skin":7"#, r#""skin":{"bend":"x","edge":1e300,"curve":null,"quality":3,"colour":[1,2]}"#, r#""views":{"a":1}"#, r#""views":[1,null,{"name":"x"},[]]"#, r#""skin":null,"views":null"#] {
            let s: Settings = serde_json::from_str(&format!(r#"{{"sound":true,{bad}}}"#)).unwrap();
            assert!(s.sound && s.views.is_empty() && s.skin == s.skin.tidy(), "{bad}");
        }
    }

    #[test]
    fn a_foreign_text_does_no_harm() {
        let mut s = Settings::default();
        s.background = "own".into();
        s.accent = Some([9, 8, 7]);
        let v = View::of(&s, "Ночь");
        let text = to_text(&v);
        assert!(!String::from_utf8_lossy(&text).contains("own"));
        assert_eq!(from_text(&text), Some(View { background: String::new(), ..v }));
        let deep = "[".repeat(5000);
        let wild = format!(r#"{{"{MARK}":1,"name":"{}\u0000\u0007","theme":5,"background":"C:\\Windows\\x.bgra","dim":-9,"blur":1e40,"accent":[300,1,1],"skin":{{"edge":-5,"size":99,"sun":1e9,"colour":[1,2,"3"]}}}}"#, "я".repeat(500));
        for bad in [&b""[..], b"\xff\xfe\0\0", b"{}", b"null", b"{\"axel-keys-look\":\"x\"}", b"{\"name\":\"x\"}", b"{\"axel-keys-look\":1,\"dim\":1e999}", deep.as_bytes()] {
            assert!(from_text(bad).is_none(), "{:?}", String::from_utf8_lossy(&bad[..bad.len().min(40)]));
        }
        let v = from_text(wild.as_bytes()).unwrap();
        assert_eq!((v.name.chars().count(), v.background.as_str(), v.dim, v.blur, v.accent, v.theme), (NAME_MOST, "", 0.0, 1.0, None, Theme::Dark));
        assert_eq!((v.skin.edge, v.skin.size, v.skin.sun, v.skin.colour), (8.0, 1.5, 360.0, None));
        // Far too large to be a look.
        assert!(from_text((wild + &" ".repeat(FILE_MOST as usize)).as_bytes()).is_none());
    }

    #[test]
    fn the_list_has_an_end() {
        let mut all = vec![];
        let v = View::of(&Settings::default(), "x");
        for i in 0..MOST {
            assert!(keep(&mut all, View { name: format!("вид {i}"), ..v.clone() }));
        }
        assert!(!keep(&mut all, v) && all.len() == MOST);
    }
}
