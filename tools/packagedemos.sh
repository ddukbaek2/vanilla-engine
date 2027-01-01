#!/bin/bash
#==============================================================================
# 판(릴리스)에 붙일 테크 데모 바이너리 묶음을 짓는다.
# - 쓰는 법: tools/packagedemos.sh <판 이름> <플랫폼 이름> <실행 파일 폴더> <엔진 저장소> <낼 폴더> <셰이더 꾸러미 폴더>
#   예: tools/packagedemos.sh 0.4.6 macos-universal target/release/examples . out out/shaders
# - 셰이더 꾸러미는 맥의 데모를 Metal 로, 윈도우의 데모를 DirectX 12 로, 리눅스의 데모를 Vulkan 으로 그리게 하는 것이다. tools/bakedemoshaders.sh 가 데모마다 하나씩 구워 두고, 여기서 실행 파일 옆에 둔다. 묶음마다 꼭 있어야 한다. (없으면 데모가 OpenGL 로 돈다)
# - 데모는 자산을 실행할 때의 현재 폴더 기준 상대 경로로 읽는다(examples/assets/..., examples/oldface_assets).
#   그래서 묶음 안에 vanilla-engine 폴더를 저장소와 같은 꼴로 두고, 실행 스크립트가 vanilla-engine 폴더로 들어가 실행한다.
# - 윈도우는 실행 파일 끝에 .exe 가 붙고 실행 스크립트는 .bat, 맥은 .command, 리눅스는 .sh 다.
# - 맥은 서명과 공증을 하지 않은 실행 파일이라 처음 열 때 운영체제가 막을 수 있다(README 에 여는 법).
#==============================================================================
set -e
version="$1"; platform="$2"; executableDirectory="$3"; enginePath="$4"; outputPath="$5"; shaderPath="${6:-}"
if [ -z "$version" ] || [ -z "$platform" ] || [ -z "$executableDirectory" ] || [ -z "$enginePath" ] || [ -z "$outputPath" ] || [ -z "$shaderPath" ]; then
	echo "쓰는 법: packagedemos.sh <판 이름> <플랫폼 이름> <실행 파일 폴더> <엔진 저장소> <낼 폴더> <셰이더 꾸러미 폴더> (꾸러미는 tools/bakedemoshaders.sh 가 굽는다)" >&2
	exit 1
fi
demoList="toonshading oldface ancientmountain neonhorizon uishowcase particleeffects timelineshowcase spriteeffects"
case "$platform" in
	windows*) executableSuffix=".exe" ;;
	*) executableSuffix="" ;;
esac
packageName="vanilla-engine-$version-demos-$platform"
stagePath="$outputPath/$packageName"
rm -rf "$stagePath"
mkdir -p "$stagePath/vanilla-engine/examples"

# 실행 파일과, 실행 파일마다 제 셰이더 꾸러미
for demo in $demoList; do
	cp "$executableDirectory/$demo$executableSuffix" "$stagePath/vanilla-engine/$demo$executableSuffix"
	cp "$shaderPath/$demo.shaderpack" "$stagePath/vanilla-engine/$demo.shaderpack"
done

# 엔진 저장소의 예제 자산(원본 저장소에서 옮겨 온 toonshading, ancientmountain, timelineshowcase, tilemapshowcase 자산 포함)과 라이선스
cp -R "$enginePath/examples/assets" "$stagePath/vanilla-engine/examples/assets"
cp -R "$enginePath/examples/oldface_assets" "$stagePath/vanilla-engine/examples/oldface_assets"
cp "$enginePath/LICENSE" "$enginePath/THIRD_PARTY_LICENSES.md" "$stagePath/vanilla-engine/"

find "$stagePath" -name ".DS_Store" -delete

# 실행 스크립트
for demo in $demoList; do
	case "$platform" in
		windows*)
			printf '@echo off\r\ncd /d "%%~dp0vanilla-engine"\r\n%s.exe\r\n' "$demo" > "$stagePath/run-$demo.bat"
			;;
		macos*)
			printf '#!/bin/bash\ncd "$(dirname "$0")/vanilla-engine" && exec ./%s\n' "$demo" > "$stagePath/run-$demo.command"
			chmod +x "$stagePath/run-$demo.command"
			;;
		*)
			printf '#!/bin/bash\ncd "$(dirname "$0")/vanilla-engine" && exec ./%s\n' "$demo" > "$stagePath/run-$demo.sh"
			chmod +x "$stagePath/run-$demo.sh"
			;;
	esac
done

cat > "$stagePath/README.txt" <<EOF
vanilla-engine $version tech demos ($platform)

실행: run-<데모 이름> 스크립트를 실행합니다(맥 .command, 윈도우 .bat, 리눅스 .sh).
데모는 vanilla-engine 폴더 안에서 실행해야 자산을 찾습니다. 스크립트가 그 폴더로 들어가 실행합니다.
Run: start a run-<demo name> script (.command on macOS, .bat on Windows, .sh on Linux).
The demos read their assets relative to the vanilla-engine folder; the scripts change into it first.

데모: toonshading, oldface, ancientmountain, neonhorizon, uishowcase, particleeffects, timelineshowcase, spriteeffects

macOS: 서명과 공증을 하지 않은 실행 파일입니다. 처음에는 run 스크립트를 Control 키를 누른 채 클릭해 "열기"를 고르거나,
터미널에서 xattr -dr com.apple.quarantine <이 폴더> 를 실행한 뒤 엽니다.
macOS: the executables are not signed or notarized. Control-click a run script and choose Open the first time,
or run xattr -dr com.apple.quarantine <this folder> in Terminal.

macOS 는 Metal, Windows 는 DirectX 12, Linux 는 Vulkan 으로 그립니다. 쓸 수 없으면 OpenGL 로 그립니다. VANILLA_GRAPHICS_DEVICE=opengl 을 주면 어디서나 OpenGL 로 그립니다.
The demos draw with Metal on macOS, DirectX 12 on Windows and Vulkan on Linux, and fall back to OpenGL when it is not available. Set VANILLA_GRAPHICS_DEVICE=opengl to draw with OpenGL everywhere.

Linux: X11 또는 Wayland 데스크톱, OpenGL 3.3, ALSA 가 필요하고, Vulkan 1.1 드라이버가 있으면 그것을 씁니다. Linux needs an X11 or Wayland desktop, OpenGL 3.3 and ALSA; a Vulkan 1.1 driver is used when present.

라이선스: vanilla-engine/LICENSE, vanilla-engine/THIRD_PARTY_LICENSES.md
oldface 의 MetaHuman 자산은 Epic Games 의 것이며 데모 용도로만 씁니다(vanilla-engine/examples/oldface_assets/ASSETS_LICENSE.md).
The MetaHuman assets in oldface belong to Epic Games and are used for this demo only (vanilla-engine/examples/oldface_assets/ASSETS_LICENSE.md).

https://vanillapunch.com/tools/#vanilla-engine
https://github.com/ddukbaek2/vanilla-engine
EOF

(
	cd "$outputPath"
	rm -f "$packageName.zip"
	if command -v zip > /dev/null 2>&1; then
		zip -r -q -y "$packageName.zip" "$packageName"
	else
		7z a -tzip -bso0 "$packageName.zip" "$packageName"
	fi
)
echo "지음: $outputPath/$packageName.zip"
