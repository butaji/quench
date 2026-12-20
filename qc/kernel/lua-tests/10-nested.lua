-- => 5\ttrue\t2\t1
local t = {} t.a = {b = {c = 5}}
local a, b = 1, 2 a, b = b, a
print(t.a.b.c, t.x == nil, a, b)
