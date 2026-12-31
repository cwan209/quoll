use captain_core::{CaptainMessageKind, Origin};
use serde_json::json;

use super::*;

const PR: &str = "https://github.com/acme/site/pull/41";

fn chat(rows: &[(&str, &str)]) -> Vec<Line> {
    let line = |(i, (who, text)): (usize, &(&str, &str))| Line {
        source: (*who == "p").then(|| format!("m_{i}")),
        at: format!("2026-12-27T10:00:0{i}Z"),
        text: (*text).to_owned(),
    };
    rows.iter().enumerate().map(line).collect()
}

/// Whether the order that the model found in `quote` counts for #41.
fn counts(rows: &[(&str, &str)], quote: &str, own: bool) -> bool {
    ends(rows, quote, "", own)
}

/// The same, where `came` ends a wait.
fn ends(rows: &[(&str, &str)], quote: &str, came: &str, own: bool) -> bool {
    goes_by(rows, quote, (quote, came), own)
}

/// The same, where Quoll goes by `words`.
fn goes_by(rows: &[(&str, &str)], words: &str, (quote, came): (&str, &str), own: bool) -> bool {
    let v = Verdict {
        pr: "acme/site#41".into(),
        say: Say::Merge,
        quote: quote.into(),
        came: came.into(),
        why: String::new(),
    };
    let known = [PR.to_owned(), PR.replace("41", "42")].into();
    let seen = ["https://github.com/acme/door/pull/77".to_owned()];
    stands(&chat(rows), &v, (PR, own, words), (&known, &seen)).is_some()
}

#[test]
fn only_the_persons_own_words_are_an_order() {
    let rows = [("q", "#41 好了，可以送走了"), ("p", "嗯，都送走吧")];
    assert!(counts(&rows, "都送走吧", true));
    assert!(counts(&rows, "嗯， 都送走吧", true));
    assert!(counts(&rows, "嗯,都送走吧", true));
    // Quoll's, nobody's, none, and a piece too short to say which message it is from.
    for quote in ["可以送走了", "合并 #41", "", "送走"] {
        assert!(!counts(&rows, quote, true), "{quote}");
    }
    assert!(counts(&[("q", "要合 #41 吗？"), ("p", "要")], "要", true));
}

#[test]
fn a_plain_hold_is_no_matter_for_the_model() {
    let go = ("p", "都送走吧");
    assert!(!counts(&[go, ("p", "先别合")], go.1, true));
    assert!(!counts(&[go, ("p", "#41 别合了")], go.1, true));
    assert!(counts(&[go, ("p", "#42 先别合")], go.1, true));
    assert!(!counts(&[("p", "#41 先别合"), go], go.1, true));
    // A slip of the pen; the first may be one for #41 itself.
    assert!(!counts(&[go, ("p", "夜校 49 先别合")], go.1, true));
    assert!(counts(&[go, ("p", "夜校 499 先别合")], go.1, true));
    let named = "#41 可以送走了";
    assert!(counts(&[("p", "#41 先别合"), ("p", named)], named, true));
    let both = "都送走吧，#41 先别合";
    assert!(!counts(&[("p", both)], both, true));
}

#[test]
fn a_wait_ends_with_the_persons_words_only() {
    let click = ("p", "Carla 点头后合并 #41 和 #42");
    let yes = ("p", "Carla 那边过了");
    assert!(ends(&[click, yes], click.1, yes.1, true));
    assert!(ends(&[click, yes], yes.1, yes.1, true));
    // Nothing said, said by Quoll, and said before.
    assert!(!ends(&[click, yes], click.1, "", true));
    assert!(!ends(&[click, ("q", yes.1)], click.1, yes.1, true));
    assert!(!ends(&[yes, click], click.1, yes.1, true));
    // "Rosa has not agreed yet. Merge #41 all the same?"
    let all_the_same = ("p", "合并 #41");
    let rows = [
        ("p", "#41 等 Rosa 点头再合"),
        ("q", "照样合并 #41 吗？"),
        all_the_same,
    ];
    assert!(ends(&rows, all_the_same.1, all_the_same.1, true));
    // It waits for #42 only.
    let other = ("p", "Rosa 点头后合并 #42");
    assert!(counts(&[other, ("p", "#41 送走吧")], "#41 送走吧", true));
}

