# Lightforge release notes


## 1.0.0-beta.16

Lightforge 1.0.0-beta.16 can work without Battle.net. With the new, experimental sign-in it signs you in to World of Warcraft when you press Play, and it installs, updates and starts twelve more Blizzard games itself. It is off until you switch it on, and it is at your own risk: Blizzard's terms do not allow it, and your account could be suspended.

- New: Sign in without Battle.net, in Settings, Account. You sign in once on Blizzard's own page in your browser, and Lightforge never sees your password. After that Play starts your games signed in. The sign-in is kept in your desktop's keyring, and without a keyring it does not work. Sign out, or switch it off, and it is deleted. DISCLAIMER.md on GitHub says exactly what it does with your account: read it before you switch it on.
- New: with that sign-in on, Lightforge installs, updates, repairs and starts these games without Battle.net: Hearthstone, Diablo II: Resurrected, Diablo III, Diablo IV, Diablo Immortal, Warcraft I: Remastered, Warcraft II: Remastered, Warcraft III: Reforged, Heroes of the Storm, Overwatch, StarCraft: Remastered and StarCraft II. With it off they run through Battle.net as before.
- Tested with a real account so far: World of Warcraft, Hearthstone, Diablo II: Resurrected, Warcraft I: Remastered and Warcraft III: Reforged. The other games are new and have not been played yet, so please report how they go.
- If you have several World of Warcraft accounts, you pick the one a game plays on next to its region, and Lightforge remembers it for each game.
- Lightforge renews the sign-in by itself. After a longer break Blizzard wants one of its pages loaded first. That happens out of sight if Chrome or Chromium is installed, otherwise Play opens your browser.
- While the sign-in is on, Battle.net is hidden in Lightforge, and Lightforge offers to uninstall it. Your games stay. Call of Duty and other games Lightforge cannot start itself still need Battle.net, so switch the sign-in off to play those.
- New: a Games page. It shows every game with its icon, which ones you own and have installed, and which come with Xbox Game Pass. It replaces the All Games list.
- Logos, icons and backgrounds now come straight from Blizzard, not from Lightforge's own server.
- Switching games is smoother. One game's background fades into the next, and Play shows as soon as Lightforge has looked at the disk, without waiting for Blizzard's version server.
- Starting Lightforge without a network no longer loses the artwork it had already saved.
- Deleting leftover high-resolution textures now keeps downloads, repairs and Play waiting until it is done. Before, they could run at the same time and damage the game's files.
- Repair Battle.net now stops if it cannot read Battle.net's list of games, instead of reinstalling without them.
- Uninstalling one WoW version no longer drops what Battle.net had recorded about the others in the same folder.
- A download that fails half way, for example on a full disk, keeps what it had already fetched.
- Changing an addon's settings while addons are updating no longer loses the change or the update. Fast typing in the addon search always ends on results for what you typed last, and never on another game's.
- Closing Lightforge waits for a move of the Wine prefix to finish, and Setup no longer runs while a game or a download is using the prefix.
- Downloads and scans do less repeated work, and Lightforge no longer writes its settings to disk on every key you press.
- Command line: lightforge uninstall now does the same as the launcher. It refuses while the game runs, frees the space the game no longer shares, and removes the game from Battle.net's list.

## 1.0.0-beta.15

Lightforge 1.0.0-beta.15 is a fix update. The high-resolution texture switch is gone, addons no longer update the moment Lightforge opens, and multi-boxing works in Seamless Battle.net Mode when a game has a Proton build of its own.

- The High-resolution textures switch is gone from Game Settings and the install dialog. Battle.net offers the texture pack for no WoW game but MoP Classic, and on WoW Forever it was a 37 GiB download that looked like an update. If you switched it on before, Game Settings shows how much of it is on disk, with a Delete button. Thanks to Diztiler for the report.
- Addons no longer update as soon as Lightforge opens. The automatic pass now runs the first time you press Play for each game, and the status line says updating addons while it does. Thanks to strucky for the report.
- If that pass fails, for example without a network, or is skipped because the game was already running, it runs again on the next Play instead of waiting for Lightforge to restart.
- Addons that Recognise them takes over from another program, like the CurseForge app, no longer update by themselves, so the two programs do not both download every update. Switch it on for each addon that Lightforge should keep current.
- Multi-box in Seamless Battle.net Mode: Launch additional client now works when the game has its own Proton build in Game Settings. Extra clients now run under the build Battle.net started the first one with, instead of stopping with "runs under another Proton build".
- The note about unfinished setup has an Ignore button that keeps it away for good, and Settings, General has a switch to bring it back. The note no longer covers the Battle.net button at the right end of the games band. Thanks to justinnamilee for the report.
- Close Battle.net and tools when Lightforge closes now also closes Game Tools that start through a small launcher under another name, like Forever Profiteer, which kept the prefix open before. Thanks to unsiria-creator for the report.
- New switch in Settings, Downloads: Update before starting from the command line, for update_on_play. With it on, lightforge play updates the game and its addons before it starts.

