assert(arg[1] == "x.lua" and arg[2] == "two words" and #arg == 2)
local ok, e = pcall(function() local t = nil; return t.x end)
assert(not ok and e:find("aot.lua:2:", 1, true), e)
assert(load("return 6 * 7")() == 42)
local t = setmetatable({}, { __index = function(_, k) return k * 2 end })
t[1] = 5
assert(t[1] + t[4] == 13)
print("aot lua ok")
