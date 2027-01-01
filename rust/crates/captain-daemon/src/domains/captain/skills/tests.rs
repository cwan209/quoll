use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_default_skill_reads_whole_the_moment_it_exists() {
    for _ in 0..50 {
        let home = tempfile::tempdir().unwrap();
        let p = task_sizing_path(home.path());
        // Readers racing the first write must see nothing or the whole file, never a part.
        let readers: Vec<_> = (0..4)
            .map(|_| {
                let p = p.clone();
                tokio::spawn(async move {
                    for _ in 0..200 {
                        if let Ok(t) = tokio::fs::read_to_string(&p).await {
                            return t;
                        }
                        tokio::task::yield_now().await;
                    }
                    TASK_SIZING_SKILL.to_owned()
                })
            })
            .collect();
        let path = ensure_task_sizing_skill(home.path()).await;
        assert_eq!(std::fs::read_to_string(&path).unwrap(), TASK_SIZING_SKILL);
        for r in readers {
            assert_eq!(r.await.unwrap(), TASK_SIZING_SKILL);
        }
        // Nothing left behind beside it.
        let n = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(n, 1);
    }
}

#[tokio::test]
async fn a_skill_the_person_wrote_is_kept() {
    let home = tempfile::tempdir().unwrap();
    let p = task_sizing_path(home.path());
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, "mine").unwrap();
    ensure_task_sizing_skill(home.path()).await;
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "mine");
    assert!(write_once(&p, "default").is_ok());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "mine");
}

/// The one before 1/1, when each new tree was asked about.
fn old_asking_each_time() -> String {
    TASK_SIZING_SKILL.replace(
        "A new top-level task whose title names a PR or a task of a tree, or is the title of one, is refused once.\nAdd the work to that tree, or run the same command again if it is separate.\n",
        "A new top-level task is refused once when there are trees it may belong to, with the list, and each time\nwhen the person or your brief names one of them (its PR, title, ticket or id). Read the list, then add\nthe work to one of them, or run the same command again if it is separate.\n",
    )
}

/// The default when the daemon checked whether the person's words order a merge (12/31).
fn old_with_checked_merges() -> String {
    let now = old_asking_each_time();
    let start = now.find("## No task: one thing on a PR").unwrap();
    let end = now.find("### Send a PR out for review").unwrap();
    let old = include_str!("../testdata/task_sizing_checked_merges_1231.md");
    format!("{}{old}{}", &now[..start], &now[end..])
}

/// The default when each comment had to be the person's own words, or a card (12/31).
fn old_with_cards_for_comments() -> String {
    old_with_checked_merges()
        .replace(
            "`--text '…'` for the label or the comment. It shows them a line about what it did, so your reply is\nonly 👍. All but a comment works only on their own plain words. When it refuses",
            "`--text '…'` for the label or the comment, exactly as they gave it. It shows them a line about what\nit did, so your reply is only 👍. It works only on their own plain words. When it refuses",
        )
        .replace(
            "A comment stands there under their name: post none they did not ask for. Told to (\"tell Ana it's fixed\"),\nword it yourself and post it at once, with no card, unless they want to see it first; words they gave go out\nas they gave them. Work that comes before it (\"fix 41, then merge it\") is a task as always.\n",
            "A comment they leave to you to word goes on such a card first. Work that comes before it (\"fix 41,\nthen merge it\") is a task as always.\n",
        )
}

