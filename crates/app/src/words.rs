//! The page of the person's own words, unwanted words and abbreviations.
use super::*;

/// What is being typed into the fields, and which of them has the cursor.
#[derive(Default)]
pub struct Drafts {
    own: String,
    banned: String,
    short: String,
    long: String,
    at: Option<u8>,
}

impl Drafts {
    pub fn typing(&self) -> bool {
        self.at.is_some()
    }
    /// Take the cursor out of a field. True when there was one.
    pub fn leave(&mut self) -> bool {
        self.at.take().is_some()
    }

    fn field(ui: &mut Ui, at: &mut Option<u8>, n: u8, r: Rect, text: &mut String, hint: &str) -> bool {
        let mut on = *at == Some(n);
        let enter = ui.field(id(("field", n)), r, text, hint, &mut on);
        if on {
            *at = Some(n);
        } else if *at == Some(n) {
            *at = None;
        }
        enter
    }
}

/// Words with a cross each. Returns the height used and the one to take away.
/// Returns the height, the chip whose cross was pressed and the chip itself pressed.
fn chips(ui: &mut Ui, key: &str, words: &[String], x: f32, y: f32, width: f32) -> (f32, Option<usize>, Option<usize>) {
    let (mut cx, mut cy, h) = (x, y, 32.0);
    let (mut gone, mut hit) = (None, None);
    for (i, w) in words.iter().enumerate() {
        let wide = (ui.width(w, 13.5, 520.0) + 46.0).min(width);
        if cx + wide > x + width && cx > x {
            (cx, cy) = (x, cy + h + 8.0);
        }
        let r = rect(cx, cy, wide, h);
        let k = ui.spring_from(id((key, "chip", w)), 1.0, 300.0, 0.0);
        let o = ui.spring(id((key, "over", w)), if ui.hover(r) { 1.0 } else { 0.0 }, QUICK).clamp(0.0, 1.0);
        let keep = ui.alpha;
        ui.alpha *= k.clamp(0.0, 1.0);
        let c = ui.ink(0.10 + 0.06 * o);
        ui.fill(L::Ink, r.grow((k - 1.0) * 8.0), h / 2.0, c);
        ui.text(L::Ink, w, cx + 14.0, cy + 21.0, 13.5, 520.0, 1.0);
        let cross = rect(r.right() - 30.0, cy, 30.0, h);
        if ui.press(id((key, "cross", w)), cross).1 {
            gone = Some(i);
        } else if ui.press(id((key, "body", w)), rect(r.x, r.y, r.w - 30.0, h)).1 {
            hit = Some(i);
        }
        let c = ui.ink(if ui.hover(cross) { 1.0 } else { 0.5 });
        ui.icon(L::Ink, '\u{E711}', r.right() - 17.0, cy + h / 2.0, 9.0, c);
        ui.alpha = keep;
        cx += wide + 8.0;
    }
    (if words.is_empty() { 0.0 } else { cy + h - y }, gone, hit)
}

/// Add what was typed: one word, or several with commas or spaces between them.
fn add(list: &mut Vec<String>, draft: &mut String) {
    for w in draft.split([',', ';', ' ']).map(str::trim).filter(|w| !w.is_empty()) {
        if !list.iter().any(|x| x.to_lowercase() == w.to_lowercase()) {
            list.insert(0, w.to_string());
        }
    }
    draft.clear();
}

/// A list of words with a field above it.
#[allow(clippy::too_many_arguments)]
fn word_list(
    ui: &mut Ui,
    k: &mut Card,
    key: &'static str,
    n: u8,
    list: &mut Vec<String>,
    draft: &mut String,
    at: &mut Option<u8>,
    hint: &str,
) {
    let label = tr("Добавить", "Add");
    let bw = ui.button_width(label);
    let r = rect(k.x + 18.0, k.y + 2.0, k.w - 36.0 - bw - 10.0, 38.0);
    let enter = Drafts::field(ui, at, n, r, draft, hint);
    let click = ui.button(id((key, "add")), r.right() + 10.0, r.y + 19.0, label, !draft.trim().is_empty());
    if (enter || click) && !draft.trim().is_empty() {
        add(list, draft);
    }
    k.y += 52.0;
    let (h, gone, _) = chips(ui, key, list, k.x + 18.0, k.y, k.w - 36.0);
    if h > 0.0 {
        k.y += h + 12.0;
    }
    if let Some(i) = gone {
        list.remove(i);
    }
}

pub(super) fn own(ui: &mut Ui, k: &mut Card, set: &mut Settings, d: &mut Drafts) {
    let hint = tr("Например, Аксель или кринжово", "For example, Axel");
    word_list(ui, k, "own", 1, &mut set.lists.own, &mut d.own, &mut d.at, hint);
}

