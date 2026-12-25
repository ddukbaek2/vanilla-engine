//==============================================================================
//! 엑스박스 PC 꾸러미 짓기. (마이크로소프트 스토어와 엑스박스 앱에 올리는 MSIXVC2)
//! - 하는 일: 게임의 gdk.json 을 읽어 게임 폴더에 MicrosoftGame.config 를 쓰고, GDK 폴더에서 게임이 쓰는 DLL 을 찾아 옮긴 뒤 makepkg 로 묶는다.
//! - 게임 폴더에는 출시 빌드 실행 파일, 자산, 로고 그림이 이미 들어 있어야 한다. 이 도구는 게임을 빌드하지 않는다.
//! - GDK 는 이 저장소에 없다. 마이크로소프트에서 받은 것(설치한 폴더나 NuGet 의 Microsoft.GDK.Windows, Microsoft.GDK.Core 를 푼 폴더)을 --gdk 로 가리킨다. 폴더 꼴은 판마다 달라 파일 이름으로 찾는다.
//! - makepkg 는 윈도우에서만 돈다. 다른 운영체제에서는 설정 파일까지만 쓰고 명령을 찍는다.
//! - 사용:
//!   ```text
//!   cargo run -p vanilla-engine-gdkpackage -- <gdk.json> --content <게임 폴더> --gdk <GDK 폴더> [--gdk <GDK 폴더>] --out <낼 폴더> [--msixvc1 [--key <key.lekb>]]
//!   ```
//!   - --msixvc1: 앞 꼴인 MSIXVC 로 묶는다. (2027 년 10 월에 없어질 꼴이라고 makepkg 가 알린다)
//!   - --key: MSIXVC 를 스토어에 낼 때 쓰는 고정 열쇠. (makepkg genkey 로 짓는다. MSIXVC2 는 스토어가 암호화를 맡아 열쇠가 없다)
//! - gdk.json 의 칸은 PackageConfiguration 의 설명과 같다.
//==============================================================================
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// 게임 폴더에 쓰는 설정 파일의 이름. (GDK 가 정한 이름)
const CONFIGURATION_FILE_NAME: &str = "MicrosoftGame.config";
/// 낼 폴더에 쓰는 배치 파일의 이름. (어느 파일을 어느 덩이에 넣는지, makepkg genmap 이 짓는다)
const LAYOUT_FILE_NAME: &str = "layout.xml";
/// 게이밍 런타임의 DLL.
const RUNTIME_LIBRARY_NAMES: [&[&str]; 1] = [&["xgameruntime.thunks.dll"]];
/// 엑스박스 서비스의 DLL. (줄마다 새 이름부터, 앞 판 GDK 의 이름)
const SERVICE_LIBRARY_NAMES: [&[&str]; 3] = [
	&["Microsoft.Xbox.Services.C.Thunks.dll", "Microsoft.Xbox.Services.GDK.C.Thunks.dll"],
	&["libHttpClient.dll", "libHttpClient.GDK.dll"],
	&["XCurl.dll"],
];

//==============================================================================
/// 꾸러미 설정. (gdk.json, 없어도 되는 칸은 비워 둔다)
//==============================================================================
#[derive(Debug, Default, PartialEq)]
struct PackageConfiguration {
	/// identityName: 꾸러미 이름. (파트너 센터의 제품 ID 쪽에 있는 값)
	identity_name: String,
	/// publisher: 게시자. (CN= 으로 시작하는 값)
	publisher: String,
	/// version: 네 자리 판. (1.0.0.0)
	version: String,
	/// executable: 게임 폴더 기준 실행 파일.
	executable: String,
	/// displayName: 게임 이름.
	display_name: String,
	/// publisherDisplayName: 게시자 이름.
	publisher_display_name: String,
	/// description: 설명. (없으면 게임 이름)
	description: String,
	/// backgroundColor: 타일 바탕색. (없으면 #000000)
	background_color: String,
	/// storeLogo, square150x150Logo, square44x44Logo, square480x480Logo, splashScreenImage: 게임 폴더 기준 PNG.
	store_logo: String,
	square150_logo: String,
	square44_logo: String,
	square480_logo: String,
	splash_screen_image: String,
	/// titleId: 타이틀 번호 16 진수 여덟 자리. (엑스박스 서비스)
	title_id: Option<String>,
	/// msaAppId: 로그인에 쓰는 앱 번호. (엑스박스 서비스)
	msa_app_id: Option<String>,
	/// storeId: 스토어 번호 열두 자리.
	store_id: Option<String>,
	/// usesXboxServices: 엑스박스 서비스(도전 과제)를 쓰는지. (참이면 그 DLL 도 옮긴다)
	uses_xbox_services: bool,
}