/// The default when the daemon checked the person's words before a push (12/31).
fn old_with_checked_words() -> String {
    old_with_cards_for_comments()
        .replace(
            "push\nyourself, `capi task push-to-pr <task> <PR url>`, which closes the card. Tell the agent afterwards that\nits commits are there, and the person that it is pushed only once the command has worked.",
            "push\nyourself, `capi task push-to-pr <task> <PR url>`, which closes the card. Told to do it, the agent is\nrefused: it has not heard them. Tell it afterwards that its commits are there, and the person that it\nis pushed only once the command has worked.",
        )
        .replace(
            "When a task has solved the conflict of another task's PR, its commits go there with\n`capi task push-to-pr <that task> <PR url>`, no word of theirs needed; the PR stacked on it gets the same\ncommand after that. Asked why a PR is still in conflict when that is solved here: run it, then answer. A\nrefusal says what the agent has to do first: when its task is done, reopen it before you send it that, as it\ncan only read until then. Give the person no command.\nNo command checks what they said: when they want nothing pushed to a PR, push nothing there until they ask for\nit, and keep to what the repository's own CLAUDE.md says about pushing.\n",
            "When a subtask has solved the conflict of another task's PR in the same tree, its commits go there with\n`capi task push-to-pr <that subtask> <PR url>`, no word of theirs needed; the PR stacked on it gets the same\ncommand after that. Asked why a PR is still in conflict when that is solved here: run it, then answer. A\nrefusal says what the agent has to do first: when its task is done, reopen it before you send it that, as it\ncan only read until then. Give the person no command.\n",
        )
}

