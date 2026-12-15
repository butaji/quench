-- Layout corpus: a sender hands each temporary queue to a receiver by tail
-- call. Dropped packets occupy their slots as false. Run long enough for
-- collections to interrupt the chain of calls.
local function receive(queue)
    local bytes = 0
    for i = 1, #queue do
        if queue[i] then bytes = bytes + queue[i] end
    end
    return bytes
end

local function transfer(seed)
    local queue = {}
    for i = 1, 256 do queue[i] = i % 7 ~= 0 and (seed + i) % 256 end
    return receive(queue)
end

local function drain(rounds)
    local total = 0
    for i = 1, rounds do total = total + transfer(i) end
    return total
end

-- The 220 delivered positions each see every byte value once.
local bytes = drain(256)
assert(bytes == 220 * 255 * 128)
print(bytes)