//==============================================================================
/// 명령줄 인자.
//==============================================================================
#[derive(Debug, Default, PartialEq)]
struct PackageArguments {
	configuration_path: PathBuf,
	content_path: PathBuf,
	gdk_path_list: Vec<PathBuf>,
	output_path: PathBuf,
	/// 앞 꼴인 MSIXVC 로 묶는지. (아니면 MSIXVC2)
	is_msixvc1: bool,
	key_path: Option<PathBuf>,
}

//==============================================================================
/// 명령줄 인자 읽기.
//==============================================================================
fn parse_arguments(argument_list: &[String]) -> Result<PackageArguments, String> {
	let mut arguments = PackageArguments::default();
	let mut argument_iterator = argument_list.iter();
	while let Some(argument) = argument_iterator.next() {
		let mut read_path = || argument_iterator.next().map(PathBuf::from).ok_or_else(|| format!("{} 뒤에 경로가 없다", argument));
		match argument.as_str() {
			"--content" => {
				arguments.content_path = read_path()?;
			}
			"--gdk" => {
				arguments.gdk_path_list.push(read_path()?);
			}
			"--out" => {
				arguments.output_path = read_path()?;
			}
			"--key" => {
				arguments.key_path = Some(read_path()?);
			}
			"--msixvc1" => {
				arguments.is_msixvc1 = true;
			}
			_ if argument.starts_with("--") || !arguments.configuration_path.as_os_str().is_empty() => {
				return Err(format!("모르는 인자: {}", argument));
			}
			_ => {
				arguments.configuration_path = PathBuf::from(argument);
			}
		}
	}
	if arguments.configuration_path.as_os_str().is_empty() || arguments.content_path.as_os_str().is_empty() || arguments.output_path.as_os_str().is_empty() || arguments.gdk_path_list.is_empty() {
		return Err(String::from("쓰는 법: vanilla-engine-gdkpackage <gdk.json> --content <게임 폴더> --gdk <GDK 폴더> --out <낼 폴더> [--msixvc1 [--key <key.lekb>]]"));
	}
	if arguments.key_path.is_some() && !arguments.is_msixvc1 {
		return Err(String::from("--key 는 --msixvc1 과 같이 쓴다. (MSIXVC2 는 스토어가 암호화를 맡는다)"));
	}
	Ok(arguments)
}

