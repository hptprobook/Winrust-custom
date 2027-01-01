# WinApril application manager

Integrated into 0.6.0.

## Source and dependencies

The source under rid/crates/rid-core is a reduced fork of [RID Uninstaller 0.3.10](https://github.com/Buggo404/RID-Uninstaller/tree/ebde022641027b361b663dc601f31246c9ca803f/client/crates/rid-core). Keep rid/LICENSE and the RID entry in NOTICE.md. Both packaging scripts copy RID-MIT.txt. The Cargo notice generator handles registry crates. It skips the local fork.

The host lock adds rid-core and imagesize 0.15.0 (MIT, JPEG metadata for Steam icons). The other direct dependencies already occur in the host graph. They are winreg 0.56 (MIT), windows 0.62, serde, serde_json and sha2 0.10 (MIT OR Apache-2.0). The fork uses the host SHA-2 version. Its own lock is for standalone checks. The host lock controls distribution. This review covers source boundaries and license metadata. It provides no malware verdict.

Retained code includes inventory, MSI lookup, AppX, command parsing, path checks, process lookup, pipe authentication and interactive uninstall. The worker protocol, restricted scan, journal and vault are specific to WinApril. There is no RID desktop runtime, upstream binary, server, AI client, remote rules, silent uninstall, force removal or expiry task.

## Behavior

The tray and Components page launch a separate instance of the host with --apps and the current language, accent and light/dark setting. Only this window loads the inventory. It rejects elevated launches and serializes operations. The five theme choices affect the surfaces and text. Standard buttons, selection colors and prompts follow Windows. Reopen the window after a theme change.

Only supported registered desktop and current-user Store apps can be removed. MSI requires a product GUID. EXE requires an absolute uninstaller within the declared installation folder under Program Files or the user's Local AppData. Machine EXE preflight rejects write access for the requester. Unknown installers can still implement their own behavior. The host never adds silent flags. The Store API removes the package after WinApril confirmation. The Windows vendor dialog controls cancellation for interactive EXE and MSI operations.

One HKLM request starts one elevated instance with --rid-worker. PID, executable path, caller SID and profile are checked. The request carries a stable ID and SHA-256 of the displayed identity and registered command. The worker reads machine registrations again. No command or cleanup path is accepted from the caller. A denied UAC request ends the operation. There is no automatic retry.

Review requires successful removal, a fresh inventory without warnings, an exclusive folder and no detected process running from it. Review lists only eligible items. The allowed items are individual local user shortcuts, empty installation directories under LocalAppData/Programs and string values in the user's Run or RunOnce keys pointing into the app folder. Every item starts unchecked. Broad registry trees, other files, nonempty folders, shared paths and machine cleanup are excluded. Detection is conservative and cannot establish ownership for every third-party application.

Each item has a separate record under %LOCALAPPDATA%/WinApril-RID/history. The journal is flushed before moving a payload or deleting a backed-up value. Registry backups contain the original startup command. Protect the user's profile. A failure can leave earlier items in quarantine. Inspect history before retrying. An interruption between journal creation and the move can leave an intent with the original still present. Restore refuses conflicts. Review the original first. Permanent deletion always requires confirmation. The 30-day label never triggers deletion. Restore cannot reinstall an app.

## Verification and integration

Run the portable suite from host with cargo test --locked --lib --test rid_fixtures. Cross-build the host with cargo build --locked --target x86_64-pc-windows-gnullvm using the project toolchain. Check the standalone fork with cargo check --locked --tests --target x86_64-pc-windows-gnullvm from rid. Do not run upstream Windows tests on a live machine.

Before integration, compare the new control panel, tray commands, process dispatch and Cargo graph against the completed 0.3.0 tree. Reapply those entry points to the final navigation and regenerate the host lock if needed. Keep the native window independent of the host event loop. Check both packaging paths for the license.

Before release, use a disposable offline Windows 10/11 x64 VM with synthetic apps and a clean profile. Check the following in a snapshot and discard it afterwards.

- Verify duplicate names, current-user and machine entries, 32/64-bit views, Store filtering and unsupported commands.
- Exercise MSI, EXE and Store fixtures. Decline UAC, switch administrator account, cancel the vendor dialog and simulate restart codes. Check spoofed peers and changed registration refusal.
- Verify empty selection, protected paths, active programs, shared folders, junctions, locked shortcuts, changed Run values and interrupted moves. Recreate a target before restore. Check that no automatic purge occurs after day 30.
- Verify keyboard navigation, Vietnamese and English, five accents, DPI, small screens and long text. Measure startup, inventory time and memory. Verify packaging, signing and antivirus verdicts separately.
