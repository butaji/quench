-- AWFY List methods and algorithms, derived from benchmarks/Lua/list.lua.
-- Copyright (c) 2016 Francois Perrad <francois.perrad@gadz.org>
-- MIT license; see quench-bench/lua/awfy/list.lua.

local args = arg or {}
local rounds = tonumber(args[1]) or 0
local primitive = args[2] or 'own_walk'

local Element = {_CLASS = 'Element'}
function Element.new(v)
    return setmetatable({val = v, next = nil}, {__index = Element})
end
function Element:length()
    if not self.next then return 1 end
    return 1 + self.next:length()
end

local list = {}
function list:make_list(length)
    if length == 0 then return nil end
    local element = Element.new(length)
    element.next = self:make_list(length - 1)
    return element
end
function list:is_shorter_than(x, y)
    local x_tail, y_tail = x, y
    while y_tail do
        if not x_tail then return true end
        x_tail = x_tail.next
        y_tail = y_tail.next
    end
    return false
end
function list:tail(x, y, z)
    if self:is_shorter_than(y, x) then
        return self:tail(self:tail(x.next, y, z),
                         self:tail(y.next, z, x),
                         self:tail(z.next, x, y))
    end
    return z
end

local function own_walk()
    local c = list:make_list(6)
    local total = 0
    for _ = 1, rounds do
        local x = c
        while x do total = total + 1; x = x.next end
    end
    return total
end
local function new_and_link()
    local total = 0
    for _ = 1, rounds do
        local x = list:make_list(6)
        if x.val == 6 and x.next.val == 5 then total = total + 1 end
    end
    return total
end
local function length()
    local b = list:make_list(10)
    local total = 0
    for _ = 1, rounds do total = total + b:length() end
    return total
end
local function direct_compare()
    local b, c = list:make_list(10), list:make_list(6)
    local shorter = list.is_shorter_than
    local total = 0
    for _ = 1, rounds do
        if shorter(list, c, b) and not shorter(list, b, c) then total = total + 1 end
    end
    return total
end
local function method_compare()
    local b, c = list:make_list(10), list:make_list(6)
    local total = 0
    for _ = 1, rounds do
        if list:is_shorter_than(c, b) and not list:is_shorter_than(b, c) then total = total + 1 end
    end
    return total
end
local function tail_base()
    local a, b, c = list:make_list(15), list:make_list(10), list:make_list(6)
    local total = 0
    for _ = 1, rounds do if list:tail(c, b, a) == a then total = total + 1 end end
    return total
end
local function tail_recursive()
    local a, b, c = list:make_list(15), list:make_list(10), list:make_list(6)
    local total = 0
    for _ = 1, rounds do if list:tail(a, b, c) == b then total = total + 1 end end
    return total
end

-- Stable grouping changes only the replay order. Each bucket holds
-- alternating references to the original left and right suffixes.
local function group_pairs(xs, ys, order)
    local buckets, last = {}, 0
    for i = 1, #xs do
        local x, y = xs[i].val, ys[i].val
        local exit = x < y and 0 or x == y and 1 or 2
        local depth = math.min(x, y)
        local key = order == 'by_exit' and exit or order == 'by_depth' and depth or 3 * depth + exit
        local bucket = buckets[key]
        if not bucket then
            bucket = {}
            buckets[key] = bucket
            if key > last then last = key end
        end
        bucket[#bucket + 1] = xs[i]
        bucket[#bucket + 1] = ys[i]
    end
    local pos = 1
    for key = 0, last do
        local bucket = buckets[key]
        if bucket then
            for i = 1, #bucket, 2 do
                xs[pos], ys[pos] = bucket[i], bucket[i + 1]
                pos = pos + 1
            end
        end
    end
end

-- Each node's val is its remaining length. Record the comparator inputs once
-- in tail's evaluation order, preserving shared suffixes and both exit paths.
local function paired_walk()
    local xs, ys = {}, {}
    local function record(x, y, z)
        xs[#xs + 1], ys[#ys + 1] = y, x
        if y.val < x.val then
            return record(record(x.next, y, z),
                          record(y.next, z, x),
                          record(z.next, x, y))
        end
        return z
    end
    -- A common suffix extension preserves every decision and adds exactly
    -- 16 paired steps per comparison. Only the unextended run scores.
    local extra = args[3] == 'extended' and 16 or 0
    record(list:make_list(15 + extra), list:make_list(10 + extra), list:make_list(6 + extra))
    -- Remove an equal prefix from both operands until just one paired
    -- step remains. Keep the original suffixes and the replay loop.
    local terminal = args[3] == 'terminal'
    if terminal or args[3] == 'single' then
        for i = 1, #xs do
            local x, y = xs[i], ys[i]
            while x.next and y.next do
                x, y = x.next, y.next
            end
            if terminal then
                -- false preserves both the nil exit and the dense replay length.
                x, y = x.next or false, y.next or false
            end
            xs[i], ys[i] = x, y
        end
    end
    if args[3] == 'by_exit' or args[3] == 'by_depth' or args[3] == 'by_both' then
        group_pairs(xs, ys, args[3])
    end
    local total = 0
    for _ = 1, rounds do
        for i = 1, #xs do
            if list:is_shorter_than(xs[i], ys[i]) then total = total + i end
        end
    end
    return total
end

local kernels = {
    paired_walk = paired_walk,
    own_walk = own_walk,
    new_and_link = new_and_link,
    length = length,
    direct_compare = direct_compare,
    method_compare = method_compare,
    tail_base = tail_base,
    tail_recursive = tail_recursive,
}
local kernel = kernels[primitive]
if not kernel then error('unknown List primitive: ' .. primitive) end
print(kernel())
