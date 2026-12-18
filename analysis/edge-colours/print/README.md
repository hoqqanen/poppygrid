# Printable deck: 36 cards, 6 colours

- `deck36_c6.csv`: the deck (edges top, right, bottom, left; colours 0–5). Chosen from 400 candidate decks by `cargo run --release -- pickdeck 36 6 10`.
  - Every colour appears 12 times on left/right edges and 12 times on top/bottom edges.
  - No card has the same colour on opposite edges, and no two cards are identical (even turned 180°).
- `make_pdf.py deck36_c6.csv edge_deck_36cards_6colours.pdf`: makes 3 US Letter sheets of 12 cards each (1.95″ × 3.2″). No dependencies. The PDF isn't committed; regenerate it with this command.

Colours (Okabe–Ito palette, readable with the common forms of colour blindness): 0 orange, 1 sky blue, 2 green, 3 yellow, 4 blue, 5 pink.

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
| 8 | 6.0% | 6.8 |
| 9 | 1.1% | 7.0 |
| **10** | **0.15%** | 7.0 |
| 11 | 0.02% | 7.0 |
