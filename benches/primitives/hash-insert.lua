-- Havlak: a map from objects to numbers is filled with 400 keys, growing from 16 buckets, and every key is written once more.
local Map = {}
function Map.new () return setmetatable({buckets = {n = 16}, size = 0}, {__index = Map}) end
function Map:resize ()
  local old = self.buckets
  local buckets = {n = old.n * 2}
  self.buckets = buckets
  for i = 1, old.n do
    local e = old[i]
    while e do
      local next, k = e.next, e.hash % buckets.n + 1
      e.next = buckets[k]
      buckets[k] = e
      e = next
    end
  end
end
function Map:at_put (key, value)
  local hash = key:custom_hash()
  local i = hash % self.buckets.n + 1
  local e = self.buckets[i]
  while e do
    if e.hash == hash and e.key == key then e.value = value return end
    e = e.next
  end
  self.buckets[i] = {hash = hash, key = key, value = value, next = self.buckets[i]}
  self.size = self.size + 1
  if self.size > self.buckets.n then self:resize() end
end
local Block = {}
function Block:custom_hash () return self.name end
-- AT RUN TIME
local keys = {}
for i = 1, 400 do keys[i] = setmetatable({name = i * 5}, {__index = Block}) end
local sum = 0
for r = 1, tonumber(arg[1]) do
  local map = Map.new()
  for i = 1, 400 do map:at_put(keys[i], -1) end
  for i = 1, 400 do map:at_put(keys[i], i + r) end
  sum = sum + map.size
end
print(sum)
