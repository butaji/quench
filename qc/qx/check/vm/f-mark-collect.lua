-- A mark opened inside a resumed coroutine keeps the reader it replaces through a collection.
local function gc() collectgarbage() local a = nil for i = 1, 60000 do a = {i, a} end return a[1] end
local function use() return #string.format("%d%s", 12, "ab") + #table.concat({"a", "b"}) + select("#", 1, 2) end
local function closer() return setmetatable({}, {__close = function() gc() end}) end
local function body()
  local n = 0
  for i = 1, 4 do
    coroutine.yield(i)
    local ok = pcall(function() local c <close> = closer() gc() error("e") end)
    gc() n = n + use() + (ok and 0 or 1)
    local ok2 = xpcall(function() gc() error("x") end, function(m) gc() return m end)
    gc() n = n + use() + (ok2 and 0 or 1)
  end
  return n
end
local function start() return coroutine.create(body) end
local co = start()
local sum = 0
while true do
  local ok, v = coroutine.resume(co)
  gc()
  if coroutine.status(co) == "dead" then sum = sum + v break end
  pcall(function() gc() sum = sum + v + use() end)
end
local function wrapped() return coroutine.wrap(function() local c <close> = closer() pcall(function() gc() coroutine.yield(1) gc() end) gc() return 2 + use() end) end
local w = wrapped()
sum = sum + w() + w()
print(sum == 125 and "ok" or ("wrong " .. sum))
