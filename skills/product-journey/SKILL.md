---
name: Product journey
name_vi: Hành trình sản phẩm
description: Continuous one-take camera follows a hero object through your product's workflow stations
description_vi: Một cú máy liền mạch theo vật thể chính đi qua từng trạm thao tác của sản phẩm
clock: 18
type: promo
pack: launch
palette: #0C0C0E #1C1C1F #F2F2F7 #0A84FF
needs: Your product name, what it does, or website URL; 3 to 6 workflow steps from input to result; Your logo and brand colors; Optional real product screens or clips
---
## Story
Tell how the product works as one continuous visual journey, 10 to 30 seconds long (18 seconds by default; longer means more stations, not slower stations). A single hero object travels through 3 to 6 workflow stations, each station visibly reacting as it passes, then the camera pulls back to reveal the entire course before returning cleanly to the start.

Know before writing: what the product does, the one takeaway the viewer must remember, the 3 to 6 steps of its real workflow (what the user does, what the product does, the result), and the exact URL or call to action if given.

1. Trigger, seconds 0 to 2: the hero starts inside the first interface control (a toggle knob, input caret, or trigger pill) and launches the chain.
2. Stations, middle 65% of the video: 3 to 6 compact steps in real workflow order. Each station reacts visibly to the hero and carries a short label (2 to 5 words) that narrates what just happened, using the product's own wording.
3. Payoff hold, 0.5 to 1 second: the final station completes (a live URL, toast, or finished result) and holds clearly in frame.
4. Full-course reveal and return, last 3 to 4 seconds: the hero arcs back toward the start in gentle slow motion while the camera pulls far out so the viewer sees the whole workflow laid out at once, then dives back to the opening station or holds the product name and tagline.

Rules
- Never invent customer counts, revenue, ratings, testimonials, quotes, awards, or unprovided features. Only include numbers, offers like "free", or a URL/CTA if given by the user or their product page. Believable example content inside the UI (a prompt, file name, or project name) is fine.
- Use a logo only when the user supplies it or it is photographed from their own product page; otherwise set the product name cleanly in the brand font.
- Works both with voice narration and without voice (station labels carry the story with the sound off).
## Look
A continuous one-take motion-graphics story built directly in TakeWorks' runtime (Motion.timeline({paused:true}) assigned to window.__timelines = {stage: tl}, fonts from kit/, deterministic seeded randomness only, no requestAnimationFrame or CSS animations). Even when product screenshots are available, build this continuous one-take canvas directly instead of static card slides.

World and hero
- Place all 3 to 6 stations on one large dark spatial canvas (about 3x the frame) with a faint moving dot grid (#1E1E22 on #0C0C0E, or a light #F2F2F4 variant when the brand is light) so every camera move reads clearly. Arrange the path as a readable zig-zag where falls move downward and launches arc upward.
- One simple, bright hero object stays on screen from start to finish: a white knob/ball (default), cursor, file tile, packet, or data dot. When it leaves a station slot, leave a dim slot outline behind until it returns.
- Station mechanics: toggle knob switching on; slider/progress bar filling with value tooltip; staircase of notification cards popping in on contact; keyboard keys pressing as letters type into an input; list rows ticking off; chart dot drawing a line; deploy button launching the hero as a live toast appears.

Camera and physics
- Wrap the world in a camera container driven smoothly by Motion.timeline (translate, scale, subtle rotate). Keep the camera tight on each active station (station ~50% of frame width, hero clearly legible), widen slightly during parabolic hops/falls so the next station enters view, hold 0.5s on the payoff, then ease out to ~0.3x scale with a gentle perspective tilt (15 to 22 deg) for the full-course reveal before diving back to station 1.
- Give contacts crisp squash-and-stretch and a subtle recoil on the hit control; keep arcs parabolic and snappy, never floaty.
- Color: dark canvas #0C0C0E, surfaces #1C1C1F and #2C2C2E, text #F2F2F7, secondary #8E8E93, brand accent (default #0A84FF), hero brightest (#FFFFFF). Keep Vietnamese mask padding >= 0.25em above and below sliding text.
- Vertical (9:16): frame stations slightly taller and tighter within safe vertical margins (y 212 to 1500) so nothing feels small or empty. Landscape (16:9): generous horizontal travel between stations.

Sound effects
- Place crisp shipped sounds in <script type="application/json" id="sound-effects"> locked to physical contacts: ui-click / ui-toggle on triggers, tick / ui-pluck on keystrokes and slider steps, ui-pop on notification cards, ui-confirm or notify on payoff, soft-whoosh on the launch and dive.

Never: hard cuts, fades to black, more than one hero, stations that do not visibly react, or extra text overlays repeating the station labels.
## Captions
When there is no voice narration, omit captions so the station labels carry the story cleanly. When narrated, keep short 2 to 5 word phrases in clean medium sans in the lower safe band, never covering the active station or hero.
