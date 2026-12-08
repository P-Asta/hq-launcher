# Version (YYYY-MM-DD)
- Content

# 1.15.4 (2026-12-09)
- Moved the EvieAutoSheet version to `CA7` and player names to `CA25` onward.
- Added optional local LCStatsTracker JSON history on desktop. Choose a save folder or use `lcs` inside the launched game version folder.

# 1.15.3 (2026-11-15)
- Hid the Diomedes preset and restore saved Diomedes selections to HQ.
- Remove the retired Diomedes plugin/patcher payload at startup, preserving shared dependencies, configuration and saves.

# 1.15.2 (2026-11-15)
- Fixed startup manifest requests blocking the async runtime and added last-good local manifest fallback when downloads fail.
- Added the Diomedes preset for the latest supported game version, with current mod dependencies and installation progress.
- Preserved base mod preferences in Diomedes while disabling VLog, HQoL, save UI mods, Replay and LCStatsTracker.
- Hid LCF from normal preset/mod lists and excluded it from ordinary updates.
- Added GitHub Actions ARM64 Android APK builds.


# 1.11.5 (2026-06-06)
- A button will appear to display the error message if an error occurs.
- The autosheet code has been optimized.
- The issue where data was not being entered into the sheet due to a disconnection in LCStatsTracker has been resolved.
- The issue where the autosheet would malfunction after running the game multiple times has (probably) been resolved.
- The issue where the mod list kept reloading has been resolved.
- The issue where the launcher would occasionally freeze has been resolved.
- An option to change the time format in the Custom Sheet has been added.

# 1.11.4 (2026-06-01)
- Added But/Nut note in **Custom Layout**
- you can click hqlc logo in header :P

# 1.11.2 (2026-05-25)
- Can enable LCStatsTracker on practice mode
- Added more **Custom Layout** options, including bee collected, outside items, shotgun/knife notes, app-less, late-death state, player names as notes, gift filtering, and gift net-only handling.
- Added **Custom Layout** documentation at `docs/CUSTOM_LAYOUT.md`, including setup steps, field behavior, examples, enemy column rules, death-note examples, and a full preset JSON.
- Added a **Track Current Game / Stop Tracking** control for LCStatsTracker AutoSheet so tracking can be started or stopped manually from the LCStatsTracker settings panel.
- Launching the game now refreshes the LCStatsTracker AutoSheet tracking state so active launch tracking can be stopped from the same button.
- LCStatsTracker AutoSheet tracking now stops automatically when the launched game exits or the final running game is stopped.
- LCStatsTracker can now stay enabled in practice runs without requiring the `DEV` build environment flag.
- Added **Custom Layout** SID options:
  - `SID note` toggles the existing SID item note on the SID true/false cell.
  - `SID item` writes the SID item name into a separate column only when SID happens.
- Added **Custom Layout** collected bee value support, with optional notes listing collected hive values.
- Added a **Custom Layout Enemy** group with code-name based enemy columns, shared `Write false` and `Write 0` options, and death enemy notes that append pre-death spawn information after death reason notes.
- Added a search box for **Custom Layout** settings and improved the settings grid so checkbox controls no longer overlap nearby inputs in narrow panels.
- Improved **WafrodyAutoSheet** support for gift box bonuses, old gift box extras, hazard totals, shotgun/nutcracker notes, split inside/outside missed-item notes, and death notes with spawn details.
- Improved LCStatsTracker AutoSheet stat parsing to support the newer nested `PerformanceInfo`, `QuotaInfo`, and `EventInfo` payload keys while keeping fallback support for older flat keys.
- Updated AutoSheet layouts to use the newer available-value fields consistently and to treat **Galetry** like other economy moons where applicable.
- AutoSheet now clears stale cell notes when a value is written without a new note, across all layouts.
- Player state columns now use LCStatsTracker player IDs for stable ordering when available.
- Improved the **LCStatsTracker AutoSheet** listener so streaming payloads are parsed as they arrive, reconnects continue without a 12-hour stop, and slow writes time out instead of blocking the listener.
- Improved the Custom Layout settings expander so large sections are no longer clipped.
- Moved the remote manifest documentation under `docs/`.

# 1.10.11 (2026-05-19)
- HOTFIX: seed X bug fix

