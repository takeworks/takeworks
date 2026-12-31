// The small moving mark beside work in progress. Each piece of work gets another one, never the same twice in a row.
import { THINKING_VARIANTS, ThinkingMark, type ThinkingIndicatorVariant } from "@/components/ui/knowns/thinking-state/thinking-indicator"
import { ShimmerText } from "@/components/ui/knowns/text-animation/shimmer-text"
import { $t } from "@/lib/i18n"

const given = new Map<string, number>()
let last = Math.floor(Math.random() * THINKING_VARIANTS.length)
/** The same work keeps its number for as long as the app is open, however often it is drawn. */
function turn(key: string) {
  if (!given.has(key)) { last += 1 + Math.floor(Math.random() * (THINKING_VARIANTS.length - 1)); given.set(key, last) }
  return given.get(key)!
}
export const glyphOf = (key: string): ThinkingIndicatorVariant => THINKING_VARIANTS[turn(key) % THINKING_VARIANTS.length]

/** What to say when the agent has not named the work yet. */
export const thinkingWords = (key: string) => [$t`Thinking`, $t`Working`, $t`Looking it over`, $t`Putting it together`][turn(key) % 4]

export const ThinkingGlyph = ({ id, size = 14 }: { id: string; size?: number }) => <ThinkingMark variant={glyphOf(id)} tone="neutral" size={size} />
export const Shimmer = ({ text }: { text: string }) => <ShimmerText text={text} active variant="sweep" />