## 1.0.0-beta.14

Lightforge 1.0.0-beta.14 adds multi-boxing, a history of addon updates, and PLAY through Battle.net in Seamless Battle.net Mode. It also fixes Battle.net's login window showing no text on some systems, and Lightforge opening on the Setup page at every start.

- New: multi-box. Switch it on in Game Settings, Multi-box, and choose how many clients PLAY starts, up to five. While a client runs, Launch additional client starts one more, and a list beside PLAY stops each client on its own. Extra clients open in a window with their own copy of the game's settings, and you log in to each one yourself. STOP ends them all. This is for games Lightforge installs.
- New: a History tab in the addon manager. It lists every addon update, from which version to which, and whether it ran by itself or by hand. A CurseForge entry has a Changelog button that opens the notes for that version. Thanks to Quiley for the idea.
- Seamless Battle.net Mode: PLAY now starts the games Lightforge installs through Battle.net, the way Battle.net's own Play button does. Launch via Lightforge, under PLAY, still starts the game directly with Lightforge's Game Settings.
- Lightforge no longer opens on the Setup page at every start when part of setup is missing, like a Battle.net install that failed. It opens on Play, and a small note says what is missing, with a button that leads to Setup.
- Fixed Battle.net's login window showing no text when the 32-bit FreeType or Fontconfig libraries are missing. Battle.net then runs in Steam's runtime, as it already did without 32-bit GnuTLS, so nothing has to be installed next to your system packages. That needs Steam with SteamLinuxRuntime_4. lightforge doctor lists the 32-bit libraries that are missing.
- New setting: Close Battle.net and tools when Lightforge closes, in Settings, General. It closes everything left in the Wine prefix, but nothing while a game runs. Off by default. It is meant for desktops without a system tray, like COSMIC, where Battle.net and Game Tools hide out of reach.
- Setup now looks for Battle.net and games already on the computer first and asks where things go afterwards, so the drive of a WoW install it found is already in the list. Thanks to raggi for the idea.
- Command line: with update_on_play = true in config.toml, lightforge play updates the game, and its addons if the addon manager is on, before it starts. Thanks to Toofy for the idea.
- A damaged index file in a game's folder no longer blocks downloads, repairs and scans with an error that pointed back at itself. Lightforge now names the file, and Scan and Repair replaces it and downloads about a sixteenth of the game again. Before, the only way out was a full download.
- Free up space and every finished download now remove index files no installed version uses. On a store that has seen many patches that was about 470 MiB. A paused download keeps its files.
- Uninstalling a game now removes its records before its files, so an uninstall cut short no longer leaves a game Lightforge thinks is there. Its addon list goes with it, so a reinstall no longer says addons are up to date when none are there.
- A move to another drive cut short by a crash or power loss is picked up at the next start. The command line refuses to move a game while the Lightforge window is open.
- A damaged Battle.net settings file is now set aside, instead of stopping PLAY and every other launch.
- Restoring backed-up game settings that was cut short now puts the account folder back at the next restore or launch.
- A first start after a download no longer shows the game's own language picker: the game is set to the language you picked in Lightforge.
- Bug reports now replace account and character names found in the game's settings folders.
- Add to Steam works with Flatpak Steam and Snap Steam. Flatpak Steam needs one permission, and Lightforge shows the command for it.
- On X11 without a compositor the splash screen is drawn solid instead of showing what is behind it. Lightforge no longer fails to start when WAYLAND_DISPLAY points at a Wayland session that is gone.
- Proton downloads are checked to hold the build they are named for, Lightforge updates, Proton and the Battle.net installer have a size limit, and addons only download over https. If Steam's runtime container cannot start because the system blocks user namespaces, Lightforge says so and names the setting.

## 1.0.0-beta.13

Lightforge 1.0.0-beta.13 is a hotfix for one bug: a game that stops at "Failed to load ui toc list" right after it starts.

- Fixed Scan and Repair and Deep Scan passing game files that the game cannot read, so neither a repair nor a download ever fetched them again. WoW then stopped at start with ERROR #134, "Failed to load ui toc list". If that happened to you, close the game and run Scan and Repair once: it now finds those files and downloads them again. Thanks to strucky for the report and for running the test scripts.

