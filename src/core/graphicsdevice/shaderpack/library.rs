//==============================================================================
//! 구운 셰이더 찾기. (꾸러미 여럿과, 개발 중에 그 자리에서 굽기)
//! - GraphicsDevice::create_program 을 구현하는 백엔드가 하나를 들고, 받은 두 글로 옮긴 셰이더와 되비추기 자료를 찾는다. 뒤에 실은 꾸러미가 먼저다. (패치로 덮을 때)
//! - 꾸러미에 없으면 환경 변수 `VANILLA_SHADER_BAKER=<도구의 경로>` 가 가리키는 shaderbaker 를 불러 그 짝만 굽는다. 구운 것은 `VANILLA_SHADER_CACHE=<폴더>`(없으면 임시 폴더의 vanilla-shader-cache)에 남아 다음부터는 바로 읽는다.
//!   도구가 구운 것보다 새것이면 다시 굽는다. 출시하는 게임에는 두 환경 변수가 없으므로 꾸러미만 본다.
//!   환경 변수가 없어도 디버그 빌드는 PATH 에서 shaderbaker 를 찾아 쓴다. (`cargo install --path tools/shaderbaker` 로 깔아 둔 개발 기계, 부르는 프로그램까지 다 있을 때만) 출시 빌드는 PATH 를 보지 않는다.
//!   도구가 부르는 프로그램(glslang, spirv-cross, DXIL 이면 dxc)은 PATH 에 있어야 하고, DXIL 과 SPIR-V 의 정수 속성 변형은 vertexJoints 의 것만 생긴다. (--integer-attribute 는 꾸러미를 구울 때 준다)
//! - 백엔드는 장치를 지을 때 is_build_ahead 를 보고, 켜져 있으면 list_packed 의 짝을 뒤 스레드에서 모두 짓기 시작한다. 적은 실행이 짓지 않고 함께 적기만 한 것(품질이나 창의 크기가 바뀌면 쓰는 것)은 거기에 없고, 게임이 지을 때 짓는다. 게임은 set_build_ahead 로 끄고, 견줄 때는 환경 변수 `VANILLA_SHADER_BUILD_AHEAD=0` 으로 끈다.
//! - 출시하는 게임의 꾸러미가 있는 자리는 find_installed 가 정한다. (환경 변수 `VANILLA_SHADER_PACK=<파일>`, 실행 파일의 폴더, 맥 앱 묶음의 Resources, 지금 폴더) 폴더마다 실행 파일과 이름이 같은 꾸러미를 먼저 본다. 프로그램 여럿이 한 폴더에 있어도 저마다 제 것만 싣는다.
//==============================================================================
use super::record::write_program_sources;
use super::{read_sha256, run_with_time_limit, write_hash_text, write_pair_file_name, ShaderPack, ShaderPackPair, ShaderTarget, SourceHash, UNBUILT_USE};
use std::path::{Path, PathBuf};

/// 게임과 함께 싣는 꾸러미의 파일 이름.
const INSTALLED_PACK_NAME: &str = "shaders.shaderpack";
/// 도구가 짝 하나를 굽는 시간의 한도. (도구가 부르는 프로그램 하나의 한도인 2 분보다 길어, 서면 도구가 먼저 어느 프로그램인지 말한다)
const BAKE_TIME_LIMIT: std::time::Duration = std::time::Duration::from_secs(300);

//==============================================================================
/// 백엔드 하나가 쓰는 꾸러미의 모음.
///
/// # 예제
/// 꾸러미가 없으면 무엇을 해야 하는지 말한다
/// ```rust
/// use vanilla::graphicsdevice::shaderpack::{ShaderPackLibrary, ShaderTarget};
///
/// // No baker, so only the added packs are searched. (ShaderPackLibrary::new follows the environment variables)
/// let library = ShaderPackLibrary::new_with_baker(ShaderTarget::Dxil, None, std::env::temp_dir());
/// let error = library.find("water", "#version 300 es", "#version 300 es").unwrap_err();
/// assert!(error.contains("water") && error.contains("shaderbaker"));
/// ```
//==============================================================================
pub struct ShaderPackLibrary {
	target: ShaderTarget,
	pack_list: Vec<ShaderPack>,
	baker_path: Option<PathBuf>,
	cache_folder: PathBuf,
	is_build_ahead: bool,
}

