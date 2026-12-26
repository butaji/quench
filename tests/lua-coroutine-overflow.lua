-- A coroutine that calls itself too deep dies with an error, and the program goes on.
local function f(n) return 1 + f(n + 1) end
for _ = 1, 3 do
  local co = coroutine.create(function() return f(1) end)
  local ok, e = coroutine.resume(co)
  assert(not ok and tostring(e):find("stack overflow"), tostring(e))
  assert(coroutine.status(co) == "dead")
end
assert(not pcall(f, 1))
assert(not load("return " .. ("("):rep(100000) .. "1" .. (")"):rep(100000)))
print("lua coroutine overflow ok")
