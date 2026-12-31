// A film that keeps up with the sound being heard. The main row and the clips over it use the same one.
import { FPS } from "@/lib/timeline"

/** Seconds a film may be away from the sound before it is moved, and before its speed is changed a little. */
const JUMP = 0.25, DRIFT = 0.035

export class Film {
  /** where it should be, in seconds of the file */ private want = 0
  readonly box = document.createElement("video")
  constructor(private readonly changed: () => void) {
    this.box.muted = true; this.box.playsInline = true; this.box.preload = "auto"; this.box.disablePictureInPicture = true
    for (const e of ["loadeddata", "seeked"]) this.box.addEventListener(e, () => this.arrived())
  }
  private arrived() { if (this.box.paused && Math.abs(this.box.currentTime - this.want) > 0.5 / FPS) this.seek(); this.changed() }
  /** One jump at a time: the next one starts when this one has arrived. */
  private seek() { if (this.box.readyState > 0 && !this.box.seeking) this.box.currentTime = this.want }
  load(url: string) { this.box.src = url; this.box.load() }
  /** Stands still at this picture of the file. */
  stand(picture: number) {
    this.want = (picture + 0.5) / FPS
    if (!this.box.paused) this.box.pause()
    if (Math.abs(this.box.currentTime - this.want) > 0.4 / FPS) this.seek()
  }
  /** Runs with the sound, which is at this second of the file. `speed`: how fast the film goes to keep up. */
  run(second: number, speed = 1) {
    this.want = second
    const off = this.box.currentTime - second
    if (this.box.paused) { if (Math.abs(off) > (1.5 * speed) / FPS) this.seek(); this.box.playbackRate = speed; this.box.play().catch(() => {}); return }
    if (Math.abs(off) > JUMP * Math.max(1, speed)) return this.seek()
    const late = -off / speed // the sound starts a moment after the film, so at first there is more to make up for
    this.box.playbackRate = speed * (Math.abs(late) > DRIFT ? 1 + Math.sign(late) * Math.min(0.3, Math.max(0.06, Math.abs(late) * 1.5)) : 1)
  }
  get isReady() { return this.box.readyState >= 2 && !this.box.seeking }
  empty() { this.box.pause(); this.box.removeAttribute("src"); this.box.load() }
}
