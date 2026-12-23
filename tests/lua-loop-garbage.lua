local seen = setmetatable({}, { __mode = "v" })
local maker = {}
function maker:make(i)
  if seen[i - 1] ~= nil then collectgarbage() end
  if seen[i - 1] ~= nil then error("round " .. i .. " still holds the object of round " .. i - 1) end
  local t = { i }
  seen[i] = t
  return t
end
function maker:use(t) return t[1] end
function maker:run(n)
  for i = 1, n do
    if not self:use(self:make(i)) then return false end
  end
  return true
end
local function use(t) return t[1] end
local function make(i) return maker:make(i) end
local function run(n)
  for i = 1, n do
    if not use(make(i)) then return false end
  end
  return true
end
assert(maker:run(20))
seen[20] = nil
assert(run(20))
print("ok")
