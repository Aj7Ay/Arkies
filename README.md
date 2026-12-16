# Arkies

A menu bar app for macOS. It keeps your other menu bar icons inside one bat icon, shows live system stats, and can keep your Mac awake.

It is written in Rust directly on Apple's AppKit, with no dependencies. It makes no network calls. It needs no permissions; one optional feature uses Accessibility, and only if you turn it on.

![The Arkies window](docs/window.png)

## Install

```bash
brew tap Aj7Ay/arkies https://github.com/Aj7Ay/Arkies
brew install Aj7Ay/arkies/arkies
arkies
```

Look for the bat in the menu bar; Arkies has no Dock icon. To start it when you log in, right-click the bat, choose **Open Arkies…**, then **General**, and turn on **Open at login** (macOS 13 or later).

To upgrade, run `brew upgrade arkies`, quit Arkies, and run `arkies` again.

To remove it, turn off **Open at login**, quit Arkies, then run `brew uninstall arkies`.

## Menu bar icons

- **Click the bat** to show your icons, and click again to hide them. They hide again after 15 seconds; you can change or turn off the delay.
- **Right-click** (or Control-click) the bat for the menu. **Keep icons visible** leaves the icons out until you hide them.
- **To keep some icons always visible,** open Arkies and choose **App Icons**. There are two ways, described below.
- **Show on hover** shows the icons while the pointer is on the menu bar. It is off at first.

The clock, Control Center and some other system items always stay visible. On a Mac with a notch, a very full menu bar can still run out of room.

If icons ever stay hidden, quit Arkies and they come back: `pkill -x arkies`.

## Icons outside Arkies

**From a list (optional).** On the **App Icons** page, choose **Allow Access…** and turn on Arkies in the Accessibility list. Then click an app to keep its icon outside Arkies, and click it again to put it back. The same list is in the bat's right-click menu, under **Keep outside Arkies**. Your pointer moves for a moment while Arkies moves the icon.

Accessibility is a strong permission: it lets an app see and control other apps. Arkies uses it only to list and move menu bar icons; all of that code is in [`src/mover.rs`](src/mover.rs). You can turn it off at any time in System Settings, under **Privacy & Security**. Because Arkies is not signed by an Apple developer account, macOS may ask again after an update. If it does, remove Arkies from the list and add it again.

**By hand, with no permission.** Choose **Move by Hand…**, hold **⌘**, and drag an icon to the right of the bat. Drag it to the left to put it back. Then choose **Done**. Keep the icon on the menu bar while you drag: if you drop it below the bar, macOS removes it. To get a system icon such as Wi-Fi back, turn it on in System Settings, under **Menu Bar** (or **Control Center** on older versions).

## System Stats

All modules share one compact item in the menu bar. Click a module for its details.

| Module | Menu bar | Details |
| --- | --- | --- |
| CPU | Busy %, graph | History, load average, uptime, each core, top processes |
| GPU | Busy %, graph | History |
| RAM | Used %, graph | History, app/wired/compressed, pressure, swap, top processes |
| Disk | Used %, level | Used/free/total, read and write speed |
| Network | Upload and download speed | History, totals, interface, local IP |
| Battery | Charge %, level | Power source, time estimate, charge cycles |

Readings refresh every 2 seconds and stay in memory. Top processes lists only your own. You can keep the stats always visible, or turn them off completely.

## Keep Awake

Turn it on in **Keep Awake**, choose **Mac only** or **Mac and display**, pick a time, and choose **Start**. It does not stop the Mac from sleeping when you close the lid, and it stops at 15% battery when unplugged.

## Compatibility

Arkies is built for Apple Silicon (macOS 11 or later) and Intel (macOS 10.13 or later). It has been tested only on macOS 26.7 on Apple Silicon. On macOS 27 or later, stats and Keep Awake are available but hiding icons is not, because macOS changed how the menu bar works.

The app is not notarized by Apple.

## Build from source

You need Rust 1.85 or later and Apple's Command Line Tools.

```bash
./build-mac.sh --open     # build for this Mac and open it
cargo test                # run the tests
```

To make a release, set the new version in `Cargo.toml`, `Cargo.lock` and `macos/Info.plist`, then run `./release.sh`. It builds for both kinds of Mac (`rustup target add aarch64-apple-darwin x86_64-apple-darwin`) and updates the formula. Upload the archive from `dist/` to a GitHub release with the tag `v<version>`, and push the formula.

## Credits

Inspired by [Ice](https://github.com/jordanbaird/Ice), [Stats](https://github.com/exelban/stats) and [KeepingYouAwake](https://github.com/newmarcel/KeepingYouAwake). Their code and artwork are not included.
