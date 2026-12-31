#!/usr/bin/env python3
"""Has the small model read each chat of cases.json. usage: ask.py <claude> <out.jsonl> <usd limit> [ids.txt]
Goes on where it stopped: ids that are in <out.jsonl> with an answer are left out."""
import json, os, subprocess, sys, threading, time
from concurrent.futures import ThreadPoolExecutor
claude, out, limit = sys.argv[1], sys.argv[2], float(sys.argv[3])
here = os.path.dirname(os.path.abspath(__file__))
RULES = open(here + "/rules.md").read()
cases = json.load(open(here + "/cases.json"))
if len(sys.argv) > 4:
    ids = set(open(sys.argv[4]).read().split()); cases = [c for c in cases if c["id"] in ids]
done, spent, lock = set(), 0.0, threading.Lock()
if os.path.exists(out):
    for l in open(out):
        x = json.loads(l); spent += x["cost"]
        if x["prs"] is not None: done.add(x["id"])
SYSTEM = "You check whether a person ordered a merge. You answer with JSON only."
def run(c):
    global spent
    if spent >= limit: return
    t = time.time(); prs, cost, raw = None, 0, ""
    try:
        p = subprocess.run([claude, "-p", "--model", "sonnet", "--tools", "", "--system-prompt", SYSTEM, "--setting-sources", "project,local", "--strict-mcp-config", "--no-session-persistence", "--max-budget-usd", "0.1", "--output-format", "json"], input=RULES + c["tail"], capture_output=True, text=True, timeout=120)
        d = json.loads(p.stdout); cost = d.get("total_cost_usd") or 0; raw = d.get("result") or ""
        prs = json.loads(raw[raw.find("{"):raw.rfind("}") + 1])["prs"]
    except Exception as e: raw = f"{e}: {raw[:300]}"
    with lock:
        spent += cost
        with open(out, "a") as f: f.write(json.dumps(dict(id=c["id"], prs=prs, cost=cost, s=round(time.time() - t, 1), raw=None if prs is not None else raw), ensure_ascii=False) + "\n")
todo = [c for c in cases if c["id"] not in done]
print("to do", len(todo), "of", len(cases), flush=True)
with ThreadPoolExecutor(int(os.environ.get("WORKERS", "6"))) as ex: list(ex.map(run, todo))
R = [json.loads(l) for l in open(out)]; s = sorted(x["s"] for x in R)
print("answers", sum(x["prs"] is not None for x in R), "failed", sum(x["prs"] is None for x in R), "cost %.2f" % spent, "median s", s[len(s)//2], "p90 s", s[len(s)*9//10])
