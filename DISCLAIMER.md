# Disclaimer

The boring-but-important page. I've tried to write it the way I'd explain it
to someone in Discord rather than the way a lawyer would, and nothing here is
meant to be taken on trust — the source is right there, and I've pointed at
the relevant files wherever it helps.

## Lightforge is not a Blizzard product

It's an independent, unofficial project with no connection to Blizzard
Entertainment. Not endorsed by them, not sponsored by them, not reviewed by
them. They don't know I exist.

World of Warcraft, Battle.net, Hearthstone, Diablo, Overwatch, StarCraft and
Warcraft are trademarks of Blizzard Entertainment, Inc. They appear here
because this is software for running their games, and for no other reason.

## It doesn't give you anything you don't already own

Lightforge contains no Blizzard game files and redistributes none. What it
does is talk to Blizzard's own content servers — the same hosts, the same
protocol, the same files the official client fetches — using **your** account
and **your** subscription.

No account, no game time, no game. Lightforge doesn't provide any of those and
doesn't get around needing them. If you can't download WoW with Blizzard's
launcher, you can't download it with mine either.

## What it touches, and what it will never touch

This is the part I care most about getting right, because it's the first thing
anyone sensible asks about a third-party launcher for an online game.

**Lightforge works entirely outside the game.** It manages:

- the Wine prefix the game runs in,
- files on your disk — downloads, config files, addon folders,
- the lifecycle of the process it starts, and stale ones left behind.

**It never goes inside the game.** No reading or writing `Wow.exe`'s memory,
no injection, no patching the executable, no automating anything you'd
otherwise do with your hands. Not "we don't currently" — this is a design rule
the project is built around, and a feature that needed to cross it wouldn't
get written.

It does read one thing Battle.net leaves on disk: the client's cached copy of
Blizzard's public game catalogue, for game names, which tile a game belongs to,
and a pre-install's release date. It skips anything in it that depends on your
account, such as which games you own.

## The optional Battle.net sign-in

Lightforge can sign you in to World of Warcraft and Blizzard's other games by
itself, without the Battle.net client. It is experimental and **off until you switch it on**, for this reason:

**Use it at your own risk: your account could be suspended.** Blizzard's licence
agreement (section 1.C.ix) only allows programs Blizzard has authorised to
connect to its login server. Lightforge is not one of them, and the server can
tell it is not the official client. Lightforge says so before it switches the
sign-in on. Everything else in Lightforge works without it, and so does playing
through the official client.

If you do switch it on, this is what happens with your account:

- **You sign in on Blizzard's own page**, in your browser or in a separate
  Chrome or Chromium window. Lightforge never sees your password or your
  authenticator code. It gets a login token back from that page.
- **The login token is kept in your desktop's keyring** (GNOME Keyring,
  KWallet, KeePassXC) and nowhere else. Without a keyring there is no sign-in;
  it is never written to a file instead. Anyone holding that token is signed in
  as you, so treat an unlocked keyring accordingly.
- **Lightforge renews the sign-in by itself**, so you don't have to sign in
  again every day. For that it connects to Blizzard's login server when it
  starts and every few hours while it's open, not only when you press Play.
  After a longer break Blizzard wants a page of its sign-in site loaded first.
  Lightforge loads it in Chrome or Chromium without showing a window, with a
  throw-away profile. Without one of the two, or if the page wants something
  from you, Play opens your browser instead.
- **Play trades it for a second token that works once.** That one reaches the
  game through your session's memory-backed runtime folder and the Wine
  registry, where the official client leaves it too, encrypted the same way. It
  is removed when the game closes.
- **It reads the list of games on your account** from Blizzard's account site,
  to let you pick a World of Warcraft account and to mark the games you own.
  The name and region of each World of Warcraft account (`WoW1`, `EU`) and a
  short code for each game are saved in `config.toml`, until you sign out; the
  rest of the list is dropped. It does not read your purchases.
- **None of it reaches me or anyone else.** The sign-in talks to Blizzard and
  to nobody in between.

The rule about never going inside the game holds here too: a small program of
Lightforge's runs in the Wine prefix, puts the token where the game looks for
it, and starts the game. It doesn't touch the game's memory or its files.

**Lightforge offers to uninstall Battle.net** once you have signed in, because
the games Lightforge starts itself no longer need it. It only does that if you say yes. That
deletes the client and its Agent from the Wine prefix. Your games stay, and so
do Battle.net's settings and its own saved sign-in, in case you install it again.

**To undo it**, press Sign out or switch the setting off in Settings ›
Account. Both delete the token from the keyring. Uninstalling Lightforge
does not, so sign out first.

## The honest bit about risk

I'm not going to tell you that you can't get banned for using this, because
nobody can promise that about any third-party software, and anyone who does is
either guessing or selling something.