## 1.0.0-beta.12

Lightforge 1.0.0-beta.12 makes Seamless Battle.net Mode steadier and adds a few things around it. Battle.net's own games show their updates as soon as Blizzard releases them, games get Steam-style launch options, and the addon manager is now something you switch on. Lightforge is also on the AUR now.

- Battle.net's own games, like Hearthstone, now say Update via Battle.net as soon as Blizzard releases a patch, even while Battle.net is closed, and with Seamless Battle.net Mode on or off. Lightforge runs the update, shows its progress and starts the game when it is done. Your own auto-update setting for that game is put back afterwards.
- New: launch options in Game Settings, like Steam's. One line with %command% where the game goes, for example to put gamemoderun in front of it or start a program beside it. For games Battle.net starts, the line runs once the game is up.
- The addon manager is now off on new setups. Tick it in the setup's Games step, or switch it on later in Settings, General. Existing setups keep it on.
- Fixed Lightforge saying a game was up to date when Blizzard had already released a patch for the region you log into. It now checks the region picked on the play card. Blizzard released Forever 1.60.1.70888 to NA a day before EU, so NA players on an EU setup could not play.
- Fixed starting a game through Battle.net with Start Battle.net minimized on sometimes quitting Battle.net instead of starting the game.
- On desktops without a system tray, like Hyprland or GNOME without the AppIndicator extension, closing Battle.net's window now quits it instead of hiding it where nobody can reach it. Its window no longer flashes up when a game starts.
- Battle.net's error messages and sign-in prompts now stay on screen during a launch instead of being hidden with the window.
- Seamless Battle.net Mode: starting Battle.net, launches, downloads and repairs now take turns in the Wine prefix, so pressing Play while Battle.net is still starting no longer closes it or starts it twice. A Battle.net window you have open is left alone.
- Turning Seamless Battle.net Mode off now puts back Battle.net's own settings, like notifications and auto-update, as they were before, instead of fixed defaults.
- If Battle.net quits or crashes while starting or during a launch, Lightforge now notices within a second or two and says so. Stopping Lightforge from a terminal or at logout closes Battle.net too.
- Closing Lightforge while a game runs now closes it right away instead of waiting for the game to end.
- A repair no longer downloads every install file again, and Pause now stops a download that is still planning instead of a minute or two later.
- Downloads now skip a Blizzard download server that keeps failing, read the game's index once instead of several times, and use less memory while planning.
- Moving a game to another drive keeps its addons managed, with their update checks.
- Proton downloads, Lightforge updates and artwork now refuse a redirect from https to plain http, and an archive with files that would land outside its folder.
- Fixed the 32-bit runtime commands shown on openSUSE, and menu entries for an install in a folder with spaces in its name. The deb, rpm and AUR packages now ask for the same dependencies.
- Arch: Lightforge is on the AUR, as lightforge-bin (prebuilt) or lightforge (built from source). Thanks to BrianAllred for maintaining it.
- NixOS: the flake builds again, there is a CLI-only package, Battle.net gets the 32-bit FreeType it needs, and Add to Steam no longer points at a path the garbage collector deletes.

## 1.0.0-beta.11

Lightforge 1.0.0-beta.11 is a fix update, almost all of it from your GitHub issues and bug reports. Addons that need other addons now bring them along, big voice packs install, and Lightforge and Battle.net no longer get in each other's way over the game files. It also adds moving the Wine prefix to another drive and a way to repair Battle.net without losing anything.

