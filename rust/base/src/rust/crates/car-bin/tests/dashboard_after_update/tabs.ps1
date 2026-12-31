$script:queried = $false
function Get-CimInstance { $script:queried = $true }
function Get-Process($Id) {
    $live = [pscustomobject]@{Path=$exe; MainWindowHandle=[IntPtr]$Id; Responding=$true}
    $live | Add-Member ScriptMethod Dispose {}
    return $live
}
function Get-TabList($Handle) {
    $id = $Handle.ToInt32()
    $page = ($global:Fakes | Where-Object { $_.ProcessId -eq $id }).Page
    $items = @('overview','pending','history','statistics','diagnostics','settings' | ForEach-Object {
        $item = [pscustomobject]@{Name=$_; Selected=($_ -ceq $page)}
        $item | Add-Member ScriptMethod GetCurrentPropertyValue {
            param($property)
            if ($property -eq [Windows.Automation.SelectionItemPattern]::IsSelectedProperty) { return $this.Selected }
        }
        $item
    })
    $tab = [pscustomobject]@{Items=$items}
    $tab | Add-Member ScriptMethod FindAll { $this.Items }
    $root = [pscustomobject]@{Current=@{ProcessId=$id}; Tab=$tab}
    $root | Add-Member ScriptMethod FindAll { $this.Tab }
    return $root
}
