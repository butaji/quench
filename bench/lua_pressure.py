"""Reproducible, independent resource ranges for version 2 of the Lua apps."""

import random

# 49 and 8 are coprime, so each size/complexity cell visits every setting
# in eight consecutive matrices. No prior timings influence these settings.
BANDS = ("LLL", "HHL", "LHH", "HLH", "LLH", "LHL", "HHH", "HLL")


def profile(seed, band="auto"):
    if band == "auto":
        band = BANDS[seed % len(BANDS)]
    if band not in BANDS:
        raise ValueError("unknown pressure band")
    default = BANDS[seed % len(BANDS)]
    r = random.Random(f"apps-v2/profile/{seed}")

    def draw(axis, name, low, high):
        # Keep every unrelated choice fixed when varying one resource.
        bounds = {"L": low, "H": high}
        value = r.randint(*bounds[default[axis]])
        if default[axis] == band[axis]:
            return value
        return random.Random(f"apps-v2/{name}/{seed}").randint(*bounds[band[axis]])

    return dict(band=band,
                records=draw(0, "records", (3, 23), (600, 1400)),
                nodes=draw(1, "nodes", (32, 256), (164000, 320000)),
                retained=draw(1, "retained", (3, 24), (128, 1024)),
                burst=draw(1, "burst", (1, 2), (3, 9)),
                interval=draw(1, "interval", (64, 256), (8, 48)),
                ticks=draw(2, "ticks", (1, 4), (48, 160)),
                step=r.randrange(3, 1024, 2), factor=r.randrange(3, 256, 2),
                distribution=r.choice(("uniform", "clustered", "skewed")),
                placement=r.choice(("before-stages", "after-stages", "after-app")),
                motifs={"JetStream": r.choice(("parse-fields", "decode-runs")),
                        "AWFY": r.choice(("sparse-walk", "constraint-update", "particle-step")),
                        "V8-v7": r.choice(("priority-dispatch", "rotate-dispatch", "promote-task"))})


def launch(seed, p):
    """Decode wire records and serialize a summary before launch completes."""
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
      fields = (fields*{p['factor']} + v + c) & 65535
      if c == 59 then x = (x ~ fields) & 65535 end
      v = 0
    end
  end"""
    else:
        wire = ''.join(f"{chr(65+sample(i)%26)}{r.randrange(1,10)}" for i in range(p["records"]))
        decode = f"""for j=1,#wire,2 do
    local c = wire:byte(j)
    for k=1,wire:byte(j+1)-48 do
      fields = (fields*{p['factor']} + c) & 65535
    end
    x = (x + fields) & 65535
  end"""
    return f"""do
  local wire = "{wire}"
  local fields = tonumber(arg[2] or "{r.randrange(1,65536)}")
  {decode}
  local summary = fields .. ":" .. x
  x = (x + fields + #summary * summary:byte(1)) & 65535
end"""


def graph(p):
    """Two arrays encode a sparse graph, live across the application work."""
    edge = {"uniform": f"j*{p['step']} + x", "clustered": "j + (x & 31)",
            "skewed": "j // 2 + x"}[p["distribution"]]
    return f"""local links, weights, tickets = {{}}, {{}}, {{}}
local node = 1 + x % {p['nodes']}
for j=1,{p['nodes']} do
  links[j] = 1 + ({edge}) % {p['nodes']}
  weights[j] = (j*{p['factor']} + x) & 65535
end"""


def schedule(p):
    """Traverse the graph and dispatch bursts through a bounded moving window."""
    rule = p["motifs"]["AWFY"]
    if rule == "constraint-update":
        evolve = "score = (score + ((goal - score) // 3) + tick) & 65535"
        update = "weights[nextNode] = (weights[node] + score) & 65535"
    elif rule == "particle-step":
        evolve = "velocity = (velocity + tick - (score >> 9)) & 255\n      score = (score + velocity) & 65535"
        update = "links[node] = 1 + (nextNode + velocity) % " + str(p["nodes"])
    else:
        evolve = f"score = ((score * {p['factor']} + tick) ~ j) & 65535"
        update = "weights[node] = (weights[nextNode] ~ score) & 65535"
    policy = p["motifs"]["V8-v7"]
    index = "turn" if policy == "rotate-dispatch" else "score + turn"
    promote = ""
    if policy == "promote-task":
        promote = "tickets[slot] = tickets[1]\n        slot = 1"
    return f"""do
  local turn, velocity = 0, x & 255
  for j=1,n do
    local nextNode = links[node]
    local goal = weights[nextNode]
    local score = (goal + x + j) & 65535
    for tick=1,{p['ticks']} do
      {evolve}
    end
    {update}
    if (j-1) % {p['interval']} == 0 then
      for q=1,{p['burst']} do
        turn = turn + 1
        local slot = 1 + ({index}) % {p['retained']}
        local prior = tickets[slot]
        if prior then score = (score + prior[1] + prior[2]) & 65535 end
        {promote}
        tickets[slot] = {{node, score}}
      end
    end
    node = 1 + (nextNode + score) % {p['nodes']}
    x = (score + weights[node]) & 65535
  end
  for j=1,{p['retained']} do
    local ticket = tickets[j]
    if ticket then x = (x + ticket[1] + ticket[2]) & 65535 end
  end
end"""
