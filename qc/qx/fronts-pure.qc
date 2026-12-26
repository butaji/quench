(define (pure-rows lang) (-> (sym) (seq data))
  (let ((rows (all-kids (front-part lang (quote pure)))))
    (if (%null? rows)
      (fail
        (cat
          (list "the front-end " (%sys-text lang)
            " does not say which of its types are static: add a row (pure (static TYPE ...)) in qc/fronts.qc")))
      rows)))
(define (asks-of lang)
  (concat-map (fn (r) (if (head-is? r (quote asks)) (all-kids (kids-from r 1)) (quote ()))) (pure-rows lang)))
(define (stage-groups)
  (concat-map
    (fn (r)
      (let ((rows (part-named (kids-from r 1) (quote pure))))
        (if (%null? rows) rows (list (%cons (list (stage-name (bind-name r))) rows)))))
    (FRONTS)))
(define (stage-name lang) (%symcat "stages-" (%sys-text lang)))
(define (stage-words lang part)
  (app (if (%eq? part (quote unit)) (words-in (unit-names lang)) (words-in (front-part lang (quote given))))
    (words-in (kid (front-part lang part) (if (%eq? part (quote unit)) 2 1)))))
(define (stage-messages? xs) (-> (data) truth)
  (cond ((%null? xs) #t) ((not (pair? xs)) #f) ((sym? (%car xs)) (stage-messages? (%cdr xs))) (else #f)))
(define (stage-faults lang border made)
  (let* ((body (kid made 1))
         (term
           (if (if (%eq (len (all-kids made)) 2) (head-is? body (quote let)) #f)
             (list (quote let) border body)
             (fail "missing staged front-end body")))
         (result
           (image-apply "checker" (checker-tool)
             (typed-input (stage-name lang) (bordered lang) term lang #f (quote stages) (quote ()))))
         (messages (kid result 1)))
    (if
      (and (head-is? result (quote stage-evidence)) (pair? (%cdr result)) (%null? (kids-from result 2))
        (stage-messages? messages))
      (map (fn (l) (%sys-text l)) (all-kids messages))
      (fail "missing or malformed front-end type evidence"))))
(define (strict-stage-types lang)
  (begin
    (pure! lang (quote run) (made-facts lang (quote ())))
    (if (units? lang) (pure! lang (quote unit) (made-table lang)) 0)
    (out "verified")))
(define (impure-in lang part file)
  (let* ((as (parsed-as lang))
         (border (STAGE-BORDER as (stage-words as part)))
         (source (read-text file))
         (key
           (kept-name (cat (list "pure-" (%sys-text as) "-" (%sys-text part)))
             (list (%hash source) border (pure-rows as) (checker-tool) (bordered as)
               (hashes (in-roots (quote ("qc/shapes.qc" "qc/qx/fronts-pure.qc"))) 7))))
         (check (fn () (stage-faults as border (kid (quoted-text source) 1))))
         (save
           (fn (tmp)
             (let ((ls (check)))
               (if (wrote? tmp (if (%null? ls) key (cat (map (fn (l) (cat (list l (nl)))) ls))))
                 0
                 (fail "cannot save front-end type evidence")))))
         (path (memo (EXPANDED) key (fn (tmp path) (save tmp))))
         (record (read-text path))
         (verified
           (if (if (%eq? record key) #t (starts? "((" record)) record (begin (memo-done! path save) (read-text path)))))
    (cond
      ((%eq? verified key) (quote ()))
      ((starts? "((" verified) (keep non-blank? (lines-of verified)))
      (else (fail "invalid front-end type evidence")))))
(define (say-impure lang part file)
  (let* ((as (parsed-as lang)) (ls (impure-in as part file)))
    (out
      (cat
        (app (map (fn (l) (cat (list l (nl)))) ls)
          (list "impure-" (%sys-text as) "-" (%sys-text part) " " (itos (len-from ls 0)) (nl)))))))
(define (pure! lang part file)
  (let* ((as (parsed-as lang)) (ls (impure-in as part file)))
    (if (pair? ls)
      (fail
        (cat
          (refused ls
            (cat
              (list "impure " (%sys-text as) " refused: " (itos (len-from ls 0))
                " staged type or effect obligations remain unproved. Compilation stopped at the following places.")))))
      0)))
(define (STAGE-BORDER lang words)
  (let ((parts (all-kids (front-part (parsed-as lang) (quote parts)))))
    (concat-map
      (fn (w)
        (stage-bind w
          (keep (fn (r) (%eq? (kid r 1) w)) (app parts (map (fn (r) (list (kid r 1) (kid r 0) (kid r 2))) parts)))))
      words)))
(define (stage-bind w parsers)
  (if (pair? parsers)
    (list (list w (list (quote fn) (kid (%car parsers) 2) (quote (%exit 1)))))
    (let ((from (%symcat "staged-" w))) (list (list from (quote (fn () (%exit 1)))) (list w (list from))))))
(define (pure-image lang) (-> (str) str)
  (let ((as (parsed-as (lang-of (cat (list "x." lang))))))
    (begin (facts as) (if (units? as) (unit-table as) "") (main-image lang))))
