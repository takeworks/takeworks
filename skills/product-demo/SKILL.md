---
name: Product demo
name_vi: Demo sản phẩm
description: Clean 45–90s product walkthrough with close-up operated UI and clear on-screen lines
description_vi: Video demo sản phẩm 45–90 giây sạch sẽ, cận cảnh thao tác giao diện thật và chữ dẫn mạch
clock: 60
type: promo
pack: launch
palette: #F7F7F8 #111114 #FFFFFF #2E6BFF
needs: Your product name, website URL, or 3 to 5 features to show; Real product screenshots or screen clips; Your logo, brand colors, and integrations if any; Exact call to action and web address
---
## Story
A calm, restrained 45 to 90 second homepage-grade product walkthrough (60 seconds by default). On-screen lines and close-up operated product UI carry the story with clarity and zero hype.

Budget by length: 45s covers 2 to 3 features (about 9s each) plus one optional proof or integrations beat; 60s covers 3 to 4 features (about 10s each); 90s covers 4 to 5 features (about 12s each) plus both optional beats.

1. Open (0 to 5s): plain airy light canvas. A quiet intro word ("Introducing" or localized equivalent) dissolves into a soft brand gradient carrying the logo or product name.
2. Problem or ask (~5s): one crisp relatable question, or go straight to the product's main input waiting for action.
3. Feature chapters (3 to 5 chapters, 8 to 15s each):
   - Title line: one short, centered sentence on the light canvas. As the camera pushes gently in, a soft brand-tinted highlight sweeps behind the key phrase.
   - Close-up UI moment: the product's own interface shown up close while actively operated (typing at realistic speed, cursor gliding to click a control, steps ticking off from spinner to check, rows or results populating, a popover revealing details).
   - Pull-back beat: ease out briefly so the viewer sees the full screen context before gliding to the next chapter.
4. Proof (optional, ONLY when user or product page gives real numbers): one sentence with a highlighted count-up over a clean subtle grid.
5. Integrations (optional, ONLY real connections): centered headline while rounded app tiles drift gently with depth parallax.
6. Closer and end card (last 5 to 6s): one closing line cycling through real use cases on the soft brand gradient, then a clean 3-second end card with logo/name and the real URL or call to action.

Rules
- Never invent customer counts, revenue, ratings, testimonials, quotes, awards, or unprovided features. Believable example data inside the UI (a query, file name, or draft) is fine; product claims and numbers must come from the user or product page.
- Use supplied logos or photographed site logos only; for third-party integrations without supplied logos, draw neutral rounded tiles with the real app name.
## Look
A bright, calm, high-craft product demo built in TakeWorks' runtime (ONE Motion.timeline({paused:true}) assigned to window.__timelines = {stage: tl}, fonts from kit/, seeded randomness only, no requestAnimationFrame or CSS animations).

Restraint and camera choreography
- One thing at a time: title-line scene, then UI scene. Rarely crowd both onto one screen.
- The camera is the editor: smooth pushes into title lines, gentle glides following the typing caret or active row, slow pull-backs to reveal the full result, and soft 0.35s cross-dissolves between chapters. Use smooth eases (power2.inOut or power3.out); never bouncy or elastic springs.

Clean operated interface
- Show real product screenshots cropped and enlarged cleanly where static proof works best, or rebuild a focused piece of the real interface as crisp vector HTML/SVG so it can actively animate (typing, clicking, state changes, shimmer-to-value cells, expanding popovers). Copy real labels verbatim in the page's language.
- Cursor: a crisp macOS-style arrow moving along gentle curves, arriving a beat before clicking, with a subtle press dip, hover highlight, and soft ripple.
- Palette: light canvas #F7F7F8, ink #111114, secondary #8A8A94, white UI cards with 1px #E7E7EC borders and soft subtle shadow, one brand accent (default #2E6BFF), highlight box at 16% accent tint. Brand gradient uses slow diagonal light bands drawn cleanly (avoid heavy per-frame CSS blur).
- Type: clean sans from kit/ (Be Vietnam Pro or Space Grotesk), regular to medium weight for title lines that grow through camera push, tight tracking on display words, >= 0.25em vertical mask padding for Vietnamese marks.
- Vertical (9:16): frame zoomed-in UI panels generously inside y 212 to 1500 so every button and typed word reads easily on a phone; landscape (16:9): spacious centered staging.

Sound effects
- Subtle, tasteful shipped sounds in <script type="application/json" id="sound-effects">: typing or light tick while entering text, ui-click / ui-toggle on cursor clicks, ui-confirm or ui-pop when steps complete, soft-whoosh on larger camera pull-backs, notify gently on the end card.

Never: cluttered backgrounds behind UI, more than one accent color, bouncy easing, emoji, heavy drop shadows, or invented metrics.
## Captions
When narrated, place quiet single-line medium sans captions in the lower safe zone without covering UI cards. When silent, let the centered title lines carry the story with no duplicate bottom captions.
