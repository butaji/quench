; qx build [OUT]: the quench binary (default target/quench), the seed executable beside qx with one
; machine-code image per language (by file extension). Stage 1 makes each language's KQ program (`qx job
; term KIND MAIN`); stage 2 lowers each program whose text changed to an image (`qx kq-image`, clif.qc
; through the printer), all at once; an image is kept under target/ by the hash of its program, so an
; unchanged language is not lowered again. The reader's format check is the only validation.
; JS joins once lowering its program fits the limit (170 s today: qc/qx/js-main.qc via kq-image).
(define (LANGS) (quote (("lua" lua-main "qc/qx/lua-main.qc"))))
(define (LIMIT) 60000)
(define (DIR) "target/")
(define (map f xs) (if (%null? xs) (quote ()) (%cons (f (%car xs)) (map f (%cdr xs)))))
(define (keep f xs) (if (%null? xs) xs (if (f (%car xs)) (%cons (%car xs) (keep f (%cdr xs))) (keep f (%cdr xs)))))
(define (range i n) (if (< i n) (%cons i (range (+ i 1) n)) (quote ())))
(define (nth xs i) (if (= i 0) (%car xs) (nth (%cdr xs) (- i 1))))
(define (cat a b) (%symcat a b))
; The directory part of a path, with its final slash.
(define (dir-of p) (let cut ((i (- (%byte-len p) 1))) (if (< i 0) "" (if (= (%symbyte p i) 47) (%symbytes (take-codes p (+ i 1))) (cut (- i 1))))))
(define (take-codes p n) (let loop ((i (- n 1)) (acc (quote ()))) (if (< i 0) acc (loop (- i 1) (%cons (%symbyte p i) acc)))))
; Runs the jobs; each (status stdout stderr).
(define (run js) (map (fn (i) (list (%sys-result i 0) (%sys-result i 2) (%sys-result i 3))) (range 0 (%sys-run js (LIMIT)))))
; The first failure as text, or #f.
(define (failed rs names)
  (if (%null? rs) #f (if (= (nth (%car rs) 0) 0) (failed (%cdr rs) (%cdr names)) (cat (%car names) (cat ": " (nth (%car rs) 2))))))
(define (image-of ext term) (cat (DIR) (cat "qx-build-" (cat ext (cat "-" (cat (%sys-show (%hash term)) ".img"))))))
(define (main)
  (let ((qx (%car (%sys-args))) (rest (%cdr (%sys-args))) (exts (map (fn (l) (%car l)) (LANGS))))
    (let ((out (if (%null? rest) "target/quench" (%car rest)))
          (terms (run (map (fn (l) (list qx "job" "term" (nth l 1) (nth l 2))) (LANGS)))))
      (let ((bad (failed terms exts)))
        (if bad bad
            (let ((imgs (map (fn (i) (image-of (nth exts i) (nth (nth terms i) 1))) (range 0 (len exts))))
                  (have (%sys-list (DIR))))
              (let ((todo (keep (fn (i) (if (has? (nth imgs i) have) #f #t)) (range 0 (len exts)))))
                (let ((lowered (run (map (fn (i) (let ((f (cat (DIR) (cat "qx-build-" (cat (nth exts i) ".kq")))))
                                                   (begin (%sys-write f (nth (nth terms i) 1)) (list qx "kq-image" f (nth imgs i)))))
                                         todo))))
                  (let ((bad (failed lowered (map (fn (i) (nth exts i)) todo))))
                    (if bad bad
                        (%sys-pack out (cat (dir-of qx) "quench") (map (fn (i) (list (nth exts i) (nth imgs i))) (range 0 (len exts))))))))))))))
(define (len xs) (if (%null? xs) 0 (+ 1 (len (%cdr xs)))))
; Whether target/ holds the image file at path p.
(define (has? p names) (let ((base (%symbytes (drop-codes p (%byte-len (DIR)))))) (if (%null? names) #f (if (%eq? (%car names) base) #t (has? p (%cdr names))))))
(define (drop-codes p k) (let loop ((i (- (%byte-len p) 1)) (acc (quote ()))) (if (< i k) acc (loop (- i 1) (%cons (%symbyte p i) acc)))))
(main)
