;; The second JavaScript (js/import) is a program of its own beside this one, named like it and -js: its 20,000 functions would be in the way of all that never ask for it.
(room SECOND-NAME 4096)
(apart (import-js args at prepath module)
  (let (argc (load8 args 0) own-name (load8 args 8) n (rec go (i 0) (if (and (load1 own-name i) (< i 4000)) (go (+ i 1)) i)))
    (copy SECOND-NAME own-name n) (copy (+ SECOND-NAME n) (+ "-js" 8) 4)
    (sys 59 SECOND-NAME (+ args 8) (+ args (* 8 (+ argc 2))))
    (sys 1 2 (+ "quench-js isn't beside this program\n" 8) 36) 1))
