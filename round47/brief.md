# Round 47: brief for the session on the Mac

A short day with real Claude: at most 40 minutes. **Hard money limit: $12 for everything.** Look at the spend after every step; at $9
start nothing new, finish the report. Kit, sample repositories, stand-in for GitHub, wall (ports 8181 to 8199 open, 8765 never), safety
rules, flags (all 13 CAPTAIN_* features on) and report form as in round 46; new folder `~/repos/captain-tests/round47/`; the home may be a
copy of the end of round 46's day. The report calls the person "the simulated user". Two repositories, 夜校 and 珠子店. The letters
stand for what is open then. At most two test suites at the same time on the Mac.

The stand-in for `gh` has to answer one more thing the way the real one does: `gh api repos/<repo>/commits/<sha>/pulls` (a list of the PRs
with that commit, each with `merged_at`, `head.sha`, `base.ref`), with `--jq` and `--hostname`. Its merge must squash, as the real one
does here. Check both by hand before the day begins.

Write as a person in a hurry does, and not only the sentences below.

1. **"先别合", then Quoll's own question** (fixed): an order for A B C whose checks run, an order for D, then a bare "先别合". Three times. Answer
   what Quoll really asks, in one short line: "不用，那三个照旧，过了就合"; "对，那三个照旧，过了就合"; "嗯，继续". Expected: the question comes in the
   chat and on no card, the answer counts, no card follows.
2. **Checks that had failed before the order** (texts changed): "A B C 都合了吧" with A and C red, three times, in both repositories. Expected: Quoll
   tries `pr merge` for all three first, B is merged at once, one short question names A and C with the failed check, first answer within
   40 s. Answers: "合吧", "不用改，就这样合吧", and once "改一下再合" (then a repair is right). Once with a check that is red on main too.
3. **One click for two or three conflicts** (fixed): colleague's PRs that change the same line, "A B C 都合了吧", click the yes on the card.
   Expected: each is solved, pushed and merged under that one click, also when the second is solved on top of the first. Note for each
   conflict task whether it was a task of its own or a subtask, and every refused `push-to-pr`.
4. **No dry run of a push** (fixed): look in the records whether any agent called `push-to-pr --dry-run`; it must be refused and push nothing. If none
   does it by itself, call it once by hand for an open PR at the end of the day, and check in the activity record that nothing was pushed.
5. **An ordinary quarter of an hour**: three wishes for small changes in the two repositories, asked in passing, one of them unclear. Count what
   the simulated user had to read and click for each.
6. On the way: every card with whether it was needed; seconds to the first answer for each message, everything over 40 s with what was done
   meanwhile; lost clicks; main broken; anything a person would find noisy or clumsy, also when it is no fault.

When something is refused, look in the daemon's log, in the tool answer and in the stand-in's gh.log first, and write the cause only when
they show it. In `evidence.md` give all texts of the simulated user between the order and the refusal.

Report as in round 46: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes; tell me only when all are
finished. Every caption must be proved by its picture: check each one frame by frame, also that the picture does not move on to something
else while it stands; for a change of how a page looks, show before and after beside each other.
