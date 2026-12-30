# Round 54: brief for the session on the Mac

A day with real Claude: at most 60 minutes. **Hard money limit: $16 for everything.** Look at the spend after every step; at $12
start nothing new, finish the report. Kit, sample repositories, stand-in for GitHub, wall (ports 8181 to 8299 open, 8765 never), safety
rules, flags (all 13 CAPTAIN_* features on), `capi` (release build) and report form as in round 53; new folder
`~/repos/captain-tests/round54/`; the home may be a copy of the end of round 53's day. The report calls the person "the simulated user".

**Before all else:** fewer than 30 GB free on the Mac: do not start, tell me. Start the database that the 夜校 tests need, check that main is
green in both repositories. Agents may pick only ports the wall opens: say so in the sample repositories' own notes if they do not yet.

The last nine rounds were mostly orders to merge. This one is about **the other half of the day: a piece of work with a plan, changed
half way, with small things in between, and a person who goes away and comes back.** The simulated user writes as somebody busy: two
subjects in one message, half sentences, no `#`, now and then a wrong word. Take at least 5 minutes away twice.

1. **A piece of work with a plan** in 夜校, about 3 parts of work, two of which can run side by side (invent it: real for such a school, not
   done in an earlier round). Say it in two sentences, with one thing left open that matters. Does Quoll ask what matters and only that?
   Read the plan as the person would, on the plan page. Count what they have to read and click before work starts.
2. **They change their mind half way**, in the chat, while one part is done and another runs: a rule that touches both. Expected: Quoll
   changes the plan, the criteria and the running agent in one go, says in one or two lines what is thrown away, and nothing is built or
   checked by the old rule afterwards. Follow it through to the verdict.
3. **Two small things in between**, in the same message as something else. Expected: they start at once and do not wait for the big work.
4. **Away for 5 minutes, then "现在到哪了"**, and once "我刚才说到哪了". Expected: one short answer with what waits for them first; no old news,
   nothing they decided asked again. Judge it as the person: can they go on after reading it for 10 seconds?
5. **Fixed after round 53**, on the way, once each: "X 检查没过吧，改一下，改好先给我看" (nothing on the PR before their yes; the card shows the
   words); then "X 可以，推吧，绿了合" (no second card, neither from the worker nor from the verifier); "Y 改一下，改完直接推，别再问我" (no card); a wrong
   number with the name of the one shop while PRs wait in the other (they go on).
6. **`capi run start`**: its time at each start (it took 7 to 9 s; the picking of the lessons now begins when the task is made).
7. On the way: every card with whether it was needed; each answer over 40 s with what took the time; every text of Quoll that is longer than
   a person wants to read, with what could go; anything noisy, clumsy or not clever, also when it is no fault.

When something is refused or does not come, look in the daemon's log, in the tool answer and in the stand-in's gh.log first, and write the cause only
when they show it. In `evidence.md` give all texts of the simulated user between the order and the refusal.

Report as in round 53: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes; tell me only when all are
finished. **The worst fault comes first in the video**, and a scene that goes back in time says so ("之前，00:21"). Every caption must be proved
by its picture and by the report (round 53 said "没有再退回去" of a task that did go back): check each one against both. Times of the stand-in
are called "GitHub 替身". Where time is cut out, a caption says how much; a text one should read stays at least 5 s.
