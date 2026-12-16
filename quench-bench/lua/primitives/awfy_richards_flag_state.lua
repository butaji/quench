-- AWFY Richards primitive: task-state transitions as boolean flags set by methods, then branched on together.
local rounds = tonumber(arg and arg[1]) or 8000000
local S = {}
S.__index = S
function S:running() self.pending, self.waiting, self.holding = false, false, false return self end
function S:waiting_now() self.pending, self.holding, self.waiting = false, false, true return self end
function S:packet() self.pending, self.waiting, self.holding = true, false, false return self end
function S:is_blocked() return self.holding or (not self.pending and self.waiting) end
local st = setmetatable({}, S):running()
local count = 0
for i = 1, rounds do
    if i % 3 == 0 then st:waiting_now()
    elseif i % 3 == 1 then st:packet()
    else st:running() end
    if st:is_blocked() then count = count + 1 end
end
print(count)
