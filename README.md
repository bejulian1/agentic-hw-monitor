<div align="center">

<img src="app/data/icons/hicolor/scalable/apps/io.github.AgenticRigg.svg" alt="" width="96" height="96">

# Agentic HW Monitor

**See what your Linux PC is doing, and how its parts fit together.**

A native desktop hardware monitor, written in Rust and GTK 4.<br>Ubuntu 26.04 · NVIDIA GPU support · 11 languages · MIT license

**[Download the latest release](https://github.com/bejulian1/agentic-hw-monitor/releases/latest)**

[Features](#features) · [Install](#install) · [Requirements](#requirements) · [Safety](#gpu-control-and-safety) · [Privacy](#privacy) · [Changelog](CHANGELOG.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/pc-view-assembled-dark.png">
  <img src="docs/images/pc-view-assembled.png" alt="PC view showing an open desktop case in 3D, with the processor temperature on the cooler, the graphics card, fans and power supply, and readings for the whole PC beside it (simulated data)" width="880">
</picture>

</div>

Temperatures, clocks, power draw, processes, drives and network share one window. Start with live graphs, open the PC to see where a reading comes from, or rewind to find out what got hot while you were away.

- **Native.** A GTK 4 window and a small background service, with no Electron or web view. Nothing starts at login unless you ask for it.
- **Clear about its numbers.** Missing readings are shown as missing. Estimates are labeled and kept apart from measured values.
- **Read-only until you decide otherwise.** Monitoring needs no root. GPU tuning is optional, tied to one card, and rolls back unless you confirm it.
- **Private.** No telemetry and no account. Your data stays on your machine.

> [!NOTE]
> Every screenshot shows the real app running in an isolated test session with **simulated hardware, processes and history**. The values are not measurements from a real PC.

## Features

[Live overview](#start-with-the-overview) · [PC view](#open-up-the-pc) · [Circuit board](#follow-a-circuit) · [Schematic and history](#trace-power-data-and-heat) · [GPU tuning](#tune-an-nvidia-card) · [All pages](#every-page) · [More screenshots](#more-screenshots)

### Start with the overview

Tiles show the current state of each main component and point out warnings. Click one to go deeper. The graphs below cover anything from the last minute to the last 48 hours.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/overview-dark.png">
  <img src="docs/images/overview.png" alt="Overview page with tiles for processor, graphics card, memory, video memory, drives and network, a drive warning, and six one-minute graphs (simulated data)" width="880">
</picture>

### Open up the PC

**PC view** is a 3D or 2D model you can set up to resemble your own case, cooling and power supply. Click a part to see its readings and what it does. The details panel separates measured values, system info, calculations and your own setup.

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/images/pc-view-dark.png"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/pc-view-dark.png"><img src="docs/images/pc-view.png" alt="The case, radiator, fans, power supply and drives pulled apart in 3D, with the graphics card selected (simulated data)"></picture></a>
      <br><b>Pull it apart.</b> Drag the <b>Explode</b> slider to separate the parts.
    </td>
    <td width="50%" valign="top">
      <a href="docs/images/gpu-inside-dark.png"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/gpu-inside-dark.png"><img src="docs/images/gpu-inside.png" alt="Fans, shroud, heatsink, circuit board and backplate of the graphics card separated, with the GPU die selected (simulated data)"></picture></a>
      <br><b>Look inside.</b> Open the graphics card, motherboard, processor, power supply, cooler or a drive.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/images/pc-build-dark.png"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/pc-build-dark.png"><img src="docs/images/pc-build.png" alt="Step 14 of 19 in the assembly guide, with the graphics card lined up with its PCIe slot (simulated data)"></picture></a>
      <br><b>Build it.</b> Fit the parts one step at a time, or take them out in reverse order.
    </td>
    <td width="50%" valign="top">
      <a href="docs/images/pc-thermal-dark.png"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/pc-thermal-dark.png"><img src="docs/images/pc-thermal.png" alt="Processor, graphics card and drives colored by temperature, with airflow arrows through the case and a rear radiator (simulated data)"></picture></a>
      <br><b>Find the heat.</b> Switch to <b>Thermal</b> to color parts by measured temperature. Gray parts have no reading.
    </td>
  </tr>
</table>

While building, <kbd>PgUp</kbd> and <kbd>PgDn</kbd> change step. Select a part and press <kbd>F</kbd> to turn it through 360° in 3D, then <kbd>Esc</kbd> to go back.

<sub>The models and airflow paths illustrate typical layouts, not your exact parts. Fan motion follows measured speed, slowed down so you can see it. If the GPU reports only a percentage, the speed is marked as illustrative. A reported zero keeps the fan still. In the 3D PC view, fans without readings spin at an estimated speed that varies with temperature when available. This animation never changes the speed of your hardware.</sub>

### Follow a circuit

**Circuit board** puts a graphics card next to its circuit diagram. Select a part in either one and the other finds it too. Four guided tours follow power to the GPU, power to the memory, a frame on its way to the display, and the fan motor.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/power-path-dark.png">
  <img src="docs/images/power-path.png" alt="Last step of the Power to the GPU core tour: the path from the power connector to the GPU is highlighted on a green 3D circuit board and in the circuit diagram, with all nine steps listed (simulated data)" width="880">
</picture>

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/images/circuit-board-dark.png"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/circuit-board-dark.png"><img src="docs/images/circuit-board.png" alt="MOSFET stage Q4 selected on the 3D circuit board and highlighted between its input and output parts in the diagram (simulated data)"></picture></a>
      <br><b>Search for <code>Q4</code></b> to see the transistors that switch 12 V for one phase of the GPU supply.
    </td>
    <td width="50%" valign="top">
      <a href="docs/images/capacitor-dark.png"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/capacitor-dark.png"><img src="docs/images/capacitor.png" alt="Ceramic capacitor C120 selected on a 2D circuit board, with the matching PCIe lane highlighted in the diagram (simulated data)"></picture></a>
      <br><b>Search for <code>C120</code></b> to find a small capacitor on a PCIe lane, what it does and how to recognize it.
    </td>
  </tr>
</table>

<sub>This is an illustrated board with a principle schematic. Placement, traces and electrical values are typical, not read from your card.</sub>

### Trace power, data and heat

**Schematic** connects the parts of the PC and has separate layers for the power path, data buses and temperatures. Switch to **History** to replay up to 48 hours of recorded data, or jump straight to the hottest or busiest moment.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/schematic-dark.png">
  <img src="docs/images/schematic.png" alt="Schematic page in History mode: power supply, processor, memory, graphics card, chipset, drives and network as connected blocks, with a 24-hour timeline and shortcuts to the peaks (simulated history)" width="880">
</picture>

<sub>Values marked ≈ are estimates, including wall draw and power supply losses. Some connector types and links are typical values. Gaps in the history stay gaps.</sub>

### Tune an NVIDIA card

Set a power limit, clock offsets, a temperature target or a fan curve, and save the combination as a profile. Supported Palit lighting has its own page. Everything starts as a draft, and a change you do not confirm is rolled back. Read [GPU control and safety](#gpu-control-and-safety) before you turn this on.

### Every page

| Page | What you get |
|---|---|
| **Overview** | Clickable tiles, warnings and graphs |
| **Sensors** | Live table with min, max, average, sparklines and CSV logging |
| **Charts** | Synchronized cursor, pause and CSV export |
| **Tasks** | Processes by app, list or tree, with CPU, private memory, swap and GPU memory, details for each process, and confirmed termination |
| **Power meter** | Measured GPU, CPU and `hwmon` power, energy totals, and labeled estimates of wall draw and electricity cost |
| **Graphics card** | Clocks, power, PCIe link, VBIOS, fans, limits and GPU processes |
| **Processor** | Clock and load per thread, cache layout, instruction sets and known vulnerabilities |
| **Drives** | SMART and NVMe health, temperature, wear, I/O and partitions |
| **System** | Motherboard, BIOS, memory, operating system and controllers |
| **Network** | Traffic, routing, DNS, Wi-Fi details and listening ports |
| **PC view**, **Schematic**, **Circuit board** | The interactive models and diagrams shown above |
| **Clocks and power**, **Fans** | Optional NVIDIA tuning with drafts and profiles |
| **RGB lighting** | Color, effects and brightness for one supported Palit card, previewed on a 2D or 3D model |

Press <kbd>Ctrl</kbd>+<kbd>K</kbd> to search pages, sensors, settings and actions from anywhere. The app follows your system language and light or dark theme. It is available in English, German, French, Spanish, Brazilian Portuguese, Italian, Polish, Norwegian Bokmål, Swedish, Simplified Chinese and Japanese.

### More screenshots

<details>
<summary><b>Monitoring and tuning</b> · Sensors, Tasks, Power meter, quick search, clocks, fans and lighting</summary>
<br>

<table>
  <tr><th>Sensors</th><th>Tasks</th></tr>
  <tr>
    <td width="50%"><a href="docs/images/sensors.png"><img src="docs/images/sensors.png" alt="Sensors page with current, minimum, maximum and average values and one-minute sparklines for GPU, CPU, memory and drives (simulated data)"></a></td>
    <td width="50%"><a href="docs/images/tasks.png"><img src="docs/images/tasks.png" alt="Tasks page with processes grouped by app, an expanded rustc group and details for one process (simulated data)"></a></td>
  </tr>
  <tr><th>Power meter</th><th>Quick search</th></tr>
  <tr>
    <td width="50%"><a href="docs/images/power-meter.png"><img src="docs/images/power-meter.png" alt="Power meter page with measured power, session energy, estimated wall draw and a five-minute chart (simulated data)"></a></td>
    <td width="50%"><a href="docs/images/quick-search.png"><img src="docs/images/quick-search.png" alt="Quick search over the Overview page, listing temperature sensors with live values (simulated data)"></a></td>
  </tr>
  <tr><th>Clocks and power</th><th>Fans</th></tr>
  <tr>
    <td width="50%"><a href="docs/images/clocks-power.png"><img src="docs/images/clocks-power.png" alt="Clocks and power page with a draft that raises the power limit and both clock offsets (simulated GPU)"></a></td>
    <td width="50%"><a href="docs/images/fans.png"><img src="docs/images/fans.png" alt="Fans page with a draft fan curve, hysteresis band and control points (simulated GPU)"></a></td>
  </tr>
  <tr><th colspan="2">RGB lighting</th></tr>
  <tr>
    <td colspan="2" align="center"><a href="docs/images/rgb-lighting.png"><img src="docs/images/rgb-lighting.png" alt="RGB lighting page with the card preview, color controls and a pending test with Roll back and Keep (simulated RGB controller)" width="440"></a></td>
  </tr>
</table>

</details>

<details>
<summary><b>Models up close</b> · Single part, rear radiator, memory traces and fan motor</summary>
<br>

<table>
  <tr><th>One part on its own</th><th>Rear exhaust with a 120 mm radiator</th></tr>
  <tr>
    <td width="50%"><a href="docs/images/gpu-solo-dark.png"><img src="docs/images/gpu-solo-dark.png" alt="The underside of a three-fan graphics card in 3D (simulated data)"></a></td>
    <td width="50%"><a href="docs/images/pc-rear-dark.png"><img src="docs/images/pc-rear-dark.png" alt="A 120 mm radiator between the push and pull fans at the rear of the case (simulated data)"></a></td>
  </tr>
  <tr><th>Memory and traces</th><th>Fan motor</th></tr>
  <tr>
    <td width="50%"><a href="docs/images/gpu-memory-dark.png"><img src="docs/images/gpu-memory-dark.png" alt="A memory chip and the traces running to the GPU on the illustrated board (simulated data)"></a></td>
    <td width="50%"><a href="docs/images/fan-motor-dark.png"><img src="docs/images/fan-motor-dark.png" alt="Fan rotor removed to expose the copper windings and motor controller (simulated data)"></a></td>
  </tr>
</table>

For the rear radiator, choose **Customize** → **AIO, push-pull** → **Rear**.

</details>

## Install

Download the `.tar.gz` archive and `SHA256SUMS` from the [latest release](https://github.com/bejulian1/agentic-hw-monitor/releases/latest) into the same folder, then run:

```bash
sha256sum --check SHA256SUMS
tar -xzf agentic-rigg-*.tar.gz
cd agentic-rigg-*/
./install.sh --bin-dir "$PWD/bin"
```

Open **Agentic HW Monitor** from the application menu, or run `~/.local/bin/agentic-rigg`. The archive and commands keep the app's earlier name.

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
