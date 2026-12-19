-- awfy primitive: if f > 4.0 then c = c + 1: a float compare-and-branch against a float constant
local N = tonumber(arg and arg[1]) or 1000
local f = 5.5 local c = 0
for i = 1, N do
  if f > 4.0 then c = c + 1 end
end
print(c)
