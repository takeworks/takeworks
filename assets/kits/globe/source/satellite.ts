// A globe of satellite pictures: the whole Earth by NASA, with sharper tiles fading in on the way down. The source of the
// pictures has to be named on screen.
import * as T from "three"
import COUNTRIES from "./countries.json"
import { vec, type View } from "./globe"
type Place = [number, number]; type Tile = { name: string; x: number; y: number; w: number; h: number; picture: string; soft?: number }
const ASPECT = innerWidth / innerHeight || 9 / 16, W = ASPECT > 1 ? Math.round(1080 * ASPECT) : 1080, H = ASPECT > 1 ? 1080 : Math.round(1080 / ASPECT)  // the short side is always 1080
const rad = Math.PI / 180, WORLD = 65536, ACROSS = 2 * Math.tan(20 * rad) * W / H, smooth = (a: number, b: number, x: number) => { const t = Math.max(0, Math.min(1, (x - a) / (b - a))); return t * t * (3 - 2 * t) }
const lonlat = (x: number, y: number): Place => [x / WORLD * 360 - 180, Math.atan(Math.sinh(Math.PI * (1 - 2 * y / WORLD))) / rad]
const load = (s: string) => new Promise<HTMLImageElement>((d, h) => { const i = new Image(); i.onload = () => d(i); i.onerror = () => h(Error("a satellite picture did not open")); i.src = s })
export async function createSatellite(canvas: HTMLCanvasElement, o: { earth: string; tiles: Tile[]; shift?: number; sharpness?: number }) {
  const I = await Promise.all([o.earth, ...o.tiles.map(m => m.picture)].map(load)), r = new T.WebGLRenderer({ canvas, antialias: true, alpha: true, preserveDrawingBuffer: true }); r.setPixelRatio(o.sharpness || 1.5); r.setSize(W, H, false)
  const scene = new T.Scene(), cam = new T.PerspectiveCamera(40, W / H, .01, 40); cam.setViewOffset(W, H, 0, o.shift ?? 150, W, H); scene.add(new T.HemisphereLight("#fff", "#889", 2.4)); const sun = new T.DirectionalLight("#fff", 2); scene.add(sun, sun.target)
  const texture = (i: TexImageSource) => { const t = new T.Texture(i as HTMLImageElement); t.colorSpace = T.SRGBColorSpace; t.anisotropy = r.capabilities.getMaxAnisotropy(); t.needsUpdate = true; return t }
  scene.add(new T.Mesh(new T.SphereGeometry(1, 256, 128), new T.MeshBasicMaterial({ map: texture(I[0]) })))
  const M = o.tiles.map((m, i) => { const n = 40, P: number[] = [], U: number[] = [], C: number[] = []; for (let b = 0; b <= n; b++) for (let a = 0; a <= n; a++) { const v = vec(lonlat(m.x + m.w * a / n, m.y + m.h * b / n)); P.push(v.x, v.y, v.z); U.push(a / n, 1 - b / n); if (a < n && b < n) { const k = b * (n + 1) + a; C.push(k, k + n + 1, k + 1, k + 1, k + n + 1, k + n + 2) } }
    const g = new T.BufferGeometry(); g.setAttribute("position", new T.Float32BufferAttribute(P, 3)); g.setAttribute("uv", new T.Float32BufferAttribute(U, 2)); g.setIndex(C)
    const x = new T.MeshBasicMaterial({ map: texture(I[i + 1]), transparent: true, depthTest: false, depthWrite: false }); x.onBeforeCompile = s => { s.fragmentShader = s.fragmentShader.replace("#include <map_fragment>", `#include <map_fragment>\n vec2 e=smoothstep(vec2(0.),vec2(.16,${(m.soft || .16).toFixed(3)}),min(vMapUv,1.-vMapUv)); diffuseColor.a*=e.x*e.y;`) }
    const q = new T.Mesh(g, x); q.renderOrder = i + 1; scene.add(q); return { q, x, across: m.w / WORLD * 2 * Math.PI * Math.cos(lonlat(0, m.y + m.h / 2)[1] * rad) } })
  // the air: a blue rim and the night side, both fading on the way down
  const V = "varying vec3 n,v;void main(){vec4 p=modelViewMatrix*vec4(position,1.);n=normalize(normalMatrix*normal);v=normalize(-p.xyz);gl_Position=projectionMatrix*p;}", u = { k: { value: 1 } }
  const air = new T.Mesh(new T.SphereGeometry(1.002, 128, 96), new T.ShaderMaterial({ transparent: true, depthTest: false, depthWrite: false, uniforms: u, vertexShader: V, fragmentShader: "uniform float k;varying vec3 n,v;void main(){float f=pow(1.-max(dot(n,v),0.),2.6),d=smoothstep(.55,-.5,dot(n,normalize(vec3(-.55,.5,.67))));gl_FragColor=vec4(mix(vec3(.01,.02,.06),vec3(.45,.7,1.),clamp(f*1.3-d*.7,0.,1.)),max(d*.82,f*.75)*k);}" })); air.renderOrder = 50; scene.add(air)
  scene.add(new T.Mesh(new T.SphereGeometry(1.13, 96, 64), new T.ShaderMaterial({ side: T.BackSide, transparent: true, depthWrite: false, vertexShader: V, fragmentShader: "varying vec3 n,v;void main(){float f=clamp(-dot(n,v),0.,1.);gl_FragColor=vec4(.4,.66,1.,pow(f*1.9,3.)*.6);}" })))
  return { scene, cam, r,
    look(n: View) { const p = vec([n.lon, n.lat]), north = new T.Vector3(0, 1, 0).addScaledVector(p, -p.y).normalize(), t = (n.tilt || 0) * rad; cam.near = n.distance * .08; cam.far = n.distance + 3; cam.updateProjectionMatrix(); cam.up.copy(north); cam.position.copy(p).addScaledVector(p, n.distance * Math.cos(t)).addScaledVector(north, -n.distance * Math.sin(t)); cam.lookAt(p); cam.updateMatrixWorld(); sun.position.copy(p).multiplyScalar(3); sun.target.position.copy(p); sun.target.updateMatrixWorld()
      const w = n.distance * ACROSS; for (const m of M) { m.x.opacity = 1 - smooth(m.across * 1.1, m.across * 2.1, w); m.q.visible = m.x.opacity > .002 } u.k.value = smooth(.05, 1.6, n.distance) },
    /** Outlines a country with a band of even width. Gives a function that takes the opacity, 0..1. */
    outline(code: string, color: string, thick = 5) { const P = (COUNTRIES as Record<string, number[][]>)[code], A: number[] = [], B: number[] = [], S: number[] = [], C: number[] = []; let k = 0
      for (const p of P) for (let i = 2; i < p.length; i += 2) { const a = vec([p[i - 2] / 100, p[i - 1] / 100]), b = vec([p[i] / 100, p[i + 1] / 100]); for (const [q, z, s] of [[a, b, -1], [a, b, 1], [b, a, 1], [b, a, -1]] as const) { A.push(q.x, q.y, q.z); B.push(z.x, z.y, z.z); S.push(s) } C.push(k, k + 1, k + 2, k + 1, k + 3, k + 2); k += 4 }
      const g = new T.BufferGeometry(); g.setAttribute("position", new T.Float32BufferAttribute(A, 3)); g.setAttribute("other", new T.Float32BufferAttribute(B, 3)); g.setAttribute("edge", new T.Float32BufferAttribute(S, 1)); g.setIndex(C)
      const x = new T.ShaderMaterial({ transparent: true, depthTest: false, depthWrite: false, side: T.DoubleSide, uniforms: { c: { value: new T.Color(color) }, o: { value: 0 } }, vertexShader: `attribute vec3 other;attribute float edge;void main(){vec4 a=projectionMatrix*modelViewMatrix*vec4(position,1.),b=projectionMatrix*modelViewMatrix*vec4(other,1.);vec2 s=vec2(${W}.,${H}.),d=normalize((b.xy/b.w-a.xy/a.w)*s+1e-6);a.xy+=(vec2(-d.y,d.x)*edge-d*.5)*${thick.toFixed(1)}/s*a.w;gl_Position=a;}`, fragmentShader: "uniform vec3 c;uniform float o;void main(){gl_FragColor=vec4(c,o);}" })
      const q = new T.Mesh(g, x); q.renderOrder = 60; q.frustumCulled = false; scene.add(q); return (o: number) => { x.uniforms.o.value = o; q.visible = o > .002 } },
    project(d: Place) { const p = vec(d), q = p.clone().project(cam); return { x: (q.x + 1) / 2 * W, y: (1 - q.y) / 2 * H, inSight: p.dot(cam.position.clone().sub(p).normalize()) > .05 } },
    draw() { r.render(scene, cam); r.getContext().finish() } }
}
