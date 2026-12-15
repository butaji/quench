local first = {k = 41}
local second = {k = 42}
local mt = {__index = first}
local shared = setmetatable({}, mt)
local own = setmetatable({k = 7}, mt)
local function warm(receiver) return receiver.k end

for i = 1, 64 do assert(warm(shared) == 41) end
print(warm(shared), warm(own))
mt.__index = second
local fresh = setmetatable({}, mt)
print(warm(shared), shared.k, fresh.k, warm(fresh), own.k)
rawset(shared, 'k', 9)
mt.__index = {k = 43}
local newest = setmetatable({}, mt)
print(warm(shared), shared.k, fresh.k, newest.k, own.k)
mt.__index = nil
print(warm(fresh) == nil, newest.k == nil, shared.k, own.k)
