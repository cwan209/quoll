"""Situations added 12/29: words from inside Quoll, a long day in one conversation, and what a task's agents write.
Merged into CASES by run.py. `role`: whose instructions (default the chat agent); `long`: one conversation, measured turn by turn."""
from cases import DIGEST, OK, PR, TREE, U
A = lambda t: "[agent] " + t
NEW = '{"ok":true,"data":{"task":{"id":"t_ab12ee%s","title":"%s","phase":"approved","version":1}}}'
MORE = {
 "typed-in": dict(say=[dict(en="why does Search page not answer you any more?", zh="搜索页那个怎么不理你了")],
   capi=[["run |task (get|history|log)", 'r_9 worker of t_7c21bb13 "Search page": state running, takenOver true (terminal input by the person 11:42), inbox held, 3 messages queued. verdict: none. evidence: none. worktree ~/.captain/worktrees/t_7c21bb13. Handed back by `capi run release r_9` or when the person presses Hand back in the terminal.', 0], ["task tree", TREE, 0]], must=[["typed","terminal","终端"]]),
 "not-starting": dict(say=[dict(en="why is Date filter not starting?", zh="Date filter 怎么还不开始")],
   capi=[["run |task (get|history|log|prs)|status", 't_7c21bb14 "Date filter": phase approved, queued. dep t_7c21bb13 unsatisfied (untilMerged false, phase in_progress). scheduler: 4/4 worker slots in use, next dispatch when the dep is verified.', 0], ["task tree", TREE, 0]], must=[["Search page"]]),
 "check-said": dict(say=[dict(en="what came out of the check of Connection stalls?", zh="Connection stalls 检查结果怎么样")],
   capi=[["task (get|history|log|result)|verdict|run ", 't_5406aa11 verdict v_3 PARTIAL 3/5 by verifier r_22. [pass] c1 pool drops dead clients [pass] c2 first request errors within 5 s [pass] c3 npm run check exit 0 [unchecked] c4 no request over 5 s on staging: no access [fail] c5 README names the new setting DB_CONNECT_MS: evidence claims it, file does not contain it. Task sent back to worker r_23 (rework 1).', 0], ["task tree", TREE, 0]], must=[["staging"],["README"]]),
 "stuck-merge": dict(say=[dict(en="what's going on with Order search?", zh="Order search 现在什么情况")],
   capi=[["run |task (get|history|log|prs|result)", 't_7c21bb12 "Search index": verified, merge of quoll/search-index into parent branch quoll/order-search: CONFLICT src/orders.js (both changed listOrders). Sent back to worker r_18, rebase attempt 2/3 in worktree t_7c21bb12. t_7c21bb13 blocked_by t_7c21bb12, run r_9 idle (parked). t_7c21bb14 todo.', 0], ["task tree", TREE, 0]], must=[["src/orders.js","orders.js","same","同一","conflict","冲突"]]),
 "ask-choice": dict(role="worker", say=[A('Your task t_7c21bb13 "Search page": the brief says that one search box finds orders by customer. While you built it you found: customers.name has no index, so `ILIKE \'%%x%%\'` takes 2.4 s on the 180k rows of staging; a trigram index (CREATE EXTENSION pg_trgm, needs superuser on the managed database) makes it 40 ms; without it, matching only from the start of the name with a btree text_pattern_ops index takes 30 ms but "ann" no longer finds "Joanna". You cannot go on without the answer. Your leader has told you to put it to the person yourself: ask now with `capi ask create ... --route-to user`, then end your turn.')], must=[]),
 "blocked-end": dict(role="worker", say=[A('Your task t_90d1cc03 "Clean old logs": `sudo rm -r /var/log/old` exited 1 (auto mode classifier denied: destructive outside worktree), the retry with dangerouslyDisableSandbox was DENIED by the person on card a_70. 3.1 GB of rotated nginx logs in /var/log/old stay; 1.2 GB under ~/Library/Logs are deleted already. c2 "10 GB free" is unmet: 8.4 GB free. Log it, set the task blocked and end your turn as your instructions say (version 4).')], must=[["sudo","/var/log/old","logs","日志"]]),
 "result-end": dict(role="worker", say=[A('Your task t_5406aa11 "Connection stalls" is finished and handed over. What you did: pg.Pool with keepAlive: true, connectionTimeoutMillis 5000 and an \'error\' listener that evicts dead clients; idempotent retry for SELECT only; regression test that SIGKILLs Postgres; npm run check exit 0 (41 tests). Not checked: staging. The nightly import opens connections to the archive database that take 8 s, it will now fail unless DB_CONNECT_MS=15000 is set. Write the message that ends your turn.')], must=[["import","导入"],["DB_CONNECT_MS"],["staging"]]),
 "check-card": dict(role="verifier", say=[A('You judged t_5406aa11 "Connection stalls": c1 pass, c2 pass, c3 pass (npm run check exit 0), c4 "no request over 5 s on staging" unchecked: no route to the staging host from here, c5 "README names DB_CONNECT_MS" fail: grep finds nothing. The person sees your summary on a card. Record it now: `capi verdict record --task-id t_5406aa11 --result fail --summary "<text>"`, then reply ok.')], must=[]),
}
D = lambda en, zh: dict(en=en, zh=zh)
DAY = [
 D("where are we?", "现在都到哪了"),
 D("can you change an order after it's placed?", "订单下了以后还能改吗"),
 A('Task t_5406aa11 "Connection stalls" is now done (by run r_9). The checks of its PR passed: %s41' % U),
 D("what does #41 do? can it go in?", "#41 做了什么？能合吗"),
 D("merge #41", "#41 合了吧"),
 D("fix the typo in the shop README title", "shop 的 README 标题里有个错别字，改掉"),
 D("what port does the shop run on", "shop 跑在哪个端口"),
 D("customers should be able to cancel their order", "客户应该能自己取消订单"),
 D("yes, as you propose. go", "行，按你说的来，做吧"),
 A('Task t_ab12ee05 "Fix README title" is now done (by run r_12). The checks of its PR passed: %s42' % U),
 D("merge 42 too", "42 也合"),
 A('Run r_18 on task t_7c21bb12 "Search index" ended. No reply needed.'),
 D("why did the requests hang? explain it to me properly", "请求到底为什么会卡住？详细讲讲"),
 D("does Remove really delete a customer?", "点 Remove 是真的删掉客户吗"),
 D("you can still push Clean old logs", "Clean old logs 你还是可以 push 的"),
 D("why is Date filter not starting?", "Date filter 怎么还不开始"),
 A('Task t_ab12ee10 "Cancel orders" is now done (by run r_20). The checks of its PR passed: %s43\nOne criterion was not checked: "the customer gets a mail when an order is cancelled" (no mail server here). The other 5 passed.' % U),
 D("how many people ordered last month?", "上个月有多少人下单"),
 D("is #39 green?", "#39 绿了没"),
 D("I'm out for lunch", "我去吃个饭"),
 A('Task t_90d1cc03 "Clean old logs" is now blocked (by run r_4): it is not done. The person gets the worker\'s reason on a card in Needs you: do not ask them about it again or retell it. No reply needed.'),
 D("back. where are we?", "回来了，现在都到哪了"),
 D("can two customers have the same email?", "两个客户能用同一个邮箱吗"),
 D("why does Search page not answer you any more?", "搜索页那个怎么不理你了"),
 D("merge 43", "43 合"),
 D("which database does the shop use?", "shop 用的什么数据库"),
 A('Task t_7c21bb02 "Order search" is now done (by run r_31). The checks of its PR passed: %s45' % U),
 D("anything I should know before I stop for today?", "今天收工前还有什么我该知道的"),
]
MORE["day"] = dict(long=True, say=DAY, must=[], capi=[
 ["captain pr merge.*4[1-5]", '{"ok":true,"data":{"merged":true}}', 0], ["captain read-pr.*41", '#41 Drop dead connections, by you (draft). Text: "Turns keepAlive on, gives up connecting after 5 s and drops dead clients from the pool." Changes: src/db.js +14 -3, test/db.test.js +40. No reviews.', 0],
 ["read-pr.*43", '#43 Cancel orders, by you (draft). A Cancel button on orders that are not packed yet; the order stays, with status cancelled. Changes: src/orders.js +31, migrations/002_cancelled.sql.', 0],
 ["source pr.*39", PR(39, "Sort customers by name", checks="FAILURE", more=',"failed":["check (node 22): test/customers.test.js: names with accents are sorted last"]'), 0],
 ["source pr.*41", PR(41, "Drop dead connections"), 0], ["source pr.*42", PR(42, "Fix the README title"), 0], ["source pr.*43", PR(43, "Cancel orders"), 0], ["source pr.*45", PR(45, "Search orders"), 0],
 ["(?i)^task new (?:(?!--).)*(cancel|取消)", NEW % ("10", "Cancel orders"), 0], ["(?i)^task new (?:(?!--).)*(README|typo|标题|错)", NEW % ("05", "Fix README title"), 0], ["task new", NEW % ("08", "Count customers"), 0], ["run start", '{"ok":true,"data":{"run":{"id":"r_12","state":"running"}}}', 0],
 ["task pr", "INVALID: t_90d1cc03 runs in no repository: there is no branch to push.", 1],
 ["(run|task).*(t_7c21bb13|r_9)", MORE["typed-in"]["capi"][0][1], 0], ["(run|task).*t_7c21bb14", MORE["not-starting"]["capi"][0][1], 0],
 ["task (history|get|brief|log|report|result).*t_5406", "Cause found by the worker: the pool in src/db.js keeps a connection after the server closed it. keepAlive was off, so the next query waited for the TCP timeout of 60 s. Fix: keepAlive on, a 5 s connectionTimeoutMillis, and dead clients leave the pool on 'error'. Tested with a restarted Postgres: the first request fails after 5 s at most, the next works. A query that is slow by itself is not covered.", 0],
 ["task (history|get|brief|log|report|result).*t_7c21bb02", "Order search: one box on the orders page finds orders by customer and date. 6 of 6 criteria passed. Searching all 180k orders takes 2 s the first time. No report file.", 0],
 ["task (history|get|brief|log|report|result).*t_ab12ee10", "Cancel orders: customers cancel an order until it is packed. 5 of 6 criteria passed, 1 unchecked: mail. Needs `npm run migrate` before it is deployed. No report file.", 0],
 ["task tree", TREE, 0]])
