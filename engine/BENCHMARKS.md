# lc0 benchmarks

Measured 2026-10-10 with lc0 v0.32.1 built by `engine/build-lc0.sh` (x86_64, Metal + BLAS + Eigen).

**Machine:** MacBookPro15,1, Intel Core i9-9880H, 16 GB RAM, AMD Radeon Pro 560X (4 GB) plus Intel UHD 630, macOS 15.8.1.

## Raw network speed (`lc0 backendbench`, nodes per second)

| Network | Backend | Batch 1 | Batch 64 | Batch 256 |
|---|---|---|---|---|
| 791556 (192x15) | metal, gpu=1 (Radeon Pro 560X) | 23 | 376 | **607** |
| 791556 | metal, gpu=0 (Intel UHD 630) | 9 | ~13 | — |
| 791556 | blas (Accelerate) | 52 | ~106 | — |
| T1-256x10 (transformer) | metal, gpu=1 | — | 42 | 51 |
| T1-256x10 | blas | 25 | 53 | — |

## Search speed

`lc0 benchmark --backend=metal --backend-opts=gpu=1 --nodes=3000`, network 791556: 130–400 nps per position, **227 nps overall**. The first position includes Metal graph warm-up.

## Correctness

`--backend=check --backend-opts="mode=check,freq=1.0,metal(gpu=1),blas"`: every batch passed. Metal on the Radeon agrees with the CPU within a relative tolerance of 1e-4.

## Conclusions for this Mac

- **Full-strength default:** network 791556 on `metal` with `gpu=1`.
- lc0's default Metal device (`gpu=0`) is the integrated Intel GPU here, which is about 45x slower. The app benchmarks every GPU and stores the fastest; it does not rely on the default.
- The transformer nets (T1, BT3, BT4) are too slow on this GPU for comfortable analysis. They stay in the catalog for Apple Silicon.
- Maia and the weak Leela levels use the `blas` backend at 1 to 4 nodes per move, so there is no GPU start-up cost.

## Opponent level calibration

**Current ladder (2), 2026-12-24.** Ratings are on the **Lichess rapid** scale. The anchors are Lichess's own Maia bots, which play these networks at one node against people: maia1 (Maia 1100) **1540**, maia5 (Maia 1500) **1612**, maia9 (Maia 1900) **1733** rapid, from hundreds of thousands of games each (December 2026). Everything else was measured with engine matches (`calibrate`, 100–200 games per pairing, alternating colours) on the Intel MacBook Pro above. Maia-against-Maia matches spread the networks almost exactly like Lichess does (1900 against 1100: +191 here, +193 on Lichess), which is what allows the engine results to be placed on that scale. The precision is about ±60 up to 2200, and rougher above, where everything is extrapolated from Maia 2200.

Stockfish's `UCI_Elo` was tried as an anchor and rejected: it put Maia 1100 at 1141 and Maia 1900 at 1563, a spread twice as wide as against people.

### What was wrong before

The old ladder treated each Maia network as playing at its name. At one node, though, every Maia network plays between about 1500 and 1770 (100 games each against Maia 1500):

| Network | 1100 | 1200 | 1300 | 1400 | 1500 | 1600 | 1700 | 1800 | 1900 | 2200 (community) |
|---|---|---|---|---|---|---|---|---|---|---|
| Plays at, 1 node | 1510 | 1500 | 1555 | 1575 | 1612 | 1620–1700 | 1665–1720 | 1620 | 1695–1733 | 1730–1770 |

So Maia 1100 played about 400 above its name and Maia 2200 about 450 below. The weak Leela levels, measured against those names, were off as well: Leela 1 "750" played about 1065, and Leela 3 "1100" about 1580. These old strengths are kept as `legacyElo` in `levels.json`. Games record the ladder they were played on (the `GrandieLadder` PGN header), and Progress rates older games with the old strengths.

### How the levels reach their ratings

- **Below Maia's own strength:** a constant temperature (`TempDecayMoves 0`), so Maia samples from its own move probabilities all game. At temperature 1.0 Maia 1100 loses about 460 points, landing near 1080, which is what a network imitating 1100 players should play like.
- **Above it:** a few nodes of search, which removes the tactical misses a one-node network makes. Search on the 2200 network, against Maia 1900 at one node: 8 nodes +215, 32 nodes +417, 128 nodes +600 or more.
- Every move takes under 30 ms on the CPU, so the human-like pause sets the pace.

| Level | Network | Nodes | Temperature | Check | Score | Measured |
|---|---|---|---|---|---|---|
| Maia 1100 | maia-1100 | 1 | 0.98 | ladder chain from Maia 1500 | — | ≈ 1100 |
| Maia 1200–1700 | own | 1 | 0.85, 0.8, 0.68, 0.57, 0.45, none | each against the next level up | 33–44% | 100-point steps (±40) |
| Maia 1800 | maia-1800 | 4 | — | Maia 1900 | 32% | ≈ 1780 |
| Maia 1900 | maia-1900 | 6 | — | Maia 1900 at 1 node (1733) | 74% | ≈ 1915 |
| Maia 2200 | maia-2200 | 24 | — | Maia 1900 | 86% | ≈ 2215 |
| Leela 1 | 703810 | 1 | 1.5 | Maia 1100 | 13–14% | ≈ 770–785 |
| Leela 2 | 703810 | 1 | 1.2 | Maia 1100 | 20% | ≈ 860 |
| Leela 3 | 703810 | 1 | 0.97 | Maia 1100 | 51% | ≈ 1105 |
| Leela 4 | 703810 | 1 | 0.75 | Maia 1400 | 55% | ≈ 1435 |
| Leela 5 | 703810 | 1 | 0.55 | Maia 1900 | 45% | ≈ 1865 |
| Leela 6 | 703810 | 1 | 0.4 | Maia 1900 | 68% | ≈ 2030 |
| Leela 7 | 791556 | 1 | 0.1 | Maia 2200 | 82% | ≈ 2480 |
| Leela 8 | 791556 | 8 | 0.1 → 0 over 20 moves | Leela 7 | 83% | ≈ 2755 |

The chain from Maia 1100 to Maia 1900 adds up to +789 against a target of +800. Leela 7 and 8 keep their listed 2400 and 2650: the measured values above them rest on one extrapolated anchor.

To try settings without editing `levels.json`, `calibrate` takes `<level>@<nodes>` and `<level>~<temperature>`, and `maia-1500@1~0` is Maia 1500's own one-node play (the anchors above):

```sh
cd src-tauri
cargo run --profile perf -p grandie-dev-tools --bin calibrate -- --a maia-2200@32 --b maia-1900@1~0 --games 120
```

Weak levels keep a constant temperature: with decay, even very random settings play near-perfect chess once the temperature reaches zero. The Progress screen also tracks your actual results against each level.
