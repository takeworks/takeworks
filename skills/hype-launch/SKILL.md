---
name: Hype launch
name_vi: Ra mắt bùng nổ
description: Fast 12–20s beat-locked launch promo with kinetic typography and shape-carried transitions
description_vi: Video ra mắt 12–20 giây nhịp nhanh theo beat với chữ động và chuyển cảnh nối hình khối
clock: 15
type: promo
pack: launch
palette: #0B0B10 #FF4F1A #EDEBE4 #2F47FF
needs: Your product name, website URL, or core promise; Your logo and brand colors; Real product screenshots or UI clips; Optional tagline and exact call to action
---
## Story
A 12 to 20 second high-energy launch reel (15 seconds by default) built like a tight showreel. Every half-second something lands on the beat, with 6 to 8 focused scenes (1.5 to 3 seconds each) and one clear idea per scene.

Pick 6 to 8 beats that fit the product:
1. Spark open (dark, 1.5s): a minimal accent spark expands into a horizontal line with a short mono kicker, then floods the frame into the next background.
2. Brand slam (2s): the product name slams in huge heavy caps with a short sub-line (2 to 4 words saying what it is). A period or geometric mark detaches to carry into the next scene.
3. Kinetic triplet (3s): the core promise as three rapid punchy words or short phrases, each switching treatment and contrast hard on the beat.
4. Signature visual (2.5s): one bold geometric visual symbolizing what the product does (rippling grid blocks, condensing particle ring, or morphing form).
5. Product micro-moment (2.5s): one real product interaction on a crisp UI card (a toggle flicks, a button clicks, progress completes to a real done state or toast using real product labels).
6. Proof or capabilities (optional, 2s): ONLY if the user or product page states real numbers, show one bold count-up or bar accent; otherwise flash 2 to 3 real capabilities as tight lines.
7. End card (hold 2s): product name or supplied logo, short tagline, and the real URL or call to action if given.

Rules
- One idea per scene. Cut any word that slows the rhythm.
- Never invent customer counts, revenue, ratings, testimonials, quotes, awards, or offers like "free". Real numbers and CTAs must come from the user or product page; without a CTA, end on the product name and tagline.
- Use a logo only when supplied by the user or photographed from their own site; otherwise set the name in bold brand typography.
## Look
A bold, beat-locked motion-graphics launch film built directly in TakeWorks' runtime (ONE Motion.timeline({paused:true}) assigned to window.__timelines = {stage: tl}, fonts from kit/, seeded randomness only, no requestAnimationFrame or CSS animations). Even when screenshots are present, build these kinetic type and shape-carried transitions directly rather than falling back to plain slides.

Transitions and rhythm
- Transitions are physical shapes, not random cuts: a thin accent bar floods vertically into the next scene's background, a detached full stop scales up to become the next canvas, or a growing geometric wipe clears the frame. Use hard cuts at most twice, strictly on strong downbeats.
- Lock major transitions to the beat (or narration word cues), with fast entrances and subtle overshoot (back.out(1.4)) that snap cleanly to rest. Never leave a static dead frame.

Typography, HUD, and product UI
- Type from kit/: heavy grotesk or Anton for huge all-caps slams, Fraunces italic for the human tagline, JetBrains Mono for subtle viewfinder HUD metadata and typed URLs. Give every masked text container at least 0.25em padding above and below so Vietnamese diacritics never clip.
- Subtle viewfinder HUD framing across scenes: thin corner brackets, tiny mono scene label and timecode at ~45% opacity, always inside safe margins (y 212 to 1500 in 9:16).
- Product micro-moment: show a real cropped screenshot or a faithfully rebuilt floating UI card tilted slightly with layered depth cards behind it, real labels copied verbatim, and a crisp cursor completing one real action.
- Palette: ink #0B0B10, brand accent (default #FF4F1A), warm cream #EDEBE4, secondary electric accent (default #2F47FF), and white. At most 3 colors per scene (excluding black and white), with a subtle radial vignette.

Sound effects
- Place tight shipped sounds in <script type="application/json" id="sound-effects"> synced to visual hits: subtle-riser into the brand slam and end card, soft-impact or deep-boom on full-screen floods, fast-whoosh or swipe on shape-carried wipes, ui-click and ui-confirm on the product UI micro-moment, tick or glitch sparingly on kinetic flashes.

Never: generic stock templates, neon glow on everything, emoji, unreadable micro-text, or invented numbers.
## Captions
Omit separate bottom captions during full-screen kinetic typography scenes where the large display words already speak the line. On visual or product UI scenes with voice narration, place concise 2 to 5 word phrases in clean mono or heavy sans inside the lower safe zone.
