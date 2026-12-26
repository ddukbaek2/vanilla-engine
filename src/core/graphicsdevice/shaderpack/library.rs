//==============================================================================
//! 구운 셰이더 찾기. (꾸러미 여럿과, 개발 중에 그 자리에서 굽기)
//! - GraphicsDevice::create_program 을 구현하는 백엔드가 하나를 들고, 받은 두 글로 옮긴 셰이더와 되비추기 자료를 찾는다. 뒤에 실은 꾸러미가 먼저다. (패치로 덮을 때)
//! - 꾸러미에 없으면 환경 변수 `VANILLA_SHADER_BAKER=<도구의 경로>` 가 가리키는 shaderbaker 를 불러 그 짝만 굽는다. 구운 것은 `VANILLA_SHADER_CACHE=<폴더>`(없으면 임시 폴더의 vanilla-shader-cache)에 남아 다음부터는 바로 읽는다.
//!   도구가 구운 것보다 새것이면 다시 굽는다. 출시하는 게임에는 두 환경 변수가 없으므로 꾸러미만 본다.
//!   도구가 부르는 프로그램(glslang, spirv-cross, DXIL 이면 dxc)은 PATH 에 있어야 하고, DXIL 의 정수 속성 변형은 vertexJoints 의 것만 생긴다. (--integer-attribute 는 꾸러미를 구울 때 준다)
//! - 출시하는 게임의 꾸러미가 있는 자리는 find_installed 가 정한다. (환경 변수 `VANILLA_SHADER_PACK=<파일>`, 실행 파일의 폴더, 맥 앱 묶음의 Resources, 지금 폴더)
//==============================================================================
use super::record::write_program_sources;
use super::{read_sha256, write_hash_text, write_pair_file_name, ShaderPack, ShaderPackPair, ShaderTarget, SourceHash};
use std::path::{Path, PathBuf};

/// 게임과 함께 싣는 꾸러미의 파일 이름.
const INSTALLED_PACK_NAME: &str = "shaders.shaderpack";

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
}

impl ShaderPackLibrary {
	//==============================================================================
	/// 생성. (꾸러미 없이, 그 자리에서 굽기는 환경 변수를 따른다)
	///
	/// # 인자
	/// - `target`: 찾을 표적.
	///
	/// # 돌려줌
	/// 빈 모음.
	//==============================================================================
	pub fn new(target: ShaderTarget) -> ShaderPackLibrary {
		let read_path = |name: &str| std::env::var_os(name).filter(|path| !path.is_empty()).map(PathBuf::from);
		ShaderPackLibrary::new_with_baker(target, read_path("VANILLA_SHADER_BAKER"), read_path("VANILLA_SHADER_CACHE").unwrap_or_else(|| std::env::temp_dir().join("vanilla-shader-cache")))
	}

