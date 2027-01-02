;; WHAT A RUN DOES WITH A PLACE, and mix never leaves: it goes on at one, or makes a number of it. Only an `own` file and what is `rare` may (core/read.qc), so
;; this is all that the interpreter has of it.
(def (run-steps (pc place) at (f place) to) (call (step-to pc to) pc at f to))
(def (loop-seen (f place) look at (to place)) (call (load8 OSR-HOOK 0) f look at to))
(def (row-noted (pc place)) (int pc))
;; A running loop was entered in code. What stands behind it has its own time: the interpreter goes on there.
(def F-LOOP-ENDS 108)     ; is BASE that loop?
(def (loop-ends? (pc place)) (int (told F-LOOP-ENDS (val 0) (val (row-noted pc)))))
(rare (beyond-loop (pc place) at (f place)) (run-part pc at f))
;; Run a unary function before it has machine code.
(rare (apply-one n arg)
  (int (execute (fn n) (val arg) (val 0) (val 0) (val 0) (val 0) (val 0) (val 0))))
;; What a row with a name has noted stands beside the constants: data of the run, no row.
(def (noted-at (p place)) val (val p))
