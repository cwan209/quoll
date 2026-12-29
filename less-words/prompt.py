"""python3 prompt.py <repo> <out>: writes <out>.en and <out>.zh, the instructions Quoll's chat agent gets from that checkout."""
import re, sys
repo, out = sys.argv[1:]
src = open(repo + "/rust/crates/captain-adapters/src/role_prompt.rs").read()
def const(n):  # a raw string, or (since PR 2605) one sentence per line, joined by a backslash at the end
    m = re.search(r"const " + n + r': &str =\s*(?:r#"(.*?)"#|"((?:[^"\\\\]|\\\\.)*)");'.replace("\\\\", "\\"), src, re.S)
    if m.group(1) is not None: return m.group(1)
    return re.sub(r'\\(["\\])', r"\1", re.sub(r"\\\n\s*", "", m.group(2)))
skill = open(repo + "/rust/crates/captain-daemon/src/domains/captain/task_sizing.md").read()
for l in ("en", "zh"):
    parts = [const(n) for n in ("CAPTAIN", "CAPTAIN_VOICE", "CAPTAIN_FORMAT", "PLAN_BROWSER", "OUTSIDE_TEXT", "LANG_CAPTAIN_" + l.upper())]
    words = [const("PLAIN_WORDS")] if "const PLAIN_WORDS" in src else []
    parts[2:2] = words  # right after CAPTAIN_VOICE
    for role, names in (("worker", ("WORKER", "WORKER_BROWSER", "WORKER_RESULT")), ("verifier", ("VERIFIER",))):
        open(f"{out}.{role}.{l}", "w").write("\n\n".join([const(names[0])] + words + [const(n) for n in names[1:]] + [const("LANG_TASK_" + l.upper()), const("OUTSIDE_TEXT")]))
    open(f"{out}.{l}", "w").write("\n\n".join(parts) + "\n\nYour task-sizing skill:\n\n" + skill + "\n\nYour workspace is $WS.")
