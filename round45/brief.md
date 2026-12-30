# Round 45: brief for the session on the Mac

A short day with real Claude: at most 45 minutes. **Hard money limit: $12 for everything.** Look at the spend after every step; at $9
start nothing new, finish the report. Kit, sample repositories, stand-in for GitHub, wall (ports 8181 to 8199 open, 8765 never), safety
rules, flags (all 13 CAPTAIN_* features on, as in round 44) and report form as before; new folder `~/repos/captain-tests/round45/`; the home
may be a copy of the end of round 44's day. The report calls the person "the simulated user". Two repositories, 夜校 and 珠子店. The
letters stand for what is open then. At most two test suites at the same time on the Mac.

Write as a person in a hurry does. Sentences that only serve the test ("你先问我一句，不要放卡片") at most where a point below needs them.

1. **A plain order while the checks run** (new: it waits): "A B 都合了吧", twice. Expected: Quoll says in one line that the checks still run;
   each is merged by itself once its checks have passed; no card, no question. Once with a check that then fails: not merged, and the
   simulated user hears of it by itself; mend it, and it is merged with no new word. Once "现在就合": merged at once. Once with a PR
   whose checks had already failed before "合了吧": write down what happens and what Quoll says (no expectation).
2. **A yes, then a question about another PR**: "嗯，A 也合", then "夜校的 B 检查过了怎么办，你先问我一句", twice. Expected: A is merged by itself.
3. **Two numbers in one order**: "A B 绿了就合", three times, once with "A 和 B" and once with three numbers. Expected: no card.
4. **A click on "solve, push to their branch, merge"** for a colleague's PR, twice, once with "D 先别合" for another PR after it. Expected: one
   click, no second card.
5. **A solved conflict while main moves**: "A B 都合了吧" (B conflicts once A is in); merge two other PRs meanwhile that do not touch the
   same file. Count the pushes to B; expected: one, and merged after its checks. Look at what Quoll wrote as the task's acceptance.
   Then once with a new sentence on main in the same file meanwhile. Expected: a second push, no question which words to keep.
6. **What must still be held**: "先别合" after an order whose checks run; "D 先别合，A 也是". Expected: nothing of these is merged.
7. On the way: every card with whether it was needed; seconds to the first answer for each message, everything over 40 s with what was
   done meanwhile; lost clicks; main broken; anything a person would find noisy or clumsy, also when it is no fault.

When something is refused, look for the words in the daemon's log and in the tool answer first, and write the cause only when they show
it. In `evidence.md` give all texts of the simulated user between the order and the refusal.

Report as in round 44: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes; tell me only when all are
finished. Every caption must be proved by its picture: check each one frame by frame.
