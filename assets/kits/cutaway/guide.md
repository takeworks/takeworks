# 3D cut-away solids (ready to use, no network)

Use when the narration explains a MECHANISM in the ground or under water, or compares two amounts. For places, use the satellite globe. Never lay flat cartoon drawings over either kind of scene.

```html
<script src="kit/cutaway.js"></script>   <!-- large file, do NOT open it -->
<canvas id="c3"></canvas>                      <!-- ONE canvas the size of the frame for every 3D scene -->
<script>const L = Cutaway.create(c3), P = Cutaway.createScenes(L)   // call once
L.draw(t, marks, camera)   // t and every mark are SECONDS of the whole film, taken from the word times of the narration</script>
```

`camera = {turn, down, distance, y}`: turn angle, downward angle (degrees), distance, height of the point looked at. The whole block: distance 11.5 to 12.5. Close on a plant: 5 to 7. Lower `y` to push the picture up, away from the captions.

| Scene | Marks |
| --- | --- |
| `L.draw` garden bed | `soil` soil is spread, `tamp` three tamping blows, `sand1` sand cover, `plant` planting, `pull` pulling up, `sand2` new sand, `replant` planting again |
| added to the bed | `water` water soaks in, `rain` [from, to] rain, `fall` plant falls, `creep` roots creep sideways, `mixed` [from, to] soil and sand mix, `plough` [from, to] plough, `deep` roots go deep |
| `P.hill.draw` | `hill` digging a hillside, `pit` excavator digs a pit |
| `P.well.draw` | `drill` drilling starts, `lower` water drops, `end` the rig is pulled out |
| `P.sea.draw` | `suck` sand dredging starts, `start` starting sand pile 0..1, `speed` filling speed |
| `P.compare.draw` | `a`, `b`: two piles of bulbs fall (63 and 42, fixed in the code) |

- Something already done gets a negative mark (for example -80); something that has not happened gets 9000.
- Everything on screen starts exactly when the narration reaches that word.
- Place labels with `L.project(x, y, L.S/2)`, called after `draw`. Labels only say what the captions do not, and stay out of y 1240 to 1500.
- Always keep one line saying this is an illustration and not to scale, in the language of the video (Vietnamese: "Mô hình minh hoạ, không theo tỉ lệ"), inside the safe area (y 212 to 1520), not right at the bottom or top.

## Build new scenes from the solids

For a topic other than garlic do not reuse the garden bed: assemble your own scene. `const {T, Layer, smooth, bounce, random, noise, grainy} = Cutaway` (`T` is all of three.js).

- `new Layer(material)` is a thick layer in the cut-away block, `L.R` = 3.1 wide (x), `L.S` = 2.3 deep (z), front cut at z = L.S/2. Every frame call `layer.shape((x,z)=>bottom, (x,z)=>top)`: two height functions; change them with the seconds and the layer rises, sinks or dents. Add `layer.m` to the scene. When two layers touch, bottom of the upper = top of the lower minus .002. A layer inside another one (ground water in soil) needs a material with `polygonOffset:true, polygonOffsetFactor:-2, polygonOffsetUnits:-4`.
- Grainy materials: `L.mSoil` red soil, `L.mGround` dark gravel, `L.mSand` light sand, `P.mSeaSand` sea sand, `P.grass` grass, `L.metal` metal, `L.paint` yellow paint. Your own: `grainy(base colour, [[grain colour, count, small size, large size], ...])` used as `map`. `P.M(colour, {...})` is a plain colour.
- `P.stage()` returns a new scene with sun, shadows and sky. `P.shoot(scene, camera)` places the camera and renders, called last in every frame.
- `P.box(width, height, depth, material, x, y, z)` a box; `P.shadowed(group)` turns shadows on; `P.between(object, a, b)` stands an object from point a to b; `P.grains(scene, n, geometry, material)` n identical grains (place each with `setMatrixAt`, remember `instanceMatrix.needsUpdate = true`).
- `smooth(a,b,x)` smooth 0..1, `bounce(x)` bouncy 0..1, `random(i)` fixed pseudo-random number, `noise(x,y)` bumps 0..1.
- Compute every position directly from `t`, never add up from frame to frame: the camera jumps to any second. Create geometry and materials ONCE, outside the draw function.
- Keep a scene under about 3000 grains. Make the block a little larger than the frame so no empty ground shows at the sides, or step well back to show the whole block.

A complete scene (a tank filling, a ball floating up):

```js
const tank = (() => {
  const c = P.stage(), floor = new Layer(L.mGround), water = new Layer(new T.MeshPhysicalMaterial({color:'#2f9fdc', roughness:.12, clearcoat:1, transparent:true, opacity:.6})); c.add(floor.m, water.m)
  const ball = P.shadowed(new T.Mesh(new T.SphereGeometry(.22, 40, 24), P.M('#e8743b', {roughness:.4}))); c.add(ball)
  return (t, camera) => {
    const level = -1 + 1.4 * smooth(3, 6, t), surface = (x, z) => level + Math.sin(x*5 + t*2) * .02
    floor.shape(() => -4.6, (x, z) => -1.2 + (noise(x*2, z*2) - .5) * .2)
    water.shape((x, z) => -1.198 + (noise(x*2, z*2) - .5) * .2, surface)
    ball.position.set(0, surface(0, .8) + .08, .8)
    P.shoot(c, camera)
  }
})()
```

Page frame: one `<canvas id="c3">` at the bottom, the page background a dark gradient, one empty `Motion.timeline` as long as the film whose `onUpdate` calls the draw function of the current scene. The `.clip` elements hold only labels and the source line, with transparent backgrounds. Scene changes are straight cuts.
- Put the code inside `(async()=>{ ... })()`. Never name an outermost variable `top`, `name`, `status`, `parent`, `self`, `window` or `location`: they clash with the browser and none of the code runs.
