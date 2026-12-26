(count whole 1000 "local function count(n) local s = 0 for i = 1, n do s = s + i end return s end"
  "function count(n) { let s = 0; for (let i = 1; i <= n; i++) s = s + i; return s; }"
  "static NUM count(NUM n) { NUM s = 0; FOR (i, 1, n) s = ADD(s, i); return s; }")
(count_down whole 1000 "local function count_down(n) local s = 0 while n > 0 do s = s + n n = n - 1 end return s end"
  "function count_down(n) { let s = 0; while (n > 0) { s = s + n; n = n - 1; } return s; }"
  "static NUM count_down(NUM n) { NUM s = 0; ENTER; WHILE (LT(0, n)) { s = ADD(s, n); n = SUB(n, 1); } return s; }")
(step_two whole 1000 "local function step_two(n) local s = 0 for i = 0, n, 2 do s = s + i end return s end"
  "function step_two(n) { let s = 0; for (let i = 0; i <= n; i += 2) s = s + i; return s; }"
  "static NUM step_two(NUM n) { NUM s = 0; for (NUM i = (ENTER, 0); W, W, i <= n; passes++, W, W, i += 2) s = ADD(s, \
   i); return s; }")
(nested whole 40
  "local function nested(n) local s = 0 for i = 1, n do for j = 1, n do s = s + i * j end end return s end"
  "function nested(n) { let s = 0; for (let i = 1; i <= n; i++) for (let j = 1; j <= n; j++) s = s + i * j; return s; }"
  "static NUM nested(NUM n) { NUM s = 0; FOR (i, 1, n) FOR (j, 1, n) s = ADD(s, MUL(i, j)); return s; }")
(triangle whole 40
  "local function triangle(n) local s = 0 for i = 1, n do for j = i, n do s = s + j - i end end return s end"
  "function triangle(n) { let s = 0; for (let i = 1; i <= n; i++) for (let j = i; j <= n; j++) s = s + j - i; return \
   s; }"
  "static NUM triangle(NUM n) { NUM s = 0; FOR (i, 1, n) FOR (j, i, n) s = SUB(ADD(s, j), i); return s; }")
(two_ends whole 1000
  "local function two_ends(n) local i, j, s = 0, n, 0 while i < j do s = s + j - i i = i + 1 j = j - 1 end return s end"
  "function two_ends(n) { let i = 0, j = n, s = 0; while (i < j) { s = s + j - i; i++; j--; } return s; }"
  "static NUM two_ends(NUM n) { NUM i = 0, j = n, s = 0; ENTER; WHILE (LT(i, j)) { s = SUB(ADD(s, j), i); i = ADD(i, \
   1); j = SUB(j, 1); } return s; }")
(rem_const whole 1000 "local function rem_const(n) local s = 0 for i = 1, n do s = s + i % 7 end return s end"
  "function rem_const(n) { let s = 0; for (let i = 1; i <= n; i++) s = s + i % 7; return s; }"
  "static NUM rem_const(NUM n) { NUM s = 0; FOR (i, 1, n) s = ADD(s, MOD(i, 7)); return s; }")
(rem_var whole 1000 "local function rem_var(n) local s = 0 for i = 1, n do s = s + n % i end return s end"
  "function rem_var(n) { let s = 0; for (let i = 1; i <= n; i++) s = s + n % i; return s; }"
  "static NUM rem_var(NUM n) { NUM s = 0; FOR (i, 1, n) s = ADD(s, MOD(n, i)); return s; }")
(div_const whole 1000 "local function div_const(n) local s = 0 for i = 1, n do s = s + i // 3 end return s end"
  "function div_const(n) { let s = 0; for (let i = 1; i <= n; i++) s = s + Math.floor(i / 3); return s; }"
  "static NUM div_const(NUM n) { NUM s = 0; FOR (i, 1, n) s = ADD(s, DIV(i, 3)); return s; }")
(div_var whole 1000 "local function div_var(n) local s = 0 for i = 1, n do s = s + n // i end return s end"
  "function div_var(n) { let s = 0; for (let i = 1; i <= n; i++) s = s + Math.floor(n / i); return s; }"
  "static NUM div_var(NUM n) { NUM s = 0; FOR (i, 1, n) s = ADD(s, DIV(n, i)); return s; }")
