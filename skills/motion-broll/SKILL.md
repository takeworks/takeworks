---
name: Motion B-roll
name_vi: B-roll đồ họa chuyển động
description: Timed motion-graphic cutaways and side-panels locked to a talking-head speaker's words
description_vi: Đồ họa B-roll chuyển cảnh và bảng phụ khớp từng từ của video người nói
palette: #E9E7E2 #0B0B0B #FFFFFF #FF5A1F
needs: Your talking-head video clip (@clip) or recorded speech; Optional brand colors, logo, or product screens to recreate; Preferred density (light, medium, or heavy)
---
## Story
Turn a talking-head video into an engaging edit with crisp motion-graphic B-roll timed directly to the speaker's spoken words. Pace every change to speech beats (roughly 0.4 to 1.2s apart), never arbitrary cuts.

Choose density to match the request: light (2 to 4 B-roll moments per minute, only the strongest concepts), medium by default (4 to 7 per minute), or heavy (most lines supported, with brief face breathers).

Decide the framing treatment per moment by inspecting clips/<clip>-look.jpg first:
1. Full-frame cutaway: when the speaker fills the frame and mentions something concrete to see (a product, folder, terminal, workflow, comparison, chapter change, or real number). Cut away for the length of that single idea (3 to 10 seconds), then return to the speaker. Leave at least 2 seconds of face between cutaways, and never cut away during the first second of the hook or on personal, emotional, or opinion lines.
2. Side-panel overlay: when the framing leaves clear empty space (off-center speaker, split frame, or picture-in-picture). Float a clean motion-graphic card in the empty region while the speaker remains visible; this can morph continuously across several related thoughts (10 to 20s) without cutting away.
3. Stay on the speaker: when the line is personal, conversational, or too close to the previous B-roll moment.

Rules
- One clear idea per B-roll beat. Map what the speaker says onto real objects from their words (folder, file, terminal, app card, slider, comparison, chart).
- Never invent numbers, statistics, quotes, prices, or outcomes not spoken by the speaker or supplied by the user. When illustrating a concept without real figures, use relative bars, progress fills, or clean placeholder skeleton lines.
## Look
A refined continuous one-shape motion-graphics style built in TakeWorks' runtime (ONE Motion.timeline({paused:true}) assigned to window.__timelines = {stage: tl}, fonts from kit/, seeded randomness only, no requestAnimationFrame or CSS animations). Keep the talking-head video running cleanly underneath via <canvas class="footage" data-clip="..." data-at="..." data-for="..."> with kit/footage.js and Footage.start(tl) (and its audio via the clip entry in sound-effects when not already the main recording).

Continuous one-shape morphing
- Each B-roll moment is one primary container that never hard-cuts between sub-beats: it smoothly morphs its width, height, corner radius, fill color, and camera zoom from state to state (for example pill -> expanded card -> progress/control) while inner content swaps cleanly with a brief blur/opacity cross-fade so old and new text never overlap.
- Drive interactions with a crisp cursor that moves on gentle human arcs, stays inside the frame at every zoom level, and performs real clicks, hovers, and drags with a subtle press dip.

Interaction vocabulary (pick what matches the spoken words)
- Primary action pill + cursor click; progress loader, bars, or lanes filling on spoken beats; confirmation checkmark or toast; live status island; detail card with drag; slider with subtle spring settle; toggle switch; tabbed view with sliding indicator; chart with tooltip; search and filter list; file dragged onto a drop target; terminal typing with blinking caret; side-by-side comparison; clean chapter card.

Visual defaults (user brand overrides)
- Full-frame cutaways: warm gray canvas #E9E7E2, ink #0B0B0B, crisp white #FFFFFF component cards with hairline borders and soft shadow, one accent #FF5A1F.
- Side-panel overlays over dark or natural footage: clean light floating cards (#F4F2EE or #FFFFFF) with crisp contrast, sized and anchored safely inside the empty region so they never touch the speaker's face.
- Type: clean sans from kit/ (Be Vietnam Pro or Space Grotesk) for UI labels and JetBrains Mono for code, paths, and terminals. Give masked text >= 0.25em vertical padding so Vietnamese marks never clip.
- Motion: tight, damped spring-like eases (power3.out or back.out(1.25) with minimal overshoot); camera zooms cleanly so each active state fills its cutaway or panel cleanly.

Sound effects
- Place restrained shipped UI sounds in <script type="application/json" id="sound-effects"> at low volume (0.25 to 0.45) so the speaker's voice stays dominant: ui-click and ui-toggle on cursor actions, ui-pop or ui-open on card reveals, ui-confirm on checkmarks, typing on terminal inputs, soft-whoosh on full-frame cutaway entries.

Never: bouncy cartoon easing, particle bursts, neon glows, heavy gradients on UI chrome, mixed icon stroke weights, dead static frames, or invented data.
## Rules
- Lock every state change, click, row reveal, and bar fill to the exact spoken word timestamp: use narration.json word times on drawn pages, or run hear_words and use "words" (30 fps) from timeline.json on talking-head timelines.
- Never cover the speaker's face or let a cursor leave the visible frame.
- Never invent customer counts, prices, quotes, or performance numbers not spoken or given by the user.