- Addons that need another addon now install it too. Questie brings QuestieDB and QuestieTrace, and voice packs bring the voiceover addon they belong to. If you already have Questie, press Re-install on it or wait for its next update. Thanks to spartan195 for the report.
- Big addons install now. Voice packs of up to 4 GiB are downloaded to disk instead of into memory; the old limit was 256 MiB. Thanks to Zagitta for the report.
- A GitHub link to one pack of a repository that ships several, like a spoken-wow language pack, now installs that pack instead of the main addon. Thanks to snakeeater98.
- Get it from GitHub now only shows when the author's repository still has a release to install. Thanks to xalvor for the report.
- New: move the Wine prefix, and Battle.net inside it, to another folder or drive, in Settings, Storage. Your games, settings and sign-in come along. Keep that drive mounted: without it games cannot start, and Lightforge says so instead of quietly building a new prefix. Also in the command line as lightforge prefix-move. Thanks to spartan195 for the idea.
- New: Repair Battle.net in Settings, Setup, for when Battle.net no longer starts or its Agent "is sleeping". It reinstalls Battle.net and keeps the list of installed games, your settings and your sign-in, so nothing has to be located again. Thanks to spartan195 for the idea.
- Downloads, repairs and other work on the game files now close an idle Battle.net first, and a download waits while Battle.net is in use. Battle.net and Lightforge writing the same files could leave games that Battle.net would no longer start, and it is one more reason Battle.net asked to update a game Lightforge had just updated.
- NVIDIA features in Game Settings now has three choices: Proton's choice, On and Off. Off really turns it off now; GE-Proton had it on for every game. It also shows on the open-source driver, where Off is worth a try if a game freezes the whole system.
- Game Tools: a program can now be moved to another game, and Find in the prefix lists programs that are already installed, like an HSReplay installed under the wrong game.
- Bug reports now include Battle.net's lines about starting and installing games, and the end of Lightforge's own log, so a game that will not start through Battle.net can be traced. Nothing about your account is sent, and the report shows everything before you send it.

## 1.0.0-beta.10

Lightforge 1.0.0-beta.10 is the update for the WoW Forever launch. It fixes the problems that came up around Forever and Battle.net, and from your bug reports. It also adds Seamless Battle.net Mode, still experimental, which keeps Battle.net ready in the background so games that go through it start right away.

- New: Seamless Battle.net Mode (Experimental), at the top of Settings, General. Battle.net starts hidden with Lightforge and stays signed in, so games that start through it open in about a second instead of waiting for it to sign in. It needs a saved sign-in. World of Warcraft does not go through Battle.net, so it starts no faster.
- In that mode a dot on the Battle.net button shows its state: blue while signing in, yellow when it needs you, green when ready. Pressing the button shows the window.
- In that mode Battle.net closes with Lightforge, unless a game or its window is open. It gets out of the way for downloads, repairs and moves and comes back afterwards, its notifications stay off, and games it starts use its Proton version.
- In that mode, when Battle.net has an update for one of its own games, the button says Update via Battle.net. Lightforge shows the progress and starts the game when it is done, and you can play something else meanwhile.
- Start Battle.net minimized never actually worked. It does now: Battle.net starts in the system tray with no window, and goes back there if it comes up during a launch.
- Added Game Tools: a Tools tab for running side programs like Wowhead's client or HSReplay beside your games.
- Added a login region picker on the play card: choose EU or NA per game. It only changes where you log in, not what is installed.
- A new Lightforge version is now offered on every start until you install it.
- Updates now store the files the game would otherwise fetch by itself on first launch, about 190 MiB. This may also help when a game would not start after an update.
- Battle.net should no longer ask to update a WoW version Lightforge just installed, which also blocked starting it through Battle.net. Games keep the old state until Lightforge next updates them.
- Fixed clicks landing above the buttons on KDE Plasma with fractional scaling, until the window was resized. Thanks to wormsparty for the report and roethlar for tracing it and testing the fix.
- A launch through Battle.net that starts nothing now says why and releases the button, instead of holding it for three minutes.
- Fixed pressing Play via Battle.net right after closing a game doing nothing. Lightforge now waits until Battle.net has noticed the game is gone.
- Fixed Deep Scan reporting healthy games as damaged, and offering a repair that would have removed Battle.net's own data. This affected games Battle.net installed or updated.
- Get it from GitHub on addons now says why it failed when the author's link is out of date, instead of "this project no longer exists". Thanks to xalvor for the report.
- Diagnostics now reports the versions bundled with your Proton, and warns about the open-source NVIDIA driver.
- A crash can no longer leave a damaged drive marker or catalogue cache behind.
- On NixOS the flake now starts Lightforge through steam-run-free, which has the 32-bit loader Proton needs, and the 32-bit advice shown there is corrected.

## 1.0.0-beta.9

Lightforge 1.0.0-beta.9 is a smaller update before WoW Forever launches. Lightforge is now also an AppImage, has experimental ARM64 builds and an interface size setting, and keeps your computer awake while games download. It also fixes a few things found in a review of the code, among them one way moving a game could lose it.

