use std::sync::Arc;

use agent_protocol::methods::names;
use agent_protocol::{
    JsonRpcResponse, PluginInstallParams, PluginInstallResult, PluginListAvailableParams,
    PluginListAvailableResult, PluginListInstalledParams, PluginListInstalledResult,
    PluginRegistrySyncParams, PluginSetEnabledParams, PluginSetEnabledResult,
    PluginUninstallParams, PluginUninstallResult, RequestId,
};
use serde_json::Value;

use crate::runtime::HarnessRuntime;
use crate::server::codec::{ok_response, parse_params, plugin_error_response};

pub(crate) fn try_handle(
    runtime: &Arc<HarnessRuntime>,
    method: &str,
    id: RequestId,
    params_val: Value,
) -> Option<JsonRpcResponse> {
    Some(match method {
        names::PLUGIN_REGISTRY_SYNC => match parse_params::<PluginRegistrySyncParams>(params_val) {
            Ok(params) => match runtime.sync_plugin_registry(&params) {
                Ok(result) => ok_response(id, &result),
                Err(err) => plugin_error_response(id, &err),
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::PLUGIN_LIST_AVAILABLE => match parse_params::<PluginListAvailableParams>(params_val)
        {
            Ok(params) => match runtime.list_available_plugins(&params) {
                Ok(plugins) => ok_response(id, &PluginListAvailableResult { plugins }),
                Err(err) => plugin_error_response(id, &err),
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::PLUGIN_LIST_INSTALLED => match parse_params::<PluginListInstalledParams>(params_val)
        {
            Ok(params) => match runtime.list_installed_plugins(&params) {
                Ok(plugins) => ok_response(id, &PluginListInstalledResult { plugins }),
                Err(err) => plugin_error_response(id, &err),
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::PLUGIN_INSTALL => match parse_params::<PluginInstallParams>(params_val) {
            Ok(params) => match runtime.install_plugin(&params.plugin_id) {
                Ok(plugin) => ok_response(id, &PluginInstallResult { plugin }),
                Err(err) => plugin_error_response(id, &err),
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::PLUGIN_UNINSTALL => match parse_params::<PluginUninstallParams>(params_val) {
            Ok(params) => match runtime.uninstall_plugin(&params.plugin_id) {
                Ok(removed) => ok_response(
                    id,
                    &PluginUninstallResult {
                        plugin_id: params.plugin_id,
                        removed,
                    },
                ),
                Err(err) => plugin_error_response(id, &err),
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        names::PLUGIN_SET_ENABLED => match parse_params::<PluginSetEnabledParams>(params_val) {
            Ok(params) => match runtime.set_plugin_enabled(&params.plugin_id, params.enabled) {
                Ok(plugin) => ok_response(id, &PluginSetEnabledResult { plugin }),
                Err(err) => plugin_error_response(id, &err),
            },
            Err(err) => JsonRpcResponse::err(Some(id), err),
        },
        _ => return None,
    })
}
