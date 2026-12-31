# 모니터를 1920x1080 과 고른 배율(%)로 바꾸고 해상도마다의 배율을 찍는다. (윈도우, tests/exclusivefullscreen.rs 를 고해상도 모니터처럼 돌릴 때)
# - 해상도마다 배율이 다르면 배타 전체 화면을 드나들 때 창에 배율 바뀜(WM_DPICHANGED)이 온다. 배율이 늘 100% 인 모니터에서는 그 길이 시험되지 않는다.
# - 배율을 바꾸는 요청(-3, -4)은 윈도우 설정 앱이 쓰는 것으로, 문서에 없다. 시험 기계에서만 쓴다.
param([int] $scale = 150)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DisplayScale {
	[DllImport("user32.dll")] static extern int GetDisplayConfigBufferSizes(uint flags, out uint pathCount, out uint modeCount);
	[DllImport("user32.dll")] static extern int QueryDisplayConfig(uint flags, ref uint pathCount, byte[] paths, ref uint modeCount, byte[] modes, IntPtr topology);
	[DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(byte[] packet);
	[DllImport("user32.dll")] static extern int DisplayConfigSetDeviceInfo(byte[] packet);
	[DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int ChangeDisplaySettingsExW(string device, byte[] mode, IntPtr window, uint flags, IntPtr parameter);
	[DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
	[DllImport("user32.dll")] static extern IntPtr MonitorFromPoint(long point, uint flags);
	[DllImport("shcore.dll")] static extern int GetDpiForMonitor(IntPtr monitor, int kind, out uint x, out uint y);

	static byte[] CreatePacket(int kind, int size) {
		uint pathCount, modeCount;
		GetDisplayConfigBufferSizes(2, out pathCount, out modeCount);
		var paths = new byte[72 * pathCount];
		var modes = new byte[64 * modeCount];
		int result = QueryDisplayConfig(2, ref pathCount, paths, ref modeCount, modes, IntPtr.Zero);
		if (result != 0 || pathCount == 0) throw new Exception("QueryDisplayConfig " + result);
		var packet = new byte[size];
		BitConverter.GetBytes(kind).CopyTo(packet, 0);
		BitConverter.GetBytes(size).CopyTo(packet, 4);
		Array.Copy(paths, 0, packet, 8, 12);
		return packet;
	}

	// 고를 수 있는 배율의 차례. (권하는 것이 0, 가장 작은 것, 지금 것, 가장 큰 것)
	public static int[] ReadSteps() {
		var packet = CreatePacket(-3, 32);
		int result = DisplayConfigGetDeviceInfo(packet);
		if (result != 0) throw new Exception("DisplayConfigGetDeviceInfo " + result);
		return new[] { BitConverter.ToInt32(packet, 20), BitConverter.ToInt32(packet, 24), BitConverter.ToInt32(packet, 28) };
	}

	public static int SetStep(int step) {
		var packet = CreatePacket(-4, 24);
		BitConverter.GetBytes(step).CopyTo(packet, 20);
		return DisplayConfigSetDeviceInfo(packet);
	}

	// DEVMODEW: dmSize 68, dmFields 72, dmBitsPerPel 168, dmPelsWidth 172, dmPelsHeight 176. (flags 1 은 레지스트리에 남기기, 4 는 잠깐)
	public static int SetSize(int width, int height, uint flags) {
		var mode = new byte[220];
		BitConverter.GetBytes((ushort) 220).CopyTo(mode, 68);
		BitConverter.GetBytes(0x180000).CopyTo(mode, 72);
		BitConverter.GetBytes(width).CopyTo(mode, 172);
		BitConverter.GetBytes(height).CopyTo(mode, 176);
		return ChangeDisplaySettingsExW(null, mode, IntPtr.Zero, flags, IntPtr.Zero);
	}

	public static uint ReadDpi() {
		SetThreadDpiAwarenessContext(new IntPtr(-4));
		uint x, y;
		GetDpiForMonitor(MonitorFromPoint(0, 1), 0, out x, out y);
		return x;
	}
}
'@
$scaleList = 100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500
"해상도 1920x1080: $([DisplayScale]::SetSize(1920, 1080, 1))"
Start-Sleep 2
$steps = [DisplayScale]::ReadSteps()
"배율의 차례 (가장 작은 것, 지금, 가장 큰 것): $steps"
$step = [Array]::IndexOf($scaleList, $scale) + $steps[0]
"배율 $scale% (차례 $step): $([DisplayScale]::SetStep($step))"
Start-Sleep 2
foreach ($size in @(1920, 1080), @(1680, 1050), @(1600, 900), @(1280, 720), @(1024, 768), @(1920, 1080)) {
	$result = [DisplayScale]::SetSize($size[0], $size[1], 4)
	Start-Sleep 2
	"$($size[0])x$($size[1]) (끝 코드 $result): 배율 $([DisplayScale]::ReadDpi() * 100 / 96)%, 차례 $([DisplayScale]::ReadSteps())"
}
