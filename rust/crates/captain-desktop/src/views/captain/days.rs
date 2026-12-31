//! The days of the chat: what the line over each says, and which had any talk.

use std::collections::BTreeMap;

use jiff::civil::{Date, Weekday};
use serde_json::Value;

use crate::t;
use crate::ui::language;

/// The local day of a moment in seconds since 1970.
#[must_use]
pub fn of(at: i64) -> Option<Date> {
    let at = jiff::Timestamp::from_second(at).ok()?;
    Some(at.to_zoned_datetime(jiff::tz::TimeZone::system()).date())
}

#[must_use]
pub fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

fn weekday(day: Date) -> &'static str {
    match day.weekday() {
        Weekday::Monday => t!("星期一", "Monday"),
        Weekday::Tuesday => t!("星期二", "Tuesday"),
        Weekday::Wednesday => t!("星期三", "Wednesday"),
        Weekday::Thursday => t!("星期四", "Thursday"),
        Weekday::Friday => t!("星期五", "Friday"),
        Weekday::Saturday => t!("星期六", "Saturday"),
        Weekday::Sunday => t!("星期日", "Sunday"),
    }
}

/// `今天`, `昨天`, `12月28日 星期一` / `Monday, Dec 28`, with the year when it is not this one.
#[must_use]
pub fn label(day: Date, today: Date) -> String {
    if day == today {
        return t!("今天", "Today").to_owned();
    }
    if Some(day) == today.yesterday().ok() {
        return t!("昨天", "Yesterday").to_owned();
    }
    let (this_year, weekday) = (day.year() == today.year(), weekday(day));
    match (this_year, language::english()) {
        (true, true) => format!("{weekday}, {}", day.strftime("%b %-d")),
        (false, true) => format!("{weekday}, {}", day.strftime("%b %-d %Y")),
        (true, false) => format!("{}月{}日 {weekday}", day.month(), day.day()), // lang: as-is
        (false, false) => format!(
            "{}年{}月{}日 {weekday}", // lang: as-is
            day.year(),
            day.month(),
            day.day()
        ),
    }
}

/// `captain.days`' answer: each day with talk, and its first message.
#[must_use]
pub fn read(reply: &Value) -> BTreeMap<Date, String> {
    let items = reply["items"].as_array();
    items
        .into_iter()
        .flatten()
        .filter_map(|i| {
            Some((
                i["day"].as_str()?.parse().ok()?,
                i["id"].as_str()?.to_owned(),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_day_says_its_weekday_and_the_year_only_when_it_is_another() {
        let today = date(2027, 1, 1);
        let say = |day| label(day, today);
        language::set_for_this_thread(Some(false));
        assert_eq!(say(today), "今天");
        assert_eq!(say(date(2026, 12, 31)), "昨天");
        assert_eq!(say(date(2026, 12, 28)), "2026年12月28日 星期一");
        assert_eq!(
            label(date(2026, 12, 6), date(2026, 12, 9)),
            "12月6日 星期日"
        );
        language::set_for_this_thread(Some(true));
        assert_eq!(say(date(2026, 12, 28)), "Monday, Dec 28 2026");
        assert_eq!(label(date(2026, 12, 6), date(2026, 12, 9)), "Sunday, Dec 6");
        language::set_for_this_thread(None);
    }
}
