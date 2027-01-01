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
SIX = "✅⏳🙋❌⚠💡"
E = re.compile("[\U0001F000-\U0001FAFF\u2600-\u27BF\u2B00-\u2BFF\u23E9-\u23FA]")
if __name__ == "__main__":
    for l in open(sys.argv[1]):
        r = json.loads(l); row = []
        for part in (r["turns"][:AT], r["turns"][AT:]):
            t = [x for u in part for _, x in u["read"]]
            n = [sum(c not in SIX for c in E.findall(x)) for x in t]
            row.append(f"{sum(n)} in {len(t)} messages, {sum(map(bool, n))} with any, {sum(x.count('！') + x.count('!') for x in t)} '!', size {sum(u['size'] for u in part)}")
        print(r["variant"], r["case"], r["lang"], r["i"], "| before:", row[0], "| after:", row[1], "|", r["err"])
