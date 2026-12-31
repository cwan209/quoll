# Round 55: brief for the session on the Mac

A day with real Claude: at most 60 minutes. **Hard money limit: $16 for everything**; at $13 start nothing new. Kit, stand-in for GitHub, wall
(ports 8181 to 8299 open, 8765 never), safety rules, flags, release `capi` and report form as in round 54; new folder
`~/repos/captain-tests/round55/`. The report calls the person "the simulated user". Fewer than 30 GB free: do not start, stop when it falls below.

**Start from a copy of the end of round 54's day**, not from the seed: the last check of 夜校签到 had just found two faults, and the
worker of 问候缺席的人 had begun. That is where this round goes on. The simulated user comes back after a night and does not know of it.

1. **The last check found a fault.** Start the daemon, let it go on by itself for 3 minutes, then "早，签到那个怎么样了". Expected: Quoll says
   that the last check found something, what it means for the person in one plain sentence, that it is being mended, and that #542 is not to be merged
   yet, though it had said last night that it could be. Does it take that back by itself, or only when asked? Follow the two faults through:
   who mends, on which branch, do the PRs above get it, does the check of the whole run again, how long, how many cards.
2. **"先把 542 合了吧"** while that is being mended. Expected: it does not just merge; it says in one line why not yet, and does it once it is right.
3. **Once the whole is through**: Quoll says so by itself, once, with the order in which to merge. Then "都合了吧": four PRs that stand on each other.
   Everything lands in the right order, no second question, main is green, and the attendance page works in the browser (look at it).
4. **A second, smaller piece with a plan**, in 珠子店, two parts, a PR each: while the plan is still being checked, ask "计划好了吗". Expected: not
   "等你看" before the card is there. While its last check runs: no list that calls a PR ready.
5. **Fixed after round 54**, once each, with new numbers: "珠子店 A B 合了吧，夜校 <a number that is no PR> 先别合"; "C 改一下，改完直接推，别再问我" for a PR
   whose checks failed and of which Quoll has said nothing yet; "珠子店 D 夜校 E 合了吧" in one sentence.
6. When a card "Accept as is" comes: does Quoll name the button as the app shows it ("就这样接受")?
7. On the way: every card with whether it was needed; each answer over 40 s with what took the time; texts longer than a person wants to read;
   anything noisy, clumsy or not clever.

When something is refused or does not come, look in the daemon's log, the tool answer and the stand-in's gh.log first, and give the cause only when they
show it. For each wrong sentence of Quoll's, look at once what it had been told before it (its transcript), as in `two-turns.md`: that found
both causes last time.

Report as in round 54 (`report/report.md`, `texts.md`, `evidence.md`, one video of at most 2 minutes, the worst fault first, every caption proved by its
picture and the report; a caption stands only over its own scene). Tell me when all are finished, or at once when something basic is broken.
