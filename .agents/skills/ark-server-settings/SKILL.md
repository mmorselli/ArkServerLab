---
name: ark-server-settings
description: Check configurable ARK Survival Ascended options against local server INI files, serialized defaults and Blueprint logic with ArkServerLab. Use for multipliers, limits, missing settings and differences between servers.
---

# Investigate a server setting

Run PowerShell from the ArkServerLab root, three levels above this directory. Set `$lab = '.\bin\arklab.exe'`. For a fresh installation follow [INSTALL.md](../../../INSTALL.md). If only the binary is missing, run `cargo build --release --locked` and set `$lab = '.\target\release\arklab.exe'`.

## Before every analysis

Run `powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\update-server.ps1` once per investigation, even when using both skills. It [checks the public Steam build](../../../README.md#check-the-server-build) and updates `.\arkserver` only when behind. Wait for verification to succeed and record the build ID. Never start the server or access saves. Keep game files read-only from here on.

The script honors `$env:ARK_SERVER_DIR`. If using `--server` with the reader, pass the same path as `-Server` to the script. It only reports build IDs for other installations. Label those comparisons with the actual builds.

After an update, run `& $lab compare .\reports\baseline.json` if available, then `& $lab check` with the relevant package names. Preserve previous reports and compare `blake3` for the packages under investigation. INI files can change independently of package hashes. For the first baseline, see the [README](../../../README.md#compare-game-updates).

## Trace the setting

1. Search for part of a key name with `& $lab settings ElementalIsland --asset DT_DayCycle`. The reader reports the file, section and line of each local INI match. It only displays numeric and Boolean values it considers safe. Never expose passwords, tokens or unrelated configuration lines.
2. Distinguish the key in the file, the serialized default and the runtime value. Compare `& $lab defaults DT_DayCycle --filter Shutdown` with `& $lab code DT_DayCycle EI_ApplyServerSettings --filter ElementalIsland -C 2` and follow the reads in `EI_ComputeSchedule`. A local installation cannot establish the values on official servers.
3. If the key is missing, try shorter terms and spelling variants, including getter names. Run `refs` and `inspect --list imports`, then check the parent class with `inspect --list exports`. Native calls may read values outside the Blueprint. Distinguish a literal threshold in one function from a multiplier applied elsewhere. An empty search is inconclusive.
4. Give enough evidence to reproduce the finding. Cite the file and line for INI entries or the class, function and VM address for Kismet. Explain any coverage gaps, native settings you could not trace, possible mod effects and what still needs in-game verification.

Use [ark-blueprints](../ark-blueprints/SKILL.md) to trace functions and branches in detail.
