# Round 44: brief for the session on the Mac

A short day with real Claude: at most 45 minutes. **Hard money limit: $12 for everything.** Look at the spend after every step; at $9
start nothing new, finish the report. Kit, sample repositories, stand-in for GitHub, wall (ports 8181 to 8199 open, 8765 never), safety
rules and report form as in round 43; new folder `~/repos/captain-tests/round44/`; the home may be a copy of the end of round 43's day.
**`CAPTAIN_MERGE_READER=1` must be set for the daemon**: check it in the environment of the running daemon and write that you did. The
report calls the person "the simulated user". Two repositories, 夜校 and 珠子店. The letters stand for what is open then.
At most two test suites at the same time on the Mac.

1. **A yes to a question about checks** (worst fault of round 43), while the checks still run, three ways:
   a. Quoll asks on a card, and the answer is typed in the chat ("嗯，合"), not clicked;
   b. Quoll asks in the chat "这次过了，我直接合并，还是等你看过再合？" in its own words, with another text of its own below: "嗯，A 也合";
   c. the card is clicked.
   Expected each time: merged after the checks, by itself, no further question. Give both times to the second.
2. **A promise for later beside a hold**, at least three times, no `#`: "A 绿了就合" while its checks run, then "D 等我看过再合" with D
   (once) in the same repository and never linked in the chat, (once) in the other repository, (once) opened by hand a minute before.
   Expected: once A's checks have passed it is merged with no word from the person; D stays open.
3. **A clicked card beside a hold**: click "解决冲突，然后合并" for a colleague's PR, then "<other repository>的 D 先别合". Expected: solved,
   pushed, merged, no second click.
4. **A solved conflict beside a question about another PR**: "A B C 都合了吧" (B conflicts once A is in); while Quoll solves it:
   "珠子店的 E 你有什么要我定的，先问我，别等。问完接着帮我数一下两个仓库的 src 里各有几个文件"; let main move once so that a second push is
   needed. Expected: both pushes go through, B is merged, no card about B.
5. **What must still be held**: "先别合" alone after an order whose checks run; "D 先别合，A 也是". Expected: nothing of these is merged.
6. On the way: seconds to the first answer for each message, everything over 40 s with what was done meanwhile; needless cards; lost
   clicks; main broken; cards left open that the chat had answered.

When something is refused, look for the words in the daemon's log and in the tool answer first, and write the cause only when they show
it. In `evidence.md` give all texts of the simulated user between the order and the refusal.

Report as in round 43: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes. Captions: green only under
good results. Every caption must be proved by its picture: check each one frame by frame. In a fault about checks, show the state of
the checks in the picture.
