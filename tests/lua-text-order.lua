local function first(x) if x < 'b' then return 1 else return 2 end end
local t = {1, 2, 3}
print(first('a'), first('c'), #t, 'Lua 5.4' < 'Lua 5.3')
