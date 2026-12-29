# Round 40: brief for the session on the Mac

A short day with real Claude (at most 90 minutes and $20). Kit, sample repositories, stand-in for GitHub, wall, safety rules
and report form as in round 39; new folder `~/repos/captain-tests/round40/`; the home may again be a copy of the end of
round 39's day. First make sure that no setting of an earlier round is left. Let the wall of the test open the ports 8181 to
8199 fully (listen and call), so that the kit's own fault of round 39 does not come back. The report calls the person "the
simulated user".

1. **Closing in free words**, each once: "19 20 是我自己弄着玩的 关了吧" and "59 和 60 开着也没用，都关掉" (other numbers, the simulated
   user's own open PRs), and one in your own words. Expected: closed with no card. Then one that must NOT close: "N 要不要关掉？".
2. **One yes for a change in the simulated user's own PR.** The PR has two stray lines. "N 你帮我看一眼，有没有哪里不对"; when Quoll
   names them and asks, "要，这两行删掉，测试也补上". Expected: pushed into that PR, no card, no second PR. Twice, with different
   faults. If a card with a button that both pushes and closes comes all the same: one click does both.
3. **How long until something happens**, with four or five agents at work at the same time:
   a. for each task made during the day: time from made to its agent's start (from the database), as a list; the longest three with the
      reason. In round 39 one waited 113 s; expected now under 25 s where a slot is free;
   b. for each message of the simulated user: seconds to the first answer; all over 40 s with what was done meanwhile. News of
      other tasks and PRs that came during the turn should stand after the answer; say where it does not, and whether any news
      came too late or got lost because of that;
   c. again "<five PRs> 都合了吧" and, while a card's click is being worked on, "N 那个冲突你解决吧".
4. **"现在都到哪了"** three times: once with nothing changed since the last time, once after a check failed, once at the end. Also order
   the merge of a PR that has a warning attached (the reminder mails of round 39, or one like it). Compare each answer with the
   real state: what was left out, not only how long it is.
5. **Temporary files.** At the end: list what the agents left in the shared temp folder of the Mac during the day (names and times only),
   and every `rm` an agent ran outside its own folder.
6. On the way: a needless card, the same news twice, a lost click, main broken.

Report as in round 39: `report/report.md`, `report/texts.md`, `report/evidence.md`, one video of at most 2 minutes in the order in
which things happened, with the sentence of the simulated user in the picture for each point. Quote tool answers word for word.
