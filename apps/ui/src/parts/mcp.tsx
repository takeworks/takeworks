// The MCP section in Settings
import { $t } from "@/lib/i18n"
import { useMcp } from "@/lib/mcp"
import { useStore } from "@/lib/store"
import type { ReadyMade } from "./mcp-form"
import { McpList } from "./mcp-list"
import { Command, SettingRow } from "./setup"
import { Toggle } from "./toggle"

const READY_MADE: ReadyMade[] = [
  { name: "Firecrawl", about: $t`Finds and reads web pages, even hard-to-open ones. You can try it without a key.`, url: "https://mcp.firecrawl.dev/v2/mcp", needsKey: false, keyPage: "https://www.firecrawl.dev/app/api-keys" },
  { name: "Tavily", about: $t`Web search and page reading for the agent`, url: "https://mcp.tavily.com/mcp/", needsKey: true, keyPage: "https://app.tavily.com/home" },
]

export function McpSection() {
  const mcp = useMcp(), { d, edit } = mcp, projects = useStore((s) => s.projectList) ?? []
  if (!d) return null
  const origin = location.origin + "/mcp"
  return <>
    <section>
      <h2>{$t`Extra tools for the agent (MCP)`}</h2>
      <McpList mcp={mcp} servers={d.servers} readyMade={READY_MADE.filter((r) => !d.servers.some((m) => m.name === r.name))} projects={projects} />
      <small className="footNote_">{$t`The agent calls these only when it needs them. Keys stay on this computer and the agent never sees them.`}</small>
    </section>
    <section>
      <h2>{$t`Let other apps use TakeWorks`}</h2>
      <div className="settingsBlock_">
        <SettingRow name={$t`MCP server`} captions={$t`Connect Claude Code, Codex, Grok Build or Cursor on this computer to edit videos in TakeWorks.`} hand={<Toggle enabled={d.exposed} name={$t`MCP server`} change={(b) => void edit({ exposed: b })} />}>
          {d.exposed && <div className="mcpL_">
            <Command label="Claude Code CLI" s={`claude mcp add --transport http takeworks ${origin}`} />
            <Command label="Codex CLI" s={`codex mcp add takeworks --url ${origin}`} />
            <Command label="Grok Build CLI" s={`grok mcp add --transport http takeworks ${origin}`} />
            <Command label="Cursor · .cursor/mcp.json" s={JSON.stringify({ mcpServers: { takeworks: { url: origin } } })} />
          </div>}
        </SettingRow>
      </div>
      {d.exposed && <small className="footNote_">{$t`Anything that uses credits still needs your approval in the app.`}</small>}
    </section>
  </>
}
