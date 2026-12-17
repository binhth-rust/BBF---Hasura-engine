use axum::{Json, extract::State};
use futures_util::FutureExt;
use std::sync::Arc;

use auth_types::{Role, Session};
use crate::EngineState;
use lang_graphql as gql;
use tracing_util::{SpanVisibility, set_status_on_current_span};

/// Build a hardcoded admin `Session`.
///
/// This replaces the `authentication_middleware` + `resolve_session` pair that used to run
/// upstream of the route handler. The session includes the `x-hasura-role` session variable
/// set to `"admin"`, which is what the role-condition permission checks compiled by
/// `metadata-resolve` evaluate against.
fn admin_session() -> Session {
    Session::admin(Role::new("admin"))
}

#[allow(clippy::print_stdout)]
pub async fn handle_request(
    headers: axum::http::header::HeaderMap,
    State(state): State<EngineState>,
    Json(request): Json<gql::http::RawRequest>,
) -> gql::http::Response {
    let session = admin_session();
    let tracer = tracing_util::global_tracer();

    // Read Arc references - no clone needed (Arc::clone is cheap, inner data shared)
    let graphql_state = Arc::clone(&*state.graphql_state.read().await);
    let resolved_metadata = Arc::clone(&*state.resolved_metadata.read().await);

    let response = tracer
        .in_span_async(
            "handle_request",
            "Handle request",
            SpanVisibility::User,
            || {
                {
                    Box::pin(async move {
                        let (_operation_type, graphql_response) = graphql_frontend::execute_query_with_parse_cache(
                            &state.parse_cache,
                            state.expose_internal_errors,
                            &state.http_context,
                            &*graphql_state,
                            &resolved_metadata,
                            &session,
                            &headers,
                            request,
                            None,
                        )
                        .await;

                        graphql_response
                    })
                }
            },
        )
        .await;

    // Set the span as error if the response contains an error
    // NOTE: Ideally, we should mark the root span as error in `graphql_request_tracing_middleware` function,
    // the tracing middleware, where the span is initialized. It is possible by completing the implementation
    // of `Traceable` trait for `AxumResponse` struct. The said struct just wraps the `axum::response::Response`.
    // The only way to determine the error is to inspect the status code from the `Response` struct.
    // In `/graphql` API, all responses are sent with `200` OK including errors, which leaves no way to deduce errors in the tracing middleware.
    set_status_on_current_span(&response);
    response.inner()
}

pub async fn handle_explain_request(
    headers: axum::http::header::HeaderMap,
    State(state): State<EngineState>,
    Json(request): Json<gql::http::RawRequest>,
) -> graphql_frontend::ExplainResponse {
    let session = admin_session();
    let tracer = tracing_util::global_tracer();

    // Read Arc references - no clone needed (Arc::clone is cheap, inner data shared)
    let graphql_state = Arc::clone(&*state.graphql_state.read().await);
    let resolved_metadata = Arc::clone(&*state.resolved_metadata.read().await);

    let response = tracer
        .in_span_async(
            "handle_explain_request",
            "Handle explain request",
            SpanVisibility::User,
            || {
                Box::pin(
                    graphql_frontend::execute_explain(
                        state.expose_internal_errors,
                        &state.http_context,
                        &*graphql_state,
                        &resolved_metadata,
                        &session,
                        &headers,
                        request,
                    )
                    .map(|(_operation_type, graphql_response)| graphql_response),
                )
            },
        )
        .await;

    // Set the span as error if the response contains an error
    set_status_on_current_span(&response);
    response
}