(even_odd whole 1000
  "local function even_odd(n) local s = 0 for i = 1, n do if i % 2 == 0 then s = s + i else s = s - 1 end end return s \
   end"
  "function even_odd(n) { let s = 0; for (let i = 1; i <= n; i++) if (i % 2 === 0) s = s + i; else s = s - 1; return \
   s; }"
  "static NUM even_odd(NUM n) { NUM s = 0; FOR (i, 1, n) IF (EQ(MOD(i, 2), 0)) s = ADD(s, i); else s = SUB(s, 1); \
   return s; }")
(fizz whole 1000
  "local function fizz(n) local s = 0 for i = 1, n do if i % 15 == 0 then s = s + 15 elseif i % 5 == 0 then s = s + 5 \
   elseif i % 3 == 0 then s = s + 3 end end return s end"
  "function fizz(n) { let s = 0; for (let i = 1; i <= n; i++) if (i % 15 === 0) s = s + 15; else if (i % 5 === 0) s = \
   s + 5; else if (i % 3 === 0) s = s + 3; return s; }"
  "static NUM fizz(NUM n) { NUM s = 0; FOR (i, 1, n) IF (EQ(MOD(i, 15), 0)) s = ADD(s, 15); else IF (EQ(MOD(i, 5), 0)) \
   s = ADD(s, 5); else IF (EQ(MOD(i, 3), 0)) s = ADD(s, 3); return s; }")
(leap whole 2000
  "local function leap(n) local s = 0 for y = 1, n do if y % 4 == 0 and (y % 100 ~= 0 or y % 400 == 0) then s = s + 1 \
   end end return s end"
  "function leap(n) { let s = 0; for (let y = 1; y <= n; y++) if (y % 4 === 0 && (y % 100 !== 0 || y % 400 === 0)) s = \
   s + 1; return s; }"
  "static NUM leap(NUM n) { NUM s = 0; FOR (y, 1, n) IF (AND(EQ(MOD(y, 4), 0), OR(!EQ(MOD(y, 100), 0), EQ(MOD(y, 400), \
   0)))) s = ADD(s, 1); return s; }")
(primes whole 400
  "local function primes(n) local c = 0 for i = 2, n do local p, d = 1, 2 while d * d <= i do if i % d == 0 then p = 0 \
   break end d = d + 1 end c = c + p end return c end"
  "function primes(n) { let c = 0; for (let i = 2; i <= n; i++) { let p = 1; for (let d = 2; d * d <= i; d++) if (i % \
   d === 0) { p = 0; break; } c = c + p; } return c; }"
  "static NUM primes(NUM n) { NUM c = 0; FOR (i, 2, n) { NUM p = 1, d = 2; ENTER; WHILE (!LT(i, MUL(d, d))) { IF \
   (EQ(MOD(i, d), 0)) { p = 0; break; } d = ADD(d, 1); } c = ADD(c, p); } return c; }")
(gcds whole 60
  "local function gcds(n) local s = 0 for i = 1, n do for j = 1, n do local a, b = i, j while b ~= 0 do a, b = b, a % \
   b end s = s + a end end return s end"
  "function gcds(n) { let s = 0; for (let i = 1; i <= n; i++) for (let j = 1; j <= n; j++) { let a = i, b = j; while \
   (b !== 0) { const t = a % b; a = b; b = t; } s = s + a; } return s; }"
  "static NUM gcds(NUM n) { NUM s = 0; FOR (i, 1, n) FOR (j, 1, n) { NUM a = i, b = j; ENTER; WHILE (!EQ(b, 0)) { NUM \
   t = MOD(a, b); a = b; b = t; } s = ADD(s, a); } return s; }")
