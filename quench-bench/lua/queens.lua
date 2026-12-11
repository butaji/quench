-- Count N-queens solutions with backtracking.
local function solve(n)
  local cols, diag1, diag2 = {}, {}, {}
  local count = 0

  local function place(row)
    if row > n then
      count = count + 1
      return
    end
    for c = 1, n do
      local d1 = row + c
      local d2 = row - c + n
      if not cols[c] and not diag1[d1] and not diag2[d2] then
        cols[c], diag1[d1], diag2[d2] = true, true, true
        place(row + 1)
        cols[c], diag1[d1], diag2[d2] = false, false, false
      end
    end
  end

  place(1)
  return count
end

local MAX_N = 12
for n = 4, MAX_N do
  print(n .. " queens: " .. solve(n) .. " solutions")
end
