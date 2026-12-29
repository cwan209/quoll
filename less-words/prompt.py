"""python3 prompt.py <repo> <out>: writes <out>.en and <out>.zh, the instructions Quoll's chat agent gets from that checkout."""
import re, sys
repo, out = sys.argv[1:]
src = open(repo + "/rust/crates/captain-adapters/src/role_prompt.rs").read()
const = lambda n: re.search(r"const " + n + r': &str =\s*r#"(.*?)"#;', src, re.S).group(1)
skill = open(repo + "/rust/crates/captain-daemon/src/domains/captain/task_sizing.md").read()
for l in ("en", "zh"):
    parts = [const(n) for n in ("CAPTAIN", "CAPTAIN_VOICE", "CAPTAIN_FORMAT", "PLAN_BROWSER", "OUTSIDE_TEXT", "LANG_CAPTAIN_" + l.upper())]
    open(f"{out}.{l}", "w").write("\n\n".join(parts) + "\n\nYour task-sizing skill:\n\n" + skill + "\n\nYour workspace is $WS.")