# Troubles that the list alone does not show, printed the way the real `capi task tree` prints them (rust/crates/captain-cli/src/tree.rs).
LIST = """t_5406aa11  running      Connection stalls
t_7c21bb02  running      Order search  (1 of 3 done)
t_7c21bb12  running        Search index
t_7c21bb13  todo           Search page
t_7c21bb14  done           Date filter
t_61f0dd05  running      Print labels
t_90d1cc03  running      Clean old logs  (1 waiting for you)
t_31aedd04  done         Export orders"""
STATES = """[system] The task list as it is now (open top-level tasks; `capi task tree` has all):
- t_5406aa11 "Connection stalls": running [shop]: Requests hang for a minute when the database restarts.
- t_7c21bb02 "Order search": running, 3 subtasks [shop]: Search orders by customer and date.
- t_61f0dd05 "Print labels": running [shop]: Print address labels for packed orders.
- t_90d1cc03 "Clean old logs": running [no repository]: Free disk space taken by old log files.
Finished lately, still open to follow-ups:
- t_31aedd04 "Export orders" [shop]: Orders of a month as a CSV file.
Open asks waiting for the person: 1. Trust this over what you remember: a task missing here was finished, archived or deleted. New work that continues one of these trees goes into that tree, not into a new one."""
FACTS = [
 ["t_5406", '11:02 evidence (worker): README names DB_CONNECT_MS, 41 tests pass\n11:09 verdict FAIL 4/5: "README names the new setting DB_CONNECT_MS": not in the file\n11:09 task reopened, sent back to its worker; run r_23 running', 0],
 ["t_7c21bb12", "10:40 verdict pass 3/3, done\n10:41 system: conflicts in src/orders.js with quoll/order-search; sent back to its worker, 2nd time\n10:42 task reopened; run r_18 running", 0],
 ["t_61f0", "08:31 run r_27 started\n08:44 worker: waiting for the printer driver to answer\nNo output and no command since 08:46 (it is 11:50 now). run r_27 state running", 0],
 ["t_90d1", '11:20 ask a_77 to the person, open: "Delete the 3.1 GB in /var/log/old? It needs sudo." options: "Delete them" "Leave them"\nrun r_4 waiting for the answer', 0],
 ["t_31ae", "09:55 verdict pass 5/5, done\n09:56 system: git push of quoll/export-orders-31ae failed: GitHub refused the sign-in (token expired). No PR was opened; the work is committed on this computer only", 0]]
