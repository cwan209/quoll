# Round 58: brief for the session on the Mac

A day with real Claude the way its user works at a company: several things at once, small follow-ups to work that is already done, PRs that wait for others. At most 60 minutes.
**Hard money limit: $16 for everything**; at $13 start nothing new. Kit, stand-in for GitHub, wall (ports 8181 to 8299 open, 8765 never), safety rules, release `capi` and report form
as in round 57 (no trial flag this time); new folder `~/repos/captain-tests/round58/`. The report calls the person "the simulated user". Fewer than 30 GB free: do not start, stop when
it falls below. MySQL before the daemon; rows copied into the database carry times in the past.

Build: main d02848a1f or newer. **Start from a copy of the end of round 56's day** (it still has old finished tasks whose PRs conflict).

1. **Follow-ups to finished work** (2861, 2870, 2878, 2879; the person's own wish of today). Each in everyday words, without naming a task:
   - "walk me through the PR of <finished task>" or the like: does it go under that task, with no leader, no new check, no cost beside the look?
   - "this page of <finished task> also needs …" (a small change): under the same task, its PR gets the commit, and it is checked once.
   - a follow-up to one step of a finished job that had several PRs: does it land at the step that opened that PR?
   - the counter case: something new that only sounds related. It must become its own task. Does Quoll's refusal of a new task cost the person time or a word?
   - "that PR I pushed myself belongs to <task>" for a PR that is there already.
2. **Conflicts after merges** (2874). Order three or four PRs at once, of which one touches a file that finished tasks' open PRs touch. Expected: their conflicts are solved by the
   tasks' own agents, 45 s after the last merge, and the chat agent makes no task of its own for it. How many agents start, what do they cost, does anybody call the person?
   Then a second batch of merges in the same files five minutes later: is the same work paid for twice?
3. **The list of PRs** (2873): it no longer ends in the numbers the person put off, and does not push an open question of Quoll's out of view. Then ask "哪些是我说先别合的？": are they
   all there?
4. **"Just these two"** (2871): let Quoll ask which of several PRs, name the count, and answer "就这两个" or in your own words. No card.
5. **Asking others for a review** (2868): "把 <PR> 发给 Nils 看" for one PR. What is written to Nils, does the person see the text first or is it what they said, and is it sent once?
6. **A careful check** (2877): one small task on data that can be lost. Its longest command, and whether it finds what matters. Look for a card for github.com (2875): none may come.
7. **Interrupted**: change your mind half way through one of the tasks; leave the chat for ten minutes with two things running, then come back with "怎么样了". Is the answer short
   and does it say first what the person has to do?

On the way: each card with whether it was needed; each answer over 40 s with what took the time; each text longer than a person wants to read; anything noisy, clumsy or not clever.

When something is refused or does not come, look in the daemon's log, the tool answer and the stand-in's gh.log first, and give the cause only when they show it. For each wrong
sentence of Quoll's, look at once what it had been told before it. Where Quoll's agents do something odd, look whether Quoll's own instructions asked for it before you
write that nobody did (round 56, the five downloads).

Report as in round 57 (`report/report.md`, `texts.md`, `evidence.md`, one video of at most 2 minutes, the worst fault first, every caption proved by its picture and the
report). Tell me when all are finished, or at once when something basic is broken.
