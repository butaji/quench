-- A fixed heap of tables, texts, floats and closures, collected in full as often as asked.
-- The text of the start place comes first, so that every place lays the heap out differently.
local n = tonumber(arg[1])
local kept = { [0] = arg[2] .. n }
for i = 1, 4000 do
  local k = i
  kept[i] = { i, name = "text" .. i, half = i / 2, before = kept[i // 2], get = function() return k end }
end
for _ = 1, n do collectgarbage() end
print(kept[4000].before.get() == 2000 and "ok")
