# Water lab `r5`

256x256 cells of 16 m, 541 frames over 4.00 h, solver dt 0.20000000298023224 s, wall 169 s, mass error 1.59e-10

checkerboard index (final frame, surface |2nd diff| > 5 cm alternating): 0.005

| river | inflow m3/s | normal h m | steady h m (ratio) | Fr | section Q 25/50/75 % of (inflow - storage above) | notes |
|---|---|---|---|---|---|---|
| straight_s_narrow | 40 | 0.89 | 1.02 (1.15) | 0.27 | 1.00 / 1.00 / 1.00 |  |
| straight_n_wide_fills | 300 | 1.90 | 2.05 (1.08) | 0.22 | 1.00 / 1.00 / 1.00 | still filling (5% of inflow stored) |
- **straight_n_wide_fills**: barrier 6 m at 50%; first 30 min stores 300 m3/s of 300 (100%)
  - pool surface near the barrier: spread 0.01 m over 881 cells
| meander_s_breach | 120 | 1.12 | 1.40 (1.25) | 0.30 | 1.00 / 1.00 / 1.00 | still filling (21% of inflow stored) |
- **meander_s_breach**: barrier 5 m at 40%; first 30 min stores 121 m3/s of 120 (101%)
  - pool surface near the barrier: spread 0.00 m over 642 cells
  - breach t=7200: peak 981 m3/s at +70 s; upstream depth h0 5.5 m (Ritter front 14.6 m/s)
  - front arrivals +20 cells at 70 s, +40 cells at 170 s, +60 cells at 300 s: 2.8 m/s between them (0.19 of Ritter)
  - reservoir drains 90 % in 30 min (0.83 -> 0.19 Mm3)
| steep_s_dambreak | 150 | 0.96 | 1.02 (1.07) | 0.56 | 1.00 / 1.00 / 1.00 |  |
- **steep_s_dambreak**: barrier 10 m at 60%; first 30 min stores 147 m3/s of 150 (98%)
  - pool surface near the barrier: spread 0.01 m over 695 cells
  - breach t=6000: peak 1702 m3/s at +50 s; upstream depth h0 6.8 m (Ritter front 16.3 m/s)
  - front arrivals +20 cells at 50 s, +40 cells at 110 s, +60 cells at 170 s: 5.3 m/s between them (0.33 of Ritter)
  - reservoir drains 90 % in 12 min (0.82 -> 0.21 Mm3)
| straight_e_notch | 250 | 1.61 | 1.78 (1.11) | 0.28 | 1.00 / 1.00 / 1.00 |  |
- **straight_e_notch**: barrier 8 m at 50%; first 30 min stores 250 m3/s of 250 (100%)
  - pool surface near the barrier: spread 0.01 m over 853 cells
  - breach t=8400: peak 1509 m3/s at +40 s; upstream depth h0 8.1 m (Ritter front 17.8 m/s)
  - front arrivals +20 cells at 40 s, +40 cells at 120 s: 4.0 m/s between them (0.23 of Ritter)
  - reservoir drains 90 % in 42 min (1.84 -> 0.26 Mm3)
| sbend_e | 80 | 0.81 | 1.00 (1.24) | 0.34 | 1.00 / 1.00 / 1.00 |  |
| diagonal_se_overtop | 100 | 1.14 | 1.45 (1.28) | 0.24 | 1.00 / 1.00 / 1.00 | still filling (7% of inflow stored) |
- **diagonal_se_overtop**: barrier 3 m at 50%; first 30 min stores 99 m3/s of 100 (99%)
  - overtops from t=11640 s (164 min after placing)
  - pool surface near the barrier: spread 0.01 m over 649 cells
| west_then_south | 60 | 0.74 | 0.93 (1.26) | 0.28 | 1.00 / 1.00 / 1.00 |  |

## Flags

- none