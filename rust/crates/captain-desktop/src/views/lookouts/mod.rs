//! 看着: what Quoll keeps an eye on. Each is a switch, on or off, and never done, so it is no task.
//! The words and the buttons, platform-free; `page`, `calling`, `group` and `toggle` draw them.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::store::model::{Lookout, Sighting, Watched, unix_seconds};
use crate::ui::tone::Tone;
use crate::views::Call;
use crate::{t, tf};

/// What its card says and offers.
pub mod cards;
/// The line over the time it went wrong.
pub mod chart;

#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub mod act;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
mod calling;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub mod group;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub mod page;
#[cfg(any(target_os = "macos", captain_desktop_linux))]
mod toggle;

const WEEK: i64 = 7 * 24 * 3600;

/// `lookout.get`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Shown {
    pub lookout: Lookout,
    /// Newest first.
    pub sightings: Vec<Sighting>,
}

/// When, as one says it: today and the days of this week by name.
#[must_use]
pub fn when(at: &str) -> String {
    unix_seconds(at).map_or_else(String::new, |at| {
        day_and_time(at, jiff::Timestamp::now().as_second())
    })
}

fn day_and_time(at: i64, now: i64) -> String {
    let tz = jiff::tz::TimeZone::system();
    let local = |s| jiff::Timestamp::from_second(s).map(|t| t.to_zoned_datetime(tz.clone()));
    let (Ok(at), Ok(now)) = (local(at), local(now)) else {
        return String::new();
    };
    let days = (now.date() - at.date()).get_days();
    let time = at.strftime("%H:%M");
    let day = match days {
        0 => t!("今天", "Today"),
        1 => t!("昨天", "Yesterday"),
        2..=6 => match at.weekday() {
            jiff::civil::Weekday::Monday => t!("周一", "Mon"),
            jiff::civil::Weekday::Tuesday => t!("周二", "Tue"),
            jiff::civil::Weekday::Wednesday => t!("周三", "Wed"),
            jiff::civil::Weekday::Thursday => t!("周四", "Thu"),
            jiff::civil::Weekday::Friday => t!("周五", "Fri"),
            jiff::civil::Weekday::Saturday => t!("周六", "Sat"),
            jiff::civil::Weekday::Sunday => t!("周日", "Sun"),
        },
        _ => {
            let (month, day) = (at.month(), at.day());
            return tf!("{month}月{day}日 {time}", "{month}/{day} {time}");
        }
    };
    format!("{day} {time}")
}

/// How it stands, when that needs the person: under its name in the sidebar.
#[must_use]
pub fn needs(w: &Watched) -> Option<&'static str> {
    if !w.lookout.on {
        None
    } else if !w.calling.is_empty() {
        Some(t!("等你处理", "Needs you"))
    } else if w.lookout.blind.is_some() {
        Some(t!("看不见了", "Cannot see it"))
    } else {
        None
    }
}

/// It will call for something, and looks into it first.
#[must_use]
pub fn finding_out(s: &Sighting) -> bool {
    s.task_id.is_none()
        && s.state == "called"
        && !s.earlier
        && s.over_at.is_none()
        && s.ask_id.is_none()
}

/// Under its name on its page.
#[must_use]
pub fn stands(w: &Watched, finding_out: bool) -> &'static str {
    let l = &w.lookout;
    if l.then.is_some() && !l.on {
        t!(
            "关着，来了新的也不会开始",
            "Off: nothing starts when something comes"
        )
    } else if l.then.is_some() && l.script.is_none() && !l.reported && l.url.is_empty() {
        t!(
            "开着，等别的程序来触发",
            "On, waiting for a program to set it off"
        )
    } else if !l.on && l.reported {
        t!(
            "关着，出事不会叫你。外面的定时任务还在跑",
            "Off: it will not call you. The job outside goes on"
        )
    } else if !l.on {
        t!("关着，出事不会叫你", "Off: it will not call you")
    } else if !w.calling.is_empty() {
        t!("开着，有事等你", "On, and something needs you")
    } else if finding_out {
        t!("开着，有件事正在查", "On, finding out about something")
    } else if l.blind.is_some() {
        t!("开着，但是看不见", "On, but it cannot see")
    } else if l.last_looked_at.is_none() && l.reported {
        t!("开着，等第一次报告", "On, waiting for the first report")
    } else if l.last_looked_at.is_none() {
        t!("开着，正在看第一眼", "On, taking its first look")
    } else {
        t!("开着，现在没事", "On, all quiet")
    }
}

