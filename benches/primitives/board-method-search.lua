local Board = {}

function Board:queens()
  self.free_rows = {true, true, true, true, true, true, true, true}
  self.free_maxs = {true, true, true, true, true, true, true, true,
                    true, true, true, true, true, true, true, true}
  self.free_mins = {true, true, true, true, true, true, true, true,
                    true, true, true, true, true, true, true, true}
  self.queen_rows = {-1, -1, -1, -1, -1, -1, -1, -1}
  return self:place_queen(1)
end

function Board:get_row_column(r, c)
  return self.free_rows[r] and self.free_maxs[c + r] and self.free_mins[c - r + 8]
end

function Board:set_row_column(r, c, v)
  self.free_rows[r] = v
  self.free_maxs[c + r] = v
  self.free_mins[c - r + 8] = v
end

function Board:place_queen(c)
  for r = 1, 8 do
    if self:get_row_column(r, c) then
      self.queen_rows[r] = c
      self:set_row_column(r, c, false)
      if c == 8 then return true end
      if self:place_queen(c + 1) then return true end
      self:set_row_column(r, c, true)
    end
  end
  return false
end

local board = Board
local sum = 0
for _ = 1, tonumber(arg[1]) do
  if board:queens() then
    for r = 1, 8 do sum = sum + r * board.queen_rows[r] end
  end
end
print(sum)
