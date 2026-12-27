"""python3 -I patch.py <capi built from main> <out>: puts the new planning text into a COPY of a
built capi, same length, so that nothing has to be built. Then: codesign -s - -f <out>."""
import sys, pathlib
here = pathlib.Path(__file__).parent
data = pathlib.Path(sys.argv[1]).read_bytes()
def swap(d, a, b):
    assert d.count(a) == 1, ("found", d.count(a), a[:60])
    assert len(b) <= len(a)
    return d.replace(a, b + b" " * (len(a) - len(b)))
data = swap(data, (here/"guide-old.txt").read_bytes(), (here/"guide-new.txt").read_bytes())
data = swap(data,
  "- dependency: a subtask that needs another one’s output but could start before it; or a dependency that is not needed and only slows the plan.".encode(),
  "- dependency: a subtask that can only be built after another but could start before it; or a wait where agreed fields and sample data would do.".encode())
pathlib.Path(sys.argv[2]).write_bytes(data)
