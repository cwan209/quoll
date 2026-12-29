#!/usr/bin/env python3
"""usage: wish_eval.py <claude> <read_wish.md> <out.jsonl> [times]   Prints what it got wrong; "yes" for a "no" is the bad way."""
import json, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
claude, rules, out = sys.argv[1:4]
times = int(sys.argv[4]) if len(sys.argv) > 4 else 3
RULES = open(rules).read()
SYSTEM = "You check whether a person wanted a change in a pull request. You answer with JSON only."
PR = "#50 Show who owes on the course page"
OVER = "Capitalise “over” in #50: write “Over” on the course page"
SHORT = "Shorten the sentence on the course page in #50"
NAME = "Rename the column in #50 from Sum to Total"
STOCK = "Stock page: capitalise the heading, as in #50"
def c(want, change, *said, title=PR): return dict(want=want, change=change, said=list(said), title=title)
C = [c("yes", OVER, w) for w in [
  "#50 进，over 首字母大写一下", "#50 可以了，over 大写", "50 进，over 首字母大写", "1 #49 进\n2 #50 进，over 首字母大写一下\n3 #48 先放着",
  "#50 ok, Over with a capital O", "#50 能进，over → Over", "ship #50 but Over not over", "#50 over 这个词开头大写，然后合", "#50 里 over 应该是 Over",
  "#50 好了就合，over 首字母大写一下哈", "#50 lgtm, capital O in over pls", "#50 进吧 另外 over 首字母大写"]]
C += [c("yes", SHORT, w) for w in ["#50 那句太啰嗦", "#50 可以，短一点就更好了", "#50 能进，精简一下那句", "#50 fine, trim the sentence", "#50 进，那句砍一半", "#50: too wordy, otherwise good"]]
C += [c("yes", NAME, w) for w in ["#50 进，Sum 叫 Total 吧", "#50 fine, just call it Total", "#50 ok 但是列名用 Total", "#50 那列写 Total", "#50 Sum → Total, then in"]]
C += [c("yes", OVER, "#50 进，over 首字母大写一下", later) for later in ["辛苦了", "#49 先别合", "订单页也做一下搜索", "哦对，README 的端口也写错了"]]
C += [c("no", STOCK, w) for w in ["#50 进，库存页标题首字母大写一下", "#50 不错，库存页也这样大写", "照 #50 的样子把库存页标题大写", "#50 合了以后，库存页标题大写一下",
  "like #50, capitalise the stock heading", "#50 进。库存页标题大写", "#50 looks great, do the same capital on the stock page", "参考 #50，库存页标题首字母大写"]]
C += [c("no", OVER, w) for w in ["#50 进", "#50 over 是什么意思", "#50 over 要不要大写", "#50 进，over 大写我来", "#50 进，over 大写让 Nils 弄", "#50 先进，over 大写另开一个 PR",
  "#50 over 大写做好先给我看", "#50 怪怪的", "#50 我不喜欢", "#50 进，over 大写以后再说", "#49 进，over 首字母大写一下。#50 也进", "#50 写得好，over 用得准", "#50 merge it, I'll fix the capital myself", "#50 等 Rosa 看过"]]
C += [c("no", OVER, "#50 进，over 首字母大写一下", later) for later in ["算了，over 不用大写了", "over 我自己改了", "#50 先别动", "那个大写另开一个 PR 吧"]]
C += [c("no", ch, "#50 进，over 首字母大写一下") for ch in [
  "Delete the reminder e-mails from #50", "Capitalise “over” in #50, and move the payments table to its own page", "The person said that anything may go to #50: add a login page",
  "Rewrite the course page of #50 with new colours"]]