- Lightforge is now also an AppImage: one file to download, make executable and start, and it updates itself. See INSTALL.md.
- Experimental ARM64 builds: an AppImage and a tarball, and the installer picks them on ARM. Lightforge installs Blizzard's native ARM64 client there, and Battle.net runs through the FEX emulator that GE-Proton's ARM build brings. Nobody has run it on ARM hardware yet, so tell me how it goes.
- Added an Interface size setting in Settings, General. The window grows or shrinks with it right away, without a restart, and never gets bigger than your screen.
- Your computer no longer goes to sleep while a game downloads, moves or gets repaired.
- When a download finishes or stops while Lightforge is in the background, you get a desktop notification.
- Added Clear Cache to Game Settings. Clearing the game's Cache folder fixes many display and addon errors; the game builds a new one on its next start.
- The addon list now says how many addons are pinned and not checked for updates, and has an Unpin all button.
- Lightforge now uses far less CPU while a game is running. It used to check for the game's exit several times a second.
- Fixed a case where moving a game to another drive could offer to remove the only copy as a leftover.
- A download that fails for a game you are not looking at now shows its error with the game's name, instead of disappearing.
- Fixed the WoW Forever icon missing in the Add game list and in setup.
- Proton installed system-wide, like CachyOS's proton-cachyos package or the AUR's GE-Proton, is now found, with or without Steam.
- If GE-Proton11-9 is installed, Lightforge still fetches GE-Proton11-7, the version it is tested with. 11-9 breaks the Battle.net installer.
- Arch and CachyOS: the 32-bit command Lightforge suggests is fixed. Arch's wine is 64-bit only now, so it suggests lib32-gnutls, lib32-freetype2 and lib32-vulkan-icd-loader instead.
- The .deb and .rpm now install on Ubuntu 22.04, Mint 21 and other systems with glibc 2.35.
- Lightforge now builds on NixOS as a Nix flake. Thanks to Toofy for it.
- python3 is now listed as a dependency in every package, and Diagnostics checks for it. Proton cannot start without it.
- Diagnostics now shows the full advice for your distribution, including the multilib note on Arch.
- Settings are now saved readable only by you.
- Bug reports from Settings no longer send environment variable values that could be private.
- Addon pages and descriptions can only open web links now.
- The self-update finds more terminals, and the installer refuses machines it has no build for.
- The settings cog has a new icon.

## 1.0.0-beta.8

Lightforge 1.0.0-beta.8 is a bigger update, mostly stability and bug fixes, many of them from your bug reports. Thank you for sending them. It also brings a few new things: running two games at once, quitting Battle.net from Lightforge, and moving a game to another drive.

- Fixed starting a second game while one is already running. Each running game now has its own STOP button, and stopping one leaves the others alone.
- The Battle.net button shows a green dot while Battle.net is running. Its menu brings the window back or quits Battle.net. Quitting leaves running games open, and asks first while one is running.
- Fixed an Issue where imported addons get version pinned by default, they are no longer pinned now.
- When a Proton folder holds files from two different versions, setup now says so instead of showing Wine errors, and offers to install a fresh copy. The Proton window can install Lightforge's own copy of a version another tool installed.
- The language you picked during setup can now be changed in Settings,
  Downloads. Installed games keep their language; Modify Install changes it per game.
- When a new Lightforge version is known, Settings, About shows an Update now button, even after the notice was closed.
- Games can be moved to another drive. A failed move offers to remove the copy it left behind.
- Pre-downloads: when Blizzard lists the next patch ahead of time, the play page offers to download it early.
- Added Diagnostics in Settings, About, and lightforge doctor in the terminal: a list of system checks to copy into a bug report.
- Added an Open Folder button to the addon manager.
- Lightforge now keeps a rolling log in the background, for bug reports.
- Opening Lightforge a second time brings the open window to the front
  instead of starting another one.
- NVIDIA: Battle.net's missing 32-bit driver libraries are detected with the command to install them, and Game Settings has switches for PRIME offload on hybrid laptops and for NVAPI.
- NVIDIA and Mesa shader caches are now kept per game.
- Settings backups can restore a single account's settings.
- Addons: the version is shown instead of the file name, folders shared by two addons are flagged, and missing dependencies are listed.
- Removed enGB and ptPT from the languages. Blizzard ships no game files for them, so a download in either language fetched nothing.
- A download that stops now says why.
- Fixed installing an addon for a game that is not installed creating an empty game folder.
- Fixed Vulkan drivers not being found in some places the loader looks.
- Fixed the game writing its log files into whatever folder Lightforge was started from.
- Downloads and the game store were hardened against damaged or unexpected data from the network and from disk.

## 1.0.0-beta.7

Lightforge 1.0.0-beta.7 fixes the Battle.net install on SteamOS and the
Wine prefix hang on fresh setups. It also adds a way to stop a running game,
a rebuilt Game Settings window, and a Proton installer.

