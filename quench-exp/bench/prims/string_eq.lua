-- awfy primitive: if c == 'red' then x = i end: string equality against a literal, compare-and-branch
local N = tonumber(arg and arg[1]) or 1000
local c = 'red' local x = 0
for i = 1, N do
  if c == 'red' then x = i end
end
print(x)
