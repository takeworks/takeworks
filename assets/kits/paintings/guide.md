# Motivational video: classic paintings and words that appear one by one

The kit already handles the ground, soft-edged paintings, the slow camera, dust, film grain, fonts, and showing each word when the voice reaches it. You do only the director's three jobs: choose a painting for each part, cut the narration into word screens, choose which words are emphasised. Do NOT draw anything or write your own CSS or animation unless the person asks for something the kit does not have.

The complete index.html (the example is in Vietnamese; set `lang` and all words to the language of the video):

```html
<!doctype html><html lang="vi"><meta charset="utf-8"><body>
<script src="kit/motion.js"></script><script src="kit/paintings/narration.js"></script><script src="kit/paintings/paintings.js"></script>
<script>
Paintings.show({
  color: "red",                     // color of the whole video: red (dark), bronze (brown), plum, grey (warm)
  heading: "nó sẽ vô lý nếu bạn thất bại.",   // small line that stays at the top, at most 8 words, the main idea of the narration
  channel: "",                        // channel name, ONLY when the person gave one
  scenes: [
    { sentence: 0, painting: "sower", name: "Người gieo hạt" },
    { sentence: 2, painting: "night-candle", name: "Một mình trong đêm", area: [.55, .3, .7] },
  ],
  words: [
    "hãy làm *nhiều* tới mức | nếu bạn **thất bại**",
    "!thì mới là | chuyện *vô lý*",
  ],
  drop: [                           // the drop: one painting per beat, the last one stays to the end
    "burning-city", { painting: "sower", area: [.45, .12, .45] }, "carpenter", "sailing-out", "stormy-wilds", "old-writer", "falling-rocket", "children-playing", "wanderer",
  ],
  closing: "cứ tiếp tục đi."            // words that stay when the voice ends; they must be in the narration
})
</script></body></html>
```

- `sentence`: number of the sentence in narration.json, counting from 0. The scene starts with that sentence.
- `area: [x, y, width]` (optional): where to look and how close, as fractions of the painting. Width .6 is a close-up; without it you see the full width, upper part. Use it to come back to a painting and see it quite differently.
- `ground`: the name of another painting used as a blurred ground (optional).
- `words`: copy EVERY word of the narration, exactly and in order. `|` breaks the line (at most 2 lines), `**bold**`, `*large glowing italics*`, a leading `!` makes a large-word screen. The machine reports any wrong or missing word.

## Cutting the words
- 2 to 8 words a screen, one complete thought, never across two sentences. Split long sentences where the reader breathes. Never end a line on a weak word (Vietnamese "và", "là", "của", "thì", "để"; English "and", "the", "of", "to").
- At most one emphasis per screen, one to three words, on the word that carries the meaning. Italics for feeling or surprise, bold for events, names, numbers. Italics on at most three screens in ten, and at least four in ten left plain: when everything is emphasised nothing stands out.
- Large-word screens are only for three to six key sentences, usually the opening, the turn and the last line. At most 7 words.

## The beat
- The kit does this by itself: scenes cut on the beat nearest that sentence, pictures bounce slightly with the drum, the last sentence appears on near black when the music stops, then a flash and the drop. You do not count seconds.
- The last sentence should be a large-word screen.
- The drop (`drop`): `pace.hits` in kit/paintings/narration.js is the number of beats; give exactly that many paintings plus one closing one. It retells the whole story very fast in paintings: dark to light, fallen to standing. Neighbours differ clearly in size and colour; mix close-ups (`area` width .4 to .55) with wide views. The closing words sit around y=1180, so faces in the closing painting must be above that. A closing painting that is bright, open and not used in `scenes` is best. If `pace.hits` is 0 or there is no `pace`, leave `drop` out.

## Choosing paintings
- 5 to 8 scenes of 5 to 12 seconds each. Change the painting when the IDEA changes, not in the middle of a sentence.
- The painting must fit the meaning: see the "fits" column. The opening and the turn should have a person with a clear face or figure. The end should be brighter and more open than the start.
- Use a painting at most twice, the second time with a very different `area`. Two neighbours are never the same kind (two landscapes in a row are dull).
- Never claim a painting shows what it does not. Do not write its title on screen.
- Open a few pictures in kit/paintings/pictures/ before you choose.
