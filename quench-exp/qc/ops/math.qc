; math.qc: arithmetic and bitwise ops. One Block, R[a] = x op y: the unboxed fast path (two
; integers with an unboxed result, or two floats), else the exact runtime (coercion, metamethods,
; errors). A unary op is the binary Block with y = x, as Lua's metamethod protocol calls it.
;   (defop (FAMILY PARAM...) BLOCK (OP ARG...)...)   one op per row, PARAMs bound to its ARGs

(defop (binary op y)
  (or (prim arith (r a) op (r b) y)
      (rt (prim rt-arith (r a) vm op (r b) y)))
  (Add Arith::Add (r c)) (Sub Arith::Sub (r c)) (Mul Arith::Mul (r c)) (Div Arith::Div (r c))
  (IDiv Arith::IDiv (r c)) (Mod Arith::Mod (r c)) (Pow Arith::Pow (r c))
  (BAnd Arith::BAnd (r c)) (BOr Arith::BOr (r c)) (BXor Arith::BXor (r c))
  (Shl Arith::Shl (r c)) (Shr Arith::Shr (r c))
  (AddI Arith::Add (i c)) (AddK Arith::Add (k c)) (SubK Arith::Sub (k c)) (MulK Arith::Mul (k c))
  (ModK Arith::Mod (k c))
  (Unm Arith::Unm (r b)) (BNot Arith::BNot (r b)))

; R[a] = R[b] .. ... .. R[c]: always the runtime (strings are built on the heap).
(defop (Concat)
  (rt (prim rt-concat (r a) vm base (n b) (n c))
      (prim gc vm)))
