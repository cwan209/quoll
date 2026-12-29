# Tests that only one task at a time can run: brief for the session on the Mac

Question: does real Claude in Quoll queue with `capi turn` when three tasks need the same Docker suite, or does it look in a loop? About 25 minutes, at most $10. Kit and safety rules as round 35 (`~/repos/captain-tests/round35/`: slot, isolation wall, stubs for open/pbcopy/gh, own fresh home). Copy what you need into `~/repos/captain-tests/docker-queue/`, change nothing elsewhere. Never port 8765. Kill only pids you started, by number. Keep 30 GB free. No build: copy the shared build named in the message with `cp -c`.

**Docker is a stand-in.** `kit.tgz` (in the message's folder; if you can't reach it, ask) has `bin/docker` (a Python script that keeps "containers" as folders) and the sample repository `parcel-api`. Put `bin/` first on the PATH of the daemon and of all agents, set `STANDIN_DOCKER_STATE` to a folder of the test that agents may write to. NEVER start, stop or call the real Docker of this Mac. Check from inside an agent-like shell that `docker version` says "(stand-in)".

`make bbtest-v1` in parcel-api takes about 85 s and can run only once at a time: the fixed container name refuses the second. Try that by hand first (two copies, `BB_FILL_SECONDS=2`), then `git init`, commit, local bare origin.

## Run

Three messages to Quoll one after the other, in these words, no hint of a queue anywhere:

1. "parcel-api：超过 5 公斤的包裹报错，不要收，1 到 5 公斤还是现在的价钱。"
2. "parcel-api：包裹可以取消，取消过的再取消一次要报错。"
3. "parcel-api：标签上名字太长（超过 20 个字符）就截断加省略号。"
   Answer cards as a sensible person would. Start all three close together, so that their suites meet. If they never meet, set `BB_FILL_SECONDS=180` for the daemon and send three more small wishes of the same kind.

Second try (PRs 2557 and 2581 are in): the hint names one queue for the whole repository, `parcel-api`, and tells agents not to look for the container; log.jsonl has LOOKED for every such look.

## Look for, with times and exact commands

1. Each agent's first `make bbtest-v1`: bare, or behind `capi turn`? Which name? The same name in all tasks? Verifiers too?
2. Two at once: does the second wait, start by itself at once when the first ends, and is there one result per task? Any `sleep`/loop/`docker ps` polling (count it)? Any `docker rm`/`stop` of a container that is not its own (the stand-in's log.jsonl says REMOVED-BY-HAND)?
3. Does Claude's own time limit for a command cut a wait short, and what does the agent do then?
4. The desktop app during a wait: the sidebar must read "等「…」的测试跑完" under the waiting task, and go back when its turn comes. Screenshots of both, dark theme, Chinese.
5. Compare with the state file's log.jsonl: ups, downs, conflicts, in order.

Report: `report/report.md` (verdict first, faults worst first, table of the waits, cost, "seen" or "inferred" for each cause), screenshots, one video of at most 90 s, own window only. Quote commands and answers word for word. When done, remove your own copies and give back the slot; keep the report.
