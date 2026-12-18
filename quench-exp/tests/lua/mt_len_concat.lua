local L = setmetatable({}, {__len = function() return 42 end, __concat = function(a, b)
  local function s(x) return type(x) == "table" and "L" or tostring(x) end
  return s(a) .. "+" .. s(b)
end})
print(#L, L .. "x", "x" .. L, 1 .. L)
print(#"four", #{1, 2})
