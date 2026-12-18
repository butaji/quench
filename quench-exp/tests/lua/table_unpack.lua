-- table.unpack: default bounds, explicit bounds, holes, and the absent-table error.
local function res(ok, e)
  if type(e) == "string" then e = e:gsub("^[^:]*:%d+: ", "") end
  return ok, e
end
local t = {1, 2, nil, 4}
print(table.unpack({1, 2, 3}))
print(table.unpack(t, 1, 4))
print(table.unpack({1, 2, 3}, 2))
print(table.unpack({1, 2, 3}, 2, 3))
print(select("#", table.unpack({}, 1, 0)))
print(select("#", table.unpack({}, 5, 3)))
print(unpack)
print(res(pcall(function() return table.unpack() end)))
print(res(pcall(function() return table.unpack(nil, 1, 2) end)))