# 1.10.10 (2026-05-19)
- HOTFIX: enable without google donsent work bug fix

# 1.10.9 (2026-05-19)
- Added an option to enable **LCStatsTracker** without Google login.
- When **LCStatsTracker** is enabled without Google login, AutoSheet settings are locked and the AutoSheet listener will not start on launch.
- Moved the **Google Login / Logout** button above the LCStatsTracker settings panel and made it full width.
- Added **Custom Layout** bee options:
  - `Split count`: off writes hive count as `5`, on writes it as `2/3`.
  - `No hive zero`: writes `0` for missing hives when enabled; otherwise leaves hive cells blank.
- Changed **Custom Layout** false-value defaults so SID, Infestation, Fog, and Meteor do not write `false` unless their `Write false` option is enabled.
- Improved disabled input/select styling so locked settings look visibly disabled.

# 1.10.8 (2026-05-18)
- Added **Custom Layout**
- Added **CharlyAutoSheet**
- Added **EvilSheet**

# 1.10.7 (2026-05-18)
- Added **sheet auto fill ✨** feature
  - MakuSheet 1.0
  - AutoSheetModel
  - WafrodyAutoSheet (WIP)
- Fixed a bug that prevented Freemoons from working on Eclipse HQ
- **Patch Security Vulnerability In Older Versions [#9](https://github.com/P-Asta/hq-launcher/pull/9)

## 1.9.8 (2026-05-02)
- Added the ability to toggle FreeMoons in Eclipsed HQ (it turns off when switching to another mode and back)
- Partially resolved the login issue mentioned in [#8](https://github.com/P-Asta/hq-launcher/issues/8)


## 1.9.7 (2026-04-26)
- You can now right-click the launch/stop button to launch another game instance or open a running-game manager.
- Added a running-game manager that shows each launched game in order, including its version, run mode, PID, command wrapper, and launch options. You can stop a single instance from this window.
- The Stop button now stops every game instance launched by the launcher, with improved cleanup for Linux/Proton where Wine processes could stay alive after Proton exited.
- Improved Linux support for opening folders and config files, especially on Hyprland and other setups where the default opener may not work reliably.
- Custom launch options now support a command wrapper using `%command%`, so tools such as Gamescope can wrap the full launch command more cleanly.
- Added `Brutal SMHQ` as a selectable run mode.
- Added `Eclipsed HQ`, `Wesley Eclipsed`, `Brutal Eclipsed`, and `C.Moons Eclipsed` run modes using `stormytuna-EclipsedOnly`.
- Fixed Wesley/SMHQ mod compatibility handling so `tag_constraints` are respected during install, update checks, and cleanup.
- Fixed `MrovLib` behavior across v73 and v81: it now installs for Wesley where needed, stays disabled instead of being deleted when switching back to HQ on v73, and remains enabled as a base-compatible mod on v81.
- Removed the old `ShipLoot` manifest entry in favor of the current replacement.

## 1.9.6 (2026-04-22)
- We have added the ability to add launch options for those who want to optimize the game.

## 1.9.5 (2026-04-21)
- A bug that caused all mods to be installed during the first installation has been fixed.

## 1.9.4 (2026-04-20)
- The issue where mods would not update in modes other than HQ and SMHQ has been resolved.

## 1.9.2 (2026-04-17)
- HOTFIX: The issue preventing the game from launching due to the Steam overlay feature has been resolved.

## 1.9.1 (2026-04-17)
- Now SUPPORT STEAM OVERLAY.
- Since the HQLC update(no launcher restart), the likelihood of the mod failing to launch has decreased.

## 1.8.3 (2026-04-16)
- Added support for updating the launcher’s displayed game version during minor updates, such as v81.5 to v81.6.
Sorry for all the updates today...

## 1.8.2 (2026-04-16)
- The issue where the “Update” button did not appear when the installed mod was a higher version than the one in the settings has been resolved.
- “FreeeeeeMoooooons” is now visible when SMHQ is selected. (It was not visible before, but it still worked.)
- You can now right-click on mods in the “Preset Mods” section to open their folders.

## 1.8.1 (2026-04-13)
- Add the `C.Moons` run presets (`C.Moons Run`, `C.Moons Practice`, and `C.Moons SMHQ`) and gate them to supported versions starting from v56.
- Improve the run mode and version pickers on smaller windows by keeping dropdown menus scrollable inside a fixed-height menu instead of letting them grow off-screen.

## 1.7.12 (2026-04-07)
- Installed mod checks now remove already-installed mods that are no longer allowed by the current manifest `low_cap` or `high_cap`.
- Discord Rich Presence now keeps the in-game elapsed timer from the first orange-logo session start, even if the in-game text updates while playing.

## 1.7.11 (2026-04-04)
- Fixed mod enable/disable sync so selecting a version now rechecks every installed mod folder and removes stale `.old` suffixes for mods not listed in `disablemod.json`, preventing manually-disabled files from staying disabled by mistake.
- The issue where all mods from version 1.7.10 were enabled has been resolved.

## ~~1.7.10 (2026-04-04)~~
- Fixed mod enable/disable sync so selecting a version now rechecks every installed mod folder and removes stale `.old` suffixes for mods not listed in `disablemod.json`, preventing manually-disabled files from staying disabled by mistake.

## 1.7.9 (2026-03-28)
- Using `streamOverlays` mode makes Discord rich presence more colorful.
- When using Wesley's HQ, the following items are automatically applied to HQoL:
```
Royal apparatus, Bloody apparatus, Cosmic apparatus, Atlantica videotape, Acidir videotape, Asteroid-13 videotape, Junic videotape, Hyx videotape, Floppy disk, Infernis videotape, Etern videotape, Empra videotape, Filitrios videotape, Motra videotape, Hyve videotape, Utril videotape, Gratar videotape, Gloom videotape
```
- Mod compatibility for v80 practice mode has been added.

## 1.7.7 (2026-03-28)
- The issue where double-clicking the Run button caused the program to run multiple times and crash has been resolved.
- When selecting `Wesley's` or `Brutal` mode, any additional installed mods are now displayed.


## v1.7.6 (2026-03-27)
- The issue where certain settings would not apply or would apply incorrectly when running the game immediately after changing the `Run Mode` has been resolved.
- `HQoL` is no longer disabled in `Practice Mode`.

## 1.7.5 (2026-03-27)
- Fixed a bug where `Vlog` and `HQoL` were disabled in Normal mode
- Fixed a bug where the app launched in situations where it should not have

## ~~1.7.4 (2026-03-27)~~
- Fix Practice setup so hidden required dependencies such as `LethalNetworkAPI` are still synced even if they were previously disabled.
- Force-disable `HQoL` and `VLog` during Practice runs, and show disabled mods in the mod list without allowing them to be turned back on while Practice is selected.
- Improve the Windows installer so WebView setup works more reliably during installation.

## 1.7.3 (2026-03-26)
- Fixed an issue where the “Cancel” button had significant lag.
- Added a progress indicator when downloading and extracting large files so you can tell if the app has frozen.
- Optimized the process for saving Thunderstore information. (I hope this works well.)
- Fixed an issue where English text was occasionally not displayed due to fontpatcher (a mod that displays unsupported languages).

## 1.7.1 (2026-03-25)
- Add more Practice mods, including `CoordinateForEasterEggs`, `Yukieji_UnityExplorer`, `LCSeedPicker`, and `IntroTweaks` plus the required hidden helper dependencies on supported versions.
- Add version deletion from the version picker with a right-click context menu, confirmation, and live delete progress.
- Dock the config editor beside the mod list and make the split view resizable.
- Rework Practice Modes to use the current preset-specific, version-aware practice mod set.
- Hide internal practice helper mods from the main UI and preserve user-disabled practice mods instead of forcing them back on.
- Make mod update checks respect the selected run mode so preset/practice-only mods do not create false update results.
- Fix BepInEx manifest parsing for BOM-encoded files and avoid partial manifest reads during extraction, reducing HookGenPatcher manifest warnings and scan stalls.
- Improve launcher styling for SUIT Variable with a shared panel outline color token, and increase the default window size for the denser layout.

## 1.6.3 (2026-03-22)
- Avoid prompting to install DepotDownloader again when it is already installed.

## 1.6.2 (2026-03-20)
- Set `LockMoons = true` for `Wesley's Run`, and `LockMoons = false` for `Wesley's Practice` and `Wesley's SMHQ`.

## 1.6.1 (2026-03-20)
- Automatically set `JacobG5.ReverbTriggerFix.cfg` to use `triggerOnEnter = true` when `ReverbTriggerFix` is installed.
- Automatically add `DungeonKeyItem` to HQoL's `Dont store list` when it is missing.
- Add optional `tag_constraints` support in the mod manifest so tagged mods can use per-pack version caps.


## 1.6.0 (2026-03-18)
- MayB fix DepotDownloader download bug 

## 1.5.2 (2026-03-17)
- Show installed mod icons from each mod folder's `icon.png` in the mod list.
- Show installed mod descriptions in the mod list and config header.
- Add a right-click context menu on mods with an option to open the selected mod folder.
- Add a File menu option to open the DepotDownloader folder.
- Reduce false-positive mod update results by skipping installed mods that are incompatible with the selected game version.
- Fix main content height so the launcher body padding matches the title bar layout more cleanly.
- Group related run modes in the launch dropdown with brighter separators for better readability.

## 1.5.1 (2026-03-17)
- Open the Steam login dialog immediately when a download needs authentication, instead of leaving the download retry modal behind it.
- Hide the DepotDownloader command prompt window on Windows.

## 1.5.0 (2026-03-14)
- Fix Freeze Bug

## 1.4.10 (2026-03-14)
- Change Discord Rich Presence Design
- Fix Select Menu auto select bug

## 1.4.9 (2026-03-14)
- Change Discord Rich Presence Design

## 1.4.8 (2026-03-13)
- Remember the last selected version and run mode when reopening the launcher
- Allow opening the versions folder even before any version is installed
- Improve Steam login UX
- Add Discord Rich Presence support
- Update Discord Rich Presence
- Prevent launching multiple launcher instances at the same time

## 1.4.7 (2026-03-07)
- Practice mod bug fix

## 1.4.6 (2026-03-07)
- Wesley's
  - config fix
  - Beta -> Stable

## 1.4.5 (2026-03-07)
- Support MODDED HQ
  - Brutal
  - Wesley's ʙᴇᴛᴀ
- fix issue with practice mode for linux
- change some UX
  - download UI

## 1.3.7 (2026-01-26)
- Add some v40 practice mods
  - DanceTools
  - FreeCammer

## 1.3.6 (2026-01-26)
- Change Logo

## 1.3.5 (2026-01-25)
- Fix python using user path instead of system path
- Change logo

## 1.3.4 (2026-01-24)
- Add link/unlink config folder

## 1.3.2 (2026-01-24)
- Add practice mode

## 1.3.1 (2026-01-24)
- Add practice mode

## 1.2.2 (2026-01-23)
- Fix to automatically install and run Proton on Linux (thanks Maku!)

## 1.2.1 (2026-01-22)
- Fixed a bug where some items were not applied when the remote manifest was modified.

## 1.2.0 (2026-01-22)
- Closing and reopening the download window now clears download errors/status.
- Added a Retry button to quickly re-attempt failed downloads.
- Added a Cancel download button during download; canceling deletes the in-progress version folder.
- The position of the plugin enable/disable button has been changed.
- Installed plugin versions are now displayed in the config editor.
- Fixed an issue where linked plugins were not enabled/disabled together.
- When a linked plugin exists, only one of them is now displayed instead of both.

## 1.1.2 (2025-01-21)
- Fixed an issue where you could not log in when using Steam app authentication.

## 1.1.1 (2026-01-21)
- Fixed timeout false detection issue

## 1.1.0 (2026-01-21)
- Resolving plugin installation issues caused by false antivirus detection

## 1.0.8 (2026-01-21)
- Fixed a bug in the check logic related to mode updates and omissions.
- Fixed a scrolling bug in the UI.

## 1.0.7 (2026-01-20)
- HOTFIX: Bug where submission does not work after entering 2FA
- Fixed the issue where progress was not applied when downloading a game
- Fixed 2FA code not showing when input is not required

## 1.0.6 (2026-01-20)
- Fixed the issue where progress was not applied when downloading a game
- Fixed 2FA code not showing when input is not required

## 1.0.5 (2026-01-20)
- Fix Macos build issue

## 1.0.4 (2026-01-20)
- Custom Toolbar(open version folder)

## 1.0.3 (2026-01-18)
- Initial release
