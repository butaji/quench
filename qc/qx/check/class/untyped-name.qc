(let ((read (fn (at) (let ((got (%peek at))) (if (%null? got) 1 0))))) (read 4096))
