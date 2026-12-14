//! Helper apps: the makers' own programs for things only they can update safely (graphics drivers, BIOS,
//! mouse / keyboard / headset firmware). UpdateMaster never flashes firmware itself: it tells you whether the
//! right app is installed, installs it from its official source, and opens it when there is something to do.
use crate::sys;
use crate::win;

#[derive(Clone, Copy, Debug)]
pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    /// What it keeps up to date, in plain words.
    pub what: &'static str,
    /// Installed through winget: (package id, source).
    pub winget: Option<(&'static str, &'static str)>,
    /// The maker's download / info page (used when winget can't install it).
    pub url: &'static str,
    /// Where the program is when it is installed (%PF% %PF86% %LAD% are expanded).
    pub exes: &'static [&'static str],
    /// Microsoft Store package name prefix.
    pub store: Option<&'static str>,
    /// Names in winget's "installed" list that mean it is here.
    pub names: &'static [&'static str],
    /// Some tools are web pages, not programs.
    pub web: Option<&'static str>,
}

pub const TOOLS: &[Tool] = &[
    Tool {
        id: "nvidia_app",
        name: "NVIDIA App",
        what: "Installs new NVIDIA graphics drivers (Game Ready / Studio), safely and the way NVIDIA intends.",
        winget: Some(("XP8CLZL93F5Z4P", "msstore")),
        url: "https://www.nvidia.com/en-us/software/nvidia-app/",
        exes: &["%PF%\\NVIDIA Corporation\\NVIDIA App\\CEF\\NVIDIA App.exe"],
        store: None,
        names: &["NVIDIA App"],
        web: None,
    },
    Tool {
        id: "nvidia_cp",
        name: "NVIDIA Control Panel",
        what: "NVIDIA's settings for 3D, screens and G-SYNC. Comes from the Microsoft Store on new PCs.",
        winget: Some(("9NF8H0H7WMLT", "msstore")),
        url: "ms-windows-store://pdp/?productid=9NF8H0H7WMLT",
        exes: &[],
        store: Some("NVIDIACorp.NVIDIAControlPanel"),
        names: &["NVIDIA Control Panel"],
        web: None,
    },
    Tool {
        id: "amd",
        name: "AMD Software: Adrenalin Edition",
        what: "Installs new AMD Radeon graphics drivers and has Radeon's game settings.",
        winget: None,
        url: "https://www.amd.com/en/support/download/drivers.html",
        exes: &["%PF%\\AMD\\CNext\\CNext\\RadeonSoftware.exe"],
        store: Some("AdvancedMicroDevicesInc-2.AMDRadeonSoftware"),
        names: &["AMD Software: Adrenalin", "AMD Radeon Software"],
        web: None,
    },
    Tool {
        id: "intel_dsa",
        name: "Intel Driver & Support Assistant",
        what: "Finds and installs new Intel graphics, Wi-Fi and Bluetooth drivers.",
        winget: Some(("Intel.IntelDriverAndSupportAssistant", "winget")),
        url: "https://www.intel.com/content/www/us/en/support/intel-driver-support-assistant.html",
        exes: &["%PF86%\\Intel\\Driver and Support Assistant\\DSATray.exe", "%PF%\\Intel\\Driver and Support Assistant\\DSATray.exe"],
        store: None,
        names: &["Intel® Driver & Support Assistant", "Intel Driver & Support Assistant"],
        web: Some("https://www.intel.com/content/www/us/en/support/intel-driver-support-assistant.html"),
    },
    Tool {
        id: "msi_center",
        name: "MSI Center",
        what: "MSI's own updates: BIOS, embedded-controller firmware, MSI drivers and utilities (Support > Live Update).",
        winget: Some(("9NVMNJCR03XV", "msstore")),
        url: "https://www.msi.com/Landing/MSI-Center",
        exes: &[],
        store: Some("9426MICRO-STARINTERNATION.MSICenter"),
        names: &["MSI Center"],
        web: None,
    },
    Tool {
        id: "dell",
        name: "Dell Command | Update",
        what: "Dell's own updates: BIOS, firmware and Dell drivers.",
        winget: Some(("Dell.CommandUpdate", "winget")),
        url: "https://www.dell.com/support/home",
        exes: &["%PF%\\Dell\\CommandUpdate\\DellCommandUpdate.exe", "%PF86%\\Dell\\CommandUpdate\\DellCommandUpdate.exe"],
        store: None,
        names: &["Dell Command | Update", "Dell SupportAssist"],
        web: None,
    },
    Tool {
        id: "hp",
        name: "HP Support Assistant",
        what: "HP's own updates: BIOS, firmware and HP drivers.",
        winget: Some(("HP.SupportAssistant", "winget")),
        url: "https://support.hp.com/drivers",
        exes: &["%PF86%\\Hewlett-Packard\\HP Support Framework\\HPSF.exe"],
        store: None,
        names: &["HP Support Assistant"],
        web: None,
    },
    Tool {
        id: "lenovo",
        name: "Lenovo Vantage",
        what: "Lenovo's own updates: BIOS, firmware and Lenovo drivers (System Update).",
        winget: Some(("9WZDNCRFJ4MV", "msstore")),
        url: "https://pcsupport.lenovo.com",
        exes: &[],
        store: Some("E046963F.LenovoCompanion"),
        names: &["Lenovo Vantage"],
        web: None,
    },
    Tool {
        id: "myasus",
        name: "MyASUS",
        what: "ASUS's own updates for laptops: BIOS, firmware and ASUS drivers.",
        winget: Some(("9N7R5S6B0ZZH", "msstore")),
        url: "https://www.asus.com/support/download-center/",
        exes: &[],
        store: Some("B9ECED6F.ASUSPCAssistant"),
        names: &["MyASUS"],
        web: None,
    },
    Tool {
        id: "armoury",
        name: "Armoury Crate",
        what: "ASUS ROG / TUF updates: drivers, firmware for ROG mice, keyboards and headsets, and lighting.",
        winget: Some(("Asus.ArmouryCrate", "winget")),
        url: "https://rog.asus.com/armoury-crate/",
        exes: &[],
        store: Some("B9ECED6F.ArmouryCrate"),
        names: &["ARMOURY CRATE", "Armoury Crate"],
        web: None,
    },
    Tool {
        id: "gigabyte",
        name: "GIGABYTE Control Center",
        what: "GIGABYTE / AORUS updates: BIOS, drivers and firmware.",
        winget: None,
        url: "https://www.gigabyte.com/Support/Utility",
        exes: &["%PF%\\GIGABYTE\\Control Center\\GCC.exe"],
        store: None,
        names: &["GIGABYTE Control Center"],
        web: None,
    },
    Tool {
        id: "acer",
        name: "Acer Care Center",
        what: "Acer's own updates: BIOS and Acer drivers.",
        winget: None,
        url: "https://www.acer.com/support",
        exes: &[],
        store: Some("AcerIncorporated.AcerCareCenterS"),
        names: &["Acer Care Center"],
        web: None,
    },
    Tool {
        id: "logitech",
        name: "Logitech G HUB",
        what: "Firmware updates and settings for Logitech G mice, keyboards, headsets and wheels.",
        winget: Some(("Logitech.GHUB", "winget")),
        url: "https://www.logitechg.com/innovation/g-hub.html",
        exes: &["%PF%\\LGHUB\\lghub.exe"],
        store: None,
        names: &["Logitech G HUB"],
        web: None,
    },
    Tool {
        id: "logioptions",
        name: "Logi Options+",
        what: "Firmware updates and settings for Logitech office mice and keyboards (MX, Ergo, Pebble).",
        winget: Some(("Logitech.OptionsPlus", "winget")),
        url: "https://www.logitech.com/software/logi-options-plus.html",
        exes: &["%PF%\\LogiOptionsPlus\\logioptionsplus.exe"],
        store: None,
        names: &["Logi Options+"],
        web: None,
    },
    Tool {
        id: "razer",
        name: "Razer Synapse",
        what: "Firmware updates and settings for Razer mice, keyboards and headsets.",
        winget: Some(("RazerInc.RazerInstaller.Synapse4", "winget")),
        url: "https://www.razer.com/synapse-4",
        exes: &["%PF%\\Razer\\RazerAppEngine\\RazerAppEngine.exe", "%PF86%\\Razer\\Synapse3\\WPFUI\\Framework\\Razer Synapse 3 Host\\Razer Synapse 3.exe"],
        store: None,
        names: &["Razer Synapse"],
        web: None,
    },
    Tool {
        id: "corsair",
        name: "Corsair iCUE",
        what: "Firmware updates and settings for Corsair keyboards, mice, headsets and lighting.",
        winget: Some(("Corsair.iCUE.5", "winget")),
        url: "https://www.corsair.com/us/en/s/icue",
        exes: &["%PF%\\Corsair\\Corsair iCUE5 Software\\iCUE.exe", "%PF%\\Corsair\\CORSAIR iCUE 4 Software\\iCUE.exe", "%PF86%\\Corsair\\CORSAIR iCUE 4 Software\\iCUE.exe"],
        store: None,
        names: &["iCUE"],
        web: None,
    },
    Tool {
        id: "steelseries",
        name: "SteelSeries GG",
        what: "Firmware updates and settings for SteelSeries mice, keyboards and headsets.",
        winget: Some(("SteelSeries.GG", "winget")),
        url: "https://steelseries.com/gg",
        exes: &["%PF%\\SteelSeries\\GG\\SteelSeriesGG.exe"],
        store: None,
        names: &["SteelSeries GG"],
        web: None,
    },
    Tool {
        id: "hyperx",
        name: "HyperX NGENUITY",
        what: "Firmware updates and settings for HyperX mice, keyboards and headsets.",
        winget: Some(("9P1TBXR6QDCX", "msstore")),
        url: "https://hyperx.com/pages/ngenuity",
        exes: &[],
        store: Some("HyperX"),
        names: &["NGENUITY"],
        web: None,
    },
    Tool {
        id: "wooting",
        name: "Wootility",
        what: "Firmware updates and settings for Wooting keyboards.",
        winget: None,
        url: "https://wooting.io/wootility",
        exes: &["%LAD%\\Programs\\wootility-lekker\\Wootility Lekker.exe", "%LAD%\\Programs\\wootility\\Wootility.exe"],
        store: None,
        names: &["Wootility"],
        web: None,
    },
    Tool {
        id: "keychron",
        name: "Keychron Launcher",
        what: "Firmware updates and key settings for Keychron keyboards (works in the browser).",
        winget: None,
        url: "https://launcher.keychron.com",
        exes: &[],
        store: None,
        names: &[],
        web: Some("https://launcher.keychron.com"),
    },
    Tool {
        id: "turtlebeach",
        name: "Turtle Beach Control Center",
        what: "Firmware updates and settings for Turtle Beach and ROCCAT devices.",
        winget: Some(("9MXG6KF5G5X8", "msstore")),
        url: "https://www.turtlebeach.com/control-center",
        exes: &[],
        store: Some("TurtleBeach"),
        names: &["Turtle Beach Control Center", "ROCCAT Swarm"],
        web: None,
    },
    Tool {
        id: "xboxacc",
        name: "Xbox Accessories",
        what: "Firmware updates for Xbox controllers (connect with a USB cable to update).",
        winget: Some(("9NBLGGH30XJ3", "msstore")),
        url: "ms-windows-store://pdp/?productid=9NBLGGH30XJ3",
        exes: &[],
        store: Some("Microsoft.XboxDevices"),
        names: &["Xbox Accessories"],
        web: None,
    },
    Tool {
        id: "playstation",
        name: "PlayStation Accessories",
        what: "Firmware updates for DualSense and DualSense Edge controllers.",
        winget: Some(("PlayStation.PlayStationAccessories", "winget")),
        url: "https://controller.dl.playstation.net/controller/lang/en/fwupdater.html",
        exes: &["%PF%\\Sony\\PlayStation Accessories\\PlayStationAccessories.exe"],
        store: None,
        names: &["PlayStation Accessories", "Firmware updater for DualSense"],
        web: None,
    },
    Tool {
        id: "elgato",
        name: "Elgato Stream Deck",
        what: "Firmware updates and settings for Elgato Stream Deck and other Elgato gear.",
        winget: Some(("XP8BSN2SF4XCJZ", "msstore")),
        url: "https://www.elgato.com/downloads",
        exes: &["%PF%\\Elgato\\StreamDeck\\StreamDeck.exe"],
        store: None,
        names: &["Elgato Stream Deck", "Stream Deck"],
        web: None,
    },
];

