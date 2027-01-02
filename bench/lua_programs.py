"""Seeded, finite Lua workloads for bench/against."""

import random

import lua_pressure

PROFILED = ("v2", "portable")
GENERATORS = ("v1", *PROFILED)


def legacy(seed):
    """Keep every loop finite, its state observable and its integer operands small."""
    r = random.Random(seed)
    initial, factor = r.randrange(1, 17), r.randrange(3, 32, 2)
    sign, modulus = r.choice("+-"), r.choice([31, 127, 997, 1021, 65521])
    expr = f"(x * {factor} {sign} i)"
    header = f"local x = {initial}\n"
    family = seed % 10
    if family == 0:
        body = f"x = {expr} % {modulus}"
    else:
        for _ in range(r.randrange(1, 4)):
            op = r.choice(["+", "-", "~", "*", "//", ">>", "<<"])
            expr = f"({expr} {op} {r.randrange(1, 8)})"
        step = f"({expr} & 65535)"
        if family == 1:
            body = f"x = {step}"
        elif family == 2:
            body = f"if (x & {1 << r.randrange(5)}) == 0 then x = {step} else x = (i ~ x) & 65535 end"
        elif family == 3:
            header += f"local function nextValue(x, i) return {step} end\n"
            body = "x = nextValue(x, i)"
        elif family == 4:
            header += "local t = {1, 2, 3, 4}\n"
            body = f"local k = 1 + (i & 3)\n  x = ({step} + t[k]) & 65535\n  t[k] = x"
        elif family == 5:
            header += f"local y = {modulus}\n"
            body = f"x, y = ({step} ~ y) & 65535, x"
        elif family == 6:
            body = f"x = {step}"
            return (header + "local i, n = 1, tonumber(arg[1])\nwhile i <= n do\n  "
                    + body + "\n  i = i + 1\nend\nprint(x)\n")
        elif family == 7:
            header += f"local function update(i) x = {step} end\n"
            body = "update(i)"
        elif family == 8:
            header += f"local t = {{a = {factor}, b = {modulus}}}\n"
            body = f"t.a, t.b = t.b, {step}\n  x = (t.a + t.b) & 65535"
        else:
            body = f"x = math.floor(({step} + (x % {modulus})) * 0.5)"
    return header + f"for i = 1, tonumber(arg[1]) do\n  {body}\nend\nprint(x)\n"


# (generated functions, statements per function, live array cells)
SIZES = {"small": (0, 0, 0), "medium": (2, 4, 256),
         "large": (12, 16, 16384), "huge": (32, 32, 262144)}
