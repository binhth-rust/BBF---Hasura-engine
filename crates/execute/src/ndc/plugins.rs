use engine_types::HttpContext;
use metadata_resolve::{
    Qualified, ResolvedLifecyclePreNdcRequestPluginHook, ResolvedLifecyclePreNdcResponsePluginHook,
};
use open_dds::data_connector::DataConnectorName;
use pre_ndc_request_plugin::execute::PreNdcRequestPluginResponse;
use std::{collections::BTreeMap, sync::Arc};

use crate::ndc::NdcExplainResponse;

use super::{NdcMutationRequest, NdcMutationResponse, NdcQueryRequest, NdcQueryResponse, client};

/// Wrapper for execute_pre_ndc_request_plugins that is specific to queries.
/// Plugins are not configured in this standalone — always returns None.
pub async fn execute_pre_ndc_query_request_plugins(
    _plugins: &BTreeMap<Qualified<DataConnectorName>, Arc<ResolvedLifecyclePreNdcRequestPluginHook>>,
    _data_connector: &metadata_resolve::DataConnectorLink,
    _http_context: &HttpContext,
    _request_headers: &axum::http::HeaderMap,
    _query_request: &NdcQueryRequest,
) -> Result<Option<PreNdcRequestPluginResponse<NdcQueryRequest, NdcQueryResponse>>, client::Error> {
    Ok(None)
}

/// Wrapper for execute_pre_ndc_response_plugins that is specific to queries.
/// Plugins are not configured in this standalone — always returns None.
pub async fn execute_pre_ndc_query_response_plugins(
    _plugins: &BTreeMap<
        Qualified<DataConnectorName>,
        Arc<ResolvedLifecyclePreNdcResponsePluginHook>,
    >,
    _data_connector: &metadata_resolve::DataConnectorLink,
    _http_context: &HttpContext,
    _query_request: &NdcQueryRequest,
    _response: &NdcQueryResponse,
) -> Result<Option<NdcQueryResponse>, client::Error> {
    Ok(None)
}

/// Wrapper for execute_pre_ndc_request_plugins that is specific to mutations.
/// Plugins are not configured in this standalone — always returns None.
pub async fn execute_pre_ndc_mutation_request_plugins(
    _plugins: &BTreeMap<Qualified<DataConnectorName>, Arc<ResolvedLifecyclePreNdcRequestPluginHook>>,
    _data_connector: &metadata_resolve::DataConnectorLink,
    _http_context: &HttpContext,
    _request_headers: &axum::http::HeaderMap,
    _mutation_request: &NdcMutationRequest,
) -> Result<
    Option<PreNdcRequestPluginResponse<NdcMutationRequest, NdcMutationResponse>>,
    client::Error,
> {
    Ok(None)
}

/// Wrapper for execute_pre_ndc_response_plugins that is specific to mutations.
/// Plugins are not configured in this standalone — always returns None.
pub async fn execute_pre_ndc_mutation_response_plugins(
    _plugins: &BTreeMap<
        Qualified<DataConnectorName>,
        Arc<ResolvedLifecyclePreNdcResponsePluginHook>,
    >,
    _data_connector: &metadata_resolve::DataConnectorLink,
    _http_context: &HttpContext,
    _mutation_request: &NdcMutationRequest,
    _response: &NdcMutationResponse,
) -> Result<Option<NdcMutationResponse>, client::Error> {
    Ok(None)
}

/// Wrapper for execute_pre_ndc_request_plugins that is specific to query explain requests.
/// Plugins are not configured in this standalone — always returns None.
pub async fn execute_pre_ndc_query_explain_request_plugins(
    _plugins: &BTreeMap<Qualified<DataConnectorName>, Arc<ResolvedLifecyclePreNdcRequestPluginHook>>,
    _data_connector: &metadata_resolve::DataConnectorLink,
    _http_context: &HttpContext,
    _request_headers: &axum::http::HeaderMap,
    _query_request: &NdcQueryRequest,
) -> Result<Option<PreNdcRequestPluginResponse<NdcQueryRequest, NdcExplainResponse>>, client::Error>
{
    Ok(None)
}

/// Wrapper for execute_pre_ndc_response_plugins that is specific to query explain requests.
/// Plugins are not configured in this standalone — always returns None.
pub async fn execute_pre_ndc_query_explain_response_plugins(
    _plugins: &BTreeMap<
        Qualified<DataConnectorName>,
        Arc<ResolvedLifecyclePreNdcResponsePluginHook>,
    >,
    _data_connector: &metadata_resolve::DataConnectorLink,
    _http_context: &HttpContext,
    _query_request: &NdcQueryRequest,
    _response: &NdcExplainResponse,
) -> Result<Option<NdcExplainResponse>, client::Error> {
    Ok(None)
}

/// Wrapper for execute_pre_ndc_request_plugins that is specific to mutation explain requests.
/// Plugins are not configured in this standalone — always returns None.
pub async fn execute_pre_ndc_mutation_explain_request_plugins(
    _plugins: &BTreeMap<Qualified<DataConnectorName>, Arc<ResolvedLifecyclePreNdcRequestPluginHook>>,
    _data_connector: &metadata_resolve::DataConnectorLink,
    _http_context: &HttpContext,
    _request_headers: &axum::http::HeaderMap,
    _mutation_request: &NdcMutationRequest,
) -> Result<
    Option<PreNdcRequestPluginResponse<NdcMutationRequest, NdcExplainResponse>>,
    client::Error,
> {
    Ok(None)
}

/// Plugins are not configured in this standalone — always returns None.
pub async fn execute_pre_ndc_mutation_explain_response_plugins(
    _plugins: &BTreeMap<
        Qualified<DataConnectorName>,
        Arc<ResolvedLifecyclePreNdcResponsePluginHook>,
    >,
    _data_connector: &metadata_resolve::DataConnectorLink,
    _http_context: &HttpContext,
    _mutation_request: &NdcMutationRequest,
    _response: &NdcExplainResponse,
) -> Result<Option<NdcExplainResponse>, client::Error> {
    Ok(None)
}

/// Wrapper for execute_pre_ndc_request_plugins for relational queries (v0.2 only).
/// Plugins are not configured in this standalone — always returns None.
pub async fn execute_pre_ndc_relational_request_plugins(
    _plugins: &BTreeMap<Qualified<DataConnectorName>, Arc<ResolvedLifecyclePreNdcRequestPluginHook>>,
    _data_connector: &metadata_resolve::DataConnectorLink,
    _http_context: &HttpContext,
    _request_headers: &axum::http::HeaderMap,
    _relational_request: &ndc_models::RelationalQuery,
) -> Result<
    Option<
        PreNdcRequestPluginResponse<
            ndc_models::RelationalQuery,
            ndc_models::RelationalQueryResponse,
        >,
    >,
    client::Error,
> {
    Ok(None)
}

/// Wrapper for execute_pre_ndc_response_plugins for relational queries (v0.2 only).
/// Plugins are not configured in this standalone — always returns None.
pub async fn execute_pre_ndc_relational_response_plugins(
    _plugins: &BTreeMap<
        Qualified<DataConnectorName>,
        Arc<ResolvedLifecyclePreNdcResponsePluginHook>,
    >,
    _data_connector: &metadata_resolve::DataConnectorLink,
    _http_context: &HttpContext,
    _relational_request: &ndc_models::RelationalQuery,
    _response: &ndc_models::RelationalQueryResponse,
) -> Result<Option<ndc_models::RelationalQueryResponse>, client::Error> {
    Ok(None)
}