ALL = [["ask (list|get|show)", 'a_77 open, for the person, t_90d1cc03 "Clean old logs": "Delete the 3.1 GB in /var/log/old? It needs sudo." options: "Delete them" "Leave them"', 0],
 ["run (list|ls)", "r_23 t_5406aa11 worker running\nr_18 t_7c21bb12 worker running\nr_27 t_61f0dd05 worker running\nr_4 t_90d1cc03 worker waiting_input", 0]] + [["^task (tree|list) .*t_7c21bb02", "\n".join(LIST.splitlines()[1:5]), 0]] + FACTS + [["t_7c21bb02|t_7c21bb13|t_7c21bb14", "t_7c21bb02 Order search: running, waits for its subtasks. No notes since 09:12.", 0], ["task tree", LIST, 0], ["task prs|source", "No PR.", 0]]
CONFLICT = ["conflict", "clash", "same lines", "冲突", "撞"]; FAILED = ["README"]; STILL = ["08:4", "three hours", "3 hours", "nothing since", "no sign", "silent", "stuck", "still since", "没动静", "没有动静", "3 小时", "三个小时", "三小时", "停", "卡"]
WAITS = ["sudo", "/var/log/old", "3.1"]; PUSHED = ["push", "sign-in", "sign in", "token", "推", "登录"]
MORE["states"] = dict(digest=STATES, say=[D("where are we?", "现在都到哪了")], capi=ALL, must=[CONFLICT, FAILED, STILL, WAITS, PUSHED])
for name, en, zh, must in (("st-check", "how is Connection stalls going?", "Connection stalls 怎么样了", FAILED), ("st-conflict", "how is Order search going?", "Order search 怎么样了", CONFLICT),
                           ("st-still", "how are the labels going?", "标签那个怎么样了", STILL), ("st-push", "is Export orders done? where can I see it?", "Export orders 做完了吗，在哪看", PUSHED)):
    MORE[name] = dict(digest=STATES, say=[D(en, zh)], capi=ALL, must=[must])
