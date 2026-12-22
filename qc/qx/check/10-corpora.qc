; ---- the corpora ----
; (name dir kind files want tiers args [in-dir preamble skip]): in-dir runs each job in dir, on the file's name, as the
; corpus's expected outputs (error messages name the script as given) assume; files is an extension (the dir's files ending in it) or a list of
; stems; want is a header tag's bytes (its first line's value, then whether \n escapes and a final newline
; apply), `expected` (the stem's .expected file), `bc` (the bytecode's output: the meta tier must agree), or
; `ok` (the run passes when it shows no error and no timeout). preamble is Lua text put before each Lua file's
; text on its first line (a Lua job only); skip lists the file names of the dir that the extension does not
; take in (a corpus's driver files).
(define (KQ-TAG) (quote ((59 32 61 62 32) #f)))
(define (LUA-TAG) (quote ((45 45 32 61 62 32) #t)))
(define (JS-TAG) (quote ((47 47 32 61 62 32) #t)))
(define (AWFY) (quote (bounce list mandelbrot nbody permute queens richards sieve storage towers)))
(define (CORPORA)
  (list (list (quote awfy) (quote bench/awfy/) (quote lua) (AWFY) (quote expected) (quote (p1 bc bin clif)) (quote (1 1 1)))
        (list (quote awfy-slow) (quote bench/awfy/) (quote lua) (quote (deltablue json)) (quote expected) (quote (bc clif)) (quote (1 1 1)))
        (list (quote awfy-cd) (quote bench/awfy/) (quote lua) (quote (cd)) (quote expected) (quote (bc clif)) (quote (1 10 1)))
        (list (quote kq) (quote qc/kernel/tests/) (quote kq) (quote .qc) (KQ-TAG) (quote (mix meta bc clif)) (quote ()))
        (list (quote residual) (quote qc/kernel/residual/) (quote kq) (quote .qc) (KQ-TAG) (quote (bc clif)) (quote ()))
        (list (quote surface) (quote qc/kernel/surface-tests/) (quote surface) (quote .qc) (KQ-TAG) (quote (meta bc clif)) (quote ()))
        (list (quote lua) (quote qc/kernel/lua-tests/) (quote lua) (quote .lua) (LUA-TAG) (quote (p1 bc bin clif)) (quote (1 1 1)))
        (list (quote lua-prims) (quote qc/kernel/lua-prims/) (quote lua) (quote .lua) (LUA-TAG) (quote (p1 bc bin clif)) (quote (1 1 1)))
        (list (quote js) (quote qc/kernel/js-tests/) (quote js) (quote .js) (JS-TAG) (quote (bc clif)) (quote ()))
        (list (quote lua54) (quote tests/lua54/testes/) (quote lua) (quote .lua) (quote ok) (quote (bc)) (quote ()) (quote in-dir)
              "_port = true; _soft = true;" (quote (all.lua)))
        (list (quote random) (quote ()) (quote random) (range 0 200) (quote bc) (quote (meta clif)) (quote ()))))

(define (row-skip row) (if (< 9 (len row)) (nth row 9) (quote ())))
(define (files row)
  (let ((dir (nth row 1)) (fs (nth row 3)))
    (if (%eq? (%kind fs) (quote sym))
        (map (fn (f) (%symcat dir f)) (keep (fn (f) (if (suffix? fs f) (if (mem? f (row-skip row)) #f #t) #f)) (%sys-list dir)))
        (if (%eq? (nth row 2) (quote random)) fs
            (map (fn (s) (cat (list dir s (quote .lua)))) fs)))))
(define (expected-file f)
  (let ((bs (bytes f)))
    (let cut ((r (rev bs (quote ()))))
      (if (%null? r) (%symcat f (quote .expected))
          (if (= (%car r) 46) (%symcat (text (rev (%cdr r) (quote ()))) (quote .expected)) (cut (%cdr r)))))))
(define (want-of row f)
  (let ((w (nth row 4)))
    (if (%eq? w (quote bc)) #f
        (if (%eq? w (quote ok)) (quote ok)
        (if (%eq? w (quote expected)) (let ((t (%sys-read (expected-file f)))) (if (%null? t) (quote <no-expected-file>) t))
            (let ((first (line (bytes (%sys-read f)))) (tag (%car w)))
              (if (prefix? tag first)
                  (let ((v (trim (drop-n first (len tag)))))
                    (if (nth w 1) (text (append (unescape v) (quote (10)))) (text v)))
                  (quote <no-header>))))))))
(define (drop-n xs n) (if (= n 0) xs (drop-n (%cdr xs) (- n 1))))
