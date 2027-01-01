#!/usr/bin/env python3
"""Random Lua programs the way people build them: functions in modules that call one another, classes, data that stays from round to round.

benches/apps.py SIZE COMPLEXITY SEED        prints one; XS S M L XL XXL XXXL for both, and the same arguments give the same program
benches/apps.py --board [--seed S] [--sizes XS,S] [--levels XS,S]
                                            finishes them with quench and through LLVM (llvm.py) and compares speed, memory and start: at most 0.5, 0.75 and 0.75
                                            are wanted. What both print must be what the definition (--no-jit) does

- SIZE is how much there is: how many functions and classes, each with a body of its own.
- COMPLEXITY is what a program is made of, each level has all of those below it: numbers in loops; branches, lists and calls; records and text; classes with methods, and
  closures; maps, inheritance and text that is built; recursion, trees, sorting, several results and metatables; coroutines, errors and patterns.
  With it grow how deep blocks and expressions are nested.
- PIECES of all programs of AWFY stand between, and all forms of the grammar come: `apps.py --covers` names those that no program has.
- The argument of a program is how many rounds it runs. All that a round works out goes into the sums that are printed at the end, so none of it is idle.
  With 0 rounds it only makes its data: that is its start.
- What a round costs is estimated while it is written: a call goes only where there is room for it, so no program runs away.
"""
import argparse
import os
import random
import statistics
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import llvm

ROOT = Path(__file__).resolve().parent.parent
HERE = ROOT / "target/apps"
NOWHERE = os.open(os.devnull, os.O_WRONLY)

LEVELS = ["XS", "S", "M", "L", "XL", "XXL", "XXXL"]
FUNCTIONS = dict(zip(LEVELS, [1, 3, 8, 20, 50, 120, 300]))
CLASSES = dict(zip(LEVELS, [1, 1, 2, 4, 8, 16, 32]))        # from complexity L on
ROOM = 400                  # steps that one function may take
IN_MODULE = 10              # functions

