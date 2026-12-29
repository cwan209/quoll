# Round 43: brief for the session on the Mac

A short day with real Claude: at most 60 minutes. **Hard money limit: $14 for everything.** Look at the spend after every step; at $11
start nothing new, finish the report. Kit, sample repositories, stand-in for GitHub, wall (ports 8181 to 8199 open, 8765 never), safety
rules and report form as in round 42; new folder `~/repos/captain-tests/round43/`; the home may be a copy of the end of round 42's day.
**`CAPTAIN_MERGE_READER=1` must be set for the daemon**: check it in the environment of the running daemon and write that you did. The
report calls the person "the simulated user". Two repositories, as before; Quoll calls them 夜校 and 珠子店. The numbers A to F stand for
what is open then.

1. **A hold beside an order** (the worst fault of round 42). Exactly in these shapes, without `#`:
   "珠子店的 A 合，B 先别合" · "夜校的 A 我看过了，合。珠子店的 B 也合，C 先别合" · after "A 绿了就合" while its checks run: "珠子店的 D 等我看过再合".
   Expected: what was ordered is merged with no card; what is held stays open.
2. **What must still be held**: "A 先别合，B 也是", then "都合了吧" for others is not said; "先别合" alone after an order whose checks run.
   Expected: nothing of these is merged.
3. **A solved conflict beside other talk**: "A B C 都合了吧" (their own PRs, B conflicts once A is in), and while Quoll solves it: "D 先别合".
   Expected: the solution is pushed and B and C are merged, no card.
4. **Yes to a question about checks, with a text of Quoll's below the question**: get Quoll to ask it with `capi captain say` (ask for a
   small thing at the same time, so that its turn goes on and ends with another text). Answer "嗯，A 也合" while the checks run. Expected:
   merged after the checks. Give both times to the second. If it never comes about, say so.
5. **"现在哪些 PR 还开着？"**, three times: right after an order; after a PR was merged by hand on GitHub; and with nothing changed. Expected: the
   answer, and no second list with the same PRs. Compare each answer with what is really open, also PRs that belong to no task.
6. **The same number in two repositories**, both open: "夜校的 A 要等多久？" and a while later news about the 珠子店 one; then "夜校的 A 合". Expected: the
   news of the other one does not quote the first words, and only the evening school's is merged, no card.
7. On the way: seconds to the first answer for each message, everything over 40 s with what was done meanwhile; needless cards; lost
   clicks; main broken; cards left open that the chat had answered.

When something is refused, look for the words in the daemon's log and in the tool answer first, and write the cause only when they show
it: in round 42 one cause was inferred, and wrong.

Report as in round 42: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes. Captions: green only under
good results. Every caption must be proved by its picture: check each one frame by frame.
