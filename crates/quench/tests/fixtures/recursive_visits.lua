local counter = { visits = 0 }
function counter:count(node)
    self.visits = self.visits + 1
    if node then
        return 1 + self:count(node.next)
    end
    return 0
end
local list = {next = {next = {}}}
local sum = 0
for i = 1, 20000 do
    sum = sum + counter:count(list)
end
print(sum, counter.visits)