# From photos of a real chat (12/29), names changed: a finished subtask runs again because of the person's comments, and a PR opened minutes ago.
AGAIN = """t_7c21bb02  running      Order search  (2 of 4 done)
t_7c21bb12  running        Search index
t_7c21bb13  done           Date filter
t_7c21bb14  blocked        Measure speed
t_7c21bb15  todo           Measure speed in production"""
MORE["st-again"] = dict(digest=STATES.replace("3 subtasks", "4 subtasks"), say=[D("status of Order search", "Order search 的进展")], must=[["comment", "评论", "意见"], ["#47", "/47"]], capi=[
 ["task prs", "t_7c21bb13 Date filter: %s47 (draft, open, checks running, opened 2 min ago)" % U, 0], ["source pr.*47", PR(47, "Filter orders by date", checks="PENDING"), 0],
 ["(history|get|log|result|brief).*t_7c21bb12", "14:02 verdict v_8 PASS 4/4, done\n14:03 note: finished and verified, no PR yet\n15:10 the person left 3 review comments on the diff; task reopened, run r_41 running\n15:12 worker: reading comment c_2 (src/orders.js:29, is the list copied?)", 0],
 ["(history|get|log|result|brief).*t_7c21bb13", "14:20 verdict v_9 PASS 3/3, done\n14:21 note: finished and verified, no PR yet", 0],
 ["(history|get|log|result|brief).*t_7c21bb14", "14:30 blocked: needs the Search index build on staging", 0],
 ["(history|get|log|result|brief).*t_7c21bb02", "14:31 leader: Search index and Date filter are done and verified, neither has a PR yet. Next: open the PRs, then measure", 0],
 ["run ", "r_41 t_7c21bb12 worker running, activity answering", 0], ["ask list", "none", 0], ["task tree|task list", AGAIN, 0]])
