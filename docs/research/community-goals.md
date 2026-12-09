# Community goals in the journal

Checked 2026-12-08 for the Community goals page. What the game writes about community goals, what it leaves out, and
whether a commander's reward band can be estimated ahead of time.

## What the game writes

From the community's JSON schemas of the journal (`jixxed/ed-journal-schemas`, `schemas/CommunityGoal*/`, read
2026-12-08; their "When written" text is the journal manual's), `journal.md` §"Missions / community goals" and Inara's
mapping in `nexus-uplink/src/inara.rs`. The schemas give each field's type and example values, not a whole line, so the
test fixtures in `nexus-model` are assembled from those fields and examples.

| Event | Fields | When written (schema) |
|---|---|---|
| `CommunityGoal` | `CurrentGoals[]`, each: `CGID` int, `Title`, `SystemName`, `MarketName`, `Expiry` (date-time), `IsComplete` ("whether the CG has ended"), `CurrentTotal` int, `PlayerContribution` int, `NumContributors` int ("commanders signed up"), `TopTier{Name ("Tier 8"), Bonus (string, "" in every example)}`, `PlayerPercentileBand` int ("topX → 0, no contribution → 100"; examples 100, 75, 50, 25, 0), optional `TopRankSize` int, `PlayerInTopRank` bool, `TierReached` ("Tier 3", present once the first tier is reached), `Bonus` int ("the bonus for the given PlayerPercentileBand and TierReached", present once the first tier is reached) | "when the game retrieves info on community goals from the server, and the data has changed since last time"; it holds every goal the commander is subscribed to. So a reading comes only when something changed, at moments the game chooses. **Not observed on this PC** (see below). |
| `CommunityGoalJoin` | `CGID`, `Name`, `System` | "when signing up to a community goal" |
| `CommunityGoalDiscard` | `CGID`, `Name`, `System` | "when opting out of a community goal" |
| `CommunityGoalReward` | `CGID`, `Name`, `System`, `Reward` int | "when receiving a reward for a community goal" |

`PlayerPercentileBand` 0 means the commander is in the goal's fixed-size top rank (`TopRankSize`, e.g. top 10), and
100 means no contribution yet (or the last band). The schemas don't say whether other values occur; the page shows
"Top N %" for any value from 1 to 99, "Top N commanders" for 0, and nothing for 100 without a contribution.

What the journal **does not** carry:

* What a goal asks for (a commodity, bounties, combat bonds, exploration data) or its unit. `Title` is free text.
* The thresholds of the reward bands or of the tiers, the reward of any band but the commander's own.
* Goals the commander has not joined: `CurrentGoals` lists only joined ones.
* How long an ended goal's reward waits. A goal that ended without a `CommunityGoalReward` line is, as far as the
  journal knows, uncollected.
* Which of the commander's bounty vouchers a combat goal counts (the issuing faction is in `Bounty` and
  `RedeemVoucher`, the goal's faction is not in the journal).

Hand-ins are visible on their own: `MarketSell` at the goal's `MarketName` (trade goals), `RedeemVoucher` while docked
there (combat goals), `MultiSellExplorationData` / `SellExplorationData` (exploration goals). The difference between two
readings of `PlayerContribution` tells what the goal counted.

## The real journals on this PC

The default journal folder (`%USERPROFILE%\Saved Games\Frontier Developments\Elite Dangerous`) holds three journals
(26 Oct, 3 Nov and 4 Nov 2026). None has a `CommunityGoal`, `CommunityGoalJoin`, `CommunityGoalDiscard` or
`CommunityGoalReward` line. All 92 `Journal.*.log` files on the PC's drives (C, D, F; the rest are made-up test
journals from earlier sessions) were searched: none has a community-goal line. The schemas above carry no whole sample
line, and a web search found none published. So:

* **When the game writes `CommunityGoal` in practice is unverified here** beyond the schema's sentence. The page
  treats every line as a reading with its own time and never asks the commander to open the board; it says how old
  the last reading is.
* **Whether an ended goal stays in `CurrentGoals` until collected is unverified.** The page keeps an ended goal as
  "no reward line" until a `CommunityGoalReward` with its `CGID` appears, the commander presses I have it (the game
  pays some rewards by itself with no line), or a reading taken after its end no longer lists it (then it counts as
  paid or lapsed; a later reading that lists it again takes that back). A reading with no goals marks nothing.

## Draft A's estimate: can the page say "this many more and you hold Top 25 %"?

**Method (as planned).** For each past goal in the commander's journals, take each pair of successive
`CommunityGoal` readings where `PlayerPercentileBand` changed; the band's threshold lies between the two
`PlayerContribution` values. Divide that by the goal's average contribution at that time
(`CurrentTotal / NumContributors`) to get the multiple of the average at which the band began. Compare the multiple
for the same band across goals; if it is stable (say, within ±25 % across at least five goals of the same kind),
a sentence of the form "about N more trips (between a and b), from your last X goals" can be shown.

**Numbers.** None: there is no past goal to measure. 0 goals, 0 readings, 0 band changes.

**Verdict: dropped.** With no reading at all the multiples cannot be measured, let alone shown to be stable, and the
band thresholds also depend on how contributions are spread in each goal (a few carriers moving huge amounts shift the
average without moving the median), which a single ratio does not capture. The page does not say "N more trips, then
you can stop". It shows only what is measured:

* the band from the last reading, with that reading's time and age;
* how many times the goal's average (`CurrentTotal / NumContributors` at that reading) the commander's contribution is;
* what has been handed in since that reading, counted from the commander's own sales.

Should journals with goals turn up later (the commander's own over a few weeks, or several commanders' shared
journals), the method above can be run on them; the model keeps every reading per goal (`CgReading`), so the numbers
the estimate needs are already collected.

## Notes for the page

* `TierReached` is text ("Tier 3"); the number is its last word. `TopTier.Name` gives the number of tiers the same way.
* `PlayerPercentileBand` is the top percentage (25 means Top 25 %); 0 with `PlayerInTopRank` and `TopRankSize` is the
  separate "top N commanders" reward.
* `Bonus` is the reward at the band and tier of that reading: what the commander would get if the goal ended then.
  The final payout is fixed only when the goal ends (`CommunityGoalReward.Reward` says what it was).
* What a trade goal asks for is guessed from the goal station's market: a commodity it buys at well over the galactic
  average is a likely goal commodity; the first `MarketSell` there followed by a higher `PlayerContribution` settles it.
