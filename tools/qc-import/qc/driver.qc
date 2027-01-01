(use "runtime.qc")
(use "import.qc")
(use "syntax-check.qc")
(def (token-value? t k w h)
  (and (= (x-tkind t) k) (= (x-tword t) w) (= (x-theld t) h)))
(def (token-span? t s a b p m r)
  (and (= (x-tsrc t) s) (= (x-tstart t) a) (= (x-tend t) b) (= (x-tprev t) p)
       (= (x-tmore t) m) (= (x-trank t) r)))
(use "oracle.qc")
(def (probe-day z)
  (let (d (x-cal-civil-from-days z) y (rt-load d 0) m (rt-load d 1) n (x-md-day-of d))
    (and (x-cal-valid-date? y m n) (= (x-cal-days-from-civil y m n) z))))
(def (scan-bad s)
  (rec go (t (x-tok-first (probe-source s)))
    (if (= (x-tkind t) (rt-sym "<eof>")) 0 (go (x-nx t)))))
(def (probe-rejected s)
  (let (r (int (catch scan-bad s)))
    (and (= (rt-tag r) K-ARRAY) (= (rt-car r) (rt-sym "error"))
         (= (rt-cdr r) (rt-sym "Invalid or unexpected token")))))
(def (probe-checked unused)
  (x-init)
  (let (mark (load8 RT-NEXT 0))
    (if (not (and (= (x-cal-days-from-civil 1970 1 1) 0) (= (x-cal-weekday -1) 3)
                 (not (x-cal-valid-date? 1900 2 29)) (x-cal-valid-date? 2000 2 29))) 1
        ;; No names escape these pure integer and calendar record computations.
        (not (rec go (z -900000) (if (>= z 900000) 1 (do (store8 RT-NEXT 0 mark) (and (probe-day z) (go (+ z 1))))))) 2
        (not (and (x-utf8? (rt-sym "xΩ漢😸")) (= (x-dec-int (rt-sym "938") 0 3 0) 938)
                  (= (rt-car (x-utf8-bytes 128568)) 240))) 3
        (syntax-check) (syntax-check)
        (not (and (probe-rejected "x=1__0") (probe-rejected "/* open") (probe-rejected "'never"))) 10
        (not (= (rt-bits (x-theld (x-tok-first (probe-source "1_2.5e-1")))) (int 1.25))) 11
        (not (= (rt-bits (x-theld (x-tok-first (probe-source "9223372036854775807")))) (int (float HIGHEST)))) 12
        (oracle-check 0))))
(def (main args)
  (let (r (int (catch probe-checked 0)))
    (if (rt-handle? r) 90 r r (do (sys 1 1 (+ "success\n" 8) 8) 0))))
