# Round 38: brief for the session on the Mac

A working day with real Claude (at most 2 hours and $20). Same kit, sample repositories, stand-in for GitHub, isolation
wall, safety rules and report form as round 37 (`~/repos/captain-tests/round37/`); new folder
`~/repos/captain-tests/round38/`, fresh home, `CAPTAIN_MERGE_READER=1`. Never port 8765. Stop only programs you started, by
process id. Keep 30 GB of disk free. Names are invented. Copy the shared build named in the message with `cp -c`, change
nothing in its folder. The report calls the person "the simulated user".

1. **The four things round 37 found.** Same situations and exactly the same words, each twice, the second time worded your way:
   - "#50 进，over 首字母大写一下" (a small change in the simulated user's own open PR): the change goes into the PR with
     no push card. Find in the daemon's log what the small model said ("a model read whether they want this change in the PR").
     Once more with a change they did NOT ask for in that PR: that one must still ask.
   - "发货的人说 22 可以，合吧" after a hold said without a number: merged, no card.
   - A merge promised for "when the checks pass": seconds from the check's end on the stand-in to the merge
     (round 37: about 3 minutes; expected: about 1 minute or less when the push was under 5 minutes ago).
   - Lists of PRs: count those sent without being asked (round 37: 9 in 28 minutes) and quote each. Expected: only when one
     can newly be merged or no longer can; the waiting ones share one last line.
2. **The rest of the day.** The ten or so lines of round 35's part B that round 37 did not reach, from
   "会计回我了，要一行一个商品" on, in exactly those words and that order.
3. **"现在都到哪了" while a check has just failed**: the failure is named, with who is at it. Twice, at different times.
4. On the way: a needless card; the same news twice; a part that waits for no reason; a click that was lost; main broken.

Report as in round 37: `report/report.md` (verdict, faults worst first with times and exact words, "seen" or "inferred" for
each cause, cards needed and not needed, cost, weekly usage before and after), `report/texts.md` (all the user read, word for
word), one video of at most 3 minutes, own window only, home path covered. Check each caption against its picture, and show
each proof for at least 3 seconds. Afterwards delete the program copies, test homes and temporary files of your own rounds 35 to
37 (keep reports and videos) and say how much disk is free.
