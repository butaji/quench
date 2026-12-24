-- What compiling a function takes is not the program's memory: the count grows by little when a compile falls into the call that asks for it.
local other = {}
for i = 1, 3000 do other[i] = "do local a, b = {}, " .. i .. " a.x = b + 1 end" end
local run = assert(load(table.concat(other, "\n") .. [[

local function used() local s = 0 for i = 1, 50 do s = s + i % 3 end return collectgarbage("count"), s end
collectgarbage() collectgarbage("stop")
local most, last = 0, used()
for k = 1, 30000 do
  local now = used()
  if now - last > most then most = now - last end
  last = now
end
return most]]))
local most = run()
assert(most < 256, most)
-- The same while the collector works: a collection in the middle of a compile must not make the count jump by what the compile holds.
local busy = assert(load(table.concat(other, "\n") .. [[

local function used() local s = 0 for i = 1, 50 do s = s + i % 3 end return collectgarbage("count"), s end
collectgarbage()
local most, last = 0, used()
for k = 1, 30000 do
  for i = 1, 31 do local t = {i} end
  local now = used()
  if now - last > most then most = now - last end
  last = now
end
return most]]))
collectgarbage("restart")
most = busy()
assert(most < 1500, most)
print("count ok")