//==============================================================================
/// gdk.json 읽기. (있어야 하는 칸이 없거나 모르는 칸이 있으면 그 이름을 알린다)
//==============================================================================
fn parse_configuration(text: &str) -> Result<PackageConfiguration, String> {
	let value: Value = serde_json::from_str(text).map_err(|error| format!("gdk.json 을 못 읽는다: {}", error))?;
	let Value::Object(field_map) = value else {
		return Err(String::from("gdk.json 의 맨 바깥은 객체여야 한다"));
	};
	let mut configuration = PackageConfiguration::default();
	for (field_name, field_value) in &field_map {
		if field_name == "usesXboxServices" {
			configuration.uses_xbox_services = field_value.as_bool().ok_or_else(|| format!("{} 는 true 나 false 여야 한다", field_name))?;
			continue;
		}
		let field_text = field_value.as_str().ok_or_else(|| format!("{} 는 글이어야 한다", field_name))?.to_string();
		match field_name.as_str() {
			"identityName" => configuration.identity_name = field_text,
			"publisher" => configuration.publisher = field_text,
			"version" => configuration.version = field_text,
			"executable" => configuration.executable = field_text,
			"displayName" => configuration.display_name = field_text,
			"publisherDisplayName" => configuration.publisher_display_name = field_text,
			"description" => configuration.description = field_text,
			"backgroundColor" => configuration.background_color = field_text,
			"storeLogo" => configuration.store_logo = field_text,
			"square150x150Logo" => configuration.square150_logo = field_text,
			"square44x44Logo" => configuration.square44_logo = field_text,
			"square480x480Logo" => configuration.square480_logo = field_text,
			"splashScreenImage" => configuration.splash_screen_image = field_text,
			"titleId" => configuration.title_id = Some(field_text),
			"msaAppId" => configuration.msa_app_id = Some(field_text),
			"storeId" => configuration.store_id = Some(field_text),
			_ => {
				return Err(format!("gdk.json 의 모르는 칸: {}", field_name));
			}
		}
	}
	let required_field_list = [
		("identityName", &configuration.identity_name),
		("publisher", &configuration.publisher),
		("version", &configuration.version),
		("executable", &configuration.executable),
		("displayName", &configuration.display_name),
		("publisherDisplayName", &configuration.publisher_display_name),
		("storeLogo", &configuration.store_logo),
		("square150x150Logo", &configuration.square150_logo),
		("square44x44Logo", &configuration.square44_logo),
		("square480x480Logo", &configuration.square480_logo),
		("splashScreenImage", &configuration.splash_screen_image),
	];
	for (field_name, field_text) in required_field_list {
		if field_text.is_empty() {
			return Err(format!("gdk.json 에 {} 가 없다", field_name));
		}
	}
	if configuration.uses_xbox_services && (configuration.title_id.is_none() || configuration.msa_app_id.is_none()) {
		return Err(String::from("usesXboxServices 면 titleId 와 msaAppId 가 있어야 한다"));
	}
	if configuration.description.is_empty() {
		configuration.description = configuration.display_name.clone();
	}
	if configuration.background_color.is_empty() {
		configuration.background_color = String::from("#000000");
	}
	Ok(configuration)
}

//==============================================================================
/// XML 에 넣을 글. (속성과 내용에 같이 쓴다)
//==============================================================================
fn escape_xml(text: &str) -> String {
	text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

//==============================================================================
/// MicrosoftGame.config 의 글. (러스트의 윈도우 실행 파일은 비주얼 C++ 런타임을 써서 VC14 를 의존으로 적는다)
//==============================================================================
fn create_configuration_text(configuration: &PackageConfiguration) -> String {
	let mut line_list = vec![
		String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>"),
		String::from("<Game configVersion=\"1\">"),
		format!("\t<Identity Name=\"{}\" Publisher=\"{}\" Version=\"{}\"/>", escape_xml(&configuration.identity_name), escape_xml(&configuration.publisher), escape_xml(&configuration.version)),
		String::from("\t<ExecutableList>"),
		format!("\t\t<Executable Name=\"{}\" Id=\"Game\" TargetDeviceFamily=\"PC\"/>", escape_xml(&configuration.executable)),
		String::from("\t</ExecutableList>"),
		format!(
			"\t<ShellVisuals DefaultDisplayName=\"{}\" PublisherDisplayName=\"{}\" Description=\"{}\" BackgroundColor=\"{}\" ForegroundText=\"light\" StoreLogo=\"{}\" Square150x150Logo=\"{}\" Square44x44Logo=\"{}\" Square480x480Logo=\"{}\" SplashScreenImage=\"{}\"/>",
			escape_xml(&configuration.display_name),
			escape_xml(&configuration.publisher_display_name),
			escape_xml(&configuration.description),
			escape_xml(&configuration.background_color),
			escape_xml(&configuration.store_logo),
			escape_xml(&configuration.square150_logo),
			escape_xml(&configuration.square44_logo),
			escape_xml(&configuration.square480_logo),
			escape_xml(&configuration.splash_screen_image)
		),
		String::from("\t<DesktopRegistration>"),
		String::from("\t\t<DependencyList>"),
		String::from("\t\t\t<KnownDependency Name=\"VC14\"/>"),
		String::from("\t\t</DependencyList>"),
		String::from("\t</DesktopRegistration>"),
	];
	for (element_name, element_text) in [("StoreId", &configuration.store_id), ("MSAAppId", &configuration.msa_app_id), ("TitleId", &configuration.title_id)] {
		if let Some(element_text) = element_text {
			line_list.push(format!("\t<{}>{}</{}>", element_name, escape_xml(element_text), element_name));
		}
	}
	// 로그인한 사용자가 도는 동안 바뀌지 않는 모형. (시작할 때 운영체제가 로그인을 맡고, 로그아웃하면 게임을 끝낸다)
	// 이 줄이 없으면 GDK 는 사용자가 바뀌는 모형으로 보고, 심사가 게임 안에 계정을 고르는 화면을 바란다. (XR-112) 타이틀 번호와 앱 번호가 있어야 쓸 수 있다.
	if configuration.title_id.is_some() && configuration.msa_app_id.is_some() {
		line_list.push(String::from("\t<AdvancedUserModel>false</AdvancedUserModel>"));
	}
	line_list.push(String::from("</Game>"));
	line_list.join("\n") + "\n"
}

//==============================================================================
/// 폴더 아래의 모든 파일. (이름 차례)
//==============================================================================
fn collect_files(directory: &Path, file_path_list: &mut Vec<PathBuf>) {
	let Ok(entry_list) = std::fs::read_dir(directory) else {
		return;
	};
	let mut path_list: Vec<PathBuf> = entry_list.flatten().map(|entry| entry.path()).collect();
	path_list.sort();
	for path in path_list {
		if path.is_dir() {
			collect_files(&path, file_path_list);
		}
		else {
			file_path_list.push(path);
		}
	}
}

//==============================================================================
/// GDK 파일 가운데 이름이 같은 것 찾기. (이름은 앞의 것부터, 대소문자를 가리지 않는다)
/// - 64 비트 인텔 것만 쓴다. 경로에 arm64, x86, debug 폴더가 든 것은 뺀다.
//==============================================================================
fn find_gdk_file<'a>(file_path_list: &'a [PathBuf], file_name_list: &[&str]) -> Option<&'a PathBuf> {
	file_name_list.iter().find_map(|file_name| {
		file_path_list.iter().find(|file_path| {
			let is_same_name = file_path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.eq_ignore_ascii_case(file_name));
			let is_other_build = file_path.parent().into_iter().flat_map(|parent| parent.components()).any(|component| {
				let folder_name = component.as_os_str().to_string_lossy().to_ascii_lowercase();
				folder_name == "arm64" || folder_name == "x86" || folder_name == "debug"
			});
			is_same_name && !is_other_build
		})
	})
}

