-- table.sort with and without a comparator on deterministic LCG data.
local seed = 2024
local function next_rand(modulus)
  seed = (seed * 16807) % 2147483647
  return seed % modulus
end

local function make_numbers(n)
  local t = {}
  for i = 1, n do
    t[i] = next_rand(1000000)
  end
  return t
end

local function is_ascending(t)
  for i = 2, #t do
    if t[i - 1] > t[i] then
      return false
    end
  end
  return true
end

local function is_descending(t)
  for i = 2, #t do
    if t[i - 1] < t[i] then
      return false
    end
  end
  return true
end

local function checksum(t)
  local h = 0
  for i = 1, #t do
    h = (h * 31 + t[i]) % 1000000007
  end
  return h
end

local N = 400000

-- Default ordering.
local a = make_numbers(N)
table.sort(a)
print("default sort ascending: " .. tostring(is_ascending(a)))
print("default sort checksum: " .. checksum(a))
print("default sort min/max: " .. a[1] .. " " .. a[#a])

-- Custom comparator, descending.
local b = make_numbers(N)
table.sort(b, function(x, y)
  return x > y
end)
print("comparator sort descending: " .. tostring(is_descending(b)))
print("comparator sort checksum: " .. checksum(b))

-- Records sorted by key with an id tie-break, so the order is total.
local records = {}
for i = 1, 100000 do
  records[i] = { key = next_rand(1000), id = i }
end
table.sort(records, function(x, y)
  if x.key ~= y.key then
    return x.key < y.key
  end
  return x.id < y.id
end)
print("record first: " .. records[1].key .. "/" .. records[1].id)
print("record last: " .. records[#records].key .. "/" .. records[#records].id)