	//==============================================================================
	/// 게임과 함께 실린 꾸러미를 찾아 생성. (백엔드가 창에 내는 장치를 지을 때 쓴다)
	/// - 환경 변수 `VANILLA_SHADER_PACK=<파일>` 이 있으면 그것만 본다. 없으면 `shaders.shaderpack` 을 실행 파일의 폴더, 맥 앱 묶음의 Resources, 지금 폴더의 차례로 찾아 처음 있는 것을 싣는다.
	/// - 하나도 없어도 그 자리에서 굽는 도구(`VANILLA_SHADER_BAKER`)가 있으면 빈 모음을 준다.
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
					"셰이더의 꾸러미가 없다. 찾은 자리: {}. OpenGL 로 VANILLA_SHADER_RECORD_PATH=<폴더> 를 주고 게임을 돌려 셰이더를 적은 뒤 tools/shaderbaker 로 {} 을 구워 실행 파일 옆에 둔다. (다른 자리면 VANILLA_SHADER_PACK=<파일>) 개발 중에는 VANILLA_SHADER_BAKER=<shaderbaker 의 경로> 를 주면 그 자리에서 굽는다.",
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
		ShaderPackLibrary { target, pack_list: Vec::new(), baker_path, cache_folder }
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
	/// 짝. (code_list 에는 이 모음의 표적 하나만 든다) 없고 구울 수도 없으면 이름과 해시와 할 일을 담은 까닭, 꾸러미가 깨졌거나 도구가 굽지 못했으면 그 까닭.
	//==============================================================================
	pub fn find(&self, label: &str, vertex_source: &str, fragment_source: &str) -> Result<ShaderPackPair, String> {
		let (vertex_hash, fragment_hash) = (read_sha256(vertex_source.as_bytes()), read_sha256(fragment_source.as_bytes()));
		for pack in self.pack_list.iter().rev() {
			if let Some(pair) = self.read_pack_pair(pack, &vertex_hash, &fragment_hash)? {
				return Ok(pair);
			}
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
	/// 꾸러미 하나에서 이 표적의 짝 읽기. (짝이 있어도 이 표적을 굽지 않았으면 None)
	//==============================================================================
	fn read_pack_pair(&self, pack: &ShaderPack, vertex_hash: &SourceHash, fragment_hash: &SourceHash) -> Result<Option<ShaderPackPair>, String> {
		let Some(entry) = pack.find(vertex_hash, fragment_hash) else {
			return Ok(None);
		};
		let Some(code) = pack.read_code(entry, self.target)? else {
			return Ok(None);
		};
		Ok(Some(ShaderPackPair { vertex_hash: *vertex_hash, fragment_hash: *fragment_hash, name: entry.name.clone(), reflection: pack.read_reflection(entry)?, code_list: vec![code] }))
	}

	//==============================================================================
	/// 도구를 불러 짝 하나 굽기. (글은 짝마다의 폴더에 쓰고, 굽지 못했으면 볼 수 있게 남긴다)
	//==============================================================================
	fn bake_pair(&self, baker_path: &Path, cache_path: &Path, label: &str, vertex_source: &str, fragment_source: &str) -> Result<(), String> {
		let source_folder = cache_path.with_extension("source");
		write_program_sources(&source_folder, label, vertex_source, fragment_source)?;
		let output = std::process::Command::new(baker_path).arg(&source_folder).arg("--output").arg(cache_path).args(["--target", self.target.get_name(), "--quiet"]).output().map_err(|error| format!("VANILLA_SHADER_BAKER 의 {} 을 부르지 못했다. ({})", baker_path.display(), error))?;
		if !output.status.success() {
			return Err(format!("프로그램 '{}' 을 굽지 못했다. (글은 {})\n{}{}", label, source_folder.display(), String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)));
		}
		let _ = std::fs::remove_dir_all(&source_folder);
		Ok(())
	}
}

//==============================================================================
/// 게임의 꾸러미가 있을 자리. (먼저 볼 것부터)
///
/// # 인자
/// - `executable_path`: 실행 파일. (모르면 None)
/// - `current_folder`: 지금 폴더. (모르면 None)
//==============================================================================
pub(super) fn list_installed_paths(executable_path: Option<&Path>, current_folder: Option<&Path>) -> Vec<PathBuf> {
	let executable_folder = executable_path.and_then(Path::parent);
	// 맥의 앱 묶음은 실행 파일이 Contents/MacOS 에, 자원이 Contents/Resources 에 있다.
	let resource_folder = executable_folder.filter(|folder| folder.ends_with("Contents/MacOS")).and_then(Path::parent).map(|folder| folder.join("Resources"));
	let mut path_list: Vec<PathBuf> = Vec::new();
	for folder in executable_folder.map(Path::to_path_buf).into_iter().chain(resource_folder).chain(current_folder.map(Path::to_path_buf)) {
		let path = folder.join(INSTALLED_PACK_NAME);
		if !path_list.contains(&path) {
			path_list.push(path);
		}
	}
	path_list
}

//==============================================================================
/// 파일이 다른 파일보다 새것인지. (없거나 시각을 모르면 거짓)
//==============================================================================
fn is_newer_file(path: &Path, base_path: &Path) -> bool {
	let read_time = |path: &Path| std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok();
	matches!((read_time(path), read_time(base_path)), (Some(time), Some(base_time)) if time >= base_time)
}
