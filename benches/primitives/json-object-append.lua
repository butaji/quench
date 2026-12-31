-- Reduced from the SOM/AWFY Lua JSON JsonObject, HashIndexTable and Vector.
-- Source versions and attribution are recorded on benches/lua/json.md.
local band
if _VERSION < 'Lua 5.3' then
  local bit = bit32 or require'bit'
  band = bit.band
else
  band = assert(load('--[[band]] return function (a, b) return a & b end'))()
end
local Vector = {_CLASS='Vector'}
Vector.__index = Vector
function Vector.new()
  return setmetatable({storage=nil, first_idx=1, last_idx=1}, Vector)
end
function Vector:append(elem)
  if self.storage == nil then
    self.storage = {n=10}
  elseif self.last_idx > self.storage.n then
    local old = self.storage
    local new = {n=2*old.n}
    for i=1,old.n do new[i]=old[i] end
    self.storage = new
  end
  self.storage[self.last_idx]=elem
  self.last_idx=self.last_idx+1
end
function Vector:size() return self.last_idx-self.first_idx end
function Vector:at(index) return self.storage[index] end
local HashIndexTable = {_CLASS='HashIndexTable'}
HashIndexTable.__index = HashIndexTable
function HashIndexTable.new()
  local t={length=32}
  for i=1,32 do t[i]=0 end
  return setmetatable({hash_table=t},HashIndexTable)
end
function HashIndexTable:string_hash(s) return #s*1402589 end
function HashIndexTable:hash_slot_for(s) return band(self:string_hash(s),self.hash_table.length-1)+1 end
function HashIndexTable:add(name,index)
  local slot=self:hash_slot_for(name)
  if index<255 then self.hash_table[slot]=band(index+1,0xff) else self.hash_table[slot]=0 end
end
local JsonObject = {_CLASS='JsonObject'}
JsonObject.__index = JsonObject
function JsonObject.new()
  return setmetatable({names=Vector.new(),values=Vector.new(),table=HashIndexTable.new()},JsonObject)
end
function JsonObject:add(name,value)
  self.names:append(name)
  self.values:append(value)
  self.table:add(name,self.names:size())
  return self
end
local total=0
for r=1,tonumber(arg[1]) do
  local o=JsonObject.new()
  for i=1,200 do o:add(i%2==0 and 'k' or 'xx',i) end
  for i=1,200 do total=total+#o.names:at(i)+o.values:at(i) end
  total=total+o.table.hash_table[o.table:hash_slot_for('k')]+o.table.hash_table[o.table:hash_slot_for('xx')]
end
print(total)
