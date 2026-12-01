[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Tag,
    [string]$Repository = 'v-hiker/FluentBar',
    [string]$ChecksumPath = '',
    [string]$ChangelogPath = 'CHANGELOG.md',
    [string]$OutputPath = ''
)

$ErrorActionPreference = 'Stop'

function Parse-VersionTuple {
    param([string]$TagName)
    $clean = $TagName.Trim() -replace '^v', ''
    $parts = $clean -split '\.'
    if ($parts.Count -lt 3) {
        return $null
    }
    $nums = @()
    foreach ($p in $parts[0..2]) {
        $n = 0
        if (-not [int]::TryParse(($p -replace '[^0-9].*$', ''), [ref]$n)) {
            return $null
        }
        $nums += $n
    }
    return ,$nums
}

function Compare-VersionTuple {
    param([int[]]$A, [int[]]$B)
    for ($i = 0; $i -lt 3; $i++) {
        if ($A[$i] -lt $B[$i]) { return -1 }
        if ($A[$i] -gt $B[$i]) { return 1 }
    }
    return 0
}

function Test-GitRevExists {
    param([string]$Rev)
    $null = & git rev-parse --verify --quiet "$Rev^{commit}" 2>$null
    return ($LASTEXITCODE -eq 0)
}

function Resolve-PreviousTag {
    param([string]$TargetTag)
    $allTags = @(& git tag -l 'v0.0.*' --sort=-v:refname 2>$null | Where-Object { $_ -and ($_ -cne $TargetTag) })
    if ($allTags.Count -eq 0) {
        return ''
    }
    $targetExists = Test-GitRevExists -Rev $TargetTag
    if ($targetExists) {
        foreach ($candidate in $allTags) {
            & git merge-base --is-ancestor $candidate $TargetTag 2>$null
            if ($LASTEXITCODE -eq 0) {
                return $candidate
            }
        }
    }
    $targetTuple = Parse-VersionTuple -TagName $TargetTag
    if ($null -ne $targetTuple) {
        foreach ($candidate in $allTags) {
            $candTuple = Parse-VersionTuple -TagName $candidate
            if ($null -ne $candTuple -and (Compare-VersionTuple -A $candTuple -B $targetTuple) -lt 0) {
                return $candidate
            }
        }
    }
    return ''
}

function Resolve-PsPath {
    param([string]$Path)
    if ([System.IO.Path]::IsPathRooted($Path)) {
        return $Path
    }
    return (Join-Path (Get-Location).ProviderPath $Path)
}

function Extract-ChangelogSection {
    param(
        [string]$Path,
        [string]$TargetTag
    )
    if (-not $Path) {
        return ''
    }
    $resolved = Resolve-PsPath -Path $Path
    if (-not (Test-Path -LiteralPath $resolved -PathType Leaf)) {
        return ''
    }
    $ver = ($TargetTag.Trim() -replace '^v', '')
    $escapedVer = [regex]::Escape($ver)
    $headerRegex = "^##\s+\[?v?$escapedVer\]?(?:\s|$)"
    $lines = [System.IO.File]::ReadAllLines($resolved, [System.Text.Encoding]::UTF8)

    $capturing = $false
    $captured = New-Object System.Collections.Generic.List[string]
    foreach ($line in $lines) {
        if (-not $capturing) {
            if ($line -match $headerRegex) {
                $capturing = $true
            }
            continue
        }
        if ($line -match '^##\s+') {
            break
        }
        $captured.Add($line)
    }
    return (($captured -join "`n").Trim())
}

function Format-CommitLine {
    param(
        [string]$Scope,
        [string]$Description,
        [string]$FullSha,
        [string]$ShortSha,
        [string]$Repo
    )
    $link = if ($Repo) { "[``$ShortSha``](https://github.com/$Repo/commit/$FullSha)" } else { "``$ShortSha``" }
    if ($Scope) {
        return "- **$($Scope.Trim())**: $($Description.Trim()) ($link)"
    }
    return "- $($Description.Trim()) ($link)"
}

