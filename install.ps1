& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    $repo = 'enjoypi/pm3'
    $target = 'x86_64-pc-windows-msvc'

    if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
        throw "install.ps1: 没有 $($env:PROCESSOR_ARCHITECTURE) 的预编译产物；可改用 cargo install --git https://github.com/$repo --bin pm3 从源码安装"
    }

    $tag = (Invoke-RestMethod "https://api.github.com/repos/$repo/releases/latest").tag_name
    if ($tag -notlike 'v*') { throw 'install.ps1: 取不到最新版本号（github 网络不通？）' }
    Write-Host "install.ps1: 安装 pm3 $tag ($target)"

    $home_dir = if ($env:HOME) { $env:HOME } else { $env:USERPROFILE }
    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("pm3-install-" + [guid]::NewGuid())
    New-Item -ItemType Directory -Path $tmp | Out-Null
    try {
        $asset = "pm3-$tag-$target.zip"
        $base = "https://github.com/$repo/releases/download/$tag"
        $zip = Join-Path $tmp $asset
        Invoke-WebRequest -UseBasicParsing -Uri "$base/$asset" -OutFile $zip
        $expected = ((Invoke-WebRequest -UseBasicParsing -Uri "$base/$asset.sha256").Content -split '\s+')[0].ToLower()
        $actual = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
        if ($expected -ne $actual) { throw 'install.ps1: sha256 校验失败，安装中止' }

        $stage = Join-Path $tmp 'stage'
        Expand-Archive -Path $zip -DestinationPath $stage
        $exe = Join-Path $stage 'pm3.exe'

        $cfg = if ($env:PM3_HOME) {
            Join-Path $env:PM3_HOME 'config.yaml'
        } elseif ($env:PM3_CONFIG_DIR) {
            Join-Path $env:PM3_CONFIG_DIR 'config.yaml'
        } else {
            $xdg = if ($env:XDG_CONFIG_HOME) { $env:XDG_CONFIG_HOME } else { Join-Path $home_dir '.config' }
            $xdg_cfg = Join-Path $xdg 'pm3\config.yaml'
            if (Test-Path $xdg_cfg) { $xdg_cfg } else { Join-Path $home_dir '.pm3\config.yaml' }
        }
        if (-not (Test-Path $cfg)) { $cfg = Join-Path $stage 'config.yaml' }

        & $exe --config $cfg install
        if ($LASTEXITCODE -ne 0) { throw "install.ps1: pm3 install 失败（exit $LASTEXITCODE）" }
    } finally {
        Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
    }

    $bin = Join-Path $home_dir '.local\bin'
    Write-Host 'install.ps1: 完成。pm3 已落位（默认 ~\.local\bin\pm3.exe，可用 PM3_INSTALL_PATH 覆盖）并注册开机自启。'
    $user_path = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (-not (($user_path -split ';') -contains $bin)) {
        Write-Warning "install.ps1: $bin 不在用户 PATH 里，请手动加入"
    }
}
