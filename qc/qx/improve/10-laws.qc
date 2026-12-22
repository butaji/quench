; ---- laws: the rewrites qx improve tries, as rows (NAME PATTERN TEMPLATE GUARD) ----
; A pattern is a QC term; a symbol that starts with ? matches any term (the same term at each of its
; places). The template is written with the pattern's ?names, each standing for the source text of the
; term it matched (so comments and layout inside it are kept). GUARD names a test over the match (a row
; of GUARDS); any accepts every match. A law is general: it holds for every QC program in which its words
; mean what the shared library says. qx improve keeps a rewrite only where the program's results are the
; same and its cost is lower, so a law that does not hold or does not pay at a site is never kept there.
(define (LAWS forms) (append (LIST-LAWS) (append (CONTROL-LAWS) (append (TEXT-LAWS) (inline-laws forms)))))

; A row may name a fifth column, its mode: source (the default) writes a kept rewrite into the source;
; rule only measures it, as evidence for a general rule of the build (qx improve reports what it saves).
(define (row-mode row) (if (pair? (drop-n row 4)) (nth row 4) (quote source)))

; ---- guards: name -> a test of the bindings ----
(define (guard-ok? g bs)
  (if (pair? g) (all? (fn (v) (simple-term? (bound-term v bs) (PURE-OPS))) (%cdr g)) (guard-row g bs)))
(define (guard-row g bs)
  (case g
    ((any) #t)
    (else #f)))

; ---- matching: bindings are rows (VAR TERM PATH), PATH the reversed child indexes from the site ----
(define (pair? x) (if (%null? x) #f (%eq? (%kind x) (quote list))))
(define (sym? x) (%eq? (%kind x) (quote sym)))
(define (var? p) (if (sym? p) (= (%symbyte p 0) 63) #f))
(define (bound v bs) (if (%null? bs) #f (if (%eq? (%car (%car bs)) v) (%car bs) (bound v (%cdr bs)))))
(define (bound-term v bs) (let ((b (bound v bs))) (if b (nth b 1) #f)))
(define (FAIL) (quote no-match))
(define (failed? bs) (%eq? bs (FAIL)))
(define (match p t at bs)
  (cond ((failed? bs) bs)
        ((var? p) (let ((b (bound p bs))) (if b (if (tbl-equal? (nth b 1) t) bs (FAIL)) (%cons (list p t at) bs))))
        ((pair? p) (if (pair? t) (match-list p t at 0 bs) (FAIL)))
        ((%null? p) (if (%null? t) bs (FAIL)))
        (else (if (%eq? p t) bs (FAIL)))))
(define (match-list ps ts at i bs)
  (cond ((failed? bs) bs)
        ((%null? ps) (if (%null? ts) bs (FAIL)))
        ((not-pair? ts) (FAIL))
        (else (match-list (%cdr ps) (%cdr ts) at (+ i 1) (match (%car ps) (%car ts) (%cons i at) bs)))))
(define (not-pair? x) (if (pair? x) #f #t))

; the laws by the head symbol of their pattern: one lookup per site
; ix is a 2-word block: the laws by head, and the form tags (FORM-TAGS, 20-sites.qc)
(define (law-index forms)
  (let ((t (tbl-new 0)) (ix (%alloc 2)))
    (begin (each (fn (row) (tbl-put! t (%car (nth row 1)) (append (tbl-get t (%car (nth row 1)) (quote ())) (list row)))) (LAWS forms))
           (%store ix 0 t) (%store ix 1 (FORM-TAGS)) ix)))
; the rows that rewrite term t: each (LAW BINDINGS TEMPLATE)
(define (rewrites ix t)
  (if (sym? (%car t))
      (let go ((rows (tbl-get (%load ix 0) (%car t) (quote ()))) (acc (quote ())))
        (if (%null? rows) acc
            (let ((row (%car rows)))
              (let ((bs (match (nth row 1) t (quote ()) (quote ()))))
                (go (%cdr rows) (if (failed? bs) acc (if (guard-ok? (nth row 3) bs) (%cons (list (%car row) bs (nth row 2) (row-mode row)) acc) acc)))))))
      (quote ())))