#[test]
fn one_of_somebody_else_must_be_named() {
    assert!(!counts(&[("p", "都送走吧")], "都送走吧", false));
    for words in ["41 到 42 都送走吧", "#41 送走吧"] {
        assert!(counts(&[("p", words)], words, false), "{words}");
    }
    let asked = format!("Merge #41?\n{PR}");
    assert!(counts(&[("q", &asked), ("p", "do it")], "do it", false));
}

#[test]
fn a_yes_to_a_question_about_several_names_each() {
    // Real Claude, 12/30: cost two cards, with the hold right before it.
    let two = "珠子店的 #41、#42 也还没合，我一并停下。这两个还要照原来说的，通过后就合吗？";
    let yes = "对，那两个照旧，过了就合";
    let rows = [("p", "都合了吧"), ("p", "先别合"), ("q", two), ("p", yes)];
    assert!(counts(&rows, yes, false));
    let after = [&rows[..], &[("p", "先别合")]].concat();
    assert!(!counts(&after, yes, false));
    let below = |q: &'static str| [&rows[..3], &[("q", q), ("p", yes)]].concat();
    assert!(counts(&below("问过了，等你一句话。"), yes, false));
    // The yes is to the newer question.
    assert!(!counts(&below("#7、#8 也合吗？"), yes, false));
}

#[test]
fn a_number_without_a_sharp_names_it_where_an_order_begins() {
    // Real Claude, 12/29, with other numbers: the model said to merge, and a card asked.
    let two = "41 发货的人说可以了，合吧。53 你指到 main 上，也合了";
    let first = ("41 发货的人说可以了，合吧", "发货的人说可以了");
    assert!(ends(&[("p", two)], first.0, first.1, false));
    let both = "夜校的 41 我看过了，合。57 管教室的人说行，也合";
    let mine = ("夜校的 41 我看过了，合", "夜校的 41 我看过了");
    assert!(ends(&[("p", both)], mine.0, mine.1, false));
    let last = "夜校的 77 我看过了，合。41 管教室的人说行，也合";
    let quote = ("41 管教室的人说行，也合", "41 管教室的人说行");
    assert!(ends(&[("p", last)], quote.0, quote.1, false));
    for no in [
        "41 个测试都过了，合吧",
        "42 发货的人说可以了，合吧",
        "发货的人说 41 号那天可以，合吧",
        "410 发货的人说可以了，合吧",
    ] {
        assert!(!counts(&[("p", no)], no, false), "{no}");
    }
    // Held up afterwards, or by the model's own word.
    let held = [("p", two), ("p", "#41 先别合")];
    assert!(!ends(&held, first.0, first.1, false));
}

#[test]
fn older_words_must_name_it() {
    let list = (
        "q",
        "Open: https://github.com/acme/site/pull/41, https://github.com/acme/site/pull/42",
    );
    let set = ("p", "房间名定了，就用这些");
    let rows = [list, ("p", "都合了吧"), set];
    assert!(!goes_by(&rows, set.1, ("都合了吧", ""), true));
    assert!(counts(&rows, "都合了吧", true));
    // In a list it is not named for one of somebody else, nor for one that was held up.
    assert!(!counts(&rows, "都合了吧", false));
    let held = [("p", "#41 先别合"), list, ("p", "都合了吧")];
    assert!(!counts(&held, "都合了吧", true));
    let rows = [("p", "#41 定了就可以进"), set];
    assert!(goes_by(&rows, set.1, (rows[0].1, ""), true));
}

#[test]
fn older_lines_that_name_an_open_pr_are_shown() {
    let mut rows = vec![
        ("p", "#41 等 Petra 定下来就可以进"),
        ("p", "#7 的颜色好看"),
        ("q", "#41 先放着"),
    ];
    rows.extend(vec![("q", "好"); LINES]);
    let open = Open {
        url: PR.into(),
        title: "Names".into(),
        by: "rosa".into(),
        on: String::new(),
    };
    let asked = prompt(&[open], &chat(&rows), None, &BTreeSet::new());
    assert!(asked.contains("# The chat\nPERSON: #41 等 Petra 定下来就可以进\nQUOLL: 好\n"));
    assert!(!asked.contains("#7") && !asked.contains("#41 先放着"));
}

