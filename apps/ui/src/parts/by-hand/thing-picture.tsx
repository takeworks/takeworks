// The thing itself, small, at the head of its row. A person recognises a picture, not a number. The hint shows a copy of it that is bigger, see lib/tooltips.ts
import { useMemo, useState, type CSSProperties } from "react"
import type { ThingPicture } from "@/lib/things"
import { Icon, type IconName } from "../icon"

/** Only what belongs to the video: the page was drawn by an agent. */
function fileOf(video: string, src: string) {
  if (/^data:image\//.test(src)) return src
  try { const home = `${location.origin}/p/${video}/web/`, url = new URL(src, home).href; return url.startsWith(home) ? url : undefined } catch { return undefined }
}

/** `still`: a whole picture to show instead, for what cannot be taken out of the page. */
export function ThingTile({ video, picture, still, icon }: { video: string; picture?: ThingPicture; still?: string; icon: IconName }) {
  const src = useMemo(() => (picture ? ("svg" in picture ? `data:image/svg+xml,${encodeURIComponent(picture.svg)}` : fileOf(video, picture.src)) : still), [picture, still, video]), [broken, setBroken] = useState<string>()
  if (!src || src === broken) return <Icon n={icon} />
  const crop = picture && "svg" in picture ? picture : undefined
  if (!crop) return <span className="heTile"><img src={src} alt="" draggable={false} onError={() => setBroken(src)} /></span>
  const [x, y, w, h] = crop.crop
  return <span className="heTile" data-crop="" style={{ "--w": w, "--h": h, "--most": Math.max(w, h) } as CSSProperties}><img src={src} alt="" draggable={false} width={crop.frame[0]} height={crop.frame[1]} style={{ "--x": `${-x - w / 2}px`, "--y": `${-y - h / 2}px` } as CSSProperties} onError={() => setBroken(src)} /></span>
}
