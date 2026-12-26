-- In the no-jit mode quench runs only the machine code it was shipped with: a hot function and a hot loop add no executable pages.
local function step(a, b) local t = { a, b } return t[1] % 7 + t[2] end
local function executable()
  local f = io.open("/proc/self/maps")
  if not f then return nil end
  local n = 0
  for l in f:lines() do
    local from, to = l:match("^(%x+)%-(%x+) ..x")
    if from then n = n + tonumber(to, 16) - tonumber(from, 16) end
  end
  f:close()
  return n
end
local before = executable()
local start = os.clock()
repeat
  local sum = 0
  for i = 1, 100000 do sum = step(i, sum) end
  assert(sum == 300000, sum)
until os.clock() - start > 1.5
if before then assert(executable() == before, "machine code was made") end
print("no-jit ok")
