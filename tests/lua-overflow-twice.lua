require "tests.lib.rest" -- Consecutive stack overflows caught by pcall must recover cleanly without SIGILL.
local function f(n) return f(n + 1) + 1 end
for i = 1, 3 do
  local ok, e = pcall(f, 0)
  assert(not ok and tostring(e):find("stack overflow"), "expected stack overflow on round " .. i)
end
local function sum(n) if n == 0 then return 0 end return n + sum(n - 1) end
local ok, v = pcall(sum, 20)
assert(ok and v == 210)
print("overflow twice ok")