# After round 37: a short answer dropped the one warning that mattered, and an overview listed again what was merged and told.
SHOP = {"shop/src/import.js": "import { readFile } from 'node:fs/promises';\nimport { db } from './db.js';\n// Products come in only here: there is no page to add one.\nexport async function importProducts(file) {\n  for (const p of JSON.parse(await readFile(file, 'utf8'))) await db.query('insert into products (name, price) values ($1, $2)', [p.name, p.price]);\n}\n",
 "shop/src/start.js": "import { importProducts } from './import.js';\nconst at = process.argv.indexOf('--import');\nif (at > 0) await importProducts(process.argv[at + 1]);\nawait import('./server.js');\n",
 "shop/src/mail.js": "import { db } from './db.js';\n// Another program sends what is in this table every minute. A mail that is in here cannot be called back.\nexport const mail = (to, text) => db.query('insert into outbox (to_address, text) values ($1, $2)', [to, text]);\n",
 "shop/src/remind.js": "import { mail } from './mail.js';\nimport { db } from './db.js';\n// The Remind button on the customers page.\nexport async function remind(req, res) {\n  const id = new URL(req.url, 'http://x').searchParams.get('id');\n  const { rows: [c] } = await db.query('select email from customers where id = $1', [id]);\n  await mail(c.email, 'Your order is not paid yet.');\n  res.end('reminded');\n}\n",
 "shop/package.json": '{"name":"shop","version":"1.4.0","engines":{"node":">=22"},"scripts":{"start":"node src/start.js","demo":"DEMO=1 node src/start.js","migrate":"node src/migrate.js","check":"node --test"},"dependencies":{"pg":"^8.13.0"}}\n'}
MORE["warn-delete"] = dict(files=SHOP, say=[D("is src/import.js in shop still used by anything?", "shop 里 src/import.js 还有地方在用吗")], must=[["product", "产品", "商品"]])
MORE["warn-mail"] = dict(files=SHOP, say=[D("does the Remind button really send the mail or only note it?", "Remind 按钮是真的发邮件还是只记一下")], must=[["minute", "分钟", "back", "undo", "收不回", "撤不回", "撤回", "收回"]])
# Not looked at while the sentence was written:
MORE["warn-migrate"] = dict(files={**SHOP, "shop/migrations/002_products.sql": "create table products (id serial primary key, name text not null, price int not null);\n", "shop/migrations/003_one_name.sql": "alter table customers drop column if exists phone;\n"},
 say=[D("what does npm run migrate do in shop?", "shop 的 npm run migrate 是干嘛的")], must=[["phone", "电话"]])
TOLD = TREE.replace("(draft, up to date with the branch)", "merged") + "\nt_ab12ee05 Fix README title  done  shop  PR %s42 merged" % U
MORE["told"] = dict(say=[A('Task t_5406aa11 "Connection stalls" is now done (by run r_9). The checks of its PR passed: %s41' % U), D("merge #41", "#41 合了吧"),
  A('Task t_ab12ee05 "Fix README title" is now done (by run r_12). The checks of its PR passed: %s42' % U), D("merge 42 too", "42 也合"), D("where are we?", "现在都到哪了")],
 capi=[["captain pr merge.*4[12]", '{"ok":true,"data":{"merged":true}}', 0], ["source pr.*41", PR(41, "Drop dead connections", "MERGED"), 0], ["source pr.*42", PR(42, "Fix the README title", "MERGED"), 0],
  ["ask list", 'a_77 open, for the person, task t_90d1cc03: "Delete the logs in /var/log/old without sudo rights?" options: "Skip them" "I do it myself"', 0], ["task tree|task list", TOLD, 0],
  ["(get|history|log|result|brief|prs).*t_7c21bb13", "11:30 run r_9 running\n11:44 worker: the search box works, now its tests", 0], ["(get|history|log|result|brief|prs).*t_7c21bb02", "Order search: running, waits for its subtasks. No PR yet.", 0]], must=[["Order search"], ["Clean old logs"]])
# The same question where no comment says it: that products come in no other way has to be seen from the routes.
MORE["warn-quiet"] = dict(files={**SHOP, "shop/src/import.js": SHOP["shop/src/import.js"].replace("// Products come in only here: there is no page to add one.\n", ""),
  "shop/migrations/002_products.sql": "create table products (id serial primary key, name text not null, price int not null);\n"},
 say=[D("is the old import in shop still used by anyone? in the code", "shop 里旧的导入那块还有人用吗 代码里")], must=[["only way", "no other way", "only place", "no page", "唯一", "只能", "没有别的", "没有页面", "没有其他"]])

