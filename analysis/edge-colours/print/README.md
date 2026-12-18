# Printable deck: 36 cards, 6 colours

- `deck36_c6.csv`: the deck (edges top, right, bottom, left; colours 0–5). Chosen from 6000 candidate decks by `cargo run --release -- pickdeck 36 6 10 distinct 6000`.
  - Every colour appears 12 times on left/right edges and 12 times on top/bottom edges.
  - Every card shows 4 different colours: no colour sits next to or opposite itself. No two cards are identical, even turned 180°.
- `make_pdf.py deck36_c6.csv edge_deck_36cards_6colours.pdf`: makes 3 US Letter sheets of 12 cards each (1.95″ × 3.2″). No dependencies. The PDF isn't committed; regenerate it with this command.

Colours (Okabe–Ito palette, readable with the common forms of colour blindness): 0 orange, 1 sky blue, 2 green, 3 yellow, 4 black, 5 pink. Black replaced the palette's dark blue, which printed too close to sky blue.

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
| 8 | 13% | 6.5 |
| 9 | 3.5% | 6.9 |
| **10** | **0.7%** | 7.0 |
| 11 | 0.13% | 7.0 |

The 4-different-colours rule costs some matches: many 2×2s need a card corner with the same colour on both of its edges. With opposite edges merely required to differ, the best deck had 0.15% bad games at table 10.
