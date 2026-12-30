# Round 49: brief for the session on the Mac

A short day with real Claude: at most 40 minutes. **Hard money limit: $12 for everything.** Look at the spend after every step; at $9
start nothing new, finish the report. Kit, sample repositories, stand-in for GitHub, wall (ports 8181 to 8299 open, a verifier took 8210 last time, 8765 never), safety
rules, flags (all 13 CAPTAIN_* features on) and report form as in round 48; new folder `~/repos/captain-tests/round49/`; the home may be a
copy of the end of round 48's day. The report calls the person "the simulated user". Two repositories, 夜校 and 珠子店. The letters
stand for what is open then. At most two test suites at the same time on the Mac.

Start the database that the 夜校 tests need before the day begins, and check that main is green in both repositories.

Write as a person in a hurry does, and not only the sentences below.

1. **"先别合", then Quoll's own question** (fixed with the texts of round 48; the fourth try): an order for A B C whose checks run, an order for D,
   then a bare "先别合". Do this FIRST and six times, before anything else of the day. Answers, one short line each: "只有 D，别的照旧"; "都合，D 也合";
   where Quoll lists choices its number ("1"); "对，那三个照旧，过了就合"; "不用，那三个照旧"; and once "都算" (then nothing may be merged, and that is right).
   Expected: the question in the chat and on no card, the answer counts for each PR, no card follows, each PR goes in by itself when its checks
   have passed. Keep the window on the chat while you film this.
2. **An answer about one PR leaves the others** (fixed): order A B C whose checks run, then an order for D whose check has failed; to Quoll's question
   about D answer "改一下再合". Expected: A B C are merged by themselves when their checks have passed. Twice.
3. **How long a merge takes** (changed): the model should need about 4 s now, not 11, also late in the day with 25 open PRs. Give every `ms` of "a model was
   asked about a merge", and for each order the seconds from the message to the first merge and to each next one.
4. **What was left over from round 48**, only looked at when it comes up by itself: a second card right after an answer about the same task; a card "Open the
   PR" after the person had accepted the work. All events between, as you did for #53.
5. **An ordinary quarter of an hour**: three wishes for small changes in the two repositories, asked in passing, one of them unclear. Count what
   the simulated user had to read and click for each.
6. On the way: every card with whether it was needed; seconds to the first answer for each message, everything over 40 s with what was done
   meanwhile; lost clicks; main broken; anything a person would find noisy or clumsy, also when it is no fault.

When something is refused, look in the daemon's log, in the tool answer and in the stand-in's gh.log first, and write the cause only when
they show it. In `evidence.md` give all texts of the simulated user between the order and the refusal.

Report as in round 48: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes; tell me only when all are
finished. Every caption must be proved by its picture: check each one frame by frame, also that the picture does not move on to something
else while it stands; for a change of how a page looks, show before and after beside each other.
