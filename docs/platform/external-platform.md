# 바깥 플랫폼 붙이기

표준 창 라이브러리가 없는 기기에 vanilla-engine 을 올리려는 사람이 엔진 저장소를 고치지 않고 새 플랫폼을 붙이는 법이다. 엔진 밖의 크레이트 하나가 `ExternalPlatform` 트레이트를 구현하고, 게임의 시작 파일이 그것을 엔진에 끼운다. 이 문서의 코드는 모두 실제로 컴파일되는 크레이트에서 옮긴 것이고, 같은 크레이트를 창 없는 화면으로 바꿔 몇 프레임 돌려 확인했다.

## 1. 언제 쓰는가

- 데스크탑(윈도우, 맥, 리눅스)과 웹은 엔진이 이미 지원한다. 이 문서는 필요 없다.
- 창을 만들어 주는 표준 라이브러리(winit 이나 glutin 이 닿는 곳)가 없고, 기기의 SDK 로 화면, 입력, 소리, 파일을 직접 다뤄야 하는 기기에 쓴다. 운영체제 SDK 가 비공개 약관 아래 있는 기기도 같다. 그런 SDK 를 부르는 코드는 엔진 저장소에 둘 수 없으므로 따로 둔 크레이트에 둔다.
- 엔진은 루프를 직접 돈다. 플랫폼은 "사건을 달라" 와 "화면을 넘겨라" 에 답만 한다. 그래서 프레임 차례, 최대 FPS, 렌더 배율, 캔버스 비 제한, 멈춤의 차례가 기기마다 달라지지 않는다.

## 2. 엔진과 플랫폼이 나누는 일

프레임 하나는 이 차례로 돈다. 모든 함수는 플랫폼을 끼운 스레드(주 스레드)에서 불리고, 소리 채우기만 소리 스레드에서 부른다.

| 차례 | 하는 쪽 | 일 |
|---|---|---|
| 1 | 엔진 | 최대 FPS 의 차례가 올 때까지 기다린다. |
| 2 | 플랫폼 | `poll_events` 로 지난 프레임 뒤의 사건을 넘긴다. |
| 3 | 엔진 | 사건을 게임에 알린다. (입력, 포커스, 가려짐, 멈춤, 끝내기, 화면 바뀜) |
| 4 | 엔진 | 게임의 프레임을 돌고 그린다. |
| 5 | 플랫폼 | `present_screen` 으로 다 그린 화면을 넘긴다. 수직 동기는 여기서 기다린다. |

플랫폼의 함수 안에서 엔진을 부르지 않는다. 그 동안 엔진이 플랫폼을 빌려 쓰고 있어서, 플랫폼에 되묻는 엔진 함수(`Engine::read_local_time`, `Engine::open_url`, `Engine::is_coarse_pointer` 같은 것)를 안에서 부르면 기본값으로 답한다.

플랫폼에 두지 않는 것이 있다. 계정, 도전 과제, 클라우드 세이브는 `PlatformService` 가 맡는다(12 절). 시스템 글꼴은 없다(10 절).

## 3. 크레이트 준비

### 3.1 폴더

플랫폼 크레이트와 게임 크레이트를 한 작업 공간(workspace)에 둔다. 엔진 저장소는 이 폴더 옆에 받아 둔다. (git 의존이면 경로 대신 저장소 주소를 쓴다)

```text
my-device/
	Cargo.toml          작업 공간
	.cargo/config.toml  cfg 를 켠다
	myplatform/         ExternalPlatform 을 구현한 크레이트
		Cargo.toml
		src/lib.rs
		src/device.rs   그 기기의 SDK 를 부르는 자리. 기기마다 다른 것은 이 파일에 모은다
	mygame/             게임의 시작 파일
		Cargo.toml
		src/main.rs
```

### 3.2 cfg 켜기

바깥 갈래는 기능(feature)이 아니라 cfg `vanilla_external_platform` 으로 켠다. 어떤 기계로 짓는지가 빌드 전체에 한 번 걸려야 하기 때문이다. (기능은 의존하는 크레이트 하나가 켜도 섞여 들어온다) 이 cfg 를 켜면 데스크탑 갈래와 그 의존(winit, glutin, arboard, gilrs, cpal, sys-locale, 운영체제 글꼴 크레이트)이 빠지고 바깥 갈래가 들어간다. 켜지 않은 빌드에는 트레이트와 타입만 있고 `install_external_platform` 은 없다.

작업 공간 뿌리의 `.cargo/config.toml`:

```toml
[build]
rustflags = ["--cfg", "vanilla_external_platform"]
```

그 기기의 대상만 켜려면 `[target.<대상 이름>]` 아래에 같은 `rustflags` 를 둔다. 환경 변수 `RUSTFLAGS` 로 줄 수도 있다.

작업 공간 `Cargo.toml`:

```toml
[workspace]
resolver = "2"
members = ["myplatform", "mygame"]
```

### 3.3 플랫폼 크레이트의 Cargo.toml

```toml
[package]
name = "my-platform"
version = "0.1.0"
edition = "2021"

[lib]
name = "my_platform"

[dependencies]
vanilla-engine = { path = "../../vanilla-engine", default-features = false }
```

