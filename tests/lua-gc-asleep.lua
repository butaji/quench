-- What a cooled-down function captured dies with it: the hot-code tracker keeps no function alive.
local function round(n)
  local dead = false
  local function use()
    local param = setmetatable({}, { __gc = function() dead = true end })
    local function inner(x) return param, x end
    for j = 1, n do inner(j) end
  end
  use()
  collectgarbage()
  return dead
end
local kept = 0
for i = 1, 2000 do if not round(i % 97) then kept = kept + 1 end end
assert(kept == 0, "kept " .. kept)
print("ok")
