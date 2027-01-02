// Template preview image. Templates saved from a video use real frames, built-in templates are drawn in SVG, and self-written templates show the written text itself.
import type { ReactNode } from "react"
import type { Template } from "@/lib/types"

const CAT_SHAPE = "M52 214c-6-30 4-58 22-72l-2-34 20 16c8-2 16-2 24 0l20-16-2 36c16 16 24 40 20 70 16 2 26-6 26-20 0-10-8-14-8-24 0-8 10-10 14-2 12 24 0 62-34 62H64c-8 0-11-8-12-16z"
// a face seen in profile, the two sides closing in to form a vase
const FACE = "M-10-60H42V-10c2 30-2 52 6 72 5 12 8 18 4 26-3 7-2 12 4 18l16 20c5 7-6 8-8 14-1 5 5 7 4 12-1 4-6 4-6 8s6 5 4 12c-3 9-14 6-15 18-1 16-10 24-26 32-12 6-15 40-15 108H-10z"

const DRAWINGS: Record<string, ReactNode> = {
  "paper-cut": <>
    <defs><filter id="bg" x="-20%" y="-20%" width="150%" height="150%"><feDropShadow dx="4" dy="7" stdDeviation="4" floodColor="#3b1a10" floodOpacity=".38" /></filter></defs>
    <rect width="180" height="320" fill="#f1dcba" />
    <g filter="url(#bg)" className="g1"><circle cx="118" cy="92" r="40" fill="#e8a33d" /></g>
    <g filter="url(#bg)" className="g2"><path d="M-20 196l46-30 38 18 44-38 40 26 60-24v190H-20z" fill="#dd7a50" /></g>
    <g filter="url(#bg)" className="g3"><path d="M-20 236l54-16 40 10 52-20 74 18v112H-20z" fill="#b4472f" /></g>
    <g filter="url(#bg)" className="g4"><path d={CAT_SHAPE} transform="translate(-6 34)" fill="#43232a" /></g>
    <g filter="url(#bg)" className="g5"><path d="M-20 262l60-8 58 10 50-8 60 8v80H-20z" fill="#6f2b2c" /></g>
  </>,
  "chalkboard": <>
    <defs><filter id="phase"><feTurbulence type="fractalNoise" baseFrequency=".9" numOctaves="2" result="n" /><feDisplacementMap in="SourceGraphic" in2="n" scale="2.600" /></filter></defs>
    <rect width="180" height="320" fill="#2b2b2a" /><path d="M-10 70 190 20v60L-10 140zM-10 250l200-44v36L-10 296z" fill="#fff" opacity=".035" />
    <g filter="url(#ph)" fill="none" strokeWidth="3.500" strokeLinecap="round" strokeLinejoin="round" stroke="#efece4" className="net">
      <path pathLength={1} d="M72 186c0-20-24-30-24-60a42 42 0 0 1 84 0c0 30-24 40-24 60z" /><path pathLength={1} d="M73 200h34M76 212h28M83 224h14" /><path pathLength={1} d="M80 186v-34l10-12 10 12v34" stroke="#f3c65b" />
      <path pathLength={1} d="M90 62V44M44 80 32 68M136 80l12-12M30 128H14M150 128h16" stroke="#ee9d6a" /><path pathLength={1} d="M58 118l22-22M60 134l38-38" stroke="#f3c65b" opacity=".7" />
      <path pathLength={1} d="M34 264c30-10 78-10 112-2" stroke="#e8a5a5" />
    </g>
  </>,
  "one-line": <>
    <rect width="180" height="320" fill="#f6f2ea" />
    <g fill="none" stroke="#1d1a18" strokeWidth="6" strokeLinecap="round" strokeLinejoin="round" className="net">
      <path pathLength={1} d="M-6 236h40c24 0 20-52 34-78l-4-34 18 16c7-2 15-2 22 0l18-16-3 36c16 20 14 76 4 76H88c-14 0-12-22 2-22" /><path pathLength={1} d="M126 230c24 6 40-6 36-28-2-12 12-16 24-10" />
    </g>
    <circle className="blob" cx="40" cy="212" r="14" fill="#e4532f" />
  </>,
  "case-file": <>
    <defs><radialGradient id="lamp" cx=".5" cy=".36" r=".62"><stop offset="0" stopColor="#c98d4e" /><stop offset=".55" stopColor="#6a4226" /><stop offset="1" stopColor="#22150e" /></radialGradient></defs>
    <rect width="180" height="320" fill="url(#lamp)" />
    <g fill="#f0e2c6"><path d="M24 62l58-7 6 62-58 7z" /><path d="M104 118l54 6-6 60-54-6z" /><path d="M30 198l60-3 3 58-60 3z" /></g>
    <g fill="#8b5a36"><path d="M31 69l45-5 4 40-45 6z" /><path d="M110 126l42 4-4 38-42-4z" /><path d="M36 204l49-2 2 38-49 2z" /></g>
    <g fill="#2f1c12"><circle cx="55" cy="84" r="9" /><path d="M41 107c2-16 26-19 32-4z" /><path d="M121 162l6-26 8 1-2 27z" /><path d="M46 238l14-22 8 12 6-8 8 16z" /></g>
    <g className="net" fill="none" stroke="#c23a26" strokeWidth="2.600"><path pathLength={1} d="M56 58 132 122 60 198" /></g>
    <g fill="#d9452e"><circle cx="56" cy="58" r="4.500" /><circle cx="132" cy="122" r="4.500" /><circle cx="60" cy="198" r="4.500" /></g>
  </>,
  "three-ideas": <>
    <rect width="180" height="320" fill="#ece5da" />
    <g className="three"><rect x="22" y="196" width="38" height="64" rx="8" fill="#b9ab98" /><rect x="71" y="148" width="38" height="112" rx="8" fill="#6d5f52" /><rect x="120" y="76" width="38" height="184" rx="8" fill="#e4532f" /></g>
    <path d="M14 260h152" stroke="#2a2420" strokeWidth="4" strokeLinecap="round" />
    <g fill="#2a2420"><circle cx="41" cy="182" r="6" /><circle cx="90" cy="134" r="6" /></g><path className="star" d="M139 34l5 13 14 1-11 9 4 14-12-8-12 8 4-14-11-9 14-1z" fill="#2a2420" />
  </>,
  // the phone frame with the strips other apps cover, and words kept clear of them
  "safezone": <>
    <rect width="180" height="320" fill="#211f1c" /><g fill="#4a443d"><path d="M0 0h180v35H0z" /><path d="M0 253h180v67H0z" /><path d="M154 134h26v119h-26z" /></g>
    <g fill="#8d8478"><circle cx="167" cy="154" r="7" /><circle cx="167" cy="184" r="7" /><circle cx="167" cy="214" r="7" /><rect x="14" y="270" width="92" height="7" rx="3.5" /><rect x="14" y="286" width="62" height="7" rx="3.5" /></g>
    <rect x="22" y="78" width="112" height="16" rx="4" fill="#f4efe6" /><rect x="22" y="102" width="78" height="16" rx="4" fill="#f4efe6" /><rect x="22" y="222" width="104" height="11" rx="4" fill="#f0a63a" />
  </>,
  "myth-buster": <g className="flipOver">
    <rect width="180" height="320" fill="#f0c65f" /><g fill="#2b1d2b"><path d={FACE} transform="translate(0 32)" /><path d={FACE} transform="matrix(-1 0 0 1 180 32)" /></g>
  </g>,
  "product-journey": <>
    <rect width="180" height="320" fill="#0c0c0e" />
    <g fill="#24242a"><circle cx="30" cy="40" r="1.5" /><circle cx="90" cy="40" r="1.5" /><circle cx="150" cy="40" r="1.5" /><circle cx="30" cy="110" r="1.5" /><circle cx="90" cy="110" r="1.5" /><circle cx="150" cy="110" r="1.5" /><circle cx="30" cy="180" r="1.5" /><circle cx="90" cy="180" r="1.5" /><circle cx="150" cy="180" r="1.5" /><circle cx="30" cy="250" r="1.5" /><circle cx="90" cy="250" r="1.5" /><circle cx="150" cy="250" r="1.5" /></g>
    <rect x="24" y="64" width="84" height="30" rx="15" fill="#1c1c1f" stroke="#2c2c2e" strokeWidth="2" />
    <rect x="28" y="68" width="52" height="22" rx="11" fill="#0a84ff" />
    <path d="M84 79 C126 79, 134 116, 120 148 S56 178, 66 220" fill="none" stroke="#0a84ff" strokeWidth="2.5" strokeDasharray="4 4" opacity=".7" />
    <rect x="52" y="138" width="104" height="38" rx="10" fill="#1c1c1f" stroke="#2c2c2e" strokeWidth="2" />
    <rect x="64" y="150" width="46" height="6" rx="3" fill="#f2f2f7" /><rect x="64" y="162" width="68" height="4" rx="2" fill="#8e8e93" />
    <rect x="26" y="212" width="128" height="44" rx="12" fill="#1c1c1f" stroke="#0a84ff" strokeWidth="2" />
    <rect x="40" y="226" width="62" height="6" rx="3" fill="#f2f2f7" /><rect x="40" y="238" width="90" height="5" rx="2.5" fill="#2c2c2e" /><rect x="40" y="238" width="58" height="5" rx="2.5" fill="#0a84ff" />
    <circle cx="80" cy="79" r="9" fill="#ffffff" />
  </>,
  "hype-launch": <>
    <rect width="180" height="320" fill="#0b0b10" />
    <rect x="0" y="112" width="180" height="106" fill="#ff4f1a" />
    <g stroke="#edebe4" strokeWidth="1.5" opacity=".55" fill="none"><path d="M16 28V16h12M164 28V16h-12M16 292v12h12M164 292v12h-12" /></g>
    <rect x="24" y="136" width="112" height="22" rx="4" fill="#0b0b10" />
    <rect x="24" y="168" width="84" height="22" rx="4" fill="#edebe4" />
    <circle cx="132" cy="179" r="11" fill="#2f47ff" />
    <rect x="24" y="246" width="92" height="7" rx="3.5" fill="#edebe4" opacity=".6" />
  </>,
  "product-demo": <>
    <rect width="180" height="320" fill="#f7f7f8" />
    <rect x="26" y="54" width="128" height="10" rx="5" fill="#111114" opacity=".14" />
    <rect x="52" y="72" width="76" height="16" rx="4" fill="#2e6bff" opacity=".18" />
    <rect x="58" y="77" width="64" height="6" rx="3" fill="#2e6bff" />
    <rect x="20" y="114" width="140" height="126" rx="14" fill="#ffffff" stroke="#e7e7ec" strokeWidth="2" />
    <rect x="34" y="132" width="74" height="8" rx="4" fill="#111114" />
    <rect x="34" y="150" width="112" height="24" rx="7" fill="#f7f7f8" stroke="#2e6bff" strokeWidth="1.5" />
    <rect x="44" y="159" width="54" height="6" rx="3" fill="#111114" opacity=".7" />
    <rect x="34" y="186" width="112" height="14" rx="4" fill="#f7f7f8" />
    <circle cx="44" cy="193" r="4" fill="#2e6bff" />
    <rect x="54" y="190" width="62" height="6" rx="3" fill="#8a8a94" />
    <rect x="34" y="208" width="112" height="14" rx="4" fill="#f7f7f8" />
    <circle cx="44" cy="215" r="4" fill="#2e6bff" />
    <rect x="54" y="212" width="48" height="6" rx="3" fill="#8a8a94" />
  </>,
  "motion-broll": <>
    <rect width="180" height="320" fill="#e9e7e2" />
    <rect x="20" y="42" width="140" height="86" rx="14" fill="#1c1c1f" />
    <circle cx="90" cy="76" r="16" fill="#4a4a52" /><path d="M62 128c4-20 52-20 56 0z" fill="#4a4a52" />
    <rect x="20" y="144" width="140" height="122" rx="18" fill="#ffffff" stroke="#d5d2ca" strokeWidth="2" />
    <rect x="36" y="164" width="66" height="18" rx="9" fill="#0b0b0b" />
    <rect x="48" y="170" width="42" height="6" rx="3" fill="#ffffff" />
    <rect x="36" y="196" width="108" height="10" rx="5" fill="#e9e7e2" />
    <rect x="36" y="196" width="76" height="10" rx="5" fill="#ff5a1f" />
    <rect x="36" y="218" width="108" height="8" rx="4" fill="#e9e7e2" />
    <rect x="36" y="234" width="82" height="8" rx="4" fill="#e9e7e2" />
    <path d="M116 184 l0 18 l5-5 l4 8 l3-1.5 l-4-8 l7-1z" fill="#0b0b0b" stroke="#ffffff" strokeWidth="1.2" />
  </>,
}

export function TemplatePicture({ m, i = 0 }: { m: Template; i?: number }) {
  if (m.pictures?.length) return <img src={m.pictures[i] ?? m.pictures[0]} alt="" />
  if (!m.own && DRAWINGS[m.slug]) return <svg className={`draw_ v-${m.slug}`} viewBox="0 0 180 320" preserveAspectRatio="xMidYMid slice" aria-hidden="true">{DRAWINGS[m.slug]}</svg>
  if (m.ref_frames?.length) return <img src={m.ref_frames[i] ?? m.ref_frames[0]} alt="" />
  return <span className="cardText_">{m.story || m.look || m.captions || m.rules}</span>
}
