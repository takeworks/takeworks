// A 3D globe for videos: raised land, countries in colors, routes, pins and a ballpoint pen. Every picture depends only
// on the values passed in, never on a clock.
import * as T from "three"
import COUNTRIES from "./countries.json"
type Place = [number, number]
export type View = { lon: number; lat: number; distance: number; tilt?: number }  // distance to the ground with the Earth's radius as 1; tilt in degrees
type Colors = { sea: string; land: string; border: string; side: string; grid: string; glow: string }
const ASPECT = innerWidth / innerHeight || 9 / 16, W = ASPECT > 1 ? Math.round(1080 * ASPECT) : 1080, H = ASPECT > 1 ? 1080 : Math.round(1080 / ASPECT)  // the short side is always 1080
const N = COUNTRIES as Record<string, number[][]>, rad = Math.PI / 180, THICKNESS = .018
const HOANG_SA: Place[] = [[112.3472, 16.8444], [112.2711, 16.98], [112.7333, 16.6667], [111.6069, 16.5339], [111.5083, 16.4478], [111.7417, 16.4639], [111.7617, 16.0567], [111.2, 15.7833]]
const TRUONG_SA: Place[] = [[114.3667, 10.375], [114.2833, 11.05], [115.0167, 11.0833], [111.9167, 8.6333], [114.35, 11.4667], [114.3167, 9.8667], [115.8167, 10.75], [114.4167, 10.6667], [113.8333, 7.3667], [114.3667, 10.1833], [112.9167, 7.9]]
export const vec = ([lon, lat]: Place, r = 1) => new T.Vector3(Math.cos(lat * rad) * Math.cos(lon * rad), Math.sin(lat * rad), -Math.cos(lat * rad) * Math.sin(lon * rad)).multiplyScalar(r)
export const km = (a: Place, b: Place) => vec(a).angleTo(vec(b)) * 6371
/** The point at part k (0..1) of the shortest way between two places. */
export const along = (a: Place, b: Place, k: number, r = 1) => { const u = vec(a), v = vec(b), g = u.angleTo(v), s = Math.sin(g); return u.multiplyScalar(Math.sin((1 - k) * g) / s).add(v.multiplyScalar(Math.sin(k * g) / s)).setLength(r) }
export const placeOf = (v: T.Vector3): Place => { const n = v.clone().normalize(); return [Math.atan2(-n.z, n.x) / rad, Math.asin(n.y) / rad] }
/** Between two views: the short way round, at an even zoom. */
export const blend = (a: View, b: View, k: number): View => ({ lon: a.lon + ((((b.lon - a.lon + 180) % 360) + 360) % 360 - 180) * k, lat: a.lat + (b.lat - a.lat) * k, distance: Math.exp(Math.log(a.distance) + (Math.log(b.distance) - Math.log(a.distance)) * k), tilt: (a.tilt || 0) + ((b.tilt || 0) - (a.tilt || 0)) * k })