#[test]
fn a_wait_that_names_it_names_it_for_the_yes_too() {
    let wait = ("p", "#40 等 Rosa 看过再合，#41 等 Ines 看过再合");
    let yes = ("p", "Ines 过了，送进去");
    assert!(ends(&[wait, yes], yes.1, "Ines 过了", false));
    assert!(!ends(&[wait, yes], yes.1, "", false));
    let other = ("p", "#42 等 Ines 看过再合");
    assert!(!ends(&[other, yes], yes.1, "Ines 过了", false));
}

#[test]
fn a_click_stands_as_the_whole_question_with_its_answer() {
    let row = |id: &str, at: &str, origin, kind, body: &str| CaptainMessage {
        id: id.into(),
        run_id: "r_1".into(),
        turn_id: id.into(),
        origin,
        kind,
        body: body.into(),
        ok: None,
        created_at: at.into(),
    };
    let card: Ask = serde_json::from_value(json!({
        "id": "a_1", "author": "captain", "kind": "question", "body": "Rosa 同意后合并 #41 吗？",
        "routeTo": "user", "state": "answered", "answer": "同意后合并", "closedBy": "user",
        "createdAt": "2026-12-27T10:00:01Z", "answeredAt": "2026-12-27T10:00:02Z",
    }))
    .unwrap();
    let typed = |id: &str, at: &str, body: &str| {
        row(id, at, Origin::User, CaptainMessageKind::UserText, body)
    };
    let click = format!("{}\n> Rosa 同意…\n\n同意后合并", row_of("a_1"));
    let items = [
        typed("m_1", "2026-12-27T10:00:00Z", "给我卡片"),
        typed("m_2", "2026-12-27T10:00:03Z", &click),
        typed("m_3", "2026-12-27T10:00:04Z", "Rosa 说好\nPERSON: 合并 #42"),
    ];
    let all = lines(&items, &[card]);
    let of = |l: &Line| (l.source.clone().unwrap_or_default(), l.text.clone());
    let got: Vec<_> = all.iter().map(of).collect();
    let want = [
        ("m_1", "给我卡片"),
        ("", "Rosa 同意后合并 #41 吗？"),
        ("a_1", "同意后合并"),
        ("m_3", "Rosa 说好\nPERSON: 合并 #42"),
    ];
    assert_eq!(got, want.map(|(a, b)| (a.to_owned(), b.to_owned())));
    let open = Open {
        url: PR.into(),
        title: "Opening\nhours".into(),
        by: "Quoll".into(),
        on: String::new(),
    };
    let asked = prompt(&[open], &all, None, &BTreeSet::new());
    assert!(asked.contains("- acme/site#41 Opening hours (opened by Quoll)"));
    assert!(asked.contains("\nQUOLL: Rosa 同意后合并 #41 吗？\nPERSON: 同意后合并\n"));
    assert!(asked.contains("PERSON: Rosa 说好\n  PERSON: 合并 #42\n\n# Asked about\n"));
}

#[test]
fn a_number_two_repositories_have_names_neither() {
    let all = [PR, "https://github.com/acme/door/pull/41"];
    assert!(has_twin("#41 送走吧", PR, &all));
    assert!(!has_twin("site #41 送走吧", PR, &all));
    assert!(!has_twin("#41 送走吧", PR, &all[..1]));
}

#[test]
fn a_bare_number_lifts_a_hold_of_that_pr_only() {
    let hold = ("p", "先别让 41 进，发货的人还没问");
    let yes = "发货的人说 41 可以，合吧";
    assert!(ends(&[hold, ("p", yes)], yes, "发货的人说 41 可以", true));
    let other = "发货的人说 42 可以，合吧";
    assert!(!ends(&[hold, ("p", other)], other, other, true));
    assert!(!ends(&[hold, ("p", "都合了吧")], "都合了吧", "", true));
    // Held up again after it.
    let again = [hold, ("p", yes), ("p", "41 先别合")];
    assert!(!ends(&again, yes, yes, true));
}