(gcd_calls whole 60
  "local function gcds_f(a, b) while b ~= 0 do a, b = b, a % b end return a end\nlocal function gcd_calls(n) local s = \
   0 for i = 1, n do for j = 1, n do s = s + gcds_f(i, j) end end return s end"
  "function gcds_f(a, b) { while (b !== 0) { const t = a % b; a = b; b = t; } return a; }\nfunction gcd_calls(n) { let \
   s = 0; for (let i = 1; i <= n; i++) for (let j = 1; j <= n; j++) s = s + gcds_f(i, j); return s; }"
  "static NUM gcds_f(NUM a, NUM b) { ENTER; WHILE (!EQ(b, 0)) { NUM t = MOD(a, b); a = b; b = t; } return a; }\nstatic \
   NUM gcd_calls(NUM n) { NUM s = 0; FOR (i, 1, n) FOR (j, 1, n) s = ADD(s, CALL(gcds_f(i, j))); return s; }")
(power_mod whole 100
  "local function power_mod(n) local s = 0 for i = 1, n do local b, e, r = i, 65537, 1 while e > 0 do if e % 2 == 1 \
   then r = r * b % 10007 end b = b * b % 10007 e = e // 2 end s = s + r end return s end"
  "function power_mod(n) { let s = 0; for (let i = 1; i <= n; i++) { let b = i, e = 65537, r = 1; while (e > 0) { if \
   (e % 2 === 1) r = r * b % 10007; b = b * b % 10007; e = Math.floor(e / 2); } s = s + r; } return s; }"
  "static NUM power_mod(NUM n) { NUM s = 0; FOR (i, 1, n) { NUM b = i, e = 65537, r = 1; ENTER; WHILE (LT(0, e)) { IF \
   (EQ(MOD(e, 2), 1)) r = MOD(MUL(r, b), 10007); b = MOD(MUL(b, b), 10007); e = DIV(e, 2); } s = ADD(s, r); } return \
   s; }")
(lcg whole 1000
  "local function lcg(n) local x, s = 42, 0 for i = 1, n do x = (x * 1103 + 12345) % 65536 s = s + x % 10 end return s \
   end"
  "function lcg(n) { let x = 42, s = 0; for (let i = 1; i <= n; i++) { x = (x * 1103 + 12345) % 65536; s = s + x % 10; \
   } return s; }"
  "static NUM lcg(NUM n) { NUM x = 42, s = 0; FOR (i, 1, n) { x = MOD(ADD(MUL(x, 1103), 12345), 65536); s = ADD(s, \
   MOD(x, 10)); } return s; }")
(digit_sum whole 500
  "local function digit_sum(n) local s = 0 for i = 1, n do local m = i while m > 0 do s = s + m % 10 m = m // 10 end \
   end return s end"
  "function digit_sum(n) { let s = 0; for (let i = 1; i <= n; i++) { let m = i; while (m > 0) { s = s + m % 10; m = \
   Math.floor(m / 10); } } return s; }"
  "static NUM digit_sum(NUM n) { NUM s = 0; FOR (i, 1, n) { NUM m = i; ENTER; WHILE (LT(0, m)) { s = ADD(s, MOD(m, \
   10)); m = DIV(m, 10); } } return s; }")
(reversed whole 500
  "local function reversed(n) local s = 0 for i = 1, n do local m, r = i, 0 while m > 0 do r = r * 10 + m % 10 m = m \
   // 10 end if r == i then s = s + 1 end end return s end"
  "function reversed(n) { let s = 0; for (let i = 1; i <= n; i++) { let m = i, r = 0; while (m > 0) { r = r * 10 + m % \
   10; m = Math.floor(m / 10); } if (r === i) s = s + 1; } return s; }"
  "static NUM reversed(NUM n) { NUM s = 0; FOR (i, 1, n) { NUM m = i, r = 0; ENTER; WHILE (LT(0, m)) { r = ADD(MUL(r, \
   10), MOD(m, 10)); m = DIV(m, 10); } IF (EQ(r, i)) s = ADD(s, 1); } return s; }")
(collatz whole 60
  "local function collatz(n) local most = 0 for i = 1, n do local x, c = i, 0 while x ~= 1 do if x % 2 == 0 then x = x \
   // 2 else x = 3 * x + 1 end c = c + 1 end if c > most then most = c end end return most end"
  "function collatz(n) { let most = 0; for (let i = 1; i <= n; i++) { let x = i, c = 0; while (x !== 1) { if (x % 2 \
   === 0) x = x / 2; else x = 3 * x + 1; c++; } if (c > most) most = c; } return most; }"
  "static NUM collatz(NUM n) { NUM most = 0; FOR (i, 1, n) { NUMBER x = i; NUM c = 0; ENTER; WHILE (!EQ(x, 1)) { IF \
   (EQ(REM(x, 2), 0)) x = HALF(x); else x = ADD(MUL(3, x), 1); c = ADD(c, 1); } IF (LT(most, c)) most = c; } return \
   most; }")