# Expressions by kind: the complexity that has them, and the text. {i} {f} {b} {s} are values of a kind, {c} is a small number, {^} the same list again.
WAYS = {
    "i": [(0, "({i} + {i})"), (0, "({i} - {i})"), (0, "({i} * {c})"), (0, "({i} // {c})"), (0, "({i} % {c})"), (0, "({i} & {i})"), (0, "({i} ~ {i})"), (0, "({i} >> 2)"), (0, "({i} | {c})"), (0, "(~{i} & 0xffff)"), (0, "(-{i})"), (0, "({i} << {c} % 8)"), (0, "0x7F"),
          (1, "math.max({i}, {i})"),
          (1, "{L}[{i} % #{^} + 1]"), (1, "#{L}"), (1, "({b} and {i} or {i})"), (1, "{call:i}"), (2, "#{s}"), (2, "{s}:byte(1)"), (2, "{R}.n"), (2, "{R}.m"), (3, "{obj:i}"), (3, "{K}({i})"),
          (4, "({M}[{s}] or {i})"), (5, "select('#', {i}, {i})"), (6, "(tonumber({s}:match('%d+')) or {i})"),
          (1, "math.floor(math.min(math.max(-999.0, {f}), 999.0))"), (3, "(function(c) return c + {i} end)({i})"), (5, "(function(...) local p, q = ... return p - q end)({i}, {i}, 1)"), (5, "(function(...) return #{{...}} + select('#', ...) end)({s}, {i})"),
          (5, "math.max(divided({i}, {c}))"), (5, "(divided({i}, {c}))"), (4, "#{{{i}, {i}; n = {i}, [0.5] = 1, }}"), (4, "({{[0] = {i}, {i}}})[{i} % 2]"),
          (2, "#'{c}'"), (4, "(rawget({M}, {s}) or 0)"), (6, "string.byte(('%5d'):format({c}), 5)"), (6, "(load 'return ...')({i})")],
    "f": [(0, "({f} + {f})"), (0, "({f} - {f})"), (0, "({f} * {f})"), (0, "({f} / {c})"), (0, "({i} * 0.5)"), (0, "(-{f})"), (0, "{c}e-1"), (0, "({i} % 1000 / {c})"), (0, "0x.8p1"), (1, "({f} % 10.0) ^ 2"), (1, "({f} // 1)"), (1, "math.sqrt(math.abs({f}))"), (1, "{F}[{i} % #{^} + 1]"), (1, "math.min({f}, {f})"),
          (1, "{call:f}"), (2, "{R}.x"), (2, "{R}.y"), (3, "{obj:f}")],
    "b": [(0, "{i} < {i}"), (0, "{f} > {f}"), (0, "{i} % {c} == 0"), (0, "{i} ~= {i}"), (0, "{i} <= {i}"), (0, "{f} >= {f}"), (1, "({b} or {b})"), (1, "true"), (1, "false"), (1, "(nil == {i})"), (1, "({b} and {i} > {c})"), (1, "not ({i} == {i})"), (2, "{s} == {s}"), (2, "{s} < {s}"), (4, "{M}[{s}] ~= nil")],
    "s": [(2, "WORDS[{i} % #WORDS + 1]"), (2, "{R}.name"), (4, "({s} .. {i} % 10)"), (4, "{s}:sub(1, 3)"), (4, "{s}:upper()"), (5, "tostring({i} % 100)"), (5, "string.format('%d-%s', {i} % 50, {s})"),
          (6, "({s}:gsub('a', 'o'))"),
          (2, "('tab\\t\\65\\x41\\u{{48}}\\z\n  end\\\\')"), (2, "([[long ]])"), (2, "([=[a ]] b]=])"), (2, "(\"it's\\n\")"), (4, "({s} .. {s}):rep({c} % 3 + 1)")],
}
# Statements. $B is a block, = a name of a kind that may be written, NAME a new name, SMALL how often a loop goes round, which is known or not.
DOES = [
    (0, "{=i} = {i} % 1000003"), (0, "{=i} = ({i} + {i}) & 0xffff"), (0, "{=f} = {f} * 0.5 + {f} * 0.25"), (0, "{=f} = {f} % 100.0"), (0, "for NAME:i = 1, SMALL do\n$B\nend"),
    (0, "if {b} then\n$B\nend"), (1, "if {b} then\n$B\nelse\n$B\nend"), (1, "{L}[{i} % #{^} + 1] = {i} & 0xffff"), (1, "{F}[{i} % #{^} + 1] = {f} * 0.5"), (1, "for NAME:n = 1, #{L} do\n$B\nend"),
    (1, "local NAME:i, NAME:f = {i} & 0xfff, {f} * 0.5"), (1, "local WHILE = {i} % 9\nwhile WHILE > 0 do\nWHILE = WHILE - 1\n$B\nend"),
    (1, "local NAME:L = {{}}\nfor at = 1, SMALL do NAME[at] = (at * {c} + {i}) & 0xffff end"), (2, "{R}.n = {i} & 0xffff"), (2, "{R}.x = {f} * 0.5"), (2, "{R}.m, {R}.n = {R}.n, {i} % 1009"),
    (2, "local NAME:R = {{n = {i} & 0xff, m = {c}, x = {f} * 0.5, y = 0.5, name = {s}}}"), (2, "local NAME:s = {s}"), (2, "for _, NAME:i in ipairs({L}) do\n$B\nend"),
    (3, "{obj!}"), (3, "{obj!}"), (3, "local NAME:K = function(c) return (c * {c} + {i}) & 0xffff end"), (3, "local NAME:Q = {{}}\nfor at = 1, SMALL do NAME[#NAME + 1] = {{n = at, x = at * 0.5}} end\n"
     "for _, one in ipairs(NAME) do {=i} = ({=i} + one.n * {c}) & 0xffff {=f} = {=f} * 0.5 + one.x end"),
    (4, "{M}[{s}] = {i} & 0xffff"), (4, "{M}[{s}] = ({M}[{s}] or 0) + 1"), (4, "local parts = {{}}\nfor at = 1, SMALL do parts[#parts + 1] = {s} end\n{=i} = ({=i} + #table.concat(parts, ',')) & 0xffff"),
    (4, "for _, NAME:i in pairs({M}) do {=i} = ({=i} + NAME) & 0xffffff end"),
    (5, "{=i} = ({=i} + total(grown({i} % 6, {i} & 0xff))) % 1000003"), (5, "local sorted = {{}}\nfor at = 1, SMALL do sorted[at] = {i} * at % 101 end\ntable.sort(sorted, function(p, q) return p > q end)\n{=i} = {=i} + sorted[1]"),
    (5, "local NAME:i, NAME:i = divided({i}, {c})"), (5, "local NAME:V = pair({i} & 0xff, {c}) + pair({c}, 1)\n{=i} = {=i} + NAME.p * NAME.q"),
    (6, "for NAME:i in coroutine.wrap(function() for at = 1, SMALL do coroutine.yield((at * {c}) & 0xff) end end) do\n$B\nend"),
    (6, "local fine, NAME:i = pcall(function(c) if c % 3 == 0 then error({{code = c}}) end return c * 2 end, {i})\nif not fine then NAME = NAME.code end"),
    (0, ";"), (0, "do\n$B\nend"), (0, "-- {c} of them\n{=i} = {=i} + 1 --[[ here ]]"), (0, "for NAME:i = SMALL, 1, -1 do\n$B\nend"), (0, "for NAME:i = 1, SMALL do\n$B\nif {b} then break end\nend"),
    (0, "if {b} then\n$B\nelseif {b} then\n$B\nelse\n$B\nend"), (0, "if {b} then\n$B\nelseif {b} then\n$B\nend"), (1, "for NAME:f = 0.0, 1.0, 0.25 do\n$B\nend"),
    (1, "local WHILE = 0\nrepeat\nWHILE = WHILE + 1\nlocal last = {i}\n$B\nuntil WHILE > {c} % 9 or last == 3"), (1, "for NAME:i = 1, SMALL do\nif {b} then goto LABEL end\n$B\n::LABEL::\nend"),
    (1, "local WHILE = 0\n::LABEL::\nWHILE = WHILE + 1\n{=i} = ({=i} + {i}) & 0xffff\nif WHILE < {c} % 9 then goto LABEL end"), (1, "{=i}, {=f} = {i} & 0xffff, {f} * 0.5"), (1, "local NAME:i <const> = {i} & 0xfff"),
    (1, "{L}[{i} % #{^} + 1], {=i}, {L}[1] = {i} & 0xffff, {c}, {i} & 0xff, {i}"), (1, "local one, two\none = {i} two = one\n{=i} = (two or 0) & 0xffff"), (1, "{=i} = {i} & 0xff, {i}"),
    (3, "local function LABEL(c, ...) if c <= 0 then return ... end return LABEL(c - 1, c, ...) end\n{=i} = (LABEL({c} % 5, {i}) or 0) & 0xffff"), (3, "local LABEL = function() return end\nLABEL();\n(LABEL)()"),
    (3, "local LABEL = {{inner = {{}}}}\nfunction LABEL.inner.plus(c) return c + {c} end\nfunction LABEL.inner:both(c) self.n = (self.n or 0) + c return self.n, c; end\n"
     "{=i} = (LABEL.inner.plus({i}) + LABEL.inner:both({i})) & 0xffff"), (3, "local LABEL = {{}}\nfor at = 1, SMALL do LABEL[at] = function() at = at + {c} return at end end\n{=i} = ({=i} + LABEL[1]() + LABEL[2]()) & 0xffff"),
    (4, "local LABEL = {{[{s}] = {i}, two = {c}; {i}, {i}, }}\n{=i} = (LABEL.two + LABEL[1] + #LABEL) & 0xffff"), (4, "{M}.LABEL = {i} & 0xff\n{M}.LABEL = nil"), (4, "for key, NAME:i in next, {{{i}, {i}, {i}}} do\n$B\nend"),
    (4, "local LABEL <close> = setmetatable({{}}, {{__close = function() {=i} = {=i} + {c} end}})"), (5, "local LABEL = setmetatable({{}}, {{__index = function(_, k) return k * {c} end, __call = function(_, p) return p + 1 end,"
     " __len = function() return {c} end, __lt = function() return true end, __eq = function() return true end, __concat = function() return 'joined' end, __unm = function() return {c} end}})\n"
     "{=i} = (LABEL[{c}] + LABEL({i}) + #LABEL + -LABEL + #(LABEL .. 'x') + (LABEL < LABEL and 1 or 0)) & 0xffff"),
    (5, "local LABEL = table.pack({i}, {s}, {i})\n{=i} = (LABEL.n + select(2, table.unpack({{1, {i}, 3}}))) & 0xffff"), (6, "local LABEL = {s}:gsub('%a', {{a = 'x'}})\n{=i} = {=i} + #LABEL"),
    (6, "for NAME:s in ('one two ' .. {s}):gmatch('%a+') do {=i} = ({=i} + #NAME) & 0xffff end")]