//==============================================================================
/// makepkg 를 부를 인자. (차례대로 두 번: 배치 파일 짓기, 묶기)
/// - 배치 파일 없이 묶는 길도 문서에 있지만, 2026 년 10 월 GDK 의 makepkg 는 MSIXVC 에서 /f 를 꼭 달라고 한다.
//==============================================================================
fn create_packager_calls(arguments: &PackageArguments) -> [Vec<String>; 2] {
	let layout_path = arguments.output_path.join(LAYOUT_FILE_NAME).display().to_string();
	let content_path = arguments.content_path.display().to_string();
	let layout_argument_list = vec![String::from("genmap"), String::from("/f"), layout_path.clone(), String::from("/d"), content_path.clone()];
	let mut pack_argument_list = vec![String::from("pack")];
	if !arguments.is_msixvc1 {
		pack_argument_list.push(String::from("/msixvc2"));
	}
	pack_argument_list.extend([String::from("/f"), layout_path, String::from("/d"), content_path, String::from("/pc"), String::from("/pd"), arguments.output_path.display().to_string()]);
	if let Some(key_path) = &arguments.key_path {
		pack_argument_list.extend([String::from("/lk"), key_path.display().to_string()]);
	}
	[layout_argument_list, pack_argument_list]
}

//==============================================================================
/// 꾸러미 짓기.
//==============================================================================
fn run(argument_list: &[String]) -> Result<(), String> {
	let arguments = parse_arguments(argument_list)?;
	let configuration_text = std::fs::read_to_string(&arguments.configuration_path).map_err(|error| format!("{}: {}", arguments.configuration_path.display(), error))?;
	let configuration = parse_configuration(&configuration_text)?;

	// 게임 폴더에 있어야 하는 것.
	let content_file_list = [&configuration.executable, &configuration.store_logo, &configuration.square150_logo, &configuration.square44_logo, &configuration.square480_logo, &configuration.splash_screen_image];
	for content_file in content_file_list {
		if !arguments.content_path.join(content_file).is_file() {
			return Err(format!("게임 폴더에 {} 가 없다", content_file));
		}
	}

	// GDK 의 DLL 옮기기.
	let mut gdk_file_list = Vec::new();
	for gdk_path in &arguments.gdk_path_list {
		collect_files(gdk_path, &mut gdk_file_list);
	}
	let mut library_name_list = RUNTIME_LIBRARY_NAMES.to_vec();
	if configuration.uses_xbox_services {
		library_name_list.extend(SERVICE_LIBRARY_NAMES);
	}
	for library_names in library_name_list {
		let library_path = find_gdk_file(&gdk_file_list, library_names).ok_or_else(|| format!("GDK 폴더에서 {} 를 못 찾았다", library_names[0]))?;
		let target_path = arguments.content_path.join(library_path.file_name().unwrap_or_default());
		std::fs::copy(library_path, &target_path).map_err(|error| format!("{}: {}", target_path.display(), error))?;
		println!("옮김: {}", target_path.display());
	}

	// 설정 파일 쓰기.
	let configuration_path = arguments.content_path.join(CONFIGURATION_FILE_NAME);
	std::fs::write(&configuration_path, create_configuration_text(&configuration)).map_err(|error| format!("{}: {}", configuration_path.display(), error))?;
	println!("씀: {}", configuration_path.display());

	// 묶기.
	let packager_calls = create_packager_calls(&arguments);
	if !cfg!(target_os = "windows") {
		println!("makepkg 는 윈도우에서만 돈다. 윈도우에서 차례로 돌릴 명령:");
		for argument_list in &packager_calls {
			println!("makepkg {}", argument_list.join(" "));
		}
		return Ok(());
	}
	let packager_path = find_gdk_file(&gdk_file_list, &["makepkg.exe"]).ok_or_else(|| String::from("GDK 폴더에서 makepkg.exe 를 못 찾았다"))?;
	std::fs::create_dir_all(&arguments.output_path).map_err(|error| format!("{}: {}", arguments.output_path.display(), error))?;
	for argument_list in &packager_calls {
		let status = Command::new(packager_path).args(argument_list).status().map_err(|error| format!("{}: {}", packager_path.display(), error))?;
		if !status.success() {
			return Err(format!("makepkg {} 가 실패했다 ({})", argument_list[0], status));
		}
	}
	println!("묶음: {}", arguments.output_path.display());
	Ok(())
}

