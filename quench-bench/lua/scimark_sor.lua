-- SciMark SOR 2D matrix relaxation
local function sor_run(M, N, num_iterations)
  local omega = 1.25
  local omega_over_four = omega * 0.25
  local one_minus_omega = 1.0 - omega
  local G = {}
  for i = 1, M do
    local row = {}
    for j = 1, N do
      row[j] = ((i * 31 + j * 17) % 97) * 0.01
    end
    G[i] = row
  end
  local Mm1 = M - 1
  local Nm1 = N - 1
  for p = 1, num_iterations do
    for i = 2, Mm1 do
      local Gi = G[i]
      local Gim1 = G[i - 1]
      local Gip1 = G[i + 1]
      for j = 2, Nm1 do
        Gi[j] = omega_over_four * (Gim1[j] + Gip1[j] + Gi[j - 1] + Gi[j + 1]) + one_minus_omega * Gi[j]
      end
    end
  end
  local sum = 0.0
  for i = 1, M do
    local row = G[i]
    for j = 1, N do
      sum = sum + row[j]
    end
  end
  return sum
end

print(string.format("%.9f", sor_run(80, 80, 300)))
