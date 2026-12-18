; call.qc: calls and returns. A Lua callee runs in the same dispatch chain: its frame is pushed
; and the chain enters it (no Rust recursion). The frame prims take the resume point `next` and
; record it themselves: that is where a frame link word (LuaJIT-style, replacing the Ci record of
; a Lua frame) slots in, without changing these Blocks.

; FRAME-PRIM into DST: the callee CALLEE at R[a], its arguments and results as the cell says.
(defblock (call-frame frame-prim dst callee)
  (prim frame-prim dst vm next callee (p a) (prim arg-count vm (p a) (n b)) (prim want (n c))))

; A Lua callee whose frame needs no moving and fits is entered in the handler itself, which stays
; frameless; a moving frame (variable arguments), an overflow, a native or a __call goes through a
; cold handler.
(defop (Call)
  (if (prim lua-callee (t 0) (r a))
      (if (call call-frame push-fixed (t 1) (t 0))
          (prim enter (t 1))
          (rt (call call-frame push-lua (t 1) (prim func-of (r a)))
              (prim enter (t 1))))
      (rt (prim invoke (t 1) vm next base (p a) (prim arg-count vm (p a) (n b)) (prim want (n c)))
          (prim enter (t 1)))))

(defop (TailCall)
  (if (prim tail-lua (t 0) vm base (p a) (prim arg-count vm (p a) (n b)))
      (prim enter (t 0))
      (rt (prim tail (t 1) vm next base (p a) (prim arg-count vm (p a) (n b)))
          (call return-to (t 1) (t 2)))))

; Continues in the caller a return reached (bound to TO), or ends the chain when a boundary frame
; returned.
(defblock (return-to frame to)
  (if (prim some to frame)
      (prim enter to)
      (prim done)))

(defop (ret src count)
  (seq (prim ret-frame (t 0) vm base src count)
       (call return-to (t 0) (t 1)))
  (Return (p a) (prim ret-count vm (p a) (n b))) (Return0 base 0) (Return1 (p a) 1))

(defop (TForCall)
  (seq (prim tfor-call (t 0) vm next base (n a) (n c))
       (prim enter (t 0))))
