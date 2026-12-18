local function range(n)
  local i = 0
  return function() i = i + 1; if i <= n then return i, i * i end end
end
for i, sq in range(4) do io.write(i, "/", sq, " ") end print()
local function stateless(t, i) if i < #t then return i + 1, t[i + 1] end end
for i, v in stateless, {"x", "y"}, 0 do io.write(i, v, " ") end print()
