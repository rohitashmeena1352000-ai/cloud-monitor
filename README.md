# Cloud Monitor

A small Windows app that shows what your `rclone mount` drives are uploading and downloading, live. Built with Rust and egui.

![Cloud Monitor window](docs/screenshot.png)

## Features

- Live progress, speed and time left for each file
- Separate cards for three drives
- Waiting uploads and transfer history
- Cache size, with a warning when the cache disk is full
- "Safe to shut down" status
- Beep when a drive finishes uploading
- Always on top option

## Requirements

- Windows 11
- [rclone](https://rclone.org) mounts with `--vfs-cache-mode full`
- [Rust](https://rustup.rs) and Visual Studio C++ Build Tools (to build)

## Set up your mounts

Each mount needs the remote control API on its own port:

```
rclone mount mega: M: --vfs-cache-mode full --rc --rc-addr=127.0.0.1:5571
```

| Drive name in the app | Port |
|---|---|
| MEGA 1 (M:) | 5571 |
| Google Drive 1 (G:) | 5572 |
| MM_Gdrive (H:) | 5573 |

To change names or ports, edit `DRIVES` in `src/main.rs`.

We recommend a password. Add `--rc-user` and `--rc-pass` to each mount, then create `config.json` next to the app:

```json
{ "user": "yourname", "pass": "yourpassword" }
```

Without a password, use `--rc-no-auth`. Other programs on your PC can then control your remotes.

## Build and run

```
git clone https://github.com/rohitashmeena1352000-ai/cloud-monitor.git
cd cloud-monitor
cargo build --release
.\target\release\cloud-monitor.exe
```

## Note

"Safe to shut down" cannot see files you are still writing. Finish copying and close your files first.