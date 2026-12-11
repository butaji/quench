-- Fannkuch-redux: count pancake flips over all permutations in lexicographic order.

-- Flip the first perm[0]+1 elements until the first element is 0. Destroys perm.
local function count_flips(perm)
  local flips = 0
  local first = perm[0]
  while first ~= 0 do
    local i, j = 0, first
    while i < j do
      perm[i], perm[j] = perm[j], perm[i]
      i = i + 1
      j = j - 1
    end
    flips = flips + 1
    first = perm[0]
  end
  return flips
end

-- Advance perm to its lexicographic successor; false when none is left.
local function next_permutation(perm, n)
  local i = n - 2
  while i >= 0 and perm[i] > perm[i + 1] do
    i = i - 1
  end
  if i < 0 then
    return false
  end
  local j = n - 1
  while perm[j] < perm[i] do
    j = j - 1
  end
  perm[i], perm[j] = perm[j], perm[i]
  local lo, hi = i + 1, n - 1
  while lo < hi do
    perm[lo], perm[hi] = perm[hi], perm[lo]
    lo = lo + 1
    hi = hi - 1
  end
  return true
end

local function fannkuch(n)
  local perm, work = {}, {}
  for i = 0, n - 1 do
    perm[i] = i
  end
  local max_flips, checksum, index = 0, 0, 0
  repeat
    for i = 0, n - 1 do
      work[i] = perm[i]
    end
    local flips = count_flips(work)
    if flips > max_flips then
      max_flips = flips
    end
    if index % 2 == 0 then
      checksum = checksum + flips
    else
      checksum = checksum - flips
    end
    index = index + 1
  until not next_permutation(perm, n)
  return checksum, max_flips
end

local N = 9
local ROUNDS = 4
local checksum, max_flips
for _ = 1, ROUNDS do
  checksum, max_flips = fannkuch(N)
end
print("n = " .. N)
print("rounds = " .. ROUNDS)
print("checksum = " .. checksum)
print("max flips = " .. max_flips)
