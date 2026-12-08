# Community goals in the journal

Checked 2026-12-08 for the Community goals page. What the game writes about community goals, what it leaves out, and
whether a commander's reward band can be estimated ahead of time.

## What the game writes

From `journal.md` §"Missions / community goals" (the fields), Inara's mapping in `nexus-uplink/src/inara.rs` and the
journal manual:

| Event | Fields | When |
|---|---|---|
| `CommunityGoal` | `CurrentGoals[]`: `CGID`, `Title`, `SystemName`, `MarketName`, `Expiry` (ISO-8601), `IsComplete`, `CurrentTotal`, `PlayerContribution`, `NumContributors`, `TopTier{Name, Bonus}`, `TopRankSize?`, `PlayerInTopRank?`, `TierReached?` ("Tier 3"), `PlayerPercentileBand` (10, 25, 50, 75, 100), `Bonus?` (the reward at the commander's band and the tier reached) | The manual: periodically, to update the commander's progress. Commonly said to come after login and when a goal's board is opened (not checked). **Not observed on this PC** (see below). |
| `CommunityGoalJoin` | `CGID`, `Name`, `System` | When the commander signs up at the goal's board. |
| `CommunityGoalDiscard` | `CGID`, `Name`, `System` | When the commander leaves a goal. |
| `CommunityGoalReward` | `CGID`, `Name`, `System`, `Reward` | When the commander collects the reward. |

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
`CommunityGoalReward` line. A search of every `Journal.*.log` on the PC's drives found only made-up test journals from
earlier sessions, none with a community-goal line. A web search for a published real `CommunityGoal` line found
none either. So:

* **When the game writes `CommunityGoal` is unverified here.** The page treats every line as a reading with its own
  time and never asks the commander to open the board; it says how old the last reading is.
* **Whether an ended goal stays in `CurrentGoals` until collected is unverified.** The page keeps an ended goal as
  "reward waiting" until a `CommunityGoalReward` with its `CGID` appears, whatever later readings list.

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
* `PlayerPercentileBand` is the top percentage (25 means Top 25 %); `PlayerInTopRank` with `TopRankSize` is the
  separate "top N commanders" reward.
* `Bonus` is the reward if the goal ended now; it grows with the tier and the band, and the final payout is fixed only
  when the goal ends.
* What a trade goal asks for is guessed from the goal station's market: a commodity it buys at well over the galactic
  average is a likely goal commodity; the first `MarketSell` there followed by a higher `PlayerContribution` settles it.
