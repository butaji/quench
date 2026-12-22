; ---- the corpora ----
; (name dir kind files want tiers args [in-dir preamble skip]): in-dir runs each job in dir, on the file's name, as the
; corpus's expected outputs (error messages name the script as given) assume; files is an extension (the dir's files ending in it) or a list of
; stems; want is (table (FILE TEXT) ...) (each file's output), `expected` (the stem's .expected file), or
; `ok` (the run passes when it shows no error and no timeout). preamble is Lua text put before each Lua file's
; text on its first line (a Lua job only); skip lists the file names of the dir that the extension does not
; take in (a corpus's driver files).
(define (AWFY) (quote (bounce list mandelbrot nbody permute queens richards sieve storage towers)))
; the library the laws file runs after, in dependency order
(define (LIB) (map (fn (n) (%symcat (quote qc/kernel/lib/) (%symcat n (quote .qc)))) (quote (list table f64 math num-text text sort sbig calendar uni-data uni-index re))))
(define (CORPORA)
  (list (list (quote awfy) (quote bench/awfy/) (quote lua) (AWFY) (quote expected) (quote (bin)) (quote (1 1 1)))
        (list (quote awfy-slow) (quote bench/awfy/) (quote lua) (quote (deltablue json)) (quote expected) (quote (bin)) (quote (1 1 1)))
        (list (quote awfy-cd) (quote bench/awfy/) (quote lua) (quote (cd)) (quote expected) (quote (bin)) (quote (1 10 1)))
        (list (quote laws) (quote qc/kernel/) (quote laws) (quote laws.qc) (quote (table (laws.qc "()"))) (quote (run)) (quote ()))
        (list (quote residual) (quote qc/kernel/residual/) (quote qc) (quote .qc) (quote (table (42-sieve-5000.qc "669") (43-hanoi-16.qc "65535") (44-field-update-1e5.qc "4999950000") (45-nbody-1e5.qc "862574"))) (quote (run)) (quote ()))
        (list (quote lua54) (quote tests/lua54/testes/) (quote lua) (quote .lua) (quote ok) (quote (value)) (quote ()) (quote in-dir)
              "_port = true; _soft = true;" (quote (all.lua)))))

(define (row-skip row) (if (< 9 (len row)) (nth row 9) (quote ())))
(define (files row)
  (let ((dir (nth row 1)) (fs (nth row 3)))
    (if (%eq? (%kind fs) (quote sym))
        (map (fn (f) (%symcat dir f)) (keep (fn (f) (if (suffix? fs f) (if (mem? f (row-skip row)) #f #t) #f)) (%sys-list dir)))
        (map (fn (s) (cat (list dir s (quote .lua)))) fs))))
(define (expected-file f)
  (let ((bs (bytes f)))
    (let cut ((r (rev bs (quote ()))))
      (if (%null? r) (%symcat f (quote .expected))
          (if (= (%car r) 46) (%symcat (text (rev (%cdr r) (quote ()))) (quote .expected)) (cut (%cdr r)))))))
(define (want-of row f)
  (let ((w (nth row 4)))
    (if (%eq? w (quote ok)) (quote ok)
        (if (%eq? w (quote expected)) (let ((t (%sys-read (expected-file f)))) (if (%null? t) (quote <no-expected-file>) t))
            (let ((hit (keep (fn (r) (%eq? (%symcat (nth row 1) (%car r)) f)) (%cdr w))))
              (if (%null? hit) (quote <not-in-table>) (nth (%car hit) 1)))))))
(define (drop-n xs n) (if (= n 0) xs (drop-n (%cdr xs) (- n 1))))