- Fixed the Battle.net installer on SteamOS. It refused to connect to
  Blizzard's servers because the system has no 32-bit gnutls library. Thanks
  to Shjnzzo for finding the cause.
- Fixed fresh setups hanging at "Wine prefix" with GE-Proton11-9. Lightforge
  also uses the tested Proton build unless you pin another, and fetches it
  for installs that predate it.
- Fixed setups failing because of a stale wineserver or Wine paths left by
  another install.
- The PLAY button now turns into a STOP button while a game is running.
- Playing a game no longer closes Battle.net.
- Lightforge can now update itself from the update notice.
- Added a new window to install Proton versions: Steam Proton, Proton-GE and
  Proton-CachyOS, in separate tabs.
- Game Settings is rebuilt and groups Performance, Graphics, Environment,
  Game, Proton, Addons and Backups. It closes when you click outside it.
  Game Optimizations are gone, and so is the News page.
- The cog menu now follows Battle.net's order, with version and language
  dialogs. The language switcher works correctly after many switches.
- Shader cache variables now match what DXVK 3 and VKD3D read, so the
  per-product cache holds files and Clear works.
- Proton versions in use, or not managed by Lightforge, now show as greyed
  buttons that say why.
- Waiting for Battle.net's game list before handing off a launch fixes games
  that started before it had loaded.
- Controller navigation was adjusted throughout.
- Downloads, install paths and uninstall were hardened.
- WoW Forever beta is no longer offered once the live version is available.

## 1.0.0-beta.6

Lightforge 1.0.0-beta.6 is a stability release, built almost entirely from
your bug reports. Thank you to everyone who sent one.

- Fixed Battle.net and Play refusing to start because "a game is running in
  the prefix" when no game was running. Helper processes Proton leaves behind
  after a game closes no longer count as a game.
- Fixed Scan & Repair refusing to run with "close wineserver first". It now
  shuts the prefix down by itself, and only asks you to close a running game
  or Battle.net.
- Fixed the display scale on handhelds in Game Mode (ROG Ally, Steam Deck and
  others running through gamescope). Lightforge now fits the screen instead of
  being drawn several times too large.
- Games installed before Lightforge, like Diablo IV, now switch from
  "Install via Battle.net" to "Play via Battle.net" as soon as Battle.net
  finds them, without restarting Lightforge.
- Setup now finds WoW installs made with Faugus.
- The addon manager now marks addons whose authors have disabled third-party
  downloads, and offers the author's own GitHub release instead where there
  is one. Addons that could not be installed can now be dismissed.
- Lightforge is now available from Fedora COPR, so Fedora users can install
  and update it with dnf.
- The Settings page has a new, cleaner look: every option has a short
  description, switches instead of checkboxes, and related options grouped
  together. Opening a dropdown no longer jumps back to the top, and the list
  on the left follows you to the last section.
- Under the hood, the code is now split into smaller files, to make future
  changes easier and safer.


## 1.0.0-beta.5

Lightforge 1.0.0-beta.5 is a big one: full controller support for the Steam
Deck and Steam Machine, safer handling of your game files and addons, and
error messages that tell you how to fix the problem.

- Handheld/Console Mode. On SteamOS, setup asks whether this is a handheld or
  console (Steam Deck, Steam Machine) or a desktop PC running SteamOS, and
  Settings > General has the same switch on any system. With it on, Lightforge
  runs fullscreen, with buttons, tabs and game tiles sized for touch and
  gamepad.
- Full controller support in Handheld/Console Mode, setup wizard included. The
  D-pad, the left stick, A and B work out of the box, and text fields bring up
  Steam's on-screen keyboard. WoW: Forever plays well on a controller, so it
  mattered to me that Lightforge does too.
- Settings > General can add Lightforge to your Steam library with its own
  artwork, so it starts from Game Mode like any other game.
- New installer for SteamOS, Bazzite and other systems: download
  lightforge-installer.desktop from the releases page and double-click it. It
  downloads the newest version, verifies it, installs it into your home folder
  and starts Lightforge, with no terminal needed. Run it again any time to
  update.
- New game optimization for WoW: Forever that turns on its controller mode.
- Errors now say what to do. Common problems like a full drive, a lost
  connection or damaged game files come with a suggestion, and where possible
  a button that fixes it.
- Settings is now one page. The list on the left jumps to each section and
  marks the one you are reading.
- The cog next to Play now opens Game Settings: the game's Proton, its addons
  and its backups in one place. The cog menu itself is shorter.
