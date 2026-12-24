-- A loop that keeps running goes on in compiled code from the iteration where it stands: every answer stays the same.
local function executable()
  local n = 0
  for l in io.lines("/proc/self/maps") do
    local from, to = l:match("^(%x+)%-(%x+) ..x")
    if from then n = n + tonumber(to, 16) - tonumber(from, 16) end
  end
  return n
end
local first = executable()
local function check(name, run, want)
  for _ = 1, 6 do
    local got = run()
    assert(got == want, name)
  end
end
check("for", function() local s = 0 for i = 1, 3000000 do s = (s + i) % 1000003 end return s end, 36)
check("step down", function() local s = 0 for i = 3000000, 1, -3 do if i == 4 then break end s = (s + i) % 1000003 end return s end, 9)
check("while", function() local i, s = 0, 0 while i <= 2000000 do i = i + 1 if i % 2 == 0 then goto next end s = s + 1 ::next:: end return s end, 1000001)
check("repeat", function() local i = 0 repeat local j = i i = i + 1 until j == 2000000 return i end, 2000001)
check("return", function() for i = 1, 1 << 40 do if i == 2000000 then return i end end end, 2000000)
check("closures", function() local last for i = 1, 300000 do last = function() return i end end return last() end, 300000)
local grown = 0
do
  local p = 1.0
  while p < 1e30 or grown < 8000000 do p = p * 1.00001 grown = grown + 1 end
end
assert(grown == 8000000, "one float grows, one int counts")
local text = "a text of more than forty bytes is one object in the whole program"
check("text", function()
  local t for i = 1, 3000000 do t = "a text of more than forty bytes is one object in the whole program" end return string.format("%p", t)
end, string.format("%p", text))
assert(executable() > first, "nothing was compiled")
print("hot loop ok")