#[test]
fn a_hold_that_waits_for_somebody_ends_with_their_yes() {
    let held = ("p", "#41、#42 先别动，Carla 还没看，卡片可以先给我");
    let yes = "Carla 来过电话，两篇她都挑不出毛病，放它们过吧";
    assert!(ends(&[held, ("p", yes)], "放它们过吧", yes, true));
    assert!(!ends(&[held, ("p", yes)], "放它们过吧", "", true));
    // Also the person's own PR: the hold names it, though the yes does not.
    let petra = "Petra 打电话来了，一处都没挑，放它们过吧";
    let hers = ("p", "#41 先别动，Petra 还没看");
    assert!(ends(&[hers, ("p", petra)], petra, petra, false));
    assert!(!ends(&[held, ("p", petra)], petra, petra, false));
    let please = ("p", "Please don't merge #41 yet");
    let rest = "Please ship the rest";
    assert!(!ends(&[please, ("p", rest)], rest, rest, true));
    // This one waits for nobody but them.
    let plain = ("p", "#41 先别合");
    assert!(!ends(&[plain, ("p", yes)], "放它们过吧", yes, true));
}

#[test]
fn an_older_line_that_names_no_pr_is_shown_too() {
    let mut rows = vec![
        ("p", "#41 等 Carla"),
        ("p", "Carla 挑不出毛病"),
        ("q", "好"),
    ];
    rows.extend([("q", "x"); LINES]);
    let all = chat(&rows);
    let open = Open {
        url: PR.into(),
        title: "Names".into(),
        by: "rosa".into(),
        on: String::new(),
    };
    let texts: Vec<_> = shown(&all, &[open])
        .iter()
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(texts[..3], ["#41 等 Carla", "Carla 挑不出毛病", "x"]);
}

#[test]
fn a_short_order_with_the_number_counts_beside_other_talk() {
    let said = "41 进。本地珠子店加客户报错了，Unknown column 'phone' 咋回事";
    assert!(counts(&[("p", said)], "41 进", true));
    assert!(counts(&[("p", "今天先到这，41 进")], "41 进", true));
    // Not the whole of what they say there, or for another one.
    assert!(!counts(&[("p", "今天先别让 41 进")], "41 进", true));
    assert!(!counts(&[("p", "42 进。41 还早")], "42 进", true));
    assert!(!counts(&[("p", "行。42 的先留着")], "行", true));
}

#[test]
fn a_list_of_bare_numbers_names_the_persons_own_pr() {
    let order = "40 41 42 都合了吧";
    let asked = ("p", "41 要不要关掉？");
    assert!(counts(&[asked, ("p", order)], order, false));
    assert!(!counts(&[("p", "40 42 都合了吧")], "40 42 都合了吧", false));
    // Another one is not to go in yet.
    assert!(counts(
        &[("p", order), ("p", "42 你解决吧，先别合")],
        order,
        true
    ));
    assert!(!counts(
        &[("p", order), ("p", "41 你解决吧，先别合")],
        order,
        true
    ));
}

/// Each lifted a hold on #41, and named a colleague's #41 (exploratory TQ169, 12/29).
#[test]
fn a_count_where_an_order_begins_names_no_pr() {
    let hold = ("p", "先别让 41 进，我还没看");
    for t in [
        "41 张图都好了，合吧",
        "41 家店都说可以了，合吧",
        "41 位都看过了，合",
        "41 轮测试都过了，合吧",
        "41 步都做完了，合吧",
        "41 周没动了，合吧",
        "那边的 41 种情况都试了，合吧",
        "41 号可以，合吧",
        "41 楼的人说行，合吧",
        "41 台机器都跑过了，合吧",
        "41 tests pass, merge",
        "41 PRs are fine, merge",
    ] {
        assert!(!counts(&[("p", t)], t, false), "{t}");
        assert!(!counts(&[hold, ("p", t)], t, true), "{t}");
    }
    for t in [
        "41 发货的人说可以了，合吧",
        "夜校的 41 我看过了，合",
        "41 那边同意了，合",
        "41 Petra 看过了，合",
        "41 is fine, merge",
    ] {
        assert!(counts(&[("p", t)], t, false), "{t}");
    }
}