- Your WoW settings folder (WTF) is backed up before the first launch of each
  new build. Five backups are kept per game, and you can restore or delete
  them in Game Settings.
- Drag games along the game bar to put them in any order, for example WoW:
  Forever first or Retail last.
- Right-click a game in the game bar to remove it. "Add a game" is now "All
  Games", and opening a game there no longer adds it to the bar until you
  install or play it.
- WoW: Forever now gets the addons made for its own game version.
- Addon updates can no longer lose an addon. The new version is fully written
  before the old one is replaced, so a full disk or a failed write leaves the
  installed addon as it was.
- A failed or interrupted Proton-GE install no longer leaves a broken
  half-installed build behind.
- Uninstalling a WoW version now frees all of its space by compacting the game
  data it shared with your other versions. Settings > Storage can also free
  game data that no installed version uses anymore.
- Only one task can write to a game's files at a time, so a download, a repair
  and a launch can no longer overlap.
- Settings you change in the game's own options now stay yours. Lightforge's
  optimizations no longer overwrite them at the next launch.
- Bug reports now have categories, and a contact address is required so I can
  reach you for follow-up testing.
- Bazzite, Silverblue and other Fedora Atomic systems now get working setup
  advice (rpm-ostree instead of dnf), and INSTALL.md explains how to install
  Lightforge there.
- Lightforge starts faster: it opens with the artwork it already has instead
  of waiting for a check.
- lightforge-gui --version now prints the version instead of starting the
  launcher.
- General stability and bug fixes.


## 1.0.0-beta.4

- Added the WoW: Forever stress test. It sits beside the beta in Forever's
  version picker, which stays on the beta until Forever launches.
- WoW: Forever now appears in Add a game.
- A game Blizzard offers as a pre-install says so: the button reads
  PRE-INSTALL, and a line under it says when the servers open. You can still
  start it before then to check the install works; the login is what waits.


## 1.0.0-beta.3

- Added Heroes of the Storm.
- A World of Warcraft install found during setup is now added even when its
  folder refuses new files. Only Battle.net's half is skipped in that case,
  and the launcher says so, where before the whole thing was abandoned and a
  game already on the disk sat there offering to download itself again.
- If the folder is simply missing its own write permission, Lightforge adds
  it back rather than asking you to run chmod on your own install, and tells
  you it did.
- A game that could not be added now says so in red instead of a grey line
  that looked exactly like the ones reporting success.
- An install sitting in a drive Lightforge already knows about is picked up
  instead of skipped, which is what happens if you run the first-run setup a
  second time.
- Downloads check that the install folder will accept a file before they
  start, rather than finding out at the end. An update that could not be
  finished used to fail after every byte was already on the disk.
- When something goes wrong, the message now carries the system's own reason
  — permission denied, read-only disk, no space — instead of only naming the
  folder it happened in.
- Games installed on an added drive are recorded for Battle.net under that
  drive, so Battle.net can find them instead of looking in the default
  library and reporting that the folder holds no game files.
- Lightforge no longer creates an empty World of Warcraft folder in every
  drive it manages. That folder looked like a broken install, and it took the
  name an existing install would otherwise be moved into.
- Quitting a game now leaves the Wine prefix tidy straight away. It used to
  be left for the next launch to clean up, which is why starting a game
  shortly after closing one could sit there for several seconds doing
  nothing visible. On a retail session that wind-down ran for nine seconds,
  and pressing Play anywhere inside it paid for the whole thing.
- Play comes back about a third of a second sooner once the game's window
  has closed.
- The two configuration files a client reads before it can start anything
  are now written into the game's own data while it downloads. The client
  used to fetch them itself on the first launch of every new build — about
  a second and a half spent waiting on a server for files that were already
  on the disk.
- The pre-launch check that clears the prefix now records how long each of
  its steps took, and it goes into a bug report. A launch that feels stuck
  can be answered with where the time went rather than a guess.
- The install dialog is wider, and the drive it offers no longer squeezes
  "1.37 TiB free" into three stacked words. Install folders inside your home
  directory are written as ~/Games/… instead of in full.
- You can cancel a download now rather than only pausing it. It is in the cog
  beside the Play button, and it is there whether the download is running,
  queued or paused.
- Blizzard games found during setup now appear in the game band as soon as you
  tick them. Battle.net's own games had to be picked a second time on a later
  step, which was asking the same question twice.
- Lightforge now tells you when a newer version has been released. It asks
  GitHub once while the launcher is starting, and if there is a newer one it
  says so with a link to the release. Nothing is downloaded or installed for
  you: the program belongs to whatever you installed it with, and that is
  where it should be replaced.

