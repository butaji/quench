-- How long a fill takes to compile hangs on the text of the loop, never on its count: written out store by store, this one would take hours.
local count = 100000
local function fill() local t = {} for i = 1, count do t[i] = true end return #t end
local function fixed() local t = {} for i = 1, 90000 do t[i] = 7 end return t[90000] + #t end
local sum, worst = 0, 0
for _ = 1, 400 do
  local from = os.clock()
  sum = sum + fill() + fixed()
  worst = math.max(worst, os.clock() - from)
end
assert(sum == 400 * (100000 + 90007), sum)
assert(worst < 5, "a round took " .. worst .. " s")
print("hot fill ok")
