-- A field that holds nil is looked for above the object and written past __newindex: what is above may change after a site is hot.
local function class(parent) local c = {}; c.__index = c; return setmetatable(c, {__index = parent}) end
local Base = class(nil); local Mid = class(Base); local Top = class(Mid)
local function make() return setmetatable({id = 1, link = nil, state = false}, {__index = Top}) end
local function read(o) return o.link end
local function write(o, v) o.link = v end
local a, b = make(), make()
local seen = 0
for i = 1, 200000 do
  if read(a) == nil then seen = seen + 1 end
  write(a, i % 2 == 0 and i or nil)
end
print(seen, read(a))
a.link = nil
Base.link = 'base'; print(read(a), read(b)); Base.link = nil
Mid.link = 'mid'; print(read(a), read(b)); Mid.link = nil
getmetatable(Base).__index = {link = 'late'}; print(read(a)); getmetatable(Base).__index = nil
getmetatable(Base).__index = function(t, k) return k .. '!' end; print(read(a)); getmetatable(Base).__index = nil
print(read(a))
local log = {}
getmetatable(a).__newindex = function(t, k, v) log[#log + 1] = k .. '=' .. tostring(v) end
write(a, 7); print(read(a), log[1], #log)
rawset(a, 'link', 3); write(a, 8); print(read(a), #log)
write(b, 9); print(read(b), #log)
local into = {}
b.link = nil; getmetatable(b).__newindex = into; write(b, 10); print(rawget(b, 'link'), into.link)
setmetatable(b, nil); write(b, 11); print(read(b))
-- one metatable for each kind of value
local set = debug.setmetatable
local kinds = {5, true, 'text', print, coroutine.create(print)}
for i, v in ipairs(kinds) do
  local before = debug.getmetatable(v)
  set(v, {__index = function(_, k) return k .. i end})
  print(v.name, debug.getmetatable(v) ~= before)
  set(v, before)
  print(debug.getmetatable(v) == before, pcall(function() return v.name end) == (i == 3))
end
set(nil, {__index = function(_, k) return 'nil ' .. k end}); print((nil).x); set(nil, nil)
print(pcall(function() local n; return n.x end))
local up = 0; for i = 1, 100000 do local s = 'abc'; if s:sub(2, 2) == 'b' and s:len() == 3 then up = up + 1 end end; print(up)
string.shout = function(s) return s:upper() .. '!' end; print(('hey'):shout()); string.shout = nil; print(pcall(function() return ('hey'):shout() end))
do
-- A field written over nil asks the metatable, not the table, for __newindex, also when __newindex comes and goes.
local log={}
local function put(t,v) t.x=v end
local plain=setmetatable({},{})
local hook=setmetatable({},{__newindex=function(t,k,v) log[#log+1]=k..tostring(v); rawset(t,k,v) end})
for i=1,300 do put(plain,i); put(plain,nil) end
for i=1,3 do put(hook,i); put(hook,nil) end
print(#log,log[1],log[2],log[3],log[4])
local mt={}; local late=setmetatable({},mt)
for i=1,300 do put(late,i); put(late,nil) end
mt.__newindex=function(t,k,v) log[#log+1]="late"..tostring(v) end
put(late,7); print(rawget(late,"x"),log[#log])
mt.__newindex=nil; put(late,8); print(rawget(late,"x"))
local store={}; local fwd=setmetatable({},{__newindex=store})
for i=1,300 do put(fwd,i) end print(rawget(fwd,"x"),store.x)
end
