# Round 50: brief for the session on the Mac

A short day with real Claude: at most 40 minutes. **Hard money limit: $12 for everything.** Look at the spend after every step; at $9
start nothing new, finish the report. Kit, sample repositories, stand-in for GitHub, wall (ports 8181 to 8299 open, 8765 never), safety
rules, flags (all 13 CAPTAIN_* features on) and report form as in round 49; new folder `~/repos/captain-tests/round50/`; the home may be a
copy of the end of round 49's day. The report calls the person "the simulated user". Two repositories, 夜校 and 珠子店. The letters
stand for what is open then. At most two test suites at the same time on the Mac.

Start the database that the 夜校 tests need before the day begins, and check that main is green in both repositories.

Write as a person in a hurry does, and not only the sentences below.

1. **Ordered PRs are never forgotten** (fixed; the worst of round 49). Order A B C whose checks run, then D whose check has failed. Three times:
   - "改一下再合" BEFORE Quoll's question about D shows (right after Quoll has written that D waits, as at 10:21:10 in round 49);
   - "改一下再合" as the answer to the question;
   - "那行，其余的明天再说" while A B C still wait. This one is unclear on purpose: say what Quoll makes of it, and whether that is what a person meant.
   Expected for the first two: A B C are merged by themselves after their checks. Wait for each PR until 4 minutes after green, before the day ends too.
2. **"改一下再合" is an order** (fixed): D from above is mended, pushed and merged once its checks pass, with no card. Once more with "改好先给我看":
   there Quoll has to show it first.
3. **"X 合了吧，刚才先别合的 A B C 也可以合了"** (fixed): after an order for A B C, "先别合" and "都算". No card for X.
4. **How long** (changed): seconds from green to merged for every PR that waited (GitHub is looked at every 20 s now, it was 60). For orders of three and of five
   ("这五个都合了吧" under Quoll's list, "夜校 A B C 都合了吧"): how many times the model was asked (should be once for each sentence) with every `ms`, the
   seconds to the first merge and to each next one. For two merges in the middle of an order also where the rest of the time goes: the times
   of each call in gh.log between the start and the end of the command.
5. **Accepting in the chat** (changed): let a worker's task end with a partial check. Accept it in your own words in the chat, twice in different words, and once
   as the answer to a worker's question. Expected: no second card about the same task. Give the sentences that still brought a card word for word.
6. On the way: every card with whether it was needed; seconds to the first answer for each message, everything over 40 s with what was done
   meanwhile; lost clicks; main broken; anything a person would find noisy or clumsy, also when it is no fault.

When something is refused or does not come, look in the daemon's log, in the tool answer and in the stand-in's gh.log first, and write the cause only
when they show it. In `evidence.md` give all texts of the simulated user between the order and the refusal.

Report as in round 49: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes; tell me only when all are
finished. Every caption must be proved by its picture: check each one frame by frame. Where time is cut out, a caption says how much
("十五分钟后"); a text one should read stays at least 5 s; a small change in a page is cropped close, before and after beside each other.
