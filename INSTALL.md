# Install ArkServerLab for an AI agent

Give an agent with Windows shell, network and file access this prompt.

> Install ArkServerLab on this computer by following https://raw.githubusercontent.com/mmorselli/ArkServerLab/main/INSTALL.md. Install the missing prerequisites, prepare both project skills, download the dedicated server if needed, and verify that both skills work. Leave the game server stopped.

## Instructions for the agent

Carry out the steps below on the user's Windows computer. Continue through verification and report the result. A browser-only agent cannot perform the local installation. If a permission prompt, license decision or restart needs the user, explain what is needed and resume from that step afterward.

Use **64-bit PowerShell 5.1 or later on Windows x64**. Use a normal user account and let system installers request elevation when needed. Do not start the game server, open firewall ports, collect Steam credentials, edit game files or publish anything. This installs an offline analysis workspace.

### 1. Choose a location and check prerequisites

Use the user's preferred local folder or default to `$HOME\ArkServerLab`. Prefer a short path on a drive with room for a large download. One Windows server installation occupied about 15 GB. Allow extra space for Steam staging, Rust, build tools and future patches. Check the system drive too. The download size varies by build.

```powershell
$root = Join-Path $HOME 'ArkServerLab'
Get-PSDrive -PSProvider FileSystem | Select-Object Name, Free
Get-Command git, cargo, rustc, rustup, winget -ErrorAction SilentlyContinue
```

Keep the chosen `$root` for all steps. If it already contains this checkout, verify its origin and reuse it. Preserve all local changes. If it belongs to another project, choose an unused directory. Never reset, clean or overwrite an unrelated folder.

### 2. Get the project and both skills

If Git is missing, install [Git for Windows](https://git-scm.com/install/windows) with `winget install --id Git.Git --exact --source winget`. Open a new shell if needed for PATH changes and restore `$root`. For a fresh installation run the following commands.

```powershell
git clone --branch main https://github.com/mmorselli/ArkServerLab.git "$root"
if ($LASTEXITCODE -ne 0) { throw 'Clone failed.' }
Set-Location -LiteralPath $root
```

For an existing checkout, go directly to `Set-Location -LiteralPath $root`. Check `git remote get-url origin` and `git status --short`. Read `AGENTS.md`, the local `INSTALL.md` and `setup.ps1`. The clone includes the reader, locked dependencies and two project skills under `.agents\skills`. Keep them together in the checkout.

### 3. Prepare the Windows build tools

Use the existing toolchain if it can build this project. Check `rustc -vV` and `cargo --version`. Use current stable Rust with the `x86_64-pc-windows-msvc` host and a Windows SDK. To detect the Visual C++ tools, use the following command.

```powershell
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (Test-Path -LiteralPath $vswhere) {
    & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
}
```

Run **only the missing installs**, one at a time. Wait for each to finish and check its exit status. If Visual Studio is already installed without the required components, use Visual Studio Installer to add **Desktop development with C++**, the x64 MSVC tools and a Windows SDK.

```powershell
winget install --id Microsoft.VisualStudio.2022.BuildTools --exact --source winget --override '--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
winget install --id Rustlang.Rustup --exact --source winget
```

If WinGet is unavailable, use the official [Git](https://git-scm.com/install/windows), [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) and [Rust](https://rust-lang.org/tools/install/) installers for the missing components. See [Microsoft's Rust setup guide](https://learn.microsoft.com/en-us/windows/dev-environment/rust/setup) for the Windows prerequisites.

After installing, refresh PATH in a new PowerShell session, restore `$root` and return to it. If rustup needs an up-to-date MSVC toolchain, run the following in the session used for setup. This selects it for this session without changing the user's global default.

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc --profile minimal
if ($LASTEXITCODE -ne 0) { throw 'Rust installation failed.' }
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-msvc'
rustc -vV
cargo --version
```

### 4. Build the reader and install the server

Run the checked-out script from the project root. Allow enough time for Cargo and SteamCMD to finish. Monitor progress and avoid starting a second instance.

```powershell
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\setup.ps1
if ($LASTEXITCODE -ne 0) { throw 'Setup did not finish. Inspect the error before retrying.' }
```

The execution policy option applies only to this PowerShell process. Respect any managed policy on the computer.

The script builds `bin\arklab.exe` with `cargo build --release --locked`, creates `steamcmd\`, `arkserver\` and `reports\`, and downloads [SteamCMD for Windows](https://developer.valvesoftware.com/wiki/SteamCMD#Windows) from Valve if missing. It verifies the new executable's Valve signature. For an empty server folder, it runs the following command internally with an absolute path. **Do not run it again after setup.**

```powershell
$server = Join-Path $root 'arkserver'
& .\steamcmd\steamcmd.exe +force_install_dir $server +login anonymous +app_update 2430930 validate +quit
```

App ID `2430930` is the [ARK Survival Ascended dedicated server](https://ark.wiki.gg/wiki/Dedicated_server_setup#Server_Installation). Existing server files are reused without updating them. Setup checks seven packages and creates `reports\baseline.json` only when absent.

- If SteamCMD restarts during bootstrap or the download is interrupted, wait for SteamCMD to exit. If `steamcmd\arklab-download.pending` exists and this is the same unfinished download, rerun `powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\setup.ps1 -ResumeDownload`. This can validate and replace files in that unfinished installation.
- If an existing server is incomplete, preserve it. Check the path and use a separate, empty checkout for a fresh installation. If decoding fails after a patch, inspect the reported package and `issues` before attempting any redownload.
- If compilation fails, check the Rust version, MSVC linker, Windows SDK and Cargo network access. Rerun setup once the cause is resolved. Never remove `Cargo.lock` to work around an error.

### 5. Verify the skills and hand off the workspace

Use the project folder as the agent's workspace. Read [ark-blueprints](.agents/skills/ark-blueprints/SKILL.md) and [ark-server-settings](.agents/skills/ark-server-settings/SKILL.md) from disk. For hosts that discover skills at startup, open a fresh session in this folder if needed. Other agents can follow the two Markdown files directly.

Run all three checks. Use the explicit server path even if the machine has a different `ARK_SERVER_DIR`.

```powershell
$lab = '.\bin\arklab.exe'
& $lab --server .\arkserver check
if ($LASTEXITCODE -ne 0) { throw 'Package check failed or was partial.' }
& $lab --server .\arkserver code Gacha_Character_BP InitializeProduction --filter RandomFloat -C 2
if ($LASTEXITCODE -ne 0) { throw 'Blueprint check failed or was partial.' }
& $lab --server .\arkserver settings ElementalIsland --asset DT_DayCycle
if ($LASTEXITCODE -ne 0) { throw 'Settings check failed or was partial.' }
```

Confirm the package index is nonempty, both sample packages decode, the code output contains a VM label and `RandomFloat`, and the settings output includes an `EI_ApplyServerSettings` reference. A fresh server can have zero INI matches. A successful exit alone does not guarantee a filter matched. If an expected reference has changed, investigate and report the difference.

Tell the user the project path, the two skill names, whether the server was downloaded or reused, and what passed. Mention any required workspace reload or remaining error. Offer a first question such as **“Use $ark-blueprints to trace how a Gacha chooses its resources.”**
