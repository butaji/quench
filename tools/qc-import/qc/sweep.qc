;; Collect a stopped graph with declared layouts only. The value -2 is
;; disjoint from field masks (nonnegative) and tagged sequences (-1).
(def (obs-mask w) (load8 (+ (obs-meta w) (obs-extent)) 0))
(def (obs-weak? w) (= (obs-mask w) -2))
(apart (obs-weak b)
  (let (mode (rt-load b 0) n (rt-len b))
    (obs-verify (and (>= mode 1) (<= mode 4) (= (& n 1) 1)) 49)
    (obs-layout b n -2)))
;; Even a weak edge must refer to an exact object start. Check before
;; deciding liveness, so a malformed entry cannot trigger partial clearing.
(def (obs-valid w)
  (or (not (rt-handle? w)) (!= (load8 (obs-meta w) 0) 0)))
(apart (obs-live? w)
  (or (not (rt-handle? w)) (obs-seen w) (= (rt-tag w) K-STR)))

;; A live key shades its value in an ephemeron; a weak value holds its
;; key strongly. Weak/weak pairs and answer caches hold neither edge.
(apart (obs-table b clear)
  (let (mode (rt-load b 0))
    (rec go (i 0)
      (if (< i (x-wt-cap b))
        (let (k (x-wt-key b i) v (x-wt-val b i))
          (if (!= k RT-NIL)
            (if clear
              (if (x-gc-dead-mode? k v mode 0 0 0) (x-wt-fill b i RT-NIL 0))
              (not (and (obs-valid k) (obs-valid v))) (obs-block)
              (do (if (or (= (rt-tag k) K-STR) (= mode 2)) (obs-edge k))
                  (if (or (= (rt-tag v) K-STR) (and (= mode 1) (obs-live? k))) (obs-edge v)))))
          (go (+ i 1)))))))
(apart (obs-tables clear)
  (rec go (i 0)
    (if (< i (load8 OBS-GRAPH 16))
      (let (w (load8 (obs-queue i) 0))
        (if (obs-weak? w) (obs-table w clear))
        (go (+ i 1))))))
(apart (obs-fixed)
  (obs-drain)
  (let (n (load8 OBS-GRAPH 16))
    (obs-tables 0)
    (if (!= n (load8 OBS-GRAPH 16)) (obs-fixed))))

;; Dead intervals below survivors become nonobjects. The trailing interval
;; goes directly back to the existing bump allocator, without relocating.
(apart (obs-sweep)
  (let (n (obs-extent))
    (rec go (i 0 p 0)
      (if (= i n) p
        (let (next (+ i (header-size (load8 (+ (rt-space) i) 0))))
          (if (obs-seen (+ RT-NIL 1 i))
            (do (if (< p i) (store8 (+ (rt-space) p) 0 (header 0 PLAIN (- i p))))
                (go next next))
            (go next p)))))))
(apart (obs-commit)
  (obs-fixed)
  (let (ok (not (obs-blocked)) n (if ok (do (obs-tables 1) (obs-sweep)) (obs-extent)))
    (obs-end)
    (store8 RT-NEXT 0 n)
    ok))
;; Only the probe's root domain is complete. Refuse while additional
;; activations exist, before reading the inactive main stack.
(moves (obs-collect)
  (if (load8 RT-CONT 8) (obs-block)
    (do (obs-range (load8 RT-ROOT T-BOTTOM) (vals) -1)
        (obs-edge (rt-seg-ask))
        (obs-globals)
        (obs-range (rt-names) (+ (rt-names) (* (rt-slots) 8)) -1)))
  (obs-commit))
