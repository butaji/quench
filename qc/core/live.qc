;; WHAT A RUN DOES WITH A PLACE, and mix never leaves: it goes on at one, or makes a number of it. Only an `own` file and what is `rare` may (core/read.qc), so
;; this is all that the interpreter has of it.
(def (run-steps (pc place) at (f place) to) (call (step-to pc to) pc at f to))
(def (loop-seen (f place) look at) (call (load8 OSR-HOOK 0) f look at))
(def (row-noted (pc place)) (int pc))
;; Run a unary function before it has machine code.
(rare (apply-one n arg)
  (int (execute (fn n) (val arg) (val 0) (val 0) (val 0) (val 0) (val 0) (val 0))))
;; What a row with a name has noted stands beside the constants: data of the run, no row.
(def (noted-at (p place)) val (val p))
