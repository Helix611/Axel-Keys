//! Render the real pages on an offscreen texture. No global input, hooks, visible window, personal
//! profile, clipboard or notification area. See train/capture.py for image and video encoding.
use super::*;
use crate::{gfx::Gfx, ui::Events};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::{Mutex, RwLock, mpsc::channel},
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

fn test_profile() {
    let data = crate::model::map(&PathBuf::from(std::env::var_os("AXELKEYS_MODEL").unwrap())).unwrap();
    let mut engine = engine::Engine::open(data).unwrap();
    let mut settings = Settings::default();
    settings.welcomed = WELCOME;
    // Count actual corrections of sample inputs. No personal stats or saved texts in the demo.
    let mut stats = store::Stats::default();
    let field = engine::Field { before: "", from_start: true, troll: false };
    for word in ["ghbdtn", "прмвте", "првиет", "безотвецтвенный", "ответветственность", "какдела"]
    {
        let today = stats.today();
        today.words += 1;
        if let Some(fix) = engine.correct_base(&field, word, &settings.options) {
            today.fixed += 1;
            today.saved += (word.chars().count() + fix.text.chars().count()) as u32;
        }
    }
    assert!(
        SHARED
            .set(Shared {
                engine: Mutex::new(engine),
                me: Default::default(),
                settings: RwLock::new(settings),
                stats: Mutex::new(stats),
                gate: Default::default(),
                suggestion: Default::default(),
                requested: Default::default(),
                live: Default::default(),
                front: Default::default(),
                worker: channel().0,
                overlay: Overlay,
                probe: Mutex::new(channel().0),
                main_window: Default::default(),
                input_thread: Default::default(),
            })
            .is_ok()
    );
}

struct View {
    ui: Ui,
    pages: Pages,
    w: u32,
    h: u32,
}

impl View {
    fn step(&mut self, events: Events) {
        self.ui.begin(self.w as f32, self.h as f32, events, 1.0 / 30.0);
        assert!(self.pages.show(&mut self.ui) == Act::None);
        assert!(self.ui.end());
    }

    fn settle(&mut self) {
        for _ in 0..60 {
            self.step(Events::default());
            if !self.ui.moving {
                return;
            }
        }
    }

    fn press(&mut self, frame: usize, x: f32, y: f32) {
        self.step(Events {
            mouse: [x, y],
            pressed: frame == 0,
            down: frame == 0,
            released: frame == 1,
            ..Default::default()
        });
    }

    fn save(&self, to: PathBuf) {
        let bytes = self.ui.g.bgra();
        assert_eq!(bytes.len(), self.w as usize * self.h as usize * 4);
        assert!(bytes.chunks_exact(4).any(|p| p[0] < 60));
        assert!(bytes.chunks_exact(4).any(|p| p[0] > 200));
        fs::write(to, bytes).unwrap();
    }
}