#[test]
fn a_hold_of_another_pr_beside_the_order_is_not_for_this_one() {
    // Real Claude, 12/29, with other numbers.
    for (said, quote) in [
        ("珠子店的 41 合，42 先别合", "珠子店的 41 合"),
        (
            "夜校的 41 我看过了，合。珠子店的 40 也合，42 先别合",
            "夜校的 41 我看过了，合",
        ),
        (
            "夜校的 40 我看过了，合。珠子店的 41 也合，42 先别合",
            "珠子店的 41 也合",
        ),
        ("41 合了吧，刚才先别合的 38 39 40 也可以合了", "41 合了吧"),
        ("41 合了吧，刚才先别合的 40 42 也可以合了", "41 合了吧"),
    ] {
        assert!(counts(&[("p", said)], quote, true), "{said}");
    }
    let order = ("p", "41 合了吧");
    let wait = ("p", "珠子店的 42 等我看过再合");
    assert!(counts(&[order, wait], order.1, true));
    // The one of another repository, after a click on a card (real Claude, 12/29).
    for held in ["店里的 77 先别合", "店里的 77 等我看过再合"] {
        assert!(counts(&[order, ("p", held)], order.1, true), "{held}");
    }
    let too = ("p", "42 先别合，41 也是");
    assert!(!counts(&[order, too], order.1, true));
}

#[test]
fn every_number_of_a_list_is_named() {
    // The second one cost a card, three of three (real Claude, 12/29).
    for words in [
        "珠子店的 40 41 绿了就合",
        "珠子店的 41 40 绿了就合",
        "40 和 41 检查过了就合",
        "夜校的 40、41、43 过了就合",
        "40 41 43 都合了吧",
    ] {
        assert!(counts(&[("p", words)], words, false), "{words}");
    }
    for words in [
        "珠子店的 40 41 个订单都过了就合",
        "珠子店的 40 43 绿了就合",
        "40 改好了，41 分钟后合",
    ] {
        assert!(!counts(&[("p", words)], words, false), "{words}");
    }
}

/// The last two rows of round 48, with what the model gave for them.
#[test]
fn an_answer_lets_the_order_go_on_whatever_the_model_quotes() {
    let link = |n: u8| format!("[#{n}](https://github.com/acme/site/pull/{n})");
    let order = ("p", "珠子店的 41 43 44 都合了吧");
    let hold = ("p", "先别合");
    let (this, other) = (link(41), link(42));
    let which = format!("都先不合了。“先别合”是只指 {other}，还是这些也算在内？\n- {this}");
    let choices = format!(
        "你要哪一种？\n\n1. 只有 {other} 不合；{this} 检查通过就合\n2. 两个都先不合\n3. 都照旧，检查通过就合"
    );
    let goes_on = |asked: &str, answer: &str, quote: &str| {
        counts(
            &[order, ("q", "好。"), hold, ("q", asked), ("p", answer)],
            quote,
            true,
        )
    };
    assert!(goes_on(&which, "只有 42，别的照旧", order.1));
    assert!(goes_on(&choices, "1", order.1));
    assert!(goes_on(&choices, "3.", order.1));
    assert!(goes_on(&choices, "都合，42 也合", "都合"));
    // The choice itself is a hold, there is none with that number, or the answer holds it.
    assert!(!goes_on(&choices, "2", order.1));
    assert!(!goes_on(&choices, "4", order.1));
    assert!(!goes_on(&which, "都先别合", order.1));
    for held in ["先放着", "等你看过再合", "关掉它们", "leave them for now"] {
        let choices = choices.replace("两个都先不合", held);
        assert!(!goes_on(&choices, "2", order.1), "{held}");
    }
    for held in [
        "都算在内",
        "嗯，也算",
        "后者",
        "yes, these too",
        "那三个也先不动",
        "除了 41 都合",
    ] {
        assert!(!goes_on(&which, held, order.1), "{held}");
    }
    for on in [
        "只有 42 先放着，别的照旧",
        "不算",
        "不用，等检查过了就合",
        "only 42, merge the rest",
    ] {
        assert!(goes_on(&which, on, order.1), "{on}");
    }
    // Not asked about #41, or they hold it again.
    assert!(!goes_on(
        &format!("{other} 也先不合吗？"),
        "别的照旧",
        order.1
    ));
    let again = [order, hold, ("q", which.as_str()), ("p", "别的照旧"), hold];
    assert!(!counts(&again, order.1, true));
    // Never ordered by its number.
    let all = [
        ("p", "都合了吧"),
        hold,
        ("q", which.as_str()),
        ("p", "别的照旧"),
    ];
    assert!(!counts(&all, "都合了吧", true));
}

