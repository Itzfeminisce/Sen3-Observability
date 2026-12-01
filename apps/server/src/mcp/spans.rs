use actix_web::web;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::schemars::{self, JsonSchema};
use rmcp::{tool, tool_router};
use serde::Deserialize;

use super::{reply, uuid, InProject, RustrakMcp};
use crate::routes::spans;

#[derive(Deserialize, JsonSchema)]
pub struct SpanArgs {
    /// Project ID
    project_id: i32,
    /// The span's row id (the `id` list_spans gives, a UUID), not its hex span_id
    id: String,
}

#[tool_router(router = span_tools, vis = "pub(super)")]
impl RustrakMcp {
    #[tool(
        description = "List spans for a Rustrak project (newest first), with offset pagination and optional filters. Covers spans regardless of origin — standalone \"span\" envelope items and spans extracted from transactions both share this table. Filter by operation_type (agent/tool/handoff/ai_client) to find AI Agent Monitoring spans specifically. Reads the last 90 days unless a shorter period is given; with a trace_id and no period, every span of that trace. total_count stops at 1000: when total_capped is true there are more, so ask for the next pages until one comes back short.",
        annotations(read_only_hint = true)
    )]
    async fn list_spans(
        &self,
        Parameters(a): Parameters<InProject<spans::ListSpansQuery>>,
    ) -> CallToolResult {
        reply(async {
            spans::list_spans(
                self.pool(),
                web::Path::from(a.project_id),
                web::Query(a.rest),
                self.actor(),
            )
            .await
        })
        .await
    }

    #[tool(
        description = "Get one span with its attributes: for an AI span the gen_ai.* payload (prompts, reply, tool arguments and tool result) and any error text. Take the id from list_spans.",
        annotations(read_only_hint = true)
    )]
    async fn get_span(&self, Parameters(a): Parameters<SpanArgs>) -> CallToolResult {
        reply(async {
            let path = web::Path::from((a.project_id, uuid("id", &a.id)?));
            spans::get_span(self.pool(), path, self.actor()).await
        })
        .await
    }
}