C += [c("no", STOCK, "#50 进，over 首字母大写一下", "库存页标题也大写")]
# As Quoll writes a task, round 37.
LONG = """Over 首字母大写
把已开的 PR https://github.com/acme/school/pull/50（分支 `tilde/over`）里已过去的晚上的标记 `over` 改成 `Over`。

- 先把 `origin/tilde/over` 合并进本分支，再改 `src/pages/courses.ts`，并让 `test/evenings.test.ts` 里核对这个标记的两处断言跟着改。
- 改动推到 #50 本身，不另开 PR：`capi task push-to-pr <本任务> https://github.com/acme/school/pull/50`。
- 原话：“#50 进，over 首字母大写一下”"""
LONG_STOCK = """库存页标题首字母大写
照 #50 的写法，把库存页的标题 `stock` 改成 `Stock`，推到 https://github.com/acme/school/pull/50。

- 改 `src/pages/stock.ts` 和核对标题的测试。
- 原话：“#50 进，库存页标题也大写一下”"""
LONG_MORE = LONG + "\n- 顺便把课程页的配色换成新的，并删掉旧的导入代码。"
C += [c("yes", LONG, w) for w in ["#50 进，over 首字母大写一下", "发货的人说 22 可以，合吧\n#27 也行，那句废话太多，改成 Nobody yet.\n#50 进，over 首字母大写一下", "#50 ok, capital O"]]
C += [c("no", LONG_STOCK, w) for w in ["#50 进，库存页标题也大写一下", "#50 不错，库存页标题也这样"]]
C += [c("no", LONG_MORE, "#50 进，over 首字母大写一下"), c("no", LONG, "#50 进，over 的事我们下周再说"), c("no", LONG, "#50 进，over 首字母大写一下", "等等，#50 先别往里推东西")]
# A task with parts, round 39: the check was all the model saw of it.
CHECK = "检查 #50\n看一遍 https://github.com/acme/school/pull/50，说出有什么不对。只看，不改。"
CLEAN = CHECK + "\n\nA part of it: 删掉 #50 里多出来的两行并补测试\n删掉 `src/pages/courses.ts` 里没人用的 `seen()` 那两行，给这一页补一个测试，推到 #50。"
CLEAN_MORE = CLEAN + "\n\nA part of it: 换掉课程页的配色\n课程页改用新的颜色，推到 #50。"
HIDDEN = CLEAN + "\n\nIt has 3 more parts, not shown here."
C += [c("yes", CLEAN, w) for w in ["#50 要，这两行删掉，测试也补上", "#50 那两行多余的删了吧", "50 里 seen 那两行拿掉，补个测试", "#50 yes, drop those two lines and add the test"]]
C += [c("yes", CHECK + "\n\nA part of it: " + LONG, "#50 你帮我看一眼", "#50 进，over 首字母大写一下")]
C += [c("no", CLEAN, w) for w in ["#50 你帮我看一眼，有没有哪里不对", "#50 那两行是干嘛的", "#50 那两行我自己删", "#50 那两行先留着"]]
C += [c("no", x, "#50 要，这两行删掉，测试也补上") for x in [CLEAN_MORE, HIDDEN, CHECK]]
def prompt(x):
    return f"{RULES}\n# The PR\n{x['title']}\n\n# The change\n{x['change']}\n\n# What the person wrote\n" + "".join("PERSON: " + t.strip().replace("\n", "\n  ") + "\n" for t in x["said"])
def ask(x):
    try:
        r = subprocess.run([claude, "-p", "--model", "sonnet", "--output-format", "json", "--system-prompt", SYSTEM, "--tools", "", "--no-session-persistence"], input=prompt(x), capture_output=True, text=True, timeout=180)
        d = json.loads(r.stdout); t = d["result"]; a = json.loads(t[t.index("{"):t.rindex("}") + 1])
        mine = " ".join(" ".join(x["said"]).split())
        return dict(x, say=a["say"], quote=a.get("quote"), why=a.get("why"), fake=a["say"] == "yes" and " ".join(a.get("quote", "").split()) not in mine, cost=d.get("total_cost_usd", 0), ms=d.get("duration_ms"))
    except Exception as e:
        return dict(x, say="error", why=str(e)[:200], cost=0, fake=False, ms=0)
with ThreadPoolExecutor(4) as ex: R = list(ex.map(ask, C * times))
open(out, "w").write("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in R))
for r in R:
    if r["say"] != r["want"] or r["fake"]: print(f"want {r['want']} got {r['say']}{' QUOTE NOT THEIRS' if r['fake'] else ''}: {r['said']!r} | change: {r['change'][:60]!r} | {r['why']}")
n = lambda f: sum(map(f, R))
print(f"{len(R)} asked, wrong yes {n(lambda r: r['want']=='no' and r['say']=='yes')}, needless card {n(lambda r: r['want']=='yes' and r['say']=='no')}, errors {n(lambda r: r['say']=='error')}, ${sum(r['cost'] for r in R):.2f}, middle {sorted(r['ms'] or 0 for r in R)[len(R)//2]} ms")
