//! "开放时间等 Rosa": a PR held up by words of its title, without its number or 那个. "都合了吧" merged it
//! (made-up sentences, 12/27).

use std::collections::BTreeSet;

use super::Said;

/// Longer than that it is a wish of its own, which has the words of the title in it as well.
const SHORT: usize = 30;

/// Whether the short `message` has words that stand in the title of the PR at `url` and of no other open
/// one. Only for what holds a PR up: a wrong guess costs a card.
pub(super) fn is_called(message: &str, said: &Said<'_>, url: &str) -> bool {
    if message.chars().count() > SHORT {
        return false;
    }
    let words = pieces(message);
    let shared = |url: &String| -> BTreeSet<&String> {
        let title = said.titles.get(url).map(|t| t.to_lowercase());
        let has = |w: &&String| title.as_ref().is_some_and(|t| t.contains(w.as_str()));
        words.iter().filter(has).collect()
    };
    let others: BTreeSet<&String> = said
        .open
        .iter()
        .filter(|u| *u != url)
        .flat_map(shared)
        .collect();
    said.open.contains(url) && shared(&url.to_owned()).iter().any(|w| !others.contains(w))
}

/// English words of four letters or more, and every three Chinese characters in a row.
fn pieces(message: &str) -> BTreeSet<String> {
    let lower = message.to_lowercase();
    let english = lower
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| w.len() >= 4)
        .map(str::to_owned);
    let chars: Vec<char> = lower.chars().collect();
    let chinese = chars
        .windows(3)
        .filter(|w| w.iter().all(|c| c.is_alphabetic() && !c.is_ascii()))
        .map(|w| w.iter().collect());
    english.chain(chinese).collect()
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Said, refusal};

    fn site(n: u32) -> String {
        format!("https://github.com/acme/site/pull/{n}")
    }

    /// What "都合了吧" merges after `mine`, said once Quoll had told of the PRs.
    fn merged(mine: &str, first: bool) -> Vec<u32> {
        let told = format!("PR 已开，还没合并：{} {} {}", site(1), site(2), site(3));
        let titles = [
            (1, "联系页加开放时间"),
            (2, "Add CSV export"),
            (3, "首页加深色模式"),
        ];
        let said = Said {
            words: "都合了吧",
            before: if first {
                vec![mine, &told]
            } else {
                vec![&told, mine]
            },
            mine: vec![mine],
            open: [1, 2, 3].map(site).into(),
            own: [1, 2, 3].map(site).into(),
            titles: titles.map(|(n, t)| (site(n), t.to_owned())).into(),
            ..Said::default()
        };
        let given = |n: &u32| refusal(&said, Action::Merge, &site(*n), None).is_none();
        [1, 2, 3].into_iter().filter(given).collect()
    }

    #[test]
    fn a_pr_is_held_up_by_its_name() {
        for (words, left) in [
            ("开放时间等 Rosa", vec![2, 3]),
            ("开放时间先别合", vec![2, 3]),
            ("export waits for Rosa", vec![1, 3]),
            ("深色模式我再想想，先放着", vec![1, 2]),
        ] {
            assert_eq!(merged(words, false), left, "{words}");
        }
        for words in ["开放时间改得不错", "谢谢，等的就是这个", "深色模式好看"]
        {
            assert_eq!(merged(words, false), [1, 2, 3], "{words}");
        }
        // The wish itself, before there was a PR, and a long one after.
        assert_eq!(merged("联系页加开放时间，别动别的", true), [1, 2, 3]);
        let wish = "再给开放时间那一块加个地图，用现成的组件，不要新的依赖，做好了告诉我，手机上也要能看清楚";
        assert_eq!(merged(wish, false), [1, 2, 3]);
    }
}