/// The default when a subtask's solved conflict could not reach a sibling's PR (12/31).
fn old_without_sibling() -> String {
    let now = old_with_checked_words();
    let start = now
        .find("When a subtask has solved the conflict of")
        .unwrap();
    let end = now.find("Asked to tell others").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default when a walkthrough of a finished task's PR became a task of its own (12/31).
fn old_review_apart() -> String {
    let now = old_without_sibling()
        .replace(
            "the same ticket or PR, a walkthrough, a review or a document\nabout what it made, or",
            "the same ticket or PR, or",
        )
        .replace(
            "Asked to review the code, to check\nwhether it is right or to write a walkthrough of it, make a task for that, with `--model` and\n`--effort` that fit the size of the change: under the task that made the PR, also a finished one. Only\nfor a PR that no task of yours made is it a top-level task.\n",
            "Asked to review the code or to check\nwhether it is right, make a top-level task for that, with `--model` and `--effort` that fit the size\nof the change. Not a subtask of a finished tree: that starts its leader again, which costs more than\nthe review.\n",
        )
        .replace(
            "with the list, and each time\nwhen the person or your brief names one of them (its PR, title, ticket or id). Read the list, then add\nthe work to one of them, or run",
            "with the list. Read the\nlist, then add the work to one of them, or run",
        )
        .replace(
            "(reopen it, or a subtask under it), not beside it: those commits land elsewhere.",
            "(reopen it), not to a new subtask, whose commits land elsewhere.",
        );
    let start = now.find("- Finished, and the new work only looks").unwrap();
    let end = now.find("- Archived or cancelled, or").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default when only the person could send a PR out for review (12/31).
fn old_without_ready() -> String {
    let now = old_review_apart();
    let start = now.find("### Send a PR out for review").unwrap();
    let end = now.find("### A PR that belongs to a task").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default when Quoll made a task for a conflict that the PR's own agent had already (12/31).
fn old_with_two_on_a_conflict() -> String {
    let now = old_without_ready();
    let start = now.find("Any PR that a task made").unwrap();
    let end = now.find("When you tell them that a PR").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default when a PR that was there already could not be put on a task (12/31).
fn old_without_attach() -> String {
    let now = old_with_two_on_a_conflict();
    let start = now.find("### A PR that belongs to a task").unwrap();
    let end = now.find("### A question about a PR").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default when a slip about one repository held the orders in all of them (12/30).
fn old_holding_every_shop() -> String {
    let now = old_without_attach().replace(
            "and take what nobody is to look at any more\nout of its criteria, or the check stops at it. Then send it to be checked yourself,",
            "then send it to be checked yourself,",
        );
    let cut = |now: &str, from: &str, to: &str| {
        let (start, end) = (now.find(from).unwrap(), now.find(to).unwrap());
        format!("{}{}", &now[..start], &now[end..])
    };
    let now = cut(
        &now,
        "\"改好先给我看\", \"show",
        "An agent waits with a card for",
    );
    cut(
        &now,
        "When it names a repository",
        "\n### A question about a PR",
    )
}

/// The default when a push they said yes to in the chat was left to the worker (12/30).
fn old_leaving_the_push() -> String {
    let now = old_holding_every_shop();
    let start = now.find("An agent waits with a card for").unwrap();
    let end = now.find("When it changes something an").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default when Quoll wrote to a worker whose task was being checked (12/30).
fn old_writing_to_the_worker() -> String {
    let now = old_leaving_the_push();
    let start = now.find("That closes the card the worker").unwrap();
    let end = now.find("When it changes something an").unwrap();
    format!("{}\n{}", &now[..start], &now[end..])
}

/// The default when "I trust you, finish it" went to the worker, whose command was refused (12/30).
fn old_leaving_the_check_to_the_worker() -> String {
    let now = old_writing_to_the_worker();
    let start = now.find("What a task still waited for").unwrap();
    let end = now.find("When it changes something an").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default when Quoll read the logs of a red PR before it tried the merge (12/30).
fn old_reading_logs_first() -> String {
    let now = old_leaving_the_check_to_the_worker();
    let start = now.find("Checks that have failed change nothing").unwrap();
    let end = now.find("### A question about a PR").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default when every small thing was a task (Luke 12/29).
fn old_task_for_everything() -> String {
    let now = old_reading_logs_first().replace(
            "outside a repository and is no small thing, the talk is one line: \"I'll make one task, <title>, done\nwhen <criteria>: run it now?\"",
            "outside a repository, the talk is one line: \"I'll make one task, <title>, done when <criteria>:\nrun it now?\"",
        );
    let start = now.find("## Does it need a task at all?").unwrap();
    let end = now
        .find("## First: does it belong to a tree you already have?")
        .unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default when up to five choices of Quoll's were told for each task (12/29).
fn old_with_five_choices() -> String {
    let was = include_str!("../testdata/task_sizing_choices_1229.md");
    let places = [
        (
            "1. It changes what the feature means",
            "   What deletes something",
        ),
        (
            "The lines of 2 are no question",
            "## The person's word comes first",
        ),
    ];
    let mut now = old_task_for_everything();
    for ((start, end), was) in places.into_iter().zip(was.split("=====\n")) {
        let start = now.find(start).unwrap();
        let end = start + now[start..].find(end).unwrap();
        now.replace_range(start..end, was);
    }
    now
}

/// The default when a subtask could not be in another repository (Luke 12/29).
fn old_with_one_repo() -> String {
    let now = old_with_five_choices();
    let start = now
        .find("- The work is in another repository than the tree")
        .unwrap();
    let end = now
        .find("- Finished, with or without subtasks: add an")
        .unwrap();
    let now = format!("{}{}", &now[..start], &now[end..]);
    let start = now.find("(\"that should be a child task\")").unwrap();
    let end = now.find("A new top-level task is refused once").unwrap();
    format!(
        "{}, `capi task move` it.\n\n{}",
        now[..start].trim_end(),
        &now[end..]
    )
}

/// The default before a talk about new work had to fit half a screen (12/29).
fn old_long_talk() -> String {
    let old = include_str!("../testdata/task_sizing_talk_1229.md");
    let places = [
        (
            "1. the goal in one sentence",
            "Then end your turn and wait.",
        ),
        ("2. They would notice it", "3. Everything else you decide"),
        ("- Say in your reply which one", "- When unsure whether one"),
    ];
    let mut now = old_with_one_repo();
    for ((start, end), old) in places.into_iter().zip(old.split("=====\n")) {
        let start = now.find(start).unwrap();
        let end = start + now[start..].find(end).unwrap();
        now.replace_range(start..end, old);
    }
    now
}

/// The default that told agents to look whether the test container was gone (12/29).
fn old_without_turns() -> String {
    let now = old_long_talk();
    let start = now.find("## Tests that only one task at a time").unwrap();
    let end = now.find("## Model and effort: no more").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default that let Quoll ask three questions in the chat before the plan the person had asked to
/// see (12/28, `testdata/task_sizing_plan_asked_1228.md`).
fn old_asking_before_a_plan() -> String {
    let now = old_without_turns();
    let start = now.find("- \"先做计划\", \"先出个 plan").unwrap();
    let end = now
        .find("A task the person made themselves as a draft is")
        .unwrap();
    format!(
            "{}{}{}",
            &now[..start],
            include_str!("../testdata/task_sizing_plan_asked_1228.md"),
            &now[end..]
        )
        .replace(
            " Skip it when they ask\nto see a plan as well (\"先出个 plan 我看看\", see \"The person's word comes first\").",
            "",
        )
}

/// The default that told of a card to come where no pattern knew the promise to merge (12/28).
fn old_announcing_a_card() -> String {
    let now = old_asking_before_a_plan().replace(
        "then say in one line what\nit tells you to.",
        "then say in one line that a\ncard asks them when it is done.",
    );
    let start = now.find("Praise (").unwrap();
    let end = start + now[start..].find("\n\n").unwrap() + 2;
    let now = format!("{}{}", &now[..start], &now[end..]);
    let start = now.find("\"备份那页可以进").unwrap();
    let end = now.find("### A question about a PR").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default before small unrelated jobs ran side by side, and criteria kept to what the person
/// asked for (12/28).
fn old_one_task_for_all() -> String {
    let now = old_announcing_a_card();
    let start = now.find("### Several small jobs that have").unwrap();
    let end = now.find("## Model and effort: no more").unwrap();
    let now = format!("{}{}", &now[..start], &now[end..]);
    let start = now.find("- Criteria ask for no more than").unwrap();
    let end = now
        .find("- Acceptance criteria describe the result")
        .unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default before Quoll said what it decides where the person left something open (12/27).
fn old_without_decided() -> String {
    let now = old_one_task_for_all();
    // "Merge them all" without one that waits is newer still.
    let start = now.find("\"Merge them all\" with one").unwrap();
    let end = now.find("A comment they leave to you to word").unwrap();
    let now = format!("{}{}", &now[..start], &now[end..]);
    let start = now.find("### Say what you decide for them").unwrap();
    let end = now.find("## The person's word comes first").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default before "merge it once its checks pass" was tried when it was said (12/26).
fn old_without_try_now() -> String {
    let now = old_without_decided();
    let start = now.find("### Merge a PR once its checks pass").unwrap();
    let end = now.find("### A question about a PR").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default before Gemini could be a task's worker (12/26).
fn old_with_codex_alone() -> String {
    old_without_try_now().replace(
            "Codex (OpenAI) and Gemini (Google) can be a task's worker too, in place of Claude. Choose one only
when the person asks for it: `--model codex` or `--model gemini`, or the `gpt-…` or `gemini-…` name
they gave. On a planned task it holds for every subtask's worker; leaders and verifiers stay on
Claude by themselves.
",
            "Codex (OpenAI) can be a task's worker too, in place of Claude. Choose it only when the person asks
for it: `--model codex`, or the `gpt-…` name they gave. On a planned task it holds for every
subtask's worker; leaders and verifiers stay on Claude by themselves.
",
        )
}

/// The default before the person could say of one task to merge it when it is done (12/25).
fn old_without_when_done() -> String {
    let now = old_with_codex_alone();
    let start = now.find("### Merge it when it is done").unwrap();
    let end = now.find("### A question about a PR").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default before Codex could be a task's worker (12/25).
fn old_without_codex() -> String {
    let now = old_without_when_done();
    let start = now
        .find("Codex (OpenAI) can be a task's worker too")
        .unwrap();
    let end = now.find("A model or effort the person names").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default before the plan followed what the person decides later (12/25).
fn old_without_plan_kept() -> String {
    let now = old_without_codex();
    let start = now
        .find("When it changes something an approved plan says")
        .unwrap();
    let end = now.find("A small, clear follow-up needs no talk").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default as shipped until 12/24, when one command on a PR was a task too.
fn old_without_pr_orders() -> String {
    let now = old_without_plan_kept();
    let start = now.find("## No task: one thing on a PR").unwrap();
    let end = now.find("## Simple: one task").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default before that, when nothing said which model a task needs and Opus
/// approved a PR (Luke 12/24).
fn old_without_models() -> String {
    let now = old_without_pr_orders();
    let start = now
        .find("## Model and effort: no more than the work needs")
        .unwrap();
    let end = now.find("## Complex: plan first").unwrap();
    format!("{}{}", &now[..start], &now[end..])
        .replace(
            "--phase approved --model <m> --effort <e> --brief \"<what>\"\n--acceptance \"<how we know>\"` (model and effort: see below),\nthen",
            "--phase approved --brief \"<what>\" --acceptance \"<how we know>\"`,\nthen",
        )
}

/// The default before that, without the work that starts after a merge.
fn old_without_after_merge() -> String {
    let now = old_without_models();
    let start = now.find("## Work that starts after a merge").unwrap();
    let end = now.find("## Talk it through first").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default as shipped until 12/24, when Captain listed a plan check's findings to the person
/// (`testdata/task_sizing_hand_split_1223.md`).
fn old_with_findings_told() -> String {
    let now = old_without_after_merge();
    let start = now
        .find("If the person made the subtasks and asks what")
        .unwrap();
    let end = now.find("## Always").unwrap();
    format!(
        "{}{}{}",
        &now[..start],
        include_str!("../testdata/task_sizing_hand_split_1223.md"),
        &now[end..]
    )
}

/// The default as shipped until 12/23 evening: up to five questions at once, and a plan "in
/// Needs you" while it was still being checked (real Claude, round 6).
fn old_with_five_questions() -> String {
    let questions = "2. the questions whose answers change the work and that only the person can answer (who gets it,
   what must not change, which of two things they meant): mostly one or two, never more than three;
3. what you propose: the scope, the rough approach, simple (one task run now) or a plan first, and
   the repository. What you have a good answer to yourself is no question: decide it here in a few
   words (\"cancelled dates stay out, unless you say otherwise\") and they correct it if it is wrong.

Keep the whole message short enough to read at a glance on one screen: a short line for each point.

";
    let submits = "plan's prose and submits it. That starts a plan check, and the plan is in the person's Needs you
only when the check is over, some minutes later: until then say that it is being checked, not that
it waits for them. The
";
    let before = old_with_findings_told();
    for now in [questions, submits] {
        assert!(before.contains(now));
    }
    before
            .replace(questions, "2. the questions whose answers change the work (scope, what is left out, which repository,
   constraints, how the result is checked): only those, at most about five;
3. what you propose: the scope, the rough approach, simple (one task run now) or a plan first, and
   the repository.

")
            .replace(submits, "plan's prose and submits it: that puts it in the person's Needs you and starts a plan check. The
")
}

/// The default as shipped until 12/23, when it did not say that a follow-up goes into the tree
/// it belongs to (Luke 12/23).
fn old_without_trees() -> String {
    let now = old_with_five_questions();
    let start = now
        .find("## First: does it belong to a tree you already have?")
        .unwrap();
    let end = now.find("## Talk it through first").unwrap();
    format!("{}{}", &now[..start], &now[end..])
}

/// The default as shipped until 12/22, when the terminal UI was removed.
fn old_naming_the_tui() -> String {
    old_without_trees().replace(
        "themselves as a draft is",
        "themselves as a draft (\"新主任务\" in the TUI with 先做计划) is",
    )
}

/// Today's default before a plan-first message from the New task page was a go-ahead (12/22:
/// Captain sometimes asked three questions first).
fn old_without_page_go() -> String {
    let page = "  A message that starts with \"新任务，先做计划\" or \"New task, plan first\" comes from the New task page:\n  the person pressed the button, so that is the go-ahead. Create the draft and start its leader at\n  once, without the talk. Ask first only when you cannot tell which repository. Write the questions\n  you would have asked into the brief: the plan answers or raises them, and the person reviews it.\n";
    assert!(old_asking_before_a_plan().contains(page));
    old_naming_the_tui().replace(page, "")
}

/// That default when it still asked before look-only work and small clear orders (Luke
/// 12/22: Captain dug through a full disk itself).
fn old_without_look_tasks() -> String {
    let now = old_without_page_go();
    let start = now
        .find("Skip it too for work that only finds something out")
        .unwrap();
    let end = now.find("## The person's word comes first").unwrap();
    format!(
            "{}{}",
            &now[..start],
            &now[end..]
        )
        .replace(
            "A small,\nclear order in a repository (\"fix the typo in the README title\") is a go-ahead too: make the task,\nstart it and say so in one line. When they only mention it, or it deletes or changes something\noutside a repository, the talk is one line: \"I'll make one task, <title>, done when <criteria>:\nrun it now?\"\n",
            "For small, clear\nwork the talk is one line: \"I'll make one task, <title>, done when <criteria>: run it now?\"\n",
        )
}

/// That default with the sizing rules swapped back for the ones that called any spec with
/// several parts complex (`testdata/task_sizing_sizes_1221.md`; the 12/21 benchmark split a
/// two-minute task into five workers).
fn old_with_part_sizing() -> String {
    let now = old_without_look_tasks();
    let start = now.find("## Simple: one task, run it now").unwrap();
    let end = now
        .find("Do: create the top-level task without `--phase`")
        .unwrap();
    format!(
            "{}{}{}",
            &now[..start],
            include_str!("../testdata/task_sizing_sizes_1221.md"),
            &now[end..]
        )
        .replace(
            "- When unsure whether one session is enough, propose simple and say why it might not be; the\n  person can still say 先做计划.\n",
            "- When unsure, choose complex.\n",
        )
}

/// The default before that with the leader handing-over paragraph swapped back for Captain's
/// own planning steps (`testdata/task_sizing_complex_1221.md`, Luke 12/21).
fn old_with_own_plans() -> String {
    let sizes = old_with_part_sizing();
    let start = sizes
        .find("Do: create the top-level task without `--phase`")
        .unwrap();
    let end = sizes
        .find("### When the person split it themselves")
        .unwrap();
    format!(
        "{}{}{}",
        &sizes[..start],
        include_str!("../testdata/task_sizing_complex_1221.md"),
        &sizes[end..]
    )
}

/// Forgotten once (#1603): homes with the default of the day before would have kept it for good.
#[test]
fn a_changed_default_lists_the_one_before() {
    assert_eq!(
        sha256_hex(TASK_SIZING_SKILL.as_bytes()),
        "4f5b1d6410bed4dcbc280dfbaeca891b828c5a91394e7d51f4840427168149a3",
        "you changed task_sizing.md: add the hash that stood here to EARLIER_DEFAULTS, then put the new one here"
    );
    for old in [
        old_asking_each_time(),
        old_with_checked_merges(),
        old_with_cards_for_comments(),
        old_with_checked_words(),
        old_without_sibling(),
        old_review_apart(),
        old_without_ready(),
        old_with_two_on_a_conflict(),
        old_without_attach(),
        old_holding_every_shop(),
        old_leaving_the_push(),
        old_writing_to_the_worker(),
        old_leaving_the_check_to_the_worker(),
        old_reading_logs_first(),
        old_task_for_everything(),
        old_with_five_choices(),
        old_with_one_repo(),
        old_long_talk(),
        old_without_turns(),
        old_asking_before_a_plan(),
        old_announcing_a_card(),
        old_one_task_for_all(),
        old_without_decided(),
        old_without_try_now(),
        old_with_codex_alone(),
        old_without_when_done(),
        old_without_codex(),
    ] {
        let before = sha256_hex(old.as_bytes());
        assert!(EARLIER_DEFAULTS.contains(&before.as_str()), "{before}");
    }
    assert_eq!(
        sha256_hex(old_without_after_merge().as_bytes()),
        "407780f7f1602eb896eb19cf4f65229febbb7834c31750555145cd06e63f35bf"
    );
}

#[test]
fn the_default_before_pr_questions_is_an_earlier_one() {
    let now = old_without_plan_kept();
    let start = now.find("### A question about a PR").unwrap();
    let end = now.find("## Simple: one task").unwrap();
    let old = format!("{}{}", &now[..start], &now[end..]).replace(
            "Several PRs: run it once for each, the lower ones first. One that stood on a PR just merged needs no\ntask to point it at the default branch: Quoll does that, and `merge` waits for it.\n",
            "",
        );
    let hash = sha256_hex(old.as_bytes());
    assert!(EARLIER_DEFAULTS.contains(&hash.as_str()), "{hash}");
}

#[test]
fn the_default_before_pr_orders_is_an_earlier_one() {
    let hash = sha256_hex(old_without_pr_orders().as_bytes());
    assert!(EARLIER_DEFAULTS.contains(&hash.as_str()), "{hash}");
}

#[test]
fn the_default_before_the_model_rules_is_an_earlier_one() {
    let hash = sha256_hex(old_without_models().as_bytes());
    assert_eq!(
        hash,
        "1023e6cec2d824a6785182130dd264750aa0ac91446919a7d66d993da671f5a9"
    );
    assert!(EARLIER_DEFAULTS.contains(&hash.as_str()));
}

#[tokio::test]
async fn an_untouched_earlier_default_is_brought_up_to_date() {
    assert!(
        !EARLIER_DEFAULTS.contains(&sha256_hex(TASK_SIZING_SKILL.as_bytes()).as_str()),
        "the current default must not be listed as an earlier one"
    );
    let home = tempfile::tempdir().unwrap();
    let p = task_sizing_path(home.path());
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    assert_eq!(
        sha256_hex(old_with_findings_told().as_bytes()),
        "3c2ab85a3c93fa594ea76228aaa8033bec8de3bba9826c348a16bf72d25bc849"
    );
    assert_eq!(
        sha256_hex(old_with_five_questions().as_bytes()),
        "339cab20b43f7be4cff035d4a70d711bd9d894e2786a3ab134a079ad2457ea2f"
    );
    assert_eq!(
        sha256_hex(old_without_trees().as_bytes()),
        "3570c5d0941b64e32dafea831d43c83b53d1aaeb49623463a08c135970eb8f28"
    );
    assert_eq!(
        sha256_hex(old_naming_the_tui().as_bytes()),
        "486bdb64faaa3f1a2a214ae4b1d8534b5813c25024163e2373991116014f156c"
    );
    assert_eq!(
        sha256_hex(old_without_page_go().as_bytes()),
        "297c3e46d40b0031a2b5ad64eda9cbe632593455183d9062db6588a8cff6bfcc"
    );
    // The default as shipped until 12/22, when finding something out was talked through first.
    assert_eq!(
        sha256_hex(old_without_look_tasks().as_bytes()),
        "32391f485abee0b518a044d9af5f367e8e0388bf967ed8a8cfd6aa1ceafe3e03"
    );
    // The default as shipped until 12/21 11:00 UTC, when any spec with several parts was complex.
    assert_eq!(
        sha256_hex(old_with_part_sizing().as_bytes()),
        "d7cd14070e77d88eedc0d83e187745e6e44d75a861c5bf377738ac89deb655f4"
    );
    // The default as shipped until 12/21 07:00 UTC, when Captain built complex plans itself
    // instead of handing them to the tree's leader.
    let own = old_with_own_plans();
    assert_eq!(
        sha256_hex(own.as_bytes()),
        "3b0275e4818b2fa88f23a854ddc928aa6ea1c2f8f2d36a3bbfae20bfcf7a4bed"
    );
    // Before that, Captain did not talk new work through first.
    let talk = own.find("## Talk it through first").unwrap();
    let talk_end = talk + own[talk..].find("## The person's").unwrap();
    let no_talk = format!("{}{}", &own[..talk], &own[talk_end..])
        .replace("started now),\n  with no talk first.", "started now).")
        .replace(
            "\"write the plan\": the complex",
            "\"plan it\": the complex",
        )
        .replace(
            " If the scope is still unclear, talk it through\n  first as above.",
            "",
        );
    assert_eq!(
        sha256_hex(no_talk.as_bytes()),
        "7a96cb0be2f80da13a1d876e1bd9b712313a4141ec7ae6a8784ecd9cb98b9fbd"
    );
    // Before that, acceptance criteria were not one per line.
    let one_per_line = "  Several criteria are a numbered list, one per line (\"1. …\", a line break, \"2. …\"), never\n  several on one line.\n";
    assert!(no_talk.contains(one_per_line));
    let joined = no_talk.replace(one_per_line, "");
    assert_eq!(
        sha256_hex(joined.as_bytes()),
        "2b079d0bda414bcb67ba95f0abc442d970b7d659f5b2b719d7e9d38a40cb59e7"
    );
    // Before that, it did not name the plan prose step.
    let prose_step = joined.find("write the plan's prose").unwrap();
    let prose_end = prose_step + joined[prose_step..].find("Then run\n").unwrap();
    let no_prose = format!(
            "{}run\n{}",
            &joined[..prose_step],
            &joined[prose_end + "Then run\n".len()..]
        )
        .replace(
            " Never skip these two steps, however long the\nconversation has been: without them the person gets a bare tree with no plan and no check, and\nsubmit refuses a tree with subtasks and no prose.",
            "",
        )
        .replace(
            "Then write the prose and submit the plan (`capi plan prose …`, then `capi plan submit <root>`)",
            "Then submit the plan (`capi plan submit <root>`)",
        );
    assert_eq!(
        sha256_hex(no_prose.as_bytes()),
        "db2c95e0fa673c81f4aa9aed1d147b5e0fef74157d21e2c211d3983fe95de0e3"
    );
    // The default as shipped until 12/19.
    let start = no_prose.find("## The person's word comes first").unwrap();
    let end = start + no_prose[start..].find("## Simple").unwrap();
    let old = format!("{}{}", &no_prose[..start], &no_prose[end..]);
    assert_eq!(
        sha256_hex(old.as_bytes()),
        "c0da9f3bafe96f83cb0d9b71c598893516c1827343455cc55d3ad67efe422b26"
    );
    std::fs::write(&p, &old).unwrap();
    ensure_task_sizing_skill(home.path()).await;
    assert_eq!(std::fs::read_to_string(&p).unwrap(), TASK_SIZING_SKILL);
    std::fs::write(&p, &joined).unwrap();
    ensure_task_sizing_skill(home.path()).await;
    assert_eq!(std::fs::read_to_string(&p).unwrap(), TASK_SIZING_SKILL);
    // One changed byte makes it the person's: kept.
    std::fs::write(&p, format!("{old} ")).unwrap();
    ensure_task_sizing_skill(home.path()).await;
    assert_eq!(std::fs::read_to_string(&p).unwrap(), format!("{old} "));
    assert_eq!(std::fs::read_dir(p.parent().unwrap()).unwrap().count(), 1);
}
