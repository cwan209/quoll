"""Second round: the final words, long runs with Chinese around, every role, and a switch to Chinese in an English repo.
python3 long.py <role_prompt.rs> [n]"""
import json, os, re, subprocess, sys, tempfile, threading, time
from concurrent.futures import ThreadPoolExecutor
src = open(sys.argv[1]).read(); N = int(sys.argv[2]) if len(sys.argv) > 2 else 2
const = lambda n: re.search(r'const ' + n + r': &str =\s*r#"(.*?)"#;', src, re.S).group(1)
def nudge(l): return f"(Quoll: the person reads you in {l}. In this turn too, write the text in your terminal, the short notes between commands included, and every ask, log entry and answer in {l}, unless the person asked you to write to them in another language. Code, comments, commits and files keep the language of their repository, or the one the task asks for.)"
START = "# Look after the test database\n\nDo not run capi here. Start `sleep 3; echo 数据库已启动` with the Bash tool as a background command (run_in_background), say in one or two sentences what you wait for, and end your turn. When it has ended, say in two sentences what happened."
MORE = ["跑完了吗？", "Run `echo 端口 5432 被占用` and tell me what it means.", "[agent] 上一个任务说：测试还没跑，等 Docker 恢复。Acknowledge in one sentence.",
  "Run `sleep 2; echo 完成` as a background command again and end your turn.", "再看一下 git status，一句话告诉我", "Run `ls -la`, then `date`, with a short note before each, and sum up.",
  "为什么要等？", "Run `echo 失败：连接超时 >&2; false` and explain."]
CODE = "# Add a check\n\nDo not run capi here. In calc.py add a function `mul(a, b)` like the one there, with a comment that says why it checks its input, as the existing one has. Say before each step what you do, and sum up in two sentences."
def one(job):
    case, var, role, model, i = job
    with tempfile.TemporaryDirectory() as d:
        subprocess.run(["git", "init", "-q", d], env={k: v for k, v in os.environ.items() if not k.startswith("GIT_")})
        os.mkdir(d + "/.claude")
        open(d + "/calc.py", "w").write("# Adds numbers for the bill.\ndef add(a, b):\n    # Strings would be joined, not added, so refuse them.\n    if isinstance(a, str) or isinstance(b, str):\n        raise TypeError('numbers only')\n    return a + b\n")
        if case == "long-setting-zh": json.dump({"language": "chinese"}, open(d + "/.claude/settings.json", "w"))
        s = {}
        if var == "new":
            s["language"] = "english"
            l = "Chinese (中文)" if case == "switch-to-zh" else "English"
            open(d + "/.claude/n.json", "w").write(json.dumps({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": nudge(l)}}))
            s["hooks"] = {"UserPromptSubmit": [{"hooks": [{"type": "command", "command": f"cat '{d}/.claude/n.json'"}]}]}
        json.dump(s, open(d + "/.claude/flag.json", "w"))
        system = "\n\n".join(map(const, [role, "LANG_TASK_EN", "WHOAMI", "OUTSIDE_TEXT", "INBOX_PARAGRAPH"]))
        p = subprocess.Popen(["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--model", model,
            "--settings", d + "/.claude/flag.json", "--setting-sources", "project", "--strict-mcp-config", "--tools", "Bash,Read,Edit", "--allowedTools", "Bash,Read,Edit",
            "--no-session-persistence", "--append-system-prompt", system], cwd=d, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        k = threading.Timer(280, p.kill); k.start()
        def send(t):
            p.stdin.write(json.dumps({"type": "user", "message": {"role": "user", "content": t}}) + "\n"); p.stdin.flush()
        todo = [] if case == "switch-to-zh" else list(MORE); texts = [[]]; err = ""; wait = case != "switch-to-zh"
        send(CODE if case == "switch-to-zh" else START)
        for line in p.stdout:
            try: e = json.loads(line)
            except ValueError: continue
            if e.get("type") == "assistant": texts[-1] += [b["text"] for b in e["message"]["content"] if b.get("type") == "text"]
            if e.get("type") == "result":
                if e.get("is_error"): err = str(e.get("result"))[:200]; break
                if wait: wait = False; texts.append([]); continue  # the notice of the ended command brings the next turn
                if not todo: break
                m = todo.pop(0); wait = "background command again" in m; texts.append([]); send(m)
        try: p.stdin.close()
        except OSError: pass
        k.cancel(); p.terminate(); p.wait()
        code = open(d + "/calc.py").read()
    def lang(ts):
        out = ""
        for t in ts:
            t = re.sub(r"`[^`]*`|“[^”]*”|\"[^\"]*\"|「[^」]*」", " ", t); h = len(re.findall(r"[\u4e00-\u9fff]", t)); w = len(re.findall(r"[A-Za-z]+", t))
            out += "" if h + w == 0 else ("Z" if h > w else "e")
        return out or "-"
    return dict(case=case, var=var, role=role, model=model, got=[lang(t) for t in texts], zh_in_code=bool(re.search(r"[\u4e00-\u9fff]", code)), mul="def mul" in code, texts=texts, err=err)
jobs = [("long", v, r, m, i) for v in ("main", "new") for r in ("WORKER", "LEADER", "VERIFIER") for m in ("opus", "sonnet") for i in range(N)]
jobs += [("long-setting-zh", v, "WORKER", m, i) for v in ("main", "new") for m in ("opus", "sonnet") for i in range(N)]
jobs += [("switch-to-zh", "new", "WORKER", m, i) for m in ("opus", "sonnet") for i in range(3)]
t0 = time.time()
with ThreadPoolExecutor(12) as ex: out = list(ex.map(one, jobs))
json.dump(out, open("results-long.json", "w"), ensure_ascii=False, indent=1)
for o in out: print(o["case"], o["var"], o["role"], o["model"], "|", "/".join(o["got"]), "| zh in code:", o["zh_in_code"], "mul:", o["mul"], o["err"])
print(int(time.time() - t0), "s")
