use super::{
    Config, PrfItem,
    profiles::{PROFILE_WRITE_LOCK, patch_profile_item, validate_profile_file},
};
use crate::{
    core::{CoreManager, handle::Handle, validate::CoreConfigValidator},
    utils::{dirs, help},
};
use anyhow::{Context as _, Result, ensure};
use serde_yaml_ng::Value;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use tokio::fs;

const PROFILE: &str = "蜂窝加速器（本地订阅）";

fn source_setting() -> Result<PathBuf> {
    Ok(dirs::app_home_dir()?.join("fengwo-source.json"))
}

pub(crate) async fn source_override() -> Result<Option<String>> {
    match fs::read(source_setting()?).await {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

pub(crate) async fn set_source(path: Option<String>) -> Result<()> {
    let _write = PROFILE_WRITE_LOCK.lock().await;
    if path.is_some() {
        snapshot_path(path.as_deref()).await?;
    }
    help::save_yaml_str(&source_setting()?, &serde_json::to_string(&path)?, None).await
}

fn is_yaml(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml"))
}

async fn snapshot_path(custom: Option<&str>) -> Result<PathBuf> {
    let root = if let Some(text) = custom {
        let path = PathBuf::from(text);
        ensure!(
            path.is_absolute() && !text.starts_with(['\\', '/']),
            "请选择本机绝对路径"
        );
        let meta = fs::symlink_metadata(&path)
            .await
            .context("无法访问所选路径，请重新选择快照来源")?;
        if meta.is_file() {
            ensure!(is_yaml(&path), "请选择 YAML 文件");
            return Ok(path);
        }
        ensure!(meta.is_dir(), "请选择普通文件或文件夹");
        path
    } else {
        ::dirs::data_dir()
            .context("无法定位本地应用数据")?
            .join("FengWo/蜂窝加速器/profiles")
    };
    let mut entries = fs::read_dir(root).await.context("未找到快照目录，请选择快照来源")?;
    let mut found = None;
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        if is_yaml(&path)
            && (custom.is_some()
                || path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())))
            && entry.file_type().await?.is_file()
        {
            ensure!(found.is_none(), "找到多个 YAML 文件，请在快照来源中指定文件");
            found = Some(path);
        }
    }
    found.context("未找到蜂窝本地快照")
}

fn merge_snapshot(local: &mut Value, source: &mut Value) -> Result<usize> {
    let nodes = source["proxies"]
        .as_sequence()
        .filter(|v| !v.is_empty())
        .context("快照没有节点")?;
    let count = nodes.len();
    let mut names = HashSet::new();
    for node in nodes {
        let name = node["name"].as_str().context("节点缺少名称")?;
        ensure!(
            !name.is_empty()
                && names.insert(name)
                && node["server"].is_string()
                && node["port"].is_number()
                && node["type"].is_string(),
            "节点重复或格式不完整"
        );
    }
    let groups = source["proxy-groups"].as_sequence().context("快照缺少代理组")?;
    let targets = local
        .get_mut("proxy-groups")
        .and_then(Value::as_sequence_mut)
        .context("本地订阅缺少代理组")?;
    ensure!(
        !groups.is_empty() && groups.len() == targets.len(),
        "代理组结构发生变化，已保留原订阅"
    );
    for group in groups {
        let name = group["name"].as_str().context("代理组缺少名称")?;
        ensure!(names.insert(name), "代理组名称冲突");
    }
    for target in targets {
        let group = groups
            .iter()
            .find(|g| g["name"] == target["name"] && g["type"] == target["type"])
            .context("代理组名称或类型不匹配")?;
        let members = group["proxies"].as_sequence().context("代理组缺少成员")?;
        ensure!(
            !members.is_empty() && members.iter().all(|v| v.as_str().is_some_and(|s| names.contains(s))),
            "快照代理组成员不完整"
        );
        target["proxies"] = group["proxies"].clone();
    }
    local["proxies"] = std::mem::take(&mut source["proxies"]);
    Ok(count)
}

async fn validate_candidate(path: &Path, yaml: &str) -> Result<()> {
    let staged = path.with_file_name(format!("{}.yaml", help::get_uid("sync")));
    let label = dirs::path_to_str(&staged)?;
    help::save_yaml_str(&staged, yaml, None).await?;
    let outcome = CoreConfigValidator::validate_config_file_outcome(label, Some(false)).await;
    fs::remove_file(&staged).await?;
    ensure!(outcome?.is_valid(), "快照未通过内核校验，已保留原订阅");
    Ok(())
}

