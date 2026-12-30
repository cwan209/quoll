# Round 52: brief for the session on the Mac

A short day with real Claude: at most 40 minutes. **Hard money limit: $12 for everything.** Look at the spend after every step; at $9
start nothing new, finish the report. Kit, sample repositories, stand-in for GitHub, wall (ports 8181 to 8299 open, 8765 never), safety
rules, flags (all 13 CAPTAIN_* features on) and report form as in round 51; new folder `~/repos/captain-tests/round52/`; the home may be a
copy of the end of round 51's day. The report calls the person "the simulated user". Two repositories, 夜校 and 珠子店. The letters
stand for what is open then. At most two test suites at the same time on the Mac.

The shared build now has two programs: `capi` (built like the one people have) and `capi-debug` (slower, stops on some faults). Use `capi`
for the day. If only a debug one is there, say so at the top of the report: its times say nothing about people's.

Start the database that the 夜校 tests need before the day begins, and check that main is green in both repositories. If 珠子店 and 夜校 both had
a PR with the same number, one merged long ago, use that number in step 2.

Write as a person in a hurry does, bare numbers without `#`, and not only the sentences below.

1. **"交了吧" gets the task checked** (a new rule for Quoll; the worst of round 51). A worker waits for the simulated user because one point
   cannot be seen here (a real phone, a real iPad). Accept it in the chat, on two tasks, in different words ("提醒邮件那个不用真 iPhone 看了，我信你，交了吧").
   Expected: Quoll itself sets the task to be checked, does not leave that to the worker, says "it is being checked" only when that is true, and a
   verifier starts within seconds. Give the command and its answer, and the times.
2. **A PR to be mended needs no yes for the push** (fixed twice more). "X 检查没过吧，改一下，改好先给我看", where the other shop had a PR X that is merged;
   "改吧。" with a second sentence about something else, as the answer to Quoll's question about failed checks. Expected: no card "推到 #X 吗".
3. **One order for two shops** (fixed). "珠子店 A B C 夜校 D E 都合了吧", all green. Then "F 也合了". Expected: no card at all.
4. **A slip of the pen** (fixed). Order X while its checks run, write "Y 先别合" where no PR has the number Y, and let X's checks fail. Expected: one line by
   itself within a minute that X's checks failed. What does Quoll make of Y?
5. **Seconds per merge, once more.** An order for four or five PRs whose checks have passed: from one merge to the next, and how much of that is the
   small model, the stand-in, Claude Code, and `capi` with its daemon. In round 51 the last took 5 to 8 s with a debug build.
6. **What held in round 51**, only on the way: "收了吧"; ordered PRs merge by themselves; failed checks are told.
7. On the way: every card with whether it was needed; seconds to the first answer for each message, everything over 40 s with what was done
   meanwhile; lost clicks; main broken; anything a person would find noisy or clumsy, also when it is no fault.

When something is refused or does not come, look in the daemon's log, in the tool answer and in the stand-in's gh.log first, and write the cause only
when they show it. In `evidence.md` give all texts of the simulated user between the order and the refusal.

Report as in round 51: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes; tell me only when all are
finished. **The worst fault comes first in the video**, and a scene that goes back in time says so ("之前，00:21"). Every caption must be proved
by its picture: check each one frame by frame, and show the message that a card or an answer belongs to. Times of the stand-in are called
"GitHub 替身", never "GitHub". Where time is cut out, a caption says how much ("十五分钟后"); a text one should read stays at least 5 s; a small
change in a page is cropped close, before and after beside each other.
