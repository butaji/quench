require "tests.lib.rest" -- Named parameters may end before, at, or after the three direct arguments.
local function f0(...) return ... end
local function f1(a, ...) return ... end
local function f2(a, b, ...) return ... end
local function f3(a, b, c, ...) return ... end
local function f4(a, b, c, d, ...) return ... end
local function check(k, f, ...)
  local n = select("#", ...)
  local out = table.pack(f(...))
  assert(out.n == math.max(0, n - k))
  for i = 1, out.n do assert(out[i] == select(i + k, ...)) end
end
for i, f in ipairs({f0, f1, f2, f3, f4}) do
  check(i - 1, f)
  check(i - 1, f, 1)
  check(i - 1, f, 1, nil)
  check(i - 1, f, 1, nil, 3)
  check(i - 1, f, 1, nil, 3, false)
  check(i - 1, f, 1, nil, 3, false, 5, nil)
end
print("vararg tails ok")
