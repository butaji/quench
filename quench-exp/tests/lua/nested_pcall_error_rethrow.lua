local function E(e) return (tostring(e):gsub("^[^:]*:%d+: ", "")) end

local ok, e = pcall(function()
  local ok2, e2 = pcall(error, "inner")
  error("outer:" .. E(e2), 0)
end)
print(ok, e)
print(select(2, pcall(error, setmetatable({}, {__index = {msg = "obj"}}))).msg)
