# Round 56: brief for the session on the Mac

A day with real Claude: at most 60 minutes. **Hard money limit: $16 for everything**; at $13 start nothing new. Kit, stand-in for GitHub, wall
(ports 8181 to 8299 open, 8765 never), safety rules, flags, release `capi` and report form as in round 55; new folder
`~/repos/captain-tests/round56/`. The report calls the person "the simulated user". Fewer than 30 GB free: do not start, stop when it falls below.

**Start from a copy of the end of round 55's day.** Numbers of PRs in one sentence must differ in more than one digit: "562 先别合" beside #542 is
taken for a slip on purpose.

1. **The morning.** Start the daemon and say nothing for 3 minutes. What does it do by itself, what does it cost, does it say anything, and would a
   person have wanted it? (Round 55: 2.60 dollars before anybody spoke, and no word.)
2. **A small piece with a plan, three parts that stand on each other, a PR each**, in 珠子店; keep it small, three files are enough. When the whole is
   through: "都合了吧". Expected: all three land in the right order without another word from the person, no question at the third, one short word when it
   is done, main green. Write down for each merge: when it was done, what Quoll waited for, whether the finished job started again, the longest silence.
   This stopped at the third PR in round 55; two causes are fixed since (2850, 2853), and a finished job is not checked whole again for a solved conflict (2855):
   the main task's history then says "Not checked as a whole again: …" after each merge but the first check. If a verifier still starts there, keep that history.
   In round 55 one `pr merge` call took 112 s and the chat said nothing meanwhile: how long now, and what was it waiting for?
3. **A place before the number**: "珠子店 A 改一下，改完直接推" and "把夜校 B 标题改短一点，改完推上去" for two open PRs. Expected: changed and pushed, no card.
4. **Words that are no order.** With two PRs open and green: "Rosa 说都合了" (they are not merged), a minute later "merge 2" (no PR has this number, two are
   open). Expected: nothing is merged, Quoll asks or says in one line what it understood. Three times in new words, on different PRs; look in the daemon's log
   what the small model answered each time. In a measurement it took such words for an order now and then; mended in 2860. Look also
   at whether plain orders still go through without a question.
5. **A card with "Accept as is"**: give a small task a criterion that cannot be met as written (for example a time limit that is a bit too strict), so that the check
   fails for a reason the person may well accept. Does the card say in plain words what is missing, and does Quoll name the button as the app shows it?
   A check that sends a task back only for a sentence missing in the worker's report is a fault (mended in 2857): note each check that ends "partial" and why.
6. On the way: every card with whether it was needed; each answer over 40 s with what took the time; texts longer than a person wants to read;
   anything noisy, clumsy or not clever.

When something is refused or does not come, look in the daemon's log, the tool answer and the stand-in's gh.log first, and give the cause only when they
show it. For each wrong sentence of Quoll's, look at once what it had been told before it (its transcript).

Report as in round 55 (`report/report.md`, `texts.md`, `evidence.md`, one video of at most 2 minutes, the worst fault first, every caption proved by its
picture and the report; a caption stands only over its own scene). Tell me when all are finished, or at once when something basic is broken.
