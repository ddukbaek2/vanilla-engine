# Xbox PC

This chapter covers how a game released on the Microsoft Store and the Xbox app on Windows uses sign-in, achievements and cloud saves, and how to pack the game folder into a package. The functions the game code calls are the same as on other stores. Read "Platform services" in the "Storage" chapter first.

## What to prepare

| What to prepare | Where |
| --- | --- |
| Microsoft GDK | Download it from Microsoft and agree to the terms. Use the folder you installed it in, or the folder where you unpacked the NuGet packages (`Microsoft.GDK.Windows`, `Microsoft.GDK.Core`). It is not in the engine repository |
| Product registration details | The product settings in Partner Center. Values such as the package name, the publisher, the title ID and the service configuration ID (SCID) |
| Gaming Services | They must be installed on the Windows that runs the game |

The engine builds without the GDK. At run time it opens the DLL next to the game's executable by name, and if it is not there, only the service is unavailable and the game runs as it is. So the same executable can also be released on other stores.

## Plugging in the service

`GdkPlatformService` is a type that exists only on Windows. A game that is also built for other operating systems separates it with `#[cfg(windows)]`.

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

- `service_configuration_id` is the service configuration ID. It is used for the save folder and the achievements. If it is empty, those two end with `NotConfigured`.
- `is_xbox_service_enabled` is whether achievements are used. If it is off, the engine does not open the DLL of the Xbox service.

## Signing in and saving

After it is plugged in, the code does not depend on the platform. It tries to sign in with no screen, and if there is no default user, it shows the sign-in screen.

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

- The save storage comes after it has been synced with the cloud. Show a loading screen in the meantime.
- Achievements use `set_achievement_progress(achievement ID, progress)`. At a progress of 100 it is unlocked.
- When the user signs out on the device, `PageEvent::UserChanged` arrives.

## Packing the package

`vanilla-engine-gdkpackage` packs the game folder into a package (MSIXVC2) that you upload to the store. It does not build the game. First put the release build executable, the assets and the logo PNGs in one folder.

Copy the values from Partner Center into `gdk.json`. Logo paths are relative to the game folder.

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

- The tool writes `MicrosoftGame.config` in the game folder, finds the DLLs the game uses in the GDK folder and copies them, and then packs with `makepkg`. `makepkg` runs only on Windows, so on other operating systems the tool writes only up to the settings file and prints the command.
- The logo sizes are 100x100 for the store, 150x150, 44x44 and 480x480, and the splash screen is 1920x1080.
- The output folder gets the package (`.msixvc`) and the submission validation record (`Validator_*.xml`). To check on a development machine, install it with `wdapp install <package>`.
- `--msixvc1` packs in the older format, MSIXVC. For what goes to the store, give a key made with `makepkg genkey` through `--key`. `makepkg` warns that this format goes away in October 2027.

## The user model (AdvancedUserModel)

If you give `titleId` and `msaAppId` in `gdk.json`, the tool writes `AdvancedUserModel` as false in the settings file. It means that the signed in user does not change while the game runs.

- When the game starts, the operating system handles the sign-in, and when the user signs out, the game ends. The game does not need a screen to pick an account.
- Even so, finish saves at `PageEvent::Hidden` and whenever progress changes. Do not save everything at the moment it ends.

## Things to watch

- The one who makes the game copies the DLLs from their own GDK. Do not upload them to the engine repository or to the game's public repository.
- If the service configuration ID and the title ID differ from the registration details, sign-in and saves end with `NotConfigured`. The `code` of the error is the Windows HRESULT.
- Console devices are outside the scope of this chapter. For a device with no windowing library, see the "Attaching an External Platform" chapter.

## Related types

GdkPlatformService, GdkPlatformServiceOptions, PlatformService, PlatformServiceError, PlatformServiceErrorKind, PlatformSignInMode, PlatformUser, SaveGameManager, PageEvent