LOOPS = {
    "for": ("for i = 1, n do", "end"),
    "reverse": ("for i = n, 1, -1 do", "end"),
    "while": ("local i = 0\nwhile i < n do\n  i = i + 1", "end"),
    "repeat": ("local i = 0\nrepeat\n  i = i + 1", "until i >= n"),
}
# Each fragment owns its setup, consumes x and i, and leaves an integer in x.
# No undefined traversal order, non-integral bit operands or unbounded recursion.
SIMPLE = {
    "integer": ("", ""),
    "branch": ("", "if x < 8192 then x = x + i else x = x ~ (i >> 1) end"),
    "float": ("", "x = math.floor(math.sqrt(x + 0.25) * 97.5)"),
    "division": ("", "x = (x - 12345) // -7 + (i % 127)"),
    "parallel": ("local y = 11", "x, y = x ~ y, x"),
    "record": ("local t = {a=7, b=0}", "t.a, t.b = t.b, x\nx = t.a + t.b"),
    "short-circuit": ("", "x = (x & 1 == 0 and x + 3) or (x - i)"),
    "wrap": ("", "x = ((math.maxinteger + x) >> 31) ~ x"),
}
COMPLEX = {
    "closure": ("local function counter(s) return function(v) s = (s+v)%997 return s end end\n"
                "local add = counter(3)", "local a = add(x)\nx = a + add(i)"),
    "recursion": ("local function fold(v,d)\n  if d == 0 then return v end\n"
                  "  return fold(v ~ (v >> d),d-1)\nend", "x = fold(x, 2 + (i & 3))"),
    "varargs": ("local function rotate(a,...) return select('#',...),select(2,...),a end",
                "local count, b, a = rotate(x,nil,i)\nx = a + b + count"),
    "metatable": ("local obj = setmetatable({v=3}, {__add=function(a,b) return a.v+b end})",
                  "x = obj + x\nobj.v = x % 997"),
    "iterator": ("local function step(last,k) if k < last then return k+1,k*k end end",
                 "for k,v in step, 2+(x & 3), 0 do x = x ~ (v+i*k) end"),
    "errors": ("local function check(v) if v & 15 == 0 then error(v,0) end return v+1 end",
               "local ok,v = pcall(check,x)\nx = ok and v or v // 2"),
    "coroutine": ("local co = coroutine.wrap(function(v)\n  for j=1,n do\n"
                  "    v = coroutine.yield((v+j) % 65521)\n  end\nend)", "x = co(x)"),
    "pattern": ("", "local s = 'id=' .. x .. ';'\nx = tonumber(s:match('=(%-?%d+)')) + #s"),
    "utf8": ("", "local s = utf8.char(128 + (x & 1023))\nx = utf8.codepoint(s) * #s"),
    "binary": ("", "local s = string.pack('<I2',x & 65535)\nx = string.unpack('>I2',s)"),
    "sort": ("", "local a = {x,i % 997, x // 2, x % 31}\ntable.sort(a)\nx = a[2]+a[4]"),
    "graph": ("local nodes = {{2,3},{3,1},{1,2}}\nlocal pos = 1",
              "for j=1,4 do pos = nodes[pos][1+(x & 1)] x = (x >> 1) + pos*i end"),
    "hash": ("local map = {}", "local key = 'k' .. (i % 79)\n"
             "x = (map[key] or 0) ~ x\nmap[key] = x"),
    "method": ("local acc = {v=5}\nfunction acc:put(z) self.v=(self.v+z)%257 return self.v end",
               "x = x ~ acc:put(i+x)"),
    "environment": ("local function eval(v) local _ENV = {bias=13} return v + bias end",
                    "x = eval(x)"),
    "allocation": ("local ring = {}", "local j = 1+(i & 127)\nlocal prev = ring[j]\n"
                   "ring[j] = {value=x, index=i}\nif prev then x = x ~ (prev.value+prev.index) end"),
}
# Stateful workloads compose with the smaller fragments above.
APPLICATIONS = {
    "word-count": ("""local counts = {}
local rows = {"red blue red", "amber, red", "green: blue", "red green blue"}""",
                   """local line = rows[1+(x {four})]
for word in line:gmatch("%a+") do
  counts[word] = (counts[word] or 0) + 1
  x = x + counts[word] * #word
end"""),
    "queue": ("""local first = {name='start', price=1}
local last = first""",
              """last.next = {name='order' .. i, price=x}
last = last.next
if i > 16 then
  x = x + first.price * #first.name
  first = first.next
end"""),
    "tree": ("""local function build(depth, key)
  if depth == 0 then return {key=key} end
  return {left=build(depth-1,key*2), right=build(depth-1,key*2+1)}
end
local tree = build(5,1)""",
             """local node = tree
while not node.key do
  node = x {two} == 0 and node.left or node.right
  x = {half}
end
node.key = (node.key+x) % 65521
x = node.key"""),
    "csv": ("""local records = {"Ada,3,A", "Eve,21,B", "Ed,55,C"}
local function render(name, value, id)
  return id .. ':' .. name:lower() .. ':' .. (tonumber(value)*2)
end""",
            """local row = records[1+(x % #records)]
local result = row:gsub("(%a+),(%d+),(%a)", render)
x = x + result:byte(1) * #result"""),
}
STRESS = {
    "dynamic-load": ("local chunk = assert(load('return (...) + bias', '=step', 't', {bias=13}))",
                     "x = chunk(x)"),
}
LUA54 = {
    "close": ("""local sum = 0
local mt = {__close=function(v) sum = (sum + v.x) % 997 end}""",
              """do
  local item <close> = setmetatable({x=x}, mt)
end
x = x + sum"""),
    "coroutine-close": ("""local function suspend(v)
  coroutine.yield(v % 127)
end""",
                        """local thread = coroutine.create(suspend)
local ok, result = coroutine.resume(thread, x)
assert(ok and coroutine.close(thread))
x = x + result"""),
}
INTERACTIONS = {
    "dispatch": ("""local function reducer(scale)
  local total = 0
  return function(v)
    if v & 1 == 0 then total = total + v else total = total * scale - v end
    total = total % 65521
    return total
  end
end
local filters = {reducer(3), reducer(7)}""", "x = filters[1+(x & 1)](x+i)"),
    "pipeline": ("""local history = {}
local function replay(v, index)
  for offset=1,3 do
    local last = history[(index-offset) & 7]
    if last and last.value < v then v = filters[last.channel](v ~ last.value) end
  end
  history[index & 7] = {channel=1+(v & 1), value=v}
  return v
end""", "x = replay(x, i)"),
}
FRAGMENTS = {**INTERACTIONS, **SIMPLE, **COMPLEX, **APPLICATIONS, **STRESS, **LUA54}
LEGACY = ("modulo", "integer", "branch", "call", "array", "parallel", "while",
          "capture", "record", "float")