// Startup runs before the first runtime configuration is generated.
pub(crate) async fn sync_snapshot(requested: Option<&str>) -> Result<bool> {
    ensure!(
        requested.is_none() || crate::utils::resolve::is_resolve_done(),
        "正在启动，请稍后重试"
    );
    let _write = PROFILE_WRITE_LOCK.lock().await;
    let profiles = Config::profiles().await.data_arc();
    let mut matches = profiles
        .items
        .iter()
        .flatten()
        .filter(|p| p.itype.as_deref() == Some("local") && p.name.as_deref() == Some(PROFILE) && p.url.is_none());
    let Some(item) = matches.next() else {
        ensure!(requested.is_none(), "未找到蜂窝本地订阅");
        return Ok(false);
    };
    ensure!(matches.next().is_none(), "存在同名蜂窝订阅，已取消同步");
    let uid = item.uid.as_deref().context("订阅缺少标识")?;
    ensure!(requested.is_none_or(|id| id == uid), "订阅已变更，请刷新");
    let file = item.file.as_deref().context("订阅缺少文件名")?;
    validate_profile_file(file)?;
    let path = dirs::app_profiles_dir()?.join(file);
    let source = snapshot_path(source_override().await?.as_deref()).await?;
    ensure!(
        fs::canonicalize(&source).await? != fs::canonicalize(&path).await?,
        "不能将当前订阅自身用作快照"
    );
    let original = fs::read_to_string(&path).await?;
    let raw = fs::read_to_string(&source).await?;
    let mut snapshot = help::parse_short_id_text(&raw, &source)
        .ok()
        .context("蜂窝快照格式错误")?;
    let current = help::parse_short_id_text(&original, &path)
        .ok()
        .context("本地订阅格式错误")?;
    let mut candidate = current.clone();
    let count = merge_snapshot(&mut candidate, &mut snapshot)?;
    if candidate == current {
        return Ok(false);
    }
    let yaml = serde_yaml_ng::to_string(&candidate)?;
    validate_candidate(&path, &yaml).await?;
    ensure!(
        fs::read_to_string(&path).await? == original && fs::read_to_string(&source).await? == raw,
        "文件正在更新，请稍后重试"
    );
    let mut applied_with_error = false;
    if requested.is_some() && profiles.current.as_deref() == Some(uid) {
        // Keep other generators out until the candidate is committed or restored.
        let config_write = Config::try_lock_config_write().context("配置更新中，请稍后重试")?;
        let manager = CoreManager::global();
        let update = manager
            .claim_config_update(&config_write)
            .context("内核更新中，请稍后重试")?;
        let runtime = Config::runtime().await;
        let before = runtime.data_arc();
        help::save_yaml_str(&path, &yaml, None).await?;
        let applied = manager.apply_claimed_profile_update(&update).await;
        // A service restart may commit the new runtime before a later operation fails.
        applied_with_error = applied.is_err() && !std::sync::Arc::ptr_eq(&before, &runtime.data_arc());
        if !applied_with_error && !applied.is_ok_and(|outcome| outcome.is_valid()) {
            help::save_yaml_str(&path, &original, None)
                .await
                .context("恢复原订阅失败")?;
            anyhow::bail!("内核未应用更新，已恢复原订阅文件，请稍后重试");
        }
        drop(update);
        drop(config_write);
        Handle::refresh_clash();
    } else {
        help::save_yaml_str(&path, &yaml, None).await?;
    }
    let metadata = PrfItem {
        updated: Some(chrono::Local::now().timestamp() as usize),
        desc: item
            .desc
            .as_deref()
            .filter(|s| s.starts_with("蜂窝本地订阅快照 · "))
            .map(|_| format!("蜂窝本地订阅快照 · {count} 个节点").into()),
        ..PrfItem::default()
    };
    patch_profile_item(uid, &metadata)
        .await
        .context("节点已同步，但订阅时间保存失败")?;
    if applied_with_error {
        crate::core::notify::announce(crate::core::notify::Refresh::Profiles);
        anyhow::bail!("新配置已生效，但后续操作失败，请检查内核日志");
    }
    Ok(true)
}
