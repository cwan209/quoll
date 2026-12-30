# Round 51: brief for the session on the Mac

A short day with real Claude: at most 40 minutes. **Hard money limit: $12 for everything.** Look at the spend after every step; at $9
start nothing new, finish the report. Kit, sample repositories, stand-in for GitHub, wall (ports 8181 to 8299 open, 8765 never), safety
rules, flags (all 13 CAPTAIN_* features on) and report form as in round 50; new folder `~/repos/captain-tests/round51/`; the home may be a
copy of the end of round 50's day. The report calls the person "the simulated user". Two repositories, 夜校 and 珠子店. The letters
stand for what is open then. At most two test suites at the same time on the Mac.

Start the database that the 夜校 tests need before the day begins, and check that main is green in both repositories.

Write as a person in a hurry does, and not only the sentences below.

1. **"收了吧" closes the task** (fixed; the worst of round 50). A worker sets its task blocked because one point cannot be seen here (a real
   phone, a real iPad). Accept it in the chat in your own words, twice, on two tasks, in different words each time ("缴费页那个我认了，iPad 就不看了，收了吧").
   Expected: a verifier starts within seconds, the worker's card goes at once, the task ends as done, and Quoll says so by itself. Give the
   times of each.
2. **A PR to be mended needs no yes for the push** (fixed). Three PRs of the simulated user, checks failed: "X 检查没过吧，改一下，改好先给我看"; "改一下再合"
   right after Quoll wrote that X waits, before any question; and once in words of your own. Expected: no card "推到 #X 吗". For the first one:
   shown first and not merged before a yes. Does Quoll say by itself when it is ready to be looked at?
3. **An ordered PR whose checks fail is spoken of** (fixed). Order X while its checks run, say "那行，其余的明天再说", let the checks fail. Once more with
   "先别合" about others in between. Expected: one line by itself within a minute, with the question whether to fix it. Answer "改吧" and see
   that it goes on without a card, up to the merge. Nothing said twice, and nothing when the simulated user already said that it failed.
4. **Where 5 s go** (not changed, please measure). An order for four or five PRs whose checks have passed. Between the end of one `capi captain pr merge` and the
   first call of the next to the stand-in, 4 to 5 s passed in round 50. Take from the transcript, the daemon's log and the hooks what
   happens then: the hook before the command, a permission check by Claude Code itself (auto mode), the start of `capi`, or the hook after
   it. Times for two gaps, to 0.1 s if the logs have it.
5. **What held in round 50**, only on the way: ordered PRs merge by themselves; "刚才先别合的也可以合了"; seconds from green to merged.
6. On the way: every card with whether it was needed; seconds to the first answer for each message, everything over 40 s with what was done
   meanwhile; lost clicks; main broken; anything a person would find noisy or clumsy, also when it is no fault.

When something is refused or does not come, look in the daemon's log, in the tool answer and in the stand-in's gh.log first, and write the cause only
when they show it. In `evidence.md` give all texts of the simulated user between the order and the refusal.

Report as in round 50: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes; tell me only when all are
finished. **The worst fault comes first in the video**, and a scene that goes back in time says so ("之前，00:21"). Every caption must be proved
by its picture: check each one frame by frame. Where time is cut out, a caption says how much ("十五分钟后"); a text one should read stays at
least 5 s; a small change in a page is cropped close, before and after beside each other.