#[test]
#[ignore = "requires DX12, AXELKEYS_MODEL and an empty scratch profile"]
fn render_pages() {
    let out = PathBuf::from(std::env::var_os("AXELKEYS_CAPTURE").unwrap());
    assert_eq!(store::dir(), out.join("profile"));
    assert!(!store::dir().exists());
    fs::create_dir_all(&out).unwrap();
    test_profile();
    // AXELKEYS_SIZE=960x640 renders at the smallest window size.
    let size = std::env::var("AXELKEYS_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))));
    let (w, h): (i32, i32) = size.unwrap_or((1080, 740));
    let inst = unsafe { GetModuleHandleW(None).unwrap() };
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            None,
            WS_POPUP,
            0,
            0,
            w,
            h,
            None,
            None,
            Some(inst.into()),
            None,
        )
        .unwrap()
    };
    let gfx = Gfx::new(hwnd.0 as isize, inst.0 as isize, w as u32, h as u32, false).unwrap();
    let mut v = View { ui: Ui::new(gfx, 1.0, 0.0, false), pages: Pages::new(Page::Home), w: w as u32, h: h as u32 };
    // AXELKEYS_ACCENT=bf5af2: every page with a highlight colour of the person's own.
    if let Some(hex) = std::env::var("AXELKEYS_ACCENT").ok().and_then(|h| u32::from_str_radix(&h, 16).ok()) {
        let c = crate::backdrop::rgb(hex);
        write(&shared().settings).accent = Some(c);
        v.ui.accent_color = Some(c.map(|x| x as f32 / 255.0));
    }
    let all = [Page::Home, Page::Train, Page::Text, Page::Sounds, Page::Settings];
    for lang in [UiLang::Ru, UiLang::En] {
        for light in [false, true] {
            for eco in [false, true] {
                let name =
                    format!("{lang:?}-{}-{}", if light { "light" } else { "dark" }, if eco { "eco" } else { "full" });
                {
                    let mut s = write(&shared().settings);
                    (s.lang, s.eco, s.theme) = (lang, eco, if light { Theme::Light } else { Theme::Dark });
                }
                crate::set_lang(lang);
                lock(&shared().live).ru = lang == UiLang::Ru;
                v.ui.light = light as u8 as f32;
                v.ui.set_eco(eco);
                v.pages = Pages::new(Page::Home);
                for (i, page) in all.into_iter().enumerate() {
                    let y = NAV + 21.0 + 44.0 * i as f32;
                    v.press(0, 100.0, y);
                    v.press(1, 100.0, y);
                    v.settle();
                    assert_eq!(v.pages.page, page);
                    v.save(out.join(format!("{name}-{page:?}.bgra")));
                }
                v.pages.open_updates(&mut v.ui);
                v.settle();
                assert_eq!(v.pages.folds.open, Some("about"));
                assert_eq!(v.pages.page, Page::Settings);
                v.save(out.join(format!("{name}-About.bgra")));
                (v.w, v.h) = (960, 640);
                v.ui.g.resize(v.w, v.h);
                v.pages = Pages::new(Page::Home);
                v.pages.open_updates(&mut v.ui);
                v.settle();
                assert!(v.pages.scroll > 0.0 && v.pages.scroll < 520.0, "{}", v.pages.scroll);
                v.save(out.join(format!("{name}-Small.bgra")));
                (v.w, v.h) = (w as u32, h as u32);
                v.ui.g.resize(v.w, v.h);
                println!("{name}: 5 pages and update controls at both sizes");
            }
        }
    }
    if std::env::var_os("AXELKEYS_NEWS").is_some() {
        // The list of versions: opened by its button, scrolled, closed by Escape and by the cross.
        for lang in [UiLang::Ru, UiLang::En] {
            for (light, eco, size) in [(false, false, (1080, 740)), (true, false, (1080, 740)), (false, false, (960, 640)), (true, false, (960, 640)), (false, true, (960, 640)), (true, true, (960, 640))] {
                {
                    let mut s = write(&shared().settings);
                    (s.lang, s.eco, s.theme) = (lang, eco, if light { Theme::Light } else { Theme::Dark });
                }
                crate::set_lang(lang);
                lock(&shared().live).ru = lang == UiLang::Ru;
                v.ui.light = light as u8 as f32;
                v.ui.set_eco(eco);
                (v.w, v.h) = size;
                v.ui.g.resize(v.w, v.h);
                v.pages = Pages::new(Page::Home);
                v.settle();
                let name = format!("news-{lang:?}-{}{}-{}", if light { "light" } else { "dark" }, if eco { "-eco" } else { "" }, size.0);
                v.save(out.join(format!("{name}-closed.bgra")));
                let button = v.h as f32 - 49.0;
                v.press(0, 100.0, button);
                v.press(1, 100.0, button);
                v.settle();
                assert!(v.pages.news.is_some());
                v.save(out.join(format!("{name}-top.bgra")));
                // A press on the side panel under the sheet does nothing.
                v.press(0, 60.0, NAV + 65.0);
                v.press(1, 60.0, NAV + 65.0);
                assert!(v.pages.news.is_some() && v.pages.page == Page::Home);
                v.step(Events { wheel: -6.0, mouse: [500.0, 300.0], ..Default::default() });
                v.settle();
                v.save(out.join(format!("{name}-middle.bgra")));
                v.step(Events { wheel: -500.0, mouse: [500.0, 300.0], ..Default::default() });
                v.settle();
                v.save(out.join(format!("{name}-end.bgra")));
                v.step(Events { escape: true, ..Default::default() });
                assert!(v.pages.news.is_none());
                v.press(0, 100.0, button);
                v.press(1, 100.0, button);
                v.settle();
                let (sw, sh) = (700.0f32.min(v.w as f32 - 40.0), 760.0f32.min(v.h as f32 - 60.0));
                let (x, y) = ((v.w as f32 + sw) / 2.0 - 34.0, ((v.h as f32 - sh) / 2.0).max(46.0) + 36.0);
                v.press(0, x, y);
                v.press(1, x, y);
                assert!(v.pages.news.is_none());
            }
        }
        (v.w, v.h) = (w as u32, h as u32);
        v.ui.g.resize(v.w, v.h);
    }
    if std::env::var_os("AXELKEYS_FIND").is_some() {
        // The search: its field, its list, and the way to every setting of its table.
        for (lang, light, eco, size) in [(UiLang::Ru, false, false, (960, 640)), (UiLang::En, true, false, (1080, 740)), (UiLang::Ru, true, true, (960, 640)), (UiLang::En, false, true, (960, 640))] {
            {
                let mut s = write(&shared().settings);
                (s.lang, s.eco, s.theme) = (lang, eco, if light { Theme::Light } else { Theme::Dark });
            }
            crate::set_lang(lang);
            v.ui.light = light as u8 as f32;
            v.ui.set_eco(eco);
            (v.w, v.h) = size;
            v.ui.g.resize(v.w, v.h);
            // Corrections of a test being typed stay off under the search and come back after it.
            let help = std::mem::replace(&mut write(&shared().settings).drill.help, true);
            v.pages = Pages::new(Page::Train);
            v.settle();
            let letter = v.pages.trainer.upcoming()[0].chars().next().unwrap();
            v.step(Events { chars: vec![letter], ..Default::default() });
            v.step(Events { find: true, ..Default::default() });
            for _ in 0..3 {
                v.step(Events { chars: vec!['а'], ..Default::default() });
                assert!(!PRACTICE.load(SeqCst) && !TRAINING.load(SeqCst));
                assert!(!v.pages.trainer.busy());
            }
            v.step(Events { escape: true, ..Default::default() });
            v.step(Events { escape: true, ..Default::default() });
            assert!(PRACTICE.load(SeqCst) && TRAINING.load(SeqCst));
            write(&shared().settings).drill.help = help;
            v.pages = Pages::new(Page::Home);
            v.settle();
            PRACTICE.store(false, SeqCst);
            TRAINING.store(false, SeqCst);
            let name = format!("find-{lang:?}-{}{}", if light { "light" } else { "dark" }, if eco { "-eco" } else { "" });
            v.pages = Pages::new(Page::Home);
            v.settle();
            v.save(out.join(format!("{name}-closed.bgra")));
            v.press(0, 100.0, 106.0);
            v.press(1, 100.0, 106.0);
            v.settle();
            assert!(v.pages.find.open);
            v.save(out.join(format!("{name}-empty.bgra")));
            let ask = if lang == UiLang::Ru { "выключить звук" } else { "turn off sound" };
            v.step(Events { chars: ask.chars().collect(), ..Default::default() });
            v.settle();
            v.save(out.join(format!("{name}-results.bgra")));
            v.step(Events { arrows: 1, ..Default::default() });
            // Escape empties the field, then closes it; the window stays.
            v.step(Events { escape: true, ..Default::default() });
            assert!(v.pages.find.open);
            v.step(Events { chars: "щщщщ".chars().collect(), ..Default::default() });
            v.settle();
            v.save(out.join(format!("{name}-nothing.bgra")));
            v.step(Events { escape: true, ..Default::default() });
            v.step(Events { escape: true, ..Default::default() });
            assert!(!v.pages.find.open);
            // Ctrl+F, an arrow and Enter.
            v.step(Events { find: true, ..Default::default() });
            v.step(Events { chars: ask.chars().collect(), ..Default::default() });
            v.step(Events { arrows: 1, ..Default::default() });
            v.step(Events { chars: vec!['\r'], ..Default::default() });
            assert!(!v.pages.find.open);
            assert_eq!(v.pages.page, Page::Sounds);
            for (i, e) in find::ALL.iter().enumerate() {
                v.pages = Pages::new(Page::Home);
                v.pages.jump(&mut v.ui, e);
                for _ in 0..40 {
                    v.step(Events::default());
                }
                let (main, other) = find::lit();
                assert!(main || other, "{name}: entry {i} has no row");
                if !main {
                    println!("{name}: entry {i} shows its stand-in");
                }
                if !eco || i % 9 == 0 {
                    v.save(out.join(format!("{name}-to-{i:03}.bgra")));
                }
            }
        }
        (v.w, v.h) = (w as u32, h as u32);
        v.ui.g.resize(v.w, v.h);
    }
    if std::env::var_os("AXELKEYS_COST").is_some() {
        // What a frame costs on the busiest page, full graphics against medium, the card included.
        {
            let mut s = write(&shared().settings);
            (s.lang, s.eco, s.theme) = (UiLang::Ru, false, Theme::Dark);
        }
        v.ui.set_eco(false);
        v.ui.light = 0.0;
        v.pages = Pages::new(Page::Home);
        v.press(0, 100.0, NAV + 21.0 + 44.0 * 4.0);
        v.press(1, 100.0, NAV + 21.0 + 44.0 * 4.0);
        v.settle();
        for (name, frozen) in [("full", false), ("medium", true), ("full", false), ("medium", true)] {
            v.ui.g.set_back(crate::gfx::Back::Silk, frozen, 0.0, 0.5);
            for _ in 0..10 {
                v.step(Events { mouse: [500.0, 300.0], ..Default::default() });
            }
            v.ui.g.wait();
            let t = std::time::Instant::now();
            for k in 0..120 {
                v.step(Events { mouse: [400.0 + k as f32, 300.0], ..Default::default() });
                v.ui.g.wait();
            }
            println!("frame {name}: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 120.0);
        }
    }
    if std::env::var_os("AXELKEYS_TRAINER").is_some() {
        // A short test typed at a person's pace, with a slip, then its results; and the new section.
        crate::set_lang(UiLang::Ru);
        {
            let mut s = write(&shared().settings);
            (s.lang, s.eco, s.theme) = (UiLang::Ru, false, Theme::Dark);
            (s.drill.mode, s.drill.words) = (crate::store::DrillMode::Words, 10);
            s.accent = Some([0xbf, 0x5a, 0xf2]);
            (s.drill.signs, s.drill.caps) = (true, true);
        }
        lock(&shared().live).ru = true;
        v.ui.light = 0.0;
        v.ui.set_eco(false);
        v.ui.accent_color = Some([0xbf as f32 / 255.0, 0x5a as f32 / 255.0, 0xf2 as f32 / 255.0]);
        v.pages = Pages::new(Page::Home);
        v.press(0, 100.0, NAV + 65.0);
        v.press(1, 100.0, NAV + 65.0);
        v.settle();
        let words = v.pages.trainer.upcoming();
        assert!(words.len() >= 10, "{words:?}");
        let text = words[..10].join(" ");
        for (i, c) in text.chars().enumerate() {
            let c = if i == 2 { 'ы' } else { c };
            std::thread::sleep(std::time::Duration::from_millis(if i % 9 == 0 { 260 } else { 140 }));
            v.step(Events { chars: vec![c], ..Default::default() });
            if i == 20 {
                v.save(out.join("trainer-typing.bgra"));
            }
        }
        v.settle();
        v.save(out.join("trainer-result.bgra"));
        v.step(Events { chars: vec!['\t'], ..Default::default() });
        v.settle();
        v.press(0, 1031.0, 270.0);
        v.press(1, 1031.0, 270.0);
        v.settle();
        v.save(out.join("trainer-gear.bgra"));
        v.press(0, 1031.0, 270.0);
        v.press(1, 1031.0, 270.0);
        v.pages.scroll = 560.0;
        v.settle();
        v.save(out.join("trainer-history.bgra"));
        write(&shared().settings).drill.mode = crate::store::DrillMode::Rain;
        v.pages = Pages::new(Page::Train);
        v.settle();
        v.step(Events { chars: vec!['\r'], ..Default::default() });
        for i in 0..150 {
            std::thread::sleep(std::time::Duration::from_millis(33));
            let chars = if i % 25 == 24 { vec!['а'] } else { vec![] };
            v.step(Events { chars, ..Default::default() });
        }
        v.save(out.join("trainer-rain.bgra"));
        write(&shared().settings).drill.mode = crate::store::DrillMode::Words;
        v.pages = Pages::new(Page::Settings);
        v.pages.folds.open = Some("colors");
        v.settle();
        v.save(out.join("settings-colors.bgra"));
    }
    if std::env::var_os("AXELKEYS_DOCS").is_some() {
        // The pictures of `docs`: dark, Russian, with made-up round numbers and nothing personal.
        crate::set_lang(UiLang::Ru);
        {
            let mut s = write(&shared().settings);
            (s.lang, s.eco, s.theme, s.accent) = (UiLang::Ru, false, Theme::Dark, None);
            s.drill = Default::default();
        }
        v.ui.accent_color = None;
        v.ui.light = 0.0;
        v.ui.set_eco(false);
        let today = store::today();
        {
            let mut stats = lock(&shared().stats);
            stats.days.clear();
            for (ago, fixed) in [14, 11, 17, 9, 13, 16, 8, 12, 15, 10].into_iter().enumerate() {
                let day = store::Day { fixed, undone: 0, completed: fixed / 4, saved: fixed * 7, words: fixed * 11 };
                stats.days.insert(today - ago as u32, day);
            }
        }
        {
            let mut live = lock(&shared().live);
            live.ru = true;
            live.next = vec![('о', 0.34), ('а', 0.21), ('е', 0.15), ('и', 0.10), ('р', 0.07), ('т', 0.05)];
        }
        let mut drill = store::Drill { scale: 1, ..Default::default() };
        for (i, (wpm, accuracy)) in [(44.0, 93.0), (47.0, 95.0), (46.0, 94.0), (51.0, 96.0), (49.0, 92.0), (53.0, 95.0), (52.0, 97.0), (55.0, 94.0), (54.0, 96.0), (58.0, 96.0)].into_iter().enumerate() {
            drill.runs.push(store::Run {
                day: today - (9 - i as u32) / 2,
                mode: store::DrillMode::Time,
                amount: 30,
                level: 0,
                ru: true,
                help: false,
                wpm,
                accuracy,
                words: 0,
                raw: wpm + 4.0,
                consistency: 74.0,
                seconds: 30.0,
                dict: 1,
                signs: false,
                digits: false,
            });
        }
        for ago in 0..5 {
            drill.days.insert(today - ago, 90 + 60 * ago);
        }
        store::save_drill(&drill);
        let size = (v.w, v.h);
        (v.w, v.h) = (1080, 740);
        v.ui.g.resize(v.w, v.h);
        for (page, name) in [(Page::Home, "home"), (Page::Train, "training"), (Page::Sounds, "sounds"), (Page::Text, "text")] {
            v.pages = Pages::new(page);
            v.settle();
            v.settle();
            v.save(out.join(format!("docs-{name}.bgra")));
        }
        (v.w, v.h) = size;
        v.ui.g.resize(v.w, v.h);
    }
    if std::env::var_os("AXELKEYS_DEMO").is_some() {
        crate::set_lang(UiLang::Ru);
        {
            let mut s = write(&shared().settings);
            (s.lang, s.eco, s.theme) = (UiLang::Ru, false, Theme::Dark);
        }
        lock(&shared().live).ru = true;
        v.ui.light = 0.0;
        v.ui.set_eco(false);
        v.pages = Pages::new(Page::Home);
        v.settle();
        let mut movie = fs::File::create(out.join("demo.bgra")).unwrap();
        // The film of the website, 246 frames: home, text, sounds, training and home again. With
        // AXELKEYS_DOCS as well it shows the same made-up numbers as the pictures.
        for (i, duration) in [(0, 60), (2, 60), (3, 56), (1, 60), (0, 10)] {
            for frame in 0..duration {
                if frame < 2 {
                    v.press(frame, 100.0, NAV + 21.0 + 44.0 * i as f32);
                } else {
                    v.step(Events::default());
                }
                movie.write_all(&v.ui.g.bgra()).unwrap();
            }
        }
    }
    if std::env::var_os("AXELKEYS_BACKS").is_some() {
        // Every background of the settings, medium graphics too, on the home page and on the colours.
        use crate::gfx::Back;
        // A made-up photo: a warm sky over dark hills.
        let (pw, ph) = (1600u32, 1000u32);
        let mut picture = b"AKBG".to_vec();
        picture.extend([pw, ph].into_iter().flat_map(u32::to_le_bytes));
        for y in 0..ph {
            for x in 0..pw {
                let (u, t) = (x as f32 / pw as f32, y as f32 / ph as f32);
                let hill = 0.68 + 0.09 * (u * 7.0).sin() + 0.04 * (u * 19.0).sin();
                let sun = (1.0 - ((u - 0.7).hypot((t - 0.3) * 0.63) * 9.0)).clamp(0.0, 1.0);
                let rgb = if t > hill { [0.07, 0.10, 0.12] } else { [0.95 - 0.5 * (1.0 - t) + sun, 0.45 + 0.25 * t + sun, 0.75 - 0.35 * t] };
                picture.extend([rgb[2], rgb[1], rgb[0], 1.0].map(|c: f32| (c.clamp(0.0, 1.0) * 255.0) as u8));
            }
        }
        fs::write(store::dir().join("background.bgra"), picture).unwrap();
        crate::set_lang(UiLang::Ru);
        lock(&shared().live).ru = true;
        v.ui.set_eco(false);
        let kinds = [("flat", "builtin:flat", Back::Flat), ("gradient", "builtin:gradient", Back::Gradient), ("own", "own", Back::Photo), ("medium", "", Back::Silk)];
        for (name, value, kind) in kinds {
            for light in [false, true] {
                {
                    let mut s = write(&shared().settings);
                    (s.lang, s.eco, s.theme) = (UiLang::Ru, false, if light { Theme::Light } else { Theme::Dark });
                    (s.background, s.graphics_mid) = (value.into(), name == "medium");
                }
                v.ui.light = light as u8 as f32;
                v.ui.g.set_photo(if kind == Back::Photo { crate::backdrop::load() } else { None }, 1);
                let (mid, dim, blur) = {
                    let s = read(&shared().settings);
                    (s.graphics_mid, s.bg_dim, s.bg_blur)
                };
                v.ui.g.set_back(kind, mid, dim, blur);
                let way = if light { "light" } else { "dark" };
                for (page, fold) in [(Page::Home, None), (Page::Settings, Some("colors"))] {
                    v.pages = Pages::new(page);
                    v.pages.folds.open = fold;
                    v.settle();
                    v.settle();
                    v.save(out.join(format!("b-{name}-{way}-{page:?}.bgra")));
                }
                // The end of the section, where the background itself is chosen.
                v.pages.scroll = 420.0;
                v.settle();
                v.save(out.join(format!("b-{name}-{way}-choice.bgra")));
            }
        }
        v.ui.g.set_photo(None, 0);
        v.ui.g.set_back(Back::Silk, false, 0.45, 0.5);
        {
            let mut s = write(&shared().settings);
            (s.background, s.graphics_mid) = (String::new(), false);
        }
    }
    if std::env::var_os("AXELKEYS_EXTRA").is_some() {
        // Everything behind a click: open sections scrolled through, the questions, the setup and
        // the other modes of the trainer. Language and theme from AXELKEYS_EXTRA, e.g. `ru-dark`.
        let way = std::env::var("AXELKEYS_EXTRA").unwrap();
        let lang = if way.starts_with("en") { UiLang::En } else { UiLang::Ru };
        let light = way.contains("light");
        {
            let mut s = write(&shared().settings);
            (s.lang, s.eco, s.theme) = (lang, way.contains("eco"), if light { Theme::Light } else { Theme::Dark });
            s.lists.own = ["Аксель", "кринжово", "AxelTech"].map(String::from).to_vec();
            s.lists.short = vec![("нн".into(), "безымянный".into())];
        }
        crate::set_lang(lang);
        lock(&shared().live).ru = lang == UiLang::Ru;
        v.ui.light = light as u8 as f32;
        v.ui.set_eco(way.contains("eco"));
        {
            let mut seen = lock(&crate::probe::SEEN);
            for (n, c) in [("telegram", crate::apps::Class::Normal), ("code", crate::apps::Class::Code), ("keepass", crate::apps::Class::Passwords), ("dota2", crate::apps::Class::Game), ("mstsc", crate::apps::Class::Remote)] {
                seen.push((n.to_string(), c));
            }
        }
        for (page, folds) in [(Page::Text, &["typos", "signs", "words", "suggest", "undo"][..]), (Page::Settings, &["colors", "look", "apps", "learn", "about"][..])] {
            for &fold in folds {
                v.pages = Pages::new(page);
                v.pages.folds.open = Some(fold);
                v.settle();
                v.settle();
                let room = (v.pages.height - (v.h as f32 - 40.0)).max(0.0);
                let mut at = 0.0f32;
                let mut n = 0;
                loop {
                    v.pages.scroll = at.min(room);
                    v.settle();
                    v.save(out.join(format!("x-{fold}-{n}.bgra")));
                    if at >= room || n > 5 {
                        break;
                    }
                    (at, n) = (at + 560.0, n + 1);
                }
            }
        }
        write(&shared().settings).welcomed = 0;
        v.pages = Pages::new(Page::Home);
        let (w, h) = (v.w as f32, v.h as f32);
        let (next_x, next_y) = ((w + 620.0) / 2.0 - 60.0, (h + 480.0) / 2.0 - 44.0);
        for step in 0..7 {
            v.settle();
            v.save(out.join(format!("x-welcome-{step}.bgra")));
            if step < 6 {
                v.press(0, next_x, next_y);
                v.press(1, next_x, next_y);
            }
        }
        write(&shared().settings).welcomed = WELCOME;
        use crate::store::DrillMode as M;
        for (name, mode) in [("time", M::Time), ("sayings", M::Sayings), ("zen", M::Zen), ("custom", M::Custom), ("duel", M::Duel), ("clean", M::Clean), ("weak", M::Weak), ("rain", M::Rain)] {
            {
                let mut s = write(&shared().settings);
                s.drill.mode = mode;
                s.drill.keys = true;
            }
            v.pages = Pages::new(Page::Train);
            v.settle();
            v.save(out.join(format!("x-train-{name}.bgra")));
        }
        // The end of the game: one life, fast words, and nothing typed.
        {
            let mut s = write(&shared().settings);
            (s.drill.mode, s.drill.rain_lives, s.drill.rain_speed) = (M::Rain, 1, 2);
        }
        v.pages = Pages::new(Page::Train);
        v.settle();
        v.step(Events { chars: vec!['\r'], ..Default::default() });
        for _ in 0..900 {
            v.step(Events::default());
        }
        v.save(out.join("x-rain-over.bgra"));
        // The test settings, then a finished test with its words, at any size of the window.
        {
            let mut s = write(&shared().settings);
            (s.drill.mode, s.drill.words, s.drill.keys) = (M::Words, 10, false);
        }
        v.pages = Pages::new(Page::Train);
        v.settle();
        let text = v.pages.trainer.upcoming()[..10].join(" ");
        for (name, y) in [("gear", 270.0), ("gear-low", 314.0)] {
            v.pages = Pages::new(Page::Train);
            v.settle();
            v.press(0, w - 49.0, y);
            v.press(1, w - 49.0, y);
            v.settle();
            v.save(out.join(format!("x-{name}.bgra")));
        }
        v.pages = Pages::new(Page::Train);
        v.settle();
        let text = if v.pages.trainer.upcoming().join(" ").starts_with(&text) { text } else { v.pages.trainer.upcoming()[..10].join(" ") };
        for c in text.chars() {
            std::thread::sleep(std::time::Duration::from_millis(60));
            v.step(Events { chars: vec![c], ..Default::default() });
        }
        v.settle();
        v.save(out.join("x-result.bgra"));
    }
    drop(v);
    unsafe { DestroyWindow(hwnd).unwrap() };
}

