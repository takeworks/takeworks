# Launch film: ready-made moving scenes for a product

The kit already handles layout for wide and tall frames, type, colour, timing with the voice, movement, captions and safe areas. You are the director: choose the scenes, write the few big words, choose the pictures. Where this file and the general drawing instructions differ, follow this file. Do NOT write your own CSS or animation, and do not open launch.js, unless the person asks for something no scene here can do.

This kit lives on real pictures of the product. At least half of the scenes must show one (`pile`, `wall`, `list`, or `words` with a picture in `show`). If you open the pictures and they are not good enough for that, do not use this kit: draw the film yourself by the general instructions.

The complete index.html (the example is in English; set `lang` and all words to the language of the video):

```html
<!doctype html><html lang="en"><meta charset="utf-8"><body>
<script src="kit/motion.js"></script><script src="kit/launch/data.js"></script><script src="kit/launch/launch.js"></script>
<script>
Launch.build({
  brand: { name: "Knowns UI", url: "knowns-ui.com", logo: "pictures/logo.png", accent: "#5b5ef0" },
  scenes: [
    { type: "words",   say: 0, text: "Your agent shipped the app.", show: "site" },
    { type: "copies",  say: 1, text: "It looks like all the *others.*", show: "site" },
    { type: "command", say: 2, text: "npx knowns-ui add button", done: "button added" },
    { type: "pile",    say: 3, items: [{ image: "pictures/a.png", label: "Approvals" }, { image: "pictures/b.png", label: "Charts" }] },
    { type: "wall",    say: 5, text: "260+ components", sub: "for AI products", images: ["pictures/a.png", "pictures/b.png", "..."] },
    { type: "list",    say: 6, items: [{ image: "pictures/c.png", label: "Chat" }, { image: "pictures/d.png", label: "Traces" }] },
    { type: "end",     say: 8, text: "Give your agent *real UI craft.*" },
  ],
})
</script></body></html>
```

`brand`: `name` is required. `url` is a real web address and nothing else; leave it out if there is none. `logo` is the real logo file, never one you draw; leave it out if there is none. `accent` is the brand's own colour and must be readable on the ground. Optional: `ground` (page colour, light by default), `ink` (text colour), `card` (colour behind pictures). For a dark film give all three.

`say`: number of the sentence in narration.json, counting from 0. The scene starts with that sentence and lasts until the next scene. The first scene always starts at 0. Use `at` (seconds) only when there is no narration. Give each scene a `name` (short, in the person's language).

## Scenes

| type | what the viewer sees | fields | needs |
|---|---|---|---|
| words | one statement in very large words, timed to the voice | `text`, `show` (optional: a picture or a stand-in) | 1.2 s |
| copies | one card, then a whole field of the same card behind the statement: "everyone has the same thing", "it keeps happening" | `text`, `show` | 2.5 s |
| command | a line types itself, a cursor presses the button, it turns into a "done" pill | `text` (at most 40 characters), `done`, `title`, `sign` (default `$`) | 3 s |
| pile | real pictures fall on a pile, each with a short label | `items` of `image`, `label` | 0.5 s an item |
| wall | the camera flies through a mark into a wall of every picture, with one big line | `text`, `sub`, `images` (6 or more different ones) | 3 s |
| list | a list on one side, the real screen of the active row on the other | 2 to 5 `items` of `image`, `label` | 1 s an item |
| end | closing line, the logo drops, the name slides out, the address stays | `text` | 3.4 s, 2 s without `text` |

- Never two scenes in a row with only words on an empty ground. A `words` scene without `show` is for one short, strong line.
- Stand-ins for `show`: `site`, `chat`, `note`, `file`. Plain shapes with no words, only for the problem part, at most twice in the film, and only when it literally is the thing being said (`chat` for a chat, `file` for a document; never `chat` for "voiceovers"). Never present one as the product.
- `*word*` or `*several words*` takes the accent colour. At most one place per statement, on the words that carry the meaning.
- Any picture may be a cut-out of a larger one: `"site/2.jpg#120,80,600,400"` means x, y, width, height, counted as if the picture were 1280 wide. Page photos nearly always need this: cut the one card, chart or panel that proves the label, with a little room around it. The logo can be cut the same way.
- `when` on an item: the words in the narration at which it appears, for example `when: "trang ghi chú"`. Give it to every item of the scene or to none; without it the items are spread evenly.
- Captions: `command`, `pile`, `wall` and `list` show the narration at the bottom. Give `captions`: one string per sentence spoken in that scene, copied word for word, with `|` between phrases of 2 to 6 words. Never cut inside a compound word or a name, never end a phrase on a weak word. In `words`, `copies` and `end` the big words carry the line, so there are none; add `captions` there only when the voice says something the big words do not. A sentence the big words already say gets no caption even if you list it.
- The kit stops with a plain message when a picture is missing, a scene is too short, or a caption does not match. Fix what it names.

## Directing
- 5 to 9 scenes. Problem first (`words`, `copies`), then the product enters (`command` or `wall`), then proof (`pile`, `list`), then `end`. Use `wall` once: it is the peak. Never the same type twice in a row, except `words`.
- Big words are 2 to 7 words and must be true to the narration. Labels are 1 to 3 words. Say what the viewer gets.
- Never invent a number, feature, customer or screen. A command in `command` must be one the person or the product page gives; otherwise type a request the viewer would really write.
- Pictures: choose ones with a clear shape at small size. Mix light and dark. Do not use two nearly identical screens side by side. For `list`, the important part should be at the top left, because the picture is cut to fit.

## Sound
Read effects.md. The useful moments: each `pile` item lands, the button in `command` (about 60% into the scene), the flight in `wall` (0.3 to 1 s after it starts), the logo in `end`. At most one sound per moment, soft.
