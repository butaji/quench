;; Darwin stat64 layout, descriptor-relative open and F_GETPATH.
(def RT-CWD -2)
(def RT-ROOT-FLAGS 0x1100000)  ; O_DIRECTORY | O_CLOEXEC
(def STAT-MODE 4)
(def STAT-LENGTH 96)
(apart (rt-on-linux no args) -38)
(apart (rt-real-file p)
  (let (path (rt-symcat p (rt-sym "\0")) fd (sys OPEN-AS (rt-data path) 0x8004 0))
    (if (< fd 0) RT-NIL
      (let (room (fresh 1024) st (fresh 144)
            ok (and (= (sys 5 fd st) 0) (= (& (load4 st STAT-MODE) 0xf000) 0x8000)
                    (= (sys 72 fd 50 room) 0)))
        (sys 3 fd)
        (if ok (rt-cstr room) RT-NIL)))))

;; Split a private copy, retaining the directory descriptor across steps.
;; Every component gets O_NOFOLLOW. Intermediate names require O_DIRECTORY.
;; rt-relative? has already rejected absolute paths, NUL and parent steps.
(apart (rt-open-at base path readable)
  (let (buf (fresh 4096) n (rt-byte-len path))
    (rt-check (u< n 4096))
    (copy buf (rt-data path) n)
    (rec go (fd base start 0 i 0)
      (if (and (< i n) (!= (load1 buf i) '/')) (go fd start (+ i 1))
          (and (= i start) (< i n)) (go fd (+ i 1) (+ i 1))
          (let (flags (| 0x104 (if (< i n) RT-ROOT-FLAGS readable 0 0x8000)))
            (store1 buf i 0)
            (let (next (sys 257 fd (+ buf start) flags 0))
              (if (>= fd 0) (sys 3 fd))
              (if (or (< next 0) (= i n)) next (go next (+ i 1) (+ i 1)))))))))
(apart (rt-timestamp kind)
  (let (t (fresh 16))
    (rt-check (= (sys 96 t 0 0) 0))
    (+ (* (load8 t 0) 1000000000) (* (load4 t 8) 1000))))
(def (rt-timer-wait ms) (sys 7 0 0 ms))
