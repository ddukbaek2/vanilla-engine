# 엑스박스 PC

윈도우의 마이크로소프트 스토어와 엑스박스 앱에 내는 게임이 로그인, 도전 과제, 클라우드 세이브를 쓰는 법과, 게임 폴더를 꾸러미로 묶는 법을 봅니다. 게임 코드가 부르는 함수는 다른 출시처와 같습니다. "저장" 장의 "플랫폼 서비스" 를 먼저 봅니다.

## 준비할 것

| 준비할 것 | 어디에서 |
| --- | --- |
| Microsoft GDK | 마이크로소프트에서 받아 약관에 동의합니다. 설치한 폴더나 NuGet 꾸러미(`Microsoft.GDK.Windows`, `Microsoft.GDK.Core`)를 푼 폴더를 씁니다. 엔진 저장소에는 없습니다 |
| 제품 등록 정보 | 파트너 센터의 제품 설정. 꾸러미 이름, 게시자, 타이틀 번호, 서비스 구성 번호(SCID) 같은 값입니다 |
| 게이밍 서비스 | 게임을 돌릴 윈도우에 깔려 있어야 합니다 |

엔진은 GDK 없이 빌드됩니다. 실행할 때 게임 실행 파일 옆의 DLL 을 이름으로 열고, 없으면 서비스를 못 쓸 뿐 게임은 그대로 돕니다. 그래서 같은 실행 파일을 다른 출시처에도 낼 수 있습니다.

## 서비스 끼우기

`GdkPlatformService` 는 윈도우에만 있는 타입입니다. 다른 운영체제로도 짓는 게임은 `#[cfg(windows)]` 로 가릅니다.

```rust,ignore
use vanilla::{Engine, GdkPlatformService, GdkPlatformServiceOptions};

fn attach_platform_service(engine: &Engine) {
	let options = GdkPlatformServiceOptions {
		service_configuration_id: String::from("00000000-0000-0000-0000-000000000000"),
		is_xbox_service_enabled: true,
	};
	// Without the DLLs or the gaming services this is an Err, and the game runs without the service.
	if let Err(error) = engine.set_platform_service(Box::new(GdkPlatformService::new(options))) {
		println!("{}", error);
	}
}
```

- `service_configuration_id` 는 서비스 구성 번호입니다. 세이브 폴더와 도전 과제에 씁니다. 비면 그 둘은 `NotConfigured` 로 끝납니다.
- `is_xbox_service_enabled` 는 도전 과제를 쓰는지입니다. 끄면 엑스박스 서비스의 DLL 을 열지 않습니다.

## 로그인하고 저장하기

끼운 뒤에는 플랫폼을 가리지 않는 코드입니다. 화면 없이 로그인해 보고, 기본 사용자가 없으면 로그인 화면을 띄웁니다.

```rust,no_run
use std::cell::RefCell;
use std::rc::Rc;
use vanilla::{Engine, PlatformServiceErrorKind, PlatformSignInMode, SaveGameManager};

fn start_sign_in(engine: &Engine, save_game_manager: Rc<RefCell<SaveGameManager>>) {
	engine.spawn_task(move |mut engine_context| async move {
		for sign_in_mode in [PlatformSignInMode::Silent, PlatformSignInMode::AllowUi] {
			let Some(sign_in) = engine_context.with(|engine| engine.with_platform_service(|service| service.sign_in(sign_in_mode))) else {
				return;
			};
			match sign_in.await {
				Ok(user) => {
					println!("{}", user.display_name);
					break;
				}
				Err(error) if error.kind == PlatformServiceErrorKind::NotSignedIn && sign_in_mode == PlatformSignInMode::Silent => {}
				Err(error) => {
					println!("{}", error);
					return;
				}
			}
		}
		let Some(save_storage) = engine_context.with(|engine| engine.with_platform_service(|service| service.request_save_storage())) else {
			return;
		};
		if let Ok(save_storage) = save_storage.await {
			save_game_manager.borrow_mut().set_storage(save_storage);
		}
	});
}
```

