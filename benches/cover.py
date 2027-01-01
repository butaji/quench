# What of the compiler no program needs: python3 benches/cover.py print/print.qc lua/steps.qc -- PROGRAM..
# Each condition of an `if` and each list that is an arm of a `case` in these files of qc gets a mark; all programs run with aot and as they are.
# Said is each place that was never true, never false or never there. That is a hint only: take the place out and measure.
# The run-time parts (lua/heat.qc, lua/leave.qc, rt) can't be marked so: their code becomes that of the program. SKIP="name .." leaves functions out.
import os, re, shutil, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
TOKEN = re.compile(r'''"(?:\\.|[^"\\])*"|'(?:\\\S|[^'\n\\])+'|'[^\n]'|;[^\n]*|[()]|[^\s()"';]+''')
AT, ROOM = os.path.abspath('target/cover'), 65536
cut = sys.argv.index('--')
files, programs, marks = sys.argv[1:cut], [os.path.abspath(p) for p in sys.argv[cut + 1:]], []

def read(text):  # a list is [start, end, parts], a word [start, end, None]
    open_ = [[0, len(text), []]]
    for m in TOKEN.finditer(text):
        t = m.group()
        if t == '(': open_.append([m.start(), 0, []])
        elif t == ')': x = open_.pop(); x[1] = m.end(); open_[-1][2].append(x)
        elif t[0] != ';': open_[-1][2].append([m.start(), m.end(), None])
    return open_[0][2]

def marked(text, name):
    word = lambda x: text[x[0]:x[1]]
    def mark(x, *what):
        marks.extend(f'{name}:{text.count(chr(10), 0, x[0]) + 1}: {w}: {" ".join(word(x).split())[:110]}' for w in what)
        return len(marks) - len(what)
    def put(start, end, parts, around={}):  # the text from START to END, each of PARTS in it with its marks
        made = ''
        for p in parts:
            a, b = around.get(p[0], ('', ''))
            made, start = made + text[start:p[0]] + a + out(p) + b, p[1]
        return made + text[start:end]
    def out(x):
        parts, head, around = x[2] or [], word(x[2][0]) if x[2] else '', {}
        if head == 'if':
            for c in parts[1:-1:2]: around[c[0]] = f'(cover-if {mark(c, "never false", "never true")} (!= ', ' 0))'
        if head == 'case':
            for i, arm in enumerate(parts[2:]):
                if arm[2] and (i % 2 or i == len(parts) - 3): around[arm[0]] = f'(do (store1 MARKS {mark(arm, "never there")} 1) ', ')'
        return put(*x[:2], parts, around)
    defined = [x for x in read(text) if word(x[2][0]) in ('def', 'closed', 'rare', 'apart', 'late') and x[2][1][2]]
    return put(0, len(text), [b for x in defined if word(x[2][1][2][0]) not in os.environ.get('SKIP', '').split() for b in x[2][2:]])

def change(name, how):
    with open(f'{AT}/qc/{name}') as f: text = f.read()
    with open(f'{AT}/qc/{name}', 'w') as f: f.write(how(text))
run = lambda *a, **k: subprocess.run(a, cwd=AT, **k)
shutil.rmtree(AT, ignore_errors=True); shutil.copytree('qc', AT + '/qc'); os.mkdir(AT + '/target')
change('qx/build.qc', lambda t: t.replace('(kinds-told)', ''))  # a mark is no number of the language
run(os.path.abspath('target/qx'), 'qx/main.qc', 'target/qx', check=True)
for f in files: change(f, lambda t: marked(t, f))
assert len(marks) <= ROOM, 'too many marks: name fewer files'
change('core/rows.qc', lambda t: t + f'''
(given MARKS {ROOM})
(def (cover-if k c) (do (store1 (+ MARKS k) (& c 1) 1) c))
(def (marks-told x) (let (to (sys 2 (+ "{AT}/marks\\0" 8) 1089 0x1b6)) (do (sys 1 to MARKS {ROOM}) (sys 3 to) x)))
''')
change('quench/main.qc', lambda t: t.replace('(other (quench args)) (quench args)', '(other (marks-told (quench args))) (marks-told (quench args))'))
run('target/qx', 'quench/linux.qc', 'target/quench', check=True)
def one(job):
    try: run('target/quench', *job, stdin=-3, stdout=-3, stderr=-3, timeout=50)
    except subprocess.TimeoutExpired: pass
with ThreadPoolExecutor(os.cpu_count()) as all_: list(all_.map(one, [a for i, p in enumerate(programs) for a in (['aot', p, f'target/{i}'], [p, '2'])]))
with open(AT + '/marks', 'rb') as f: seen = f.read()
print(f'{len(seen) // ROOM} of {2 * len(programs)} runs told their marks')
for k, what in enumerate(marks):
    if not any(seen[k::ROOM]): print(what)
