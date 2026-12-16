-- Sum triangular layers of a truncated tetrahedron.
local top = tonumber(arg and arg[1]) or 1
local base = tonumber(arg and arg[2]) or 10
local blocks = 0
for side = top, base do
    local layer = 0
    for row = 1, side do layer = layer + row end
    blocks = blocks + layer
end
print(blocks)
