-- Storage leaf tables and size sequence from the stock SOM 16-bit generator.
local function next(random)
  random.seed = (random.seed * 1309 + 13849) % 65536
  return random.seed
end
local total, final = 0, 0
for _ = 1, tonumber(arg[1]) do
  local random = {seed = 74755}
  local leaves = {}
  for i = 1, 4096 do
    leaves[i] = {n = next(random) % 10 + 1}
  end
  for i = 1, 4096 do total = total + leaves[i].n end
  final = random.seed
end
print(total * 65536 + final)
