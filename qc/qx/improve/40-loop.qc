; ---- the loop: qx improve SUBJECT... ----
; A subject is (NAME TARGET PROGRAMS): TARGET the QC source file to improve, PROGRAMS its workload, each a
; list of the source files concatenated into one surface program (TARGET among them). A round measures
; the target, tries every law at the sites in the functions that cost most, one rewrite per candidate, all
; at once, and keeps the candidates whose programs give the same outcomes for fewer instructions. The kept
; rewrites that do not overlap are tried together; the set, or else the best one alone, is written to the
; target, and the next round starts from it. The loop ends when no rewrite pays (each round lowers the
; cost, so it ends).
(define (MAX-CANDIDATES) 48)
(define (MAX-ROUNDS) 12)
(define (program-text files target text)
  (cat (map (fn (f) (%symcat (if (%eq? f target) text (%sys-read f)) (quote "\n"))) files)))
(define (subject-texts sub text) (map (fn (fs) (program-text fs (nth sub 1) text)) (nth sub 2)))
; the summed results of each text of texts as subject sub's target
(define (measure-all sub texts)
  (let ((p (len (nth sub 2))))
    (let ((rs (measure (append-all (map (fn (t) (subject-texts sub t)) texts)))))
      (map (fn (i) (sum-results (take (drop-n rs (* i p)) p))) (range 0 (len texts))))))
(define (append-all xss) (if (%null? xss) (quote ()) (append (%car xss) (append-all (%cdr xss)))))
(define (better? base r) (if r (if (tbl-equal? (%car r) (%car base)) (< (nth r 1) (nth base 1)) #f) #f))

; a candidate: (SITE EDIT), EDIT (START END TEXT)
(define (S-LAW site) (nth site 2))
(define (S-MODE site) (nth site 5))
(define (S-FN site) (nth site 6))
(define (edit-of s starts site)
  (let ((sp (span s starts (%car site) (nth site 1))))
    (list (%car sp) (nth sp 1) (render (nth site 4) (nth site 3) s starts (%car site) (nth site 1)))))
(define (ranked ss costs)
  (take (map (fn (p) (nth p 1))
             (rev (sort-by (fn (p) (%car p)) (keep (fn (p) (< 0 (%car p))) (map (fn (st) (list (tbl-get costs (S-FN st) 0) st)) ss))) (quote ())))
        (MAX-CANDIDATES)))
(define (overlaps? e es) (has? (fn (x) (if (< (%car e) (nth x 1)) (< (%car x) (nth e 1)) #f)) es))
(define (disjoint wins)
  (let go ((ws wins) (acc (quote ())))
    (if (%null? ws) acc (go (%cdr ws) (if (overlaps? (nth (%car ws) 1) (map (fn (w) (nth w 1)) acc)) acc (%cons (%car ws) acc))))))

; one round: (NEXT TRIED RULE-WINS). NEXT is (NEW-TEXT NEW-RESULT KEPT), or #f when no source rewrite
; pays; KEPT and RULE-WINS are wins (SITE EDIT GAIN RESULT).
; the laws of a round: the rows, and the helpers of the subject's first program with the target as s
(define (round-laws sub s) (law-index (%sys-parse (program-text (%car (nth sub 2)) (nth sub 1) s))))
(define (round sub s base)
  (let ((starts (form-starts s)) (forms (%sys-parse s)) (ix (round-laws sub s)))
    (let ((cands (map (fn (st) (list st (edit-of s starts st))) (ranked (sites forms ix) (nth base 2)))))
      (let ((wins (wins-of base cands (measure-all sub (map (fn (c) (splice s (list (nth c 1)))) cands)))))
        (let ((src (keep (fn (w) (%eq? (S-MODE (%car w)) (quote source))) wins)) (tried (map (fn (c) (S-LAW (%car c))) cands)))
          (list (if (%null? src) #f (best-set sub s base src)) tried (keep (fn (w) (%eq? (S-MODE (%car w)) (quote rule))) wins)))))))
; the candidates that pay, largest gain first
(define (wins-of base cands rs)
  (rev (sort-by (fn (w) (nth w 2))
                (keep (fn (w) w) (map (fn (i) (let ((r (nth rs i))) (if (better? base r) (list (nth (nth cands i) 0) (nth (nth cands i) 1) (- (nth base 1) (nth r 1)) r) #f)))
                                      (range 0 (len cands)))))
       (quote ())))
; the disjoint wins together, or else the best one alone: (NEW-TEXT RESULT KEPT)
(define (best-set sub s base wins)
  (let ((set (disjoint wins)))
    (let ((joined (splice s (map (fn (w) (nth w 1)) set))))
      (let ((r (%car (measure-all sub (list joined)))))
        (if (if (better? base r) (< (nth r 1) (nth (nth (%car wins) 3) 1)) #f)
            (list joined r set)
            (list (splice s (list (nth (%car wins) 1))) (nth (%car wins) 3) (list (%car wins))))))))
; what the rule wins of the last round save together, said once at the end
(define (say-rules sub s base rule-wins)
  (if (%null? rule-wins) 0
      (let ((set (best-set sub s base rule-wins)))
        (say (list (quote "  as rules of the build (not written): ") (itos (len (nth set 2))) (quote " sites would save ")
                   (itos (- (nth base 1) (nth (nth set 1) 1))) (quote " more instructions: ")
                   (tjoin (dedup (map (fn (w) (S-LAW (%car w))) (nth set 2))) (quote " ")))))))
(define (dedup xs) (tbl-keys (tbl-set-of xs)))

(define (say-kept sub s w)
  (say (list (quote "  ") (nth sub 1) (quote ":") (itos (line-at s (%car (nth w 1)))) (sp) (S-LAW (%car w)) (quote " in ") (S-FN (%car w))
             (quote ": -") (itos (nth w 2)) (quote " instructions"))))
(define (improve sub)
  (let ((s0 (%sys-read (nth sub 1))))
    (let ((b0 (%car (measure-all sub (list s0)))))
      (if (%eq? b0 #f) (begin (say (list (%car sub) (quote ": its programs fail as they are"))) 1)
          (let go ((s s0) (base b0) (r 1))
            (let ((out (if (< (MAX-ROUNDS) r) (list #f (quote ()) (quote ())) (round sub s base))))
              (if (%car out)
                  (let ((next (%car out)))
                    (begin (%sys-write (nth sub 1) (%car next))
                           (say (list (%car sub) (quote " round ") (itos r) (quote ": ") (itos (nth base 1)) (quote " -> ") (itos (nth (nth next 1) 1)) (quote " instructions")))
                           (each (fn (w) (say-kept sub s w)) (nth next 2))
                           (go (%car next) (nth next 1) (+ r 1))))
                  (begin (say (list (%car sub) (quote ": ") (itos (nth b0 1)) (quote " -> ") (itos (nth base 1)) (quote " instructions in ") (itos (- r 1))
                                    (quote " rounds; last round tried ") (itos (len (nth out 1))) (quote " rewrites")))
                         (say-rules sub s base (nth out 2))
                         0))))))))

(define (picked subs words) (if (%null? words) subs (keep (fn (s) (mem? (%car s) words)) subs)))
(define (main)
  (let ((start (%sys-clock)))
    (let ((fails (sum (map (fn (sub) (improve sub)) (picked (SUBJECTS) (%cdr (%sys-args)))))))
      (begin (say (list (quote "qx improve: ") (itos (- (%sys-clock) start)) (quote " ms"))) fails))))
