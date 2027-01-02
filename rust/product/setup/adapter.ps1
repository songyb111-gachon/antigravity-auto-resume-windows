# The caller has verified the installation. Only the incoming core knows
# these commands on an upgrade from Python. A kept uninstall has its verifier.
function Invoke-ProductAdapter($Action) {
    if ($Uninstall -and $finishing) {
        # The verified core went last. Only a missing plugin allows a
        # restart without it. Inspect each component before descending.
        if ($Action -cin 'check','remove') {
            try {
                $profileDir = $env:USERPROFILE
                if (-not $profileDir -and $env:HOMEDRIVE -and $env:HOMEPATH) {
                    $profileDir = $env:HOMEDRIVE + $env:HOMEPATH
                }
                $data = $env:ANTIGRAVITY_HOME
                if (-not $data) {
                    $base = if ($env:USERPROFILE) { $env:USERPROFILE } elseif ($env:HOME) { $env:HOME } else { $profileDir }
                    $data = $base + '\.gemini\antigravity'
                }
                $data = $data.Replace('/', '\').TrimEnd('\')
                if ($data.StartsWith('~\')) { $data = $profileDir + $data.Substring(1) }
                if ($data -cnotmatch '^[A-Za-z]:\\[^:<>|"?*\x00-\x1f]+$' -or
                    $data -match '[. ](\\|$)|\\\\') { throw 'Unclear store' }
                $store = [IO.Path]::GetDirectoryName($data)
                $target = [IO.Path]::Combine($store, 'config\plugins\antigravity-auto-resume')
                $part = $target.Substring(0,3)
                foreach ($name in $target.Substring(3).Split('\')) {
                    $part = [IO.Path]::Combine($part, $name)
                    try { $flags = [IO.File]::GetAttributes($part) }
                    catch [IO.FileNotFoundException] { return $true }
                    catch [IO.DirectoryNotFoundException] { return $true }
                    if (($flags -band [IO.FileAttributes]::ReparsePoint) -or
                        -not ($flags -band [IO.FileAttributes]::Directory)) { break }
                }
            } catch { # Unreadable is not absent.
            }
        }
        throw 'Run Uninstall.cmd from the archive to verify the plugin.'
    }
    $program = if ($Uninstall) { $verifier } else { $PayloadCore }
    $change = if ($AllowEditionChange) { 'change' } else { 'same' }
    $words = @("plugin-$Action", $OwnedHome)
    switch -CaseSensitive ($Action) {
        'check' {
            if ($Uninstall) { $words += 'remove' }
            else {
                # This hook precedes the installer's edition question. Let it
                # ask before the swap, then require consent again at publish.
                if ((Test-Path -LiteralPath $AppDir) -and
                    (Get-Edition -Src (Join-Path $AppDir 'src')) -cne $edition) { $change = 'change' }
                $words += @($edition, $change)
            }
        }
        'publish' {
            # Validate and publish the installed copy, after the core has
            # finished copying app. The archive can still undo a bad copy.
            $program = $Core
            $words += @($edition, $change, $script:PluginPublication)
        }
        'restore' {
            $words += $script:PluginPublication
        }
        'remove' { if (-not $Uninstall) { throw 'Plugin removal requires uninstall.' } }
        default { throw 'Unknown plugin setup action.' }
    }
    if (-not (Test-OrdinaryFile $program) -or
        $AppDir -ine (Join-Path $OwnedHome 'app')) {
        throw 'Setup could not verify the plugin installer.'
    }
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = $program
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.Arguments = (@(foreach ($word in $words) {
        if (-not $word -or $word -match '["\r\n]|\\$') { throw 'Invalid plugin setup argument.' }
        '"' + $word + '"'
    }) -join ' ')
    $timeout = $false
    $child = $null
    try {
        $child = [Diagnostics.Process]::Start($start)
        $out = $child.StandardOutput.ReadToEndAsync()
        $err = $child.StandardError.ReadToEndAsync()
        if (-not $child.WaitForExit(300000)) {
            $timeout = $true
            try { $child.Kill() } catch { if (-not $child.HasExited) { throw } }
            if (-not $child.WaitForExit(10000)) { throw 'Still running' }
        } elseif (-not [Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($out,$err), 10000)) {
            $timeout = $true
        } else {
            $code = $child.ExitCode
            $reply = $out.Result
            $errorText = $err.Result
        }
    } catch { throw 'Setup could not run the plugin installer.' }
    finally { if ($child) { $child.Dispose() } }

    if ($timeout) { throw 'Plugin setup timed out. Wait for the files to be released and try again.' }
    if ($errorText -or $reply -cnotmatch '\A([a-z]+)\r?\n\z') {
        throw 'The plugin installer did not return one clear answer.'
    }
    $word = $Matches[1]
    if ($code -eq 0 -and $word -ceq 'skipped' -and $Uninstall -and $Action -cin 'check','remove') {
        if ($Action -ceq 'remove') { Write-Host 'Setup left a different plugin or file in place.' }
        return $true
    }
    if ($code -eq 0 -and $word -ceq 'saved' -and $Action -cin 'publish','remove','restore') {
        Write-Host 'Setup kept a plugin copy in plugin-history under the installation folder.'
        return $true
    }
    if ($code -eq 0 -and $word -ceq 'ok') {
        if ($Action -ceq 'check' -and -not $Uninstall) { Ok 'Found Antigravity' }
        return $true
    }
    switch -CaseSensitive ($word) {
        'running' {
            if ($Action -ceq 'check' -and -not $Uninstall) {
                throw 'Antigravity is holding the plugin files; the program files were not replaced.'
            }
            if ($Uninstall) { throw 'Close Antigravity to release the plugin files, then run this uninstaller again.' }
            throw 'Close Antigravity to release the plugin files, then run setup again.'
        }
        'held' { throw 'Close the program using the plugin files and try again.' }
        'unknown' { throw 'Setup could not check which programs hold the plugin files. Try again.' }
        'busy' { throw 'Another plugin setup is running. Wait for it to finish.' }
        'home' { throw 'Setup could not confirm the installation folder.' }
        'store' { throw 'Setup could not verify the Antigravity plugin folder.' }
        'another' { throw 'The Antigravity plugin belongs to a different installation.' }
        'foreign' { throw 'Something else occupies the Antigravity plugin folder.' }
        'edited' { throw 'The plugin files have changed. Keep your edits and restore the original files first.' }
        'edition' { throw 'Setup could not confirm the plugin edition or permission to change it.' }
        'version' { throw 'Setup cannot recognize this plugin version.' }
        'payload' { throw 'The plugin files are incomplete. Get a fresh copy of the archive.' }
        'desktop' { throw 'The Antigravity desktop app was not found. Install it or open it and try again.' }
    }
    if ($Action -ceq 'restore') { throw 'Setup could not put the previous plugin back. Keep the plugin history for repair.' }
    throw 'The plugin installer did not confirm success. Run setup again.'
}
