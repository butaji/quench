local rounds = 0
local Range = {}
Range.__index = Range
function Range:any(ask)
  for i = self.first, self.after - 1 do
    rounds = rounds + 1
    if ask(self.items[i]) then return true end
  end
  return false
end
function Range:each(run)
  for i = self.first, self.after - 1 do run(self.items[i]) end
end
local range = setmetatable({ first = 1, after = 4, items = { 5, 6, 7 } }, Range)
assert(range:any(function(x) return x == 6 end))
assert(rounds == 2, "a loop that ends early ran twice")
range:each(function(x) rounds = rounds + x end)
assert(rounds == 20, "a loop that ends by itself ran twice")
assert(not range:any(function(x) return false end))
assert(rounds == 23, "a loop asked for its answer ran twice")
print("ok")
