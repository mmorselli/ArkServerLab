---
name: ark-blueprints
description: Analyze ARK Survival Ascended mechanics in the original WindowsServer archives with ArkServerLab. Use for creatures, production, probabilities, events, constants, parent classes and comparisons across Blueprint versions.
---

# Investigate a game mechanic

Run PowerShell from the ArkServerLab root, three levels above this directory. Set `$lab = '.\bin\arklab.exe'`. For a fresh installation follow [INSTALL.md](../../../INSTALL.md). If only the binary is missing, run `cargo build --release --locked` and set `$lab = '.\target\release\arklab.exe'`.

## Before every analysis

Run `powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\update-server.ps1` once per investigation, even when using both skills. It [checks the public Steam build](../../../README.md#check-the-server-build) and updates `.\arkserver` only when behind. Wait for verification to succeed and record the build ID. Never start the server. Keep game files read-only from here on.

The script honors `$env:ARK_SERVER_DIR`. If using `--server` with the reader, pass the same path as `-Server` to the script. It only reports build IDs for other installations. Label those comparisons with the actual builds.

After an update, run `& $lab compare .\reports\baseline.json` if available, then `& $lab check` with the relevant package names. Preserve previous reports and revisit instructions whose package hashes changed. For the first baseline, see the [README](../../../README.md#compare-game-updates).

## Trace the evidence

1. Locate the subject with `& $lab find Gacha_Character`. If names collide, use the full virtual path and add `--container` if needed. Distinguish the base creature from variants and individual items.
2. List local functions with `& $lab inspect Gacha_Character_BP`. Use `--list exports` to identify the parent class and follow inherited behavior into its package. A native call can appear without a local Kismet body.
3. Find reads and writes with `& $lab refs Gacha_Character_BP ResourceProduction`. Trace callers, menu reads and the event that consumes the result. A name table entry alone cannot establish that a function runs.
4. Run `& $lab code Gacha_Character_BP InitializeProduction --filter RandomFloat -C 3 --ops`. Read the entire function too. Follow both outcomes of each conditional jump. `Lxxxx` labels are hexadecimal VM offsets. `export+` counts bytes from the start of the serialized export. `resume` continues at the address on the stack. The function can reuse `CallFunc_*` temporaries.
5. Check the actual array contents with `& $lab defaults Gacha_Character_BP --filter Resources_VeryRare`. Separate the probability of choosing a category, the conditional probability of an item within it and the frequency of any subsequent event. Count the rolls and check whether the list gets regenerated.
6. For timed events, start with `& $lab inspect DT_DayCycle --filter EI_` and follow `EI_ApplyServerSettings` and `EI_ComputeSchedule`. Check units, the start of the day, multipliers and boundary conditions. Use [ark-server-settings](../ark-server-settings/SKILL.md) for INI files.

## Report reproducible findings

Cite the package, class, function, VM label and value. Include the `blake3` field from `--json` when useful. Distinguish direct evidence, inference and in-game observations. Describe pseudocode as a reconstruction of compiled bytecode. Check `issues`, `undecoded` and the exit code. With partial coverage, missing references are inconclusive.
