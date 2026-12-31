# ArkServerLab

ArkServerLab helps you answer questions about **ARK: Survival Ascended** using the files distributed with its Windows dedicated server. Two AI agent skills and a read-only command-line tool let you trace Blueprint logic, inspect defaults and compare local server settings. The server can stay offline throughout the analysis.

## Install with an AI agent

Copy this prompt into an AI coding agent that can run PowerShell on your Windows x64 computer.

```text
Install ArkServerLab by following https://raw.githubusercontent.com/mmorselli/ArkServerLab/main/INSTALL.md
Install any missing prerequisites, prepare both skills and verify them against the local dedicated server. Leave the server stopped.
```

The [installation guide](INSTALL.md) walks the agent through cloning the project, preparing Git, Rust and the Microsoft C++ tools, running [setup.ps1](setup.ps1) and verifying both skills. For a manual installation, follow the same steps. If you already have the toolchain and a checkout, run this from the project root.

```powershell
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\setup.ps1
```

The first installation downloads SteamCMD and the dedicated server from Valve using anonymous login. Plan for a large download. One server build occupied about 15 GB, with additional space needed for staging and development tools. If you already have the server in `.\arkserver`, setup reuses it without updating it.

| Project path | Contents |
| --- | --- |
| `.agents\skills\` | The two skills and their agent metadata |
| `bin\arklab.exe` | The CLI built locally from the Rust source |
| `steamcmd\` | Valve's download tool |
| `arkserver\` | The dedicated server root containing `ShooterGame\` |
| `reports\` | Your first baseline and any later reports |

Git ignores the local installations, build output and reports. The repository contains no game files or server configurations.

## Ask a question

Open the project root in Codex or another agent that can read [AGENTS.md](AGENTS.md). If the agent does not discover project skills automatically, point it to the relevant `SKILL.md` file.

- [`$ark-blueprints`](.agents/skills/ark-blueprints/SKILL.md) traces functions, inheritance, probabilities, events and conditions. Try “Use $ark-blueprints to check whether a Gacha rerolls its resources when it reaches adulthood. Show the conditions and callers.”
- [`$ark-server-settings`](.agents/skills/ark-server-settings/SKILL.md) compares local INI keys with Blueprint defaults and runtime reads. Try “Use $ark-server-settings to find which settings affect how long Elemental Island stays open.”

### Check the server build

Before each investigation, the skills run this command once from the project root, even if the question needs both skills. Keep the server stopped. If you installed the reader manually, [create the first baseline](#compare-game-updates) before updating.

```powershell
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\update-server.ps1
if ($LASTEXITCODE -ne 0) { throw 'Server build verification failed.' }
```

[update-server.ps1](update-server.ps1) reads `buildid` from `arkserver\steamapps\appmanifest_2430930.acf` and queries the `public` branch of dedicated server app `2430930` through SteamCMD with anonymous login. This step requires network access. Add `-CheckOnly` to print both IDs without updating ARK.

When the local build is older, the script runs `app_update 2430930` in `.\arkserver` and verifies the installed build against Steam. After an update, [compare the previous baseline](#compare-game-updates) and check the packages you need. If verification fails, resolve the error before analyzing files. The reader itself stays read-only.

Automatic updates apply only to `.\arkserver`. The script respects `ARK_SERVER_DIR` and accepts `-Server` for the reader's `--server` path. For any other installation, it reports the local and public build IDs and leaves that copy untouched.

## Use PowerShell

Run commands from the ArkServerLab root.

```powershell
$lab = '.\bin\arklab.exe'
& $lab check
& $lab code Gacha_Character_BP InitializeProduction --filter 0.99 -C 2
& $lab settings ElementalIsland --asset DT_DayCycle
```

By default, the reader looks for `arkserver\ShooterGame\Content\Paks` starting at the executable's directory and walking up the directory tree. For a different installation, point `--server` or the session variable `$env:ARK_SERVER_DIR` to the directory containing `ShooterGame`. The command-line option takes precedence.

```powershell
& $lab --server 'D:\Servers\ASA' find Gacha_Character
& $lab --help
& $lab code --help
```

### Commands

| Command | What it does |
| --- | --- |
| `find <text>` | Search `.uasset` and `.umap` paths. Shows the first 50 matches by default. Use `--limit 0` for all matches. |
| `inspect <asset>` | List local functions. Use `--list exports` for parent references, or choose `names` or `imports`. |
| `defaults <asset>` | Read serialized properties from the class default object. Use `--export <name>` for a specific export and `--filter` to match a name or value. |
| `code <asset> <function>` | Disassemble Kismet into pseudocode. Use `--filter` for text or VM labels, `-C 2` for two surrounding instructions and `--ops` for nested tokens and calls. |
| `refs <asset> <term>` | Search names, imports, defaults and instructions within one package. Identify the functions that reference the term. |
| `settings <term>` | Search local INI key names. Add `--asset <asset>` to search a Blueprint for the same term. |
| `check [asset ...]` | Measure decoding coverage and calculate package hashes. Defaults to `Gacha_Character_BP` and `DT_DayCycle`. |
| `compare <report.json>` | Reread packages from an earlier `--json check` report and identify changed or unavailable packages. |

Use an exact short name or the virtual path returned by `find`. For duplicates, add `--container pakchunk0-WindowsServer` or the appropriate container name from the search results. Filters ignore ASCII case.

## Examples

### Gacha resource production

```powershell
& $lab find Gacha_Character
& $lab inspect Gacha_Character_BP --filter Production
& $lab refs Gacha_Character_BP InitializeProduction
& $lab refs Gacha_Character_BP ResourceProduction
& $lab code Gacha_Character_BP InitializeProduction --ops
& $lab defaults Gacha_Character_BP --filter Resources_VeryRare
```

In the December 24, 2026 sample, `Gacha_Character_BP.InitializeProduction` reads the length of `ResourceProduction` at `L0047` and compares it with 6 at `L0082`. It calls `RandomFloat()` at `L08F1`. At `L090D` it checks whether the result is below `0.9900000095367432`. If false, `L0933` jumps to `L0A60`. The `Resources_VeryRare` array contains one entry referring to `PrimalItemResource_ElementDust`.

To determine **when** the roll runs, trace callers and writes to the array. VM addresses can change after a patch.

### Dragontopia barrier schedule

```powershell
& $lab inspect DT_DayCycle --filter EI_
& $lab defaults DT_DayCycle --filter Shutdown
& $lab settings ElementalIsland --asset DT_DayCycle
& $lab code DT_DayCycle EI_ApplyServerSettings --filter ElementalIsland -C 2
& $lab code DT_DayCycle EI_ComputeSchedule --filter Multiplier -C 2
```

The sample Blueprint stores `ShutdownIntervalDays = 5` and `ShutdownDurationDays = 1.5`. Check where each multiplier applies and which units the function uses. Local configuration values describe only that installation. Verify other servers independently.

### Inherited behavior

```powershell
& $lab inspect Dodo_Character_BP --list exports
& $lab inspect Dino_Character_BP
```

The sample Dodo has zero local functions. Follow its `parent` entry to `Dino_Character_BP`, which contains 24 functions. Continue up the hierarchy when a behavior is missing.

## Compare game updates

Setup saves a local `reports\baseline.json` with virtual paths, BLAKE3 hashes and counts for seven packages. The original sample indexed 235,589 packages. Across the seven samples the reader decoded 184 of 184 functions and 456 top-level properties with no opaque values. Counts can vary by build.

If you built the CLI manually and have no baseline, create one before updating the game. Select the same packages as setup or supply your own.

```powershell
$lab = '.\bin\arklab.exe'
New-Item -ItemType Directory -Force -Path .\reports | Out-Null
$samples = @(
    'Gacha_Character_BP', 'DT_DayCycle', 'Rex_Character_BP', 'Dodo_Character_BP',
    'PrimalItemConsumable_GachaPod', 'Argent_Character_BP', 'DinoSettings_Gacha'
)
$report = & $lab --json check @samples
if ($LASTEXITCODE -ne 0) { throw 'Check incomplete. Review the output before saving.' }
$report | Out-File -Encoding utf8 -NoClobber -LiteralPath .\reports\baseline.json
```

After a game update, compare against the **previous** baseline before collecting a new one.

```powershell
& $lab compare .\reports\baseline.json
& $lab check
```

The comparison uses each package's virtual path and decompressed bytes. Moving a package within a container can leave the hash unchanged. A changed hash calls for another look at the relevant functions. INI files, native code, parent classes and other packages can change independently. Save `code` and `defaults` output locally to compare individual instructions across builds.

To capture a new report for the same packages while keeping the original, run the following from the project root.

```powershell
$previous = Get-Content -Raw -Encoding UTF8 .\reports\baseline.json | ConvertFrom-Json
$names = @($previous.checks | ForEach-Object { $_.asset.path })
$current = & $lab --json check @names
if ($LASTEXITCODE -ne 0) { throw 'Check incomplete. Review the output before saving.' }
$file = Join-Path .\reports ("check-{0}.json" -f (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
$current | Out-File -Encoding utf8 -NoClobber -LiteralPath $file
& $lab compare $file
```

## Interpret results

- `--json` returns structured results. Check `issues`, the number of `decoded` functions against `functions`, and `opaque_properties`. An unknown type of known length can appear as `undecoded` even when the reader can continue.
- Exit codes are `0` for success, `1` for an error, `2` for invalid syntax and `3` for partial results. A filter with no matches or a comparison with changed packages can return `0`. For automation, inspect `summary.changed` and `summary.unavailable`.
- `Lxxxx` is a hexadecimal virtual machine address. `export+` is the offset within the serialized function. `package+` marks the start of the export within the decompressed package. VM and serialized offsets can differ.
- The reader reconstructs expressions from compiled Kismet bytecode. See Epic's [EExprToken](https://dev.epicgames.com/documentation/unreal-engine/API/Runtime/CoreUObject/EExprToken) and [Blueprint compiler overview](https://dev.epicgames.com/documentation/unreal-engine/compiler-overview-for-blueprints-visual-scripting-in-unreal-engine). A native call may expose only its name. A symbol in the name table alone cannot establish that a function executes.
- `settings` scans `.ini` files directly under `ShooterGame\Saved\Config\WindowsServer` and `ShooterGame\Config`. It shows file, line, section and key. It displays only numeric and Boolean values and redacts recognized sensitive keys as `<redacted>`. Review reports for private information before sharing them.

## Scope of version 0.1.0

The reader targets single-partition WindowsServer IoStore v8 archives with unsigned, unencrypted containers and Oodle or uncompressed blocks. It reads `.utoc` indexes, `.ucas` blocks and global symbols. Each package is limited to 128 MiB. Check compatibility with other builds, maps, mods and format versions. A package can be indexed even when some exports are unsupported.

Pseudocode reflects compiled bytecode. Native C++ source, original visual graphs, memory state, saves and effective values on remote servers are outside the reader's scope. `defaults` shows fields serialized in the selected export. Check the parent class for inherited fields. External references may identify only the package. The disassembler checks lengths, the end of the script and supported direct jump targets. An unknown instruction stops decoding that function and produces a diagnostic.

## Build and test

Use current stable Rust with edition 2024 support, the Windows MSVC toolchain and a Windows SDK. `Cargo.lock` pins dependencies. See [INSTALL.md](INSTALL.md) for the prerequisites. Install `rustfmt` and `clippy` with `rustup component add rustfmt clippy` if needed.

```powershell
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
cargo test --release --locked --test server -- --ignored
cargo build --release --locked
New-Item -ItemType Directory -Force -Path .\bin | Out-Null
Copy-Item -LiteralPath .\target\release\arklab.exe -Destination .\bin\arklab.exe -Force
```

The integration tests in [tests/server.rs](tests/server.rs) read real packages and check the Gacha and the barrier. Run the `--ignored` command only with a local server installation. After an update, investigate whether a failure reflects a change in game mechanics or in the file format.

In `src\`, `store.rs` and `read.rs` handle archives, `zen.rs` reads package tables, `defaults.rs` decodes properties, `kismet.rs` disassembles instructions, `settings.rs` reads INI files and `compare.rs` compares hashes. The CLI lives in [src/main.rs](src/main.rs).
