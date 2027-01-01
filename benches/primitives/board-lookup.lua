-- Ask every candidate square on eight boards with successive queen prefixes.
local row_for = {1, 5, 8, 6, 3, 7, 2, 4}
local Board = {}
Board.__index = Board
function Board.new(column)
  local board = {rows = {}, maxs = {}, mins = {}}
  for i = 1, 8 do board.rows[i] = true end
  for i = 1, 16 do board.maxs[i], board.mins[i] = true, true end
  for c = 1, column - 1 do
    local r = row_for[c]
    board.rows[r], board.maxs[c + r], board.mins[c - r + 8] = false, false, false
  end
  return setmetatable(board, Board)
end
function Board:get_row_column(r, c)
  return self.rows[r] and self.maxs[c + r] and self.mins[c - r + 8]
end
local boards = {}
for c = 1, 8 do boards[c] = Board.new(c) end
local sum = 0
for round = 1, tonumber(arg[1]) do
  for c = 1, 8 do
    local board = boards[c]
    for r = 1, 8 do
      if board:get_row_column(r, c) then sum = sum + r end
    end
  end
end
print(sum)
