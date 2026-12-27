use super::costs::Part;
use super::list::{List, Mode, View, What};
use super::list_tests::{COST, LINE, bar, list, report};
use super::model::Kind;
use super::tips::{how_to_read, tip};

#[test]
fn pointing_finds_the_stretch_over_the_line_and_the_slivers() {
    let l = list();
    let what = |m: Mode, x: f64| {
        let item = &l.items[1];
        item.hit(m, x, 1000.0).map(|i| item.bars[i].what)
    };
    assert_eq!(what(LINE, 0.1), None);
    assert_eq!(what(LINE, 0.3), Some(What::Stretch(Some(Kind::Llm), 0)));
    // A pixel past the end still counts; further on does not.
    assert_eq!(what(LINE, 0.801), Some(What::Stretch(Some(Kind::Tool), 1)));
    assert_eq!(what(LINE, 0.81), None);
    assert!(matches!(
        what(COST, 0.1),
        Some(What::Money(Part::Startup, _))
    ));
    // The verifier has only its line.
    let v = &l.items[2];
    assert_eq!(
        v.hit(LINE, 0.85, 1000.0).map(|i| v.bars[i].what),
        Some(What::Life)
    );
}

#[test]
fn tips_say_what_a_bar_is() {
    let (r, l) = (report(), list());
    let say = |i: usize, f: fn(What) -> bool| tip(&r, &l, &l.items[i], bar(&l.items[i], f));
    let tests = say(1, |w| matches!(w, What::Stretch(Some(Kind::Tool), _)));
    // The hour is the reader's own.
    assert!(
        tests.ends_with(":04  在跑命令 4m00s，失败了：pytest"),
        "{tests}"
    );
    assert_eq!(
        say(1, |w| matches!(w, What::Money(Part::Startup, _))),
        "启动会话 · ~$0.10"
    );
    assert_eq!(say(3, |w| matches!(w, What::Sum(..))), "模型在想 · 30s");
    assert!(how_to_read(&l, View::Line, l.to_ms).contains(":10，"));
}

/// "09:10 to 08:55" read as less than a day and was two.
#[test]
fn a_report_over_several_days_says_which_day() {
    let (r, mut l) = (report(), list());
    let life = |l: &List| tip(&r, l, &l.items[1], bar(&l.items[1], |w| w == What::Life));
    assert!(!life(&l).contains('月'), "one day: {}", life(&l));
    assert!(!how_to_read(&l, View::Line, l.to_ms).contains('月'));
    l.to_ms += 2 * 24 * 60 * 60 * 1000;
    assert_eq!(
        how_to_read(&l, View::Line, l.to_ms).matches('月').count(),
        2
    );
    assert!(life(&l).contains('月'), "{}", life(&l));
}

/// "14:10 to 14:10" was the whole line for work of last year.
#[test]
fn a_report_of_another_day_says_which_day() {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    let mut l = list();
    let line = how_to_read(&l, View::Line, l.to_ms + 3 * DAY);
    assert_eq!(line.matches('月').count(), 1, "{line}");
    assert!(!line.contains('年'), "{line}");
    let line = how_to_read(&l, View::Line, l.to_ms + 430 * DAY);
    assert_eq!(line.matches('年').count(), 1, "{line}");
    l.to_ms += 2 * DAY;
    let line = how_to_read(&l, View::Line, l.to_ms + 430 * DAY);
    assert_eq!(line.matches('年').count(), 2, "{line}");
}
