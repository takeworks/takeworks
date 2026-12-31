# Satellite globe (ready to use, no network)

Use when the narration mentions a PLACE: where it is, how far, which part of an island, from where to where. Scenes about people, plants or mechanisms are drawn as usual.

```html
<script src="kit/globe.js"></script><script src="kit/satellite.js"></script>   <!-- two very large files: do NOT open them -->
<canvas id="globe" style="position:absolute;inset:0;width:100vw;height:100vh"></canvas>   <!-- ONE shared canvas under every scene -->
<script>(async()=>{
  await document.fonts.ready
  const c = await Globe.createSatellite(document.getElementById('globe'), SATELLITE)          // call once only
  const flight = Globe.flight([[0,{lon:105,lat:14,distance:4.1}], [4,{lon:109.12,lat:15.381,distance:.0022,tilt:20}]])  // [second, view]
  const PARTS = [[0,9.4],[52,66]]                                                    // the stretches that use the globe
  const draw = () => { const t = tl.time(), shown = PARTS.some(([a,b])=>t>=a&&t<b); globe.style.visibility = shown?'visible':'hidden'; if(!shown) return
    c.look(flight(t)); /* place words and overlays here */ c.draw() }
  const tl = Motion.timeline({paused:true, onUpdate:draw});  /* ... */  tl.time(.01); draw(); window.__timelines = {stage:tl}   // assign AFTER everything is ready
})()</script>
```

- `distance` is the distance to the ground, with Earth's radius = 1. The frame shows about `distance * 2610` km across. Whole Earth: 4.1. All of Vietnam: 0.8. `tilt` tilts 0 to 45 degrees, only once you are low.
- `c.project([lon,lat])` returns `{x,y,inSight}` in frame pixels. Call it after `c.look`. Use it to place words and dots and to draw lines or areas as SVG on top: project each point and join them, so the drawing sticks to the ground while the camera flies.
- `c.outline('VNM', '#FFB03A', 7)` returns a function that takes an opacity 0..1 and outlines the whole country, including Hoàng Sa and Trường Sa. Fade it out when `distance` is below 0.2.
- Whenever the whole of Vietnam is visible, the words "Hoàng Sa" at [112.2,17.4] and "Trường Sa" at [114,7.4] must be there.
- The camera always moves a little. Fly between places without cutting. Never go closer than the limit given below.
- A satellite scene is still an element with class="clip" and data-label like any other, with a transparent background so the canvas shows. Drawn SVG scenes have a solid background that covers the canvas.
- Flying from the whole Earth to a place takes at least 5 seconds: about 1 second of the whole Earth, 2 to the country, 2 to the place. Faster than that and people do not know where they are.
- REQUIRED in every satellite scene, 22 px, y about 1470, x 70 to 920, this source line: "Ảnh: NASA Blue Marble. EOxCloudless 2016, EOX IT Services GmbH, CC BY 4.0 (có dữ liệu Copernicus Sentinel 2016 đã chỉnh sửa)". In an English video: "Imagery: NASA Blue Marble. EOxCloudless 2016, EOX IT Services GmbH, CC BY 4.0 (contains modified Copernicus Sentinel data 2016)". Copy it exactly, numbers included: it is a licence condition and does not count as a number on screen.
- Use only the coordinates given below. Do not recall or guess others.