- 세이브 저장소는 클라우드와 맞춘 뒤에 옵니다. 그동안 불러오기 화면을 보입니다.
- 도전 과제는 `set_achievement_progress(도전 과제 번호, 진행도)` 입니다. 진행도 100 이면 풀립니다.
- 기기에서 사용자가 로그아웃하면 `PageEvent::UserChanged` 가 옵니다.

## 꾸러미 묶기

`vanilla-engine-gdkpackage` 가 게임 폴더를 스토어에 올리는 꾸러미(MSIXVC2)로 묶습니다. 게임을 빌드하지는 않습니다. 출시 빌드 실행 파일, 자산, 로고 PNG 를 한 폴더에 먼저 둡니다.

파트너 센터의 값을 `gdk.json` 에 옮겨 적습니다. 로고 경로는 게임 폴더 기준입니다.

```json
{
	"identityName": "Company.Game", "publisher": "CN=...", "version": "1.0.0.0", "executable": "game.exe",
	"displayName": "Game", "publisherDisplayName": "Company", "description": "Game", "backgroundColor": "#000000",
	"storeLogo": "logo/store.png", "square150x150Logo": "logo/150.png", "square44x44Logo": "logo/44.png", "square480x480Logo": "logo/480.png", "splashScreenImage": "logo/splash.png",
	"usesXboxServices": true, "titleId": "0123ABCD", "msaAppId": "0000000000000000", "storeId": "9NXXXXXXXXXX"
}
```

```bash
cargo run -p vanilla-engine-gdkpackage -- gdk.json --content dist/mygame --gdk C:\GDK --out dist/package
```

- 도구가 게임 폴더에 `MicrosoftGame.config` 를 쓰고, GDK 폴더에서 게임이 쓰는 DLL 을 찾아 옮긴 뒤 `makepkg` 로 묶습니다. `makepkg` 는 윈도우에서만 돌아서, 다른 운영체제에서는 설정 파일까지만 쓰고 명령을 찍습니다.
- 로고 크기는 스토어 100x100, 150x150, 44x44, 480x480 이고 시작 화면은 1920x1080 입니다.
- 낼 폴더에 꾸러미(`.msixvc`)와 제출 검사 기록(`Validator_*.xml`)이 나옵니다. 개발 기계에는 `wdapp install <꾸러미>` 로 깔아 확인합니다.
- `--msixvc1` 은 앞 꼴인 MSIXVC 로 묶습니다. 스토어에 낼 것은 `makepkg genkey` 로 지은 열쇠를 `--key` 로 줍니다. `makepkg` 는 이 꼴이 2027 년 10 월에 없어진다고 알립니다.

## 사용자 모형 (AdvancedUserModel)

`gdk.json` 에 `titleId` 와 `msaAppId` 를 주면 도구가 설정 파일에 `AdvancedUserModel` 을 거짓으로 적습니다. 로그인한 사용자가 게임이 도는 동안 바뀌지 않는다는 뜻입니다.

- 게임을 시작할 때 운영체제가 로그인을 맡고, 사용자가 로그아웃하면 게임을 끝냅니다. 게임 안에 계정을 고르는 화면이 없어도 됩니다.
- 그래도 세이브는 `PageEvent::Hidden` 이나 진행이 바뀔 때마다 끝내 둡니다. 끝나는 순간에 몰아서 저장하지 않습니다.

## 주의할 점

- DLL 은 게임을 만드는 쪽이 자기 GDK 에서 옮깁니다. 엔진 저장소나 게임의 공개 저장소에 올리지 않습니다.
- 서비스 구성 번호와 타이틀 번호가 등록 정보와 다르면 로그인이나 세이브가 `NotConfigured` 로 끝납니다. 오류의 `code` 는 윈도우의 HRESULT 입니다.
- 콘솔 기기는 이 장의 범위가 아닙니다. 창 라이브러리가 없는 기기는 "바깥 플랫폼 붙이기" 장을 봅니다.

## 관련 타입

GdkPlatformService, GdkPlatformServiceOptions, PlatformService, PlatformServiceError, PlatformServiceErrorKind, PlatformSignInMode, PlatformUser, SaveGameManager, PageEvent