(bit_count whole 500
  "local function bit_count(n) local s = 0 for i = 1, n do local m = i while m ~= 0 do m = m & (m - 1) s = s + 1 end \
   end return s end"
  "function bit_count(n) { let s = 0; for (let i = 1; i <= n; i++) { let m = i; while (m !== 0) { m = m & (m - 1); s = \
   s + 1; } } return s; }"
  "static NUM bit_count(NUM n) { NUM s = 0; FOR (i, 1, n) { NUM m = i; ENTER; WHILE (!EQ(m, 0)) { m = BAND(m, SUB(m, \
   1)); s = ADD(s, 1); } } return s; }")
(bit_test whole 300
  "local function bit_test(n) local s = 0 for i = 1, n do for k = 0, 9 do s = s + ((i >> k) & 1) end end return s end"
  "function bit_test(n) { let s = 0; for (let i = 1; i <= n; i++) for (let k = 0; k <= 9; k++) s = s + ((i >> k) & 1); \
   return s; }"
  "static NUM bit_test(NUM n) { NUM s = 0; FOR (i, 1, n) FOR (k, 0, 9) s = ADD(s, BAND(SHR(i, k), 1)); return s; }")
(masks whole 1000
  "local function masks(n) local s = 0 for i = 1, n do s = (s ~ i) & 1023 s = s | (i & 5) end return s end"
  "function masks(n) { let s = 0; for (let i = 1; i <= n; i++) { s = (s ^ i) & 1023; s = s | (i & 5); } return s; }"
  "static NUM masks(NUM n) { NUM s = 0; FOR (i, 1, n) { s = BAND(XOR(s, i), 1023); s = BOR(s, BAND(i, 5)); } return s; \
   }")
(shift_hash whole 1000
  "local function shift_hash(n) local h = 7 for i = 1, n do h = ((h << 5) ~ (h >> 3) ~ i) & 65535 end return h end"
  "function shift_hash(n) { let h = 7; for (let i = 1; i <= n; i++) h = ((h << 5) ^ (h >> 3) ^ i) & 65535; return h; }"
  "static NUM shift_hash(NUM n) { NUM h = 7; FOR (i, 1, n) h = BAND(XOR(XOR(SHL(h, 5), SHR(h, 3)), i), 65535); return \
   h; }")
(biggest whole 1000
  "local function biggest(n) local m = 0 for i = 1, n do local v = i * 37 % 101 if v > m then m = v end end return m \
   end"
  "function biggest(n) { let m = 0; for (let i = 1; i <= n; i++) { const v = i * 37 % 101; if (v > m) m = v; } return \
   m; }"
  "static NUM biggest(NUM n) { NUM m = 0; FOR (i, 1, n) { NUM v = MOD(MUL(i, 37), 101); IF (LT(m, v)) m = v; } return \
   m; }")
(clamp whole 1000
  "local function clamp(n) local s = 0 for i = 1, n do s = s + math.max(10, math.min(i, 90)) end return s end"
  "function clamp(n) { let s = 0; for (let i = 1; i <= n; i++) s = s + Math.max(10, Math.min(i, 90)); return s; }"
  "static NUM clamp(NUM n) { NUM s = 0; FOR (i, 1, n) { NUM a = PICK(LT(i, 90), i, 90); s = ADD(s, PICK(LT(10, a), a, \
   10)); } return s; }")
(distance whole 1000 "local function distance(n) local s = 0 for i = 1, n do s = s + math.abs(i - 500) end return s end"
  "function distance(n) { let s = 0; for (let i = 1; i <= n; i++) s = s + Math.abs(i - 500); return s; }"
  "static NUM distance(NUM n) { NUM s = 0; FOR (i, 1, n) { NUM d = SUB(i, 500); s = ADD(s, PICK(LT(d, 0), SUB(0, d), \
   d)); } return s; }")
