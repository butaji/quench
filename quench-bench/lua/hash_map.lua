-- String-keyed tables: insertions, lookups, deletions and pairs iteration.
local N = 200000
local map = {}

for i = 1, N do
  map["key" .. i] = (i * 3) % 1000
end

local hits, misses, lookup_sum = 0, 0, 0
for i = 1, 2 * N do
  local v = map["key" .. i]
  if v then
    hits = hits + 1
    lookup_sum = lookup_sum + v
  else
    misses = misses + 1
  end
end
print("hits: " .. hits .. ", misses: " .. misses)
print("lookup sum: " .. lookup_sum)

local total, count = 0, 0
for _, v in pairs(map) do
  total = total + v
  count = count + 1
end
print("pairs count: " .. count .. ", pairs sum: " .. total)

for i = 1, N, 2 do
  map["key" .. i] = nil
end
local remaining, remaining_sum = 0, 0
for _, v in pairs(map) do
  remaining = remaining + 1
  remaining_sum = remaining_sum + v
end
print("after delete count: " .. remaining .. ", sum: " .. remaining_sum)

-- Word-frequency style counting with string keys.
local freq = {}
for i = 1, 300000 do
  local word = "w" .. (i * 7919) % 5000
  freq[word] = (freq[word] or 0) + 1
end
local distinct, max_count = 0, 0
for _, c in pairs(freq) do
  distinct = distinct + 1
  if c > max_count then
    max_count = c
  end
end
print("distinct words: " .. distinct .. ", max count: " .. max_count)
