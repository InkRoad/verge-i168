use crate::{
    config::{IVerge, OutboundInterface},
    core::network_adapters::{self, Adapter},
};
use anyhow::{Result, ensure};
use serde_yaml_ng::{Mapping, Value};

const DIRECT: &str = "I168-DIRECT";
const IFACE: &str = "interface-name";

fn physical_hop(node: &Value) -> bool {
    !matches!(
        node.get("type").and_then(Value::as_str),
        None | Some("direct" | "reject" | "dns" | "pass")
    ) && node
        .get("dialer-proxy")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
}

pub fn inherited_proxy(config: &Mapping) -> Option<String> {
    let mut hops = config.get("proxies")?.as_sequence()?.iter().filter(|n| physical_hop(n));
    let name = hops.next()?.get(IFACE)?.as_str()?;
    hops.all(|n| n.get(IFACE).and_then(Value::as_str) == Some(name))
        .then(|| name.to_owned())
}

fn resolve<'a>(saved: &'a OutboundInterface, adapters: &'a [Adapter]) -> &'a str {
    if let Some(found) = adapters.iter().find(|a| a.id == saved.id) {
        return &found.name;
    }
    // Keep the name for hot-plug. Never bind a different device that has reused it.
    if adapters.iter().any(|a| a.name == saved.name) {
        return "I168-MISSING-INTERFACE";
    }
    &saved.name
}

pub fn apply(config: &mut Mapping, settings: &IVerge) -> Result<()> {
    if settings.proxy_interface.is_none() && settings.direct_interface.is_none() {
        return Ok(());
    }
    let adapters = network_adapters::physical()?;
    let name = |selection: &OutboundInterface| resolve(selection, &adapters).to_owned();
    let proxy = settings.proxy_interface.as_ref().map(name);
    let direct = settings.direct_interface.as_ref().map(name);
    rewrite(config, proxy.as_deref(), direct.as_deref())
}

fn bind(map: &mut Mapping, name: &str) {
    if name.is_empty() {
        map.remove(IFACE);
    } else {
        map.insert(IFACE.into(), name.into());
    }
}

fn rewrite(config: &mut Mapping, proxy: Option<&str>, direct: Option<&str>) -> Result<()> {
    if let Some(nodes) = config.get_mut("proxies").and_then(Value::as_sequence_mut) {
        for node in nodes {
            let selection = if physical_hop(node) {
                proxy
            } else if node.get("type").and_then(Value::as_str) == Some("direct") {
                direct
            } else {
                None
            };
            if let (Some(name), Some(map)) = (selection, node.as_mapping_mut()) {
                bind(map, name);
            }
        }
    }
    if let Some(name) = proxy
        && let Some(providers) = config.get_mut("proxy-providers").and_then(Value::as_mapping_mut)
    {
        for provider in providers.values_mut().filter_map(Value::as_mapping_mut) {
            if name.is_empty() && !provider.contains_key("override") {
                continue;
            }
            let options = provider
                .entry("override".into())
                .or_insert_with(|| Value::Mapping(Mapping::new()));
            if let Some(map) = options.as_mapping_mut() {
                bind(map, name);
            }
        }
    }
    let Some(name) = direct.filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    for key in ["proxies", "proxy-groups"] {
        if let Some(entries) = config.get(key).and_then(Value::as_sequence) {
            ensure!(
                !entries
                    .iter()
                    .any(|n| n.get("name").and_then(Value::as_str) == Some(DIRECT)),
                "Profile already defines {DIRECT}"
            );
        }
    }
    let nodes = config
        .entry("proxies".into())
        .or_insert_with(|| Value::Sequence(vec![]));
    let mut exit = Mapping::new();
    exit.insert("name".into(), DIRECT.into());
    exit.insert("type".into(), "direct".into());
    exit.insert("udp".into(), true.into());
    bind(&mut exit, name);
    if let Some(nodes) = nodes.as_sequence_mut() {
        nodes.push(Value::Mapping(exit));
    }
    if let Some(groups) = config.get_mut("proxy-groups").and_then(Value::as_sequence_mut) {
        for group in groups {
            if let Some(members) = group.get_mut("proxies").and_then(Value::as_sequence_mut) {
                for member in members.iter_mut().filter(|m| m.as_str() == Some("DIRECT")) {
                    *member = DIRECT.into();
                }
            }
        }
    }
    if let Some(rules) = config.get_mut("rules") {
        rewrite_rules(rules);
    }
    if let Some(sub) = config.get_mut("sub-rules").and_then(Value::as_mapping_mut) {
        for rules in sub.values_mut() {
            rewrite_rules(rules);
        }
    }
    Ok(())
}

fn rewrite_rules(rules: &mut Value) {
    if let Some(items) = rules.as_sequence_mut() {
        for rule in items {
            let Value::String(line) = rule else { continue };
            let mut rest = line.as_str();
            while let Some((prefix, part)) = rest.rsplit_once(',') {
                if matches!(part.trim(), "no-resolve" | "src") {
                    rest = prefix;
                    continue;
                }
                if part.trim() == "DIRECT" {
                    line.replace_range(prefix.len() + 1..rest.len(), DIRECT);
                }
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> Mapping {
        serde_yaml_ng::from_str(
            r"
proxies:
  - { name: Japan, type: anytls, interface-name: WLAN }
  - { name: Exit, type: http, dialer-proxy: Japan }
proxy-groups:
  - { name: Main, type: select, proxies: [Japan, DIRECT] }
rules:
  - AND,((NETWORK,UDP),(DOMAIN-SUFFIX,claude.ai)),REJECT
  - DOMAIN-SUFFIX,claude.ai,Exit
  - IP-CIDR,10.0.0.0/8,DIRECT,no-resolve
  - DOMAIN,DIRECT,Main
  - MATCH,DIRECT
",
        )
        .unwrap()
    }

    #[test]
    fn independent_interfaces_keep_chain_and_rule_parameters() {
        let mut config = profile();
        assert_eq!(inherited_proxy(&config).as_deref(), Some("WLAN"));
        let original = config.clone();
        rewrite(&mut config, Some("Ethernet"), Some("WLAN")).unwrap();
        assert_eq!(config["proxies"][0][IFACE], "Ethernet");
        assert_eq!(config["proxies"][1], original["proxies"][1]);
        assert_eq!(config["proxies"][2][IFACE], "WLAN");
        assert_eq!(config["proxy-groups"][0]["proxies"][1], DIRECT);
        for i in [0, 1, 3] {
            assert_eq!(config["rules"][i], original["rules"][i]);
        }
        assert_eq!(config["rules"][2], "IP-CIDR,10.0.0.0/8,I168-DIRECT,no-resolve");
        assert_eq!(config["rules"][4], "MATCH,I168-DIRECT");
    }

    #[test]
    fn automatic_removes_script_binding_without_creating_direct_node() {
        let mut config = profile();
        rewrite(&mut config, Some(""), Some("")).unwrap();
        assert!(config["proxies"][0].get(IFACE).is_none());
        assert_eq!(config["proxies"].as_sequence().unwrap().len(), 2);
        assert_eq!(config["rules"][4], "MATCH,DIRECT");
    }

    #[test]
    fn direct_only_preserves_script_and_refuses_collisions() {
        let mut config = profile();
        rewrite(&mut config, None, Some("Ethernet")).unwrap();
        assert_eq!(config["proxies"][0][IFACE], "WLAN");
        assert!(rewrite(&mut config, None, Some("Ethernet")).is_err());
    }
}
