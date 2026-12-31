import { useEffect, useState } from "react"
import { send } from "./store"
import { decimals } from "./i18n"

export interface Storage { videos: number; library: number; free: number; largest: { id: string; name: string; bytes: number }[] }
/** undefined: still measuring. null: could not measure. */
export function useStorage() {
  const [d, set] = useState<Storage | null | undefined>(undefined)
  useEffect(() => { let here = true; send<Storage>("storage").then((x) => { if (here) set(x?.largest ? x : null) }, () => { if (here) set(null) }); return () => { here = false } }, [])
  return d
}
export const showFolder = (show: "videos" | "library") => void send("storage", { show }).catch(() => {})
export const size = (b: number) => (b >= 995e6 ? `${decimals(b / 1e9)} GB` : `${Math.round(b / 1e6)} MB`)
