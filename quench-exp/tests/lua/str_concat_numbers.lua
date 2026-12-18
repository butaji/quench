print(1 .. 2, 1.5 .. "", 2^63 .. "", -0.0 .. "", 10 // 1 .. "x")
local s = "a" .. "b" .. 1 .. 2.0 .. "c"
print(s, #s)
print(pcall(function() return "x" .. {} end))