function Build-NotesFromGitCommits {
    param(
        [string]$TargetTag,
        [string]$PreviousTag,
        [string]$Repo
    )
    $targetRef = if (Test-GitRevExists -Rev $TargetTag) { $TargetTag } else { 'HEAD' }
    $range = if ($PreviousTag) { "$PreviousTag..$targetRef" } else { $targetRef }
    $sepF = '@@FLUENT_F@@'
    $sepR = '@@FLUENT_R@@'
    $rawLines = & git log --no-merges "--pretty=format:%H${sepF}%h${sepF}%s${sepF}%b${sepR}" $range 2>$null
    $raw = ($rawLines -join "`n")
    if (-not $raw -or -not $raw.Trim()) {
        return ''
    }

    $buckets = @{
        breaking = New-Object System.Collections.Generic.List[string]
        features = New-Object System.Collections.Generic.List[string]
        fixes    = New-Object System.Collections.Generic.List[string]
        perf     = New-Object System.Collections.Generic.List[string]
        refactor = New-Object System.Collections.Generic.List[string]
        docs     = New-Object System.Collections.Generic.List[string]
        build_ci = New-Object System.Collections.Generic.List[string]
        other    = New-Object System.Collections.Generic.List[string]
    }

    $records = @([regex]::Split($raw, [regex]::Escape($sepR)) | Where-Object { $_.Trim().Length -gt 0 })
    $nonReleaseRecords = @()
    foreach ($rec in $records) {
        $fields = [regex]::Split($rec, [regex]::Escape($sepF), [System.Text.RegularExpressions.RegexOptions]::None)
        if ($fields.Count -lt 3) { continue }
        $subj = $fields[2].Trim()
        if ($subj -notmatch '^(?:chore|build)\(release\):\s*') {
            $nonReleaseRecords += ,$fields
        }
    }
    if ($nonReleaseRecords.Count -eq 0) {
        foreach ($rec in $records) {
            $fields = [regex]::Split($rec, [regex]::Escape($sepF), [System.Text.RegularExpressions.RegexOptions]::None)
            if ($fields.Count -ge 3) {
                $nonReleaseRecords += ,$fields
            }
        }
    }

    $ccRegex = '^(?<type>[a-zA-Z]+)(?:\((?<scope>[^)]+)\))?(?<breaking>!)?:\s*(?<desc>.+)$'
    foreach ($fields in $nonReleaseRecords) {
        $fullSha  = $fields[0].Trim()
        $shortSha = $fields[1].Trim()
        $subject  = $fields[2].Trim()
        $body     = if ($fields.Count -ge 4) { $fields[3] } else { '' }
        if (-not $subject) { continue }

        $type = ''
        $scope = ''
        $breakingMark = $false
        $desc = $subject

        if ($subject -match $ccRegex) {
            $type = $Matches['type'].ToLowerInvariant()
            $scope = $Matches['scope']
            $breakingMark = ($Matches['breaking'] -eq '!')
            $desc = $Matches['desc'].Trim()
        } else {
            # Fallback classification for legacy non-Conventional subjects
            if ($subject -match '^(Fix|Resolve|Repair)\b|修复|修正') {
                $type = 'fix'
            } elseif ($subject -match '^(Perf|Optimiz)\b|性能|优化') {
                $type = 'perf'
            } elseif ($subject -match '^(Add|Implement|Upgrade|Support|Feature|Complete)\b|新增|支持|升级') {
                $type = 'feat'
            } elseif ($subject -match '^(Refactor)\b|重构') {
                $type = 'refactor'
            } elseif ($subject -match '^(Doc|Docs|README|Show Batten screenshots)\b|文档') {
                $type = 'docs'
            } elseif ($subject -match '^(ci|build|workflow|action|release|Generate README)\b') {
                $type = 'ci'
            } else {
                $type = 'other'
            }
        }

        $line = Format-CommitLine -Scope $scope -Description $desc -FullSha $fullSha -ShortSha $shortSha -Repo $Repo

        # Hoist breaking changes if flagged with `!:` or `BREAKING CHANGE:` footer
        if ($body -match '(?m)^BREAKING[ -]CHANGE:\s*(.+)$') {
            $bcDesc = $Matches[1].Trim()
            $buckets.breaking.Add((Format-CommitLine -Scope $scope -Description $bcDesc -FullSha $fullSha -ShortSha $shortSha -Repo $Repo))
        } elseif ($breakingMark) {
            $buckets.breaking.Add($line)
        }

        $bucketKey = switch ($type) {
            'feat'     { 'features' }
            'fix'      { 'fixes' }
            'perf'     { 'perf' }
            'refactor' { 'refactor' }
            'docs'     { 'docs' }
            'build'    { 'build_ci' }
            'ci'       { 'build_ci' }
            default    { 'other' }
        }
        $buckets[$bucketKey].Add($line)

        if ($body) {
            foreach ($bLine in ($body -split "`r?`n")) {
                $trimmed = $bLine.Trim()
                if ($trimmed -match '^[-*]\s+(.+)$' -and $trimmed -notmatch '^BREAKING[ -]CHANGE:') {
                    $buckets[$bucketKey].Add("  - $($Matches[1].Trim())")
                }
            }
        }
    }

    $sections = @(
        @{ Title = '### ⚠️ Breaking Changes'; Items = $buckets.breaking },
        @{ Title = '### ✨ Features'; Items = $buckets.features },
        @{ Title = '### 🐛 Bug Fixes'; Items = $buckets.fixes },
        @{ Title = '### ⚡ Performance'; Items = $buckets.perf },
        @{ Title = '### ♻️ Refactor'; Items = $buckets.refactor },
        @{ Title = '### 📝 Documentation'; Items = $buckets.docs },
        @{ Title = '### 🔧 Build & CI'; Items = $buckets.build_ci },
        @{ Title = '### 📦 Other Changes'; Items = $buckets.other }
    )

    $out = New-Object System.Collections.Generic.List[string]
    foreach ($sec in $sections) {
        if ($sec.Items.Count -gt 0) {
            if ($out.Count -gt 0) { $out.Add('') }
            $out.Add($sec.Title)
            foreach ($item in $sec.Items) {
                $out.Add($item)
            }
        }
    }

    # Append PR-generated highlights from GitHub API when available and non-empty
    if ($Repo -and $env:GH_TOKEN -and (Get-Command 'gh' -ErrorAction SilentlyContinue)) {
        try {
            $apiArgs = @('api', "repos/$Repo/releases/generate-notes", '-f', "tag_name=$TargetTag")
            if ($PreviousTag) {
                $apiArgs += @('-f', "previous_tag_name=$PreviousTag")
            }
            $ghBody = & gh @apiArgs --jq '.body' 2>$null
            if ($LASTEXITCODE -eq 0 -and $ghBody) {
                $prLines = @($ghBody -split "`r?`n" | Where-Object {
                    $t = $_.Trim()
                    $t.StartsWith('* ') -and ($t -notmatch 'Full Changelog')
                })
                if ($prLines.Count -gt 0) {
                    if ($out.Count -gt 0) { $out.Add('') }
                    $out.Add('### 🔀 Pull Requests')
                    foreach ($pl in $prLines) {
                        $out.Add($pl.Trim())
                    }
                }
            }
        } catch {
            # Non-fatal fallback; commit grouping above is already complete
        }
    }

    return (($out -join "`n").Trim())
}