pub fn tool(id: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.id == id)
}

/// The helper app for a PC maker (its BIOS / firmware updates).
pub fn maker_tool(maker_key: &str) -> Option<&'static str> {
    Some(match maker_key {
        "MSI" => "msi_center",
        "Dell" => "dell",
        "HP" => "hp",
        "Lenovo" => "lenovo",
        "ASUS" => "myasus",
        "Gigabyte" => "gigabyte",
        "Acer" => "acer",
        "Razer" => "razer",
        _ => return None,
    })
}

fn expand(p: &str) -> String {
    let pf = std::env::var("ProgramW6432").or_else(|_| std::env::var("ProgramFiles")).unwrap_or_else(|_| "C:\\Program Files".into());
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| "C:\\Program Files (x86)".into());
    let lad = std::env::var("LOCALAPPDATA").unwrap_or_default();
    p.replace("%PF86%", &pf86).replace("%PF%", &pf).replace("%LAD%", &lad)
}

/// How to open an installed helper app, if it is installed.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Exe(String),
    Store(String),
    /// Installed (winget sees it) but there's no known way to open it directly.
    Listed,
}

/// Is the tool installed? `installed` = names and ids from winget's list.
pub fn find(t: &Tool, installed: &[(String, String)]) -> Option<Found> {
    for e in t.exes {
        let p = expand(e);
        if win::file_exists(&p) {
            return Some(Found::Exe(p));
        }
    }
    if let Some(prefix) = t.store {
        if let Some(aumid) = sys::store_app(prefix) {
            return Some(Found::Store(aumid));
        }
    }
    let listed = installed.iter().any(|(name, id)| t.names.iter().any(|n| name.to_lowercase().contains(&n.to_lowercase())) || t.winget.map_or(false, |(w, _)| id.eq_ignore_ascii_case(w)));
    if listed {
        Some(Found::Listed)
    } else {
        None
    }
}

/// Opens a helper app (or its page). False if Windows couldn't.
pub fn open(t: &Tool, found: Option<&Found>) -> bool {
    match found {
        Some(Found::Exe(p)) => sys::open(p),
        Some(Found::Store(aumid)) => sys::open(&format!("shell:AppsFolder\\{aumid}")),
        _ => sys::open(t.web.unwrap_or(t.url)),
    }
}
