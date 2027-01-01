;; CTRL-C, as `lua` does it: the first one is the error "interrupted!" in the code of the program, and the next ends the program, as it does where the system can't
;; say where it stood (`on-signal`). In the library nobody is ready for an error at any place, so there it waits for a moment in which the program itself runs.
;; Does address AT lie in machine code of the program, or in a step of the interpreter? Of its own functions that is the last one in front of it.
(closed (stands-in-program? at)
  (or (u< (- at (code-base)) (- ROWS-FROM (code-base)))
    (rec go (n FIRST-OWN best 0 which 0)
      (if (< n (load8 FIRST-LUA 0)) (let (c (fn-code (fn n))) (if (and (<= c at) (> c best)) (go (+ n 1) c n) (go (+ n 1) best which)))
        (u< (- which (entry-of STEPS)) (+ COUNTING 1))))))
(def ROWS-FROM 0x14040000000)
(closed (came-back) (signal-over))
(closed (interrupted signal info)
  (do (on-signal 2 0 0)
      (if (stands-in-program? (interrupted-at info)) (do (on-signal 14 0 0) (int (fails "interrupted!")))
        (do (on-signal 14 (code-of interrupted) (code-of came-back)) (wakes-soon) 0))))
(def (listens) (on-signal 2 (code-of interrupted) (code-of came-back)))
