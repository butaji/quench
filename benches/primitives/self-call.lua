-- Permute: only the calls of a method that calls itself in a loop, without the swaps: 8660 calls a round.
local P = {count = 0}
function P:permute (n)
  self.count = self.count + 1
  if n ~= 0 then
    local n1 = n - 1
    self:permute(n1)
    for i = n1, 1, -1 do self:permute(n1) end
  end
end
for r = 1, tonumber(arg[1]) do P:permute(6) P:permute(6) P:permute(6) P:permute(6) end
print(P.count)
