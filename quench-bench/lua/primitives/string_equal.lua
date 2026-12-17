local N = tonumber(arg and arg[1]) or 0
local text = '{"key": [1, 2.5, "v"], "b": true}'
local len, hits = #text, 0
for i = 1, N do
  local c = string.sub(text, i % len + 1, i % len + 1)
  if c == '"' or c == ',' or c == '[' then hits = hits + 1 end
end
print(hits)
