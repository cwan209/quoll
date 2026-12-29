"""python3 report.py <results.jsonl> [texts.md]: medians per case and variant, and every text side by side."""
import collections, json, statistics as st, sys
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
print("cost", round(sum(r["cost"] for r in rows), 2))
if len(sys.argv) > 2:
    with open(sys.argv[2], "w") as f:
        for (c, l, v), x in sorted(g.items()):
            f.write(f"\n## {c} {l} {v}\n")
            for r in x: f.write(f"\n--- {r['size']}{' MISSING ' + str(r['missing']) if r['missing'] else ''}{' ASK ' + str(r['asks']) if r['asks'] else ''}\n" + "\n".join(f"[{k}] {t}" for k, t in r["read"]) + "\n")
