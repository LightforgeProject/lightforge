# Security

## Reporting a vulnerability

**Please don't open a public issue for a security problem.**

Message me privately on **[Discord](https://discord.gg/vtTgmUV9Bq)**: join
and DM me rather than posting in a channel. If you're reading this on a mirror
that supports private security advisories, that works too.

Useful things to include, roughly in order of how much they help:

- what an attacker can actually do with it,
- the steps to reproduce, and whether it needs local access,
- the version (`lightforge --version`) and your distribution,
- a patch, if you have one.

I'm one person doing this in my spare time. I'll acknowledge within a few
days, and I'd rather hear about something half-confirmed than not hear about
it. A false alarm costs me an hour, the other way round costs everyone else
more.

If you want credit when it's fixed, say so and you'll get it.

## What's supported

Lightforge is in beta, so: **the latest release, and nothing else.** There are
no backports to older versions; the fix goes into the next build. The update
check offers it, and replaces the binary itself where it was the one to put
it there (the installer's copy, an AppImage); a distribution package updates
through its package manager.

## In scope

- The launcher and the CLI.
- The services they talk to, which I run: the asset host, the addon proxy and
  the screenshot endpoint behind `lightforge.tuxcore.pro`.
- The optional Battle.net sign-in: anything that lets another website, another
  user on the machine or a log file get at a token.
- Anything that lets a third party put code or files on a user's machine
  through Lightforge.

## Out of scope

- **Blizzard's own services and terms.** If you've found something in their
  infrastructure, they have their own disclosure process and it isn't me.
- **Addon code.** Addons are other people's programs, downloaded from their
  authors' chosen hosts. Lightforge doesn't review them and can't vouch for
  them; a malicious addon is a matter for its provider.
- **Upstream projects**: Proton, Wine, Mesa, the Rust crates in `Cargo.lock`.
  Report those to them, though I'd still like to know if Lightforge makes an
  upstream issue meaningfully worse.
- **Anything needing an already-compromised machine.** If something else is
  already running as your user, it doesn't need Lightforge's help.

## Things that look like bugs and aren't

Worth stating so nobody spends an evening on them:

- **The addon proxy is unauthenticated on purpose.** Anyone who knows the URL
  can use it. It's rate-limited per IP and heavily cached, and it holds no
  user data. The trade-off is deliberate, and the API key behind it never
  reaches the client.
- **Nothing is sent without being asked for.** No telemetry and no crash
  reporting: the one panic hook writes the panic into the local log file.
  A bug report goes out only when somebody fills in
  the dialog and presses Send, and the dialog shows the whole payload first.
  See [DISCLAIMER.md](DISCLAIMER.md#what-leaves-your-machine).
- **Lightforge never sees your password.** You type it into Blizzard's own
  sign-in page.
- **Another program running as you can use the Battle.net sign-in.** The login
  token is in your keyring, and an unlocked keyring answers any program in
  your session. That's how the Secret Service works on Linux, and how browsers
  keep their secrets there too.

## How downloads are trusted

Since "a launcher that downloads and runs things" is the obvious place to
look, here's the model, and it doesn't depend on the network being honest:

- **Game data is content-addressed.** Every file Blizzard serves is named by
  the hash of its own bytes, and Lightforge checks that hash before the file
  counts as present. TLS stops an observer steering the launcher at a
  different *valid* build; the hash check is what stops arbitrary content.
- **Proton-GE is checked against the sha512 published with it** before
  anything is unpacked.
- **Addon packages are verified where the provider publishes a digest**, and
  the archive is only extracted after that. Where no digest is published, the
  download is over TLS from the provider's own host.
- **Version and CDN metadata is fetched over TLS**, not the plain-HTTP port
  Blizzard's older protocol used.

If you can break one of those, that's exactly the report I want.

## How the Battle.net sign-in is kept

The sign-in is optional and off by default; what it does is in
[DISCLAIMER.md](DISCLAIMER.md#the-optional-battlenet-sign-in). It handles two
tokens, and both are as good as a password while they last:

- **The login token** exists in memory and in the keyring. There is no file
  fallback, and the exchange with the keyring is encrypted on the bus.
- **The browser hands it over on `localhost`**, on a random port and a path
  with 128 random bits, so another web page can't slip in a token of its own.
  Requests for any other host name are refused.
- **The sign-in window**, the fallback, is Chrome or Chromium with a throw-away
  profile. It's driven over a pipe, not a debugging port other programs could
  connect to, and the profile is deleted afterwards. The same browser runs
  without a window when Blizzard wants a page loaded to renew a sign-in.
- **The game's token works once.** It crosses into Wine as a file only you can
  read, in `$XDG_RUNTIME_DIR`, which `lightforge-gamelogin.exe` deletes as it
  reads it. In the registry it's encrypted with Windows' own DPAPI, as the
  official client does, and removed when the game exits.
- **Tokens never go into logs or bug reports**, nor do addresses that hold one.
- **Every connection is TLS**, and a redirect away from `battle.net` or
  `blizzard.com` ends the exchange.

## No warranty

Lightforge is [GPL-3.0](LICENSE) and comes with no warranty: sections 15 and
16 say it in the legal wording. Doing my best is a commitment I can make; a
guarantee isn't.
