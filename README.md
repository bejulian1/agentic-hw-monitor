<div align="center">

<img src="app/data/icons/hicolor/scalable/apps/io.github.AgenticRigg.svg" alt="" width="96" height="96">

# Agentic HW Monitor

**A native hardware monitor for the Linux desktop, written in Rust and GTK 4.**

[Download](https://github.com/bejulian1/agentic-hw-monitor/releases/latest) · [Features](#features) · [Install](#install) · [Requirements](#requirements) · [Safety](#gpu-control-and-safety) · [Changelog](CHANGELOG.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/overview-dark.png">
  <img src="docs/images/overview.png" alt="Overview page with the sidebar, tiles for processor, graphics card, memory, video memory, drives and network, and one-minute graphs (simulated data)" width="880">
</picture>

</div>

Agentic HW Monitor puts temperatures, clocks, power draw, processes, drives and network in one window. Select a component to inspect it, follow its connections or replay a temperature spike from an overnight workload.

- **Native and light.** A plain GTK 4 window and a small background service. No Electron or web view, and nothing starts at login unless you ask for it.
- **Honest numbers.** Missing readings are shown as missing. Estimates are labeled and kept apart from measured values.
- **Safe by default.** Monitoring needs no root. GPU tuning is optional, tied to one card, and rolls back unless you confirm it.
- **Private.** No telemetry, no account. Your data stays on your machine.

> [!NOTE]
> All screenshots show the real app in isolated test sessions with **simulated hardware, processes and history**. They are not measurements from a real PC.

## Features

### See the whole PC

**PC view** draws a complete desktop PC in 3D or 2D. Pull the parts apart with a slider, click one to see its readings, and set up the case, cooling and power supply to resemble your own. Select an internal drive to see its model, temperature and health when those readings are available.

Choose **Build the PC** to fit the parts one step at a time or take them out in reverse order. Use <kbd>PgUp</kbd> and <kbd>PgDn</kbd> to move between steps. Select a part and press <kbd>F</kbd> to inspect it on its own. Drag to turn it through 360° in 3D, then press <kbd>Esc</kbd> to return to the same step. The 2D view shows one side.

Switch to **Thermal** to see measured temperatures on the CPU, graphics card and drives. Grey parts have no reading. **Airflow** draws illustrative paths through the chosen cooling setup. For a rear exhaust, choose **Customize** → **AIO, push-pull** → **Rear**. A pair of fans moves air through the 120 mm radiator in the same direction.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/pc-view-dark.png">
  <img src="docs/images/pc-view.png" alt="PC view with the case, radiator, fans, power supply and drives pulled apart in 3D, the graphics card selected, and its measured values in the details panel (simulated data)" width="880">
</picture>

### Look inside the parts

Open the graphics card, motherboard, processor, power supply, cooler or a drive to see what is in there and what each piece does. The details panel labels where each value comes from: measured, system info, calculated or your own setup.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/gpu-inside-dark.png">
  <img src="docs/images/gpu-inside.png" alt="The graphics card opened in PC view: fans, shroud, heatsink, circuit board and backplate separated, with the GPU die selected (simulated data)" width="880">
</picture>

<sub>The models illustrate typical layouts. Fan motion is slowed down for visibility. A measured zero stops the fan. If the GPU reports only a percentage, the panel labels the animation as illustrative. Fans with no usable reading stay still.</sub>

### Trace a circuit on the graphics card

Open **Circuit board** and search for `Q4`. The model zooms in on a pair of transistors, the circuit diagram highlights the same stage, and the panel explains how it controls the voltage. You can also select a symbol in the diagram to find its location on the board.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/circuit-board-dark.png">
  <img src="docs/images/circuit-board.png" alt="The Q4 MOSFET stage selected on a green 3D graphics card and highlighted in its circuit diagram (simulated data)" width="880">
</picture>

Follow the four guided tours to trace power to the GPU or memory, follow a frame to the display, or inspect the windings in the fan motor. Component locations, traces and electrical values illustrate a typical design. For the **Light from the card** option, open RGB lighting first.

### Follow power, data and heat, then rewind

**Schematic** shows how the parts connect, with separate layers for the power path, data buses and temperatures. Switch to **History** to replay up to 48 hours of recorded data, or jump straight to the hottest or busiest moment.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/schematic-dark.png">
  <img src="docs/images/schematic.png" alt="Schematic page in History mode: power supply, processor, memory, graphics card, chipset, drives and network as connected blocks, with a 24-hour timeline and shortcuts to the peaks (simulated history)" width="880">
</picture>

<sub>Values marked ≈ are estimates. The diagram calculates wall draw and power supply losses from component readings and estimates. Connector types and some links are typical values, and gaps in the history stay gaps.</sub>

### Everything else

| Page | What you get |
|---|---|
| **Overview** | Clickable tiles, warnings, and graphs from 1 minute to 48 hours |
| **Sensors** | Live table with min, max, average, sparklines and CSV logging |
| **Charts** | Synchronized cursor, pause and CSV export |
| **Tasks** | Processes by app, list or tree, with CPU, private memory, swap and GPU memory, details for each process, and confirmed termination |
| **Power meter** | Measured GPU, CPU and `hwmon` power, energy totals, and labeled estimates of wall draw and electricity cost |
| **Graphics card** | Clocks, power, PCIe link, VBIOS, fans, limits and GPU processes |
| **Processor** | Clock and load per thread, cache layout, instruction sets and known vulnerabilities |
| **Drives** | SMART and NVMe health, temperature, wear, I/O and partitions |
| **Network** | Traffic, routing, DNS, Wi-Fi details and listening ports |
| **System** | Motherboard, BIOS, memory, operating system and controllers |
| **Clocks and power**, **Fans** | Optional NVIDIA tuning: power limit, clock offsets, temperature target and fan curves, with drafts and profiles |
| **RGB lighting** | Color, effects and brightness for one supported Palit card, previewed on a 2D or 3D model |

Press <kbd>Ctrl</kbd>+<kbd>K</kbd> to search pages, sensors, settings and actions from anywhere. The interface comes in 11 languages (English, German, French, Spanish, Brazilian Portuguese, Italian, Polish, Norwegian Bokmål, Swedish, Simplified Chinese and Japanese) and follows your system language and light or dark theme.

<details>
<summary><b>More screenshots</b> · Assembly, cooling, circuits, search, tuning and monitoring</summary>
<br>

<table>
  <tr><th>Build the PC</th><th>Inspect a part</th></tr>
  <tr>
    <td width="50%"><a href="docs/images/pc-build-dark.png"><img src="docs/images/pc-build-dark.png" alt="The graphics card lined up with its PCIe slot in the assembly guide (simulated data)"></a></td>
    <td width="50%"><a href="docs/images/gpu-solo-dark.png"><img src="docs/images/gpu-solo-dark.png" alt="The underside of a three-fan graphics card in 3D (simulated data)"></a></td>
  </tr>
  <tr><th>Rear exhaust</th><th>Thermal view</th></tr>
  <tr>
    <td width="50%"><a href="docs/images/pc-rear-dark.png"><img src="docs/images/pc-rear-dark.png" alt="A 120 mm radiator between the push and pull fans at the rear of the case (simulated data)"></a></td>
    <td width="50%"><a href="docs/images/pc-thermal-dark.png"><img src="docs/images/pc-thermal-dark.png" alt="CPU, graphics card and drive temperatures with illustrative airflow through the rear radiator (simulated data)"></a></td>
  </tr>
  <tr><th>Memory and traces</th><th>Fan motor</th></tr>
  <tr>
    <td width="50%"><a href="docs/images/gpu-memory-dark.png"><img src="docs/images/gpu-memory-dark.png" alt="A memory chip and the traces running to the GPU on the illustrated board (simulated data)"></a></td>
    <td width="50%"><a href="docs/images/fan-motor-dark.png"><img src="docs/images/fan-motor-dark.png" alt="Fan rotor removed to expose the copper windings and motor controller (simulated data)"></a></td>
  </tr>
  <tr><th>Quick search</th><th>Clocks and power</th></tr>
  <tr>
    <td width="50%"><a href="docs/images/quick-search.png"><img src="docs/images/quick-search.png" alt="Quick search over the Overview page, listing temperature sensors with live values (simulated data)"></a></td>
    <td width="50%"><a href="docs/images/clocks-power.png"><img src="docs/images/clocks-power.png" alt="Clocks and power page with a draft that raises the power limit and both clock offsets (simulated GPU)"></a></td>
  </tr>
  <tr><th>Tasks</th><th>Power meter</th></tr>
  <tr>
    <td width="50%"><a href="docs/images/tasks.png"><img src="docs/images/tasks.png" alt="Tasks page with processes grouped by app, an expanded rustc group and details for one process (simulated data)"></a></td>
    <td width="50%"><a href="docs/images/power-meter.png"><img src="docs/images/power-meter.png" alt="Power meter page with measured power, session energy, estimated wall draw and a five-minute chart (simulated data)"></a></td>
  </tr>
  <tr><th>Fans</th><th>RGB lighting</th></tr>
  <tr>
    <td width="50%"><a href="docs/images/fans.png"><img src="docs/images/fans.png" alt="Fans page with a draft fan curve, hysteresis band and control points (simulated GPU)"></a></td>
    <td width="50%"><a href="docs/images/rgb-lighting.png"><img src="docs/images/rgb-lighting.png" alt="RGB lighting page with the card preview, color controls and a pending test with Roll back and Keep (simulated RGB controller)"></a></td>
  </tr>
</table>

</details>

## Install

Download the `.tar.gz` archive and `SHA256SUMS` from the [latest release](https://github.com/bejulian1/agentic-hw-monitor/releases/latest) into the same folder, then run:

```bash
sha256sum --check SHA256SUMS
tar -xzf agentic-rigg-*.tar.gz
cd agentic-rigg-*/
./install.sh --bin-dir "$PWD/bin"
```

Open **Agentic HW Monitor** from the application menu, or run `~/.local/bin/agentic-rigg`.

The installer runs without `sudo`. It puts the app in `~/.local` and its user service in `~/.config/systemd/user` by default. The window starts its background service when needed. Background recording and autostart are off until you turn them on under **Settings › General**.

<details>
<summary><b>Build from source</b></summary>
<br>

You need Rust ≥ 1.92, `cargo`, `pkgconf`, `libglib2.0-dev-bin`, `libgtk-4-dev` (GTK ≥ 4.22) and Python ≥ 3.11. The NVIDIA driver is not needed to build.

```bash
git clone https://github.com/bejulian1/agentic-hw-monitor.git
cd agentic-hw-monitor
./install.sh
```

`install.sh` checks the build packages, compiles into `${CARGO_TARGET_DIR:-$HOME/.cache/rigg-build}` and installs for the current user.

</details>

<details>
<summary><b>Upgrade</b></summary>
<br>

1. Close the app, and quit it from the tray icon if background recording is on.
2. Download and verify the new release as above, then run `./install.sh --bin-dir "$PWD/bin"` from the new folder. From source: `git pull` and `./install.sh`.
3. Start the app again. Settings, history, logs and profiles are kept.

If the app says that the system components are out of date, open **Settings › GPU control** and choose **Update system components**. Version 1.8.0 accepts compatible helpers from builds 34 through 37 without asking for administrator approval again. When you upgrade from build 32 or 33, that same button authorizes the wider scope for the selected card and preserves saved lighting and the factory reference.

**Used it as *Agentic Rigg*?** That was the name up to and including 1.6.0. Binaries (`agentic-rigg*`), the app ID, archive names and all paths are unchanged, so your settings and history carry over.

</details>

<details>
<summary><b>Uninstall</b></summary>
<br>

Turn off the card permission in **Settings › GPU control** first, then run `./uninstall.sh` from the release folder or the source checkout. It keeps your settings (`~/.config/agentic-rigg/`) and history (`~/.local/state/agentic-rigg/`), and refuses to continue while a root helper is still active.

To remove the system components as well, run `sudo /usr/local/libexec/agentic-rigg-system/system-install --uninstall` after turning off the card permission.

</details>

## Requirements

| | |
|---|---|
| **System** | The prebuilt release is for Ubuntu 26.04 (`amd64`) with GTK ≥ 4.22 and glibc ≥ 2.39. Other distributions and older Ubuntu releases are not verified. |
| **Desktop** | Developed on GNOME with Wayland. The optional tray icon needs GNOME's AppIndicator extension, which Ubuntu enables by default. |
| **Graphics card** | NVIDIA through NVML, which is part of the driver. **AMD and Intel GPUs are not supported yet.** CPU, memory, drive, network and system pages work without an NVIDIA card. |
| **RGB lighting** | Only the Palit GeForce RTX 2080 Super JetStream (Palit 100 controller). The app never scans or writes to unknown I2C devices. |
| **3D models** | OpenGL ES 3.0. The app uses the 2D view when 3D is unavailable or too slow. |

What the app can show depends on your hardware, drivers and permissions. The Power meter looks for a readable RAPL counter or a supported CPU power sensor in `hwmon`. If neither is available, it labels estimated CPU power separately.

## GPU control and safety

Changing clocks, power and fans can make a card unstable, so tuning is off until you choose **Allow GPU tuning** and approve it once as administrator. The permission binds your user account to one card. On the supported Palit card, the same switch also covers the lighting.

- **Try, then keep.** Changes are drafts until you press **Apply**. Unless you press **Keep** within 15 seconds, the helper rolls back on its own. It also rolls back if the app closes, stops responding or the PC sleeps.
- **A way back.** The card's own settings are saved before the first change, and **Restore original settings** returns to them. A restore that fails or cannot be verified locks further changes and is reported as it is.
- **Thermal protection.** Above 85 °C the fans go to 100 %, and a fan curve cannot turn this off.
- **A narrow helper.** The root helper checks the card's PCI address and UUID before every write, accepts a fixed set of operations from your user only, and rejects values outside the limits the card reports.
- **Separate lighting service.** It identifies the Palit controller by device, port, path and signature, and its sandbox can open only that one I2C device. The effect mode cannot be read back, so the app asks you to confirm what you see on the card.
- **Out of scope.** The app does not change the CPU, motherboard fans, kernel modules or system packages.

<details>
<summary><b>What has been tested on real hardware</b></summary>
<br>

- **GPU control (RTX 2080, NVML):** power limit 245 → 240 W, both fans to 50 %, core offset −15 MHz and memory offset −10 MHz, a flat 50 % fan curve, temperature target 83 → 82 °C, and Keep, reset and the timeout rollback through the daemon. Each write was verified by reading it back and restoring.
- **RGB (Palit RTX 2080 Super JetStream):** a static blue at 100 % brightness was applied and automatically restored to the original green, confirmed visually.
- **Not verified:** extreme limits, positive overclocking, stress tests, driver crashes, power loss, automatic Zero RPM, other NVIDIA models and other RGB controllers. The safety, boot-coordinator and lighting recovery changes in 1.6.0–1.7.1 have been tested against simulated cards and services only.

</details>

<details>
<summary><b>How activation and recovery work</b></summary>
<br>

The administrator installer fetches the matching GitHub release into a root-owned directory and checks its identity and SHA-256 before running it. Release installations also pin the hashes of individual system files. Settings has an offline option that takes the archive and its independently obtained SHA-256.

At boot, a coordinator finds the current device numbers. The NVML worker gets the NVIDIA control node and the bound GPU; the lighting worker gets only the validated NVIDIA I2C adapter. Turning the permission off stops both workers.

After a crash, or if the lighting changed during a reboot, **RGB lighting** lets you compare the observed light, the saved setting and the factory reference, then restore or keep what you see.

More detail: [installation and trust model](docs/produksjon/rgb-hjelper.md) and [helper security](docs/produksjon/hjelper-sikkerhet.md) (in Norwegian).

</details>

## Privacy

Everything runs locally. The app sends no telemetry or crash reports and does not connect to the network on its own. It downloads something only when you enable **Allow GPU tuning** or update the system components and they need to be fetched from GitHub. Logs and reports are written only where you choose, and serial numbers and UUIDs are hidden in exported reports unless you opt in.

## Under the hood

The window never talks to the graphics driver or the root helpers directly. An unprivileged service does the reading, and a small optional helper does the writing.

| Crate | Binary | Responsibility |
|---|---|---|
| [`rigg`](app/crates/rigg) | `agentic-rigg` | GTK 4 user interface. Never loads NVML and never talks to the root helpers directly. |
| [`riggd`](app/crates/riggd) | `agentic-riggd` | Unprivileged user daemon: NVML, `/proc`, `/sys`, hwmon, `powercap`/RAPL, UDisks2, NetworkManager, processes, 48 h history, CSV logging, alerts, the tray icon and the per-user socket. |
| [`rigg-helper`](app/crates/rigg-helper) | `agentic-rigg-helper` | Optional, card-bound root helpers for NVML writes and, as a separate service, Palit RGB, started with fresh device rules by the boot coordinator (`agentic-rigg-card.service`). Minimal dependencies. |
| [`rigg-core`](app/crates/rigg-core) | — | Data model, IPC protocol, history, settings, formatting, translations (`i18n`) and helper compatibility checks. |
| [`rigg-hw`](app/crates/rigg-hw) | — | Hardware readers and writers, plus a simulated backend used only by isolated tests. |

The Rust workspace is in [`app/`](app/). Translations are gettext catalogs under [`app/data/i18n/`](app/data/i18n/), embedded at build time.

## Known limits and roadmap

- AMD and Intel GPU backends.
- More RGB controllers. Each needs its own identification and an explicit hardware test.
- GPU utilization per process in Tasks (GPU memory is shown today).
- Battery power and non-NVIDIA GPU power in the Power meter's measured total.
- Memory module (SPD) and display details. The app does not load motherboard sensor modules such as `nct6775`.
- Signed `SHA256SUMS` for releases ([#19](https://github.com/bejulian1/agentic-hw-monitor/issues/19)).

Release history is in the [changelog](CHANGELOG.md) (in Norwegian) and on the [releases page](https://github.com/bejulian1/agentic-hw-monitor/releases).

## Contributing

Bug reports, ideas and pull requests are welcome in English or Norwegian. [CONTRIBUTING.md](CONTRIBUTING.md) covers the build, test isolation, hardware-safety rules and translations, and everyone follows the [Code of Conduct](CODE_OF_CONDUCT.md). Please report vulnerabilities [privately](https://github.com/bejulian1/agentic-hw-monitor/security/advisories/new), as described in [SECURITY.md](SECURITY.md).

## Credits and license

Created by [Julian / bejulian1](https://github.com/bejulian1), with AI assistance from Anthropic Claude (Claude Code), OpenAI GPT (Codex) and Google Gemini (Antigravity). [CONTRIBUTORS.md](CONTRIBUTORS.md) lists who did what.

Released under the [MIT license](LICENSE). Icons are from [Lucide](https://lucide.dev) (ISC) and [Feather](https://feathericons.com) (MIT). Third-party notices are in [app/data/LISENSER.md](app/data/LISENSER.md) and ship with the release packages.
