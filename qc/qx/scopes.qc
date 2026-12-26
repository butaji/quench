(define (files-apart files) (-> ((seq str)) (seq str))
  (if (%null? files)
    files
    (let ((once (each-once files (tbl-set-of (quote ())))))
      (begin
        (memo-as "names" (CHECKED) (cat (list (itos (mixed (hashes once 11) (%hash (%sys-show once)))) ".one"))
          (fn (tmp path) (begin (names-apart-in! once) (keep-text! tmp "ok"))))
        once))))
(define (names-apart-in! files) (-> ((seq str)) (seq str)) (begin (one-home! (tbl-set-of (quote ())) files) files))
(define (each-once files seen)
  (fills seen)
  (if (%null? files)
    files
    (if (tbl-has? seen (%car files))
      (each-once (%cdr files) seen)
      (begin (tbl-put! seen (%car files) #t) (%cons (%car files) (each-once (%cdr files) seen))))))
(define (one-home! homes files)
  (fills homes)
  (if (%null? files)
    0
    (begin (names-home! homes (%car files) (unit-names-in (%car files))) (one-home! homes (%cdr files)))))
(define (names-home! homes file ns)
  (fills homes)
  (cond
    ((%null? ns) 0)
    ((tbl-has? homes (%car ns))
     (fail
       (cat
         (list (%sys-text (%car ns)) " is defined twice in one program, in "
           (text-or-empty (tbl-get homes (%car ns) "")) " and in " (from-root file)
           ": give one of them a name of its own"))))
    (else (begin (tbl-put! homes (%car ns) (from-root file)) (names-home! homes file (%cdr ns))))))
(define (unit-names-in file) (-> (str) (seq sym))
  (concat-map (fn (d) (if (head-is? d (quote define)) (words-in (names-made d)) (quote ())))
    (all-kids (one-in (cat (list "(" (read-text file) "\n)"))))))
