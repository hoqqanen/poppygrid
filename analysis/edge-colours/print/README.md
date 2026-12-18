# Printable deck: 36 cards, 6 matching colours per edge type, 8 printed colours

- `deck36.csv`: the deck (edge colours top, right, bottom, left, as printed-colour ids 0–7). Chosen from 6000 candidates by `cargo run --release -- pickdeck 36 6 10 distinct 6000 2`.
  - Each kind of edge has 6 colours. Every colour appears 12 times on its kind of edge.
  - Every card shows 4 different colours, and no two cards are identical, even turned 180°.
- `make_pdf.py deck36.csv edge_deck_36cards.pdf`: makes 3 US Letter sheets of 12 cards each (1.95″ × 3.2″). No dependencies. The PDF isn't committed; regenerate it with this command.

Colours (from the Okabe–Ito palette, which stays readable with the common forms of colour blindness):
- Long edges (left/right): 0 orange, 1 purple, 2 sky blue, 3 green, 4 yellow, 5 pink.
- Short edges (top/bottom): 2 sky blue, 3 green, 4 yellow, 5 pink, 6 vermillion, 7 navy.

Long and short edges never touch, so a colour only has to be told apart from colours on the same kind of edge. Orange and vermillion are split across the two kinds, so they never have to be told apart. Purple (long edges) is a deep violet, well apart from pink. Navy (short edges) is much darker than sky blue. The two extra colours just make "4 different colours per card" cheap; they don't change which cards match. A mid blue isn't used because it printed too close to sky blue.

## Printing and cutting
Print at 100% (no "fit to page"). Stack the 3 sheets and cut together:
1. Make 4 horizontal cuts on the side crop marks. This gives 3 strips per sheet.
2. Stack the strips and make 5 vertical cuts on the top/bottom crop marks.

That's 9 cuts for the whole deck. Each card has a 0.035″ white band inside its edge, so a slightly-off cut doesn't show the neighbouring card's colour.

## Play
- Cards stay portrait. Turning a card 180° is allowed; 90° isn't. Top/bottom edges only ever meet top/bottom edges, which is why the same 6 colours can serve both axes.
- Simulated with a table of k cards plus a target. Each turn, collect the target plus 3 table cards that form a matching 2×2; refill 3 and flip a new target. Chance that a game hits a target with no 2×2:

| table | bad games | turns per game |
|---|---|---|
| 8 | 9.2% | 6.6 |
| 9 | 2.0% | 6.9 |
| **10** | **0.33%** | 7.0 |
| 11 | 0.06% | 7.0 |

Requiring 4 different colours per card costs some matches, because many 2×2s need a card corner with the same matching colour on both of its edges. Best decks at a table of 10, by printed colours: 6 → 0.7%, 7 → 0.48%, 8 → 0.33%, fully separate palettes (12) → 0.12%.
