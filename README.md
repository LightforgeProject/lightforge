<div align="center">

<img src="docs/banner.png" alt="Lightforge" width="640">

**A native Linux launcher for World of Warcraft that also runs the rest of Battle.net.**

[![CI](https://github.com/LightforgeProject/lightforge/actions/workflows/ci.yml/badge.svg)](https://github.com/LightforgeProject/lightforge/actions/workflows/ci.yml)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-E9AB28?style=flat-square)](LICENSE)
[![Status: beta](https://img.shields.io/badge/status-1.0.0--beta.16-00B4FF?style=flat-square)](RELEASES.md)
[![Linux](https://img.shields.io/badge/platform-Linux-8A94A3?style=flat-square)](#install)
[![Discord](https://img.shields.io/badge/chat-Discord-5865F2?style=flat-square)](https://discord.gg/vtTgmUV9Bq)

</div>

<img src="docs/play.jpg" alt="The Play page" width="100%">

---

Lightforge installs, updates and starts World of Warcraft on Linux without the
Battle.net client. It downloads straight from Blizzard's servers and keeps the
game the way Blizzard's own client does. If you ever want Battle.net back,
point it at the folder and it takes the game over, no re-download.

Blizzard's other games, such as Diablo, Overwatch, Hearthstone and StarCraft,
get a tile here too. You choose how they run:

- **Through Battle.net**, the default. Lightforge sets the client up for you
  and starts your games in it with one press.
- **Without Battle.net**, experimental. Sign in once on Blizzard's page, and
  Lightforge installs and starts these games itself and signs you in to WoW
  too. Blizzard's terms don't allow this and your account could be suspended,
  so [read this first](DISCLAIMER.md#the-optional-battlenet-sign-in).

## Install

Every package and the installer are on the
[releases page](https://github.com/LightforgeProject/lightforge/releases).

### Debian, Ubuntu, Linux Mint, Pop!_OS

Download the `.deb`, then:

```bash
sudo apt install ./lightforge_*_amd64.deb
```

### Fedora

From [COPR](https://copr.fedorainfracloud.org/coprs/simplykenny/lightforge/),
which keeps it updated with the rest of your system:

```bash
sudo dnf copr enable simplykenny/lightforge
sudo dnf install lightforge
```

Or download the `.rpm` and install it directly:

```bash
sudo dnf install ./lightforge-*.x86_64.rpm
```

### openSUSE

Download the `.rpm`, then:

```bash
sudo zypper install ./lightforge-*.x86_64.rpm
```

### Arch Linux, CachyOS, EndeavourOS, Manjaro, Omarchy

It's on the AUR, as prebuilt binaries or built from source:

```bash
yay -S lightforge-bin   # or: yay -S lightforge
```

### SteamOS, Bazzite and everything else

Download `lightforge-installer.desktop` and double-click it. It fetches the
newest version, verifies it, installs it into your home folder and starts
Lightforge, no terminal needed. Run it again any time to update. GNOME Files
opens it as text instead, so on GNOME, and anywhere else, use a terminal:

```bash
curl -fsSL https://raw.githubusercontent.com/LightforgeProject/lightforge/main/packaging/installer/install.sh | bash
```

Bazzite/Fedora Atomic specific:

```bash
sudo dnf5 copr enable simplykenny/lightforge
sudo rpm-ostree install lightforge
sudo systemctl reboot
```

### AppImage

Download `Lightforge-x86_64.AppImage`, make it executable and start it. It
updates itself in place. Details in [INSTALL.md](INSTALL.md#appimage). ARM64
has its own AppImage and tarball; it is
[experimental](INSTALL.md#arm64).

```bash
chmod +x Lightforge-x86_64.AppImage && ./Lightforge-x86_64.AppImage
```

##

### From source

```bash
git clone https://github.com/LightforgeProject/lightforge.git
cd lightforge
cargo build --release --locked
./target/release/lightforge-gui
```

[**INSTALL.md**](INSTALL.md) has the details: the Steam Deck, the 32-bit
package Battle.net's installer needs, and how to remove Lightforge again.

## Tested distros

🟢 tested and working · 🟠 testing still to do · 🔴 not working

| Distro | Status | Notes |
| --- | :---: | --- |
| CachyOS | 🟢 | AUR, Lightforge was developed on CachyOS |
| Arch Linux | 🟢 | AUR, Tested on hardware |
| Omarchy | 🟢 | AUR, works |
| EndeavourOS | 🟢 | AUR, works |
| Manjaro | 🟢 | AUR, works |
| Fedora | 🟢 | COPR repo / RPM install, Tested on hardware |
| Bazzite | 🟢 | dnf5 copr, Desktop and ROG Ally X, reported by players. |
| SteamOS | 🟢 | install-script, Tested in a VM; a real Steam Deck is next. |
| Nobara | 🟢 | COPR repo / RPM install, Tested on hardware |
| Debian | 🟢 | deb file, works |
| Ubuntu | 🟢 | deb file, works |
| Linux Mint | 🟢 | deb file, works |
| Pop!_OS | 🟠 | same as ubuntu |
| openSUSE Tumbleweed | 🟠 | not tested yet |
| NixOS | 🟢 | nix-flake, works |

If you run it on another distro, or on one of the orange ones, tell me how it
went in [Discord](https://discord.gg/vtTgmUV9Bq) or through the in-app
reporter (`☰ › Report a bug`).

## Requirements

| | |
| --- | --- |
| **OS** | Any current Linux. glibc 2.35+ for the release binaries. |
| **GPU** | Vulkan if you have it; it falls back to software rendering if you don't. |
| **32-bit** | Only for Battle.net, whose installer and client are 32-bit. WoW alone doesn't need it. |

Proton-GE is downloaded and verified by Lightforge itself. You don't need
Steam, Lutris or a system Wine.

## What it does

- **Installs and updates WoW itself:** Retail, Classic, Classic Era,
  Anniversary and WoW: Forever, with their PTR and beta branches. Resumable
  downloads, pre-downloads before a patch, real CASC storage, and
  verification of every stored byte.
- **Finds the games you already have** and adopts them where they are, from
  Lutris, Bottles, Heroic, Faugus or a hand-made prefix.
- **Puts games on any drive** you add, Battle.net's own included, and moves
  them between drives without downloading them again.
- **Manages addons** from CurseForge, WoWInterface, Tukui and GitHub, with
  update channels, changelogs, pinning, and WoWUp import and export.
- **Tunes the game** with the CPU performance profile, MangoHud, Proton's
  Wayland backend and your own environment variables.
- **Sets Battle.net up for you**, then launches its games with one press. The
  in-game shop works too ([how](TECHDOC.md#the-in-game-shop)).
- **Signs you in to your games** when you press Play, without the Battle.net
  client. Experimental, off by default and at your own risk:
  Blizzard's terms don't allow it, and your account could be suspended;
  [read this first](DISCLAIMER.md#the-optional-battlenet-sign-in).
- **Plays well on a controller**, with a handheld mode for the Steam Deck and
  similar devices.
- **Runs only while it's open:** one native binary, no background service,
  nothing running when the launcher is closed.

## What it doesn't do

- **It never sees your password.** You type it into Blizzard's own sign-in
  page, with the optional sign-in too.
- **It never touches the running game.** No memory reads, no injection.
  Lightforge manages the prefix, the files and the process around `Wow.exe`,
  never inside it.
- **No tracking.** No analytics, no crash pings, no Lightforge account. It talks to
  Blizzard's CDN for the games and their artwork, to GitHub for updates, and
  to Lightforge's own server for CurseForge lookups (CurseForge's API needs a
  key that can't live in a public repo). Bug reports only go out when you
  press Send, and you see the whole report first. Every host and what it
  sees is listed in [DISCLAIMER.md](DISCLAIMER.md#what-leaves-your-machine).
- **WoW first.** Other Blizzard games are installed and run by Battle.net. With Lightforge's own
  Battle.net sign-in on, it installs and starts Hearthstone, Heroes of the Storm, Overwatch,
  StarCraft: Remastered and II, Diablo II: Resurrected, III, IV and Immortal, Warcraft I and II:
  Remastered and Warcraft III: Reforged itself.
- **Linux only.**

## How it was built

I wrote Lightforge with [Claude Code](https://claude.com/claude-code), and I'd
rather say so here than have anyone wonder. The architecture and every real
trade-off are my decisions; the protocol work was settled against real CDN
responses, not against what a model believed about TACT; nothing was committed
unread. Judge it on the tests, on a 123 GiB Retail install that Battle.net
adopted and played, and on the code. [TECHDOC.md](TECHDOC.md) goes further into
both the pipeline and the method.

## This is a beta

It has been through full installs of Retail and Classic Era, but it has had
few machines to run on. Expect rough edges on hardware and distros it hasn't
met yet, and please tell me when you find them. Known problems and their fixes
are in [**TROUBLESHOOTING.md**](TROUBLESHOOTING.md); what changed in each
version is in [RELEASES.md](RELEASES.md).

## What's next

I work on this in my spare time, so there are no dates:

- A Flatpak.
- Adding your games to Steam's library.

If something is missing for you, tell me in [Discord](https://discord.gg/vtTgmUV9Bq).

## Documentation

| | |
| --- | --- |
| [INSTALL.md](INSTALL.md) | Installing, the Steam Deck, what each distro needs, removing it |
| [TROUBLESHOOTING.md](TROUBLESHOOTING.md) | Known problems and what to do about them |
| [docs/CLI.md](docs/CLI.md) | The command-line tool: every command, generated from the binary |
| [TECHDOC.md](TECHDOC.md) | How it works underneath |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Reporting bugs, sending patches, the house rules |
| [SECURITY.md](SECURITY.md) | Reporting a vulnerability, and how downloads are trusted |
| [DISCLAIMER.md](DISCLAIMER.md) | Blizzard, the guardrail, and what leaves your machine |
| [RELEASES.md](RELEASES.md) | What's in each version |

## Support the project

Lightforge is free and I build it in my spare time. If you'd like to support
it:

[![Ko-fi](https://img.shields.io/badge/Ko--fi-support-FF5E5B?style=for-the-badge&logo=ko-fi&logoColor=white)](https://ko-fi.com/simplykenny)
[![PayPal](https://img.shields.io/badge/PayPal-support-003087?style=for-the-badge&logo=paypal&logoColor=white)](https://paypal.me/simplykenny)

Telling someone about it works too. Come say hi on
[Discord](https://discord.gg/vtTgmUV9Bq) or [X](https://x.com/simplyKennybtw).

## Legal

Lightforge is an independent, unofficial project, **not affiliated with,
endorsed by, or sponsored by Blizzard Entertainment**. World of Warcraft,
Battle.net and Blizzard Entertainment are trademarks of Blizzard
Entertainment, Inc. Lightforge ships no game content: it downloads from
Blizzard's own CDN with your own account, the same way their client does. See
[DISCLAIMER.md](DISCLAIMER.md) for the rest.

Licensed under [GPL-3.0](LICENSE).
