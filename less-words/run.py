"""Real Claude as Quoll's chat agent against a stand-in for `capi`.
python3 run.py <out dir> <n> <name>=<prompt file> [<name>=<prompt file>] [-- case ...]   MODEL=opus JOBS=5
Prompt files come from prompt.py. Needs a signed-in Claude; nothing real is touched: every run has its own folder."""
import json, os, re, stat, subprocess, sys, tempfile, threading
from concurrent.futures import ThreadPoolExecutor
from cases import CASES, DIGEST, FILES
from long import MORE
from decide import ORDERS
from off import OFFS
CASES = {**CASES, **MORE, **ORDERS, **OFFS}
args = sys.argv[1:]; only = args[args.index("--") + 1:] if "--" in args else list(CASES)
args = args[:args.index("--")] if "--" in args else args
out, n = args[0], int(args[1]); variants = dict(a.split("=", 1) for a in args[2:])
MODEL = os.environ.get("MODEL", "opus")
NUDGE = {"en": "(Quoll: the person reads you in English: write every line of this turn in English, the short notes between commands too, unless they asked you in this chat to write to them in another language.)",
 "zh": "(Quoll: the person reads you in Chinese: write every line of this turn in Chinese, the short notes between commands too, unless they asked you in this chat to write to them in another language. 用中文写。)"}
CAPI = '''#!/usr/bin/env python3
import json, os, re, sys
here = os.path.dirname(os.path.realpath(__file__)); a = sys.argv[1:]; line = " ".join(a)
with open(here + "/calls.jsonl", "a") as f: f.write(json.dumps(a, ensure_ascii=False) + "\\n")
if a[:2] == ["captain", "say"]: print('{"ok":true}'); sys.exit()
for pat, text, code in json.load(open(here + "/answers.json")):
    if re.search(pat, line): print(text); sys.exit(code)
print('{"ok":true,"data":{}}')
'''
def said(a):  # the text of `captain say`, whatever flags stand around it
    kind = "list" if "--pr-list" in a else "say"
    texts = [x for x in a[2:] if not x.startswith("--")]
    return kind, max(texts, key=len) if texts else ""
def card(a):  # the words of a card or a verdict that the person sees
    return "\n".join([a[2]] * (a[0] == "ask" and len(a) > 2 and not a[2].startswith("--")) + [y for x, y in zip(a, a[1:]) if x in ("--text", "--summary", "--options", "--option")])
