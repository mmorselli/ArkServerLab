# ArkServerLab

ArkServerLab reads the original ARK Survival Ascended dedicated server files. Work from the project root in PowerShell. The local server lives in `.\arkserver` and SteamCMD in `.\steamcmd`. For a new installation follow [INSTALL.md](INSTALL.md). Never start the server.

Keep local reports in `reports\`. Keep game archives, configuration files, credentials, downloaded tools and reports out of Git.

## Investigating a question

- Before every analysis, [check the public Steam build](README.md#check-the-server-build) and update `.\arkserver` if needed with `powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\update-server.ps1`. Run this once per investigation, even when using both skills. Resolve any failure before analyzing the files. Keep game files read-only throughout the analysis.
- For mechanics, creatures, probabilities, events and schedules, follow [ark-blueprints](.agents/skills/ark-blueprints/SKILL.md).
- For configuration keys, defaults and server options, follow [ark-server-settings](.agents/skills/ark-server-settings/SKILL.md). Use both skills when a question concerns the effect of a setting on game logic.
- Use `.\bin\arklab.exe` from PowerShell. See the [README](README.md) for commands and examples. After a game update, run `.\bin\arklab.exe compare .\reports\baseline.json` if available, then `check` the relevant packages. Keep previous reports. See [Compare game updates](README.md#compare-game-updates) if you need to create the first baseline.
- Cite the class, function, VM labels and relevant values. Distinguish Blueprint evidence, local INI settings, deductions and in-game observations. If logic is native, inherited or only partially decoded, state that limitation and check the relevant local sources.
- After changing the reader, run the [documented checks](README.md#build-and-test), including the integration tests when a local server installation is available. Refresh `bin\arklab.exe` after a successful build.
