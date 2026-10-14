<p align="center">
  <img src="assets/lighttm-256.png" width="96" alt="LightTM logo">
</p>

<h1 align="center">LightTM</h1>

<p align="center">A lightweight task manager for Windows 10 and 11, in a single ~0.5 MB executable.</p>

<p align="center">
  <img src="docs/screenshots/white-processes.png" width="800" alt="LightTM Processes page in the light theme">
</p>

---

## Why LightTM?

The Windows Task Manager executable (`Taskmgr.exe`) is about **5.7 MB**. We wanted to find
out how small a task manager could be while keeping the features people use every day.

The answer: **about 0.5 MB, roughly 10× smaller**, with the familiar Windows 11 look, light and
dark themes, and most of Task Manager's pages and actions. Along the way we added a few
things we always missed in Task Manager, such as seeing which process listens on which
network port.

LightTM is written in Rust on top of the plain Win32 API. There is no UI framework, no
runtime to install and no dependency besides Windows itself: one portable `.exe` that
starts instantly.

| | Windows Task Manager | LightTM |
|---|---|---|
| Executable size | ~5.7 MB | ~0.5 MB (icon and 6 languages included) |
| Runtime / framework | Windows UI frameworks | none (plain Win32) |
| Portable (no install needed) | no | yes |

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/black-processes.png" alt="Processes page, dark theme, in Dutch"><br><sub><b>Processes</b>: dark theme, here in Dutch</sub></td>
    <td width="50%"><img src="docs/screenshots/performance.png" alt="Performance page with CPU graph"><br><sub><b>Performance</b>: CPU, memory, disks, Wi-Fi/Ethernet and GPUs</sub></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/netstats.png" alt="Network page listing TCP and UDP connections per process"><br><sub><b>Network</b>: every connection with its process, like <code>netstat -nao</code></sub></td>
    <td><img src="docs/screenshots/proc-details-listeningports.png" alt="Details page with a Listening ports column"><br><sub><b>Details</b>: with the extra <i>Listening ports</i> column</sub></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/startup-apps.png" alt="Startup apps page"><br><sub><b>Startup apps</b>: enable or disable items, last BIOS time</sub></td>
    <td></td>
  </tr>
</table>

## Features

### What you know from Task Manager

- **Processes**: grouped into *Apps*, *Background processes* and *Windows processes*.
  Expandable app groups, process icons, heat-map shading, and column totals for CPU,
  memory, disk, network and GPU. Statuses: *Suspended*, *Not responding*, *Efficiency mode*.
- **Performance**: live graphs with a device sidebar.
  - CPU: overall or per logical processor; speed, cores, caches, uptime.
  - Memory: usage graph, memory composition bar, speed, slots and form factor.
  - Disks: active time, transfer rate, response time, model, capacity and SSD/HDD type.
  - Wi-Fi / Ethernet: throughput, link speed, IPv4/IPv6 addresses.
  - GPUs: engine graphs (3D, Copy, Video…), dedicated and shared memory.
- **Startup apps**: enable or disable startup items, last BIOS time.
- **Users**: per-session resource totals, expand to processes, disconnect, sign off.
- **Details**: PID, status, user name, CPU, memory, architecture, description.
- **Services**: start, stop, restart, open the Services console.
- **Actions**: End task, End process tree, Efficiency mode, Set priority, Set affinity,
  Create memory dump file, Switch to, Restart Explorer, Open file location, Search online,
  Properties, Go to details / service(s), Run new task.
- **Search** across pages (Ctrl+F), refresh (F5), end task (Del).
- **Settings**: theme (system / light / dark), default start page, update speed
  (0.5 s / 1 s / 4 s / paused), always on top, minimize on use.
- **Restart as administrator**: LightTM starts with normal rights and elevates only when
  you need it (top-right button, or offered automatically when an action is denied).

### Extras not found in Task Manager

- **Network page**: every TCP and UDP endpoint with its owning process, the same
  information as `netstat -nao`, but searchable, sortable and with process names and icons.
  A *Listening only* filter shows which process listens on which port.
- **Listening ports column** on the Details page (e.g. `TCP 139, 445; UDP 137, 138`), handy
  for troubleshooting "which process is using this port?".
- **Six languages**, switchable at any time in Settings, independent of the Windows
  display language: English, Nederlands, Français, Deutsch, Español, Italiano.
  By default LightTM follows the Windows display language.
- **Portable**: runs from any folder or a USB stick; settings are stored in
  `HKCU\Software\LightTM`.

### Not (yet) available

- App history
- Startup impact (shown as *Not measured*)
- Analyze wait chain, Debug, UAC virtualization, kernel memory dumps, Select columns

### Good to know

- **Per-process network** usage needs administrator rights (LightTM then uses a kernel
  network trace). Without them the Network column shows "–". The Network page with
  connections and listening ports works without administrator rights.
- The per-process **Disk** column counts all I/O of a process (file, network and device
  I/O), not only physical disk traffic.
- Ending or changing system processes, starting/stopping services and changing
  machine-wide startup items require administrator rights, just like in Task Manager.
  Use *Restart as administrator* when you need them.
- While an elevated LightTM is the active window, keyboard shortcuts of other programs
  that run without administrator rights (screenshot tools, PowerToys, AutoHotkey…) don't
  react. That is a Windows security rule (it applies to Task Manager too), which is why
  LightTM starts without administrator rights by default.
- Works on Windows 11 and Windows 10. LightTM uses the Windows system fonts (Segoe UI
  Variable / Segoe Fluent Icons on Windows 11, Segoe UI / Segoe MDL2 Assets on Windows 10);
  no fonts are bundled.

