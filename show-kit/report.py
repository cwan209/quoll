"""python3 report.py <results.jsonl> [texts.md]: medians per case and variant, and every text side by side."""
import collections, json, re, statistics as st, sys
INNER = r"\bruns?\b(?! `|ning)|taken over|take-?over|verdict|criteri|\bc[1-5]\b|evidence|\btree\b|worktree|\bphase\b|queued|\bslots?\b|\bdispatch|parked|\binbox\b|\bidle\b|verifier|scheduler|keepAlive|\bpool\b|idempoten|trigram|btree|superuser|classifier|sandbox|dangerously|接管|排队|槽位|调度|证据|工作树|任务树|阶段|验收标准|第 ?\d ?条标准|连接池|幂等|沙箱|三元|超级用户|梳理|落地|闭环|兜底|收口|口径"
def inner(t):  # words from inside Quoll or a library, outside code, links and quoted commands
    t = re.sub(r"```.*?```|`[^`]*`", " ", t, flags=re.S); t = re.sub(r"\]\([^)]*\)", "]", t)
    return re.findall(INNER, t, re.I)
rows = [json.loads(l) for l in open(sys.argv[1])]; bad = [r for r in rows if r["err"]]; rows = [r for r in rows if not r["err"]]
g = collections.defaultdict(list)
for r in rows: g[r["case"], r["lang"], r["variant"]].append(r)
vs = list(dict.fromkeys(r["variant"] for r in rows)); print("errors", len(bad), [b["err"][:80] for b in bad[:3]])
print("| case | lang | " + " | ".join(f"{v}: size, messages, missing" for v in vs) + " |\n|---|---|" + "---|" * len(vs))
for c, l in dict.fromkeys((r["case"], r["lang"]) for r in rows):
    print(f"| {c} | {l} | " + " | ".join(f"{st.median([x['size'] for x in g[c,l,v]]):.0f}, {st.mean([len(x['read']) for x in g[c,l,v]]):.1f}, {sum(bool(x['missing']) for x in g[c,l,v])}/{len(g[c,l,v])}" if g[c,l,v] else "-" for v in vs) + " |")
for v in vs:
    for l in ("en", "zh"):
        x = [r for r in rows if r["variant"] == v and r["lang"] == l]
        if x: print(v, l, "size per run", round(st.mean(r["size"] for r in x), 1), "messages", round(st.mean(len(r["read"]) for r in x), 2), "missing", sum(bool(r["missing"]) for r in x), "of", len(x))
        if x:
            w = collections.Counter(i.lower() for r in x for _, t in r["read"] for i in inner(t))
            print("  inner words per run", round(sum(w.values()) / len(x), 2), w.most_common(12))
        d = [r for r in x if len(r["turns"]) > 5]
        if d:
            k = len(d[0]["turns"]); print("  a day, words read:", [r["size"] for r in d], "messages:", [sum(len(t["read"]) for t in r["turns"]) for r in d])
            for j in range(k): print(f"    {j + 1:2} {d[0]['turns'][j]['said'][:60]!r}", [(len(r["turns"][j]["read"]), r["turns"][j]["size"]) for r in d if len(r["turns"]) > j])
print("cost", round(sum(r["cost"] for r in rows), 2))
if len(sys.argv) > 2:
    with open(sys.argv[2], "w") as f:
        for (c, l, v), x in sorted(g.items()):
            f.write(f"\n## {c} {l} {v}\n")
            for r in x: f.write(f"\n--- {r['size']}{' MISSING ' + str(r['missing']) if r['missing'] else ''}{' ASK ' + str(r['asks']) if r['asks'] else ''}\n" + "\n".join(f"[{k}] {t}" for k, t in r["read"]) + "\n")