# Source/working set size and composition vary independently.
APP_SIZES = {
    "XS": (0, 0, 0), "S": (1, 4, 64), "M": (2, 8, 256),
    "L": (4, 16, 1024), "XL": SIZES["large"], "XXL": (16, 32, 65536),
    "XXXL": SIZES["huge"],
}
LEVELS = tuple(APP_SIZES)
MATRIX_SIZE = len(LEVELS) ** 2
ALIASES = {"small": "XS", "medium": "M", "large": "XL", "huge": "XXXL",
           "simple": "XS", "complex": "XXXL"}


def app_case(seed, size, complexity, portable=False):
    """Visit each selected cell once per cycle, varying its contents by seed."""
    index = seed
    size, complexity = ALIASES.get(size, size), ALIASES.get(complexity, complexity)
    if size == "auto":
        index, slot = divmod(index, len(LEVELS))
        size = LEVELS[slot]
    if complexity == "auto":
        complexity = LEVELS[index % len(LEVELS)]
    count, length, cells = APP_SIZES[size]
    depth = LEVELS.index(complexity)
    r = random.Random(seed)
    if portable:
        # Common Lua 5.1–5.5 syntax and library. Keep the same independent
        # size axis and add one live fragment at each complexity level.
        features = [r.choice(("integer", "float", "record"))]
        features += r.sample(tuple(APPLICATIONS), (depth + 1) // 2)
        features += r.sample(("closure", "varargs", "metatable", "coroutine", "pattern"), depth // 2)
    else:
        features = [r.choice(tuple(SIMPLE))]
        if depth:
            features.append(r.choice(tuple(APPLICATIONS)))
            features.extend(r.sample(tuple(COMPLEX), min(2, depth-1)))
        if depth >= 4:
            features.append("dispatch")
        if depth >= 5:
            features.append(r.choice(tuple(LUA54)))
        if depth == 6:
            features.append("pipeline")
        features.append("const")
    return dict(suite="apps", size=size, complexity=complexity,
                features=features, loop=r.choice(tuple(LOOPS)),
                cells=cells, functions=count, statements_per_function=length,
                corpus_bytes=0)


def coverage(seed, suite="legacy", size="auto", complexity="auto", generator="v1", pressure="auto"):
    if generator not in GENERATORS or (generator in PROFILED and suite != "apps"):
        raise ValueError("v2 and portable require the apps suite")
    if generator not in PROFILED and pressure != "auto":
        raise ValueError("custom pressure requires v2 or portable")
    if suite == "apps":
        case = app_case(seed, size, complexity, generator == "portable")
        case["generator"] = generator
        if generator in PROFILED:
            case["pressure"] = lua_pressure.profile(seed, pressure)
        return case
    if suite == "legacy":
        return dict(suite=suite, size="small", complexity="simple",
                    features=[LEGACY[seed % 10]], loop="while" if seed % 10 == 6 else "for",
                    cells=4 if seed % 10 == 4 else 0, functions=int(seed % 10 in (3, 7)),
                    statements_per_function=0, corpus_bytes=0)
    # Enumerate the selected cross product before rotating the primary fragment.
    index = seed
    if size == "auto":
        index, slot = divmod(index, len(SIZES))
        size = tuple(SIZES)[slot]
    if complexity == "auto":
        index, slot = divmod(index, 2)
        complexity = ("simple", "complex")[slot]
    functions, length, cells = SIZES[size]
    if suite == "stress":
        functions, length, _ = SIZES["huge"]
    features = [tuple(SIMPLE)[index % len(SIMPLE)]]
    if complexity == "complex":
        primaries = tuple(COMPLEX) + tuple(APPLICATIONS)
        if suite == "stress":
            primaries += tuple(STRESS)
        primary = primaries[index % len(primaries)]
        features.append(primary)
        choices = [key for key in COMPLEX if key != primary]
        features.extend(random.Random(seed).sample(choices, 1 + seed % 2))
    if suite == "lua54":
        features.append("const")
        if complexity == "complex":
            features.append(tuple(LUA54)[index % len(LUA54)])
    return dict(suite=suite, size=size, complexity=complexity, features=features,
                loop=random.Random(seed).choice(tuple(LOOPS)), cells=cells, functions=functions,
                statements_per_function=length, corpus_bytes=262144 if suite == "stress" else 0)


def recommended_rounds(seed, suite="legacy", size="auto", complexity="auto", generator="v1", pressure="auto"):
    return rounds_for(coverage(seed, suite, size, complexity, generator, pressure))


def rounds_for(case):
    count, length = case["functions"], case["statements_per_function"]
    weight = 10 * LEVELS.index(case["complexity"]) if case["suite"] == "apps" else (
        32 if case["complexity"] == "complex" else 0)
    if "pressure" in case:
        # Budget for scheduler, graph traffic, and the extra CPU loop together.
        return 5_000_000 // (40 + count * length + weight + case["pressure"]["ticks"])
    return 2_000_000 // (1 + count * length + weight)


def program(seed, suite="legacy", size="auto", complexity="auto", generator="v1", pressure="auto"):
    return render(seed, coverage(seed, suite, size, complexity, generator, pressure))


def render(seed, case):
    suite = case["suite"]
    if suite == "legacy":
        return legacy(seed)
    r = random.Random(seed)
    count, length, cells = case["functions"], case["statements_per_function"], case["cells"]
    portable = case.get("generator") == "portable"
    mask, combine = lua_pressure.arithmetic(portable)
    attr = " <const>" if suite in ("lua54", "apps") and not portable else ""
    head = [f"local n{attr} = tonumber(arg[1])", f"local x = {r.randrange(1, 65536)}",
            "if n <= 0 then print(x) return end"]
    body = []
    profile = case.get("pressure")
    if profile:
        import lua_grammar
        syntax = () if portable else lua_grammar.fragment(seed)
        head[-1:] = [lua_pressure.launch(seed, profile, portable), *syntax,
                     "if n == 0 then print(x) return end", lua_pressure.graph(profile, portable)]
    if case["corpus_bytes"]:
        corpus = "".join(r.choices("abcdefghijklmnopqrstuvwxyz0123456789 ", k=case["corpus_bytes"]))
        head += [f"local corpus = [[{corpus}]]",
                 "for j=1,#corpus do x = ((x * 31) ~ corpus:byte(j)) & 65535 end"]
    if cells:
        head += ["local data = {}", f"for j=1,{cells} do data[j] = (j * x) % 65521 end"]
        index = lua_pressure.residue(cells, portable)
        body += [f"local k = 1 + ((i*7919+x) {index})", f"x = x {combine} data[k]"]
    if profile:
        # The pre-work run materializes the same tables, but dispatches no events.
        data = " + data[1]" if cells else ""
        head.append(f"if n < 0 then print((x + weights[node] + links[node]{data}) {mask}) return end")
        if profile["placement"] == "before-stages":
            head.append(lua_pressure.schedule(profile, portable))
    # Straight-line transforms make size independent of control-flow complexity.
    # Even a one-trip case runs every generated function and consumes its result.
    stages = []
    for j in range(count):
        head.append(f"local function stage{j}(x,i)")
        for _ in range(length):
            op = r.choice("+-" if portable else ["+", "-", "~"])
            head.append(f"  x = ((x * {r.randrange(3, 256, 2)} {op} {r.randrange(65536)}) {combine} i) {mask}")
        head.extend(["  return x", "end"])
        stages.append(f"  x = stage{j}(x,i)")
    if stages:
        # Run the numeric pass before dynamic calls. Inlining all stages into
        # a loop carrying arbitrary metamethod results can exceed mix's row limit.
        head.extend(["for i = 1, n do", *stages, "end"])
    if profile and profile["placement"] == "after-stages":
        head.append(lua_pressure.schedule(profile, portable))
    expr = f"(x * {r.randrange(3, 32, 2)} + i)"
    for _ in range(r.randint(1, 4)):
        op = r.choice("+-*%" if portable else ["+", "-", "~", "//", "%", ">>", "<<", "|"])
        expr = f"({expr} {op} {r.randrange(1, 32)})"
    body.append(f"x = (x + i + {expr}) {mask}")
    for name in case["features"]:
        if name == "const":
            continue
        setup, code = FRAGMENTS[name]
        if name in ("word-count", "tree"):
            code = code.format(four=lua_pressure.residue(4, portable), two=lua_pressure.residue(2, portable),
                               half="math.floor(x / 2)" if portable else "x >> 1")
        if setup:
            head.append(setup)
        if code:
            body.extend(code.splitlines())
    body.append(f"x = x {mask}")
    if cells:
        body.append("data[k] = x")
    start, stop = LOOPS[case["loop"]]
    tail = [lua_pressure.schedule(profile, portable)] if profile and profile["placement"] == "after-app" else []
    return "\n".join([*head, start, *("  " + line for line in body), stop, *tail, "print(x)", ""])
