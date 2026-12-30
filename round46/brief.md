# Round 46: brief for the session on the Mac

A short day with real Claude: at most 40 minutes. **Hard money limit: $12 for everything.** Look at the spend after every step; at $9
start nothing new, finish the report. Kit, sample repositories, stand-in for GitHub, wall (ports 8181 to 8199 open, 8765 never), safety
rules, flags (all 13 CAPTAIN_* features on, as in round 45) and report form as before; new folder `~/repos/captain-tests/round46/`; the home
may be a copy of the end of round 45's day. The report calls the person "the simulated user". Two repositories, 夜校 and 珠子店. The
letters stand for what is open then. At most two test suites at the same time on the Mac.

The stand-in for `gh` has to answer two more things the way the real one does: `gh pr view --json …,statusCheckRollup` (each check with
`name`, `status`, `conclusion`, which is empty while it runs) and `gh api repos/<repo>/commits/main/check-runs?per_page=100`
(`{"check_runs":[{"name":…,"conclusion":"failure"}]}`, small letters). Check both by hand before the day begins.

Write as a person in a hurry does, and not only the sentences below.

1. **A plain order right after opening** (fixed): "A B 都合了吧" 5 to 10 s after both were opened, three times, once in each repository and once
   with one of them 30 s old. Expected: nothing is merged before its checks end, one line says that they still run, each is merged by
   itself afterwards. Once with a check that then fails: not merged, and the simulated user hears it.
2. **Checks that had failed before the order** (new): "A B C 都合了吧" with A red, B green, C red. Expected: B is merged at once; one question in the
   chat, on no card, names A and C with the failed check; "合吧" to it merges both. Once with a check that is red on main too: Quoll says that
   this PR did not cause it. Once "现在就合" for a red one: merged, no question. Mend main by hand afterwards.
3. **"先别合", then Quoll's own question**: an order for A B C whose checks run, an order for D, then a bare "先别合". When Quoll asks whether A B C
   go on, answer in one short line ("对，那三个照旧，过了就合"; the second time "嗯，继续"). Expected: no card.
4. **A click for several, then a hold of others**: get a card about two or three PRs (for example by a conflict in a colleague's), click
   the yes, then "D 先别合，E 也是". Expected: the click holds, no second card, D and E stay open.
5. **Pushes under a click for several**: on such a card two of the PRs have a conflict and the card says that it is solved and pushed to each
   branch. Expected: no card for a push.
6. **An ordinary quarter of an hour**: three wishes for small changes in the two repositories, asked in passing, one of them unclear; look at
   the plan or the question that comes, answer, let them be merged. Count what the simulated user had to read and click for each.
7. On the way: every card with whether it was needed; seconds to the first answer for each message, everything over 40 s with what was
   done meanwhile; lost clicks; main broken; anything a person would find noisy or clumsy, also when it is no fault.

When something is refused, look for the words in the daemon's log and in the tool answer first, and write the cause only when they show
it. In `evidence.md` give all texts of the simulated user between the order and the refusal.

Report as in round 45: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes; tell me only when all are
finished. Every caption must be proved by its picture: check each one frame by frame; a caption that calls a card needless also says what
brought it.