## Download and install

Download the latest `LightTM-<version>.zip` (or just `lighttm.exe`) from the
[Releases](../../releases) page.

> **The release downloads are not code-signed (yet).** When you start LightTM for the first
> time, Windows SmartScreen may show *"Windows protected your PC"*: click *More info* →
> *Run anyway*. The UAC prompt will show *Unknown publisher*.
>
> Each release includes `SHA256SUMS.txt`. To check that your download is the one GitHub
> built, compare it with:
>
> ```powershell
> Get-FileHash .\LightTM-0.3.0.zip -Algorithm SHA256
> ```
>
> Releases are built by GitHub Actions straight from this repository (see
> [Automated builds](#automated-builds-github-actions)), and you can always
> [build LightTM yourself](#build-from-source).

**Portable**: run `lighttm.exe` from anywhere. Use the *Restart as administrator* button
when you need administrator rights. (To always start elevated: right-click `lighttm.exe` →
*Properties* → *Compatibility* → *Run this program as an administrator*; see the shortcut
note above.)

**Installer**: unzip and double-click `install.cmd` (it asks for administrator rights). It:

- copies LightTM to `C:\Program Files\LightTM` and adds a Start menu shortcut
- registers LightTM under *Settings → Apps*, so you can uninstall it there
- for signed packages only: optionally (it asks first) trusts the LightTM code-signing
  certificate, so Windows shows LightTM as a verified publisher. The certificate is
  self-signed and restricted to code signing: it can't be used for websites or to issue
  other certificates. Unsigned packages skip this step.

`uninstall.cmd` (or *Settings → Apps → LightTM → Uninstall*) removes everything again,
including the certificate trust.

Installer options (run `install.ps1` from an elevated PowerShell):
`-TrustCertificate` / `-SkipCertificateTrust` skip the question; `-RunAsAdmin` makes the
installed LightTM always start as administrator.

## Build from source

Requirements:

- Windows 10/11 x64
- [Rust](https://rustup.rs) (stable, `x86_64-pc-windows-msvc`)
- Visual Studio Build Tools with the **Desktop development with C++** workload (MSVC linker
  and Windows SDK, which provides `rc.exe` and `signtool.exe`)

```powershell
cargo build --release          # target\release\lighttm.exe
cargo test --release -- --test-threads=1 --nocapture
```

The tests read live data from the machine (processes, services, network, GPUs) and are
meant to run on a normal Windows desktop.

### Release package and signing (`packaging/`)

| Script | Purpose |
|---|---|
| `build-release.ps1` | build → sign → `dist\LightTM\` folder + `LightTM-<version>.zip` (`-NoSign` for unsigned; `-PfxPath`/`-PfxPassword` to sign with a .pfx) |
| `sign.ps1` | signs a file with SHA-256 and a timestamp |
| `new-signing-cert.ps1` | creates a self-signed code-signing certificate in your user store and exports the public `.cer`; `-BackupPfx <path>` backs up the private key |
| `make-icon.ps1` | draws `assets/lighttm.ico` (embedded by `build.rs` together with the version info) |
| `install.ps1` / `uninstall.ps1` | the installer (the `.cmd` files start them elevated) |

### Automated builds (GitHub Actions)

- **CI** (`.github/workflows/ci.yml`): every push to `main` and every pull request builds the
  release executable on a Windows runner and keeps it as a downloadable workflow artifact.
- **Release** (`.github/workflows/release.yml`): pushing a tag such as `v0.3.0` (matching the
  version in `Cargo.toml`) builds, packages and publishes a GitHub Release with the zip, the
  exe and `SHA256SUMS.txt`.
  - Optional signing: add the repository secrets `SIGNING_PFX_BASE64` (the `.pfx` file,
    base64-encoded) and `SIGNING_PFX_PASSWORD`. Without them the release is unsigned.

```powershell
git tag v0.3.0
git push origin v0.3.0
```

## Project structure

| File | Purpose |
|---|---|
| `src/main.rs` | window, navigation, page header and toolbar, commands, context menus |
| `src/pages.rs` | rows for the table pages (Processes, Users, Details, Services, Startup, Network) |
| `src/table.rs` | owner-drawn list view: heat-map cells, expand chevrons, two-line headers |
| `src/perf.rs` | Performance page and graph history |
| `src/settings.rs` | Settings page and persistence |
| `src/affinity.rs` | processor affinity dialog |
| `src/sampler.rs` | per-refresh snapshot of processes and system counters |
| `src/ntdll.rs`, `src/pdh.rs`, `src/etw.rs`, `src/sysinfo.rs`, `src/netconn.rs` | data sources |
| `src/procmeta.rs` | per-process path, description, user, icon; app windows |
| `src/actions.rs`, `src/services.rs`, `src/startup.rs`, `src/users.rs` | actions per page |
| `src/i18n.rs` | translations (6 languages) and language detection |
| `src/elevation.rs` | administrator detection and "Restart as administrator" |
| `src/worker.rs` | background sampling thread (keeps the window responsive) |
| `src/theme.rs`, `src/gfx.rs`, `src/util.rs` | Windows 11 theme, drawing, helpers |

## Translations

Corrections and new languages are welcome: all strings live in `src/i18n.rs`, one row per
string with a column per language.

## License

LightTM is dual-licensed under either of

- MIT license ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for
inclusion in LightTM by you, as defined in the Apache-2.0 license, shall be dual-licensed
as above, without any additional terms or conditions.

## Disclaimer

LightTM is an independent project and is not affiliated with or endorsed by Microsoft.
Windows and Task Manager are trademarks of Microsoft Corporation.
