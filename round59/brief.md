# Round 59: brief for the session on the Mac

A day on which the person is mostly away. They give work in the morning, sit in meetings, look in three times for two minutes, and want to know at once what needs them. At most 70 minutes.
**Hard money limit: $16 for everything**; at $13 start nothing new. Kit, stand-in for GitHub, wall (ports 8181 to 8299 open, 8765 never), safety rules, release `capi` and report form
as in round 58; new folder `~/repos/captain-tests/round59/`. The report calls the person "the simulated user". Fewer than 30 GB free: do not start, stop when
it falls below. MySQL before the daemon; rows copied into the database carry times in the past.

Build: the main that the thread names. **Start from a copy of the end of round 58's day, and first make its opening clean**: no job of the old day cut off half way, no task marked finished by
hand (in round 58 that alone started three agents). Check it: ten minutes with nobody writing cost nothing.

1. **The morning, in two messages.** One piece of work with a page and two parts that needs a plan, and one small fix that needs none, in everyday words. Approve the plan after reading it once,
   with one comment. Then write nothing for 20 minutes.
   Measure: how often is the person called in that time, for what, and could Quoll have decided it alone?
2. **Back for two minutes.** Read only what the window shows, as a person would: the last message, the list at the left, the cards. Can they say in 30 seconds what is done, what waits for them,
   what goes on by itself? Then "怎么样了": is the answer short, and does it say first what they have to do? Answer what waits, in the chat, in few words, and go again for 15 minutes.
   Do the same a third time.
3. **Answers in the chat to Quoll's own questions** (fix of round 58). "跟 Nils 说一声这个可以看了" for a PR, then answer its question in your own words, not the ones of round 58. No card may follow.
   Another time ask for a word of the text to be changed: the changed text must be shown, or be exactly what was said, before it goes out.
4. **Two PRs that change the same thing**: let Quoll ask which one stays, on a card or in the chat, and pick. The other one is closed without a second question, and its work stops.
5. **A finished job, looked at later** (2889, 2890): a job whose check has passed, its PRs merged afterwards, then "带我过一遍" in your own words. How long until something can be read? No new check
   of the job may start.
6. **The list of PRs** (words only, so look whether it follows): each time it is renewed, does its first line say which PR is new?
7. **Browsers**: two jobs with a page that are checked at the same time (2891). A check waits for its turn; none may report that a point could not be looked at for want of a browser.
8. **Two orders to merge** in between (2888, 2892): "夜校 <number> 合了" and "Rosa 说可以了，合吧" for a PR that waits for Rosa. Both at once, no card.

On the way: each card with whether it was needed; each answer over 40 s with what took the time; each text longer than a person wants to read; anything noisy, clumsy or not clever.
Count for the whole day: how often the person was called, how often they had to write, how many words they had to read to know where things stand.

When something is refused or does not come, look in the daemon's log, the tool answer and the stand-in's gh.log first, and give the cause only when they show it. For each wrong
sentence of Quoll's, look at once what it had been told before it. Where Quoll's agents do something odd, look whether Quoll's own instructions asked for it before you
write that nobody did.

Report as in round 58 (`report/report.md`, `texts.md`, `evidence.md`, one video of at most 2 minutes, the worst fault first, every caption proved by its picture and the
report). Tell me when all are finished, or at once when something basic is broken.
