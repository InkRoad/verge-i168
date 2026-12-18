use super::CmdResult;
use crate::{cmd::StringifyErr as _, core::proxy_traffic};
use clash_verge_proxy_traffic::{DailyProxyTraffic, ProxyTrafficSummary};

#[tauri::command]
#[specta::specta]
pub fn get_proxy_traffic() -> ProxyTrafficSummary {
    proxy_traffic::summary()
}

#[tauri::command]
#[specta::specta]
pub fn get_proxy_traffic_daily() -> Vec<DailyProxyTraffic> {
    proxy_traffic::daily()
}

#[tauri::command]
#[specta::specta]
pub async fn reset_proxy_traffic() -> CmdResult<()> {
    proxy_traffic::reset().await.stringify_err()
}
