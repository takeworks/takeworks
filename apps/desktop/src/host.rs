//! What the pipeline needs from the app: plugged-in tools, voices, and the Trash.

use std::{path::Path, sync::Arc};

use futures_util::future::BoxFuture;
use serde_json::Value;
use takeworks_narration::Voice;
use takeworks_pipeline::{Host, Tool};

use crate::{mcp_client::Mcp, quota, system, voices::Voices};

pub struct AppHost {
    pub mcp: Arc<Mcp>,
    pub voices: Voices,
}

impl std::fmt::Debug for AppHost {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("AppHost")
    }
}

impl Host for AppHost {
    fn tools<'a>(&'a self, project: Option<&'a str>) -> BoxFuture<'a, Vec<Tool>> {
        Box::pin(async move { serde_json::from_value(self.mcp.tools_for(project).await).unwrap_or_default() })
    }

    fn call<'a>(
        &'a self,
        project: Option<&'a str>,
        tool: &'a Tool,
        input: Value,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(self.mcp.call(project, &tool.server, &tool.name, input))
    }

    fn voices(&self, is_english: bool) -> BoxFuture<'_, Result<Vec<Voice>, String>> {
        Box::pin(async move { self.voices.list(is_english).await.map_err(|refusal| refusal.1) })
    }

    fn usual_voice(&self) -> BoxFuture<'_, String> {
        Box::pin(async { self.voices.usual() })
    }

    fn voice_key(&self) -> Option<String> {
        self.voices.key()
    }

    fn memory_fill(&self, folder: &Path) -> Option<(String, f64)> {
        let memory = quota::context(folder)?;
        let (used, total) = (memory["used"].as_f64()?, memory["total"].as_f64()?);
        Some((memory["agent"].as_str()?.to_owned(), used / total.max(1.0)))
    }

    fn trash(&self, folder: &Path) -> bool {
        system::to_trash(folder)
    }

    fn free_bytes(&self, folder: &Path) -> Option<u64> {
        system::free_bytes(folder)
    }
}
