# Anti-AFK

A small Windows app that stops Roblox from kicking you for being idle. Written in Rust with [Tauri](https://tauri.app).

![Anti-AFK switched on and switched off](docs/screenshot.png)

## Download

Get `Anti-AFK.exe` from the [latest release](../../releases/latest), put it in a folder of its own and open it. There is nothing to install.

The app is not signed, so Windows may show a SmartScreen warning the first time.

## Features

- Moves every 1 to 19 minutes: jump, look around, zoom or take a step
- Works while Roblox is minimized, and puts you back in the window you were using
- Can skip while you are playing and wait while you are typing
- Handles several Roblox windows
- Can turn on when Roblox opens, turn off after a number of hours and keep the PC awake
- Shows how long you have been in your server and plays a sound when the connection drops
- Global shortcut (F8 by default), tray icon, small window and dark screen

## Good to know

- **Use it at your own risk.** Some games do not allow anti-AFK tools. Check the rules of the game you play. The app does not try to hide itself.
- Roblox comes to the front for a second or two for every movement. If you type at that exact moment, a key can end up in the game.
- It presses normal keys and reads Roblox's log file. It does not change Roblox or its files, and the app itself sends nothing anywhere.
- Settings are kept in a `data` folder next to the app.

## Build it yourself

You need [Rust](https://rustup.rs) with the MSVC build tools.

```
cargo build --release
```

The app ends up in `target/release/anti-afk.exe`.

Not affiliated with Roblox Corporation.
