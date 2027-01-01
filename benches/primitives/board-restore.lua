-- Set and restore a queen's three occupancy fields, then check a moving slot.
local row_for = {1, 5, 8, 6, 3, 7, 2, 4}
local Board = {}
Board.__index = Board
function Board.new()
  local board = {rows = {}, maxs = {}, mins = {}}
  for i = 1, 8 do board.rows[i] = true end
  for i = 1, 16 do board.maxs[i], board.mins[i] = true, true end
  return setmetatable(board, Board)
end
function Board:set_row_column(r, c, value)
  self.rows[r] = value
  self.maxs[c + r] = value
  self.mins[c - r + 8] = value
end
local board = Board.new()
local sum = 0
for round = 1, tonumber(arg[1]) do
  for c = 1, 8 do board:set_row_column(row_for[c], c, false) end
  local k = (round - 1) % 8 + 1
  local r = row_for[k]
  if not board.rows[r] then sum = sum + 1 end
  if not board.maxs[k + r] then sum = sum + 1 end
  if not board.mins[k - r + 8] then sum = sum + 1 end
  for c = 1, 8 do board:set_row_column(row_for[c], c, true) end
  if board.rows[r] then sum = sum + 1 end
  if board.maxs[k + r] then sum = sum + 1 end
  if board.mins[k - r + 8] then sum = sum + 1 end
end
print(sum)
