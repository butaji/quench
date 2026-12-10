-- The Computer Language Benchmarks Game: fasta (Lua 5.4)
local Last = 42
local function random(max)
  local y = (Last * 3877 + 29573) % 139968
  Last = y
  return (max * y) / 139968
end

local function make_bisect(tab)
  local bisect = {}
  local c = 0
  for i = 1, #tab do
    local t = tab[i]
    c = c + t[2]
    bisect[i] = { c, string.byte(t[1]) }
  end
  return bisect
end

local alu =
  "GGCCGGGCGCGGTGGCTCACGCCTGTAATCCCAGCACTTTGG" ..
  "GAGGCCGAGGCGGGCGGATCACCTGAGGTCAGGAGTTCGAGA" ..
  "CCAGCCTGGCCAACATGGTGAAACCCCGTCTCTACTAAAAAT" ..
  "ACAAAAATTAGCCGGGCGTGGTGGCGCGCGCCTGTAATCCCC" ..
  "AGCTACTCGGGAGGCTGAGGCAGGAGAATCGCTTGAACCCGG" ..
  "GAGGCGGAGGTTGCAGTGAGCCGAGATCGCGCCACTGCACTC" ..
  "CAGCCTGGGCGACAGAGCGAGACTCCGTCTCAAAAA"

local iub = make_bisect({
  { "a", 0.27 }, { "c", 0.12 }, { "g", 0.12 }, { "t", 0.27 },
  { "B", 0.02 }, { "D", 0.02 }, { "H", 0.02 }, { "K", 0.02 },
  { "M", 0.02 }, { "N", 0.02 }, { "R", 0.02 }, { "S", 0.02 },
  { "V", 0.02 }, { "W", 0.02 }, { "Y", 0.02 },
})

local homosapiens = make_bisect({
  { "a", 0.3029549426680 },
  { "c", 0.1979883004921 },
  { "g", 0.1975473066391 },
  { "t", 0.3015094502008 },
})

local hash = 0
local total = 0

local function make_repeat_fasta(s, n)
  local len = #s
  local s2 = s .. s
  local pos = 1
  local acc = 0
  for count = 1, n, 60 do
    local m = n - count + 1
    if m > 60 then m = 60 end
    local chunk = string.sub(s2, pos, pos + m - 1)
    acc = acc + #chunk + string.byte(chunk, 1)
    pos = pos + m
    if pos > len then pos = pos - len end
  end
  hash = (hash * 31 + acc) % 1000000007
  total = total + n
end

local function make_random_fasta(tab, n)
  local len = #tab
  local acc = 0
  for i = 1, n do
    local r = random(1.0)
    local lo, hi = 1, len
    while lo < hi do
      local mid = math.floor((lo + hi) * 0.5)
      if r < tab[mid][1] then hi = mid else lo = mid + 1 end
    end
    acc = (acc * 131 + tab[lo][2]) % 1000000007
  end
  hash = (hash * 31 + acc) % 1000000007
  total = total + n
end

local N = tonumber(arg and arg[1]) or 100000
make_repeat_fasta(alu, N * 2)
make_random_fasta(iub, N * 3)
make_random_fasta(homosapiens, N * 5)
io.write(string.format("%d %d\n", total, hash))