impl ShaderPackLibrary {
	//==============================================================================
	/// 생성. (꾸러미 없이, 그 자리에서 굽기와 미리 짓기는 환경 변수를 따른다)
	///
	/// # 인자
	/// - `target`: 찾을 표적.
	///
	/// # 돌려줌
	/// 빈 모음.
	//==============================================================================
	pub fn new(target: ShaderTarget) -> ShaderPackLibrary {
		let read_path = |name: &str| std::env::var_os(name).filter(|path| !path.is_empty()).map(PathBuf::from);
		let mut library = ShaderPackLibrary::new_with_baker(target, read_path("VANILLA_SHADER_BAKER").or_else(|| find_development_baker(target)), read_path("VANILLA_SHADER_CACHE").unwrap_or_else(|| std::env::temp_dir().join("vanilla-shader-cache")));
		library.is_build_ahead = std::env::var("VANILLA_SHADER_BUILD_AHEAD").map_or(true, |value| value != "0");
		library
	}

	//==============================================================================
	/// 게임과 함께 실린 꾸러미를 찾아 생성. (백엔드가 창에 내는 장치를 지을 때 쓴다)
	/// - 환경 변수 `VANILLA_SHADER_PACK=<파일>` 이 있으면 그것만 본다. 없으면 `<실행 파일의 이름>.shaderpack` 과 `shaders.shaderpack` 을 실행 파일의 폴더, 맥 앱 묶음의 Resources, 지금 폴더의 차례로 찾아 처음 있는 것을 싣는다.
	/// - 하나도 없어도 그 자리에서 굽는 도구(`VANILLA_SHADER_BAKER`, 디버그 빌드면 PATH 의 shaderbaker 도)가 있으면 빈 모음을 준다.
	///
	/// # 인자
	/// - `target`: 찾을 표적.
	///
	/// # 돌려줌
	/// 모음. 꾸러미가 깨졌거나, 꾸러미도 도구도 없으면 찾은 자리와 할 일을 담은 까닭.
	//==============================================================================
	pub fn find_installed(target: ShaderTarget) -> Result<ShaderPackLibrary, String> {
		let mut library = ShaderPackLibrary::new(target);
		let candidate_list = match std::env::var_os("VANILLA_SHADER_PACK").filter(|path| !path.is_empty()) {
			Some(path) => {
				let path = PathBuf::from(path);
				if !path.is_file() {
					return Err(format!("VANILLA_SHADER_PACK 의 {} 이 없다.", path.display()));
				}
				vec![path]
			}
			None => {
				list_installed_paths(std::env::current_exe().ok().as_deref(), std::env::current_dir().ok().as_deref())
			}
		};
		library.add_first_pack(&candidate_list)?;
		Ok(library)
	}

	//==============================================================================
	/// 후보 가운데 처음 있는 꾸러미 싣기. (하나도 없는데 굽는 도구도 없으면 까닭)
	//==============================================================================
	pub(super) fn add_first_pack(&mut self, candidate_list: &[PathBuf]) -> Result<(), String> {
		match candidate_list.iter().find(|path| path.is_file()) {
			Some(path) => {
				self.add_pack(ShaderPack::open(path)?);
				Ok(())
			}
			None if self.baker_path.is_some() => {
				Ok(())
			}
			None => {
				let place_text = candidate_list.iter().map(|path| path.display().to_string()).collect::<Vec<String>>().join(", ");
				Err(format!(
					"셰이더의 꾸러미가 없다. 찾은 자리: {}. OpenGL 로 VANILLA_SHADER_RECORD_PATH=<폴더> 를 주고 게임을 돌려 셰이더를 적은 뒤 tools/shaderbaker 로 {} 을 구워 실행 파일 옆에 둔다. (다른 자리면 VANILLA_SHADER_PACK=<파일>) 개발 중에는 `cargo install --path tools/shaderbaker` 로 도구를 깔거나 VANILLA_SHADER_BAKER=<shaderbaker 의 경로> 를 주면 그 자리에서 굽는다.",
					place_text, INSTALLED_PACK_NAME
				))
			}
		}
	}

	//==============================================================================
	/// 도구와 폴더를 골라 생성.
	///
	/// # 인자
	/// - `target`: 찾을 표적.
	/// - `baker_path`: 굽는 도구. (None 이면 그 자리에서 굽지 않는다)
	/// - `cache_folder`: 그 자리에서 구운 것을 남길 폴더. (처음 구울 때 짓는다)
	///
	/// # 돌려줌
	/// 빈 모음.
	//==============================================================================
	pub fn new_with_baker(target: ShaderTarget, baker_path: Option<PathBuf>, cache_folder: PathBuf) -> ShaderPackLibrary {
		ShaderPackLibrary { target, pack_list: Vec::new(), baker_path, cache_folder, is_build_ahead: true }
	}