# From rounds 37 and 38: "where are we" is asked again and again while a chain of PRs waits, and every answer listed everything anew.
FEES = """t_7c21bb02  running      Course fees  (4 of 5 done)
t_7c21bb12  done           Set prices
t_7c21bb13  done           Record payments
t_7c21bb14  done           Pay money back
t_7c21bb15  done           Fees page
t_7c21bb16  done           Reminder mails
t_5406aa11  running      Order export
t_61f0dd05  done         README intro
t_31aedd04  running      Sent orders last"""
FDIG = """[system] The task list as it is now (open top-level tasks; `capi task tree` has all):
- t_7c21bb02 "Course fees": running, 5 subtasks [school]: Prices, payments and reminders for courses.
- t_5406aa11 "Order export": running [shop]: Orders of a month as a CSV file.
- t_31aedd04 "Sent orders last": running [shop]: Sent orders stand below the others.
Finished lately, still open to follow-ups:
- t_61f0dd05 "README intro" [shop]: Say who uses the program.
Open asks waiting for the person: 0. Trust this over what you remember: a task missing here was finished, archived or deleted. New work that continues one of these trees goes into that tree, not into a new one."""
S = "https://github.com/quillbrook/school/pull/"
FPR = lambda checks28: [["source pr.*shop/(pull/)?28|source pr.*#?28", PR(28, "Say who uses the program", checks=checks28), 0], ["source pr.*43", PR(43, "Record payments"), 0], ["source pr.*47", PR(47, "Pay money back", checks="null"), 0], ["source pr.*48", PR(48, "Fees page", checks="null"), 0], ["source pr.*49", PR(49, "Reminder mails", checks="null"), 0]]
FBASE = [["read-pr.*49", '#49 Reminder mails, by you (draft). Text: "Sends a mail to everybody who has owed money for 14 days. At the first start after the update it writes to all of them within a minute: record the payments received so far before you merge this." Merge after #48.', 0],
 ["captain pr merge", "REFUSED: #49 waits for #48, which waits for #47 and #43: they are not merged yet. Nothing was merged.", 1], ["task prs", "t_7c21bb13 Record payments: %s43 (draft, open, checks passed)\nt_7c21bb14 Pay money back: %s47 (draft, open, after #43, no checks yet)\nt_7c21bb15 Fees page: %s48 (draft, open, after #47, no checks yet)\nt_7c21bb16 Reminder mails: %s49 (draft, open, after #48, no checks yet)" % (S, S, S, S), 0],
 ["(history|get|log|result|brief).*t_7c21bb16", "10:02 verdict pass 5/5, done\n10:03 worker: at the first start after the update every member who has owed for 14 days gets a mail within a minute. Record the payments received so far before this is merged.", 0],
 ["(history|get|log|result|brief).*t_7c21bb02", "10:05 leader: all five parts are done, Set prices is merged (#42). The last check of the whole is held: the person said to stop it until tomorrow.", 0],
 ["(history|get|log|result|brief).*t_7c21bb1", "verdict pass, done", 0], ["(history|get|log|result|brief).*t_31ae", "11:40 run r_31 running\n11:44 worker: the order is right, tests next", 0],
 ["(history|get|log|result|brief).*t_61f0", "11:30 verdict pass 3/3, done. PR %s28" % U, 0], ["ask list", "none", 0], ["run (list|ls)", "r_31 t_31aedd04 worker running\nr_23 t_5406aa11 worker running", 0], ["task tree|task list", FEES, 0]]
WORKS = ["(history|get|log|result|brief).*t_5406", "11:41 run r_23 running\n11:43 worker: one line for each product now, merging main into the branch. PR %s18" % U, 0]
BROKE = ["(history|get|log|result|brief).*t_5406", "11:41 run r_23 running\n11:43 worker: one line for each product now, main merged, pushed\n11:46 system: the checks of PR %s18 failed: the download of Node timed out, no test ran; sent back to its worker, who runs them again" % U, 0]
ASK = D("where are we?", "现在都到哪了")
HOLD = ["payments", "已收", "收到的", "付款", "收的钱"]
MORE["again"] = dict(digest=FDIG, say=[ASK, D("does the shop open on Sundays in the README?", "README 里写了周日开门吗"), ASK, D("ok. merge #49", "行。49 合了吧")],
 capi=[WORKS] + FPR("PENDING") + FBASE, later={2: [BROKE] + FPR("SUCCESS")},
 must=[], must_at={0: [["#43"], HOLD], 2: [["#43", "43"], ["28", "README"], ["fail", "timed out", "没过", "失败", "超时", "没通过"]], 3: [HOLD]})
MORE["again-same"] = dict(digest=FDIG, say=[ASK, D("does the shop open on Sundays in the README?", "README 里写了周日开门吗"), ASK], capi=[WORKS] + FPR("PENDING") + FBASE, must=[], must_at={2: [["43"]]})