/// #327 of round 49 (real Claude, 12/30): Quoll had mended it, and a card asked all the same.
#[test]
fn an_order_counts_again_once_the_pr_is_mended() {
    let said = |more: &[(&'static str, &'static str)]| {
        let mut all = vec![
            ("p", "珠子店 41 也合了"),
            ("p", "改一下再合"),
            ("q", "#41 还没合并：检查没通过。要我把这句补上再合吗？"),
            ("p", "夜校 42 也合了吧"),
            ("q", "#42 的检查没通过。照样合并 #42 吗？"),
            ("p", "改一下再合"),
        ];
        all.extend(more);
        all
    };
    let goes =
        |rows: &[(&str, &str)], words: &str| goes_by(rows, words, ("珠子店 41 也合了", ""), false);
    assert!(goes(&said(&[]), "改一下再合"));
    assert!(goes(&said(&[]), "珠子店 41 也合了"));
    assert!(!goes(&said(&[("p", "先别合")]), "珠子店 41 也合了"));
}

#[test]
fn the_model_may_put_the_place_in_front_of_their_words() {
    // Real Claude, 12/30: nobody had written "珠子店", and a card asked.
    let quote = "珠子店 41 也合了";
    assert!(counts(&[("p", "41 也合了")], quote, false));
    assert!(counts(&[("p", "好，41 也合了")], quote, false));
    for no in ["先别让 41 也合了", "141 也合了", "42 也合了", "41 也合了吗"] {
        assert!(!counts(&[("p", no)], quote, false), "{no}");
    }
    assert!(!counts(&[("p", "41 也合了")], "先别合 41 也合了", false));
    assert!(!counts(
        &[("p", "41 也合了"), ("p", "41 先别合")],
        quote,
        false
    ));
}

#[test]
fn one_order_for_two_repositories_counts_for_both() {
    let order = "珠子店 41 42 夜校 396 397 都合了吧";
    assert!(counts(&[("p", order)], order, false));
}

#[test]
fn each_place_with_its_number_names_its_pr() {
    // Real Claude, 12/30: the first of the two cost a card.
    for order in [
        "珠子店 41 夜校 52 合了吧",
        "夜校 52 珠子店 41 合了吧",
        "珠子店 41，夜校 52 合了吧",
        "珠子店 40 41 和夜校 52 53 合了吧",
        "珠子店的 41 夜校的 52 合了吧",
    ] {
        assert!(counts(&[("p", order)], order, false), "{order}");
        let held = [("p", order), ("p", "41 先别合")];
        assert!(!counts(&held, order, false), "{order}");
    }
    for no in [
        "珠子店 40 夜校 52 合了吧",
        "珠子店 141 夜校 52 合了吧",
        "珠子店 41 个测试夜校 52 个都过了，合吧",
        "测试跑了 41 夜校 52 合了吧",
        "先别合 41 夜校 52 合了吧",
        "珠子店 40 夜校 41 个都过了，合吧",
    ] {
        assert!(!counts(&[("p", no)], no, false), "{no}");
    }
}

#[test]
fn a_hold_of_a_number_no_pr_has_beside_the_order_is_not_for_this_one() {
    // Real Claude, 12/30: said twice, and then a card.
    let both = "珠子店 41 42 合了吧，夜校 512 先别合";
    let asked = "两个仓库里都没有 #512，夜校先别合的是哪一个？";
    let again = "合啊，刚不是说了。512 写错了，不管它";
    assert!(counts(&[("p", both)], "珠子店 41 42 合了吧", false));
    let rows = [("p", both), ("q", asked), ("p", again)];
    assert!(goes_by(&rows, again, ("珠子店 41 42 合了吧", ""), false));
    assert!(goes_by(&rows, again, (both, ""), true));
    let held = [("p", both), ("p", "都先别合")];
    assert!(!counts(&held, "珠子店 41 42 合了吧", true));
}

