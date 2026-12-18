# Edge-colour decks: when does every small hand contain a 2×2?

An aside from the main project, treated as pure combinatorics. Each card edge is reduced to a colour (a barcode class). Two edges match when their colours match. Question: for a deck of 30–60 cards, what colour structures guarantee that **every** hand of fewer than 12 cards contains a 2×2 whose four internal seams all match? And what happens when there are many rare colours?

Code: `src/` (Rust, `cargo run --release -- <uniform|heavy|opt|rule> ...`). Raw tables: `results/`.

## Model

- A card has edges T, R, B, L. A 2×2 uses 4 distinct cards and has 4 internal seams: A.R=B.L, C.R=D.L, A.B=C.T, B.B=D.T.
- **Rotation.** `rot=2` (default): cards can be turned 180°, as rectangular cards can. `rot=1`: no rotation. `rot=4`: square cards.
- **Palindromic vs chiral.** In the default model colour c matches c. In the "chiral" variant each edge is a barcode read clockwise, so a match needs the barcode to meet its own reversal: type c matches only c̄. Real ink strokes are chiral unless they're drawn symmetric.
- With `rot ≤ 2`, left/right edges only ever meet left/right edges, and top/bottom only meet top/bottom. So there are really **two independent palettes, one horizontal and one vertical**. A colour shared between the two axes does nothing. With `rot=4` there is one palette.
- **Guarantee number G** = (largest 2×2-free set of cards) + 1. Any hand of G cards contains a 2×2, and there is a hand of G−1 cards that doesn't. Since the deck is shuffled, G is the worst case over all deals. It's computed by branch and bound, which is exact unless marked `?` in the tables (then it's the best of a heavy local search plus a timed exact run). **k50 / k90** = hand size at which a random deal contains a 2×2 with 50% / 90% probability (20k simulated deals).

A useful way to see it: a card in a 2×2 uses exactly one **corner**, meaning two adjacent edges (top-left cell uses R+B, top-right uses L+B, and so on). With 180° rotation, corners {RB, LT} can fill the TL/BR cells and {LB, RT} can fill TR/BL. In the plane of (horizontal colour × vertical colour), a 2×2 is a rectangle whose four corner points come from four different cards, with alternating corner types. A rare colour on an edge kills both corners that use that edge.

## 1. Balanced palettes (every colour equally common)

`rot=2`, palindromic. C = colours **per axis**. G is the worst over 6 random decks.

| C per axis | N=30: G | k50 / k90 | N=45: G | N=60: G | E[#2×2 sets in 8 cards] |
|---|---|---|---|---|---|
| 2 | 8 | 4 / 5 | 8 | 8 | ~65 |
| 3 | 8 | 4 / 5 | 9 | 9 | ~45 |
| 4 | 10 | 5 / 6 | 11 | 10 | ~25 |
| **5** | **10** | 5 / 7 | **11** | **12** | ~13 |
| 6 | 12 | 6 / 7 | 13 | 14 | ~6.5 |
| 8 | 15 | 7 / 9 | 17 | 17? | ~2 |
| 10 | 18 | 9 / 11 | 20 | 21? | ~0.8 |
| 12 | 21 | 10 / 13 | 23 | 25? | ~0.4 |

Takeaways:
- **G ≈ 2C + 1** and barely depends on deck size. The number of 2×2s grows like N⁴, but the worst case is set by the palette. Deck size is close to free.
- **A guarantee under 12 needs about ≤ 5 colours per axis** (≤ 4 at N=60) with random placement. Optimized placement buys about one more colour (C=6 at N=45: G 12 → 11, see §3).
- The gap between typical and worst case is large. At C = 8, a random 7-card hand has a 2×2 half the time, yet G = 15–17. A guarantee is a much stronger demand than "usually".
- At C ≤ 5, an 8-card hand holds 13–65 distinct 2×2s on average. A hand that is **guaranteed** to have one usually has many.

### Rules variants (N=45)

| variant | colours for G ≤ 11 | G at C=5 per axis | notes |
|---|---|---|---|
| rot=2, palindromic | 5 per axis (10 total) | 11 | baseline |
| rot=4 (square), one shared palette | ~8 total (~6 at N=60) | 10 shared → 13 | per total colour, similar to rot=2 |
| rot=2, **chiral** | none (C=2 already gives 17) | 22 | the matching probability halves; behaves like double the colours |
| rot=1 (no rotation) | none (C=2 gives 24) | 30 | an adversary keeps cards whose (L,R) can't chain, e.g. all "A→B" |

Rotation is essential. Flipping a card turns an L→R "A→B" card into "B→A", so it can chain with its twins. Without rotation, a large set of identical-direction cards never forms a row. **Chirality matters just as much.** If the physical barcodes aren't palindromes, each colour effectively becomes a +/− pair that only matches its opposite, which roughly doubles G.

## 2. Heavy-tailed palettes with random placement

Per axis: K common colours share the "common" edges, and the remaining fraction ρ of edge slots get rare colours that each appear f times. N=45, rot=2 (`results/heavy_random_N45.txt`).

| K | f | ρ | colours per axis | G | k50 / k90 |
|---|---|---|---|---|---|
| 2 | – | 0 | 2 | 8 | 4 / 4 |
| 2 | 2 | 0.25 | 13 | 16 | 5 / 6 |
| 2 | 2 | 0.50 | 25 | 28 | 8 / 12 |
| 2 | 3 | 0.25 | 10 | 14 | 5 / 6 |
| 2 | 5 | 0.25 | 7 | 12 | 5 / 6 |
| 3 | 2 | 0.25 | 14 | 17 | 6 / 8 |
| 4 | 2 | 0.25 | 15 | 21 | 7 / 9 |
| 6 | 2 | 0.25 | 17 | 23 | 9 / 12 |

With random placement, rare colours are expensive:
- A colour that appears only twice is almost a dead edge. It enables one specific seam, and only if both cards are dealt.
- Placed at random, rare edges pile up: some cards get 2–3 of them, including on opposite sides. That leaves them with no usable corner, and those cards go straight into the adversary's 2×2-free set.
- The typical deal hardly suffers (k50 stays 5–6 at ρ = 0.25), but the guarantee jumps from 8 to 16.

## 3. Placing the rare colours deliberately (designing the print run)

Same colour counts, but the designer chooses **which edges** get which colours. Simulated annealing over edge swaps minimizes G (`results/opt_*.txt`, N=45).

| profile (per axis) | random G | designed G | designed k50 / k90 |
|---|---|---|---|
| uniform C=5 | 10 | 10 | 5 / 6 |
| uniform C=6 | 12 | **11** | 6 / 7 |
| uniform C=10 | 19 | 18 | 8 / 11 |
| **K=2 common + 11 pair-colours (ρ=0.25)** | 15 | **9** | 5 / 5 |
| K=2 common + 7 triple-colours (ρ=0.25) | 14 | **10** | 5 / 6 |
| K=3 + 11 pair-colours (ρ=0.25) | 16 | 15 | 5 / 7 |
| K=2 + 23 pair-colours (ρ=0.5) | 25 | 24 | 7 / 10 |
| K=2 + 34 pair-colours (ρ=0.75) | 42 | 34 | 15 / 21 |

The structure the optimizer converges to:
- **About one rare edge per card.** In the K=2, ρ=0.25 design, 30 cards have exactly 1 rare edge, 8 have none and 7 have 2. **No card has rare edges on opposite sides.**
- One rare edge leaves a card with two common corners, **one of each type**, so it can still fill any cell of a 2×2. Two adjacent rare edges leave one corner. Two opposite rare edges leave none.
- So ρ ≈ 0.25 per axis (one rare edge per card across both axes) is the natural budget. Beyond that, G climbs quickly whatever you do.

### The placement rule alone, without an optimizer (`results/heavy_rule_vs_random.txt`)

Rule: deal rare edges out so that no card gets a second until every card has one, and make a second one go on the other axis (so it's adjacent). Mean G over 4 decks:

| N | K | f | ρ | rare colours (both axes) | random G | rule G |
|---|---|---|---|---|---|---|
| 30 | 2 | 2 | 0.25 | 16 | 11.0 | **9.0** |
| 30 | 2 | 3 | 0.25 | 10 | 10.2 | **8.5** |
| 45 | 2 | 2 | 0.125 | 12 | 9.8 | **8.5** |
| 45 | 2 | 3 | 0.25 | 16 | 13.5 | **10.8** |
| 60 | 2 | 2 | 0.125 | 16 | 12.0 | **10.0** |
| 60 | 2 | 3 | 0.25 | 20 | 14.2 | **12.2** |
| 60 | 2 | 2 | 0.25 | 30 | 17.8 | 12.5 |
| 45 | 3 | 3 | 0.25 | 16 | 15.8 | 14.5 |

The rule gets most of the optimizer's gain at N=30, and part of it at larger N. What remains (optimizer 9 vs rule 11 at N=45) comes from also spreading the **common** colours, so that no large group of cards shares a colour combination that can't close a rectangle.

## Answers

1. **Fewer than 12 cards, always containing a 2×2, is achievable at every size from 30 to 60.** The budget is about **4–5 matching classes per axis** (8–10 in all), or about 6–8 shared classes for square cards. Deck size hardly matters.
2. **Many rare colours plus a few common ones works, with a budget.** Per axis: 2 very common colours (each on ~35–40% of that axis's edges) plus a long tail of colours appearing 2–3 times. That gives G = 9–10 at N=30–45, **as long as each card carries at most one rare edge (two only if adjacent)**. That's roughly 10–22 rare colours in all. With 3+ common colours, or rare edges on more than ~25% of slots, the guarantee goes past 12 (though the typical deal still often has a 2×2 by 6–8 cards).
3. **The rare colours aren't what deliver the guarantee.** Two common classes per axis do that. The rare colours are "special" seams: they let a particular pair of cards connect and add variety, but a pair-colour joins one specific pair of cards, so it rarely decides whether a hand has a 2×2.
4. **For real barcodes:** make each edge's mark **palindromic** (symmetric along the edge), or treat a barcode and its reversal as one class. Otherwise every class splits into a +/− pair, the effective palette doubles, and the guarantee roughly doubles too.
5. **Rotation must be allowed** (at least 180°). Without it, even 2 colours per axis give G ≥ 17.

## Caveats

- Matching is exact equality of classes. Fuzzy barcode matching (near-misses that count) acts like fewer classes and helps.
- G is exact except where marked `?` in `results/`. There the true value could be higher, if search missed a larger 2×2-free set, but not lower.
- For random and optimized decks, results come from 4–6 decks or one annealing run per setting, so individual G values vary by ±1–2.

## How many 2×2s are in a hand? (`results/draws_good_decks.txt`, `cargo run --release -- draws`)

Distinct 4-card sets that form a 2×2 in a random hand, for single decks with G = 9–11 (20k deals per hand size). A set that can be laid out several ways counts once.

| deck | G | mean at 6 / 7 / 8 cards | mean at G cards | most common range at G |
|---|---|---|---|---|
| uniform N=30, 4/axis | 9 | 4.9 / 11.4 / 22.8 | 41 | 30–49 (59%) |
| uniform N=30, 5/axis | 10 | 2.8 / 6.6 / 13.2 | 40 | 30–49 (67%) |
| uniform N=45, 4/axis | 10 | 5.7 / 13.3 / 26.6 | 80 | 50–99 (82%) |
| uniform N=60, 4/axis | 10 | 5.3 / 12.5 / 25.0 | 75 | 50–99 (78%) |
| designed N=45, 2 common + 22 rare | 9 | 7.2 / 16.8 / 33.5 | 60 | 50–99 (67%) |

The distributions are narrow and right-skewed. Once a hand is big enough to be guaranteed a 2×2, it almost always holds dozens. A hand with exactly one 2×2 is rare from 7 cards on (≤ 2%). Heavy-tailed decks have a thin extra tail of near-empty hands (about 0.5% with exactly 1 at 7 cards), made of the cards that carry rare edges.

## Variant: a face-up special card that must be used

Rules: one card is turned face up as the special. The table holds k other cards. A valid 2×2 is the special plus 3 table cards. For each possible special s, the **guaranteed table size** is 1 + the largest table with no 2×2 through s. That's an independent set in the "link" of s (the triples that complete s), computed exactly. The deck's guarantee is the worst special. Code: `src/special.rs` (`special`, `special2`, `special3`). Results: `results/special_card*.txt`.

### Guaranteed table size (worst special)

| N | C/axis | plain G | special, random deck: median / worst | special, no-repeat deck: median / worst | no-repeat plain G |
|---|---|---|---|---|---|
| 30 | 3 | 7 | 8 / 14 | 9 / **10** | 6 |
| 30 | 4 | 9 | 12 / 19 | 10 / 13 | 8 |
| 30 | 5 | 10 | 13 / 21 | 11 / **12** | 9 |
| 45 | 3 | 8 | 12 / 22 | 13 / 17 | 6 |
| 45 | 4 | 10 | 15 / 27 | 14 / 17 | 8 |
| 45 | 5 | 12 | 19 / 33 | 16 / 18 | 10 |
| 60 | 3 | 10 | 27 / 29 | 17 / 21 | 6 |
| 60 | 4 | 10 | 18 / 37 | 18 / 23 | 9 |
| 60 | 5 | 11 | 24 / 40 | 20 / 21 | 10 |

- **The special card's guarantee grows with deck size**, to roughly N/3 for good decks. Without a special it stays flat at about 2C+1. The special fixes one card, and the adversary can build a table from a constant fraction of the deck that doesn't fit it. Under 12 is only reachable at N ≈ 30.
- **Specials with the same colour on opposite edges (L=R or T=B) are the bad ones.** They offer one colour on that axis instead of two. In random decks they make up the whole upper tail: e.g. N=45 C=5 gives 17–20 for specials without a repeat and 29–33 with one. Rearranging the same colour counts so no card has a repeat ("no-repeat") roughly halves the worst case. It also lowers the plain G by 1–2.
- Exception: with only C=2 per axis, no-repeat forces all cards into 2 types (up to rotation), and a parity constraint blocks many tables (worst 21–35). Use C ≥ 3.

### Number of 2×2s using the special (no-repeat decks, `results/special_card_norepeat.txt`)

Mean count and P(at least one), with a random special and a random table:

| N, C/axis | k=4 | k=5 | k=6 | k=8 | k=10 |
|---|---|---|---|---|---|
| 30, 3 | 3.2 (99%) | 7.9 (100%) | 15.8 | 44 | 95 |
| 30, 5 | 0.8 (57%) | 2.0 (86%) | 4.0 (97%) | 11.2 (100%) | 24 |
| 45, 4 | 1.7 (87%) | 4.2 (99%) | 8.5 (100%) | 23.7 | 51 |
| 45, 5 | 0.8 (59%) | 2.1 (88%) | 4.1 (98%) | 11.5 (100%) | 25 |
| 60, 5 | 0.9 (60%) | 2.1 (88%) | 4.2 (98%) | 11.9 (100%) | 25 |

The typical counts hardly depend on N, only on C and k. With 5 colours per axis and a 5–6 card table, the special usually has 1–6 completions, which is a good range for a search puzzle. The guarantee, by contrast, sits far out in the tail (16–21 cards at N=45–60).

## Playing a whole game: chance of ever hitting a bad deal

Rules simulated (`src/game.rs`, `game`, `game2`, `game3`): deal k table cards and flip a target. Each turn the players collect the target plus 3 table cards that form a 2×2 with it, choosing at random when several exist. Then refill 3 cards and flip a new target. The game ends cleanly when the deck can't supply 3 refills plus a target. A **bad deal** is a target with no 2×2 on the table. Each row uses 6 printed decks × 20k shuffled games, balanced colours, and no card with a repeated colour on opposite edges (no-repeat).

### % of games with a bad deal (median deck / worst deck), `results/game_stall.txt`

| N | C | k=5 | k=6 | k=7 | k=8 | k=9 |
|---|---|---|---|---|---|---|
| 24 | 4 | 5.2 / 8.9 | **0.5 / 1.2** | 0.1 / 0.2 | 0 | 0 |
| 32 | 3 | **0.9 / 1.1** | 0.1 / 0.1 | 0 | 0 | 0 |
| 32 | 4 | 8.6 / 14.7 | **0.9 / 1.9** | 0.1 / 0.2 | 0 | 0 |
| 32 | 5 | 68 / 73 | 22 / 27 | 4.2 / 6.5 | **0.6 / 1.1** | 0.1 / 0.2 |
| 40 | 5 | 69 / 76 | 18 / 24 | 2.8 / 4.7 | **0.4 / 0.6** | 0.0 / 0.1 |
| 45 | 5 | 79 / 81 | 28 / 31 | 5.9 / 7.5 | **1.1 / 1.4** | 0.2 / 0.2 |
| 32 | 4, random deck | 49 / 56 | 20 / 27 | 8.9 / 12 | 3.6 / 5.2 | 1.7 / 2.6 |

No-repeat matters here too. Without it, bad games are 20–90× more common at the same table sizes.

### Safety vs difficulty (`results/game_difficulty.txt`, N=32 and 40)

| C/axis | table size for ≤1% bad games | options per turn | share of table triples that work |
|---|---|---|---|
| 3 | 5 | 8 | 79% |
| 4 | 6 | 8.5 | 42% |
| 5 | 8 | 11 | 20% |
| 6 | 10 | 12 | 10% |
| 7 | 12 | 12 | 5.5% |
| 8 | 14 | 11–12 | 3.2% |

- **Safety depends on the average number of options per turn.** About 11–12 options on average keeps the per-turn risk near 0.1%, which is ≤1% over a game of 6–9 turns, whatever the palette.
- **Difficulty depends on the palette.** The share of table triples that work is set by colours per axis and doesn't change with table size. More colours plus a bigger table gives the same safety with a harder search.
- **The risk per turn is flat over the game** (`results/game_options.txt`). Collecting sets doesn't leave an accumulating pile of awkward cards, so the chance of a bad game is about turns × per-turn risk, and shorter decks are proportionally safer.
- Bigger tables use up the deck faster: N=32 gives 7 turns at k=6 but only 5 at k=12.
