# poppygrid

Extract ink masks from photos of painted cards, then search for chains and grids whose edges line up.

```
cargo build --release
./target/release/poppygrid extract     # raw/*.HEIC -> data/cards/*.png (masks), data/cards.json
./target/release/poppygrid match       # -> data/matches.json
./target/release/poppygrid serve       # viewer at http://127.0.0.1:8080/
```
`./target/release/poppygrid help` lists tuning flags.

## Extract
- HEIC is decoded with macOS `sips` (cached as PNG in `data/cache/`).
- Cards are found at 1/4 scale. Paper is separated from felt with a local threshold (midway between nearby felt and paper levels, so shadows are handled). Closing is progressive (small radius first, so neighbouring cards don't merge), then holes are filled. Anything touching the photo edge, or with the wrong aspect or size, is rejected.
- Each card edge is refined at full resolution with a robust line fit to the paper→felt transition. The card is then perspective-rectified to 512×832 (a median aspect of 0.615 is measured from all cards).
- Ink = darker than about 0.5× the local paper level. The paper level is estimated per 32 px block, with blocks inside big ink blobs filled in from neighbours. Specks are removed, and gloss highlights inside thick ink are filled.
- Cards seen in several photos are de-duplicated: compare 24×39 thumbnails at 0° and 180°; there is a clear gap between same-card and different-card distances. The largest sighting is kept.
- `data/debug/*.jpg` show detections (green = used, red = rejected).

## Grid layout
The photos overlap, so cards seen in more than one photo tie the photos together. Each photo gets a similarity transform into a shared frame. Photos are placed greedily and then refined against the averaged card corners, with outlier sightings dropped.

The frame is deskewed and turned to the photos' EXIF display orientation, so the grid reads the way the photos look. Masks are stored upright in that orientation.

Grid positions come from walking the neighbour graph: a step right is column + 1, a step down is row + 1, in local pitches. That way a grid whose rows or columns slowly slant still resolves.

Positions are `x,y` = column,row from 1 (6 rows × 12 columns here). Cards are numbered in reading order. Outlines of cards that were cut off in every photo name the empty cells: (11,3) and (11,4), so 70 extracted + 2 = 72.

In the viewer, composition cells are lettered A, B, C… in reading order. Each result's mini-map shows the same letters at the cards' floor positions.

## Match
- Each side of a region is a 256-bin bitset (ink within 4 px of the edge), in both reading directions. A rotated piece only re-indexes these, so rotation is free.
- Seam cost = loose ink bins − α · strokes crossing. A seam needs at least `--min-cross` crossing strokes, so empty–empty seams never match.
- Square crops are W×W windows that keep rows [H/3, 2H/3], every `--crop-step` px, in 4 rotations. Full cards use 0°/180°.
- Index: per piece, the K best right- and below-neighbours (parallel popcount scan, at most 3 per neighbour card).
- Search: beam search filling cells in raster order. Grids check the second (upper) seam exactly. Results are de-duplicated by card layout up to symmetry.

## Aside: edge-colour decks
`analysis/edge-colours/` models each edge as a colour and asks which colour structures make every small hand contain a matching 2×2. See its `REPORT.md`.
