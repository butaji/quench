local function sometimes(n)
  local s = 0
  for i = 1, n do
    local p = { x = i, y = i + 1 }
    if i % 8 == 0 then s = s + p.y end
    s = (s + p.x) % 1000003
  end
  return s
end

local kept = {}
local function kept_at_times(n)
  local s = 0
  for i = 1, n do
    local p = { x = i, y = 1 }
    if i % 1000 == 0 then kept[#kept + 1] = p; p.y = i end
    if i % 3 == 0 then p.x = p.x + p.y end
    s = (s + p.x + p.y) % 1000003
  end
  return s
end

local function replaced(n)
  local s = 0
  for i = 1, n do
    local p, q = { x = i }, { x = -i }
    if i % 5 == 0 then p, q = q, p elseif i % 7 == 0 then q = p end
    p.x = p.x + 1
    s = (s + p.x * 2 + q.x) % 1000003
  end
  return s
end

local function missing(n)
  local s = 0
  for i = 1, n do
    local p = { x = i }
    if i % 9 == 0 then p.z = 2 end
    if p.z then s = s + p.z end
    s = (s + p.x) % 1000003
  end
  return s
end

local function siblings(n)
  local even, odd
  local c = 0
  function even(k, o) if k == 0 then c = c + o.x; return true end return odd(k - 1, o) end
  function odd(k, o) if k == 0 then c = c - o.y; return false end return even(k - 1, o) end
  local t = 0
  for i = 1, n do
    local o = { x = i % 5, y = 1 }
    if even(i % 6, o) then t = t + o.x else t = t + o.y end
  end
  return t, c
end

for _ = 1, 3 do
  print(sometimes(20000), kept_at_times(20000), replaced(20000), missing(20000), siblings(20000))
end
local k = 0
for _, p in ipairs(kept) do k = k + p.x * 3 + p.y end
print(#kept, k)
