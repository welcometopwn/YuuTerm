Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName System.Drawing
if (-not ('DialogProbe' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public class DialogProbe {
[DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int width,int height,uint flags);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hwnd,int msg,IntPtr wp,IntPtr lp);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
[DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr hwnd,int index);
[DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr hwnd,int msg,IntPtr wp,IntPtr lp);
[DllImport("user32.dll")] public static extern bool RedrawWindow(IntPtr hwnd,IntPtr rect,IntPtr region,uint flags);
[DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr hwnd,uint cmd);
[DllImport("user32.dll")] public static extern bool GetLayeredWindowAttributes(IntPtr hwnd,out uint color,out byte alpha,out uint flags);
[DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd,IntPtr hdc,int flags);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd,out Rect r);
[StructLayout(LayoutKind.Sequential)] public struct Rect {public int left,top,right,bottom;}
[DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr hwnd,int id);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
[DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr hwnd,IntPtr prev,string cls,string title);
}
'@
}
function Save-FixtureWindow([IntPtr]$Handle,[string]$Path) {
 Start-Sleep -Milliseconds 250
 $rect=[DialogProbe+Rect]::new()
 if(![DialogProbe]::GetWindowRect($Handle,[ref]$rect)){throw 'Missing fixture window'}
 $owner=[DialogProbe+Rect]::new()
 if(![DialogProbe]::GetWindowRect([DialogProbe]::GetWindow($Handle,4),[ref]$owner)){throw 'Missing dialog owner'}
 if([Math]::Abs($rect.left+$rect.right-$owner.left-$owner.right) -gt 40 -or
    $rect.top -ge ($owner.bottom+$owner.top)/2){throw 'Expected prompt near the top center of the fixture'}
 $parent=[DialogProbe]::GetWindow($Handle,4)
 $shade=[DialogProbe]::GetWindow($Handle,2)
 if ([DialogProbe]::GetWindow($shade,4) -ne $parent) {throw 'Expected backdrop below dialog with same owner'}
 [uint32]$color=0
 [byte]$alpha=0
 [uint32]$flags=0
 if(![DialogProbe]::GetLayeredWindowAttributes($shade,[ref]$color,[ref]$alpha,[ref]$flags) -or
    $alpha -eq 0 -or $alpha -eq 255 -or ![DialogProbe]::IsWindowVisible($shade)){
    throw 'Expected a translucent backdrop in the fixture window'
 }
 # PrintWindow sometimes returns before all native child controls are painted.
 # Check the frame and button fills away from the edit text before keeping a capture.
 $bitmap=[Drawing.Bitmap]::new($rect.right-$rect.left,$rect.bottom-$rect.top,[Drawing.Imaging.PixelFormat]::Format24bppRgb)
 try{
  for($attempt=0;$attempt -lt 6;$attempt++){
   [void][DialogProbe]::RedrawWindow($Handle,0,0,0x585)
   $drawing=[Drawing.Graphics]::FromImage($bitmap)
   try {
    $dc=$drawing.GetHdc()
    try {if(![DialogProbe]::PrintWindow($Handle,$dc,2)){throw 'PrintWindow failed'}} finally {$drawing.ReleaseHdc($dc)}
   } finally {$drawing.Dispose()}
   $complete=$true
   foreach($id in 112,113,1){
    $control=[DialogProbe]::GetDlgItem($Handle,$id)
    if(![DialogProbe]::IsWindowVisible($control)){continue}
    $bounds=[DialogProbe+Rect]::new()
    if(![DialogProbe]::GetWindowRect($control,[ref]$bounds)){throw 'Missing credential control'}
    $pixel=$bitmap.GetPixel($bounds.left-$rect.left+6,$bounds.top-$rect.top+5)
    if($pixel.ToArgb() -eq $bitmap.GetPixel(4,4).ToArgb()){$complete=$false}
   }
   if($complete){break}
   Start-Sleep -Milliseconds 80
  }
  if(!$complete){throw 'Incomplete native sign-in capture'}
  $bitmap.Save($Path,[Drawing.Imaging.ImageFormat]::Png)
 }finally{$bitmap.Dispose()}
}

# Owned Win32 dialogs can be nested below the Tauri window in the UIA tree.
function Get-SignInFixtureDialog([int]$ProcessId) {
    $handle = [IntPtr]::Zero
    for ($i=0; $i -lt 32; $i++) {
        $handle = [DialogProbe]::FindWindowEx(0, $handle, '#32770', 'YuuTerm')
        if ($handle -eq [IntPtr]::Zero) { break }
        $owner = 0
        [void][DialogProbe]::GetWindowThreadProcessId($handle, [ref]$owner)
        # FindWindowEx can see the resource before WM_INITDIALOG has set the
        # prompt labels. Wait for the dialog and its masked edit to be shown.
        if ($owner -ne $ProcessId -or ![DialogProbe]::IsWindowVisible($handle)) { continue }
        $edit = [DialogProbe]::GetDlgItem($handle, 108)
        if ($edit -eq [IntPtr]::Zero -or ![DialogProbe]::IsWindowVisible($edit) -or !([DialogProbe]::GetWindowLongW($edit,-16) -band 0x20)) { continue }
        if ([DialogProbe]::SendMessageW($edit,0xd2,0,0) -eq [IntPtr]::Zero) { continue }
        $dialog = [System.Windows.Automation.AutomationElement]::FromHandle($handle)
        if ($dialog.Current.ProcessId -eq $ProcessId) { $dialog }
    }
}


