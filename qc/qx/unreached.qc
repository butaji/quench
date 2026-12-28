(define (unreached ds) (-> ((seq Def)) (seq Def))
  (let* ((named (keep (fn (d) (not (%eq? (def-name d) ""))) ds))
         (at (mask-in (program-masks)))
         (by (tbl-groups (map (fn (d) (%cons (def-name d) d)) named)))
         (live (tbl-new 65536)))
    (begin
      (reach-from! by at live (map (fn (n) (%sys-text n)) (rust-names)) -1)
      (each (fn (d) (reach-from! by at live (def-uses d) (at (def-file d))))
        (keep (fn (d) (or (%eq? (def-name d) "") (law-file? (def-file d)))) ds))
      (keep (fn (d) (not (or (law-file? (def-file d)) (tbl-has? live (def-label d))))) named))))
(define (law-file? f) (-> (str) truth) (starts? "qc/qx/check/" f))
(define (program-masks) (-> () (HashTable str int))
  (let ((t (tbl-new 1024)))
    (begin
      (fold
        (fn (p bit)
          (begin (each (fn (f) (tbl-put! t f (%or bit (int-in (tbl-get t f 0))))) (program-sources p)) (%mul bit 2)))
        1 (ZERO-PROGRAMS))
      t)))
(define (mask-in masks) (-> ((HashTable str int)) (-> (str) int))
  (fn (f) (if (starts? "qc/qx/" f) -1 (let ((m (int-in (tbl-get masks f 0)))) (if (%eq m 0) -1 m)))))
(define (reach-from! by at live uses from)
  (-> ((HashTable str (seq Def)) (-> (str) int) (HashTable str int) (seq Term) int) int)
  (fills live)
  (each
    (fn (a)
      (each
        (fn (d)
          (let ((m (at (def-file d))))
            (if (or (%eq (%and from m) 0) (tbl-has? live (def-label d)))
              0
              (begin (tbl-put! live (def-label d) 1) (reach-from! by at live (def-uses d) m)))))
        (tbl-get by (%sys-text a) (quote ()))))
    uses))