	//==============================================================================
	/// 꾸러미에 든 것을 장치를 지을 때부터 뒤에서 모두 미리 짓게 할지. (처음 값은 켬)
	/// - 켜면 첫 화면이 뜨는 사이에 뒤 스레드가 셰이더와 적힌 파이프라인을 짓는다. 게임이 쓰지 않을 것까지 짓는다. 끄면 게임이 프로그램을 지을 때 그것만 뒤에서 짓는다.
	/// - 셰이더가 아주 많은 게임이 메모리나 처음의 CPU 를 아낄 때 끈다. 엔진은 기기를 보고 바꾸지 않는다. 뒤에서 짓지 않는 백엔드는 보지 않는다.
	///
	/// # 인자
	/// - `is_build_ahead`: 미리 짓게 하려면 true.
	//==============================================================================
	pub fn set_build_ahead(&mut self, is_build_ahead: bool) {
		self.is_build_ahead = is_build_ahead;
	}

	//==============================================================================
	/// 꾸러미에 든 것을 장치를 지을 때부터 모두 미리 짓는지. (백엔드가 묻는다)
	///
	/// # 돌려줌
	/// set_build_ahead 로 정한 값.
	//==============================================================================
	pub fn is_build_ahead(&self) -> bool {
		self.is_build_ahead
	}

	//==============================================================================
	/// 꾸러미 싣기. (뒤에 실은 것을 먼저 본다)
	///
	/// # 인자
	/// - `pack`: 꾸러미.
	//==============================================================================
	pub fn add_pack(&mut self, pack: ShaderPack) {
		self.pack_list.push(pack);
	}

	//==============================================================================
	/// 두 글로 짝 찾기. (그 자리에서 구우면 끝날 때까지 기다린다)
	///
	/// # 인자
	/// - `label`: 프로그램의 이름. (오류 글에 쓴다)
	/// - `vertex_source`: 정점 셰이더의 글. (GLSL ES 3.00 그대로)
	/// - `fragment_source`: 조각 셰이더의 글.
	///
	/// # 돌려줌
	/// 짝. (code_list 에는 이 모음의 표적 하나만 든다, MSL 이면 metallib 가 있을 때 그것도) 없고 구울 수도 없으면 이름과 해시와 할 일을 담은 까닭, 꾸러미가 깨졌거나 도구가 굽지 못했으면 그 까닭.
	//==============================================================================
	pub fn find(&self, label: &str, vertex_source: &str, fragment_source: &str) -> Result<ShaderPackPair, String> {
		let (vertex_hash, fragment_hash) = (read_sha256(vertex_source.as_bytes()), read_sha256(fragment_source.as_bytes()));
		if let Some(pair) = self.find_packed(&vertex_hash, &fragment_hash)? {
			return Ok(pair);
		}
		let Some(baker_path) = &self.baker_path else {
			return Err(format!(
				"프로그램 '{}' 의 구운 셰이더({})가 꾸러미에 없다. 정점 {}, 조각 {}. OpenGL 로 VANILLA_SHADER_RECORD_PATH=<폴더> 를 주고 게임을 돌려 적은 뒤 tools/shaderbaker 로 꾸러미를 다시 굽는다. 개발 중에는 VANILLA_SHADER_BAKER=<shaderbaker 의 경로> 를 주면 그 자리에서 굽는다.",
				label, self.target.get_name(), write_hash_text(&vertex_hash), write_hash_text(&fragment_hash)
			));
		};
		let cache_path = self.cache_folder.join(format!("{}.{}.shaderpack", write_pair_file_name(&vertex_hash, &fragment_hash), self.target.get_name()));
		if is_newer_file(&cache_path, baker_path) {
			// 깨졌거나 옛 판이면 다시 굽는다.
			if let Ok(Some(pair)) = ShaderPack::open(&cache_path).and_then(|pack| self.read_pack_pair(&pack, &vertex_hash, &fragment_hash)) {
				return Ok(pair);
			}
		}
		self.bake_pair(baker_path, &cache_path, label, vertex_source, fragment_source)?;
		self.read_pack_pair(&ShaderPack::open(&cache_path)?, &vertex_hash, &fragment_hash)?.ok_or_else(|| format!("{} 이 프로그램 '{}' 을 굽고도 {} 에 담지 않았다.", baker_path.display(), label, cache_path.display()))
	}