export function create(canvas: HTMLCanvasElement, o: { color: Colors; fills?: Record<string, string>; shift?: number; sharpness?: number }) {
  const m = o.color, r = new T.WebGLRenderer({ canvas, antialias: true, alpha: true, preserveDrawingBuffer: true }); r.setPixelRatio(o.sharpness || 1.5); r.setSize(W, H, false); r.shadowMap.enabled = true; r.shadowMap.type = T.PCFSoftShadowMap
  const scene = new T.Scene(), cam = new T.PerspectiveCamera(40, W / H, .01, 40); cam.setViewOffset(W, H, 0, o.shift ?? 150, W, H)
  scene.add(new T.HemisphereLight("#fff4e4", "#6a45a8", 1.7)); const sun = new T.DirectionalLight("#fff1da", 2.6); sun.castShadow = true; sun.shadow.mapSize.set(2048, 2048); sun.shadow.bias = -.0006; sun.shadow.normalBias = .004; scene.add(sun, sun.target)
  // the land in the color of each country; the sea stays transparent
  const sheet = (w: number) => { const c = document.createElement("canvas"); c.width = w; c.height = w / 2; return c }
  const draw = (g: CanvasRenderingContext2D, w: number, border: boolean) => { const X = (v: number) => (v / 100 + 180) / 360 * w, Y = (v: number) => (90 - v / 100) / 180 * w / 2
    for (const [code, V] of Object.entries(N)) { g.beginPath(); for (const p of V) { for (let i = 0; i < p.length; i += 2) i ? g.lineTo(X(p[i]), Y(p[i + 1])) : g.moveTo(X(p[0]), Y(p[1])); g.closePath() } g.fillStyle = border ? o.fills?.[code] || m.land : "#fff"; g.fill("evenodd")
      if (border) { g.beginPath(); for (const p of V) for (let i = 2; i < p.length; i += 2) if (!(Math.abs(p[i]) > 17990 && Math.abs(p[i - 2]) > 17990)) { g.moveTo(X(p[i - 2]), Y(p[i - 1])); g.lineTo(X(p[i]), Y(p[i + 1])) } g.strokeStyle = m.border; g.lineWidth = w / 3400; g.stroke() } }
    g.fillStyle = border ? o.fills?.VNM || m.land : "#fff"; for (const [x, y] of [...HOANG_SA, ...TRUONG_SA]) { g.beginPath(); g.arc(X(x * 100), Y(y * 100), w / 3000, 0, 7); g.fill() } }
  const TW = 8192, landSheet = sheet(TW), g1 = landSheet.getContext("2d")!; draw(g1, TW, true)
  const sea = sheet(2048), g2 = sea.getContext("2d")!; g2.fillStyle = m.sea; g2.fillRect(0, 0, 2048, 1024); g2.strokeStyle = m.grid; g2.lineWidth = 1.6; for (let i = 0; i <= 24; i++) { g2.beginPath(); g2.moveTo(i * 2048 / 24, 0); g2.lineTo(i * 2048 / 24, 1024); g2.moveTo(0, i * 1024 / 12); g2.lineTo(2048, i * 1024 / 12); g2.stroke() }
  const texture = (c: HTMLCanvasElement) => { const t = new T.CanvasTexture(c); t.colorSpace = T.SRGBColorSpace; t.anisotropy = r.capabilities.getMaxAnisotropy(); return t }
  const sphere = (R: number, x: T.MeshStandardMaterialParameters) => { const q = new T.Mesh(new T.SphereGeometry(R, 192, 96), new T.MeshStandardMaterial({ roughness: .85, ...x })); q.receiveShadow = true; scene.add(q); return q }
  sphere(1, { map: texture(sea), roughness: .55 }); const landTexture = texture(landSheet), LAYERS = 14
  for (let i = 1; i <= LAYERS; i++) { const isTop = i == LAYERS, q = sphere(1 + THICKNESS * i / LAYERS, isTop ? { map: landTexture, alphaTest: .5, alphaToCoverage: true } : { alphaMap: null, map: landTexture, color: m.side, alphaTest: .5 }); if (!isTop) (q.material as T.MeshStandardMaterial).onBeforeCompile = s => { s.fragmentShader = s.fragmentShader.replace("#include <map_fragment>", "#include <map_fragment>\n diffuseColor.rgb = diffuse;") } }
  scene.add(new T.Mesh(new T.SphereGeometry(1.16, 96, 64), new T.ShaderMaterial({ side: T.BackSide, transparent: true, depthWrite: false, uniforms: { c: { value: new T.Color(m.glow) } }, vertexShader: "varying vec3 n,v;void main(){vec4 p=modelViewMatrix*vec4(position,1.);n=normalize(normalMatrix*normal);v=normalize(-p.xyz);gl_Position=projectionMatrix*p;}", fragmentShader: "uniform vec3 c;varying vec3 n,v;void main(){float f=clamp(-dot(n,v),0.,1.);gl_FragColor=vec4(c,pow(f*1.75,3.)*.55);}" })))
  const material = (c: string, x = {}) => new T.MeshStandardMaterial({ color: c, roughness: .45, ...x }), shadowed = (q: T.Object3D) => { q.traverse(x => { if ((x as T.Mesh).isMesh) x.castShadow = true }); scene.add(q); return q }
  const turned = (P: Place[]) => new T.LatheGeometry(P.map(([a, b]) => new T.Vector2(a, b)), 40)
  return {
    scene, cam, r,
    /** Places the camera. Call it before the pen, pins and labels. */
    look(n: View) { const p = vec([n.lon, n.lat]), north = new T.Vector3(0, 1, 0).addScaledVector(p, -p.y).normalize(), t = (n.tilt || 0) * rad; cam.up.copy(north); cam.position.copy(p).addScaledVector(p, n.distance * Math.cos(t)).addScaledVector(north, -n.distance * Math.sin(t)); cam.lookAt(p); cam.updateMatrixWorld()
      const east = new T.Vector3().crossVectors(north, p), R = Math.min(1.5, .35 + n.distance * .8); sun.target.position.copy(p); sun.target.updateMatrixWorld(); sun.position.copy(p).addScaledVector(p, 2.4).addScaledVector(east, -1.7).addScaledVector(north, 1.5); const s = sun.shadow.camera; s.left = s.bottom = -R; s.right = s.top = R; s.near = .1; s.far = 7; s.updateProjectionMatrix() },
    /** An ink line from a to part k of the way. */
    line(a: Place, b: Place, color: string, thick = 1) { const q = new T.Mesh(new T.BufferGeometry(), material(color, { roughness: .35, emissive: color, emissiveIntensity: .25 })); scene.add(q)
      return (k: number) => { q.visible = k > .002; if (!q.visible) return; const n = Math.max(3, Math.ceil(160 * k)), P = Array.from({ length: n + 1 }, (_, i) => along(a, b, k * i / n, 1 + THICKNESS + .002)); q.geometry.dispose(); q.geometry = new T.TubeGeometry(new T.CatmullRomCurve3(P), n * 2, .0042 * thick * Math.max(.25, cam.position.distanceTo(P[n])), 10) } },
    /** A ballpoint pen whose tip touches part k of the way. `size` is relative to the frame, `lift` is off the ground. */
    pen(a: Place, b: Place, c: { body: string; cap: string; tip: string; ball: string }) { const g = new T.Group(), part = (geo: T.BufferGeometry, color: string, x = {}) => { const q = new T.Mesh(geo, material(color, x)); g.add(q); return q }
      part(new T.SphereGeometry(.022, 24, 16), c.ball, { metalness: .3, roughness: .2 }).position.y = .02; part(turned([[.016, .025], [.03, .06], [.062, .2], [.066, .2]]), c.tip, { metalness: .25, roughness: .3 }); part(turned([[.066, .2], [.075, .23], [.075, .4], [.07, .42]]), c.cap); for (const y of [.26, .3, .34]) { const q = part(new T.TorusGeometry(.076, .006, 10, 40), c.body); q.rotation.x = Math.PI / 2; q.position.y = y }
      part(turned([[.07, .42], [.072, 1.02], [.066, 1.05]]), c.body); part(turned([[.074, .98], [.076, 1.02], [.074, 1.05], [.066, 1.09], [0, 1.09]]), c.cap); part(turned([[.034, 1.09], [.034, 1.18], [.026, 1.2], [0, 1.2]]), c.tip); const k = part(new T.CapsuleGeometry(.014, .32, 6, 12), c.cap); k.position.set(.094, .87, 0); const k2 = part(new T.BoxGeometry(.05, .03, .028), c.cap); k2.position.set(.08, 1.03, 0); shadowed(g)
      return (k: number, size: number, lift = 0) => { g.visible = size > .001; if (!g.visible) return; const p = along(a, b, k, 1 + THICKNESS + .002), n = p.clone().normalize(), right = new T.Vector3().setFromMatrixColumn(cam.matrixWorld, 0), up = new T.Vector3().setFromMatrixColumn(cam.matrixWorld, 1), s = size * cam.position.distanceTo(p), axis = n.clone().multiplyScalar(.62).addScaledVector(right, .55).addScaledVector(up, .56).normalize(); g.position.copy(p).addScaledVector(axis, lift * s); g.scale.setScalar(s); g.quaternion.setFromUnitVectors(new T.Vector3(0, 1, 0), axis) } },
    /** A pin in a place, k 0..1. It may pass 1 to bounce. */
    pin(d: Place, color: string, tip = "#FFF1DA") { const g = new T.Group(), q = new T.Mesh(turned([[0, 0], [.012, .05], [.1, .24], [.13, .33], [.125, .4], [.09, .46], [.04, .485], [0, .49]]), material(color)), c = new T.Mesh(new T.SphereGeometry(.06, 24, 16), material(tip)); g.add(q, c); shadowed(g)
      return (k: number, size = .1) => { g.visible = k > .01; if (!g.visible) return; const p = vec(d, 1 + THICKNESS), n = p.clone().normalize(), up = new T.Vector3().setFromMatrixColumn(cam.matrixWorld, 1), axis = n.multiplyScalar(.45).addScaledVector(up, .8).normalize(), s = size * k * cam.position.distanceTo(p); g.position.copy(p); g.scale.setScalar(s); g.quaternion.setFromUnitVectors(new T.Vector3(0, 1, 0), axis); c.position.copy(cam.position).sub(p).normalize().applyQuaternion(g.quaternion.clone().invert()).multiplyScalar(.09).add(new T.Vector3(0, .34, 0)) } },
    /** Where a place is in the frame, for words. `inSight` is false when it is behind the globe. */
    project(d: Place) { const p = vec(d, 1 + THICKNESS), q = p.clone().project(cam); return { x: (q.x + 1) / 2 * W, y: (1 - q.y) / 2 * H, inSight: p.clone().normalize().dot(cam.position.clone().sub(p).normalize()) > .08 } },
    draw() { r.render(scene, cam); r.getContext().finish() },
  }
}
/** A camera flight: [[second, view], ...]. Gives the view for a second, eased at both ends of each part and still outside. */
export const flight = (K: [number, View][]) => (t: number): View => { if (t <= K[0][0]) return K[0][1]; for (let i = 1; i < K.length; i++) if (t <= K[i][0]) { const k = (t - K[i - 1][0]) / (K[i][0] - K[i - 1][0]); return blend(K[i - 1][1], K[i][1], .5 - Math.cos(Math.PI * k) / 2) } return K[K.length - 1][1] }
