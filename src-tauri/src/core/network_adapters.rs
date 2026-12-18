use crate::config::Config;
use anyhow::Result;

#[derive(serde::Serialize, specta::Type)]
pub struct Adapter {
    pub id: String,
    pub name: String,
    description: String,
    connected: bool,
    mbps: u32,
    wireless: bool,
}

#[derive(serde::Serialize, specta::Type)]
pub struct AdapterList {
    adapters: Vec<Adapter>,
    inherited_proxy: Option<String>,
}

pub async fn list() -> Result<AdapterList> {
    let adapters = physical()?;
    let runtime = Config::runtime().await.data_arc();
    let inherited_proxy = runtime
        .config
        .as_ref()
        .and_then(crate::enhance::outbound::inherited_proxy);
    Ok(AdapterList {
        adapters,
        inherited_proxy,
    })
}

#[cfg(windows)]
#[allow(unsafe_code)]
pub fn physical() -> Result<Vec<Adapter>> {
    use windows_sys::Win32::NetworkManagement::{
        IpHelper::{FreeMibTable, GetIfTable2, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, MIB_IF_TABLE2},
        Ndis::IfOperStatusUp,
    };
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: GetIfTable2 initializes the pointer on success. The guard owns the allocation.
    let code = unsafe { GetIfTable2(&raw mut table) };
    anyhow::ensure!(code == 0, "GetIfTable2 failed ({code})");
    let table = std::mem::DropGuard::new(table, |ptr| {
        // SAFETY: released exactly once after all strings have been copied.
        unsafe { FreeMibTable(ptr.cast()) };
    });
    // SAFETY: the variable-sized array contains NumEntries initialized rows.
    let rows = unsafe {
        std::slice::from_raw_parts(
            (&raw const (**table).Table).cast::<windows_sys::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2>(),
            (**table).NumEntries as usize,
        )
    };
    let decode = |s: &[u16]| String::from_utf16_lossy(s.split(|c| *c == 0).next().unwrap_or_default());
    let mut adapters = Vec::new();
    for row in rows {
        // HardwareInterface is the low bit. Npcap can present itself as a hardware NIC.
        if row.InterfaceAndOperStatusFlags._bitfield & 1 == 0
            || !matches!(row.Type, IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211)
        {
            continue;
        }
        let description = decode(&row.Description);
        let lower = description.to_ascii_lowercase();
        if [
            "loopback",
            "npcap",
            "vmware",
            "hyper-v",
            "virtualbox",
            "wi-fi direct",
            "wintun",
            "tap-windows",
        ]
        .iter()
        .any(|s| lower.contains(s))
        {
            continue;
        }
        let guid = row.InterfaceGuid;
        adapters.push(Adapter {
            id: format!(
                "{:08x}{:04x}{:04x}{:016x}",
                guid.data1,
                guid.data2,
                guid.data3,
                u64::from_be_bytes(guid.data4)
            ),
            name: decode(&row.Alias),
            description,
            connected: row.OperStatus == IfOperStatusUp,
            mbps: u32::try_from(row.ReceiveLinkSpeed / 1_000_000).unwrap_or_default(),
            wireless: row.Type == IF_TYPE_IEEE80211,
        });
    }
    Ok(adapters)
}

#[cfg(not(windows))]
pub fn physical() -> Result<Vec<Adapter>> {
    Ok(Vec::new())
}

#[cfg(all(test, windows))]
#[test]
fn outbound_adapter_inventory() -> Result<()> {
    let adapters = physical()?;
    for adapter in &adapters {
        println!("{}: {} ({} Mbps)", adapter.name, adapter.description, adapter.mbps);
        anyhow::ensure!(!adapter.name.is_empty() && adapter.id.len() == 32);
        anyhow::ensure!(!adapter.description.to_ascii_lowercase().contains("loopback"));
        anyhow::ensure!(adapters.iter().filter(|a| a.id == adapter.id).count() == 1);
    }
    Ok(())
}
