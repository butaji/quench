require "tests.lib.rest" -- A compiled loop runs a copy made for whole numbers; a value of another kind, or a wide one, goes on in the general loop with the same answers.
local function check(name, run, want)
  for _ = 1, 4 do
    local got = run()
    assert(got == want and math.type(got) == math.type(want), name .. ": " .. tostring(got))
  end
end
local N = 1500000
check("stays whole", function() local k, i = 0, 3 while k < N * 3 do k = k + i end return k end, N * 3)
check("whole, then float", function() local k, i = 0, 1 while k < N do k = k + i if k == N - 5 then i = 0.5 end end return k end, N + 0.0)
check("float step", function() local k, i = 0, 0.5 while k < N do k = k + i end return k end, N + 0.0)
check("wide", function() local k, i = (1 << 47) - N, 1 while k < (1 << 47) + 100000 do k = k + i end return k end, (1 << 47) + 100000)
check("wraps", function() local k, n = math.maxinteger - 100000, 0 while k > 0 do k = k + 1 n = n + 1 end return k + n end, math.mininteger + 100000 + 1)
check("bound is a float", function() local k, n = 0, N + 0.5 while k <= n do k = k + 1 end return k end, N + 1)
check("text turns number", function() local k, i = 0, 1 while k < N do k = k + i if k == N - 9 then i = "1" end end return k end, N)
check("metatable", function()
  local step = setmetatable({}, { __add = function(a) return a + 2 end })
  local k, i = 0, 1
  while k < N do k = k + i if k == N - 8 then i = step end end
  return k
end, N)
check("table changes", function()
  local seen = 0
  local other = setmetatable({}, { __newindex = function(_, j) seen = seen + j end })
  local t, k, n = {}, 1, 100000
  while k <= n do t[k] = k if k == n - 3 then t = other end k = k + 1 end
  return seen
end, 3 * 100000 - 3)
check("nested", function()
  local s, i = 0, 1
  while i <= 1500 do
    local j = i
    while j <= 1500 do s = s + 1 j = j + i end
    i = i + 1
  end
  return s
end, 11214)
check("error", function()
  local k, i = 0, 1
  local ok, why = pcall(function() while k < N do k = k + i if k == N - 1 then i = nil end end end)
  local ok2, why2 = pcall(function() local a while k < 2 * N do k = k + 1 if k == N + 7 then k = k + a end end end)
  return (ok or ok2 or not why:find("nil value") or not why2:find("local 'a'")) and 0 or k
end, N + 7)
print("loop kinds ok")
