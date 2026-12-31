// The picker uses Knowns UI's Combobox, styled with the app's colors. A long list gets a search box automatically.
import { Combobox, type ComboboxOption } from "@/components/ui/knowns/combobox"
import { $t } from "@/lib/i18n"

export type OptionRow = ComboboxOption
export function Pick({ id, name, ds, v, change, drawer }: { id?: string; name?: string; ds: OptionRow[]; v: string; change: (v: string) => void; drawer?: boolean }) {
  return <Combobox id={id} aria-label={name} options={ds} value={v} onValueChange={(x) => { if (x !== v) change(x) }} searchable={ds.length > 8} emptyText={$t`No matches`} size="lg" className={drawer ? "cb_ compact_" : "cb_"} popupClassName="kb_" />
}
export const LeadText = ({ name }: { name: string }) => <i className="o_" aria-hidden="true">{[...name][0]?.toUpperCase()}</i>