function Test-SignInMonitors([IntPtr]$Handle, [int]$ProcessId) {
    Add-Type -AssemblyName System.Windows.Forms
    $start = [DialogProbe+Rect]::new()
    $owner = 0
    [void][DialogProbe]::GetWindowThreadProcessId($Handle, [ref]$owner)
    if ($owner -ne $ProcessId -or ![DialogProbe]::GetWindowRect($Handle,[ref]$start)) {
        throw 'Missing fixture dialog'
    }
    try {
        foreach ($screen in [Windows.Forms.Screen]::AllScreens) {
            $area = $screen.WorkingArea
            # Keep the native size, z-order and activation while Windows handles DPI changes.
            if (![DialogProbe]::SetWindowPos($Handle,0,($area.X+16),($area.Y+16),0,0,0x15)) {
                throw 'Could not move fixture dialog'
            }
            Start-Sleep -Milliseconds 150
            $dpi = [DialogProbe]::GetDpiForWindow($Handle)
            if (!$dpi -or [Windows.Forms.Screen]::FromHandle($Handle).DeviceName -ne $screen.DeviceName) {
                throw 'Dialog did not reach the requested monitor'
            }
            $edit = [DialogProbe]::GetDlgItem($Handle,108)
            if (![DialogProbe]::IsWindowVisible($edit) -or [DialogProbe]::SendMessageW($edit,0xd2,0,0) -eq 0) {
                throw 'Password field lost visibility or masking'
            }
            Test-SignInAlignment $Handle
            [pscustomobject]@{ Monitor = $screen.DeviceName; Dpi = $dpi }
        }
    } finally {
        if (![DialogProbe]::SetWindowPos($Handle,0,$start.left,$start.top,0,0,0x15)) {
            throw 'Could not restore fixture dialog'
        }
    }
}

function Test-SignInAlignment([IntPtr]$Handle) {
    foreach ($id in 104,108) {
        $field = [DialogProbe]::GetDlgItem($handle,$id)
        if (![DialogProbe]::IsWindowVisible($field)) { continue }
        $frame = [DialogProbe]::GetDlgItem($handle,$(if ($id -eq 104) {112} else {113}))
        $outer = [DialogProbe+Rect]::new()
        $inner = [DialogProbe+Rect]::new()
        if (![DialogProbe]::GetWindowRect($frame,[ref]$outer) -or
            ![DialogProbe]::GetWindowRect($field,[ref]$inner) -or
            [Math]::Abs($inner.top+$inner.bottom-$outer.top-$outer.bottom) -gt 1) {
            throw 'Input is not vertically centered'
        }
    }
}

function Submit-SignInFixture($Dialog, [int]$ProcessId, [string]$UserName, [string]$Password, [switch]$Cancel) {
    $handle = [IntPtr]$Dialog.Current.NativeWindowHandle
    $owner = 0
    [void][DialogProbe]::GetWindowThreadProcessId($handle, [ref]$owner)
    $edit = [DialogProbe]::GetDlgItem($handle, 108)
    if ($owner -ne $ProcessId -or $Dialog.Current.ClassName -ne '#32770' -or
        [DialogProbe]::SendMessageW($edit,0xd2,0,0) -eq [IntPtr]::Zero) {
        throw 'Expected a masked field in the test window'
    }
    if ([DialogProbe]::GetDlgItem($handle,109) -ne [IntPtr]::Zero) { throw 'Unexpected reveal control' }
    Test-SignInAlignment $handle
    $remember = [DialogProbe]::GetDlgItem($handle, 110)
    if ([DialogProbe]::SendMessageW($remember,0xf0,0,0) -ne [IntPtr]::Zero) { throw 'Saving unexpectedly enabled' }
    $key = 27
    if (!$Cancel) {
        foreach ($id in 104,108) {
            $field = [DialogProbe]::GetDlgItem($handle,$id)
            if (![DialogProbe]::IsWindowVisible($field)) { continue }
            $text = if ($id -eq 104) { $UserName } else { $Password }
            [void][DialogProbe]::SendMessageW($field,0xb1,0,-1)
            foreach ($character in $text.ToCharArray()) {
                [void][DialogProbe]::SendMessageW($field,0x102,[int]$character,1)
            }
            if ([DialogProbe]::SendMessageW($field,14,0,0).ToInt32() -ne $text.Length) {
                throw 'Fixture input was not accepted'
            }
        }
        $key = 13
    }
    if (![DialogProbe]::PostMessageW($edit,0x100,$key,1)) { throw 'Cannot submit fixture dialog' }
}