$prevTag = Resolve-PreviousTag -TargetTag $Tag
$body = Extract-ChangelogSection -Path $ChangelogPath -TargetTag $Tag
if (-not $body) {
    $body = Build-NotesFromGitCommits -TargetTag $Tag -PreviousTag $prevTag -Repo $Repository
}
if (-not $body) {
    $body = "### 📦 Release`n- Batten $Tag"
}

$footer = New-Object System.Collections.Generic.List[string]
$footer.Add('### 📦 下载说明 / Downloads')
$footer.Add('')
$footer.Add('| 版本 | 文件 | 说明 |')
$footer.Add('| --- | --- | --- |')
$footer.Add('| **安装版（推荐）** | `Batten-x64-setup.exe` | 安装到 `Program Files`（受管理员权限保护），提供开始菜单快捷方式、标准卸载入口与应用内安装器更新 |')
$footer.Add('| **便携版** | `Batten.exe` | 单文件运行，与安装版共用用户配置；新用户使用 `%APPDATA%\Batten`，从 FluentBar 升级时沿用原配置目录 |')

if ($ChecksumPath) {
    $resolvedChecksum = Resolve-PsPath -Path $ChecksumPath
    if (Test-Path -LiteralPath $resolvedChecksum -PathType Leaf) {
        $rawLines = [System.IO.File]::ReadAllLines($resolvedChecksum, [System.Text.Encoding]::UTF8)
        $checksumItems = New-Object System.Collections.Generic.List[string]
        foreach ($rawLine in $rawLines) {
            $trimmed = $rawLine.Trim()
            if (-not $trimmed) { continue }
            if ($trimmed -match '^(?<hash>[0-9a-fA-F]{64})\s+\*?(?<file>.+)$') {
                $hashToken = $Matches['hash'].ToLowerInvariant()
                $fileToken = [System.IO.Path]::GetFileName($Matches['file'].Trim())
                $checksumItems.Add("- ``$fileToken`` SHA-256: ``$hashToken``")
            } elseif ($trimmed -match '^(?<hash>[0-9a-fA-F]{64})$') {
                $hashToken = $Matches['hash'].ToLowerInvariant()
                $fallbackName = [System.IO.Path]::GetFileName($resolvedChecksum) -replace '\.sha256$', ''
                $checksumItems.Add("- ``$fallbackName`` SHA-256: ``$hashToken``")
            }
        }
        if ($checksumItems.Count -gt 0) {
            $footer.Add('')
            $footer.Add('### 🔐 Checksums')
            foreach ($ci in $checksumItems) {
                $footer.Add($ci)
            }
        }
    }
}

if ($Repository) {
    if ($footer.Count -gt 0) { $footer.Add('') }
    if ($prevTag) {
        $footer.Add("**Full Changelog**: https://github.com/$Repository/compare/$prevTag...$Tag")
    } else {
        $footer.Add("**Full Changelog**: https://github.com/$Repository/commits/$Tag")
    }
}

$finalText = $body
if ($footer.Count -gt 0) {
    $finalText = "$finalText`n`n$($footer -join "`n")"
}
$finalText = "$finalText`n"

if ($OutputPath) {
    $resolvedOut = Resolve-PsPath -Path $OutputPath
    $parent = Split-Path -Parent $resolvedOut
    if ($parent -and -not (Test-Path -LiteralPath $parent)) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($resolvedOut, $finalText, $utf8NoBom)
} else {
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
    Write-Output $finalText.TrimEnd()
}
