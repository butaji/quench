(data (Nums bare) (InNums (words (block (rest int)))))
(data (Rows bare) (InRows (words (block (rest (seq int))))))
(define (rows-new n) (-> (int) Rows) (InRows (arr n (quote ()))))
(define (row-of t k) (-> (Rows int) (seq int)) (%load t k))
(define (row-put! t k xs) (-> (Rows int (seq int)) int) (fills t) (begin (%store t k xs) 0))
(define (num-of t k) (-> (Nums int) int) (%load t k))
(define (num-put! t k v) (-> (Nums int int) int) (fills t) (begin (%store t k v) 0))
(define (nums-of n v) (-> (int int) Nums) (InNums (arr n v)))
;; The same numbers with room for N.
(define (nums-wide t n) (-> (Nums int) Nums) (InNums (%grown t n 0)))
(define (nums-list t n acc) (-> (Nums int (seq int)) (seq int)) (if (%eq n 0) acc (nums-list t (%sub n 1) (%cons (num-of t (%sub n 1)) acc))))
;; The numbers of a list that was made last first, in their order up to the place I.
(define (back-into! t xs i) (-> (Nums (seq int) int) int) (fills t) (if (pair? xs) (begin (num-put! t i (%car xs)) (back-into! t (%cdr xs) (%sub i 1))) 0))
