-- AWFY Towers primitive: move records between linked stacks held in an array of piles (pop, set link, push).
local moves = tonumber(arg and arg[1]) or 5000000
local piles = {}
local function push(pile, disk)
    disk.next = piles[pile]
    piles[pile] = disk
end
local function pop(pile)
    local top = piles[pile]
    piles[pile] = top.next
    top.next = nil
    return top
end
for i = 13, 1, -1 do push(1, {size = i}) end
local done = 0
for i = 1, moves do
    local from = i % 3 + 1
    local to = (i + 1) % 3 + 1
    if piles[from] then
        push(to, pop(from))
        done = done + 1
    end
end
local check = 0
for p = 1, 3 do
    local d = piles[p]
    while d do check = (check + d.size * p) % 1000000007 d = d.next end
end
print(done, check)
