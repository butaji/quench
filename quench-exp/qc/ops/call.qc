; call.qc: calls and returns. A Lua callee runs in the same dispatch chain: its frame is pushed
; and the chain enters it (no Rust recursion). The frame prims take the resume point `next` and
; record it themselves: that is where a frame link word (LuaJIT-style, replacing the Ci record of
; a Lua frame) slots in, without changing these Blocks.

(defop (Call)
  (if (prim lua-callee (t 0) (r a))
      (seq (prim push-lua (t 1) vm next (t 0) (p a) (prim arg-count vm (p a) (n b)) (prim want (n c)))
           (prim enter (t 1)))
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
