-- One field site alternates between a present link and the missing terminal link.
local reader = {n = 0}
function reader:count(node)
    if node then
        return 1 + self:count(node.next)
    end
    return 0
end
local list = {next = {next = {}}}
local sum = 0
for i = 1, 8 do
    sum = sum + reader:count(list)
end
print(sum)
