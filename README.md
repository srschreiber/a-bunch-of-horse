# HORSE

A racing game about horse.
Rust + Bevy 0.20.1, native Windows build.

## Run

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
cargo run            # from this folder (src/horse)
cargo run --release  # smoother, slower first build
```

Assets: the game reads `assets/` from next to the exe if it's there, otherwise from this folder. When shipping, copy `assets/` next to `horse.exe`.

Build output goes to `C:/Users/sam r/.cargo/targets/horse` (see `.cargo/config.toml`, which avoids the 260-char path limit).

## Controls

| Key | Action |
|---|---|
| W / S | gallop / brake (reverse) |
| A / D | steer |
| (jumping) | your horse jumps hurdles and cows by itself if it's going fast enough (60% of its top speed). Too slow and it crashes into them |
| V | spur: speed kick. You bank 3 spur charges (the rowel icons) that refill one at a time; kick them back to back for a bigger chain boost. No harm to the horse. |
| W during the countdown | **launch**: hold it and a bar fills while your horse rears up; let go and it drops. Be in the green when the race starts and the horse slams down and leaves at 80% of its top speed. Too high and you're still on two legs while everyone goes |
| SHIFT (hold) | carrot on a stick: your cowboy dangles a carrot off a fishing pole and the horse chases it. A big jet-style boost that burns the CARROT bar |
| CTRL or right mouse (hold) | drift: hold through a turn, release for a boost. Three tiers like a kart racer: dirt (0.4 s), rock (1 s) and lava (1.7 s), each a bigger boost |
| Mouse | look around: the cursor is captured in a race, the camera swings round your horse and your gun aims where you look. Let go and it drifts back behind you. ESC frees the cursor, a click grabs it again |
| F or left mouse | fire your weapon: the flintlock pistol by default (35 damage, ~6.5 s reload), or whatever you equipped at the outfitter. **Lock-on:** hold your sights on a rival and the circle closes (about 0.85 s for the pistol, quicker for the scattergun); fire when it's red and the shot goes to them. Fire early and it goes straight down the sights |
| E | use item (see the item list below) |
| (looking) | your horse turns its head to wherever you're looking, online too |
| T | shout your own catchphrase (set on the cowboy screen); a random taunt if you haven't set one. AI riders nearby shout theirs back (and whenever they use an item) |
| Y | random redneck taunt (voiced) |
| M | mute / unmute all sound |
| F11 | toggle fullscreen / windowed (starts borderless fullscreen at native res) |
| Q | transform into whatever you picked (free, on the title screen or in the shop): Cape Buffalo, Rhino, T-Rex, Moose or Steam Train. They all do the same thing, you get much bigger, a bit faster, and throw anyone you touch off the road; the difference is the look and the noise |
| G | dance on your horse: hands on head, hips going round. Finish one (4 s) without being hit, boosting or shooting and you get a style point: +2% cash for the race each, up to +10%. In the air it's a handstand on the horse's neck instead, then flying along behind it: land before you've finished and it doesn't count |
| C | Mule Kick: up on the front feet, both hind legs out the back, and a shock wave. Hits the rival right behind you (20 s recharge; the Mule Kick skill shortens it). The announcer reminds everyone never to stand behind a horse |
| R | back to the last bit of road you were on (shortcuts and the Sky Road included) |
| ESC | back to the title screen (leaves an online game); on the title screen, quit |

**Controller** (PlayStation names; the same buttons on any pad): R2 gallop, L2 brake, left stick steer, right stick look, X carrot boost (hold), Square drift (hold), Circle shoot, Triangle dance, L1 item, R1 spur, D-pad up buffalo, D-pad down mule kick, D-pad left catchphrase, Create reset, hold Options to leave. The on-screen prompts use the names on your controller. In menus: D-pad or stick to move, X to confirm, Circle back, Square your cowboy, Triangle host online.

Menus: W/S or mouse to pick, ENTER or click to confirm. Title screen: **H** host online, **J** join online, **C** customise your cowboy, **V** change your transformation.

## Multiplayer (online)

Up to 20 riders. Any empty grid spots are filled with AI rivals; each human who joins takes the place of the least skilled AI.

1. **Host:** press **H** on the title screen. The lobby shows the address your friends should type, for example `192.168.1.20:5757`. On your home network that works as is. Over the internet, forward **UDP port 5757** on your router to your PC. Press ENTER once everyone has joined.
2. **Join:** press **J**, type the host's address (the `:5757` can be left off), and press ENTER.

The host runs the whole race. Everyone else sends their controls and sees the race as the host simulates it. Each rider keeps their own money, skill points and upgrades. After each race everyone shops, and the next race starts once all riders have picked NEXT RACE. Online runs have no strikes: you play all 6 races together. If someone drops mid-race, the AI takes over their horse.

The direct-IP connection is unencrypted, so use it to play with friends; the Steam build below is the release path.

### Steam build (lobbies + friend invites)

```powershell
cargo run --features steam
```

The Steam client must be running. With this build, **H** creates a friends-only Steam lobby and the game runs over Steam's relay network, so nobody needs to forward ports.
- **Inviting:** in the lobby, press **I** to open the Steam overlay's invite dialog, or Shift+Tab and invite from your friends list.
- **Joining:** a friend accepts the invite and lands in your lobby. Their copy of the game has to be open to receive it, and that copy also needs the Steam build.
- **Rejoining:** while you're hosting, friends can also right-click you and choose **Join Game**.
- **Falling back to direct IP:** if Steam isn't running, or you set `HORSE_NO_STEAM=1`, the game uses direct IP.

Development uses Valve's public test app **480** ("Spacewar"), so Steam shows you as playing Spacewar. Because of that, launching the game from a Steam invite while it's closed starts Spacewar instead; open Horse first, then accept. Once Horse has its own Steamworks App ID:
1. Set `DEV_APP_ID` in `src/steam.rs`, or set `HORSE_STEAM_APPID`.
2. Ship `steam_api64.dll` next to `horse.exe`. The build copies it from `redist/`.
3. Set the Steam launch options so `+connect_lobby <id>` reaches the game. That makes cold-start invites work.

Testing: `HORSE_STEAM_LOBBY=<lobby id>` joins a lobby at startup; the host prints the id in its log. You need two Steam accounts on two PCs, because one account can't join its own lobby.

To test on one PC, run two copies, one with `HORSE_HOST=2` and one with `HORSE_JOIN=127.0.0.1`, alongside `HORSE_AUTOPLAY=1`.

## How it works

- **Breeds:** Thoroughbred, Mustang, Clydesdale, Mini Horse, Donkey, Zebra, Deer, Seahorse, **Horse** (a velociraptor), **Tricera-Hoss**, **Alpaca**, **Good Boy** (a Shiba Inu), **Giraffe** **Long Horse** (two riders, one horse), **Greaser** (a black horse with an enormous pompadour), **Bull** (the rider dangles a red blanket) and **Real Horse** (definitely not a man in a costume). They all ride the same, are the same size and have the same hitbox: every stat starts at level 3 of 15 and the rest comes from upgrades. The breed is the look, and every horse gets its own shade of coat (plain horses sometimes a different coat altogether).
- **Riders:** pick **Cowboy** or **Cowgirl** on the cowboy screen; AI riders are a mix.
- **Bumping:** horses are solid along their whole body. Hit someone while you're going faster and they get shoved sideways in proportion to the speed difference. A bump on its own does no damage and scores nothing, but if you shove someone into a sign within a couple of seconds, that crash is yours. A **Jousting Pole** (shop, 5 levels, a striped lance that gets longer) makes your shoves much harder. Gunshots shove too, harder when they hit square from the side. **Slipstream:** tuck in behind someone for a steady +7% top speed and a burst after about a second.
- **Spooks:** tumbleweeds roll across the track and rattlesnakes sit coiled on the dirt. Near them your horse's nerves (the NERVES bar) wind up, faster if you're yanking the reins; full nerves and it goes haywire for 2 s. **Blinders** calm it. A firecracker maxes the meter. Tumbleweeds spook from 15 m away and rattlesnakes from 11 m, more the closer you get.
- **Field:** 20 riders. AI skill runs from hopeless to sharp, and the two sharpest are always **Political Pete** and **Abraham Lincoln** (they still lose sometimes). The better the best human is doing (top 3, and how big the lead), the harder the AI rides: sharper lines and a little more pace. Still winnable. Every rival starts the run on exactly your horse and improves about as fast as winnings buy upgrades. Humans start mid-grid.
- **Mercy:** outside deathmatch, once a rival hits you the others' attacks miss for 10 seconds.
- **Bookie:** in the shop, bet on yourself to win or to finish in the top 5, up to $300 a bet.
- **Modes:** each race of a run picks one. Most are plain races. Some are **Chariot races** (nearly twice the speed, on a much wider road with gentler corners and no shortcuts; everyone stands in a chariot, V cracks a whip instead of spurring, Shift holds the carrot out on a much longer rod and lights two rockets, and nobody transforms), some are **Eliminator** (every 12 s whoever's last is out: Bigfoot comes out of the trees, runs them down and flattens them; a banner shows the countdown, whether you're safe or last, and who to pass) and some are **Deathmatch** in the Dust Bowl, a big round open field (everyone in chariots, at normal speed; ride where you like, no laps, no places and no health regen; weapon crates and nasty items; the AI picks people and hunts them; the HUD counts how many are left; last one riding wins). The first race is always a plain race. On the title screen **R** jumps straight into a one-off chariot race and **X** into a deathmatch.
- **Skill first:** races are fast (everything runs at 1.35x the breed stats). Running wide onto the grass costs a lot of speed, so clean lines and drift boosts win races. AI rubber-banding is mild, and items are a smaller random spice.
- **Boosts:** spur, carrot, drift boosts, pads and items add up with diminishing returns. One boost is a big kick, but stacking three doesn't triple your speed. The tachometer is scaled to your horse: white fills to your own top speed, and gold and red show how far a boost takes you past it. A crunch and a ding play when the carrot is fully charged.
- **Health:** damage from rivals, hurdles and cows. At 0 the horse flips onto its back, the rider is launched, and you're reset onto the track.
- **Health and carrot** are two big upright bars on the far right, and your spurs sit under your horse. When either is fully charged, the button to press shakes above it. When the carrot's ready, somebody very excited squeaks about it.
- **Getting hit** knocks off a bit of speed over a moment instead of stopping you dead, and then nobody can hit you again for about 20 seconds (not in deathmatches).
- **Bigfoot** (eliminators): he comes for whoever is last and takes about 8 s to catch them. Pass somebody and he goes after them instead.
- **Open course, no fences:** past the dirt edge you're on grass, which cuts your top speed by about 40%. About 34 m out, an invisible limit turns you back, so nobody cuts across the infield. Chevron signs on the outside of the sharper bends show which way the track goes; run into one and you knock it flat and lose half your speed (signs by the shortcut mouths too). Shortcut trails still have edge posts.
- **Spurs:** your cowboy wears real spurs. On every spur his heels swing out and jab, and gold sparks jingle off them. Each charge takes about 5.5 s to come back. **Gentle Spurs** speeds that up; **Silver Spurs** / **Golden Rowels** from the outfitter add charges.
- **Speed:** the carrot takes you to 1.4 times your gallop (the Carrot skill raises it). You don't need the gas for it, but you only go about half as far past your gallop without. Every carrot you pick up fills the bar: tunnels are full of them, so you can boost the whole way through. Boosters add on top of whatever boost you're using. Spurs take you to 1.2 times, but very quickly, so they're best after you've been slowed down. Speed from a boost bleeds away slowly, unless you're on the grass or hurt.
- **Corners:** flat out, the tighter ones are too tight to take. Brake for them, or drift.
- **The big jump:** every ordinary track has a long run of boosters into a huge ramp and over a hot air balloon, with a long straight to land on and no shortcuts nearby.
- **Trains:** most tracks have a level crossing or two. When the lights flash, the train is about 3 seconds away. It doesn't stop.
- **Tunnels:** most tracks have a stretch through the rock, with no grass to swerve onto.
- **Hurdles:** one row of hurdles per lap spans the whole track. Your horse jumps them if it's fast enough. Hit one and it stays knocked over for the rest of the race, while you take damage and get slowed.
- **Cows:** two cows graze on the racing line. Go around, or be fast enough to jump them. Hit one and it keels over for good, and you take a big hit and a big slowdown.
- **Tracks:** each of the 5 tracks is a hand-shaped layout with very long straights (1.1-1.4 km main straights, built for flat-out speed) and only a few corners. The ground is properly hilly: big swells along the lap plus short, punchy crests and dips every 100-200 m. The dirt swells and pinches between about 16 and 35 m wide, and opens up through sharp bends. Climbs slow you down and descents speed you up, and the horse pitches with the slope.
- **Shortcuts:** each track can have optional side routes, with a sign and a callout as you approach. They take about as long as the main road. The point is to get out of traffic, or to race on ground that suits your horse:
  - **Goat Trail:** corners all the way, with a rickety bridge, for horses with good handling. The bridge holds any horse.
  - **Old Highway:** a longer, wide, gently curving bypass around a twisty section, which suits top-speed builds.
  - **Sky Road:** a plank road held up by party balloons, across the infield, with no traffic. Gallop onto the trampoline beside the track and it fires you up onto it. Ride off its edge and you fall.
  Shortcuts peel off at a shallow angle, so you can take them without slowing down much.
- **Big air:** most tracks have a ski-jump ramp on a long straight, with boosters up the face. Hit the lip fast and you fly 100-200 m. Wipe out anywhere near it and you're put back on the run-up to try again.
  AI riders take the shortcut their build suits.
- **Energy (CARROT bar):** refills over time and fuels the carrot-on-a-stick boost. The **Carrot** skill makes it bigger and faster.
- **Beans:** the can of beans item is an instant fart blast. The green cloud it leaves blinds anyone who runs into it.
- **Pistols:** every rider carries an old-school flintlock. Shots only home in once the lock-on circle has closed (see Controls); AI riders have to lock on too, the sloppy ones slower. A hit does big damage, enough to knock a hurt horse over. Reloading takes forever, and a buffalo only takes 40% damage. Hits score points.
- **Drifting:** steer into the drift to pivot tightly round hairpins, or counter-steer to widen it. Handling sets how tight a drift is and how much speed you keep in it: a low-handling horse slides wide, swings loose and scrubs speed. The **Saddle** tightens drifts, **Sneakers** charge the boost faster. The outside hooves throw a rooster tail of dirt, and sparks fly from the hooves. Release after 0.7 s for a boost, or after 1.8 s for a mega boost with blue sparks. AI rivals drift too.
- **Track items:** boost pads, carrots (energy and health), and item boxes containing:
  - bear trap (rare): slows whoever steps in it hard for about a second, but doesn't stop them
  - beans
  - **golden carrot**: horse and rider turn solid gold for 5 s. You're much faster and nothing can hurt you. It also refills the carrot bar and heals 40
  - **explosive poop**: heat-seeking. It locks onto the nearest rival within 70 m and steers at them, then explodes on impact, damaging and knocking back everyone nearby
  - **lasso**: ropes the nearest rival ahead. You slingshot forward and they get yanked back.
  - **tornado in a jar**: a dust devil runs down the track ahead of you and launches anyone it catches into a spin.
  - **stampede** (back of the pack only): three buffalo thunder up from behind in random lanes and trample whoever they hit. The leaders get a warning, and you can dodge them.
  - **ghost pepper** (3 charges): each one is a fire-breath boost that leaves a burning patch behind, which slows and hurts whoever runs through it.
  - **haybale wall**: drops three bales behind you.
  - **dynamite pigeon** (back half only): homes in on 1st place and explodes. The leader is warned and can dodge by boosting (carrot or spurs) when it dives.
  - **moonshine**: a huge speed burst with drunken steering, a swaying camera and an amber haze.
  - **battering ram**: a heat-seeking ram charges down the track at the rider just ahead of you. Boost to dodge it.
  - **mule curse** (back of the pack): everyone else turns into a slow, stubborn donkey for 6 s.
  - Every item has an **icon** in the item slot and over the "got" message. The item itself hangs off your horse's rump on a rope until you use it, where everyone can see it (`src/carry.rs`, `src/icons.rs`).
  - Item boxes spin a roulette in the item slot. The odds depend on your position, so the further back you are, the bigger the toys.
  - **pegasus wings**: fly 10 ft up for 6 s, over hurdles, cows, traps and grass, a lot faster. You can't bump anyone while you're up there.
  - **firecrackers**: BANG. Every horse within 45 m panics for 3 s and swerves about on its own. The rest of the string lands in the road ahead of you and pops, sizzles and throws sparks for 9 s, frightening everyone else who rides through. Go round it.
  - **UFO (cow delivery)** (very back of the pack, rare): a saucer flies over the leader and drops a gigantic cow on them. Only a golden carrot saves them, and anyone close by is under the cow too.
  - **whoopie cushion**: a huge pink one, left in the road. Whoever rides over it farts and hops. Good for three riders.
  - With 20 riders the odds are tuned so the big stuff is rare. Up front you mostly get junk; the nastiest items only really turn up at the very back. **Saddle Bags** let you carry a second item (the BAG slot above your item).
  - **dancing leprechaun** (rare, only if you're outside the top 3, and likelier the further back you are): a leprechaun jigs on your horse's rump while you fart a rainbow, go faster than anything else in the game, steer yourself along the track, and plow through rivals for 6 s (a bit slower than before). Your rider is invulnerable while it lasts. Once you climb into the top 3 it winds down within 2 s.
- **Fart clouds:** a clump of billowing lobes that waft downwind and rise, shedding stink motes. Collision is still a simple circle.
- **Music:** a shuffled country playlist, all in `assets/music/` and levelled to the same volume. By **Kevin MacLeod** (incompetech.com), licensed under Creative Commons: By Attribution 4.0 (http://creativecommons.org/licenses/by/4.0/), re-encoded: *Hillbilly Swing*, *Guts and Bourbon*, *River Valley Breakdown*, *Corncob*, *Fireflies and Stardust*, *Hyperfun*, *Still Pickin*, *Bama Country*, *Drankin Song* and *Cattails*. Plus three 1925 fiddle records from the Internet Archive's Great 78 Project, public domain in the US: *Cripple Creek* and *Sour Wood Mountains* (Fiddlin' Powers & Family, Edison) and *Dixie Division* (Fiddlin' John Carson and His Virginia Reelers, Okeh). CC BY needs the credit to stay with the game, so put it on the Steam page or a credits screen too.
- **Sound effects:** real recordings, trimmed, in `assets/sfx/`: horse whinnies and snorts, gunshots and ricochets, explosions, whips, farts, moos, a donkey, the T-Rex's roar (a lion), a steam whistle, rattlesnakes, cowboys yipping, cheers, and the Wilhelm scream when someone goes down. They come from Hollywood sound libraries on the Internet Archive (the Sunset Editorial and Gold Tape collections, and The Designer's Choice), released as CC0. The rest (hoofbeats timed to the gallop, drifts, wind, wings, the trampoline) is synthesized in code at startup.
- **Announcer, taunts and rivals:** AI-generated voices, recorded once with OpenAI text-to-speech and stored in `assets/voice/`. The game never contacts OpenAI. The announcer has his own voice, and on the title screen he explains what the game is about. All of them have a twang. Players' own catchphrases use the Windows robot voice. OpenAI asks that players are told the voices are AI-generated, so say so on the Steam page.
- **Seahorse breed:** "Seahorse" by **Poly by Google** (CC-BY 3.0, via poly.pizza), in `assets/models/seahorse.glb`. It isn't rigged, so it pogo-hops on its tail, squashing and stretching and leaning into the run.
- **Sense of speed:** at speed the camera drops low, hangs back and leans into turns, and the FOV kicks out on boosts. Wind lines whip past the camera, the edge vignette tightens (orange on boosts, blue in a slipstream), motion blur opens up, a rushing-wind loop rises in pitch, and flags line both edges of the dirt for parallax. Passing ~160 mph sets off a **sonic boom**: a vapour ring, a bang and a white flash. **Slipstream:** tuck in behind a rival for about a second to get a draft boost.
- **Animals:** rigged and animated **Horse**, **Donkey**, **Stag** (also the Moose, bigger and darker), **Bull** (used for the Cape Buffalo, recoloured near-black), **Cow**, **Alpaca**, **Shiba Inu**, **T-Rex**, **Velociraptor** and **Triceratops** models by **Quaternius** (Ultimate Animated Animal Pack), from poly.pizza, released as CC0 / public domain. They're in `assets/models/`. Horse breeds recolour the horse model, and the animal gallops, walks, kicks and plays its death animation when it falls. If the models are missing, the old procedural horse is used.
- **Rider:** Quaternius' rigged **Man** and **Woman** models (CC0, poly.pizza), in `assets/models/rider.glb` and `rider_female.glb`. He's posed into a riding seat on top of its sitting clip: legs straddling the horse, leaning into the gallop, left hand on the reins, and right arm raising the flintlock to fire. On top of the model he gets riding boots, spurs, a hat, a moustache, a bandana and a pistol.
- **Customise your cowboy (C on the title screen):** skin tone, shirt, trousers, hair and facial-hair colour, hat (cowboy, ten-gallon, bowler, top hat, sombrero, none), hat colour, moustache (handlebar, walrus, big beard, chevron) and bandana. There's also a Randomise button, and a **catchphrase** row: click it (or ENTER), type up to 80 characters, and press ENTER. Windows text-to-speech records it in the background (Microsoft David if installed, else the default voice), plays it back, and saves it to `%APPDATA%\Horse\catchphrase.txt` / `.wav`. A/D on the row replays it, and T shouts it in a race. Online, everyone hears it: only the text is sent (in the lobby), and each player's game voices it locally with their own TTS, then caches it in `%APPDATA%\Horse\voices\`. Stock taunts (Y) are shared too. The host limits each rider to one shout every 2 seconds. Your look is saved to `%APPDATA%\Horse\rider.bin` and other riders see it online. AI rivals get random looks.
- **HUD:** big position readout, a **minimap** in the top right with every horse on it (you in gold, the leader in red), standings showing only the podium plus you, a tachometer speedo with a boost tag, sleek status bars, ability chips with cooldown fills and an item slot. Fonts are **Bebas Neue** and **Rye** (SIL Open Font License, in `assets/fonts/` with their license files).
- **Carrots:** every breed chases something different off the fishing pole, all of it enormous, all of it called "carrot".
- **Roadside nonsense (src/gags.rs):** a horse stuck up a tree, a giraffe in an outhouse, a cow on a trampoline, cows running a barbecue and eight more scenes round every lap.
$1 (src/props.rs):** farmsteads (barn, silo, hay), farm windmills and wind turbines turning in the breeze, tractors working ploughed fields and puffing smoke, a pickup stuck in the mud spinning its back wheels while one guy waves for a tow and another pushes, hot-air balloons, and circling crows.
- **World:** heightfield terrain with rolling hills and a ring of snow-capped mountains, about 75k grass blades with wildflowers, forests, normal-mapped dirt and grass, a low warm sun with a sky halo, atmospheric haze, soft temporal shadows and colour grading.
- **Smoke, dust and fire (src/shaders/smoke.wesl):** soft, sunlit puffs that billow, fade into the ground and darken at night.
- **Shaders (src/gfx.rs, src/shaders/):** a procedural sky shader with Rayleigh/Mie-style scattering, a limb-darkened HDR sun that blooms, and a drifting, self-shadowed fbm cloud layer with silver linings. The grass fields use a custom vertex shader: gust fronts roll across the meadow, blades flutter, and bent grass shows a lighter sheen. There are **volumetric light shafts** (raymarched fog volume lit by the shadow-casting sun), bokeh **depth of field** in the menus, and **chromatic aberration** that grows with speed.
- **Graphics:** TAA, SSAO contact shadows, motion blur, dirt clods kicked up by every hoof, and soft lit dust trails. Also HDR with bloom and filmic tonemapping, 4K shadow maps, gradient sky dome, clouds, procedural grass and dirt textures, grass tufts, flowers, bushes, rocks, two tree types, cows. The animals and rider are built from smooth rounded shapes.
- **Points:** hurting rivals scores points (3 per point of damage, +150 per knockdown), shown as a white +N pop. Finishing adds a placing bonus (3000 / 2200 / 1600 / 1100 / 700 / 400). Points are what pay: they convert to cash at 5 points per dollar, so a brawler who finishes 2nd can out-earn the winner.
- **Run:** 6 races: Meadow Downs, Bean Valley, Dead Man's Pass, Haunted Hayfield, the Championship and the finale, **Cloud Nine**, a rainbow road in the sky where everyone has wings the whole race and it's about 45% faster. Every race gives everyone one skill point. Finishing in the bottom 4 is a strike, and 3 strikes ends the run.
- **Shop:** every skill costs 1 skill point per level. You always get 2 skill points a race, and cash can't buy more. Cash buys **Bounty Hunter** (+60% points from hurting rivals per level), car parts that get bolted to the horse (**Spoiler**: easier slipstreams; **Exhaust Pipes**: boosts last longer; **Training Wheels**: hits wear off sooner; **Cow Catcher**: cows, fences and signs barely slow you), and horse gear with stats you can't get any other way: **Saddle** (tighter drifts), **Sneakers** (drift boost charges faster; your horse visibly wears them) and **Blinders** (+12 max health per level).
- **Outfitter:** bulletproof vest (bullets do 60% less, everything else 20% less), silver spurs (+1 charge), golden rowels (+2 charges, faster refill), and weapons that replace the pistol: **scattergun** (7-pellet spread, short range), **cavalry sabre** (60 damage to anyone right beside you), **dynamite sticks** (lobbed, big blast) and **stun grenades** (lobbed, dazes and slows everyone nearby). Buy one to equip it; click an owned weapon to switch. Also **Saddle Bags** (a second item slot).

## Debug env vars

- `HORSE_AUTOPLAY=1`: the AI drives your horse and the menus click through by themselves, buying upgrades along the way. Autoplay starts muted (so does `HORSE_MUTE=1`).
- `HORSE_PHRASE=<text>`: use this catchphrase for this run without saving it. With autoplay, it shouts every ~8 s (for testing online shouts).
- `HORSE_HOST=<n>` / `HORSE_JOIN=<addr>`: with autoplay, host a lobby and start once n riders are in, or join one automatically. `HORSE_NAME` sets your online name.
- `HORSE_SNDLOG=1`: logs every sound event, to check that everyone online hears the same race. `HORSE_PAD=1`: an imaginary controller tries every button (`HORSE_PAD=ps` for a PlayStation one). `HORSE_PROPCAM=gags` tours the roadside scenes, `HORSE_PROPCAM=train` follows the trains.
- `HORSE_ICONS=1`: shows every item icon on the race screen.
- `HORSE_ITEM_CYCLE=1`: item boxes hand out the new items in turn, for testing.
- `HORSE_BREED=<index>`: start on that breed (7 = Seahorse). With autoplay, it races that breed.
- `HORSE_SHOTS=<folder>`: saves a screenshot every 3 seconds. `HORSE_SHOT_EVERY=0.1` with `HORSE_SHOT_AFTER=25` takes slow-motion sequences instead (game seconds). This and autoplay run in a hidden window; `HORSE_SHOW=1` shows it.
- `HORSE_CLOSEUP=<yaw>` / `HORSE_CAM=x,y,z,tx,ty,tz`: freeze the showroom horse and move the menu camera (for rider close-ups). `HORSE_RIDER_DEMO=1` cycles random cowboy looks.
- `HORSE_TIMESCALE=<x>`: run the game clock x times faster (balance testing).
- `HORSE_LOWPOLY=1`: skip the load-time mesh smoothing (original low-poly look).
- `HORSE_MAP=<n>`: start on map n (5 = Cloud Nine). `HORSE_MODE=race|elim|dm|chariot`: force the race mode.
- `HORSE_FORM=<n>`: give your horse transformation n (1 buffalo, 2 rhino, 3 T-rex, 4 moose, 5 steam train).
- `HORSE_PROPCAM=1`: the camera tours the countryside props instead of following you. `HORSE_PROPCAM=bigfoot` films Bigfoot instead (use it with `HORSE_MODE=elim`).

## Tools

- `tools/critic.ps1`: plays autoplay races sped up and reports balance (skill vs luck, grid, hazards, items, shortcuts). Findings so far are in [docs/CRITIC.md](docs/CRITIC.md).
- `tools/make_voice_openai.ps1`: records the announcer, taunts and rivals again with OpenAI (asks for your API key and doesn't save it).
- `tools/make_voice.ps1`: the older, free version: regenerates the announcer lines in `assets/voice/` with Windows' built-in TTS (a slow, low, gravelly cowboy narrator). Catchphrases and taunts stay on the plain robot voice.

## Looks

The animal and rider models (Quaternius, CC0) are smoothed at load time: welded, given smooth normals and subdivided twice with curved PN triangles (16x the triangles, with skin weights carried along). Horse breeds get coat markings baked into vertex colours: zebra stripes, Mustang pinto patches, Clydesdale white stockings and blaze, Thoroughbred hind socks and star, Mini Horse dapples, giraffe patches. The Giraffe and the Long Horse are the horse's own skeleton pulled apart (`src/hair.rs`), and manes and tails are real strands on sprung bones that stream back at speed.