What I *can* tell you is specifically what the software does, which is
everything above: it manages files and processes around the game and nothing
within it. The optional Battle.net sign-in is where the risk is known, and it
has [its own section](#the-optional-battlenet-sign-in). Your relationship with
Blizzard is governed by their terms of service, not by mine. Choosing to use a
third-party launcher is your call, and the risk — whatever you judge it to be —
is yours.

And since the licence says it in legal language, here it is in plain words:
**this software comes with no warranty of any kind** (GPL-3.0, sections 15 and
16). It moves hundreds of gigabytes and deletes files when you ask it to. It's
beta software written by one person. Keep backups of anything you'd be upset
to lose.

## What leaves your machine

Short version: **nothing about you, unless you press Send on a bug report or
switch on the [Battle.net sign-in](#the-optional-battlenet-sign-in)**, which
talks to Blizzard and nobody else.

There's no analytics, no usage tracking and no crash pings. There isn't even a
panic handler that could send something without you — reports exist only
because somebody filled in a form.

A few requests do go out when the launcher starts, and none says anything
about you beyond the IP address any request reveals: it fetches the game
artwork it shows you from Blizzard, it asks GitHub whether a newer Lightforge has been
released, and if you manage addons with it, it asks for their newest
versions. The GitHub check is a public release listing, and Settings ›
General turns it off; nothing is downloaded from it unless you press Update
on the notice it shows. The addon check only runs for addons set to update
themselves; turning automatic addon updates off in Settings stops it. All
of them are in the table below.

CurseForge lookups go through Lightforge's own server rather than straight
to CurseForge because CurseForge's API needs a key, and a key can't sit in a
public repository or in a binary anyone can unpack. The server holds the key
and caches the answers. The addon files themselves still come straight from
CurseForge's CDN.

The longer version, because "we respect your privacy" is what everyone says
and a list is more useful:

| Who it talks to | When | What they see |
| --- | --- | --- |
| `*.version.battle.net`, `*.cdn.blizzard.com`, `level3.blizzard.com`, `level3.ssl.blizzard.com` | installing, updating, checking for patches, and at startup the logos, icons and backgrounds of the games | Blizzard's own CDN, same as their client |
| `us.account.battle.net`, `account.battle.net`, `us.actual.battle.net` and the Blizzard addresses they redirect to | **only with the Battle.net sign-in on**: signing in, reading the games on your account, pressing Play | your account, your IP address, and that the program asking is not the official client |
| `lightforge.tuxcore.pro` | addon search and updates, matching addons you already have | your IP address, what you searched for, and which addons you have (their ids, or the fingerprints of their folders) |
| `api.mmoui.com`, `cdn.wowinterface.com`, `api.tukui.org`, `api.github.com`, `edge.forgecdn.net` | installing or updating addons | your IP address, by those providers |
| `api.github.com` | checking for new Proton-GE builds | a public release listing |
| `api.github.com` | once at startup, checking whether a newer Lightforge was released | a public release listing |
| `github.com`, `raw.githubusercontent.com` | **only when you press Update** on that notice: the new release, its checksums, or the Arch PKGBUILD | your IP address |
| `bugs.k3nny.tech` | **only when you press Send** | exactly the report shown to you first |

About that last row, since it's the only one that carries anything personal:

- The report shows you its whole contents before it goes anywhere — your
  message, the recent log lines, your GPU and driver, the launcher version,
  and the screenshot if you attached one.
- Your IP is not recorded with it (`send_default_pii = false`), and your
  machine's hostname is replaced with `redacted` before sending — desktop
  hostnames are usually somebody's actual name.
- A screenshot you attach is uploaded to `lightforge.tuxcore.pro` and the
  report carries a link to it. Have a look at what's on your screen first.
- Sending the same report twice in five minutes is refused, and if it can't
  be sent at all it's copied to your clipboard instead of being queued
  somewhere.

If you'd rather read this as code than as a table: it's all in
`crates/launcher-gui/src/report.rs`, `crates/core/src/net.rs` and, for the
sign-in, `crates/bnet`.

## Other people's work

**Proton-GE** is downloaded from [GloriousEggroll's
releases](https://github.com/GloriousEggroll/proton-ge-custom) and checked
against the sha512 published alongside it before anything is unpacked. It's
his project under his licence; Lightforge just fetches and manages it.

**Addons** come from CurseForge, WoWInterface, Tukui and GitHub under their own
terms. I don't host addon code, I don't review it, and I can't vouch for it —
an addon is someone else's program running inside your game. Where an author
has asked not to be distributed by third-party tools, Lightforge says so and
sends you to their page instead of downloading it anyway.

**The icons** in the launcher are [Lucide](https://lucide.dev) (ISC) and
[Simple Icons](https://simpleicons.org) (CC0), listed file by file in
`crates/launcher-gui/assets/README.md`. The Discord and X marks are links to
those services and nothing more — neither company endorses this.

## Questions, or something you want taken down

Come and say so: **[discord.gg/vtTgmUV9Bq](https://discord.gg/vtTgmUV9Bq)**.
That goes for anything on this page — if you represent a rightsholder and
something here is wrong, I'd much rather hear it directly and fix it than find
out some other way.

---

Lightforge is [GPL-3.0](LICENSE). See the [README](README.md) for what it
actually does.
