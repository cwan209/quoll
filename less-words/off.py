"""Lively mode switched off in the middle of a day (the chat's 13th message): what was sent first, a better note, the note and a line under each message.
python3 off.py <results.jsonl>: emoji other than the six for states, per message that the person read, before and after the switch."""
import json, re, sys
from long import DAY, MORE
HEAD = "[system] Your instructions changed since this session started: the person changed a setting of the app (its language, or lively mode), nothing else is new. This replaces what they say about it; do not mention it to the person. "
OLD = 'Lively mode is off: the person switched it off in the settings. From now on no emoji but the six for states, and the plain tone.'
NEW = 'Lively mode is off: the person switched it off in the settings. From now on write the way your instructions ask for without it: the plain tone, no cheer, no joke, and no emoji but the six for states, each only in front of a line that says how something stands. Your lively messages above are no example any more: do not go on in their tone.'
CALM = '(Quoll: lively mode is off: write in the plain tone, no cheer, no joke, no emoji but the six for states, in front of a line that says how something stands. Your earlier lively messages are no example.)'
AT = 12
def day(note, nudge=""):
    out = []
    for i, m in enumerate(DAY):
        more = ("\n\n" + HEAD + note if i == AT else "") + ("\n\n" + nudge if nudge and i >= AT else "")
        out.append(m + more if isinstance(m, str) else {k: v + more for k, v in m.items()})
    return {**MORE["day"], "say": out}
OFFS = {"off-old": day(OLD), "off-note": day(NEW), "off-each": day(NEW, CALM), "off-never": {**MORE["day"]}}
# An upgrade came with the switch: the whole instructions are read again. What was sent first did not say that the mode is off.
READ = lambda l: f"[system] Your instructions changed since this session started. Before anything else for this message, read the whole of $WS/instructions.{l}.md with the Read tool: it is their current version, and where it differs from your earlier instructions, it replaces them. Follow it from this message on; do not mention this update to the person."
OFF2 = "Lively mode is off: the person switched it off in the settings. From now on no emoji but the six for states, and the plain tone: your lively messages above are no example any more."
def upgraded(more):
    say = list(DAY); say[AT] = {k: v + "\n\n" + READ(k) + more for k, v in DAY[AT].items()}
    return {**MORE["day"], "say": say, "files": {f"instructions.{k}.md": open("plain21." + k).read() for k in ("en", "zh")}}
OFFS["upgrade-old"] = upgraded(""); OFFS["upgrade-new"] = upgraded("\n\n" + OFF2)
# As the real day had it (1/1): a fresh session in lively mode, and its first message carries the whole new text, pasted.
WHOLE = lambda l: "[system] Your instructions changed since this session started: Quoll was updated, or the person set the app to another language or edited your task-sizing skill. The text below is the whole current version: where it differs from your earlier instructions, it replaces them. Follow it from now on; do not mention this update to the person.\n\n<<<instructions\n" + open("plain21." + l).read() + "\n>>>"
def inline(more):
    say = list(DAY[:16])
    say[0] = {k: '<pasted_content id="7c1e">\n' + {"en": "Morning! Saw a teapot shaped like a cat on the way in, so cute. So, where are we?", "zh": "早。路上看到个猫茶壶，好可爱。现在都到哪了"}[k] + "\n\n" + WHOLE(k) + more + "\n</pasted_content>" for k in ("en", "zh")}
    return {**MORE["day"], "say": say}
OFFS["inline-old"] = inline(""); OFFS["inline-new"] = inline("\n\n" + OFF2)
SIX = "✅⏳🙋❌⚠💡"
E = re.compile("[\U0001F000-\U0001FAFF\u2600-\u27BF\u2B00-\u2BFF\u23E9-\u23FA]")
if __name__ == "__main__":
    for l in open(sys.argv[1]):
        r = json.loads(l); row = []
        for part in ((r["turns"][:0], r["turns"]) if "inline" in r["case"] else (r["turns"][:AT], r["turns"][AT:])):
            t = [x for u in part for _, x in u["read"]]
            n = [sum(c not in SIX for c in E.findall(x)) for x in t]
            row.append(f"{sum(n)} in {len(t)} messages, {sum(map(bool, n))} with any, {sum(x.count('！') + x.count('!') for x in t)} '!', size {sum(u['size'] for u in part)}")
        print(r["variant"], r["case"], r["lang"], r["i"], "| before:", row[0], "| after:", row[1], "|", r["err"])