	//==============================================================================
	/// 꾸러미에 든 짝을 해시로 찾기. (그 자리에서 굽지 않는다)
	///
	/// # 인자
	/// - `vertex_hash`: 정점 글의 해시.
	/// - `fragment_hash`: 조각 글의 해시.
	///
	/// # 돌려줌
	/// 짝. (code_list 는 find 와 같다) 어느 꾸러미에도 이 표적이 없으면 None, 깨졌으면 까닭.
	//==============================================================================
	pub fn find_packed(&self, vertex_hash: &SourceHash, fragment_hash: &SourceHash) -> Result<Option<ShaderPackPair>, String> {
		for pack in self.pack_list.iter().rev() {
			if let Some(pair) = self.read_pack_pair(pack, vertex_hash, fragment_hash)? {
				return Ok(Some(pair));
			}
		}
		Ok(None)
	}

	//==============================================================================
	/// 꾸러미들에 든 짝의 목록. (게임이 프로그램을 짓기 전에 백엔드가 모두 미리 지을 때 쓴다)
	///
	/// # 돌려줌
	/// 이 모음의 표적이 든 짝마다의 정점과 조각 글의 해시. (적을 때 먼저 쓰인 것이 앞이고, 파이프라인이 적히지 않은 것이 뒤다. 이 차례로 지으면 첫 화면에 쓰는 것이 먼저 끝난다)
	///
	/// # 예제
	/// 뒤 스레드에서 지을 짝 모두 읽기
	/// ```rust
	/// use vanilla::graphicsdevice::shaderpack::{ShaderPackLibrary, ShaderPackPair};
	///
	/// fn read_all(library: &ShaderPackLibrary) -> Result<Vec<ShaderPackPair>, String> {
	/// 	let mut pair_list = Vec::new();
	/// 	for [vertex_hash, fragment_hash] in library.list_packed() {
	/// 		pair_list.extend(library.find_packed(&vertex_hash, &fragment_hash)?);
	/// 	}
	/// 	Ok(pair_list)
	/// }
	/// ```
	//==============================================================================
	pub fn list_packed(&self) -> Vec<[SourceHash; 2]> {
		// 뒤에 실은 꾸러미가 앞의 것을 덮는다. (쓰인 차례도 덮은 쪽을 본다)
		let mut pair_table = std::collections::BTreeMap::new();
		for entry in self.pack_list.iter().flat_map(ShaderPack::list_entries).filter(|entry| entry.target_list.contains(&self.target)) {
			pair_table.insert([entry.vertex_hash, entry.fragment_hash], entry.first_use);
		}
		let mut pair_list: Vec<([SourceHash; 2], u32)> = pair_table.into_iter().filter(|(_, first_use)| *first_use != UNBUILT_USE).collect();
		pair_list.sort_by_key(|(_, first_use)| *first_use);
		pair_list.into_iter().map(|(hashes, _)| hashes).collect()
	}

	//==============================================================================
	/// 꾸러미 하나에서 이 표적의 짝 읽기. (짝이 있어도 이 표적을 굽지 않았으면 None)
	//==============================================================================
	fn read_pack_pair(&self, pack: &ShaderPack, vertex_hash: &SourceHash, fragment_hash: &SourceHash) -> Result<Option<ShaderPackPair>, String> {
		let Some(entry) = pack.find(vertex_hash, fragment_hash) else {
			return Ok(None);
		};
		let Some(code) = pack.read_code(entry, self.target)? else {
			return Ok(None);
		};
		let mut code_list = vec![code];
		if self.target == ShaderTarget::Msl {
			code_list.extend(pack.read_code(entry, ShaderTarget::Metallib)?);
		}
		Ok(Some(ShaderPackPair { vertex_hash: *vertex_hash, fragment_hash: *fragment_hash, name: entry.name.clone(), reflection: pack.read_reflection(entry)?, pipelines: pack.read_pipelines(entry)?, first_use: entry.first_use, code_list }))
	}