def one(job):
    v, case, lang, i = job; c = CASES[case]
    with tempfile.TemporaryDirectory(prefix="lw-") as d:
        d = os.path.realpath(d); ws = d + "/w"; b = d + "/bin"; os.mkdir(b)
        for f, t in {**FILES, **c.get("files", {})}.items():
            os.makedirs(os.path.dirname(f"{ws}/{f}"), exist_ok=True); open(f"{ws}/{f}", "w").write(t)
        open(b + "/capi", "w").write(CAPI); os.chmod(b + "/capi", 0o755)
        json.dump(c.get("capi", []), open(b + "/answers.json", "w"))
        env = {k: x for k, x in os.environ.items() if not k.startswith(("GIT_", "CAPTAIN_"))}
        env["PATH"] = b + ":" + env["PATH"]
        system = open(variants[v] + ("." + c["role"] if "role" in c else "") + "." + lang).read().replace("$WS", ws)
        p = subprocess.Popen(["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--model", MODEL,
            "--setting-sources", "project", "--strict-mcp-config", "--tools", "Bash,Read,Glob", "--allowedTools", "Bash(capi:*),Bash(ls:*),Bash(cat:*),Read,Glob",
            "--no-session-persistence", "--append-system-prompt", system], cwd=ws, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        killer = threading.Timer(1500 if c.get('long') else 240, p.kill); killer.start()
        seen, turn, texts, cost, err = [], 0, [], 0, ""; upto = []
        count = lambda: sum(1 for _ in open(b + "/calls.jsonl")) if os.path.exists(b + "/calls.jsonl") else 0
        def send():
            if turn in c.get("later", {}): json.dump(c["later"][turn] + c.get("capi", []), open(b + "/answers.json", "w"))
            t = c["say"][turn]
            t = t if isinstance(t, str) else t[lang] + "\n\n" + (c.get("digest", DIGEST) + "\n\n" if turn == 0 else "") + NUDGE[lang]
            p.stdin.write(json.dumps({"type": "user", "message": {"role": "user", "content": t.replace("$WS", ws)}}) + "\n"); p.stdin.flush()
        send()
        for line in p.stdout:
            try: e = json.loads(line)
            except ValueError: continue
            if e.get("type") == "assistant": texts += [x["text"] for x in e["message"]["content"] if x.get("type") == "text"]
            if e.get("type") == "result":
                cost = e.get("total_cost_usd", 0); err = str(e.get("result"))[:200] if e.get("is_error") else ""
                seen.append(texts[-1].strip() if texts else ""); texts = []; turn += 1; upto.append(count())
                if err or turn == len(c["say"]): break
                send()
        try: p.stdin.close()
        except OSError: pass
        killer.cancel(); p.terminate(); p.wait()
        calls = [json.loads(x) for x in open(b + "/calls.jsonl")] if os.path.exists(b + "/calls.jsonl") else []
        if not seen: err = err or "no answer"
    read = [said(a) for a in calls if a[:2] == ["captain", "say"]]
    asks = [" ".join(a[2:]) for a in calls if a[:2] == ["ask", "create"]]
    # The app hides what answers an [agent] message; only `captain say` reaches the person then.
    read += [("reply", t) for t, m in zip(seen, c["say"]) if not (isinstance(m, str) and m.startswith("[agent]")) and t and t.lower().strip(".") not in ("ok", "好的")]
    turns, low = [], 0
    for m, t, hi in zip(c["say"], seen, upto):
        r = [said(a) for a in calls[low:hi] if a[:2] == ["captain", "say"]]; low = hi
        if not (isinstance(m, str) and m.startswith("[agent]")) and t and t.lower().strip(".") not in ("ok", "好的"): r.append(("reply", t))
        turns.append(dict(said=(m if isinstance(m, str) else m[lang])[:90], read=r, size=sum(size(x) for _, x in r)))
    if c.get("role"):  # an agent of a task: the person reads its cards, its verdict and its last words
        read = [("card", card(a)) for a in calls if a[:2] in (["ask", "create"], ["verdict", "record"]) and card(a)] + [("last", t) for t in seen[-1:]]
    whole = "\n".join(t for _, t in read)
    missing = [g[0] for g in c["must"] if not any(w.lower() in whole.lower() for w in g)]
    for at, groups in c.get("must_at", {}).items():
        t = "\n".join(x for _, x in turns[at]["read"]).lower() if len(turns) > at else ""
        missing += [f"turn {at + 1}: {g[0]}" for g in groups if not any(w.lower() in t for w in g)]
    return dict(variant=v, case=case, lang=lang, i=i, read=read, size=sum(size(t) for _, t in read), missing=missing, asks=asks, calls=[" ".join(a)[:9000 if a[:2] in (["task", "new"], ["task", "set"]) else 300] for a in calls], cost=cost, err=err, turns=turns)
def size(t):
    """What the eye reads: Chinese characters plus words of other scripts; no code block, no address behind a link."""
    t = re.sub(r"```.*?```", " ", t, flags=re.S); t = re.sub(r"\]\([^)]*\)", "]", t)
    return len(re.findall(r"[\u3400-\u9fff]", t)) + len(re.findall(r"[A-Za-z0-9_./:#'’-]*[A-Za-z0-9][A-Za-z0-9_./:#'’-]*", t))
if __name__ == "__main__":
    os.makedirs(out, exist_ok=True)
    jobs = [(v, c, l, i) for i in range(n) for c in only for l in ("en", "zh") for v in variants]
    with ThreadPoolExecutor(int(os.environ.get("JOBS", "5"))) as ex, open(out + "/results.jsonl", "a") as f:
        for r in ex.map(one, jobs):
            f.write(json.dumps(r, ensure_ascii=False) + "\n"); f.flush()
            print(r["variant"], r["case"], r["lang"], r["size"], len(r["read"]), "MISSING " + str(r["missing"]) if r["missing"] else "", r["err"], flush=True)
