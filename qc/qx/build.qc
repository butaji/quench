; qx build [OUT]: the quench binary, the seed executable beside qx with one prebuilt KQ program per
; language (by file extension). Each program is a job (`qx job term KIND MAIN`), all built at once; the
; reader's format check while expanding is the only validation, and nothing else runs.
(define (LANGS) (quote (("lua" lua-main "qc/qx/lua-main.qc"))))
; The directory part of a path, with its final slash.
(define (dir-of p) (let cut ((i (- (%byte-len p) 1))) (if (< i 0) "" (if (= (%symbyte p i) 47) (%symbytes (take-codes p (+ i 1))) (cut (- i 1))))))
(define (take-codes p n) (let loop ((i (- n 1)) (acc (quote ()))) (if (< i 0) acc (loop (- i 1) (%cons (%symbyte p i) acc)))))
(define (main)
  (let ((qx (%car (%sys-args))) (rest (%cdr (%sys-args))))
    (let ((out (if (%null? rest) "target/quench" (%car rest)))
          (n (%sys-run (map (fn (l) (list qx "job" "term" (num-nth l 1) (num-nth l 2))) (LANGS)) 60000)))
      (let ((built (map (fn (i) (list (%sys-result i 0) (%sys-result i 2) (%sys-result i 3))) (range 0 n))))
        (let ((bad (let find ((bs built) (ls (LANGS))) (if (%null? bs) #f (if (= (num-nth (%car bs) 0) 0) (find (%cdr bs) (%cdr ls)) (%symcat (%car (%car ls)) (%symcat ": " (num-nth (%car bs) 2))))))))
          (if bad bad
              (%sys-pack out (%symcat (dir-of qx) "quench") (map (fn (i) (list (%car (num-nth (LANGS) i)) (num-nth (num-nth built i) 1))) (range 0 n)))))))))
(main)