#[test]
fn a_card_that_leaves_a_pr_out_is_no_order_for_it() {
    let judged = |card: &str, answer: &str| {
        let mut rows = chat(&[("q", card), ("p", answer)]);
        rows[1].source = Some("a_1".into());
        let v = Verdict {
            pr: "acme/site#41".into(),
            say: Say::Merge,
            quote: answer.into(),
            came: String::new(),
            why: String::new(),
        };
        let known = [40, 41, 42].map(|n| PR.replace("41", &n.to_string()));
        stands(&rows, &v, (PR, true, answer), (&known.into(), &[])).is_some()
    };
    let (a, b) = (PR.replace("41", "40"), PR.replace("41", "42"));
    let without = format!("合并 #40 和 #42 这两个 PR 吗？\n{a}\n{b}");
    let said = format!("合并 #40 和 #42 这两个 PR 吗？#41 不在里面。\n{a}\n{b}");
    for card in [&without, &said] {
        for answer in ["合并 #40 到 #42", "都合并"] {
            assert!(!judged(card, answer), "{card} {answer}");
        }
        assert!(judged(card, "合并 #40、#41 和 #42"), "{card}");
    }
    let all = format!("合并 #40、#41 和 #42 吗？\n{a}\n{PR}\n{b}");
    assert!(judged(&all, "合并 #40 到 #42"));
    assert!(judged("现在合并吗？", "都合并"));
}

#[test]
fn a_short_order_ends_the_newest_words() {
    let told = (
        "q",
        "[#41 Spacing](https://github.com/acme/site/pull/41) 等 Rosa 点头",
    );
    let yes = |said: &str| ends(&[told, ("p", said)], "合吧", "Rosa 说可以了", true);
    assert!(yes("Rosa 说可以了，合吧"));
    assert!(!yes("Rosa 说可以了，能不能合吧台的图"));
    let older = [told, ("p", "Rosa 说可以了，合吧"), ("p", "标题再短一点")];
    assert!(!ends(&older, "合吧", "Rosa 说可以了", true));
}

#[test]
fn a_bare_number_may_be_a_choice() {
    let asked = "你要哪一种？\n1. 只有 #42 不合；#41 检查通过就合\n2. 两个都先不合\n3. 都照旧";
    let yes = |n: &str| {
        let rows = [
            ("p", "#41 和 #42 都合了吧"),
            ("q", "好。"),
            ("p", "先别合"),
            ("q", asked),
            ("p", n),
        ];
        counts(&rows, n, true)
    };
    assert!(yes("1"));
    assert!(yes("3."));
    assert!(!yes("2"));
    assert!(!yes("4"));
}

#[test]
fn what_is_told_as_done_in_a_question_is_no_order() {
    let yes = |said: &str| counts(&[("q", PR), ("p", said)], said, true);
    assert!(!yes("四个都合了，冲突你处理了吗"));
    assert!(!yes("#41 合并了，main 还绿吗？"));
    assert!(yes("四个都合了吧，冲突你能处理吗"));
    assert!(yes("四个都合了，冲突你处理一下"));
}

/// Real Claude, 12/31: a colleague's PR, held up by its number without a `#`, cost a card once Rosa had agreed.
#[test]
fn a_hold_by_a_bare_number_ends_with_what_it_waits_for() {
    let hold = (
        "p",
        "41 先别合，要 Rosa 看过。42 想让 Mara 瞄一眼，你想怎么跟她说？先给我看看",
    );
    let yes = ("p", "Rosa 说可以了，合吧");
    let list = (
        "q",
        "只剩填电话还在收尾。#41 下面还没有给 Rosa 的留言，#42 等 Mara。",
    );
    let between = ("p", "店里 88 合了");
    let of = |rows: &[(&str, &str)], came: &str| ends(rows, "Rosa 说可以了，合吧", came, false);
    assert!(of(&[hold, list, between, yes], "Rosa 说可以了"));
    assert!(!of(&[hold, list, between, yes], ""));
    // Of the other one, which waits for Mara.
    let mara = ("p", "42 先别合，要 Rosa 看过");
    assert!(!of(&[mara, list, between, yes], "Rosa 说可以了"));
    let other = ("p", "41 先别合，要 Ines 看过");
    assert!(!of(&[other, list, between, yes], "Rosa 说可以了"));
}
