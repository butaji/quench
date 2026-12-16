local methods = {}
function methods:value(i) return i end
local alias = methods

local function sum(n)
    local total = 0
    for i = 1, n do total = total + methods:value(i) end
    return total
end
local function repeat_sum()
    local result = 0
    for _ = 1, 60 do result = result + sum(2000) end
    print(result)
end

repeat_sum()
function alias:value(i) return 2 * i end
repeat_sum()
alias.value = nil
setmetatable(alias, {__index = {value = function(_, i) return 3 * i end}})
repeat_sum()

methods[0], methods[1], methods.length = 'zero', 'one', 17
table.insert(methods, 'two')
print(#methods, methods[0], methods[1], methods.length, table.remove(methods))
