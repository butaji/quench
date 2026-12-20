-- => 2\t3
local function counter() local n = 0 return function() n = n + 1 return n end end
local c = counter() c() print(c(), c())