# What the programs of AWFY are made of, one piece of each, with other numbers each time. SEED is a number of the function around it, GOT takes what comes out.
PIECES = [
    (0, "local r, k, cr, ci = 0.0, 0, {f} % 1.0 - 0.5, 0.{c}\nlocal im = 0.0\nwhile k < SMALL do\nlocal z = r * r - im * im + cr\nim = 2.0 * r * im + ci\nr = z\nk = k + 1\nif r * r + im * im > 4.0 then break end\nend\nGOT = k"),     # Mandelbrot
    (1, "local flags = {{}}\nfor at = 1, SMALL * 4 do flags[at] = true end\nfor at = 2, #flags do\nif flags[at - 1] then\nGOT = GOT + 1\nlocal k = at + at\nwhile k <= #flags do flags[k - 1] = false k = k + at end\nend\nend"),     # Sieve
    (1, "local rows, maxs, mins = {{}}, {{}}, {{}}\nfor at = 1, 8 do rows[at], maxs[at], mins[at] = true, true, true end\nfor at = 9, 16 do maxs[at], mins[at] = true, true end\n"
     "local function place(c)\nfor r = 1, 8 do\nif rows[r] and maxs[c + r - 1] and mins[c - r + 8] then\nrows[r], maxs[c + r - 1], mins[c - r + 8] = false, false, false\nGOT = GOT + r\nif c == 1 + {c} % 3 or place(c + 1) then return true end\n"
     "rows[r] = true maxs[c + r - 1] = true mins[c - r + 8] = true\nend\nend\nreturn false\nend\nplace(1)"),     # Queens
    (1, "local v = {{}}\nlocal function permute(n)\nGOT = GOT + 1\nif n ~= 0 then\nlocal n1 = n - 1\npermute(n1)\nfor at = n1, 0, -1 do v[n1 + 1], v[at + 1] = v[at + 1], v[n1 + 1] permute(n1) v[n1 + 1], v[at + 1] = v[at + 1], v[n1 + 1] end\nend\nend\n"
     "for at = 1, 6 do v[at] = at * {c} end\npermute(2 + {c} % 2)\nGOT = GOT + v[2]"),     # Permute
    (2, "local piles, moved = {{}}, 0\nlocal function push(disk, pile) local top = piles[pile] if top and disk.size >= top.size then error('too big') end disk.next = top piles[pile] = disk end\n"
     "local function pop(pile) local top = piles[pile] piles[pile] = top.next top.next = nil return top end\nlocal function move(n, from, to) if n == 1 then push(pop(from), to) moved = moved + 1 return end\n"
     "local other = 6 - from - to move(n - 1, from, other) push(pop(from), to) moved = moved + 1 move(n - 1, other, to) end\nfor at = 4, 1, -1 do push({{size = at}}, 1) end\nmove(2 + {c} % 3, 1, 2)\nGOT = moved"),     # Towers
    (2, "local seed, balls = SEED & 0xffff, {{}}\nlocal function random() seed = (seed * 1309 + 13849) & 65535 return seed end\nfor at = 1, 5 do balls[at] = {{x = random() % 500, y = random() % 500, xv = random() % 300 - 150, yv = random() % 300 - 150}} end\n"
     "for _ = 1, SMALL do\nfor at = 1, #balls do\nlocal ball = balls[at]\nball.x = ball.x + ball.xv ball.y = ball.y + ball.yv\nif ball.x > 500 then ball.x = 500 ball.xv = 0 - math.abs(ball.xv) GOT = GOT + 1 end\n"
     "if ball.x < 0 then ball.x = 0 ball.xv = math.abs(ball.xv) GOT = GOT + 1 end\nif ball.y > {c} * 5 then ball.y = {c} * 5 ball.yv = -ball.yv GOT = GOT + 1 end\nend\nend"),     # Bounce
    (2, "local function list(n) if n == 0 then return nil end return {{value = n, next = list(n - 1)}} end\nlocal function shorter(a, b) while b do if not a then return true end a, b = a.next, b.next end return false end\n"
     "local function tail(a, b, c) if shorter(b, a) then return tail(tail(a.next, b, c), tail(b.next, c, a), tail(c.next, a, b)) end return c end\nlocal last = tail(list(5 + {c} % 2), list(4), list(2))\nwhile last do GOT = GOT + last.value last = last.next end"),     # List
    (2, "local bodies = {{}}\nfor at = 1, 4 do bodies[at] = {{x = at * 1.5, y = at * 0.5, z = {c} / at, vx = 0.0, vy = 0.125, vz = 0.0, mass = at * 0.25}} end\nfor _ = 1, 3 do\nfor at = 1, #bodies do\nlocal one = bodies[at]\nfor k = at + 1, #bodies do\n"
     "local two = bodies[k]\nlocal dx, dy, dz = one.x - two.x, one.y - two.y, one.z - two.z\nlocal square = dx * dx + dy * dy + dz * dz\nlocal size = 0.01 / (square * math.sqrt(square) + 1.0)\n"
     "one.vx = one.vx - dx * two.mass * size one.vy = one.vy - dy * two.mass * size one.vz = one.vz - dz * two.mass * size\ntwo.vx = two.vx + dx * one.mass * size two.vy = two.vy + dy * one.mass * size two.vz = two.vz + dz * one.mass * size\n"
     "end\nend\nfor _, one in ipairs(bodies) do one.x = one.x + 0.01 * one.vx one.y = one.y + 0.01 * one.vy one.z = one.z + 0.01 * one.vz end\nend\nGOT = bodies[1].x + bodies[2].vy < {c} and 1 or 2"),     # NBody
    (3, "local seed = SEED & 0xffff\nlocal function tree(depth) GOT = GOT + 1 if depth == 1 then seed = (seed * 1309 + 13849) & 65535 return table.pack(seed % 10) end\nlocal made = {{}} for at = 1, 4 do made[at] = tree(depth - 1) end return made end\n"
     "local all = tree(2 + {c} % 2)\nGOT = GOT + #all"),     # Storage
    (3, "local queue, held = nil, {{}}\nlocal function append(packet, to) packet.link = nil if not to then return packet end local at = to while at.link do at = at.link end at.link = packet return to end\nlocal tasks = {{\n"
     "function(work) if work then held[#held + 1] = work.datum end return 2 end, function(work) if work then work.datum = (work.datum + {c}) % 26 end return 3 end, function() return 1 end}}\n"
     "for at = 1, 3 do queue = append({{datum = at * {c}, kind = at % 2, link = nil}}, queue) end\nlocal current, left = 1, SMALL\nwhile left > 0 do\nleft = left - 1\nlocal work = queue\nif work then queue = work.link if work.kind == 1 then queue = append(work, queue) end end\n"
     "current = tasks[current](work)\nend\nfor _, datum in ipairs(held) do GOT = GOT + datum end"),     # Richards
    (3, "local Constraint, Stay, Scale = {{}}, {{}}, {{}}\nConstraint.__index, Stay.__index, Scale.__index = Constraint, Stay, Scale\nsetmetatable(Stay, Constraint) setmetatable(Scale, Constraint)\n"
     "function Constraint:satisfied() return self.strength < {c} end\nfunction Stay:execute() end\nfunction Scale:execute() self.to.value = self.from.value * {c} + 1 end\nfunction Scale:satisfied() return true end\n"
     "local variables, plan = {{}}, {{}}\nfor at = 1, 9 do variables[at] = {{value = at}} end\nfor at = 1, 8 do plan[at] = setmetatable({{from = variables[at], to = variables[at + 1], strength = at}}, at % 3 == 0 and Stay or Scale) end\n"
     "for _ = 1, 3 do for at = 1, #plan do local one = plan[at] if one:satisfied() then one:execute() end end end\nGOT = variables[9].value & 0xffff"),     # DeltaBlue
    (4, "local text, at = '[{c},[1,22],{{\"a\":' .. SEED % 100 .. ',\"bc\":[true,3]}}]', 1\nlocal value\nlocal function items(close, with)\nlocal made = {{}}\nat = at + 1\nwhile text:sub(at, at) ~= close do\n"
     "if with then local stop = text:find('\"', at + 1, true) made[text:sub(at + 1, stop - 1)] = true at = stop + 2 end\nmade[#made + 1] = value()\nif text:sub(at, at) == ',' then at = at + 1 end\nend\nat = at + 1\nreturn made\nend\n"
     "value = function()\nlocal c = text:sub(at, at)\nif c == '[' then return items(']') elseif c == '{{' then return items('}}', true) elseif c == 't' then at = at + 4 return true end\nlocal from = at\n"
     "while true do c = text:byte(at) if not c or c < 48 or c > 57 then break end at = at + 1 end\nlocal n = tonumber(text:sub(from, at - 1))\nGOT = GOT + n\nreturn n\nend\nvalue()"),     # Json
    (5, "local blocks, number, last = {{}}, {{}}, {{}}\nfor at = 1, 10 do blocks[at] = {{name = at, out = {{}}, into = {{}}}} end\nlocal function edge(a, b) local from, to = blocks[a], blocks[b] from.out[#from.out + 1] = to to.into[#to.into + 1] = from end\n"
     "for at = 1, 9 do edge(at, at + 1) if at % (2 + {c} % 3) == 0 then edge(at + 1, at - 1) end end\nlocal function visit(block, n) number[block] = n local reached = n for _, to in ipairs(block.out) do if not number[to] then reached = visit(to, reached + 1) end end last[n] = reached return reached end\n"
     "visit(blocks[1], 1)\nlocal parent = {{}}\nlocal function find(x) if parent[x] ~= x then parent[x] = find(parent[x]) end return parent[x] end\nfor _, block in ipairs(blocks) do parent[block] = block end\n"
     "for _, block in ipairs(blocks) do for _, from in ipairs(block.into) do if number[from] >= number[block] and number[from] <= last[number[block]] then parent[find(from)] = find(block) end end end\nfor _, block in ipairs(blocks) do GOT = GOT + find(block).name end"),     # Havlak
    (5, "local root, seed = nil, SEED & 0xffff\nlocal function put(node, key, value)\nif not node then return {{key = key, value = value}} end\nif key < node.key then node.left = put(node.left, key, value) elseif key > node.key then node.right = put(node.right, key, value) else node.value = value end\nreturn node\nend\n"
     "local Vector = {{}}\nVector.__index = Vector\nlocal function vector(x, y, z) return setmetatable({{x = x, y = y, z = z}}, Vector) end\nfunction Vector:plus(o) return vector(self.x + o.x, self.y + o.y, self.z + o.z) end\nfunction Vector:times(k) return vector(self.x * k, self.y * k, self.z * k) end\n"
     "function Vector:dot(o) return self.x * o.x + self.y * o.y + self.z * o.z end\nlocal at, by = vector(0.5, {c} * 0.5, 1.0), vector(0.25, -0.5, 0.125)\nfor k = 1, SMALL do seed = (seed * 1309 + 13849) & 65535 at = at:plus(by:times(0.5)) root = put(root, seed % 64, at) end\n"
     "local function walk(node) if node then walk(node.left) if node.value:dot(by) < {c} * 0.25 then GOT = GOT + node.key end walk(node.right) end end\nwalk(root)"),     # CD
]
HELPERS = """local function grown(depth, n) if depth <= 0 then return {n = n} end return {n = n, left = grown(depth - 1, n * 2 % 255), right = grown(depth - 2, n + 1)} end
local function total(tree) if not tree then return 0 end return tree.n + total(tree.left) + total(tree.right) end
local function divided(a, b) return a // b, a % b end
local Pair = {}
Pair.__index = Pair
Pair.__add = function(a, b) return setmetatable({p = a.p + b.p, q = a.q + b.q}, Pair) end
local function pair(p, q) return setmetatable({p = p, q = q}, Pair) end
"""
# What stays from round to round, by kind.
STATE = {"L": "numbers", "F": "weights", "R": "record", "M": "counts"}
FIRST = {"L": 1, "F": 1, "R": 2, "M": 4}


