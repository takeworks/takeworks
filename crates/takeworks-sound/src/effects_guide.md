# Sound effects

The app has the sounds below. Place them with exactly one JSON block at the end of index.html:

<script type="application/json" id="sound-effects">
[
  {"t": 3.42, "name": "stone-drop", "volume": 0.6},
  {"t": 8.1, "until": 14.6, "name": "earthquake", "volume": 0.5}
]
</script>

- t: the second the viewer SEES the hit, taken from your timeline. The app lines the peak of the sound up with it. Only for riser, t is when the tension peaks.
- Beds (marked in the Bed column) must have "until", the end second: the app loops them and fades both ends.
- volume: loudness, 0.1 to 1. Hits are usually 0.4 to 0.7, small accents 0.25 to 0.4, beds 0.3 to 0.6. The voice must always be clearest.

Choosing sounds
- Only where the thing REALLY happens on screen, in the right material: stone for stone, water for water. If nothing fits, stay silent rather than use something close.
- One to three sounds a scene, some scenes with none. Silence before a big hit makes it stronger. Not on every word that appears or every scene change.
- A scene in a place with its own sound (sea, wind, a machine, shaking ground) gets one very quiet bed. Never two beds at once.
- Use a sound at most four times in a video, unless the thing itself repeats (heartbeat, footsteps).
- If you move a picture in time, move its sound too.

| Name | Fits | Group | Bed | Length (seconds) |
|---|---|---|---|---|
