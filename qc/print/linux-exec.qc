;; Linux x86-64 executable pages are 4 KiB.
(def EXEC-PAGE 4096)
(def (publish from size)
  (let (page EXEC-PAGE start (& from (- 0 page)) end (& (+ from size (- page 1)) (- 0 page)))
    (if (= size 0) 0 (sys 10 start (- end start) 5))))

;; Linux images are executable without a platform signature.
(def (signed path) 0)

(def (code-align)
  (let (p (pages (take 0))) (store8 (fn 0) 8 p) p))
