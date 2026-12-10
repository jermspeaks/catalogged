# Discovery

Ideas and reference material. Every idea here has been triaged (2026-11-23): finished ones are in [completed.md](completed.md) and open ones are in [plan.md](plan.md). Add new ideas as a checklist below, and they get triaged the same way.

## New ideas

Open ideas are the unchecked items below. (Triaged 2026-11-23: "identify" and the default sort by date logged are done; dropping "consumed", the date logged and emoji ratings are done; searching Identify by provider id is done; "add tv shows by season" moved to plan.md P4.)

- [x] Steam library import for consumed games
- [x] Jellyfin import watchlist
- [ ] Other streaming services import (Netflix? Hulu? etc.)
- [ ] Saving the publisher and finding the source website. Many times the publisher book website has a good cover image.

Suggested 2026-12-09, after the Letterboxd diary / Jellyfin update and the rate queue:

- [ ] One-command Letterboxd + Jellyfin sync: a script that diffs a Letterboxd `diary.csv` and the Jellyfin history against `/index.json` and writes the import sheet of new entries plus the ratings to apply (Letterboxd stars x 2, only where the catalogue has none). Flag title variants (the catalogue's title differs from Letterboxd's, e.g. "Silence of the Lambs") and year mismatches (Bottle Rocket 1993 short vs the 1996 film) instead of guessing. The 2026-12-09 run was done by hand.
- [ ] Year-in-review page (e.g. `/2026`): counts per kind, top-rated titles, rating spread, month by month. One cached query, like the other public pages.
- [ ] Flag entries Jellyfin says were played but the catalogue still has as `wanted` (six since May 2026: After the Storm, Barbara, Baal, La Dolce Vita, Operation Petticoat, Panic). A report, or a "mark consumed" action on the rate page.
- [ ] Fix "El Camino: A Breaking Bad Letterboxd" (`movie/el-camino-a-breaking-bad-letterboxd`): a trailing `Letterboxd` mark from the log import got into the title. The only such title found.
- [ ] Admin filter for entries with no date logged (95) or no year (19), like `?missing=id|cover`.
- [ ] Detail pages: show a review that is only `Letterboxd: https://boxd.it/…` as a "View on Letterboxd" link instead of review text.
