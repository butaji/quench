;; NUMBERS OF FUNCTIONS. There are 65,536, so a program that loads texts all the time gets those of its dead functions again. What one text brought lives
;; and dies together: it is alive as long as one function of it is, or machine code knows one. Only the numbers go round, not the rows.
(def MOST-LOADED 61440)     ; behind them stands what is made while code is
(def FROM-TEXT 1) (def FIRST-OF-TEXT 2) (def KNOWN-TO-CODE 4) (def NUMBER-HELD 8) (def NUMBER-FREE 16)     ; 0: it stays for good
(def (number-state n) (+ (version-info n) 7))
(room FREE-NUMBERS 16)              ; the free numbers that the next text may have: from, end
(room NUMBERS-END 8)        ; where the text that is read has to stop,
(room NUMBERS-OUT 8)        ; and whether it came so far
(def (stays-known n) (let (s (number-state n)) (if (load1 s 0) (store1 s 0 (| (load1 s 0) KNOWN-TO-CODE)))))
(def (chunk-end n end) (rec go (n (+ n 1)) (if (or (= n end) (!= (& (load1 (number-state n) 0) (| FROM-TEXT FIRST-OF-TEXT)) FROM-TEXT)) n (go (+ n 1)))))
(closed (chunk-dead? n end)
  (let (s (load1 (number-state n) 0)) (and s (not (& s (| KNOWN-TO-CODE NUMBER-HELD))) (or (= (+ n 1) end) (chunk-dead? (+ n 1) end)))))
(def (chunk-left n end dead)
  (rec go (n n)
    (if (< n end)
      (do (if dead (do (clear-bytes (fn n) FN) (if (keeps-rows) (clear-bytes (prof n) PROF-SIZE)) (clear-bytes (version-info n) 16)))
          (let (s (number-state n)) (store1 s 0 (if dead NUMBER-FREE (& (load1 s 0) (^ 255 NUMBER-HELD)))))
          (go (+ n 1))))))
(def (hole-seen from end) (if (> (- end from) (- (load8 FREE-NUMBERS 8) (load8 FREE-NUMBERS 0))) (do (store8 FREE-NUMBERS 0 from) (store8 FREE-NUMBERS 8 end))))
;; Behind a collection all that is alive lies in one piece. Finds the longest run of free numbers.
(apart (numbers-swept)
  (collect (if (load8 STOPPED 0) (<< 1 33) 0))
  (rec go (p (load8 HEAP 56))
    (if (< p (load8 HEAP 64))
      (let (h (load8 p 0)) (do (if (is-function h) (let (s (number-state (load4 p 8))) (if (load1 s 0) (store1 s 0 (| (load1 s 0) NUMBER-HELD))))) (go (+ p (header-size h)))))))
  (store8 FREE-NUMBERS 0 0) (store8 FREE-NUMBERS 8 0) (store8 STEP-SEEN 0 0)
  (let (end (made))
    (rec go (n (load8 FIRST-LUA 0) from n)
      (if (>= n end) (hole-seen from n)
        (let (next (chunk-end n end) dead (chunk-dead? n next))
          (chunk-left n next dead)
          (if (not dead) (hole-seen from n))
          (go next (if dead from next)))))))
;; Reads it with the numbers FROM to END. What can't be read leaves nothing, not in the records either.
(rare (chunk-within from end reader (source val)) val
  (let (top (made) mark (load8 ROWS-AT 0) r (do (store8 (fn 0) 0 (max from 1)) (store8 NUMBERS-END 0 (max end 1)) (store8 NUMBERS-OUT 0 0) (chunk-once reader source)) to (made))
    (if (lua-truth (lua-pick r 0))
      (do (rec go (n from) (if (< n to) (do (store1 (number-state n) 0 (if (= n from) (| FROM-TEXT FIRST-OF-TEXT) FROM-TEXT)) (go (+ n 1)))))
          (if (!= from top) (do (store8 FREE-NUMBERS 0 to) (store8 (fn 0) 0 top))))
      (do (forgotten (max from 1)) (rewind-functions top mark)))
    r))
(rare (read-chunk reader (source val)) val
  (if (or JS (ahead?)) (chunk-once reader source)
    (let (r (if (>= (load8 ROWS-AT 0) ROWS-OF-ALL) (fails "not enough memory") (chunk-within (made) MOST-LOADED reader source)))
      (if (not (load8 NUMBERS-OUT 0)) r
        (let (r (chunk-within (load8 FREE-NUMBERS 0) (load8 FREE-NUMBERS 8) reader source))
          (if (not (load8 NUMBERS-OUT 0)) r
            (do (numbers-swept) (chunk-within (load8 FREE-NUMBERS 0) (load8 FREE-NUMBERS 8) reader source))))))))
(def ROWS-OF-ALL (<< 11 26))      ; the rows of all functions have three quarters of a gigabyte
