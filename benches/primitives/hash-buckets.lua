-- As in AWFY: operators where the language has them, LuaJIT's library where not.
local band, bxor, rshift
if bit then
  band, bxor, rshift = bit.band, bit.bxor, bit.rshift
else
  band = load("--[[band]] return function (a, b) return a & b end")()
  bxor = load("--[[bxor]] return function (a, b) return a ~ b end")()
  rshift = load("--[[rshift]] return function (a, b) return a >> b end")()
end

local Entry = {}
Entry.__index = Entry
function Entry:match(hash, key) return self.hash == hash and self.key == key end

local Key = {}
Key.__index = Key
function Key:custom_hash() return self.id end

local Map = {}
Map.__index = Map

function Map:hash(key)
  local hash = key:custom_hash()
  return bxor(hash, rshift(hash, 16))
end

function Map:at(key)
  local hash = self:hash(key)
  local entry = self.buckets[band(self.buckets.n - 1, hash) + 1]
  while entry do
    if entry:match(hash, key) then return entry.value end
    entry = entry.next
  end
  return nil
end

function Map:put(key, value)
  local hash = self:hash(key)
  local place = band(self.buckets.n - 1, hash) + 1
  local entry = self.buckets[place]
  while entry do
    if entry:match(hash, key) then entry.value = value return end
    entry = entry.next
  end
  self.buckets[place] = setmetatable({hash = hash, key = key, value = value, next = self.buckets[place]}, Entry)
end

local keys, sum = {}, 0
for i = 1, 1000 do keys[i] = setmetatable({id = i * 7}, Key) end
for r = 1, tonumber(arg[1]) do
  local map = setmetatable({buckets = {n = 512}}, Map)
  for i = 1, 512 do map.buckets[i] = false end
  for i = 1, 1000, 2 do map:put(keys[i], i) end
  for i = 1, 1000 do
    local value = map:at(keys[i])
    if value then sum = sum + value end
  end
end
print(string.format("%d", sum))
