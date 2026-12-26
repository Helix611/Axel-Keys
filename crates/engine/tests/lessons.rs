//! With the real model: MODEL=<file> cargo test -p engine --release -- --ignored
use engine::*;

#[test]
#[ignore]
fn one_undo_is_an_accident_two_are_a_wish() {
    let data = std::fs::read(std::env::var("MODEL").unwrap()).unwrap();
    let mut e = Engine::open(Box::leak(data.into_boxed_slice())).unwrap();
    let mut me = Personal::default();
    let o = Options { capitals: false, ..Options::default() };
    let f = Field { before: "ну ", from_start: true, troll: false };
    let fix = |e: &mut Engine, me: &Personal, w: &str| e.correct(&f, w, me, &o).map(|x| x.text);
    let back = |a: &str, b: &str| Lesson::Returned { typed: a.into(), offered: b.into() };
    let anew = |a: &str, b: &str| Lesson::Rewrote { typed: a.into(), offered: a.into(), wanted: b.into() };

    // A clear slip taken back by accident is still fixed next time, and left alone after a second refusal.
    let offered = fix(&mut e, &me, "првиет").unwrap();
    e.lesson(&back("првиет", &offered), &mut me);
    assert!(me.keep.is_empty());
    assert_eq!(fix(&mut e, &me, "првиет").as_ref(), Some(&offered));
    e.lesson(&back("првиет", &offered), &mut me);
    assert!(me.keep.contains_key("првиет"));
    assert_eq!(fix(&mut e, &me, "првиет"), None);
    // The person then corrects it by hand: it was a slip after all.
    e.lesson(&anew("првиет", "привет"), &mut me);
    assert!(!me.keep.contains_key("првиет"));
    assert_eq!(fix(&mut e, &me, "првиет"), Some("привет".into()));

    // Their own word for something the program does not know.
    assert_ne!(fix(&mut e, &me, "вайпкд"), Some("вайбкод".into()));
    e.lesson(&anew("вайпкд", "вайбкод"), &mut me);
    e.lesson(&anew("вайпкд", "вайбкод"), &mut me);
    assert_eq!(fix(&mut e, &me, "вайпкд"), Some("вайбкод".into()));
    // And its undo takes the replacement away.
    e.lesson(&back("вайпкд", "вайбкод"), &mut me);
    assert_ne!(fix(&mut e, &me, "вайпкд"), Some("вайбкод".into()));

    // A change of mind between two real words is not a lesson.
    e.lesson(&anew("дом", "дома"), &mut me);
    e.lesson(&anew("дом", "дома"), &mut me);
    assert_eq!(fix(&mut e, &me, "дом"), None);
}

#[test]
#[ignore]
fn one_correction_by_hand_is_enough() {
    let data = std::fs::read(std::env::var("MODEL").unwrap()).unwrap();
    let mut e = Engine::open(Box::leak(data.into_boxed_slice())).unwrap();
    let o = Options { capitals: false, ..Options::default() };
    let f = |b| Field { before: b, from_start: true, troll: false };
    let anew = |a: &str, b: &str| Lesson::Rewrote { typed: a.into(), offered: a.into(), wanted: b.into() };
    let mut me = Personal::default();
    let fix = |e: &mut Engine, me: &Personal, b, w: &str| e.correct(&f(b), w, me, &o).map(|x| x.text);

    // The program did not see a mistake; the person did.
    let odd = ["прфвт", "пртфвт", "прмгвт", "пфувкт"]
        .into_iter()
        .find(|w| fix(&mut e, &me, "ну ", w).as_deref() != Some("привет"))
        .unwrap();
    e.lesson(&anew(odd, "привет"), &mut me);
    assert_eq!(fix(&mut e, &me, "ну ", odd).as_deref(), Some("привет"));
    assert_eq!(fix(&mut e, &me, "ну ", &format!("П{}", &odd[2..])).as_deref(), Some("Привет"));
    // Taken back: not wanted after all.
    e.lesson(&Lesson::Returned { typed: odd.into(), offered: "привет".into() }, &mut me);
    assert_ne!(fix(&mut e, &me, "ну ", odd).as_deref(), Some("привет"));

    // A typo typed many times and left like that gives way once it is corrected.
    for _ in 0..5 {
        e.learn("ну прикрр", &mut me);
    }
    assert!(me.knows("прикрр"));
    assert_eq!(fix(&mut e, &me, "ну ", "прикрр"), None);
    e.lesson(&anew("прикрр", "прикол"), &mut me);
    assert_eq!(fix(&mut e, &me, "ну ", "прикрр").as_deref(), Some("прикол"));

    // Real words mixed up often: the sentence decides.
    for _ in 0..3 {
        e.lesson(&anew("дом", "дома"), &mut me);
    }
    assert_eq!(fix(&mut e, &me, "мы купили новый ", "дом"), None);
    println!("я сейчас сижу дом -> {:?}", fix(&mut e, &me, "я сейчас сижу ", "дом"));

    // Something else instead is no correction, and secrets are never kept.
    let n = me.habits.swaps.len();
    e.lesson(&anew("машинв", "велосипед"), &mut me);
    e.lesson(&anew("gT7#kq9Zx", "gT7#kq9Zy"), &mut me);
    e.lesson(&Lesson::Draft { typed: "прив".into(), wanted: "привет".into() }, &mut me);
    e.lesson(&Lesson::Draft { typed: "дома".into(), wanted: "домой".into() }, &mut me);
    assert_eq!(me.habits.swaps.len(), n);
}