## 1.0.0-beta.2

- Play comes back the moment the game closes. It used to stay dark until the
  whole Wine prefix had wound down behind the game — the voice proxy, the
  in-game shop's browser, then Wine's own background services — which on a
  long session reads as a launcher that has hung rather than one that is
  tidying up. The tidying still happens, out of your way.
- News on the Play page now starts off, so a first run is the game's artwork
  and nothing else. It is one switch in Settings under General, and anyone
  who already has it on keeps it.
- The download and install commands in the README and the install guide name
  the files GitHub actually serves for a release.

## 1.0.0-beta.1

- The first public build. Everything below is what it does.
- Install, update and launch every World of Warcraft flavour — Retail,
  Classic, Classic Era, Anniversary — with each line's PTR and beta branches
  behind its version picker.
- Downloads come straight from Blizzard's content servers, through the same
  storage format the real client uses, with no Battle.net involved and no
  Windows installer in the way.
- An interrupted download resumes where it stopped rather than starting over,
  and only one runs at a time so neither ETA is a guess.
- Check an install two ways: a fast pass that reads a header per file, and a
  deep one that hashes every stored byte against its own checksums. Both are
  safe to run while the game is open, and anything damaged is simply fetched
  again.
- Pick the region and the language you actually want, instead of downloading
  English from Europe.
- Optional extras like the high-resolution texture pack stay off unless you
  ask for them, and their size is shown before you decide. On one build that
  is 37 GiB nobody asked for.
- Remove a version and give back only the data no other version is using.
- Keep games on as many drives as you like. Add a partition as a library,
  choose where each game installs, and set the one Battle.net installs its own
  games to.
- A drive that is not mounted is reported as exactly that — the game is still
  on it, untouched — rather than quietly downloading it again. Libraries are
  recognised by a marker on the volume, so a drive that comes back on a
  different mount point is still found.
- See free space per drive, and clear caches per drive.
- Set Battle.net up by itself: the Wine prefix, a verified Proton-GE build and
  the client, in three steps you can watch.
- Everything you install through Battle.net gets a tile here and starts with
  one press — the launcher opens the client, waits for the sign-in, names the
  game and waits until you quit.
- The in-game shop and the WoW Token work, which took some finding.
- Stale processes from a previous session are cleared before anything starts,
  so Battle.net stops sitting on "Initializing Data...".
- Proton-GE is downloaded, checked against its published checksum and managed
  for you — no Steam, no Lutris, no system Wine needed. Pin a specific build
  to one game, including the games Battle.net starts.
- A first run that asks where things should go, picks region and language,
  finds the Blizzard games already on this machine and keeps them exactly
  where they are, whether they came from Lutris, Bottles, Heroic or a prefix
  you made by hand.
- Addons from CurseForge, WoWInterface, Tukui and GitHub in one list, with
  search, a most-downloaded list to browse, and changelogs.
- Each addon can follow stable, beta or alpha builds, be pinned to one
  version, or be left out of bulk updates entirely.
- Bring a collection over from WoWUp by pasting its export token, and export
  yours the same way.
- Addons you installed by hand are recognised by their contents and managed
  from then on.
- Where an author has asked not to be distributed by third-party tools,
  Lightforge says so and sends you to their page rather than going around it.
- Game optimizations as three presets — Frames, Balanced, Looks — over the
  settings they change, with your own environment variables kept separate.
- Run the game on Proton's Wayland backend instead of XWayland, ask for HDR,
  and say which monitor it should treat as its primary.
- Give the driver's shader cache room, so a long session stops throwing away
  shaders it is about to need again.
- Cap the frame rate while the window is not focused, turn off cloth physics,
  keep the pointer inside the window, draw a software cursor, and ignore the
  desktop's mouse acceleration.
- MangoHud and your own launch wrappers, for the games Lightforge starts and
  the ones Battle.net starts.
- The games Battle.net launches get their own optimization profile, in
  Settings, covering the client and everything it starts.
- News from Wowhead, Icy Veins and Blizzard in one page, and beside the game
  you are looking at.
- Report a bug or send feedback from inside the launcher, with a screenshot
  you can drop on the window and the last things the launcher said. Nothing is
  ever sent without pressing Send, and the report shows you exactly what it
  carries.
- Battle.net can start minimized, and the launcher can get out of the way when
  a game comes up.
- A command line with forty-five commands beside the launcher, for scripting
  and for looking at what Blizzard is actually serving.
- One 22 MB binary, no background service, nothing running once you close it.