- 엔진 크레이트의 패키지 이름은 `vanilla-engine` 이고 코드에서는 `vanilla` 로 부른다.
- `default-features = false` 는 C 컴파일러가 없는 기기에서 짓기 위한 것이다. 엔진의 `tls` 기능(데스크탑 wss://)이 C 로 지어지는 암호 라이브러리를 쓰기 때문이다. 기기에서 wss:// 가 필요 없으면 끈다.
- 플랫폼 크레이트는 cfg 를 켜지 않아도 컴파일된다. cfg 가 필요한 함수는 게임 쪽의 `install_external_platform` 하나뿐이다.

### 3.4 게임 크레이트의 Cargo.toml

```toml
[package]
name = "my-game"
version = "0.1.0"
edition = "2021"

[dependencies]
vanilla-engine = { path = "../../vanilla-engine", default-features = false }
my-platform = { path = "../myplatform" }

[lints.rust]
unexpected_cfgs = { level = "warn", check-cfg = ['cfg(vanilla_external_platform)'] }
```

`[lints.rust]` 줄은 이 cfg 를 알려 주어 `unexpected_cfgs` 경고를 막는다. 게임의 시작 파일에서 `#[cfg(vanilla_external_platform)]` 를 쓸 때만 필요하다.

## 4. ExternalPlatform 트레이트의 함수

앞의 다섯은 꼭 구현하고, 나머지는 구현하지 않으면 적힌 처음 값으로 돈다.

| 함수 | 꼭 | 불리는 때 | 돌려줄 것 | 구현하지 않으면 |
|---|---|---|---|---|
| `get_name` | 예 | 기록과 진단 | 플랫폼 이름. | |
| `create_screen` | 예 | `Engine::new` 안. 실패하면 `Engine::run` 이 한 번 더. `Device` 로 준 장치를 잃으면 다시 | 그리는 데 쓸 `PlatformGraphicSource`. 못 만들면 `Err(까닭 글)`. | |
| `read_screen_state` | 예 | `create_screen` 뒤와 `ScreenChanged` 를 받았을 때, 멈춤에서 돌아온 뒤 | 화면 너비, 높이, 배율, 세이프 에어리어, 손가락이 주된 손인지. | |
| `poll_events` | 예 | 프레임마다 한 번, 엔진 프레임 앞 | 반환값 없이 `event_list` 에 사건을 온 차례대로 넣는다. 기다리지 않는다. | |
| `present_screen` | 예 | 프레임마다 한 번, 그린 뒤 | 넘겼으면 `Ok(())`. 실패하면 `Err(까닭 글)` 이고 엔진은 기록만 남기고 다음 프레임을 그린다. | |
| `complete_suspend` | 아니요 | 멈춤 사건을 받아 게임에 알린 뒤 | 없음. 멈춰도 된다고 운영체제에 알리고 다시 돌게 된 뒤에 돌아온다. | 바로 돌아온다. |
| `shutdown` | 아니요 | 루프가 끝나고 플랫폼 서비스와 소리를 끝낸 뒤 한 번 | 없음. | 아무것도 하지 않는다. |
| `read_gamepad_list` | 아니요 | 프레임마다 한 번 | 지금 붙은 패드의 지금 상태. | 빈 목록. |
| `vibrate_gamepads` | 아니요 | `GamepadManager::vibrate` | 없음. | 떨지 않는다. |
| `start_audio` | 아니요 | 엔진이 소리를 처음 쓸 때, 가려졌다 다시 보일 때 | 소리를 내기 시작했으면 `Ok(())`. | `Err` 이고 게임은 소리 없이 돈다. |
| `stop_audio` | 아니요 | `start_audio` 가 된 뒤, 루프가 끝나고 `shutdown` 앞에 한 번 | 없음. | 아무것도 하지 않는다. |
| `get_asset_source` | 아니요 | 플랫폼을 끼울 때 한 번 | 애셋을 읽는 `Arc<dyn PlatformAssetSource>`. | 표준 라이브러리의 파일(`StandardAssetSource`). |
| `get_storage_directory` | 아니요 | `LocalStorage` 를 처음 읽을 때와 쓸 때마다 | 저장 폴더. | `None` 이고 메모리에만 둔다. |
| `read_language_tag_list` | 아니요 | 언어를 읽을 때마다 | 앞선 것부터의 언어 목록. (`"ko-KR"` 꼴) | 빈 목록이고 게임의 기본 언어다. |
| `read_local_time` | 아니요 | `Engine::read_local_time` | 그 시각을 이 기기의 시간대로 본 `LocalTime`. | `None` 이고 협정 세계시로 본다. |
| `open_url` | 아니요 | `Engine::open_url` (http, https, mailto, tel 만 온다) | 열기를 넘겼으면 `true`. | `false`. |

## 5. 플랫폼 크레이트의 몸

아래가 위 표를 모두 채운 `src/lib.rs` 이다. 기기마다 다른 부분은 모두 `device` 모듈의 함수로 모았다. `device.rs` 의 함수는 이 문서에서는 빈 몸으로 두었고(5.1), 실제 기기에서는 그 기기의 SDK 로 채운다.

```rust
mod device;

use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vanilla::{
	ExternalPlatform, Gamepad, LocalTime, PlatformAssetFile, PlatformAssetSource, PlatformAudioRenderer, PlatformEvent, PlatformGraphicSource, PlatformScreenRequest, PlatformScreenState, PlatformService,
};

use device::RawEvent;

const AUDIO_CHANNEL_COUNT: usize = 2;

pub struct MyPlatform {
	known_screen_size: (u32, u32),
	is_audio_open: bool,
}

impl MyPlatform {
	pub fn new() -> MyPlatform {
		MyPlatform {
			known_screen_size: (0, 0),
			is_audio_open: false,
		}
	}
}

impl Default for MyPlatform {
	fn default() -> MyPlatform {
		MyPlatform::new()
	}
}

impl ExternalPlatform for MyPlatform {
	fn get_name(&self) -> &str {
		"my-platform"
	}

	fn create_screen(&mut self, screen_request: &PlatformScreenRequest) -> Result<PlatformGraphicSource, String> {
		device::open_screen(screen_request.preferred_width, screen_request.preferred_height)?;
		self.known_screen_size = device::read_screen_size();
		Ok(PlatformGraphicSource::OpenGl(Box::new(device::find_function)))
	}

	fn read_screen_state(&self) -> PlatformScreenState {
		let (width, height) = device::read_screen_size();
		PlatformScreenState { width, height, ..PlatformScreenState::default() }
	}

	fn poll_events(&mut self, event_list: &mut Vec<PlatformEvent>) {
		while let Some(raw_event) = device::take_raw_event() {
			match raw_event {
				RawEvent::Key { code, is_pressed } => {
					event_list.push(PlatformEvent::KeyChanged { code, is_pressed });
				}
				RawEvent::Resized => {
					event_list.push(PlatformEvent::ScreenChanged);
				}
				RawEvent::Suspend => {
					event_list.push(PlatformEvent::SuspendRequested);
				}
				RawEvent::Quit => {
					event_list.push(PlatformEvent::ExitRequested);
				}
			}
		}
		let screen_size = device::read_screen_size();
		if screen_size != self.known_screen_size {
			self.known_screen_size = screen_size;
			event_list.push(PlatformEvent::ScreenChanged);
		}
	}

	fn present_screen(&mut self) -> Result<(), String> {
		device::swap_buffers()
	}

	fn complete_suspend(&mut self) {
		device::acknowledge_suspend();
	}

	fn shutdown(&mut self) {
	}

	fn read_gamepad_list(&mut self) -> Vec<Option<Gamepad>> {
		device::read_gamepads()
	}

	fn vibrate_gamepads(&mut self, strong_magnitude: f64, weak_magnitude: f64, duration_milliseconds: u32) {
		device::vibrate(strong_magnitude, weak_magnitude, duration_milliseconds);
	}

	fn start_audio(&mut self, audio_renderer: PlatformAudioRenderer) -> Result<(), String> {
		let fill_renderer = audio_renderer.clone();
		let sample_rate = device::open_audio(Box::new(move |output: &mut [f32]| {
			fill_renderer.render_interleaved(output, AUDIO_CHANNEL_COUNT);
		}))?;
		audio_renderer.set_sample_rate(sample_rate);
		self.is_audio_open = true;
		Ok(())
	}

	fn stop_audio(&mut self) {
		if self.is_audio_open {
			self.is_audio_open = false;
			device::close_audio();
		}
	}

	fn get_asset_source(&self) -> Arc<dyn PlatformAssetSource> {
		Arc::new(PackAssetSource)
	}

	fn get_storage_directory(&self) -> Option<PathBuf> {
		device::read_save_directory()
	}

	fn read_language_tag_list(&self) -> Vec<String> {
		device::read_languages()
	}

	fn read_local_time(&self, epoch_seconds: i64) -> Option<LocalTime> {
		device::convert_local_time(epoch_seconds)
	}

	fn open_url(&mut self, _url: &str) -> bool {
		false
	}
}

struct PackAssetSource;

impl PlatformAssetSource for PackAssetSource {
	fn has_file(&self, path: &Path) -> bool {
		device::read_pack_file(path).is_some()
	}

	fn read_file(&self, path: &Path) -> std::io::Result<Vec<u8>> {
		device::read_pack_file(path).ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
	}

	fn open_file(&self, path: &Path) -> std::io::Result<Box<dyn PlatformAssetFile>> {
		let bytes = self.read_file(path)?;
		Ok(Box::new(PackAssetFile(Cursor::new(bytes))))
	}
}

struct PackAssetFile(Cursor<Vec<u8>>);

impl Read for PackAssetFile {
	fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
		self.0.read(buffer)
	}
}

impl Seek for PackAssetFile {
	fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
		self.0.seek(position)
	}
}

impl PlatformAssetFile for PackAssetFile {
	fn get_byte_length(&self) -> Option<u64> {
		Some(self.0.get_ref().len() as u64)
	}
}

pub struct MyPlatformService;

impl PlatformService for MyPlatformService {
	fn get_name(&self) -> &str {
		"my-platform-service"
	}

	fn take_user_changed(&mut self) -> bool {
		device::take_user_changed()
	}
}
```

### 5.1 device.rs 의 빈 몸

```rust
use std::ffi::{c_void, CStr};
use std::path::{Path, PathBuf};
use vanilla::{Gamepad, LocalTime};

pub enum RawEvent {
	Key { code: &'static str, is_pressed: bool },
	Resized,
	Suspend,
	Quit,
}

pub fn open_screen(width: u32, height: u32) -> Result<(), String> {
	let _ = (width, height);
	Err(String::from("open_screen is not written yet"))
}

pub fn find_function(name: &CStr) -> *const c_void {
	let _ = name;
	std::ptr::null()
}

pub fn read_screen_size() -> (u32, u32) {
	(1920, 1080)
}

pub fn swap_buffers() -> Result<(), String> {
	Ok(())
}

pub fn take_raw_event() -> Option<RawEvent> {
	None
}

pub fn acknowledge_suspend() {
}

pub fn read_gamepads() -> Vec<Option<Gamepad>> {
	Vec::new()
}

pub fn vibrate(strong_magnitude: f64, weak_magnitude: f64, duration_milliseconds: u32) {
	let _ = (strong_magnitude, weak_magnitude, duration_milliseconds);
}

pub fn open_audio(fill_buffer: Box<dyn FnMut(&mut [f32]) + Send>) -> Result<f64, String> {
	let _ = fill_buffer;
	Err(String::from("open_audio is not written yet"))
}

pub fn close_audio() {
}

pub fn read_pack_file(path: &Path) -> Option<Vec<u8>> {
	let _ = path;
	None
}

pub fn read_languages() -> Vec<String> {
	vec![String::from("en-US")]
}

pub fn read_save_directory() -> Option<PathBuf> {
	None
}

pub fn convert_local_time(epoch_seconds: i64) -> Option<LocalTime> {
	let _ = epoch_seconds;
	None
}

pub fn take_user_changed() -> bool {
	false
}
```

`device` 의 함수 하나가 하는 일은 다음과 같다.

| 함수 | 하는 일 |
|---|---|
| `open_screen` | 화면과 OpenGL 3.3 코어 컨텍스트를 만들어 이 스레드에 건다. |
| `find_function` | OpenGL 함수 이름으로 주소를 준다. 없는 함수는 널. |
| `read_screen_size` | 그리는 화면의 크기. (물리 픽셀) |
| `swap_buffers` | 다 그린 화면을 넘긴다. |
| `take_raw_event` | 기기가 쌓아 둔 사건 하나를 꺼낸다. |
| `acknowledge_suspend` | 운영체제에 멈춰도 된다고 알리고, 다시 돌게 될 때까지 기다린다. |
| `read_gamepads`, `vibrate` | 패드 읽기와 떨기. |
| `open_audio`, `close_audio` | 소리 장치를 열고 닫는다. 열면 소리 스레드에서 채우기 함수를 계속 부른다. |
| `read_pack_file` | 기기의 애셋 묶음에서 파일을 읽는다. |
| `read_languages`, `read_save_directory`, `convert_local_time`, `take_user_changed` | 언어, 저장 폴더, 시간대, 사용자 바뀜. |

## 6. 화면 (OpenGL 컨텍스트나 그래픽 장치)

`create_screen` 은 그리는 데 쓸 것을 `PlatformGraphicSource` 로 돌려준다. 둘 가운데 하나다.

- `PlatformGraphicSource::OpenGl`: OpenGL 의 함수 찾개. 이름을 주면 주소를 돌려주는 함수이고, 없는 함수는 널을 준다. 엔진은 그래픽을 지을 때 한 번만 묻는다. 이 문서의 크레이트가 이것이다.
- `PlatformGraphicSource::Device`: 플랫폼이 지은 그래픽 장치. OpenGL 이 없는 기기에서 쓴다. 장치는 `GraphicsDevice` 트레이트를 구현한 것이고, 짓는 법과 약속은 [external-graphics-device.md](external-graphics-device.md) 에 있다. 화면은 장치가 프레임을 닫으며 넘기므로 `present_screen` 은 `Ok(())` 만 돌려주면 된다. 장치를 잃으면 엔진이 그것을 버리고 `create_screen` 을 다시 불러 새 장치를 받는다. 게임은 웹과 데스크탑에서처럼 `GraphicContextEvent` 의 `Lost` 와 `Restored` 를 듣는다. 아래에서 크기와 배율의 줄은 이쪽에도 같고, 컨텍스트와 0 번 프레임버퍼의 줄은 OpenGL 에만 해당한다.

지킬 것은 다음과 같다.

- 함수에서 돌아왔을 때 OpenGL 3.3 코어 이상의 컨텍스트가 이 스레드에 걸려 있어야 한다. 3.3 코어가 아니면 엔진이 오류를 남기고 `Engine::run` 이 `Err` 로 끝난다.
- 엔진은 0 번 프레임버퍼가 화면이라고 보고 그린다. 깊이 24 비트, 스텐실 8 비트가 있어야 한다.
- 0 번 프레임버퍼가 화면이 아닌 기기(화면이 따로 만든 프레임버퍼인 기기)는 함수 주소를 줄 때 `glBindFramebuffer`, `glGetIntegerv`, `glGetFramebufferAttachmentParameteriv` 셋만 감싸 0 번을 자기 프레임버퍼로 돌린다. `tests/externalplatform.rs` 의 `offscreenscreen` 모듈이 그 본보기다.
- `PlatformScreenRequest` 는 게임 설정이 바라는 화면이다. `preferred_width`, `preferred_height`, `sample_count`(멀티샘플 수, 0 이면 없음), `use_vertical_sync`(켜면 `present_screen` 이 기다린다)를 담는다. 기기가 정한 크기가 있으면 따르지 않아도 된다. 실제 크기는 `read_screen_state` 가 준다.
- `PlatformScreenState` 의 `scale_factor` 는 논리 좌표 1 이 차지하는 물리 픽셀이다. 텔레비전은 1 이다. 0 이하나 유한하지 않은 값은 1 로 본다. `safe_area_insets` 는 위, 오른쪽, 아래, 왼쪽 순서의 논리 좌표이고, `is_touch_first` 는 주된 손이 손가락인지다. (`Engine::is_coarse_pointer`)
- 크기나 배율이 바뀌면 `PlatformEvent::ScreenChanged` 를 낸다. 엔진이 `read_screen_state` 를 다시 읽고 씬의 `resize` 를 부른다.

## 7. 사건

`poll_events` 는 프레임마다 한 번 불린다. `event_list` 는 늘 빈 채로 오니, 지난 부름 뒤의 사건을 온 차례대로 넣는다. 기다리지 않는다. 좌표는 화면의 물리 픽셀이고 왼쪽 위가 원점이다.

| 사건 | 언제 내는가 | 엔진이 하는 일 |
|---|---|---|
| `ScreenChanged` | 크기, 배율, 세이프 에어리어가 바뀌었다 | 화면 상태를 다시 읽고 씬의 `resize` 를 부른다. |
| `VisibilityChanged { is_visible }` | 화면이 가려졌거나 다시 보인다 | `PageEvent::Hidden`, `Visible` 과 씬의 `on_page_visibility_restored`. 바뀔 때만 낸다. |
| `FocusChanged { is_focused }` | 입력 포커스를 받았거나 잃었다 | `PageEvent::Focused`, `Blurred`. 잃으면 누르던 입력을 뗀 것으로 넘긴다. |
| `SuspendRequested` | 운영체제가 멈추려 한다 | 11 절의 차례를 돈다. |
| `ExitRequested` | 끝내기를 바란다 | `Engine::exit_application` 과 같다. |
| `KeyChanged { code, is_pressed }` | 키를 눌렀거나 뗐다 | `code` 는 W3C `KeyboardEvent.code` 이름이다. (`"KeyA"`, `"Enter"`, `"ArrowLeft"`) |
| `MouseMoved { x, y }` | 마우스 커서가 옮겨졌다 | 위치만 바꾼다. 이동량은 따로 낸다. |
| `MouseDelta { x, y }` | 마우스 상대 이동량 | 물리 픽셀이고 오른쪽과 아래가 양수다. 엔진이 배율로 나눠 쌓는다. |
| `MouseButtonChanged { button, is_pressed }` | 마우스 단추 | 원본처럼 터치로도 넘어간다. |
| `MouseWheel { x, y }` | 휠 | 브라우저 `WheelEvent` 와 같은 방향의 값이다. |
| `TouchChanged { identifier, phase, x, y }` | 손가락 | `identifier` 는 닿아 있는 동안 같다. `phase` 는 `Started`, `Moved`, `Ended`, `Cancelled`. |

`PlatformEvent` 는 값이 늘 수 있는 열거(`#[non_exhaustive]`)다. 플랫폼은 사건을 만들어 넣기만 하고, 되받아 `match` 할 때는 나머지 갈래를 `_` 로 받는다.

## 8. 게임패드

`read_gamepad_list` 는 프레임마다 한 번 불린다. 지금 붙은 패드의 지금 상태만 준다. 연결과 해제는 엔진이 지난 목록과 견줘 안다.

- 돌려주는 목록의 번호가 패드의 자리다. 비어 있는 자리는 `None` 이다. 패드가 붙어 있는 동안 자리를 바꾸지 않는다.
- 패드 하나는 `Gamepad` 이다. `Gamepad::create(index, id)` 로 짓고 `buttons` 와 `axes` 를 채운다. 단추와 축은 W3C Standard Gamepad 의 차례(단추 17, 축 4)다.
- 축의 값은 -1.0 에서 1.0, 단추의 `value` 는 0.0 에서 1.0 이다.
- `vibrate_gamepads` 는 붙은 모든 패드에 진동을 건다. `duration_milliseconds` 가 0 이면 앞 진동을 멈춘다.

## 9. 소리

엔진이 소리를 섞고, 플랫폼은 받은 손잡이로 표본을 채우기만 한다.

1. 엔진이 소리를 처음 쓸 때 `start_audio(audio_renderer)` 를 부른다. 가려졌다 다시 보일 때도 소리를 깨우느라 부른다.
2. 플랫폼은 장치를 열고 장치의 표본율을 `audio_renderer.set_sample_rate(표본율)` 로 알린다. 이 함수가 돌아오기 전에 알려야 한다. 알리지 않으면 48000 으로 본다.
3. 소리 스레드에서 장치가 표본을 달라고 할 때마다 `audio_renderer.render_interleaved(output, channel_count)` 를 부른다. `output` 은 채널을 섞어 놓은 `f32` 표본이다. 이 함수는 기다리지 않고, 엔진이 잠깐 쥐고 있으면 조용한 소리를 채운다.
4. 루프가 끝나면 `shutdown` 앞에 `stop_audio` 가 한 번 불린다. 돌아온 뒤로는 `render_interleaved` 를 부르지 않는다.

`PlatformAudioRenderer` 는 복제할 수 있고 소리 스레드로 넘길 수 있다. 소리 스레드의 우선순위는 플랫폼이 정한다. `start_audio` 를 구현하지 않으면 `Err` 이 되고 게임은 소리 없이 돈다. 이미 소리를 내고 있는데 또 시작하면 엔진이 막는다.

## 10. 글꼴, 언어, 파일, 저장

### 글꼴

시스템 글꼴은 없다. 게임이 글꼴을 넣는다. `EngineConfiguration` 의 `default_font_bytes`(바이트), `default_font_paths`(애셋 소스를 지나 읽는 경로), 그리고 `FontAsset` 으로 올린 글꼴이다. 올리지 않은 이름의 글은 기본 글꼴로 그리고, 기본 글꼴이 없으면 가장 먼저 올린 글꼴로 그린다. 글꼴이 하나도 없으면 한 번 알리고 죽지 않는다.

### 언어

`read_language_tag_list` 가 준 차례가 엔진의 시스템 언어다. 읽을 때마다 불리니 무거운 일을 하지 않는다. 구현하지 않으면 빈 목록이고, 그러면 게임이 정한 기본 언어를 쓴다.

### 애셋 파일

그림, 글꼴, 글, 소리와 스트리밍 소리, 파일이 있는지 보기까지, 경로로 읽는 것은 모두 `get_asset_source` 가 준 `PlatformAssetSource` 를 지난다. 파일이 아닌 곳(기기의 묶음 파일, 메모리)에 든 애셋이면 `has_file`, `read_file`, `open_file` 셋을 모두 구현한다. 하나만 구현하면 나머지는 표준 라이브러리의 파일로 돈다. `open_file` 이 돌려주는 `PlatformAssetFile` 은 `Read`, `Seek`, `Send`, `Sync` 이고 길이를 알면 `get_byte_length` 로 준다. 소리 스트리밍 스레드도 부르니 `PlatformAssetSource` 는 여러 스레드에서 불려도 되게 짓는다.

### 저장

`LocalStorage` 는 `get_storage_directory` 의 폴더 바로 아래 `localstorage.json` 에 쓴다. 폴더가 없으면 만든다. 게임이 `LocalStorage::set_storage_directory` 로 폴더를 정했으면 그것이 먼저다. `None` 을 주면 메모리에만 두어 끝나면 사라지고, `LocalStorage::is_memory_fallback` 이 `true` 가 된다. 게임이 저장을 `Hidden` 안에서 끝내므로(11 절) 폴더는 쓸 수 있는 곳이어야 한다.

### 시각과 주소

`read_local_time(epoch_seconds)` 는 1970-01-01 0 시(협정 세계시)부터의 초를 받아 이 기기의 시간대로 본 `LocalTime` 을 준다. `None` 이면 협정 세계시로 본다. `open_url` 은 바깥 주소를 열 수 없는 기기에서 `false` 를 준다.

## 11. 멈춤과 이어 하기

운영체제가 게임을 멈추려 하면 플랫폼이 `SuspendRequested` 를 낸다. 엔진은 프레임 사이에서만 멈추고, 이 차례로 돈다.

1. 게임에 `PageEvent::Hidden` 을 알린다. 게임은 여기서 저장을 끝낸다. 이 뒤로는 프레임이 돌지 않는다.
2. 믹서를 멈춘다.
3. 플랫폼의 `complete_suspend` 를 부른다. 플랫폼은 멈춰도 된다고 운영체제에 알리고, 다시 돌게 된 뒤에 돌아온다. 이 사이 엔진은 그리기 함수를 부르지 않고, 소리 손잡이에는 조용한 소리를 채운다. 그러니 `complete_suspend` 에서 돌아올 때까지 GL 도 부르지 않는다.
4. 돌아오면 `PageEvent::Visible` 과 씬의 두 복원 함수(`on_page_visibility_restored`, `on_page_process_restored`)를 알리고, 화면 상태를 다시 읽는다. 멈춘 사이 바뀐 크기는 `ScreenChanged` 를 내지 않아도 된다.

멈춤과 이어 하기 사이에 화면 상태가 바뀔 수 있는 기기는 `read_screen_state` 가 늘 지금 값을 주게만 하면 된다.

## 12. 사용자 바뀜 (PlatformService)

기기에서 로그인한 사용자가 게임 밖에서 바뀌는 것(로그아웃, 다른 사용자로 바뀜)은 `ExternalPlatform` 이 아니라 `PlatformService` 가 알린다. `ExternalPlatform` 은 화면과 입력과 소리를 맡고, `PlatformService` 는 계정, 도전 과제, 클라우드 세이브를 맡는 따로 끼우는 트레이트다. 둘은 같은 크레이트에서 같이 구현해도 되고 나눠도 된다.

`PlatformService::take_user_changed` 가 `true` 를 주면 엔진이 게임에 `PageEvent::UserChanged` 를 알린다. 읽으면 지우는 꼴로 구현하고, 지금 사용자는 `get_signed_in_user` 가 준다. 위 5 절의 `MyPlatformService` 가 가장 작은 구현이다. 서비스를 끼우는 곳은 13 절이다.

## 13. 게임의 시작 파일

```rust
#[cfg(vanilla_external_platform)]
use vanilla::{install_external_platform, Color, Engine, EngineConfiguration, Graphic, Rect, Scene, SceneBase};

#[cfg(vanilla_external_platform)]
struct GameScene {
	scene_base: SceneBase,
}

#[cfg(vanilla_external_platform)]
impl Scene for GameScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	fn pre_draw(&mut self, graphic: &mut Graphic) {
		let view_manager = Engine::get_engine().unwrap().get_view_manager();
		let canvas_native_size = view_manager.get_canvas_native_size();
		view_manager.apply_canvas_native_rect(graphic);
		graphic.set_fill_color(Color::create(0.1, 0.2, 0.4, 1.0));
		graphic.draw_rect(Rect::create(0.0, 0.0, canvas_native_size.x, canvas_native_size.y));
	}
}

#[cfg(vanilla_external_platform)]
fn main() {
	// 1. Install the platform first, once, on this thread.
	install_external_platform(Box::new(my_platform::MyPlatform::new()));
	// 2. Create the engine. create_screen is called inside.
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.title = String::from("My Game");
	let engine = Engine::new(engine_configuration);
	// 3. Optional: install the service that owns accounts and achievements.
	if let Err(error) = engine.set_platform_service(Box::new(my_platform::MyPlatformService)) {
		eprintln!("{}", error);
	}
	// 4. Run the loop. A failure comes back as Err.
	if let Err(error) = engine.run(Box::new(GameScene { scene_base: SceneBase::new() })) {
		eprintln!("{}", error);
	}
}

#[cfg(not(vanilla_external_platform))]
fn main() {
	eprintln!("build with --cfg vanilla_external_platform");
}
```

- `install_external_platform` 은 `Engine::new` 보다 먼저, 같은 스레드에서 한 번 부른다. 앞에 끼운 것이 있으면 버린다. 끼우지 않고 `Engine::run` 을 부르면 `Err` 로 끝나고 까닭 글에 `install_external_platform` 이 있다.
- 플랫폼의 `get_asset_source` 는 이때 한 번 묻는다.
- `Engine::new` 안에서 `create_screen` 이 불린다. 못 만들면 엔진 기록에 까닭이 남고, `Engine::run` 이 한 번 더 부른다. 그때도 못 만들면 `run` 이 그 까닭으로 끝난다.
- 서비스는 `Engine::set_platform_service` 로 끼운다. 루프가 끝나면 엔진이 서비스를 뗀다.
- 이 cfg 를 켠 빌드에는 `install_external_platform` 이 있고 켜지 않은 빌드에는 없다. 데스크탑과 웹으로도 짓는 게임이면 시작 파일에서 `#[cfg(vanilla_external_platform)]` 로 갈라 둔다.

## 14. 확인하는 법

### 14.1 컴파일

작업 공간 뿌리에서 부른다. cfg 는 `.cargo/config.toml` 이 켠다.

```text
cargo check --workspace
```

두 크레이트 모두 오류가 0 이어야 한다. cfg 없이 부르면(`--config 'build.rustflags=[]'`) 플랫폼 크레이트는 그대로 컴파일되고 게임 크레이트는 시작 파일의 안내 줄만 남는다.

### 14.2 가짜 플랫폼 시험

엔진 저장소의 `tests/externalplatform.rs` 는 창 없이 도는 가짜 플랫폼으로 바깥 갈래를 확인한다. 맥의 창 없는 OpenGL 컨텍스트(CGL)를 화면으로 주고, 프레임마다 적어 둔 대본대로 사건을 낸다. 맥에서만 돌고, 그 밖의 운영체제와 cfg 를 켜지 않은 빌드에서는 빈 `main` 이다.

```text
cargo test --test externalplatform --config 'build.rustflags=["--cfg","vanilla_external_platform"]' --target-dir <따로 둔 폴더>
```

대본은 키, 마우스, 손가락, 휠, 포커스, 가려짐, 멈춤과 이어 하기, 화면 바뀜, 끝내기를 온 차례대로 게임에 닿게 하고, 두 번 돌려 기록과 화면이 바이트까지 같은지 본다. 게임패드, 소리, 글자, 언어, 파일과 저장, 멈춤, 최대 FPS 도 본다. 엔진은 프로세스에 하나라 시나리오마다 자기 자신을 자식 프로세스로 띄운다.

내 플랫폼에 같은 시험을 하려면 이 파일의 `FakePlatform` 자리에 내 플랫폼을 넣는다. `device.rs` 의 `open_screen`, `find_function`, `swap_buffers` 를 창 없는 컨텍스트로 바꾸고 `take_raw_event` 가 대본대로 사건을 주게 하면, 이 문서의 크레이트를 맥에서 그대로 돌릴 수 있다. 이 문서의 크레이트도 그렇게 바꿔 `Quit` 사건을 일곱 번째 부름에 주어 프레임 다섯 개를 그려 넘기고 오류 없이 끝나는 것을 확인했다.

### 14.3 엔진 저장소의 컴파일과 의존 검사

엔진 저장소에서 `tools/checkexternalplatform.sh` 를 돌린다. 네 가지를 본다. 앞의 둘이 이 갈래의 것이고, 셋째와 넷째는 엔진 밖의 크레이트가 그래픽 장치를 끼우는 두 길(데스크탑의 `install_graphics_device`, 이 갈래의 `PlatformGraphicSource::Device`)을 실제로 돌린다.

1. 바깥 cfg 로 윈도우 대상에서 컴파일된다. (`cargo check --target x86_64-pc-windows-msvc --no-default-features`, 윈도우 대상은 데스크탑 윈도우 코드가 딸려 오기 쉬워 표본으로 쓴다)
2. 바깥 cfg 의 의존 목록(`cargo tree`)에 winit, glutin, gilrs, cpal, arboard, sys-locale, objc2, windows 가 없다. 맥, 윈도우, 리눅스 세 대상에서 본다. cfg 를 주지 않은 맥에는 그 의존이 있어야 검사가 헛돌지 않은 것이다.

내 크레이트 쪽에서도 같은 의존이 새지 않는지 `cargo tree --workspace` 로 본다. 플랫폼 크레이트가 winit 같은 크레이트를 끌어오면 바깥 갈래를 쓰는 뜻이 없다.

## 15. 처음 붙이는 차례

한 번에 다 하지 않고 이 차례로 붙이면 어디서 막혔는지 바로 안다.

1. 작업 공간과 두 크레이트를 만들고 `device.rs` 를 빈 몸으로 둔 채 `cargo check --workspace` 를 통과시킨다. (이 문서의 크레이트를 그대로 받아 시작해도 된다)
2. `open_screen`, `find_function`, `swap_buffers` 를 채운다. 게임의 씬이 칠하는 한 가지 색이 화면에 나오면 6 절은 끝난 것이다.
3. `read_screen_size` 와 `ScreenChanged` 를 채운다. 크기가 바뀌어도 화면이 맞는지 본다.
4. `take_raw_event` 로 키와 끝내기를 넘긴다. 끝내기 사건으로 루프가 끝나는지 본다.
5. 입력을 하나씩 더한다. (마우스, 손가락, 게임패드)
6. 애셋 읽기와 저장 폴더를 채운다. 그림과 글꼴이 나오는지, 저장이 되는지 본다.
7. 소리를 채운다. 소리 스레드에서 기다리는 일이 없는지 본다.
8. 멈춤과 이어 하기를 채운다. 멈췄다 돌아와도 화면과 소리와 저장이 이어지는지 본다.
9. 사용자 바뀜과 언어, 시각을 채운다.

## 16. 흔한 증상과 까닭

| 증상 | 까닭 | 고치는 곳 |
|---|---|---|
| `Engine::run` 이 `Err` 로 끝나고 까닭에 `install_external_platform` 이 있다 | 플랫폼을 끼우지 않았거나 `Engine::new` 와 다른 스레드에서 끼웠다 | 시작 파일에서 `Engine::new` 앞, 같은 스레드에서 끼운다. |
| `install_external_platform` 이 없다는 컴파일 오류 | cfg `vanilla_external_platform` 을 켜지 않은 빌드다 | `.cargo/config.toml` 의 `rustflags` 를 본다. 대상 폴더를 지우고 다시 짓는다. |
| 오류 글에 "플랫폼 ... 이 화면을 만들지 못했다" | `create_screen` 이 `Err` 를 돌려줬다 | `Err` 의 까닭 글이 그대로 붙는다. 컨텍스트 만들기가 실패한 까닭을 본다. |
| "OpenGL 3.3 코어가 없다" | 걸어 둔 컨텍스트가 3.3 코어 미만이다 | `open_screen` 에서 3.3 코어 프로필을 청한다. OpenGL 이 없는 기기면 `PlatformGraphicSource::Device` 로 장치를 준다. |
| 화면이 검게 나오거나 한쪽 구석에만 나온다 | 0 번 프레임버퍼가 화면이 아니다 | 6 절의 함수 셋 감싸기, 또는 `read_screen_state` 의 크기가 실제 화면과 다르다. |
| 3D 물체의 앞뒤가 틀리거나 마스크가 듣지 않는다 | 화면에 깊이나 스텐실 버퍼가 없거나 모자란다 | 깊이 24 비트, 스텐실 8 비트로 만든다. |
| 게임이 늘 같은 크기로 그려진다 | 크기가 바뀌었는데 `ScreenChanged` 를 내지 않았다 | `poll_events` 에서 크기를 견줘 내거나 기기 사건에서 낸다. |
| 입력이 한 박자 늦다 | `poll_events` 가 기다리거나 사건을 쌓아 두었다 | 기다리지 않고 지금 쌓인 것을 모두 넣는다. |
| 키가 눌린 채로 남는다 | 포커스를 잃을 때 `FocusChanged { is_focused: false }` 를 내지 않았다 | 포커스를 잃으면 이 사건을 낸다. 엔진이 누르던 입력을 뗀다. |
| 소리가 안 난다 | `start_audio` 를 구현하지 않았거나 `Err` 를 돌려줬다 | `start_audio` 가 `Ok` 를 주는지 본다. |
| 소리의 높이나 빠르기가 틀리다 | 표본율을 `set_sample_rate` 로 알리지 않았다(48000 으로 본다) | 장치의 실제 표본율을 알린다. |
| 소리에 끊김이나 잡음이 낀다 | 소리 스레드에서 기다리는 일(파일, 잠금, 할당)을 한다 | 채우기 함수 안에서는 `render_interleaved` 만 부른다. |
| 글자가 나오지 않는다 | 게임이 글꼴을 넣지 않았다 | `default_font_bytes` 나 `FontAsset` 으로 글꼴을 넣는다. |
| 저장이 다음 실행에 남지 않는다 | `get_storage_directory` 가 `None` 이다 | `LocalStorage::is_memory_fallback` 이 `true` 인지 본다. 쓸 수 있는 폴더를 준다. |
| 멈춤에서 돌아와 게임이 죽는다 | `complete_suspend` 가 돌아오기 전에 GL 을 불렀다 | 그 사이에 GL 을 부르지 않는다. 돌아온 뒤 컨텍스트가 살아 있는지 본다. |
| 플랫폼의 함수 안에서 부른 엔진 함수(`Engine::read_local_time` 같은 것)가 기본값으로 답한다 | 엔진이 플랫폼을 빌려 쓰는 동안이라 플랫폼에 되묻는 함수는 기본값을 준다 | 플랫폼 함수 안에서 엔진을 부르지 않는다. 필요한 값은 플랫폼이 직접 읽는다. |
