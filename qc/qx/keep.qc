;; A PROGRAM THAT READS CODE WHILE IT RUNS (WebAssembly) needs what compiles. Then the file is this process as it is when all is read and nothing has run yet: its segments
;; are ours, with what they hold now, and it goes on there. So nothing is read twice, no second compiler is made, and a run is a usual one from there.
(def CAN-KEEP 1)
(def (segment i) (pointer (+ (table) 64 (- 0 PAGE) (* 56 i))))   ; the head of our own file lies in front of the table
(def (every-page p end x) (if (< p end) (every-page (+ p PAGE) end (+ x (load1 (pointer p) 0))) x))   ; what was never read only the file knows; the sum is for nobody
;; The word that says it is where the innermost catch stands: there is none yet.
(apart (program-kept path)
  (let (n (load2 (- (table) PAGE) 56) head (own-clear PAGE) entry (load8 (- (table) PAGE) 24))
    (store2 HEAD 56 0) (store8 OUTSIDE-COUNT 0 0)
    (rec go (i 0) (if (< i n) (let (s (segment i) p (load8 s 16)) (do (store8 CUTS-END 0 (every-page p (+ p (load8 s 32)) 0)) (outside-too p (+ p (load8 s 40)) (load4 s 4)) (go (+ i 1))))))
    (if (load8 KEPT-BEGINS 0) (call (load8 KEPT-BEGINS 0) 1))
    (each-outside lies-in-file PAGE)
    (copy8 head (- (table) PAGE) 8) (store2 head 56 (load2 HEAD 56)) (copy8 (+ head 64) (+ HEAD 64) (* 7 (load2 HEAD 56)))
    (if (> (load2 HEAD 56) 72) (wrong "too many segments\n"))
    (store8 FD 0 (sys 2 path 577 0x1ed)) (if (< (load8 FD 0) 0) (wrong "cannot write the program\n"))
    (store8 (fn 0) 16 1)
    ;; What is written is what the head says, for a page may have got its first word since.
    (out head PAGE) (rec go (i 0) (if (< i (load2 head 56)) (let (s (+ head 64 (* 56 i))) (do (out (pointer (load8 s 16)) (load8 s 32)) (go (+ i 1))))))
    (store8 (fn 0) 16 0) (sys 231 0)))