(flags whole 1000
  "local function flags(n) local on, s = false, 0 for i = 1, n do on = not on if on and i > 10 then s = s + 1 end end \
   return s end"
  "function flags(n) { let on = false, s = 0; for (let i = 1; i <= n; i++) { on = !on; if (on && i > 10) s = s + 1; } \
   return s; }"
  "static NUM flags(NUM n) { int on = 0; NUM s = 0; FOR (i, 1, n) { on = (W, !on); IF (AND(TRUE(on), LT(10, i))) s = \
   ADD(s, 1); } return s; }")
(stop_early whole 1000
  "local function stop_early(n) local s = 0 for i = 1, n do if i * i > 900 then break end s = s + i end return s end"
  "function stop_early(n) { let s = 0; for (let i = 1; i <= n; i++) { if (i * i > 900) break; s = s + i; } return s; }"
  "static NUM stop_early(NUM n) { NUM s = 0; FOR (i, 1, n) { IF (LT(900, MUL(i, i))) break; s = ADD(s, i); } return s; \
   }")
(skip whole 1000 "local function skip(n) local s = 0 for i = 1, n do if i % 3 ~= 0 then s = s + i end end return s end"
  "function skip(n) { let s = 0; for (let i = 1; i <= n; i++) { if (i % 3 === 0) continue; s = s + i; } return s; }"
  "static NUM skip(NUM n) { NUM s = 0; FOR (i, 1, n) { IF (EQ(MOD(i, 3), 0)) continue; s = ADD(s, i); } return s; }")
(fib_loop whole 70 "local function fib_loop(n) local a, b = 0, 1 for i = 1, n do a, b = b, a + b end return a end"
  "function fib_loop(n) { let a = 0, b = 1; for (let i = 1; i <= n; i++) { const t = a + b; a = b; b = t; } return a; }"
  "static NUM fib_loop(NUM n) { NUM a = 0, b = 1; FOR (i, 1, n) { NUM t = ADD(a, b); a = b; b = t; } return a; }")
(call_small whole 1000
  "local function call_small_f(a) return a * 3 + 1 end\nlocal function call_small(n) local s = 0 for i = 1, n do s = s \
   + call_small_f(i) end return s end"
  "function call_small_f(a) { return a * 3 + 1; }\nfunction call_small(n) { let s = 0; for (let i = 1; i <= n; i++) s \
   = s + call_small_f(i); return s; }"
  "static NUM call_small(NUM n) { NUM s = 0; FOR (i, 1, n) s = ADD(s, ADD(MUL(i, 3), 1)); return s; }")
(fib whole 14 "local function fib(n) if n < 2 then return n end return fib(n - 1) + fib(n - 2) end"
  "function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }"
  "static NUM fib(NUM n) { IF (LT(n, 2)) return n; return ADD(CALL(fib(SUB(n, 1))), CALL(fib(SUB(n, 2)))); }")
(tak whole 8
  "local function tak_f(x, y, z) if y >= x then return z end return tak_f(tak_f(x - 1, y, z), tak_f(y - 1, z, x), \
   tak_f(z - 1, x, y)) end\nlocal function tak(n) return tak_f(n, 4, 2) end"
  "function tak_f(x, y, z) { return y >= x ? z : tak_f(tak_f(x - 1, y, z), tak_f(y - 1, z, x), tak_f(z - 1, x, y)); \
   }\nfunction tak(n) { return tak_f(n, 4, 2); }"
  "static NUM tak_f(NUM x, NUM y, NUM z) { IF (GE(y, x)) return z; return CALL(tak_f(CALL(tak_f(SUB(x, 1), y, z)), \
   CALL(tak_f(SUB(y, 1), z, x)), CALL(tak_f(SUB(z, 1), x, y)))); }\nstatic NUM tak(NUM n) { return CALL(tak_f(n, 4, \
   2)); }")
