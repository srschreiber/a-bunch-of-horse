# Critic loop

`tools/critic.ps1` plays the game on autoplay at 4x speed (about 2 races a minute), then reports:
skill vs luck, grid position, combat, hazards, the rearing start, item use, and whether shortcuts pay off.
Screenshots (`-Shots`) cover the UX side.

```powershell
powershell -ExecutionPolicy Bypass -File tools\critic.ps1 -Minutes 9.5 -Scale 4 -Out C:\temp\critic
powershell -ExecutionPolicy Bypass -File tools\critic.ps1 -Log C:\temp\critic\log.txt   # re-read an old run
```

Target: skill should decide most races, but a weak rider with good luck can still win sometimes.
Every AI field now has five riders at driving skill 0.1 / 0.3 / 0.5 / 0.7 / 0.9.

## Rounds (2026-11-29, 15-18 races each)

| Round | Change | Best rider wins | Weakest wins | corr(skill, place) | Your falls / race |
|---|---|---|---|---|---|
| 1 | baseline: all AIs in a race identical | n/a | n/a | 0.01 (pure luck) | 0.31 |
| 2 | AI driving skill tiers | 53% | 7% | -0.53 | 1.20 |
| 3 | autoplay shops sensibly (speed first) | 53% | 0% | -0.25 | 0.80 |
| 4 | wider cornering skill gap, less motion blur | 47% | 6% | -0.47 | 1.18 |
| 5 | AI holds fire for the first 5 s | 29% | 0% | -0.21 | 0.88 |
| 6 | Old Highway +18% top speed, AI takes it when quick | 35% | 0% | -0.26 | 1.53 |
| 7 | AI crash assist cut (70% wall damage, can wipe out) | 50% | 6% | -0.35 | 1.06 |
| 8 | pack pressure, slipstream-seeking, racing line, gentler Goat Trail | 13% | 6% | -0.22 | 1.44 |
| 9 | slower base pace, boost soft cap, big hills, varying width, no fences | 27% | 20% | -0.04 | 1.80 |
| 10 | fixed: grass slowdown stuck on in shortcuts; soft shortcut edges | 0% | 13% | +0.13 | 1.20 |
| 11 | AI retuned for an open course (wide lines, slow to recover off the dirt) | 0% | 0% | -0.07 | 1.27 |
| 12 | less tailgating, milder corner cutting, Highway +60% | 39% | 0% | -0.48 | 1.11 |

18 races per round is noisy (one bucket = ~18 results); read trends across rounds, not single numbers.
Round 8 onward also times every rider over each shortcut's stretch, scaled to a common top speed, so
"does the shortcut pay" no longer depends on which horses chose it. It also logs seconds spent on the grass.

## Findings

**Fixed**
- **Pure luck (round 1).** Every rival in a race had identical driving, so who won was random. Now each field has
  a spread of riders: weaker ones wander off the line, brake early for corners, mistime jumps, waste the carrot in
  bends and fire items at nothing. Over rounds 4-7 the sharpest rider wins about 40-50%, and the weakest still wins
  now and then.
- **Walls only hurt you (round 6).** Rivals took 30% wall damage and could never wipe out, so every fence was a
  gamble for you alone: 15 of 15 wall wipeouts in round 6 were the player. Now they take 70% and can wipe out on a
  big enough hit. Falls per race now track skill (sloppiest AI 1.3, sharpest 0.6, you 1.1).
- **Start-line kick gauntlet (round 4).** You start at the back, and the pack mule-kicks whoever is behind it. AI
  riders now hold kicks and shots for the first 5 seconds.
- **Old Highway was dead content.** It's longer than the road it skips, had no speed bonus, and AIs needed 27+ top
  speed to take it (nobody has that since the 60% start). It now gives +18% top speed on the asphalt.
- **Autoplay only bought Carrot.** The test driver now shops like a player: cash into skill points, then mostly
  top speed, acceleration and handling.
- **Motion blur** at boost speed hid your own horse at the start. Shutter angle cut from 0.6 to 0.38.

**Working well**
- **Close racing for the human.** You win about 6-18% and average 3.6-4.3 place against a mixed field, which
  feels earned without being a walkover.
- **Comeback items** (Leprechaun, Stampede, Pigeon, Mule Curse) are used from about 5th place on average, and
  Haybale and Bear Trap from about 2nd. The item tables steer catch-up power to the back.
- **Points vs placing are separate.** The combat-points leader rarely wins the race (1-2 of 18), so "win on
  points from 2nd" is a real alternative strategy.
- **Rearing start.** AI riders land roughly 35% perfect, 25% good, 35% too early and 5% botched. It's a skill
  check with a real cost when you mistime it.

**Fixed in rounds 8-12**
- **Shortcuts now pay.** The Goat Trail's wiggles are gentler, so it's about 2 s quicker than the road it skips.
  The Old Highway is shorter and gives +60% top speed on the asphalt. Riders who take a shortcut now average
  3.2-3.3 place vs 3.9 on the main road (it was the other way round).
- **Pack spread.** AI riders well behind the leading AI get a small push (up to 3.5%), and sharper riders
  sometimes line up for a slipstream. The 1st-to-2nd gap is down from about 9 s to 5-6 s.
- **Middle tiers separate.** Average place now steps down cleanly with skill (4.8 / 3.6 / 3.2 / 2.8 / 2.3).
  Sharp riders cut bends to the inside and keep it on the dirt. Sloppy riders pick wide lines, wander onto the
  grass and are slow to come back.
- **Speed readout.** The tachometer is scaled to your own horse: white fills to your top speed, gold and red show
  boost headroom. Boosts stack with diminishing returns (they used to reach about 2.5x base speed).
- **Rearing start bugs.** The rear timer counted on the capped physics step while the countdown used the real
  clock, so slow frames made riders land late ("botched"). AI riders meant to skip the rear reared instantly
  instead (target +99 instead of -99), which caused most of the "too early" results.
- **No fences.** At the player's request, the course is open: grass costs about 40% top speed, and an invisible
  limit about 22 m out stops infield cutting. Wall wipeouts went from about 2-3 per race to 0.

**Still needs work**
- **Your horse starts at the back** (grid slot 4) and the autoplay driver averages 4.3 place with no wins in
  round 12. The AI's rearing start is good, landing perfect more than half the time. Worth checking by hand
  that a human can still fight through from the back.
- **The Old Highway is still about 1 s slower on the clock** than the road it skips. The sharp kinks at both
  ends cost the speed back. It pays off for fast horses, which are the ones meant to take it.
