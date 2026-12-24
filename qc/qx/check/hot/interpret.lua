collectgarbage("stop")
local text = [[
local P = {} P.__index = P
function P.new() return setmetatable({ a = 1, b = 2, c = 3, n = 0 }, P) end
function P:step() self.n = self.n + self.a + self.c end
function P:run(rounds) for i = 1, rounds do self:step() end return self.n end
return P
]]
local P = {} P.__index = P
function P.new() return setmetatable({ a = 1, b = 2, c = 3, n = 0 }, P) end
function P:step() self.n = self.n + self.a + self.c end
function P:run(rounds) for i = 1, rounds do self:step() end return self.n end
local rounds = tonumber(arg[1])
print(P.new():run(rounds) == load(text)().new():run(rounds) and "ok" or "wrong")
