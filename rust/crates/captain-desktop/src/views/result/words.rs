//! What of an agent's closing words the 产出 page shows at once (Luke 12/25, about six tables named
//! once in a paragraph and five bullets: "重点不明"): the first paragraph. The rest is one press
//! away. Platform-free.

/// Words this short are read at a glance: nothing of them is folded.
pub(super) const SHORT: usize = 160;

/// How an agent begins a line with what only the person can do, decide or look at, in every language:
/// the guides of a worker and a leader say so.
const LEFT: &str = "🙋";

/// The lines of `text` that are left to the person, and the rest. They were folded with it under a
/// green 5/5, and what nobody had checked was not seen (daily use, round 63).
#[must_use]
pub fn left(text: &str) -> (String, String) {
    let (mut left, mut rest) = (Vec::new(), Vec::new());
    let (mut fenced, mut on) = (false, false);
    for line in text.lines() {
        let words = line.trim();
        fenced ^= words.starts_with("```");
        // A line further in belongs to the one above it.
        on = !fenced && (begins(words) || on && !words.is_empty() && line.starts_with([' ', '\t']));
        if on {
            left.push(words.trim_start_matches(['-', '*', '+', ' ']));
        } else {
            rest.push(line);
        }
    }
    let rest = rest.join("\n").trim().to_owned();
    // Alone they are the answer.
    if left.is_empty() || rest.is_empty() {
        return (String::new(), text.to_owned());
    }
    let mut lines = String::new();
    for line in left {
        let gap = match (lines.is_empty(), line.starts_with(LEFT)) {
            (true, _) => "",
            (_, true) => "\n\n",
            (_, false) => " ",
        };
        lines = lines + gap + line;
    }
    (lines, rest)
}

fn begins(line: &str) -> bool {
    line.trim_start_matches(|c: char| c.is_ascii_digit() || "-*+. ".contains(c))
        .starts_with(LEFT)
}

/// `text` as what shows at once and what folds away; the second is empty when nothing does.
#[must_use]
pub fn split(text: &str) -> (&str, &str) {
    let text = text.trim();
    if text.chars().count() <= SHORT {
        return (text, "");
    }
    let mut fenced = false;
    let mut at = 0;
    let mut said = false;
    for line in text.split_inclusive('\n') {
        let words = line.trim();
        // An empty line in a code block ends no paragraph.
        if words.starts_with("```") || words.starts_with("~~~") {
            fenced = !fenced;
        }
        if words.is_empty() && !fenced && said {
            return (text[..at].trim_end(), text[at..].trim());
        }
        if !words.is_empty() {
            said = leads(words);
        }
        at += line.len();
    }
    (text, "")
}

/// Whether a paragraph may end after this line: a heading or `试一下：` is about what follows it.
fn leads(line: &str) -> bool {
    let line = line.trim_end_matches(['*', '_']);
    !line.starts_with('#')
        && !line.ends_with(['：', ':'])
        && line.chars().any(char::is_alphanumeric)
        || line.starts_with("```")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long() -> String {
        "- 备份时要一起复制两个文件。\n".repeat(20)
    }

    #[test]
    fn what_is_left_to_the_person_is_taken_out_of_the_rest() {
        let text = "网站多了老师课表。\n\n- 🙋 试印时看纸张是不是 A4，\n  表头有没有再印一次。\n- 手机上要左右滑动。\n- 🙋 旧 Canon 上印得清不清楚。";
        let (left, rest) = left(text);
        assert_eq!(
            left,
            "🙋 试印时看纸张是不是 A4， 表头有没有再印一次。\n\n🙋 旧 Canon 上印得清不清楚。"
        );
        assert_eq!(rest, "网站多了老师课表。\n\n- 手机上要左右滑动。");
    }

    #[test]
    fn nothing_is_taken_out_of_code_or_of_a_text_that_is_all_theirs() {
        for text in [
            "做完了。\n```\n🙋 x\n```",
            "- 🙋 你来选颜色。",
            "做完了，🙋 在中间。",
        ] {
            assert_eq!(left(text), (String::new(), text.to_owned()));
        }
    }

    #[test]
    fn the_first_paragraph_shows_and_the_rest_folds() {
        let (rest, text) = (
            long(),
            format!("6 张表建好了。\n运行一条命令即可。\n\n{}", long()),
        );
        assert_eq!(
            split(&text),
            ("6 张表建好了。\n运行一条命令即可。", rest.trim())
        );
    }

    #[test]
    fn short_words_and_one_paragraph_stay_whole() {
        assert_eq!(
            split(" 好了。\n\n打开 a.html。 "),
            ("好了。\n\n打开 a.html。", "")
        );
        let one = "长".repeat(500);
        assert_eq!(split(&one), (&*one, ""));
    }

    #[test]
    fn a_heading_or_a_line_that_leads_in_keeps_what_follows() {
        let rest = long();
        let lead = "## 结果\n\n**试一下：**\n\n```bash\na\n\nb\n```";
        assert_eq!(split(&format!("{lead}\n\n{rest}")), (lead, rest.trim()));
    }
}
