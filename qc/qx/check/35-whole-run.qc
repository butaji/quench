(define (whole-value-cases) (-> () Term)
  (quote ((value-in-its-own-functions (0 5 101) ()
            (let
              ((kept
                 (fn (ids s)
                   (if (%null? ids) s (let ((a (%car ids)) (inner (kept (%cdr ids) s))) (fn (i) (%add a (inner i)))))))
               (looped
                 (fn (n k ids)
                   (let
                     ((after (fn (i) (tries i)))
                      (tries (fn (i) (if (%lt i 100) (pass i) (k i))))
                      (pass (fn (i) (body (%add i n))))
                      (body (kept ids (fn (i) (after i)))))
                     (fn (i) (tries i))))))
              (fn (d) ((looped (%add d 1) (fn (i) i) (%cons d (quote ()))) 1)))
            ended 0 0)
          (known-text-in-bytes (0 5) ()
            (fn (d) (%find (if (%eq d 0) (quote ab) (quote xab)) (%symbytes (%cons (quote a) (%cons 98 (quote ())))) 0))
            ended 0 0)
          (empty-text-before-bytes (0 5) ()
            (fn (d) (%find (quote ab) (%symbytes (%cons (quote "") (%cons 98 (quote ())))) d)) ended 0 0)
          (bytes-in-a-text-survive (0 1) ()
            (fn (d)
              (%add
                (%mul 3
                  (%add
                    (%mul 3
                      (%add
                        (%mul 3
                          (%add
                            (%mul 3
                              (%add
                                (%mul 3
                                  (%add
                                    (%mul 3
                                      (%add
                                        (%mul 3
                                          (%add (%mul 3 0)
                                            (%add (%symbyte (%symbytes (%cons 94 (%cons 0 (quote ())))) d)
                                              (%symbyte (%symcat (quote x) (%symbytes (%cons 0 (quote ())))) d))))
                                        (%add (%symbyte (%symbytes (%cons 94 (%cons 9 (quote ())))) d)
                                          (%symbyte (%symcat (quote x) (%symbytes (%cons 9 (quote ())))) d))))
                                    (%add (%symbyte (%symbytes (%cons 94 (%cons 10 (quote ())))) d)
                                      (%symbyte (%symcat (quote x) (%symbytes (%cons 10 (quote ())))) d))))
                                (%add (%symbyte (%symbytes (%cons 94 (%cons 13 (quote ())))) d)
                                  (%symbyte (%symcat (quote x) (%symbytes (%cons 13 (quote ())))) d))))
                            (%add (%symbyte (%symbytes (%cons 94 (%cons 34 (quote ())))) d)
                              (%symbyte (%symcat (quote x) (%symbytes (%cons 34 (quote ())))) d))))
                        (%add (%symbyte (%symbytes (%cons 94 (%cons 92 (quote ())))) d)
                          (%symbyte (%symcat (quote x) (%symbytes (%cons 92 (quote ())))) d))))
                    (%add (%symbyte (%symbytes (%cons 94 (%cons 127 (quote ())))) d)
                      (%symbyte (%symcat (quote x) (%symbytes (%cons 127 (quote ())))) d))))
                (%add (%symbyte (%symbytes (%cons 94 (%cons 200 (quote ())))) d)
                  (%symbyte (%symcat (quote x) (%symbytes (%cons 200 (quote ())))) d))))
            ended 0 0))))
(define (mark-count m t) (cond ((%eq? t m) 1) ((pair? t) (+ (mark-count m (%car t)) (mark-count m (%cdr t)))) (else 0)))
(define (whole-laws img) (-> (sym) (seq Law))
  (let ((cs (app (all-kids (whole-cases)) (all-kids (whole-value-cases)))))
    (map (fn (co) (Law (%symcat (quote "whole ") (name-in (%car co))) (whole-verdict (%car co) (%cdr co))))
      (zip cs
        (run-jobs
          (map (fn (c) (on-image img (%symcat (quote res-whole-) (name-in c)) (list (quote whole) (kid c 3) (kid c 2))))
            cs))))))
(define (whole-verdict c o)
  (if (term-text? o)
    (let* ((made (one-in o)) (n (mark-count (kid c 4) made)))
      (told
        (app (value-finding (%symcat (quote whole-) (name-in c)) (kid c 1) (kid c 3) made)
          (if (if (< n (int-in (kid c 5))) #t (< (int-in (kid c 6)) n))
            (list1 (%cons (%sys-text (kid c 4)) (cat (list "written " (itos n) " times"))))
            (quote ())))))
    o))
