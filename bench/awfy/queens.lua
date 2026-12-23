--@license

local queens = {} do
setmetatable(queens, {__index = require'benchmark'})

function queens:benchmark ()
    self.board_size = 8 * self.scale
    local result = true
    for _ = 1, 10 do
        result = result and self:queens()
    end
    return result
end

function queens:verify_result (result)
    return result
end

function queens:queens ()
    local n = self.board_size
    self.free_rows  = {}
    self.free_maxs  = {}
    self.free_mins  = {}
    self.queen_rows = {}
    for i = 1, n do
        self.free_rows[i]  = true
        self.queen_rows[i] = -1
    end
    for i = 1, 2 * n do
        self.free_maxs[i] = true
        self.free_mins[i] = true
    end
    return self:place_queen(1)
end

function queens:place_queen (c)
    local n = self.board_size
    for r = 1, n do
        if self:get_row_column(r, c) then
            self.queen_rows[r] = c
            self:set_row_column(r, c, false)
            if c == n then
                return true
            end
            if self:place_queen(c + 1) then
                return true
            end
            self:set_row_column(r, c, true)
        end
    end
    return false
end

function queens:get_row_column (r, c)
    return self.free_rows[r] and self.free_maxs[c + r] and self.free_mins[c - r + self.board_size]
end

function queens:set_row_column (r, c, v)
    self.free_rows[r        ] = v
    self.free_maxs[c + r    ] = v
    self.free_mins[c - r + self.board_size] = v
end

end -- object queens

return queens
