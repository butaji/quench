(define (intl-value-rows)
  (list
    (list "calendar"
      (list "buddhist" "chinese" "coptic" "dangi" "ethioaa" "ethiopic" "gregory" "hebrew" "indian" "islamic-civil"
        "islamic-tbla" "islamic-umalqura" "iso8601" "japanese" "persian" "roc"))
    (list "collation"
      (list "big5han" "compat" "dict" "direct" "ducet" "emoji" "eor" "gb2312" "phonebk" "phonetic" "pinyin" "reformed"
        "stroke" "trad" "traditio"))
    (list "currency" (list "AUD" "CAD" "CHF" "CNY" "EUR" "GBP" "JPY" "USD"))
    (list "timeZone"
      (list "America/Los_Angeles" "America/New_York" "Asia/Tokyo" "Etc/GMT+1" "Etc/GMT+10" "Etc/GMT+11" "Etc/GMT+12"
        "Etc/GMT+2" "Etc/GMT+3" "Etc/GMT+4" "Etc/GMT+5" "Etc/GMT+6" "Etc/GMT+7" "Etc/GMT+8" "Etc/GMT+9" "Etc/GMT-1"
        "Etc/GMT-10" "Etc/GMT-11" "Etc/GMT-12" "Etc/GMT-13" "Etc/GMT-14" "Etc/GMT-2" "Etc/GMT-3" "Etc/GMT-4" "Etc/GMT-5"
        "Etc/GMT-6" "Etc/GMT-7" "Etc/GMT-8" "Etc/GMT-9" "Europe/London" "Europe/Paris" "UTC"))
    (list "unit"
      (list "acre" "bit" "byte" "celsius" "centimeter" "day" "degree" "fahrenheit" "fluid-ounce" "foot" "gallon"
        "gigabit" "gigabyte" "gram" "hectare" "hour" "inch" "kilobit" "kilobyte" "kilogram" "kilometer" "liter"
        "megabit" "megabyte" "meter" "microsecond" "mile" "mile-scandinavian" "milliliter" "millimeter" "millisecond"
        "minute" "month" "nanosecond" "ounce" "percent" "petabyte" "pound" "second" "stone" "terabit" "terabyte" "week"
        "yard" "year"))))
(define (intl-gf-rows-a)
  (list (list "aar-x-private" "aa-x-private") (list "art-lojban" "jbo") (list "cel-gaulish" "xtg") (list "ces" "cs")
    (list "cmn" "zh") (list "cmn-hans" "zh-Hans") (list "cmn-hans-cn" "zh-Hans-CN")
    (list "cmn-hans-cn-u-ca-t-ca-x-t-u" "zh-Hans-CN-t-ca-u-ca-x-t-u") (list "cnr" "sr-ME") (list "cnr-ba" "sr-BA")
    (list "de-dd" "de-DE") (list "de-t-m0-din-k0-qwertz" "de-t-k0-qwertz-m0-din") (list "en-810" "en-RU")
    (list "en-su" "en-RU") (list "en-t-iw" "en-t-he") (list "heb-x-private" "he-x-private") (list "hy-arevela" "hy")
    (list "hy-arevmda" "hyw") (list "hy-ru" "hy-AM")))
(define (intl-gf-rows-b)
  (list (list "in" "id") (list "ja-latn-hepburn-heploc" "ja-Latn-alalc97") (list "ji" "yi") (list "mo" "ro")
    (list "ru-810" "ru-RU") (list "ru-su" "ru-RU") (list "sgn-gr" "gss") (list "sh" "sr-Latn")
    (list "sh-cyrl" "sr-Cyrl") (list "sl-rozaj-biske-1994" "sl-1994-biske-rozaj")
    (list "sl-t-sl-rozaj-biske-1994" "sl-t-sl-1994-biske-rozaj") (list "und-810" "und-RU")
    (list "und-latn-t-und-hani-m0-names" "und-Latn-t-und-hani-m0-prprname") (list "und-su" "und-RU")
    (list "zh-guoyu" "zh") (list "zh-hakka" "hak") (list "zh-min-nan" "nan") (list "zh-xiang" "hsn")
    (list "zh-yue" "yue")))
(define (intl-bad-rows) (list "en-gb-oed" "no-bok" "no-nyn" "sgn-ils" "zh-min" "zh-min-nan"))