/// What turning it on starts: another program may have put it there, so the person sees it first.
#[must_use]
pub fn runs(l: &Lookout) -> Option<String> {
    let script = l.script.as_ref().filter(|_| !l.on)?;
    let n = l.interval_sec.div_ceil(60);
    Some(tf!(
        "打开后每 {n} 分钟运行一次 {script}",
        "Once on, it runs {script} every {n} min"
    ))
}

/// What stands over the words that can be changed, and those words: what is done each time, or when
/// the person is called.
#[must_use]
pub fn rule(l: &Lookout) -> (&'static str, &'static str, &str) {
    match &l.then {
        Some(then) => (t!("每次来了做什么", "What to do each time"), "then", then),
        None => (
            t!("什么时候叫我", "When to call me"),
            "callWhen",
            &l.call_when,
        ),
    }
}

/// Under its name where the chat shows it.
#[must_use]
pub fn in_short(l: &Lookout) -> String {
    match &l.then {
        Some(_) => tf!("来了就开始做：{}", "Starts on: {}", l.call_when),
        None => tf!("叫你：{}", "Calls you: {}", l.call_when),
    }
}

/// Over the list: what it saw in the last seven days.
#[must_use]
pub fn week(s: &Shown, now: i64) -> String {
    let seen = s.sightings.iter().filter(|s| !s.earlier);
    let recent = seen.filter(|s| unix_seconds(&s.seen_at).is_some_and(|at| now - at < WEEK));
    let (mut all, mut called) = (0, 0);
    let hands_on = s.lookout.then.is_some();
    for s in recent {
        all += 1;
        called += i32::from(s.state == "called" && !finding_out(s));
    }
    match (all, called) {
        (0, _) => t!("这 7 天没有新的事", "Nothing new in the last 7 days").to_owned(),
        (_, 0) if !hands_on => tf!(
            "这 7 天 {all} 件，没叫过你",
            "{all} in the last 7 days, none for you"
        ),
        _ if hands_on => tf!("这 7 天 {all} 件", "{all} in the last 7 days"),
        _ => tf!(
            "这 7 天 {all} 件，叫了你 {called} 次",
            "{all} in the last 7 days, called you {called} times"
        ),
    }
}

/// What came of one thing, beside its title.
#[must_use]
pub fn outcome(s: &Sighting) -> String {
    let over = s.over_at.is_some();
    match (s.state.as_str(), s.earlier) {
        ("called", true) => t!(
            "打开之前就有，照现在的说法会叫你",
            "There before it was on; it would call you for this"
        )
        .to_owned(),
        ("called", false) if over => t!("叫了你，已经好了", "Called you; over now").to_owned(),
        ("called", false) if finding_out(s) => t!("正在查", "Finding out").to_owned(),
        ("called", false) => t!("叫了你", "Called you").to_owned(),
        ("waiting", _) if !over => tf!("先等等看：{}", "Waiting a little: {}", s.why),
        _ => s.why.clone(),
    }
}

/// Teaches the other way round than it was judged: what its button says and sends. `None` once the
/// person has said so.
#[must_use]
pub fn teach(s: &Sighting) -> Option<(&'static str, Call)> {
    let called = s.state == "called";
    let (label, to) = if called {
        (t!("这种不用叫我", "Not for things like this"), "quiet")
    } else {
        (t!("这种要叫我", "Call me for these"), "call")
    };
    let call = Call::new("lookout.teach", json!({"sighting": s.id, "as": to}));
    (s.taught.as_deref() != Some(to)).then_some((label, call))
}

/// What the person taught it, in place of the button.
#[must_use]
pub fn taught(s: &Sighting) -> Option<&'static str> {
    match s.taught.as_deref()? {
        "call" => Some(t!("以后会叫你", "Will call you next time")),
        _ => Some(t!("以后不叫你", "Will not call you again")),
    }
}

#[must_use]
pub fn switch(id: &str, on: bool) -> Call {
    Call::new("lookout.set", json!({"id": id, "on": on}))
}

/// The dot before a row: amber where it called.
#[must_use]
pub fn dot(s: &Sighting) -> Tone {
    if s.state == "called" && !s.earlier {
        Tone::Waiting
    } else {
        Tone::Muted
    }
}

pub fn parse(v: Value) -> Result<Shown, String> {
    serde_json::from_value(v).map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
