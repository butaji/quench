-- Cross both signed 32-bit limits after warming the integer loop.
-- A failed narrow advance must leave the counter and trip count intact.
local function scan(first, limit, step)
    local count, last = 0, first
    for i = first, limit, step do
        count = count + 1
        last = i
    end
    print(count, last)
end
scan(2147383647, 2147483651, 1)
scan(-2147383648, -2147483652, -1)
-- The last advance may overflow even though the last visible value fits.
scan(2147283647, 2147483647, 2)
scan(-2147283648, -2147483648, -2)
scan(1, 0, 1)
scan(1, 1, 1)
