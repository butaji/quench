var s = "alpha,beta,gamma,delta,epsilon,zeta,eta,theta,iota,kappa,lambda,mu,nu,xi,omicron,pi,rho,sigma,tau";
var rounds = +scriptArgs[1], sum = 0, pos = 0;
for (var r = 0; r < rounds; ++r) {
  var end = s.indexOf(",", pos);
  var next = end < 0 ? s.length : end;
  sum += (next - pos) * (r % 7 + 1);
  pos = end < 0 ? 0 : next + 1;
}
console.log(sum);
