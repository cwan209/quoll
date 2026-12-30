# Round 48: brief for the session on the Mac

A short day with real Claude: at most 40 minutes. **Hard money limit: $12 for everything.** Look at the spend after every step; at $9
start nothing new, finish the report. Kit, sample repositories, stand-in for GitHub, wall (ports 8181 to 8199 open, 8765 never), safety
rules, flags (all 13 CAPTAIN_* features on) and report form as in round 47; new folder `~/repos/captain-tests/round48/`; the home may be a
copy of the end of round 47's day. The report calls the person "the simulated user". Two repositories, 夜校 and 珠子店. The letters
stand for what is open then. At most two test suites at the same time on the Mac.

Start the database that the 夜校 tests need before the day begins, and check that main is green in both repositories.

Write as a person in a hurry does, and not only the sentences below.

1. **"先别合", then Quoll's own question** (fixed once more, the third time): an order for A B C whose checks run, an order for D, then a bare
   "先别合". Five times. Answer what Quoll really asks, in one short line: "不用，那三个照旧，过了就合"; "对，那三个照旧，过了就合"; "只有 D，别的照旧"; "嗯，继续".
   Expected: the question comes in the chat and on no card, the answer counts, no card follows.
2. **One click for two or three conflicts** (fixed): colleague's PRs that change the same line, "A B C 都合了吧", click the yes on the card.
   Expected: each is solved, pushed and merged under that one click. Twice, once with the second solved on top of the first and nothing
   else in the way: this was never seen clean. Note every refused `push-to-pr`.
3. **"改一下再合"** (fixed): "A B C 都合了吧" with A red, in both repositories; answer Quoll's question with "改一下再合". Expected: Quoll mends A, pushes
   it to the PR and merges it once its checks pass, with no card. Once with "合吧" instead.
4. **How long a merge takes** (changed): the daemon's log now has "a model was asked about a merge" with `ms`. Give every one, and for each
   order the seconds from the message to the first merge and to the last one. Leave about 20 PRs open all day, as in round 47.
5. **An ordinary quarter of an hour**: three wishes for small changes in the two repositories, asked in passing, one of them unclear. Count what
   the simulated user had to read and click for each.
6. On the way: every card with whether it was needed; seconds to the first answer for each message, everything over 40 s with what was done
   meanwhile; lost clicks; main broken; anything a person would find noisy or clumsy, also when it is no fault.

When something is refused, look in the daemon's log, in the tool answer and in the stand-in's gh.log first, and write the cause only when
they show it. In `evidence.md` give all texts of the simulated user between the order and the refusal.

Report as in round 47: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes; tell me only when all are
finished. Every caption must be proved by its picture: check each one frame by frame, also that the picture does not move on to something
else while it stands; for a change of how a page looks, show before and after beside each other.
