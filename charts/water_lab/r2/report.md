# Water lab `r2`

256x256 cells of 16 m, 541 frames over 4.00 h, solver dt 0.20000000298023224 s, wall 246 s, mass error 3.50e-10

checkerboard index (final frame, surface |2nd diff| > 5 cm alternating): 0.015

| river | inflow m3/s | normal h m | steady h m (ratio) | Fr | section Q 25/50/75 % of inflow | notes |
|---|---|---|---|---|---|---|
| straight_s_narrow | 40 | 0.89 | 0.89 (1.00) | 0.32 | 1.00 / 1.00 / 1.00 |  |
| straight_n_wide_fills | 300 | 1.90 | 1.93 (1.02) | 0.25 | 1.01 / 1.02 / 1.03 |  |
- **straight_n_wide_fills**: barrier 6 m at 50%; first 30 min stores 300 m3/s of 300 (100%)
  - pool surface near the barrier: spread 0.01 m over 874 cells
| meander_s_breach | 120 | 1.12 | 1.28 (1.14) | 0.33 | 1.02 / 1.03 / 0.97 |  |
- **meander_s_breach**: barrier 5 m at 40%; first 30 min stores 118 m3/s of 120 (99%)
  - pool surface near the barrier: spread 0.00 m over 675 cells
  - breach t=7200: peak 912 m3/s at +60 s; upstream depth h0 5.3 m (Ritter front 14.4 m/s)
  - front arrivals +20 cells at 70 s, +40 cells at 170 s, +60 cells at 290 s: 2.9 m/s between them (0.20 of Ritter)
  - reservoir drains 90 % in 29 min (0.81 -> 0.18 Mm3)
| steep_s_dambreak | 150 | 0.96 | 0.96 (1.00) | 0.64 | 1.00 / 1.00 / 1.00 |  |
- **steep_s_dambreak**: barrier 10 m at 60%; first 30 min stores 143 m3/s of 150 (95%)
  - pool surface near the barrier: spread 0.01 m over 672 cells
  - breach t=6000: peak 2191 m3/s at +40 s; upstream depth h0 6.8 m (Ritter front 16.3 m/s)
  - front arrivals +20 cells at 50 s, +40 cells at 100 s, +60 cells at 150 s: 6.4 m/s between them (0.39 of Ritter)
  - reservoir drains 90 % in 8 min (0.78 -> 0.18 Mm3)
| straight_e_notch | 250 | 1.61 | 1.61 (1.00) | 0.35 | 1.00 / 1.00 / 1.01 |  |
- **straight_e_notch**: barrier 8 m at 50%; first 30 min stores 250 m3/s of 250 (100%)
  - pool surface near the barrier: spread 4.00 m over 798 cells
  - breach t=8400: peak 1495 m3/s at +150 s; upstream depth h0 8.2 m (Ritter front 17.9 m/s)
  - front arrivals +20 cells at 50 s, +40 cells at 120 s: 4.6 m/s between them (0.26 of Ritter)
  - reservoir drains 90 % in 41 min (1.80 -> 0.22 Mm3)
| sbend_e | 80 | 0.81 | 0.92 (1.14) | 0.38 | 1.00 / 0.99 / 1.07 |  |
| diagonal_se_overtop | 100 | 1.14 | 1.35 (1.18) | 0.26 | 0.90 / 1.09 / 0.85 |  |
- **diagonal_se_overtop**: barrier 3 m at 50%; first 30 min stores 99 m3/s of 100 (99%)
  - overtops from t=12480 s (178 min after placing)
  - pool surface near the barrier: spread 0.01 m over 723 cells
| west_then_south | 60 | 0.74 | 0.74 (1.00) | 0.37 | 1.00 / 1.00 / 1.00 |  |

## Flags

- straight_e_notch: pool near the barrier not level (4.00 m spread)