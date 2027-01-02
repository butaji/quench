-- Havlak: every edge of a graph of 500 blocks: the number of its start comes from a map, and the edge goes to one of two lists.
local Vector = {}
function Vector.new ()
  return setmetatable({storage = nil, first_idx = 1, last_idx = 1}, {__index = Vector})
end
function Vector:append (elem)
  if self.storage == nil then
    self.storage = {n = 10}
  elseif self.last_idx > self.storage.n then
    local larger = {n = 2 * self.storage.n}
    for i = 1, self.storage.n do larger[i] = self.storage[i] end
    self.storage = larger
  end
  self.storage[self.last_idx] = elem
  self.last_idx = self.last_idx + 1
end
function Vector:is_empty () return self.last_idx == self.first_idx end
function Vector:each (fn) for i = self.first_idx, self.last_idx - 1 do fn(self.storage[i]) end end
function Vector:has_some (fn)
  for i = self.first_idx, self.last_idx - 1 do if fn(self.storage[i]) then return true end end
  return false
end
function Vector:remove_first ()
  if self:is_empty() then return nil end
  self.first_idx = self.first_idx + 1
  return self.storage[self.first_idx - 1]
end

local function band_511(x) return x % 512 end
local Map = {}
function Map.new () return setmetatable({buckets = {n = 512}}, {__index = Map}) end
function Map:put (key, value)
  local hash = key:custom_hash()
  local i = band_511(hash) + 1
  self.buckets[i] = {hash = hash, key = key, value = value, next = self.buckets[i]}
end
function Map:at (key)
  local hash = key:custom_hash()
  local e = self.buckets[band_511(hash) + 1]
  while e do
    if e.hash == hash and e.key == key then return e.value end
    e = e.next
  end
  return nil
end
local Block = {}
function Block:custom_hash () return self.name end
-- AT RUN TIME
local blocks, number, last = {}, Map.new(), {}
for i = 1, 500 do
  blocks[i] = setmetatable({name = i * 3, in_edges = Vector.new()}, {__index = Block})
  number:put(blocks[i], i)
  last[i] = i + i % 9
end
for i = 1, 500 do
  blocks[i].in_edges:append(blocks[i * 7 % 500 + 1])
  if i % 2 == 0 then blocks[i].in_edges:append(blocks[math.min(500, i + 3)]) end
end
local back, forth = 0, 0
local function ancestor(w, v) return w <= v and v <= last[w] end
for r = 1, tonumber(arg[1]) do
  for w = 1, 500 do
    blocks[w].in_edges:each(function (node)
      local v = number:at(node)
      if v ~= -1 then if ancestor(w, v) then back = back + 1 else forth = forth + v end end
    end)
  end
end
print(forth * 2 + back)