/// Two fields: what is typed and what it turns into.
pub(super) fn short(ui: &mut Ui, k: &mut Card, set: &mut Settings, d: &mut Drafts) {
    let label = tr("Добавить", "Add");
    let bw = ui.button_width(label);
    let width = k.w - 36.0 - bw - 10.0;
    let a = rect(k.x + 18.0, k.y + 2.0, (width * 0.3).max(110.0), 38.0);
    let b = rect(a.right() + 34.0, a.y, width - a.w - 34.0, 38.0);
    let next = Drafts::field(ui, &mut d.at, 3, a, &mut d.short, tr("нн", "omg"));
    let c = ui.ink(0.6);
    ui.icon(L::Ink, '\u{E72A}', a.right() + 17.0, a.y + 19.0, 12.0, c);
    if next {
        d.at = Some(4);
    }
    let enter = Drafts::field(ui, &mut d.at, 4, b, &mut d.long, tr("безымянный", "oh my god"));
    let one = d.short.trim().to_string();
    let ready = !one.is_empty() && !one.contains(char::is_whitespace) && !d.long.trim().is_empty();
    let click = ui.button(id("short add"), b.right() + 10.0, a.y + 19.0, label, ready);
    if (enter || click) && ready {
        set.lists.short.retain(|x| x.0.to_lowercase() != one.to_lowercase());
        set.lists.short.insert(0, (one, d.long.trim().to_string()));
        (d.short, d.long) = Default::default();
        d.at = Some(3);
    }
    k.y += 52.0;
    let lists = &mut set.lists;
    let tab = |list: &[String], a: &str| list.iter().any(|w| w.to_lowercase() == a.to_lowercase());
    let names: Vec<String> = lists
        .short
        .iter()
        .map(|(a, b)| if tab(&lists.tab_only, a) { format!("{a} → {b}  · Tab") } else { format!("{a} → {b}") })
        .collect();
    let (h, gone, hit) = chips(ui, "short", &names, k.x + 18.0, k.y, k.w - 36.0);
    if h > 0.0 {
        k.y += h + 12.0;
        let note = tr(
            "Нажмите на сокращение, чтобы оно ждало Tab: после пробела появится подсказка",
            "Click a shortcut to make it wait for Tab: a hint shows after the space",
        );
        ui.text(L::Ink, note, k.x + 18.0, k.y + 10.0, 12.5, 420.0, 0.5);
        k.y += 22.0;
    }
    if let Some(i) = hit {
        let a = lists.short[i].0.to_lowercase();
        if tab(&lists.tab_only, &a) {
            lists.tab_only.retain(|w| w.to_lowercase() != a);
        } else {
            lists.tab_only.push(a);
        }
    }
    if let Some(i) = gone {
        let a = lists.short.remove(i).0.to_lowercase();
        lists.tab_only.retain(|w| w.to_lowercase() != a);
    }
}

pub(super) fn ready(ui: &mut Ui, k: &mut Card, set: &mut Settings) {
    k.toggle(
        ui,
        tr("Готовые сокращения", "Common abbreviations"),
        tr(
            "спс → спасибо, пж → пожалуйста, мб → может быть, оч → очень и ещё около тридцати",
            "thx → thanks, btw → by the way, idk → I don't know, and some more",
        ),
        &mut set.options.common_short,
    );
}

pub(super) fn page(ui: &mut Ui, k: &mut Card, set: &mut Settings, d: &mut Drafts) {
    let about = tr("Программа их не исправляет и пишет с вашими заглавными", "Never corrected, written with your capitals");
    k.row(ui, tr("Мои слова", "My words"), about, 0.0);
    own(ui, k, set, d);
    let about = tr("Наберите коротко и пробел: программа напишет полностью", "Type the short form and a space");
    k.row(ui, tr("Сокращения", "Shortcuts"), about, 0.0);
    short(ui, k, set, d);
    ready(ui, k, set);
    let about = tr(
        "Не появятся ни в подсказках, ни в исправлениях. слов* закрывает все слова с таким началом",
        "Never suggested and never put in. word* covers everything that starts like this",
    );
    k.row(ui, tr("Чёрный список", "Blacklist"), about, 0.0);
    let hint = tr("Слово или начало со звёздочкой", "A word, or a beginning with a star");
    word_list(ui, k, "banned", 2, &mut set.lists.banned, &mut d.banned, &mut d.at, hint);
}

#[cfg(test)]
mod tests {
    #[test]
    fn several_words_at_once_and_no_repeats() {
        let mut list = vec!["Аксель".to_string()];
        let mut draft = "кринж, аксель; ору".to_string();
        super::add(&mut list, &mut draft);
        assert_eq!(list, ["ору", "кринж", "Аксель"]);
        assert!(draft.is_empty());
    }
}
