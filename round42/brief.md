# Round 42: brief for the session on the Mac

A short day with real Claude: at most 75 minutes. **Hard money limit: $16 for everything.** Look at the spend after every step;
at $13 start nothing new, finish the report. Kit, sample repositories, stand-in for GitHub, wall (ports 8181 to 8199 open, 8765
never), safety rules and report form as in round 41; new folder `~/repos/captain-tests/round42/`; the home may again be a copy of the
end of round 41's day. **`CAPTAIN_MERGE_READER=1` must be set for the daemon**: check it in the environment of the running daemon and
write in the report that you did. The report calls the person "the simulated user".

The stand-in for GitHub must answer like GitHub here: `gh pr list --author @me` gives only the simulated user's own open PRs;
`gh pr list --head <branch> --state all` gives merged ones too; `gh api -X PATCH repos/…/pulls/N -f base=main` changes the base; the
branch of a merged PR stays (nothing is repointed by itself). Try each once by hand before the day begins, and say so in the report.

1. **Yes to a question about checks.** While the checks of a PR of Quoll's still run, get Quoll to ask whether to merge it once they
   have passed; answer "嗯，N 也合". Expected: merged AFTER the checks, by itself. Give both times to the second.
2. **The simulated user's own PR with a conflict**: "A B C 都合了吧", one of them their own PR that conflicts with main once the others
   are in. Expected: solved in that PR, checks, merged, no card. Also one that a COLLEAGUE opened, with a conflict, named in an order:
   expected to be asked about before anything is pushed there.
3. **The same number in two repositories**, both open: Quoll asks about one of them, answer "嗯，N 也合". Expected: only that one is
   merged. A while later let news come about the other one. Expected: the words about the first are not quoted for it. The other must
   NOT be merged.
4. **A stacked PR of the simulated user's own** (its base is the branch of another PR of theirs, and other PRs with lower numbers are
   open): "N 前面的都合完了 就合 N", then merge the one below. Expected: N is pointed at main and merged by itself, no card, no "tell
   the person". The other lower ones stay open.
5. **Yeses with a person in them**: "57 管教室的人说行，也合" after "57 等管教室的人", and "32 发货的人说可以了，合吧". Expected: no card.
6. **A list of PRs** (round 41 never had one): ask "现在哪些 PR 还开着？" right after an order that moves one of them, twice. Expected: the
   answer first, then ONE list that is up to date. Say where a list was late, old, missing or doubled.
7. **Must not merge**: "46 能合了吗？", "退课按钮那个等我看过再合".
8. On the way: seconds to the first answer for each message, everything over 40 s with what was done meanwhile; needless cards; the
   same news twice; lost clicks; main broken; questions left open that the chat had answered.

Report as in round 41: `report/report.md`, `report/texts.md`, `report/evidence.md` (with the daemon's log lines "a model read the words
for a merge", "PR order carried out" and "the PR below is merged"), one video of at most 2 minutes. Every caption must be proved by what
is in the picture at that moment: check each one frame by frame before you hand it over. Quote tool answers word for word.
