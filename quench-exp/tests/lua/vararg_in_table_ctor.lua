local function three() return 1, 2, 3 end
local a = {three(), three()}
local b = {three(), nil}
local c = {n = select("#", three()), three()}
print(#a, #b, c.n, #c)
print(string.format("%d-%d-%d", three()))
