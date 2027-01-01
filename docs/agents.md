# Choosing a TakeWorks agent

Choose an agent in Settings → Agent or during setup. A single signed-in CLI is enough. Make sure its command is on the PATH seen by the desktop app. Reopen TakeWorks after changing PATH.

| Agent | Command | Sign in |
| --- | --- | --- |
| Codex CLI | `codex` | `codex login` |
| Claude Code CLI | `claude` | `claude auth login` |
| Antigravity CLI | `agy` | `agy login` |
| Grok Build CLI | `grok` | `grok login` |
| Cursor CLI | `cursor-agent` | `cursor-agent login` |

Install Grok Build or Cursor CLI separately using the link on its card. Grok Build and Cursor support is experimental. TakeWorks needs headless JSON output, a sandbox and permission to edit files in the video workspace. Cursor installations that expose only `agent` are recognized when the executable resolves inside a Cursor installation. Grok also uses that command name.

## API keys

OpenRouter and BYOK are separate choices. Neither needs a CLI. OpenRouter supports model presets and a per-video spending limit.

For BYOK, choose **BYOK · OpenAI-compatible** and enter the provider’s base URL (for example `https://api.example.com/v1`), model ID and API key. Select **Save and use**. TakeWorks appends `/chat/completions`. Remote endpoints require HTTPS. Local HTTP is allowed on localhost, 127.0.0.1 and ::1. Use a trusted provider that supports streaming responses and function calls. For visual review, select a model that accepts images.

The system password store holds the key with its endpoint and model. The local settings folder also records the endpoint, model and a masked key suffix. Saving validates the fields. Authentication happens on the first request. The provider receives the prompts and any project content supplied to the model. Configure cost limits with that provider. The OpenRouter cap and its web search tool do not apply to BYOK.

For clients that control TakeWorks from outside the app, see [Studio over MCP](studio-mcp.md).
