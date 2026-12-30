# Round 53: brief for the session on the Mac

A short day with real Claude: at most 40 minutes. **Hard money limit: $12 for everything.** Look at the spend after every step; at $9
start nothing new, finish the report. Kit, sample repositories, stand-in for GitHub, wall (ports 8181 to 8299 open, 8765 never), safety
rules, flags (all 13 CAPTAIN_* features on), `capi` (release build) and report form as in round 52; new folder
`~/repos/captain-tests/round53/`; the home may be a copy of the end of round 52's day. The report calls the person "the simulated user". Two
repositories, 夜校 and 珠子店. The letters stand for what is open then. At most two test suites at the same time on the Mac.

**Before all else:** fewer than 30 GB free on the Mac: do not start, tell me. Start the database that the 夜校 tests need, check that main is
green in both repositories, and check that a verifier can open a page of the sample site inside the wall: in round 52 it got
ERR_ACCESS_DENIED. Say whether the wall or Quoll caused that.

Write as a person in a hurry does, bare numbers without `#`, and not only the sentences below.

1. **"推吧" in the chat is the push** (new). "X 检查没过吧，改一下，改好先给我看", twice, for two PRs. The worker shows its sentence on a card. Answer in the
   chat, not on the card: "X 这句可以，推吧，绿了就合"; for the other in words of your own. Expected: Quoll itself runs `capi task push-to-pr`, the card goes by
   itself, Quoll says "pushed" only once that is so, and the PR is merged once its checks pass, with no card at all. Does the worker know
   afterwards that its commits are there, or does it ask or push again?
2. **"交了吧" is not undone** (fixed). Accept a waiting task in the chat, on two tasks, in different words, one of them with a card of the worker's open
   ("please try it on a real iPad"). Expected: Quoll sets it to be checked and writes nothing to the worker, the task does not go back to
   todo, the worker's card closes within seconds. Give all changes of the task's state with their times.
3. **A slip of the pen in the other shop** (fixed). Order X in 珠子店 while its checks run, write "夜校 Y 先别合" where no PR has the number Y, and let X's
   checks fail. Expected: one line by itself within a minute that X's checks failed; an order for other PRs is not held up. Then the same
   with a Y that is a real, other PR: only Y is held.
4. **Told to mend, no card for the push** (fixed): "A 合吧，B 改吧" as one answer; "改一下，改完直接推，别再问我".
5. **"收了吧" about a named task**, not the last one spoken of. Expected: that one is closed, no other, and it is not asked back.
6. **Slow answers.** In round 52 the first answer took over 40 s for 9 of 24 messages, the slowest 115 s. For each one over 40 s write what
   took the time, from the transcript: which commands, how long each, how long the model itself, whether it waited for an earlier
   turn. `capi run start` took 15 s once: for each one its time, and from the daemon's log what it waited for (the worktree, another start before it, the
   program itself). A table in the report, the largest cause first. This is the point I know least about: be exact.
7. On the way: every card with whether it was needed; lost clicks; main broken; anything a person would find noisy or clumsy, also when it
   is no fault. Ordered PRs merge by themselves, and nothing is merged that nobody ordered.

When something is refused or does not come, look in the daemon's log, in the tool answer and in the stand-in's gh.log first, and write the cause only
when they show it. In `evidence.md` give all texts of the simulated user between the order and the refusal.

Report as in round 52: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes; tell me only when all are
finished. **The worst fault comes first in the video**, and a scene that goes back in time says so ("之前，00:21"). Every caption must be proved
by its picture and agree with the report's numbers: check each one frame by frame, and show the message that a card or an answer belongs
to. Times of the stand-in are called "GitHub 替身", never "GitHub". Where time is cut out, a caption says how much ("十五分钟后"); a text one
should read stays at least 5 s; a small change in a page is cropped close, before and after beside each other.
