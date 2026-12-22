; ---- jobs ----
; a corpus file's job may take 10 s; a law's job (a mix run, a build) 60 s
(define (limit) 10000)
(define (law-limit) 60000)
(define (qx) (%car (%sys-args)))
; Tier bin runs the quench binary that `qx build` made at the run's start (BIN), as a user would.
(define (BIN) (%symcat (dir-of (qx)) (quote qx-check-quench)))
; The directory part of a path, with its final slash.
(define (dir-of p)
  (let cut ((r (rev (bytes p) (quote ()))))
    (if (%null? r) "" (if (= (%car r) 47) (text (rev r (quote ()))) (cut (%cdr r))))))
; A job: tier bin runs the quench binary, run is `qx run`, any other tier is a step of `qx show`; kind laws
; runs the file after the library, as one file.
(define (job tier kind file args)
  (case tier
    ((bin) (append (list (BIN) file) args))
    ((run) (append (list (qx) (quote run)) (%cons (if (%eq? kind (quote laws)) (with-lib file) file) args)))
    (else (append (list (qx) (quote show) tier file) args))))
(define (with-lib f) (let ((t (tmp (quote laws)))) (begin (%sys-write t (cat (map (fn (l) (%sys-read l)) (append (LIB) (list f))))) t)))
(define (outcome r)
  (let ((status (nth r 0)))
    (if (= status 0) (nth r 2)
        (if (= status -1) (%symcat (quote timeout-after-ms-) (itos (nth r 1)))
            ; a job that stops with nothing on stderr (a fault in machine code) said why on stdout
            (if (%null? (bytes (nth r 3))) (nth r 2) (%symcat (quote error:) (text (line (bytes (nth r 3))))))))))
; The jobs' results: (status ms stdout stderr) each, in job order.
(define (run-all js) (run-within js (law-limit)))
(define (run-within js ms) (map (fn (i) (map (fn (f) (%sys-result i f)) (quote (0 1 2 3 4)))) (range 0 (%sys-run js ms))))
(define (run-jobs js) (map outcome (run-within js (law-limit))))
(define (TMP) (quote /tmp/qx-check-))
(define (tmp name) (cat (list (TMP) name (quote .qc))))
; The value of the QC term t, through a temp file.
(define (run-term name t)
  (let ((f (tmp name))) (%sys-write f (%sys-show t)) (job (quote run) (quote qc) f (quote ()))))

; ---- selection ----
(define (WORDS) (%cdr (%sys-args)))
(define (picked? corpus tier) (if (%null? (WORDS)) #t (if (mem? corpus (WORDS)) #t (mem? tier (WORDS)))))

; ---- cells: one per corpus and tier ----
; A cell: (corpus tier ((file want job) ...)).
(define (cells-of row)
  (let ((fs (files row)) (name (nth row 0)) (kind (nth row 2)) (args (nth row 6)))
    (let ((cases (map (fn (f) (list f (want-of row f))) fs)))
      (keep (fn (c) (picked? name (nth c 1)))
            (map (fn (tier) (list name tier (map (fn (c) (list (%car c) (nth c 1) (job-in row tier kind (%car c) args))) cases)))
                 (nth row 5))))))
; A row's preamble (element 8, Lua text, or absent): a Lua job runs the file with it put before the text
; (kind lua-pre); its argv word is the preamble's QC string, which the job reads back as text.
(define (row-opt row i) (if (< i (len row)) (nth row i) #f))
(define (job-in row tier kind f args)
  (let* ((in-dir? (if (< 7 (len row)) (%eq? (nth row 7) (quote in-dir)) #f))
         (file (if in-dir? (text (drop-n (bytes f) (len (bytes (nth row 1))))) f))
         (pre (row-opt row 8))
         (j (if (if pre (%eq? kind (quote lua)) #f) (append (list (qx) (quote show) (quote value) (quote -e) pre file) args) (job tier kind file args))))
    (if in-dir? (%cons (nth row 1) j) j)))
(define (CELLS) (append-all (map cells-of (CORPORA))))
(define (append-all xss) (if (%null? xss) (quote ()) (append (%car xss) (append-all (%cdr xss)))))