//==============================================================================
/// 시작.
//==============================================================================
fn main() -> ExitCode {
	let argument_list: Vec<String> = std::env::args().skip(1).collect();
	match run(&argument_list) {
		Ok(()) => {
			ExitCode::SUCCESS
		}
		Err(message) => {
			eprintln!("{}", message);
			ExitCode::FAILURE
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const CONFIGURATION_TEXT: &str = r##"{
		"identityName": "Vanillapunch.Sample", "publisher": "CN=Vanillapunch", "version": "1.0.0.0", "executable": "sample.exe",
		"displayName": "Punch & <Sample>", "publisherDisplayName": "vanillapunch",
		"storeLogo": "logo/store.png", "square150x150Logo": "logo/150.png", "square44x44Logo": "logo/44.png", "square480x480Logo": "logo/480.png", "splashScreenImage": "logo/splash.png",
		"titleId": "0123ABCD", "msaAppId": "000000004812AB34", "storeId": "9NBLGGH4R2R6", "usesXboxServices": true
	}"##;

	//==============================================================================
	/// 설정 파일의 글: 특수 글자를 바꾸고 번호 셋을 적는다.
	//==============================================================================
	#[test]
	fn configuration_text_has_identity_and_escapes() {
		let configuration = parse_configuration(CONFIGURATION_TEXT).unwrap();
		let text = create_configuration_text(&configuration);
		assert!(text.contains("<Identity Name=\"Vanillapunch.Sample\" Publisher=\"CN=Vanillapunch\" Version=\"1.0.0.0\"/>"));
		assert!(text.contains("DefaultDisplayName=\"Punch &amp; &lt;Sample&gt;\""));
		assert!(text.contains("BackgroundColor=\"#000000\""));
		assert!(text.contains("<TitleId>0123ABCD</TitleId>"));
		assert!(text.contains("<StoreId>9NBLGGH4R2R6</StoreId>"));
		assert!(text.contains("<AdvancedUserModel>false</AdvancedUserModel>"));
	}

	//==============================================================================
	/// 타이틀 번호와 앱 번호가 없는 꾸러미에는 사용자 모형을 적지 않는다. (번호 없이 적으면 GDK 가 거절한다)
	//==============================================================================
	#[test]
	fn configuration_text_without_numbers_has_no_user_model() {
		let text_without_numbers = CONFIGURATION_TEXT.replace("\"titleId\": \"0123ABCD\", \"msaAppId\": \"000000004812AB34\", ", "").replace("\"usesXboxServices\": true", "\"usesXboxServices\": false");
		let text = create_configuration_text(&parse_configuration(&text_without_numbers).unwrap());
		assert!(!text.contains("TitleId") && !text.contains("AdvancedUserModel"));
	}

	//==============================================================================
	/// 빠진 칸, 모르는 칸, 엑스박스 서비스에 있어야 하는 번호를 이름으로 알린다.
	//==============================================================================
	#[test]
	fn configuration_errors_name_the_field() {
		assert!(parse_configuration("{}").unwrap_err().contains("identityName"));
		assert!(parse_configuration("{\"identityname\": \"a\"}").unwrap_err().contains("identityname"));
		assert!(parse_configuration(&CONFIGURATION_TEXT.replace("\"titleId\": \"0123ABCD\", ", "")).unwrap_err().contains("titleId"));
	}

	//==============================================================================
	/// DLL 은 이름으로 찾고 다른 기계나 디버그 것은 고르지 않으며, 새 이름이 먼저다.
	//==============================================================================
	#[test]
	fn library_search_skips_other_builds() {
		let file_path_list: Vec<PathBuf> = ["gdk/bin/ARM64/xcurl.dll", "gdk/lib/x64/Debug/XCurl.dll", "gdk/bin/x64/XCurl.dll", "gdk/bin/x64/libHttpClient.GDK.dll", "gdk/z/x64/libHttpClient.dll"].iter().map(PathBuf::from).collect();
		assert_eq!(find_gdk_file(&file_path_list, &["XCurl.dll"]), Some(&PathBuf::from("gdk/bin/x64/XCurl.dll")));
		assert_eq!(find_gdk_file(&file_path_list, SERVICE_LIBRARY_NAMES[1]), Some(&PathBuf::from("gdk/z/x64/libHttpClient.dll")));
		assert_eq!(find_gdk_file(&file_path_list, &["makepkg.exe"]), None);
	}

	//==============================================================================
	/// 명령줄 인자와 makepkg 인자.
	//==============================================================================
	#[test]
	fn pack_arguments_follow_options() {
		let argument_list: Vec<String> = ["gdk.json", "--content", "game", "--gdk", "a", "--gdk", "b", "--out", "out"].iter().map(|argument| argument.to_string()).collect();
		let arguments = parse_arguments(&argument_list).unwrap();
		assert_eq!(arguments.gdk_path_list.len(), 2);
		let layout_path = Path::new("out").join("layout.xml").display().to_string();
		let [layout_argument_list, pack_argument_list] = create_packager_calls(&arguments);
		assert_eq!(layout_argument_list, ["genmap", "/f", layout_path.as_str(), "/d", "game"]);
		assert_eq!(pack_argument_list, ["pack", "/msixvc2", "/f", layout_path.as_str(), "/d", "game", "/pc", "/pd", "out"]);
		let key_argument_list: Vec<String> = argument_list.iter().cloned().chain([String::from("--key"), String::from("key.lekb")]).collect();
		assert!(parse_arguments(&key_argument_list).unwrap_err().contains("--msixvc1"));
		let old_argument_list: Vec<String> = key_argument_list.iter().cloned().chain([String::from("--msixvc1")]).collect();
		let [_, pack_argument_list] = create_packager_calls(&parse_arguments(&old_argument_list).unwrap());
		assert_eq!(pack_argument_list, ["pack", "/f", layout_path.as_str(), "/d", "game", "/pc", "/pd", "out", "/lk", "key.lekb"]);
		assert!(parse_arguments(&argument_list[..3]).is_err());
		assert!(parse_arguments(&[String::from("--other")]).is_err());
	}
}
