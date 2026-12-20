; call.qc: calls and returns. A Lua callee runs in the same dispatch chain: its frame is pushed
; and the chain enters it (no Rust recursion). The frame prims take the resume point `next` and
; record it themselves: that is where a frame link word (LuaJIT-style, replacing the Ci record of
; a Lua frame) slots in, without changing these Blocks.

; FRAME-PRIM into DST: the callee CALLEE at R[a] with ARGC arguments, results as the cell says.
(defblock (call-frame frame-prim dst callee argc)
  (prim frame-prim dst vm next callee (p a) argc (prim want (n c))))

; A cell counts the values it passes (arguments above R[a], results from R[a]) in b: b - 1 of
; them, or up to the top when b = 0, a load-time fact of the cell (its Open variant).

; A Lua callee whose frame needs no moving and fits is entered in the handler itself, which stays
; frameless; math.sqrt of a number for one result is computed in place (no frame, no native
; call); a moving frame (variable arguments), an overflow, another native or a __call goes through
; a cold handler.
(defop (call argc)
  (if (prim lua-callee (t 0) (r a))
      (if (call call-frame push-fixed (t 1) (t 0) argc)
          (prim enter (t 1))
          (rt (call call-frame push-lua (t 1) (prim func-of (r a)) argc)
              (prim enter (t 1))))
      (if (prim native-sqrt (t 2) (r a) (r a 1) argc (prim want (n c)))
          (prim move (r a) (t 2))
          (rt (call call-frame invoke (t 1) base argc)
              (prim enter (t 1)))))
  (Call (prim count (n b))) (Call:Open (prim open-count vm (p a) 1)))

(defop (tail-call argc)
  (if (prim tail-lua (t 0) vm base (p a) argc)
      (prim enter (t 0))
      (rt (prim tail (t 1) vm next base (p a) argc)
          (if (prim some (t 2) (t 1))
              (prim enter (t 2))
              (prim done))))
  (TailCall (prim count (n b))) (TailCall:Open (prim open-count vm (p a) 1)))

; A return: continues in the caller, or ends the chain when a boundary frame returned.
(defop (ret src count)
  (if (prim ret-fast (t 0) vm base src count)
      (prim leave (t 0))
      (if (prim ret-frame (t 0) vm base src count)
          (prim leave (t 0))
          (rt (if (prim ret-frame-rt (t 0) vm base src count)
                  (prim leave (t 0))
                  (prim done)))))
  (Return (p a) (prim count (n b))) (Return:Open (p a) (prim open-count vm (p a) 0))
  (Return0 base 0) (Return1 (p a) 1))

(defop (TForCall)
  (seq (prim tfor-call (t 0) vm next base (n a) (n c))
       (prim enter (t 0))))
