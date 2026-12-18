local grid = {}
for r = 1, 3 do grid[r] = {} for c = 1, 3 do grid[r][c] = r * c end end
print(grid[2][3], #grid, #grid[1])
local m = {["key with space"] = 1, [10] = "ten", [true] = "t"}
print(m["key with space"], m[10], m[true], m[10.0])
