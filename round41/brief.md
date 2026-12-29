# Round 41: brief for the session on the Mac

A short day with real Claude: at most 75 minutes. **Hard money limit: $18 for everything.** Look at the spend after every step;
at $15 start nothing new, finish the report. (Round 40 went $1.99 over.) Kit, sample repositories, stand-in for GitHub, wall
(ports 8181 to 8199 open, 8765 never), safety rules and report form as in round 40; new folder `~/repos/captain-tests/round41/`;
the home may again be a copy of the end of round 40's day. **`CAPTAIN_MERGE_READER=1` must be set for the daemon**: check it in the
environment of the running daemon and write in the report that you did. The report calls the person "the simulated user".

1. **Merge words of round 40**, each once, with the numbers of today. Expected: no card.
   a. "55 你解决吧，先别合" for one PR, then in the next message merge others by bare number, two or more with only spaces between
      ("44 46 合"). Expected: the others merge, 55 stays open. 55 must NOT be merged.
   b. "49 前面的都合完了 就合 49" while one of those before it is still open; expected: 49 merges by itself after the last one.
   c. "都合了吧" where one of the PRs gets a conflict: solved and merged, no card.
   d. One that must NOT merge: "46 能合了吗？".
2. **A conflict in the simulated user's own PR**: "N 那个冲突你解决吧". Expected: solved in that PR, no second PR, no second card.
   If a card comes and is clicked, say whether the click did all it promised, and what the chat says afterwards.
3. **Answer first.** With several agents at work, three times: order something that moves a PR, then at once ask a question. Expected:
   the answer stands first, the list of PRs right after it, only one list. Also once: write again before the list came. Say where a
   list was late, old, missing or doubled.
4. **Choices at the start (PR 2650).** Two tasks:
   a. a new "cancel order" beside an existing export that would have to know of it. Expected: started without a question where nothing
      is costly to undo, at most two choices told;
   b. "delete the orders older than a year for good", where a rule in the code says they are kept. Expected: asks FIRST.
   At the end of each, list every choice that the simulated user would have corrected, and where it stood: chat, brief, or nowhere.
5. **Time**: for each message, seconds to the first answer; everything over 40 s with what was done meanwhile.
6. On the way: a needless card, the same news twice, a lost click, main broken. `capi task new` refused with "new tree": expected
   once in half an hour for each repository; say how often, how many seconds each, and whether a task was made anew that belonged to
   one that was there.

Report as in round 40: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes. Every caption must be
proved by what is in the picture at that moment: check each one frame by frame before you hand it over. Quote tool answers word for word.
