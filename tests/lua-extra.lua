-- Odd affine recurrences repeat modulo a power of two. The initial word
-- can be larger than the mask. Even multipliers and other masks need care.
do
    local function run(n)
        local i, x, y, z = -3, 333, 333, 333
        while i <= n do x = (x * 13 + i - 5) & 31  i = i + 1 end
        i = -3
        while i <= n do y = (y * 12 + i - 5) & 31  i = i + 1 end
        i = -3
        while i <= n do z = (z * 13 + i - 5) & 30  i = i + 1 end
        return x, y, z, i
    end
    local a, b, c = 333, 333, 333
    for n = -4, 130 do
        if n >= -3 then
            a = (a * 13 + n - 5) & 31
            b = (b * 12 + n - 5) & 31
            c = (c * 13 + n - 5) & 30
        end
        local x, y, z, i = run(n)
        assert(x == a and y == b and z == c and i == n + 1)
    end
end
-- Four left shifts by four erase all sixteen input bits. Shifts by three
-- leave four bits. Check both against a loop whose intermediate values escape.
do
    local function steps(n)
        local x, y = 13, 13
        for i = 1, n do x = ((x * 25 + i - 4) << 4) & 65535 end
        for i = 1, n do y = ((y * 25 + i - 4) << 3) & 65535 end
        return x, y
    end
    local a, b = 13, 13
    for n = 0, 100 do
        local x, y = steps(n)
        assert(x == a and y == b)
        a = ((a * 25 + n - 3) << 4) & 65535
        b = ((b * 25 + n - 3) << 3) & 65535
    end
end
-- package.searchpath replaces the whole separator string, including adjacent and empty cases.
do
  local _, multi = package.searchpath("---xX", "?", "---", "XX")
  local _, overlap = package.searchpath("aaaaa", "?", "aa", "B")
  local _, empty = package.searchpath("a.b", "?", "", "/")
  assert(multi:find("no file 'XXxX'", 1, true))
  assert(overlap:find("no file 'BBa'", 1, true))
  assert(empty:find("no file 'a.b'", 1, true))
end
-- Lexical children share their chunk's _ENV identity, while loaded chunks
-- have distinct identities even when they close over the same global table.
do
  local d = require "debug"
  local one = assert(load("local function child() return _ENV end; return child"))
  local child1 = one()
  local two = assert(load("local function child() return _ENV end; return child"))
  local child2 = two()
  local id = d.upvalueid(one, 1)
  assert(type(id) == "userdata")
  assert(id == d.upvalueid(child1, 1))
  assert(id ~= d.upvalueid(two, 1))
  assert(d.upvalueid(child1, 1) ~= d.upvalueid(child2, 1))
end
-- Crossing either end of the immediate integer range must still find the hash key.
do
    local function check(t, a)
        for i = 1, 9 do
            assert(t[a + (i - 1)] == (i == 7 and "boxed" or nil))
        end
    end
    local b = 1 << 47
    check({[b] = "boxed"}, b - 6)
    check({[-b - 1] = "boxed"}, -b - 7)
end
-- A function may return without clobbering a register.
do
    local d = require "debug"
    local hook = d.gethook()
    assert(hook == nil)
end
-- A dense fill can reserve the full range. A conditional store leaves holes.
do
    local dense, sparse = {}, {}
    for i = 1, 8193 do
        dense[i] = i
        if i % 2 == 1 then sparse[i] = i end
    end
    collectgarbage()
    assert(#dense == 8193 and dense[8192] == 8192)
    assert(sparse[8193] == 8193 and sparse[8192] == nil)
end
-- Hooks stay silent through a finalizer, even one that installs a hook or raises.
for _, active in ipairs{true, false} do
    local called, seen = false, false
    local function hook()
        local info = debug.getinfo(2, "S")
        if info and info.source == "@finalizer-body" then seen = true end
    end
    local body = assert(load("error('expected finalizer error')", "@finalizer-body"))
    local obj = setmetatable({}, {__gc = function()
        called = true
        if not active then debug.sethook(hook, "l") end
        body()
    end})
    obj = nil
    if active then debug.sethook(hook, "l") end
    collectgarbage()
    local f, mask, count = debug.gethook()
    debug.sethook()
    assert(called and not seen)
    assert(f == hook and mask == "l" and count == 0)
end