/// Processor time of the whole program so far, the driver's threads included.
fn spent() -> std::time::Duration {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut made, mut ended, mut kernel, mut user) = Default::default();
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut made, &mut ended, &mut kernel, &mut user).unwrap() };
    let n = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    std::time::Duration::from_nanos((n(kernel) + n(user)) * 100)
}

/// How long the window takes to open and what a picture costs, on an offscreen texture.
/// `cargo test -p axelkeys --profile tool -- --ignored window_costs --nocapture`
#[test]
#[ignore = "a measurement: requires DX12 and AXELKEYS_MODEL"]
fn window_costs() {
    use std::time::Instant;
    test_profile();
    crate::set_lang(UiLang::Ru);
    let inst = unsafe { GetModuleHandleW(None).unwrap() };
    let hwnd = unsafe {
        CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WS_POPUP, 0, 0, 1080, 740, None, None, Some(inst.into()), None).unwrap()
    };
    let mut view = None;
    for _ in 0..8 {
        drop(view.take());
        let (t, c) = (Instant::now(), spent());
        let gfx = Gfx::new(hwnd.0 as isize, inst.0 as isize, 1080, 740, false).unwrap();
        let made = t.elapsed();
        let mut v = View { ui: Ui::new(gfx, 1.0, 0.0, false), pages: Pages::new(Page::Home), w: 1080, h: 740 };
        v.step(Events::default());
        v.ui.g.wait();
        println!(
            "open: card {:.0} ms, first picture {:.0} ms, processor {:.0} ms",
            made.as_secs_f64() * 1000.0,
            t.elapsed().as_secs_f64() * 1000.0,
            (spent() - c).as_secs_f64() * 1000.0
        );
        view = Some(v);
    }
    let mut v = view.unwrap();
    for page in [Page::Home, Page::Settings] {
        v.pages = Pages::new(page);
        v.settle();
        for again in [false, true, false, true] {
            const N: u32 = 300;
            v.ui.g.wait();
            let (t, c) = (Instant::now(), spent());
            for _ in 0..N {
                if again {
                    assert!(v.ui.again(0.2));
                } else {
                    v.step(Events::default());
                }
                v.ui.g.wait();
            }
            println!(
                "{page:?} {}: {:.2} ms, processor {:.2} ms a picture",
                if again { "background only" } else { "whole page" },
                t.elapsed().as_secs_f64() * 1000.0 / N as f64,
                (spent() - c).as_secs_f64() * 1000.0 / N as f64
            );
        }
    }
    drop(v);
    unsafe { DestroyWindow(hwnd).unwrap() };
}
