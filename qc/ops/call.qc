; call.qc: calls and returns. A call is composition: the callee's frame is pushed, its chain runs
; to its return (`run`), and the caller goes on at its next cell. A return ends its chain (`leave`).
; The frame prims take the caller's position `next` and record it themselves (errors and
; tracebacks read it).

; FRAME-PRIM into DST: the callee CALLEE at R[a] with ARGC arguments, results as the cell says.
(defblock (call-frame frame-prim dst callee argc wanted)
  (prim frame-prim dst vm next callee (p a) argc wanted))

; A cell counts the values it passes (arguments above R[a], results from R[a]) in b: b - 1 of
; them, or up to the top when b = 0, a load-time fact of the cell (its Open variant).

; A Lua callee whose frame needs no moving and fits is entered in the handler itself, which stays
; frameless; math.sqrt of a number for one result is computed in place (no frame, no native
; call); a moving frame (variable arguments), an overflow, another native or a __call goes through
; a cold handler.
(defblock (call-operation argc wanted)
  (if (prim lua-callee (t 0) (r a))
      (if (call call-frame push-fixed (t 1) (t 0) argc wanted)
          (prim run (t 3) vm)
          (rt (call call-frame push-lua (t 1) (prim func-of (r a)) argc wanted)
              (prim run (t 3) vm)))
      (if (prim native-sqrt (t 2) (r a) (r a 1) argc wanted)
          (prim move (r a) (t 2))
          (rt (prim invoke vm next base (p a) argc wanted)))))

(defop (call argc)
  (call call-operation argc (prim want (n c)))
  (Call (prim count (n b))) (Call:Open (prim open-count vm (p a) 1)))

(defblock (tail-operation argc)
  (if (prim tail-lua (t 0) vm base (p a) argc)
      (prim enter (t 0))
      (rt (prim tail (t 1) vm next base (p a) argc)
          (if (prim some (t 2) (t 1))
              (prim enter (t 2))
              (prim leave)))))

(defop (tail-call argc)
  (call tail-operation argc)
  (TailCall (prim count (n b))) (TailCall:Open (prim open-count vm (p a) 1)))

(defop (move-call argc)
  (seq (prim last-arg base (n a) (n b) (r d))
       (call call-operation argc (prim want (n c))))
  (MoveCall (prim count (n b))))

(defop (move-tail argc)
  (seq (prim last-arg base (n a) (n b) (r d))
       (call tail-operation argc))
  (MoveTail (prim count (n b))))

(defop (GlobalCall1)
  (seq (call global-move (k b) (s d) (r c))
       (call call-operation 1 1)))

(defop (GlobalTail1)
  (seq (call global-move (k b) (s d) (r c))
       (call tail-operation 1)))

; A return: the results to the caller's slots, the record popped, the chain ended.
(defblock (return-values src count)
  (if (prim ret-fast vm base src count)
      (prim leave)
      (if (prim ret-frame vm base src count)
          (prim leave)
          (rt (seq (prim ret-frame-rt vm base src count)
                   (prim leave))))))

(defop (ret src count)
  (call return-values src count)
  (Return (p a) (prim count (n b))) (Return:Open (p a) (prim open-count vm (p a) 0))
  (Return0 base 0) (Return1 (p a) 1))

(defop (return-literal x)
  (seq (prim move (r a) x)
       (call return-values (p a) 1))
  (ReturnI (i b)) (ReturnK (k b)))

(defop (ReturnNil)
  (seq (prim nil-fill base (n a) 0)
       (call return-values (p a) 1)))

(defop (ReturnBool)
  (seq (prim bool (r a) (n b))
       (call return-values (p a) 1)))

(defop (TForCall)
  (prim tfor-call vm next base (n a) (n c)))
