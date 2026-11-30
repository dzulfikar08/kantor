# Test data

- `hs.csv`: Holzinger & Swineford (1939), the 301 cases of the Grant-White
  and Pasteur schools as the R package lavaan ships them
  (`HolzingerSwineford1939`, GPL-2 | GPL-3 package; the scores are a
  published 1939 dataset). Columns `id`, `sex`, `school`, `x1`–`x9`.
- `poldem.csv`: Bollen's (1989) industrialization and political democracy
  data, 75 countries, as lavaan ships it (`PoliticalDemocracy`).
- `likert.csv`: synthetic, made by `tools/sem/goldens.R` (seeded): 250
  answers on a 1–5 scale to 16 items of four constructs, and a text
  `gender` column.
