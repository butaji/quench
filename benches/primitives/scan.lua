local s = "alpha,beta,gamma,delta,epsilon,zeta,eta,theta,iota,kappa,lambda,mu,nu,xi,omicron,pi,rho,sigma,tau"
local sum, pos = 0, 1
for r = 0, tonumber(arg[1]) - 1 do
  local stop = string.find(s, ",", pos, true)
  local next = stop or #s + 1
  sum = sum + (next - pos) * (r % 7 + 1)
  pos = stop and next + 1 or 1
end
print(sum)
