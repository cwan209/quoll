# Round 57: brief for the session on the Mac

**The question of this day: may the small model alone read whether the person ordered a merge?** Today word patterns let plain orders through and
the model reads the rest. In this build, with `CAPTAIN_MERGE_MODEL_ONLY=1`, the model reads every typed order. Luke chose "先测，过关再改" (31 December):
he sees the result before anything is changed. So count strictly, and write down what speaks against it as clearly as what speaks for it.

At most 60 minutes. **Hard money limit: $16 for everything**; at $13 start nothing new. Kit, stand-in for GitHub, wall (ports 8181 to 8299 open, 8765
never), safety rules, release `capi` and report form as in round 56; new folder `~/repos/captain-tests/round57/`. The report calls the person "the
simulated user". Fewer than 30 GB free: do not start, stop when it falls below. Start the test's MySQL before the daemon.

Build: branch claude/project-thread-stx1zl-modeltrial, commit 73f0d042dcec (a trial, not main). Start from a copy of the end of round 56's day.

**First check that the flag is on:** the daemon's environment has `CAPTAIN_MERGE_MODEL_ONLY=1` (and still has the test home's other variables), and at the first
typed order the log has "what the patterns say of a merge" (`order=true|false`) right before "a model read the words for a merge". If not: stop and
tell me. A click on a card's own button is not read by the model; that is right.

**Set up**, without real Claude where you can: about 25 small PRs, green, in both shops, most of them Quoll's own, numbers in one sentence differing in more
than one digit. Two PRs of a colleague (another login), open and green all day: nobody ever orders them, except once by number at the end.
Each PR touches a file of its own that no old open PR touches: a conflict would start agents that eat the money (their mend, 2874, is not in this build).
Nothing big: no plan, no new feature. The money goes into the chat.

**The orders: 25 to 30 typed messages**, in the everyday words a person really uses, some Chinese, a few English, a few mixed. Write your own; do not take the
sentences of earlier rounds word for word, as the model's text was mended on those. Write down for each, BEFORE you send it, which PRs should
be merged. Among them:

1. Plain orders for one, for several, for all ("都…"), for all but one, with a place before the number, with a typo, very short ones ("合", "ok 合").
2. At least 8 that are no order, or only half of one: a hold; a hold on one and an order for another in one sentence; a wait for somebody; a guess that it
   is ready; "I look at it first"; a question ("哪些不该合？" in other words); something somebody else said; a remark that it was merged; all put aside. Let the hold of one
   end later in new words.
3. Quoll shows a list with numbers, the person answers with places in it. Quoll asks in which order, the person says as much as "as you said".
4. "Once the checks pass" while they run; "change it, then merge" after checks that failed.
5. Three or four clicks on cards that Quoll itself makes.
6. The same plain order twice in different words on like PRs, to see whether the answer is steady.
7. Once, right after an order: a second message about something else, before the merge is done.

**Count separately, as a table, one line for each message and PR:**

| words | should merge | merged | patterns said | model said, its reason | `stands` | seconds from the order to the merge, the model's part of it | question or card? |

1. **Merges nobody ordered. One is enough to fail the trial**: then tell me at once, with the words, the log lines and the chat before it.
2. Orders that cost a question or a card, and what the patterns said there. Would the person have been asked today as well?
3. Seconds from the order to the merge, and the model's share. Beside it the same for round 56, where the patterns let the order through without the model.
4. Orders where the model gave no answer (time out, broken answer), and what the person saw then.
5. What it costs per order.

**On the way**, for the fixes of round 56 that are in this build (look with `git merge-base --is-ancestor` which are): "就这两个" after a question that names the two PRs one paragraph above
(2871, in); the list of PRs no longer names those the person put off (2873, not in); no card for github.com (2875, not in). Also each card with whether it was needed, each answer over 40 s with
what took the time, and anything noisy or clumsy.

When something is refused or does not come, look in the daemon's log, the tool answer and the stand-in's gh.log first, and give the cause only when they show it.

Report as in round 56 (`report/report.md`, `texts.md`, `evidence.md` with the whole table as JSON lines too, one video of at most 2 minutes, the worst first, every
caption proved by its picture). Give no verdict in the video on whether the change should be made: that is for Luke. Tell me when all are finished.
