; math.qc: arithmetic and bitwise ops. One Block, R[a] = x op y: the unboxed fast path (two
; integers with an unboxed result, or two floats), else the exact runtime (coercion, metamethods,
; errors). A unary op is the binary Block with y = x, as Lua's metamethod protocol calls it.
;   (defop (FAMILY PARAM...) BLOCK (OP ARG...)...)   one op per row, PARAMs bound to its ARGs

(defop (binary hit op y)
  (or (prim hit (r a) op (r b) y)
      (rt (prim rt-arith (r a) vm op (r b) y)))
  (Add arith Arith::Add (r c)) (Sub arith Arith::Sub (r c)) (Mul arith Arith::Mul (r c))
  (Div arith Arith::Div (r c)) (IDiv arith Arith::IDiv (r c)) (Mod arith Arith::Mod (r c))
  (Pow arith Arith::Pow (r c))
  (IAdd arith-int Arith::Add (r c)) (ISub arith-int Arith::Sub (r c)) (IMul arith-int Arith::Mul (r c))
  (FDiv arith-num Arith::Div (r c))
  (BAnd arith Arith::BAnd (r c)) (BOr arith Arith::BOr (r c)) (BXor arith Arith::BXor (r c))
  (Shl arith Arith::Shl (r c)) (Shr arith Arith::Shr (r c)) (AShr arith Arith::AShr (r c)) (UShr arith Arith::UShr (r c))
  (AddI arith Arith::Add (i c)) (AddK arith Arith::Add (k c)) (SubK arith Arith::Sub (k c))
  (MulK arith Arith::Mul (k c)) (ModK arith Arith::Mod (k c))
  (Unm arith Arith::Unm (r b)) (BNot arith Arith::BNot (r b))
  ; A float constant (a load-time fact of the cell) leaves only R[b]'s kind to check.
  (AddK:Float arith-float Arith::Add (k c)) (SubK:Float arith-float Arith::Sub (k c))
  (MulK:Float arith-float Arith::Mul (k c)))

; R[a] = R[b] .. ... .. R[c]: always the runtime (strings are built on the heap).
(defop (Concat)
  (rt (prim rt-concat (r a) vm base (n b) (n c))
      (call gc-point)))
