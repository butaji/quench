"""Reproducible, independent resource ranges for version 2 of the Lua apps."""

import random

# 49 and 8 are coprime, so each size/complexity cell visits every setting
# in eight consecutive matrices. No prior timings influence these settings.
BANDS = ("LLL", "HHL", "LHH", "HLH", "LLH", "LHL", "HHH", "HLL")

# Axis, low range, high range. Draw order is part of the seeded corpus.
RANGES = {
    'records': (0, (3, 23), (600, 1400)),
    'nodes': (1, (32, 256), (164000, 320000)),
    'retained': (1, (3, 24), (128, 1024)),
    'burst': (1, (1, 2), (3, 9)),
    'interval': (1, (64, 256), (8, 48)),
    'ticks': (2, (1, 4), (48, 160)),
}


def profile(seed, band="auto"):
    default = BANDS[seed % len(BANDS)]
    if band == "auto":
        band = default
    if band not in BANDS:
        raise ValueError("unknown pressure band")
    r = random.Random(f"apps-v2/profile/{seed}")
    draws = {}
    for name, (axis, low, high) in RANGES.items():
        # Always consume the original draw so switching one axis leaves the rest unchanged.
        bounds = {"L": low, "H": high}
        draws[name] = r.randint(*bounds[default[axis]])
        if default[axis] != band[axis]:
            draws[name] = random.Random(f"apps-v2/{name}/{seed}").randint(*bounds[band[axis]])
    return dict(band=band, **draws,
                step=r.randrange(3, 1024, 2), factor=r.randrange(3, 256, 2),
                distribution=r.choice(("uniform", "clustered", "skewed")),
                placement=r.choice(("before-stages", "after-stages", "after-app")),
                motifs={"JetStream": r.choice(("parse-fields", "decode-runs")),
                        "AWFY": r.choice(("sparse-walk", "constraint-update", "particle-step")),
                        "V8-v7": r.choice(("priority-dispatch", "rotate-dispatch", "promote-task"))})


def residue(modulus, portable):
    """The nonnegative residue modulo a power of two."""
    return f"% {modulus}" if portable else f"& {modulus-1}"


def arithmetic(portable):
    # Use only exact, bounded integer arithmetic on number-only runtimes.
    return residue(65536, portable), "+" if portable else "~"


def launch(seed, p, portable=False):
    """Decode wire records and serialize a summary before launch completes."""
    mask, combine = arithmetic(portable)
    r = random.Random(f"apps-v2/wire/{seed}")
    def sample(i):
        if p["distribution"] == "skewed":
            return r.randrange(1000 if r.randrange(8) == 0 else 10)
        if p["distribution"] == "clustered":
            return ((i // 8) * 37 + r.randrange(8)) % 1000
        return r.randrange(1000)

    if p["motifs"]["JetStream"] == "parse-fields":
        wire = ''.join(f"{sample(i)},{sample(i)};" for i in range(p["records"]))
        decode = f"""local v = 0
  for j=1,#wire do
    local c = wire:byte(j)
    if c >= 48 and c <= 57 then
      v = v*10+c-48
    else
      fields = (fields*{p['factor']} + v + c) {mask}
      if c == 59 then x = (x {combine} fields) {mask} end
      v = 0
    end
  end"""
    else:
        wire = ''.join(f"{chr(65+sample(i)%26)}{r.randrange(1,10)}" for i in range(p["records"]))
        decode = f"""for j=1,#wire,2 do
    local c = wire:byte(j)
    for k=1,wire:byte(j+1)-48 do
      fields = (fields*{p['factor']} + c) {mask}
    end
    x = (x + fields) {mask}
  end"""
    return f"""do
  local wire = "{wire}"
  local fields = tonumber(arg[2] or "{r.randrange(1,65536)}")
  {decode}
  local summary = fields .. ":" .. x
  x = (x + fields + #summary * summary:byte(1)) {mask}
end"""


def graph(p, portable=False):
    """Two arrays encode a sparse graph, live across the application work."""
    mask, _ = arithmetic(portable)
    edge = {"uniform": f"j*{p['step']} + x",
            "clustered": f"j + (x {residue(32, portable)})",
            "skewed": "math.floor(j / 2) + x" if portable else "j // 2 + x"}[p["distribution"]]
    return f"""local links, weights, tickets = {{}}, {{}}, {{}}
local node = 1 + x % {p['nodes']}
for j=1,{p['nodes']} do
  links[j] = 1 + ({edge}) % {p['nodes']}
  weights[j] = (j*{p['factor']} + x) {mask}
end"""


def schedule(p, portable=False):
    """Traverse the graph and dispatch bursts through a bounded moving window."""
    mask, combine = arithmetic(portable)
    byte = residue(256, portable)
    rule = p["motifs"]["AWFY"]
    if rule == "constraint-update":
        delta = "math.floor((goal - score) / 3)" if portable else "((goal - score) // 3)"
        evolve = f"score = (score + {delta} + tick) {mask}"
        update = f"weights[nextNode] = (weights[node] + score) {mask}"
    elif rule == "particle-step":
        drag = "math.floor(score / 512)" if portable else "(score >> 9)"
        evolve = f"velocity = (velocity + tick - {drag}) {byte}\n      score = (score + velocity) {mask}"
        update = "links[node] = 1 + (nextNode + velocity) % " + str(p["nodes"])
    else:
        evolve = f"score = ((score * {p['factor']} + tick) {combine} j) {mask}"
        update = f"weights[node] = (weights[nextNode] {combine} score) {mask}"
    policy = p["motifs"]["V8-v7"]
    index = "turn" if policy == "rotate-dispatch" else "score + turn"
    promote = ""
    if policy == "promote-task":
        promote = "tickets[slot] = tickets[1]\n        slot = 1"
    return f"""do
  local turn, velocity = 0, x {byte}
  for j=1,n do
    local nextNode = links[node]
    local goal = weights[nextNode]
    local score = (goal + x + j) {mask}
    for tick=1,{p['ticks']} do
      {evolve}
    end
    {update}
    if (j-1) % {p['interval']} == 0 then
      for q=1,{p['burst']} do
        turn = turn + 1
        local slot = 1 + ({index}) % {p['retained']}
        local prior = tickets[slot]
        if prior then score = (score + prior[1] + prior[2]) {mask} end
        {promote}
        tickets[slot] = {{node, score}}
      end
    end
    node = 1 + (nextNode + score) % {p['nodes']}
    x = (score + weights[node]) {mask}
  end
  for j=1,{p['retained']} do
    local ticket = tickets[j]
    if ticket then x = (x + ticket[1] + ticket[2]) {mask} end
  end
end"""
