-- awfy primitive: for j = 3, 1, -1 do x = j end: a numeric for loop with a negative step (three steps per outer iteration)
local N = tonumber(arg and arg[1]) or 1000
local x = 0
for i = 1, N do
  for j = 3, 1, -1 do
    x = j
  end
end
print(x)
