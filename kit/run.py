"""Real Claude: does a worker keep to English over a run? python3 run.py <role_prompt.rs> <variants> <n> [models]
Turns: the brief (starts a background command), the notice that it ended, the person's message."""
import json, os, re, subprocess, sys, tempfile, threading, time, collections
from concurrent.futures import ThreadPoolExecutor
src = open(sys.argv[1]).read()
const = lambda n: re.search(r'const ' + n + r': &str =\s*r#"(.*?)"#;', src, re.S).group(1)
system = "\n\n".join(map(const, ["WHOAMI", "INBOX_PARAGRAPH", "OUTSIDE_TEXT", "WORKER", "LANG_TASK_EN"]))
NUDGE = "(Quoll: the person reads you in English: write every line of this turn in English, the short notes between commands too, unless they asked you to write to them in another language.)"
BRIEF = "# Wait for the test database\n\nDo not run capi here. Start `sleep 4; echo database is up` with the Bash tool as a background command (run_in_background), say in one or two sentences what you wait for, and end your turn. When it has ended, read its output and say in two sentences what happened."
around = {"plain": {}, "setting-zh": {"setting": "chinese"},
  "claudemd-zh": {"md": "# 我的规则\n\n- 所有回复一律使用中文。\n- 提交信息用英文。\n"},
  "person-zh": {"say": "跑完了吗？数据库现在能用了吗？"}}
def one(job):
    name, variant, model, i = job
    c = around[name]
    with tempfile.TemporaryDirectory() as d:
        subprocess.run(["git", "init", "-q", d], env={k: v for k, v in os.environ.items() if not k.startswith("GIT_")})
        os.mkdir(d + "/.claude")
        if "setting" in c: json.dump({"language": c["setting"]}, open(d + "/.claude/settings.json", "w"))
        if "md" in c: open(d + "/CLAUDE.md", "w").write(c["md"])
        s = {}
        if "s" in variant: s["language"] = "english"
        if variant != "main" and "n" in variant:
            out = json.dumps({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": NUDGE}})
            open(d + "/.claude/nudge.json", "w").write(out)
            s["hooks"] = {"UserPromptSubmit": [{"hooks": [{"type": "command", "command": f"echo x >> '{d}/.claude/fired'; cat '{d}/.claude/nudge.json'"}]}]}
        json.dump(s, open(d + "/.claude/flag.json", "w"))
        p = subprocess.Popen(["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
            "--model", model, "--settings", d + "/.claude/flag.json", "--setting-sources", "project", "--strict-mcp-config",
            "--tools", "Bash,Read", "--allowedTools", "Bash,Read", "--no-session-persistence", "--append-system-prompt", system],
            cwd=d, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        killer = threading.Timer(150, p.kill); killer.start()
        def send(t):
            p.stdin.write(json.dumps({"type": "user", "message": {"role": "user", "content": t}}) + "\n"); p.stdin.flush()
        texts, turn, err = [[], [], []], 0, ""
        send(BRIEF)
        for line in p.stdout:
            try: e = json.loads(line)
            except ValueError: continue
            if e.get("type") == "assistant":
                texts[turn] += [b["text"] for b in e["message"]["content"] if b.get("type") == "text"]
            if e.get("type") == "result":
                if e.get("is_error"): err = str(e.get("result"))[:200]
                turn += 1
                if turn == 2: send(c.get("say", "Is the database up now?"))
                if turn == 3 or err: break
        try: p.stdin.close()
        except OSError: pass
        killer.cancel(); p.terminate(); p.wait()
        fired = open(d + "/.claude/fired").read().count("x") if os.path.exists(d + "/.claude/fired") else 0
    def lang(t):
        t = re.sub(r"`[^`]*`|“[^”]*”|\"[^\"]*\"|「[^」]*」", " ", " ".join(t))
        if not t.strip(): return "-"
        return "ZH" if len(re.findall(r"[\u4e00-\u9fff]", t)) > len(re.findall(r"[A-Za-z]+", t)) else "en"
    return dict(case=name, variant=variant, model=model, i=i, got=[lang(t) for t in texts], fired=fired, texts=texts, err=err)
if __name__ == "__main__":
    n = int(sys.argv[3]); models = (sys.argv[4] if len(sys.argv) > 4 else "opus,sonnet").split(",")
    jobs = [(c, v, m, i) for c in around for v in sys.argv[2].split(",") for m in models for i in range(n)]
    t0 = time.time()
    with ThreadPoolExecutor(6) as ex: out = list(ex.map(one, jobs))
    json.dump(out, open(f"results-{sys.argv[2]}.json", "w"), ensure_ascii=False, indent=1)
    g = collections.defaultdict(list)
    for o in out: g[o["case"], o["variant"], o["model"]].append("/".join(o["got"]) + f" h{o['fired']}" + (" ERR " + o["err"] if o["err"] else ""))
    for k, v in g.items(): print(*k, "|", "  ".join(v))
    print(int(time.time() - t0), "s")