(ping whole 400
  "local ping\nlocal function pong(n) if n < 1 then return 0 end return ping(n - 1) + 2 end\nfunction ping(n) if n < 1 \
   then return 0 end return pong(n - 1) + 1 end"
  "function pong(n) { return n < 1 ? 0 : ping(n - 1) + 2; }\nfunction ping(n) { return n < 1 ? 0 : pong(n - 1) + 1; }"
  "static NUM ping(NUM n);\nstatic NUM pong(NUM n) { IF (LT(n, 1)) return 0; return ADD(CALL(ping(SUB(n, 1))), 2); \
   }\nstatic NUM ping(NUM n) { IF (LT(n, 1)) return 0; return ADD(CALL(pong(SUB(n, 1))), 1); }")
(halves real 1000
  "local function halves(n) local x, s = 1.0, 0.0 for i = 1, n do s = s + x x = x * 0.5 end return s end"
  "function halves(n) { let x = 1, s = 0; for (let i = 1; i <= n; i++) { s = s + x; x = x * 0.5; } return s; }"
  "static double halves(NUM n) { double x = 1.0, s = 0.0; FOR (i, 1, n) { s = ADD(s, x); x = MUL(x, 0.5); } return s; \
   }")
(harmonic real 1000 "local function harmonic(n) local s = 0.0 for i = 1, n do s = s + 1 / i end return s end"
  "function harmonic(n) { let s = 0; for (let i = 1; i <= n; i++) s = s + 1 / i; return s; }"
  "static double harmonic(NUM n) { double s = 0.0; FOR (i, 1, n) s = ADD(s, FDIV(1.0, REAL(i))); return s; }")
(newton real 100
  "local function newton(n) local s = 0.0 for i = 1, n do local x = i + 0.5 for k = 1, 8 do x = 0.5 * (x + i / x) end \
   s = s + x end return s end"
  "function newton(n) { let s = 0; for (let i = 1; i <= n; i++) { let x = i + 0.5; for (let k = 1; k <= 8; k++) x = \
   0.5 * (x + i / x); s = s + x; } return s; }"
  "static double newton(NUM n) { double s = 0.0; FOR (i, 1, n) { double v = REAL(i), x = ADD(v, 0.5); FOR (k, 1, 8) x \
   = MUL(0.5, ADD(x, FDIV(v, x))); s = ADD(s, x); } return s; }")
(horner real 1000
  "local function horner(n) local s = 0.0 for i = 1, n do local x = i * 0.001 s = s + ((0.5 * x + 1.5) * x - 2.25) * x \
   end return s end"
  "function horner(n) { let s = 0; for (let i = 1; i <= n; i++) { const x = i * 0.001; s = s + ((0.5 * x + 1.5) * x - \
   2.25) * x; } return s; }"
  "static double horner(NUM n) { double s = 0.0; FOR (i, 1, n) { double x = MUL(REAL(i), 0.001); s = ADD(s, \
   MUL(SUB(MUL(ADD(MUL(0.5, x), 1.5), x), 2.25), x)); } return s; }")
(escape whole 40
  "local function escape(n) local s = 0 for i = 1, n do local c = i * 0.05 - 1.5 local x, y, k = 0.0, 0.0, 0 while k < \
   30 and x * x + y * y < 4.0 do local t = x * x - y * y + c y = 2.0 * x * y + 0.25 x = t k = k + 1 end s = s + k end \
   return s end"
  "function escape(n) { let s = 0; for (let i = 1; i <= n; i++) { const c = i * 0.05 - 1.5; let x = 0, y = 0, k = 0; \
   while (k < 30 && x * x + y * y < 4) { const t = x * x - y * y + c; y = 2 * x * y + 0.25; x = t; k++; } s = s + k; } \
   return s; }"
  "static NUM escape(NUM n) { NUM s = 0; FOR (i, 1, n) { double c = SUB(MUL(REAL(i), 0.05), 1.5), x = 0, y = 0; NUM k \
   = 0; ENTER; WHILE (AND(LT(k, 30), LT(ADD(MUL(x, x), MUL(y, y)), 4.0))) { double t = ADD(SUB(MUL(x, x), MUL(y, y)), \
   c); y = ADD(MUL(MUL(2.0, x), y), 0.25); x = t; k = ADD(k, 1); } s = ADD(s, k); } return s; }")
