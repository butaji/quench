-- More texts than there are numbers for functions: those of the dead ones come again, and who is alive keeps its own.
local ring, sum = {}, 0
local function hot(f, n) local s = 0 for i = 1, n do s = s + f(i) end return s end
local many = tonumber(arg and arg[1]) or 90000
for i = 1, many do
  local k = i % 97 + 1
  local old = ring[k]
  if old then
    local a, b = old[1](1), old[2](2)
    assert(a == old[3] + 1 and b == old[3] * 2, i)
    if i % 50 == 0 then sum = sum + hot(old[1], 20) + hot(old[2], 20) end
    if i % 20011 == 0 then sum = sum + hot(old[1], 20000) end
  end
  assert(not load("return function() return " .. i .. " end, function( end"))
  local f, g = load("local n = " .. i .. " return function(a) return n + a end, function(a) return n * a end")()
  ring[k] = {f, g, i}
end
print(sum)