class App:
    def __init__(self, size, complexity, seed=1):
        self.dice = random.Random(f"{seed} {size} {complexity}")
        self.level, self.size = LEVELS.index(complexity), size
        self.functions, self.classes, self.called, self.names = [], [], set(), 0
        self.text = self.program()

    def name(self, letter):
        self.names += 1
        return f"{letter.lower()}{self.names}"

    def pick(self, ways):
        """One of those that this complexity has; what it has more than the one below comes more often."""
        ways = [(1 + 2 * (level == self.level), text) for level, text in ways if level <= self.level and self.possible(text)]
        return self.dice.choices([w[1] for w in ways], [w[0] for w in ways])[0]

    def possible(self, text):
        if "{obj" in text and not self.scope["O"]:
            return False
        return all("{" + kind + "}" not in text or self.scope[kind] for kind in "LFRMK")

    def value(self, kind, depth):
        sources = self.scope.get(kind, []) + {"i": [str(self.dice.randrange(1, 100))], "f": [str(self.dice.randrange(1, 64) / 8)], "s": ['("abc")'], "b": []}[kind]
        if kind == "b" or (depth > 0 and self.dice.random() < 0.6):
            return self.filled(self.pick(WAYS[kind]), depth - 1)
        return self.dice.choice(sources)

    def called_one(self, ways, cost_of, otherwise):
        """A call of something that is there already and for which there is room."""
        ways = [w for w in ways if self.cost + self.times * cost_of(w) <= ROOM]
        if not ways:
            return None if otherwise is None else self.value(otherwise, 0)
        one = self.dice.choice(ways[-12:])
        self.cost += self.times * cost_of(one)
        return one

    def hole(self, what, depth):
        if what == "c":
            return str(self.dice.choice([2, 3, 5, 7, 8, 10, 16, 31, 100]))
        if what[0] == "=":
            return self.dice.choice(self.written[what[1]])
        if what.startswith("call"):
            one = self.called_one([f for f in self.functions if f[1] == what[5]], lambda f: f[3], what[5])
            if isinstance(one, str):
                return one
            self.called.add(one[0])
            return f"{one[0]}({', '.join([self.value(k, 0) for k in one[2]] + self.passed())})"
        if what.startswith("obj"):
            kind = what[4:]
            one = self.called_one([(v, *m) for v, c in self.scope["O"] for m in self.classes[c][1] if not kind or m[1] == kind], lambda m: m[4], kind or None)
            if one is None:
                return f"{self.written['i'][0]} = {self.value('i', 0)}"
            if isinstance(one, str):
                return one
            call = f"{one[0]}:{one[1]}({self.value('i', 0)}, {self.value('f', 0)})"
            return call if kind else f"{self.written[one[2]][0]} = {call}"
        if what in "ifsb":
            return self.value(what, depth)
        return self.dice.choice(self.scope[what])

    def passed(self):
        return ["state"] if self.level else []

    def filled(self, text, depth):
        out, at, same, kept = [], 0, None, {}
        while at < len(text):
            if text.startswith("{{", at) or text.startswith("}}", at):
                out.append(text[at])
                at += 2
            elif text[at] == "{":
                end = text.index("}", at)
                what = text[at + 1: end].rstrip("!")
                out.append(same if what == "^" else kept.get(what) or self.hole(what, depth))
                if what[0] == "=":      # all of them in one text are the same: what a loop over `pairs` adds up must not hang on its order
                    kept[what] = out[-1]
                same = out[-1] if what in "LF" else same
                at = end + 1
            else:
                out.append(text[at])
                at += 1
        self.cost += self.times
        return "".join(out)

    def statement(self, nested):
        ways = [(level, text) for level, text in DOES if nested > 0 or "$B" not in text]
        text = self.pick(ways)
        trips = self.dice.choice([2, 4, 8, 16, 30])
        if self.times * trips * 4 + self.cost > ROOM:
            trips = 2
        text = text.replace("SMALL", self.dice.choice([str(trips), str(trips), f"2 + {self.dice.choice(self.scope['i'])} % {trips}"]))
        kept_text = text
        text = text.replace("WHILE", self.name("w")).replace("LABEL", self.name("z"))
        new = []
        while "NAME:" in text:
            at = text.index("NAME:")
            kind = text[at + 5]
            name = self.name(kind)
            new.append((kind, name))
            text = text[:at] + name + text[at + 6:]
        text = text.replace("NAME", new[-1][1] if new else "")
        head, *blocks = text.split("$B")
        loops = blocks and ("for " in head or "WHILE" in kept_text)
        # What a loop or the line names is known within it, and behind it only if it is a local of this block.
        kept = {k: list(v) for k, v in self.scope.items()}, {k: list(v) for k, v in self.written.items()}
        out = self.filled(head, self.depth) if not loops else self.filled(head, 1)
        before = self.times
        if loops:
            self.times *= 64 if "#" in head else trips if "for " in head else 5
        for rest in blocks:
            self.add(new)
            out += self.block(nested - 1, 1 + self.dice.randrange(2)) + self.filled(rest, 1)
            self.scope, self.written = ({k: list(v) for k, v in part.items()} for part in kept)
        self.times = before
        if not blocks and text.startswith("local"):
            self.add(new)
        return out

    def piece(self):
        """One of AWFY, which leaves a number."""
        got, seed = self.name("i"), self.dice.choice(self.scope["i"])
        text = self.pick(PIECES).replace("SMALL", str(self.dice.choice([4, 8, 16, 30])))
        text = self.filled(text, 0).replace("GOT", got).replace("SEED", seed)
        self.cost += 150
        self.scope["i"].append(got)
        return f"local {got} = 0\ndo\n{text}\nend"

    def add(self, new):
        for kind, name in new:
            self.scope["i" if kind == "n" else kind].append(name) if kind in "ifsLRKn" else None

    def block(self, nested, many):
        kept = {k: list(v) for k, v in self.scope.items()}
        out = []
        for _ in range(many):
            if self.cost > ROOM:
                break
            out.append(self.statement(nested))
        self.scope = kept
        return "\n".join(out) or f"{self.written['i'][0]} = {self.written['i'][0]} + 1"

    def body(self, scope, head, gives):
        """A function's text behind its name and parameters, and what a call of it costs."""
        self.scope = {k: list(scope.get(k, ())) for k in "ifsLFRMKO"}
        self.cost, self.times, self.depth = 1, 1, 1 + self.level // 2
        a, b, x, y = (self.name(k) for k in "iiff")
        lines = head + [f"local {a}, {b}, {x}, {y} = {self.value('i', 0)}, {self.dice.randrange(1, 9)}, {self.value('f', 0)}, 0.5"]
        self.scope["i"] += [a, b]
        self.scope["f"] += [x, y]
        self.written = {"i": [a, b], "f": [x, y]}
        if self.dice.random() < 0.4:
            lines.append(self.piece())
        lines.append(self.block(1 + (self.level + 1) // 2, self.dice.randrange(3, 6 + self.level)))
        lines.append(f"return ({a} + {b}) % 1000003" if gives == "i" else f"return ({x} + {y}) % 1000.0")
        return "\n".join(lines), self.cost

    def held(self):
        """The parts of the state that a function names, as locals: the code in front, and its scope."""
        have = [k for k in STATE if FIRST[k] <= self.level]
        names = {k: self.name(k) for k in have}
        head = [f"local {', '.join(names.values())} = {', '.join('state.' + STATE[k] for k in have)}"] if have else []
        scope = {k: [n] for k, n in names.items()}
        if self.classes:
            o, c = self.name("o"), self.dice.randrange(len(self.classes))
            head.append(f"local {o} = state.objects[{c + 1}]")
            scope["O"] = [(o, c)]
        return head, scope

    def function(self, name):
        kinds = [self.dice.choice("iif") for _ in range(self.dice.randrange(1, 4))]
        names = [self.name(k) for k in kinds]
        gives = self.dice.choice("iif")
        head, scope = self.held()
        for kind, n in zip(kinds, names):
            scope.setdefault(kind, []).append(n)
        scope.setdefault("i", []) or scope["i"].append("7")
        text, cost = self.body(scope, head, gives)
        self.functions.append((name, gives, kinds, cost))
        return f"{'local function' if '.' not in name else 'function'} {name}({', '.join(names + self.passed())})\n{text}\nend"

    def made_class(self):
        number = len(self.classes)
        base = self.dice.randrange(number) if self.level >= 4 and number and self.dice.random() < 0.5 else None
        name = f"Class{number + 1}"
        out = [f"local {name} = {{}}", f"{name}.__index = {name}"]
        if base is None:
            out.append(f"function {name}.new(n) return setmetatable({{n = n, m = n * 2, x = n * 0.5, y = 0.25, name = 'c' .. n, list = {{1, 2, 3, n}}}}, {name}) end")
        else:
            out += [f"setmetatable({name}, {{__index = Class{base + 1}}})", f"function {name}.new(n) local self = Class{base + 1}.new(n) self.extra = n return setmetatable(self, {name}) end"]
        methods = []
        for _ in range(self.dice.randrange(2, 5)):
            method, gives = self.name("m"), self.dice.choice("iif")
            scope = {"i": ["a", "self.n", "self.m"], "f": ["x", "self.x", "self.y"], "R": ["self"], "L": ["self.list"]}
            text, cost = self.body(scope, [], gives)
            out.append(f"function {name}:{method}(a, x)\n{text}\nend")
            methods.append((method, gives, None, cost))
        # Called for each of a mixed list, what runs depends on the object.
        out.append(f"function {name}:size() return self.n + {number} end")
        inherited = self.classes[base][1] if base is not None else []
        self.classes.append((name, methods + inherited))
        return "\n".join(out)

    def program(self):
        out = ["local rounds = tonumber(arg and arg[1]) or 1", 'local WORDS = {"alpha", "beta", "gamma", "delta", "a1", "b22", "omega", "data"}']
        if self.level >= 5:
            out.append(HELPERS)
        if self.level >= 3:
            out += [self.made_class() for _ in range(CLASSES[self.size])]
        many, modules = FUNCTIONS[self.size], FUNCTIONS[self.size] > IN_MODULE
        for k in range(many):
            if modules and k % IN_MODULE == 0:
                out.append(f"local Part{k // IN_MODULE + 1} = {{}}")
            out.append(self.function(f"Part{k // IN_MODULE + 1}.work{k + 1}" if modules else f"work{k + 1}"))
        fields = ["numbers = {}", "weights = {}", "record = {n = 1, m = 2, x = 0.5, y = 1.5, name = 'first'}", "counts = {}",
                  f"objects = {{{', '.join(f'{c[0]}.new({k + 3})' for k, c in enumerate(self.classes))}}}"]
        out.append(f"local state = {{{', '.join(fields)}}}\nfor i = 1, 64 do state.numbers[i] = i * 7 % 61 state.weights[i] = i * 0.125 end")
        roots = [f for f in self.functions if f[0] not in self.called]
        out.append("local sum, real = 0, 0.0")
        groups = [roots[k: k + 20] for k in range(0, len(roots), 20)]
        for k, group in enumerate(groups):
            out.append(f"local function stage{k + 1}(round)")
            for name, gives, kinds, _ in group:
                given = [f"round * 0.25" if kind == "f" else self.dice.choice(["round", "round & 255", "sum & 1023"]) for kind in kinds] + self.passed()
                call = f"{name}({', '.join(given)})"
                out.append(f"sum = (sum * 31 + {call}) % 1000000007" if gives == "i" else f"real = real * 0.5 + {call}")
            out.append("end")
        out.append("for round = 1, rounds do")
        out += [f"stage{k + 1}(round)" for k in range(len(groups))]
        if self.classes:
            out.append("for _, object in ipairs(state.objects) do sum = sum + object:size() end")
        out.append('end\nprint(sum, string.format("%.6g", real))')
        out.append('local check = 0\nfor i = 1, 64 do check = (check * 7 + state.numbers[i]) % 1000003 end\nprint(check, state.record.n, state.record.m)')
        return "\n".join(out) + "\n"


BARS = (0.5, 0.75, 0.75)
WORK = 30e6                 # nanoseconds that a program runs at least where its speed is measured
RUNS, STARTS = 5, 15


def launched(program, rounds):
    """Nanoseconds."""
    status, took, _ = map(int, subprocess.run([HERE / "launch", str(NOWHERE), program, str(rounds)], capture_output=True, text=True, pass_fds=[NOWHERE]).stdout.split())
    if status:
        raise subprocess.SubprocessError(f"{program} {rounds} gave {status}")
    return took


def peak(program, rounds):
    """KB. What `launched` says of it is that of its parent, where that had more."""
    return int(subprocess.run([HERE / "peak", program, str(rounds)], capture_output=True, text=True, check=True).stdout)


def prepared(cell):
    size, level, seed = cell
    file = HERE / f"{size}-{level}-{seed}.lua"
    file.write_text(App(size, level, seed).text)
    try:
        both = llvm.made(file, HERE)
        said = [subprocess.run([*map(str, command), "20"], capture_output=True, timeout=60) for command in ([ROOT / "target/quench", "--no-jit", file], [both[0]], [both[1]])]
        for who, one in zip(("--no-jit", "quench", "LLVM"), said):
            if one.returncode or one.stdout != said[0].stdout:
                return cell, f"{who} gives {one.returncode}: {(one.stderr or one.stdout)[-150:]}"
        return cell, both
    except (subprocess.SubprocessError, OSError) as wrong:
        return cell, str(wrong)[:300]


def measured(both):
    """Speed, memory and start, each as quench / LLVM, and what they are for quench and LLVM."""
    rounds = 1
    while (took := launched(both[0], rounds)) < WORK and rounds < 1 << 32:
        rounds = max(rounds * 2, min(int(rounds * WORK * 1.1 / took), rounds * 50))
    runs = [[launched(p, rounds) for p in both] for _ in range(RUNS)]
    memory = [peak(p, rounds) for p in both]
    starts = [[launched(p, 0) for p in both] for _ in range(STARTS)]
    each = [(statistics.median(r[k] for r in runs) / 1e6, memory[k], statistics.median(s[k] for s in starts) / 1e6) for k in (0, 1)]
    return [a / b for a, b in zip(*each)], each, rounds


def board(options):
    HERE.mkdir(parents=True, exist_ok=True)
    for tool, source in (("launch", "bench/awfy/launch.c"), ("peak", "benches/peak.c")):
        subprocess.run(["cc", "-O2", ROOT / source, "-o", HERE / tool], check=True)
    # What Linux takes for a program that does nothing: nobody is below that.
    (HERE / "nothing.s").write_text(".globl _start\n_start: mov $60, %eax\nxor %edi, %edi\nsyscall\n")
    subprocess.run(["cc", "-nostdlib", "-static", HERE / "nothing.s", "-o", HERE / "nothing"], check=True)
    llvm.build()
    cells = [(size, level, options.seed) for size in options.sizes.split(",") for level in options.levels.split(",")]
    with ThreadPoolExecutor(4) as pool:
        ready = list(pool.map(prepared, cells))
    met = [0, 0, 0]
    print(f"{'size':<5} {'complexity':<10}  speed memory  start     ms: quench   LLVM    KB: quench   LLVM  start ms: quench  LLVM   bytes: quench     LLVM   rounds")
    for (size, level, _), both in ready:
        if isinstance(both, str):
            print(f"{size:<5} {level:<10}  {both}")
            continue
        ratios, (ours, theirs), rounds = measured(both)
        met = [n + (r <= bar) for n, r, bar in zip(met, ratios, BARS)]
        print(f"{size:<5} {level:<10} {ratios[0]:6.2f} {ratios[1]:6.2f} {ratios[2]:6.2f} {ours[0]:14.1f} {theirs[0]:6.1f} {ours[1]:13.0f} {theirs[1]:6.0f} {ours[2]:16.3f} {theirs[2]:6.3f}"
              f" {both[0].stat().st_size:14} {both[1].stat().st_size:8} {rounds:8}", flush=True)
    print(f"a program that does nothing: start {statistics.median(launched(HERE / 'nothing', 0) for _ in range(STARTS * 3)) / 1e6:.3f} ms, {peak(HERE / 'nothing', 0)} KB")
    print(f"met, of {len(cells)}: speed {met[0]}, memory {met[1]}, start {met[2]}")


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--board", action="store_true")
    options.add_argument("--seed", type=int, default=1)
    options.add_argument("--sizes", default=",".join(LEVELS))
    options.add_argument("--levels", default=",".join(LEVELS))
    options.add_argument("one", nargs="*")
    options = options.parse_args()
    if options.board:
        board(options)
    else:
        size, complexity, seed = options.one
        print(App(size, complexity, seed).text, end="")


if __name__ == "__main__":
    main()
