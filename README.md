# UpdateMaster

**Keeps your whole Windows PC up to date and healthy, safely.** Apps, Windows, drivers, graphics drivers, your mouse / keyboard / headset firmware, the BIOS and programmer tools, all in one place. Nothing installs without you seeing the list first.

![Overview](docs/screenshots/overview.png)

## The Master family

All free and open source, all made the same careful way. **[MasterSuite](https://github.com/OrionVW42/MasterSuite)** has every tool in one app, a tab each.

| App | What it does |
|---|---|
| [MasterSuite](https://github.com/OrionVW42/MasterSuite) | All of the tools below in one app, a tab each. Each tool only runs when you start it. |
| [SpaceMaster](https://github.com/OrionVW42/SpaceMaster) | Safe disk space cleaner |
| [FrameMaster](https://github.com/OrionVW42/FrameMaster) | Safe gaming tune-up |
| **UpdateMaster** (this one) | Keeps your whole PC up to date and healthy |

## Download

Get the latest version from **[Releases](https://github.com/OrionVW42/UpdateMaster/releases/latest)**:

| File | What it is |
|---|---|
| `UpdateMaster.exe` | **Standalone.** Double-click and go, nothing gets installed. |
| `UpdateMasterSetup.exe` | **Installer.** Installs for your Windows account only (no admin prompt), adds Start menu and Desktop shortcuts, and can be removed from Settings > Apps. The installer opens the app only when you press Finish. Silent install: `UpdateMasterSetup.exe /S` |

Works on Windows 10 and 11. UpdateMaster **updates itself** from this repository's Releases (each download is checked against its published SHA-256 fingerprint).

> The exe isn't code-signed yet, so Windows SmartScreen may warn the first time: **More info → Run anyway**.

## What it keeps up to date

| | How |
|---|---|
| **Apps** | Every program Microsoft's package catalogue (winget) knows. Each download comes from the publisher, is checked against its fingerprint, and installs silently, one at a time. Your winget holds are respected; any update can be held or skipped. |
| **Windows** | Security and quality updates and virus definitions, through Windows Update itself. Windows asks for permission once per batch. |
| **Graphics drivers** | Through the graphics maker's own app. UpdateMaster asks NVIDIA whether a newer driver exists for your card and opens the NVIDIA App to install it; AMD Software and Intel's Driver & Support Assistant are opened for their chips. |
| **Other drivers** | From Windows Update, which only offers drivers tested for your exact device. Optional drivers, and Windows Update graphics drivers that could replace a newer one from your graphics app, start unticked with the reason shown. |
| **Mouse, keyboard, headset, controller** | Finds your devices' brands (Logitech, Razer, Corsair, SteelSeries, HyperX, ASUS ROG, Wooting, Keychron, Turtle Beach, Xbox, PlayStation, Elgato) and checks you have the maker's app, the only safe way to update their firmware. Not installed: one click installs it from the official source. Installed: one click opens it. |
| **BIOS & firmware** | Shows your BIOS and your PC maker's update app (MSI Center, Dell, HP, Lenovo, ASUS, Gigabyte, Acer). BIOS, firmware and new Windows versions are **serious**: never automatic, installed on their own, only with the charger plugged in, after a checklist and your confirmation. |
| **Programmer tools** | Global Python (pip) and Node (npm) packages and the Rust toolchain, picked one by one (a newer package can break a project). |
| **PC health** | Supported Windows? Restart waiting? Windows Update working? Virus definitions fresh? Drives almost full? Devices with problems? Old graphics driver? Checking changes nothing. |

![Drivers](docs/screenshots/drivers.png)
![Devices](docs/screenshots/devices.png)

## How it stays safe

- **Official sources only**: Windows Update, Microsoft's winget catalogue, and the makers' own apps.
- **You see the list first.** Anything with a catch starts unticked and says why: the app is open right now, the version numbers look odd, winget can't read the installed version, the driver is optional.
- **One update at a time**, every result shown and kept in History.
- **A restore point** is made before drivers and firmware.
- **No surprise restarts**: if an installer tries to restart the PC, UpdateMaster stops it and you restart when you're ready.
- **Never** flashes firmware itself, turns off security, or restarts your PC for you.
- Sends nothing about your PC anywhere. It contacts Windows Update, winget's catalogue, NVIDIA's public driver lookup and GitHub (for its own updates).

![Review](docs/screenshots/review.png)
![BIOS](docs/screenshots/bios.png)
![Health](docs/screenshots/health.png)

## Build from source

Needs only the Rust toolchain ([rustup](https://rustup.rs)); no Visual Studio:

```
rustup target add x86_64-pc-windows-gnullvm
cargo ship
```

`cargo ship` builds `dist\UpdateMaster.exe`, `dist\UpdateMasterSetup.exe` and `dist\updatemaster-update.json`, and refuses to finish if the builder's user name or home folder ended up inside the exe files.

Test modes of `UpdateMaster.exe` (none of them install anything):

- `--selftest <log>`: checks the parsing and decision rules, then reads this PC through every source.
- `--pipeline-test <log>`: runs the real install path on an app that's already up to date, so winget finds nothing to do.
- `--report <file>`: read-only report of everything UpdateMaster sees.

## License

MIT
