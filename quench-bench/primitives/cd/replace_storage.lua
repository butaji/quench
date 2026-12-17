local function append(v, i)
  if i > v.storage.n then
    v.storage = {n = 2 * v.storage.n}
  end
end

local has_arg = arg[1]
local v = {last = 1, storage = {n = has_arg and 6 or 10}}
for i = 1, 21 do append(v, i) end
print(v.storage.n)