	//==============================================================================
	/// 도구를 불러 짝 하나 굽기. (글은 부를 때마다 다른 폴더에 쓰고, 굽지 못했으면 볼 수 있게 짝마다의 폴더 하나로 남긴다)
	//==============================================================================
	fn bake_pair(&self, baker_path: &Path, cache_path: &Path, label: &str, vertex_source: &str, fragment_source: &str) -> Result<(), String> {
		// 장치 둘이나 함께 켠 게임 둘이 같은 짝을 같은 때 구우면, 먼저 끝난 쪽이 다른 쪽이 읽을 글을 지우지 않게 한다.
		static BAKE_COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
		let bake_index = BAKE_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
		let mut source_folder = cache_path.with_extension(format!("{}.{}.source", std::process::id(), bake_index));
		write_program_sources(&source_folder, label, vertex_source, fragment_source)?;
		let mut command = std::process::Command::new(baker_path);
		command.arg(&source_folder).arg("--output").arg(cache_path).args(["--target", self.target.get_name(), "--quiet"]);
		let output = run_with_time_limit(&mut command, BAKE_TIME_LIMIT).map_err(|error| format!("VANILLA_SHADER_BAKER 의 {} 을 부르지 못했다. ({})", baker_path.display(), error))?;
		if !output.status.success() {
			let kept_folder = cache_path.with_extension("source");
			let _ = std::fs::remove_dir_all(&kept_folder);
			if std::fs::rename(&source_folder, &kept_folder).is_ok() {
				source_folder = kept_folder;
			}
			return Err(format!("프로그램 '{}' 을 굽지 못했다. (글은 {})\n{}{}", label, source_folder.display(), String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)));
		}
		let _ = std::fs::remove_dir_all(&source_folder);
		Ok(())
	}
}

//==============================================================================
/// 게임의 꾸러미가 있을 자리. (먼저 볼 것부터, 폴더마다 실행 파일과 이름이 같은 것이 먼저다)
///
/// # 인자
/// - `executable_path`: 실행 파일. (모르면 None)
/// - `current_folder`: 지금 폴더. (모르면 None)
//==============================================================================
pub(super) fn list_installed_paths(executable_path: Option<&Path>, current_folder: Option<&Path>) -> Vec<PathBuf> {
	let executable_folder = executable_path.and_then(Path::parent);
	// 맥의 앱 묶음은 실행 파일이 Contents/MacOS 에, 자원이 Contents/Resources 에 있다.
	let resource_folder = executable_folder.filter(|folder| folder.ends_with("Contents/MacOS")).and_then(Path::parent).map(|folder| folder.join("Resources"));
	// 윈도우의 .exe 만 뗀다. (다른 기계에서는 점이 든 이름도 이름이다)
	let own_name = executable_path.and_then(|path| if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe")) { path.file_stem() } else { path.file_name() }).map(|name| {
		let mut name = name.to_os_string();
		name.push(".shaderpack");
		PathBuf::from(name)
	});
	let mut path_list: Vec<PathBuf> = Vec::new();
	for folder in executable_folder.map(Path::to_path_buf).into_iter().chain(resource_folder).chain(current_folder.map(Path::to_path_buf)) {
		for name in own_name.as_deref().into_iter().chain([Path::new(INSTALLED_PACK_NAME)]) {
			let path = folder.join(name);
			if !path_list.contains(&path) {
				path_list.push(path);
			}
		}
	}
	path_list
}

//==============================================================================
/// 개발 기계에 깔아 둔 굽는 도구. (디버그 빌드에서만, 도구가 부르는 프로그램까지 모두 PATH 에 있을 때)
/// - 하나라도 없으면 꾸러미도 도구도 없는 것으로 친다. 그러면 게임은 OpenGL 로 돌고, 셰이더마다 굽기에 실패하지 않는다.
//==============================================================================
fn find_development_baker(target: ShaderTarget) -> Option<PathBuf> {
	if !cfg!(debug_assertions) {
		return None;
	}
	let search_path = std::env::var_os("PATH")?;
	find_baker_in(&std::env::split_paths(&search_path).collect::<Vec<PathBuf>>(), target)
}

//==============================================================================
/// 폴더들에서 굽는 도구 찾기.
///
/// # 인자
/// - `folder_list`: 볼 폴더. (먼저 볼 것부터)
/// - `target`: 구울 표적.
//==============================================================================
pub(super) fn find_baker_in(folder_list: &[PathBuf], target: ShaderTarget) -> Option<PathBuf> {
	let find_program = |name: &str| folder_list.iter().map(|folder| folder.join(format!("{}{}", name, std::env::consts::EXE_SUFFIX))).find(|path| path.is_file());
	let baker_path = find_program("shaderbaker")?;
	find_program("glslang").or_else(|| find_program("glslangValidator"))?;
	find_program("spirv-cross")?;
	if target == ShaderTarget::Dxil {
		find_program("dxc")?;
	}
	Some(baker_path)
}

//==============================================================================
/// 파일이 다른 파일보다 새것인지. (없거나 시각을 모르면 거짓)
//==============================================================================
fn is_newer_file(path: &Path, base_path: &Path) -> bool {
	let read_time = |path: &Path| std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok();
	matches!((read_time(path), read_time(base_path)), (Some(time), Some(base_time)) if time >= base_time)
}
