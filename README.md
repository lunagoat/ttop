# ttop

A calm, visually clean, **Windows 11 Task Manager-inspired** terminal task manager built in Rust for **CachyOS** and Linux.

## Quick Install

```bash
curl -fsSL https://raw.githubusercontent.com/lunagoat/ttop/main/install.sh | bash
```

Requires `git` and Rust (`sudo pacman -S rust` on CachyOS/Arch). Installs to `~/.local/bin/ttop` (override with `TTOP_PREFIX=/custom/prefix`).

### Manual Install

```bash
git clone https://github.com/lunagoat/ttop.git
cd ttop
./install.sh
```

## Features

- **Focused Left Navigation Rail** — Cleanly separated **Overall**, **Processes**, **Performance**, **Services**, and **Details** views (auto-collapses to compact icons on narrow terminals).
- **Overall Dashboard** — Calm at-a-glance cards for CPU, Memory (with composition bar & ZRAM), GPU (with VRAM bar), Storage & Network, System summary, and Top Consumers. Click any hardware card to drill straight into its detailed view.
- **Windows-Style Processes View** — Groups multi-process apps (`▸ Steam (13)`), shows live global totals directly in the 2-line column headers (`CPU`, `Memory`, `Disk`, `GPU`), and uses warm amber heat-shading so heavy processes pop out immediately.
- **High-Resolution Performance Graphs** — Split-pane view with live Braille mini-sparkline cards on the left and gridded 60-second area charts on the right for **CPU** (Overall + Logical Processors grid), **Memory** (with Memory Composition bar & `zram0` compression ratio), **GPU** (NVIDIA via `nvidia-smi` & AMD via `amdgpu` sysfs), **Disks**, and **Network**.
- **Services & Details** — Live `systemd` System/User unit browser with `systemctl status` viewer, plus a flat power-user PID Details table.
- **Full Mouse + Keyboard Support** — Click tabs, click dashboard cards, click column headers to sort, click/double-click rows, scroll anywhere, or use keyboard shortcuts.
- **3 Curated Themes** — Cycle live with `t`: **Mica Dark**, **Nord**, and **OLED Dark**.

## Usage

```bash
ttop
ttop --tab performance --theme nord
```

- `--tab <overall|processes|performance|services|details>` — Start on a specific view
- `--theme <mica|nord|oled>` — Choose initial theme

## Controls

| Input | Action |
|---|---|
| `1`–`5` / `Tab` / Click rail | Switch between Overall, Processes, Performance, Services, Details |
| `/` or click search bar | Filter processes, PIDs, commands, or services |
| `↑` `↓` / `j` `k` / Scroll | Move selection |
| `Enter` / `Space` / Double-click | Expand/collapse app group or inspect details |
| `Del` / `x` / Click `End task` | Open safe confirmation dialog (`SIGTERM` / `SIGKILL`) |
| `g` | Toggle Grouped vs Flat process view |
| `v` | Toggle CPU Overall graph vs Logical Processors grid |
| `u` | Toggle System vs User `systemd` services |
| `+` / `-` | Adjust process `nice` priority |
| `p` / `s` | Pause/resume updates or cycle update speed |
| `t` | Cycle color theme |
| `?` | Show full help overlay |
| `q` / `Ctrl+C` | Quit |
