local f = assert(load("return data.limit & 7", "=check", "t", {data={limit=1.5}}))
local ok, err = pcall(f)
assert(not ok and err:find("field 'limit'", 1, true))

-- Lua 5.4 prototype with two parameters, no captures and stripped debug data.
local header = string.pack("<c4BBc6BBBjd", "\27Lua", 0x54, 0, "\x19\x93\r\n\x1a\n", 4, 8, 8, 0x5678, 370.5)
local function chunk(instruction)
  return header .. "\0\x80\x81\x81\2\0\2\x82" ..
    string.pack("<I4I4", instruction, 71) .. string.rep("\x80", 7)
end
local second = chunk(72 | (1 << 7))
assert(assert(load(second, nil, "b"))(3, 9) == 9)
local a,b = assert(load(chunk(70 | (3 << 16))))("x", "y")
assert(a == "x" and b == "y")
assert(select("#", assert(load(chunk(71)))()) == 0)
assert(not load(chunk(72 | (2 << 7))))
assert(select("#", assert(load(chunk(0)))()) == 0) -- MOVE 0,0 followed by RETURN0 is valid
assert(not load(chunk(127))) -- reserved opcode; reject before execution
for i=1,#second-1 do assert(not load(second:sub(1,i))) end

-- A closed leaf needs its own source only. Preserve the name and line bounds
-- across a one-byte reader, including a newline before the parameters.
local src = "--" .. ("z"):rep(4096) .. "\r\nreturn function\n(a, ...)\n return 'a\\0b', a, ...\nend, 42"
local leaf = assert(load(src, "@leaf.lua"))()
for _, strip in ipairs({false, true}) do
  local dump = string.dump(leaf, strip)
  assert(#dump < #src)
  local i = 0
  local copy = assert(load(function()
    i = i + 1
    collectgarbage()
    return dump:sub(i, i)
  end, "=reader", "b"))
  local s, a, b = copy(4, 8)
  assert(s == "a\0b" and a == 4 and b == 8 and string.dump(copy) == dump)
  if not strip then
    local old, new = debug.getinfo(leaf, "S"), debug.getinfo(copy, "S")
    assert(new.source == old.source and new.linedefined == old.linedefined and new.lastlinedefined == old.lastlinedefined)
  end
end
-- These need their surrounding bindings, child functions or implicit receiver.
local function copy(f, env) return assert(load(string.dump(f), "@other", "b", env)) end
local outer = 11
assert(copy(function() return outer end, 17)() == 17)
assert(copy(function() return x end, {x = 7})() == 7)
assert(copy(function(x) return function(y) return x + y end end)(3)(4) == 7)
local t = {n = 5}
function t:add(x) return self.n + x end
assert(copy(t.add)(t, 4) == 9)

-- A loaded chunk can outlive the next 2^16 loads and still have its own
-- source, code, and environment. Exercise both sides of the compact table.
local kept = {}
for i = 1, 66000 do
  local f = assert(load("return ... + x", "@old"..i, "t", {x = i}))
  if i % 10000 == 0 or i == 1 then kept[i] = f end
  assert(f(11) == i + 11)
end
collectgarbage()
for i, f in pairs(kept) do
  assert(f(17) == i + 17)
  assert(debug.getinfo(f, "S").source == "@old"..i)
  assert(assert(load(string.dump(f), nil, "b", {x = i}))(7) == i + 7)
end
local nested = assert(load("return assert(load(...))(19)"))
assert(nested("return ...+1") == 20)
local large = assert(load("local x=0 "..string.rep("x=x+1\n", 5000).."return x"))
assert(large() == 5000)
local factory = assert(load("return function(x) return x+2 end"))
assert(factory()(4) == 6)
