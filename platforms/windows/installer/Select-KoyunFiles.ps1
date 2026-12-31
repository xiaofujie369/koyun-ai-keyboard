# 暂存完成后，把安装包收成 Koyun 用得到的文件：打字服务、看门狗、词库和模型。设置窗口是 KoyunTranslate.exe（package 作业放进来），
# 所以上游的 WinUI 设置窗口及其运行时、面板、MCP 服务和语音库都不装。按允许清单留，上游以后多出来的文件不会悄悄跟进来。
param([string]$PackageDirectory = $PSScriptRoot)
$ErrorActionPreference = 'Stop'
$files = 'MetasequoiaImeServer.exe', 'MetasequoiaImeWatchdog.exe', 'msime-client-prepare.exe', 'edition.json'
$folders = 'resources', 'rerank-model', 'rerank-model-small', 'pronunciations', 'target-pronunciations', 'character-glosses', 'word-glosses', 'offline-glosses', 'wordbooks', 'plugin-packs'
$server = Join-Path $PackageDirectory 'server_exe'
foreach ($name in $files + @('resources')) { if (-not (Test-Path -LiteralPath (Join-Path $server $name))) { throw "暂存里缺少 $name" } }
$symbols = $files | ForEach-Object { [IO.Path]::ChangeExtension($_, '.pdb') }
$dropped = @(Get-ChildItem -LiteralPath $server | Where-Object { if ($_.PSIsContainer) { $_.Name -notin $folders } else { $_.Name -notin ($files + $symbols) } })
# TIP 只加载 _tip 那一份引擎，普通的那一份只给 Server；32 位没有 Server。
$dropped += @(Get-ChildItem -LiteralPath (Join-Path $PackageDirectory 'tsf_dll/32') -Filter 'msime_host_api_*.dll' | Where-Object Name -notlike '*_tip.dll')
$size = ($dropped | Get-ChildItem -Recurse -File | Measure-Object Length -Sum).Sum
$dropped | Remove-Item -Recurse -Force
Write-Host ("不装 {0} 项，省下 {1:N0} MB：{2}" -f $dropped.Count, ($size / 1MB), ($dropped.Name -join ' '))
