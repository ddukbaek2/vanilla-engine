//==============================================================================
//! 로더와 인스턴스와 장치. (GPU 고르기, 있으면 쓰는 기능, 검사 층의 글)
//! - 로더(libvulkan, vulkan-1.dll)는 실행 중에 연다. 없으면 까닭을 주고 물러선다. 링크하지 않아 Vulkan 이 없는 기계에서도 실행 파일이 켜진다.
//! - 바닥은 Vulkan 1.1 이다. 그 뒤의 판에 든 것과 확장에는 기대지 않는다. 있으면 나은 것(GpuFeatures)은 장치에 묻고, 없을 때의 길을 따로 둔다.
//! - 창에 내는 장치는 인스턴스와 장치 사이에 그 창의 표면을 짓고, 그 표면에 넘길 수 있는 GPU 와 큐만 고른다. 창 없이 짓는 장치는 창에 드는 확장을 켜지 않는다.
//! - 장치와 여기서 나온 것은 여러 스레드가 나눠 쥔다(Arc). 마지막에 놓일 때 장치와 인스턴스를 버린다. 큐에 내는 것은 그리는 스레드만 한다.
//==============================================================================
use crate::format::FormatTable;
use crate::windowtarget::{WindowSurface, WindowTarget};
use ash::vk;
use std::ffi::{c_void, CStr, CString};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// 검사 층의 이름.
const VALIDATION_LAYER_NAME: &CStr = c"VK_LAYER_KHRONOS_validation";
/// 받는 Vulkan 의 가장 낮은 판.
const MINIMUM_API_VERSION: u32 = vk::API_VERSION_1_1;

//==============================================================================
/// 무엇을 하다 났는지와 함께 오류를 글로.
//==============================================================================
pub(crate) fn explain<T>(what: &str, result: Result<T, vk::Result>) -> Result<T, String> {
	result.map_err(|error| format!("Vulkan 장치: {} 에 실패했습니다. ({:?} {})", what, error.as_raw(), error))
}

/// 검사 층이 준 글의 수. (글은 표준 오류에 적는다)
#[derive(Default)]
struct MessageCount {
	count: AtomicU64,
}

/// 검사 층의 글을 받는 것.
struct DebugReporter {
	loader: ash::ext::debug_utils::Instance,
	messenger: vk::DebugUtilsMessengerEXT,
	/// 콜백이 읽는 자리. (움직이지 않게 상자에 둔다)
	message_count: Box<MessageCount>,
}

/// 이 GPU 에 있으면 쓰는 것. (모두 없어도 돈다)
#[derive(Clone, Copy, Debug)]
pub(crate) struct GpuFeatures {
	/// 색 판마다 섞기와 쓰는 채널을 달리할 수 있는지. (없으면 그런 파이프라인만 까닭을 준다)
	pub(crate) has_independent_blend: bool,
	/// 이방성의 가장 큰 값. (받지 않으면 None)
	pub(crate) maximum_anisotropy: Option<f32>,
	/// 16 비트 정수를 실수로 읽는 정점 형식을 받는지. (없으면 정수로 받는 변형의 셰이더로 그린다)
	pub(crate) has_scaled_attributes: bool,
	/// 3D 텍스처의 한 깊이를 2D 로 보고 그릴 수 있는지. (없으면 임시 판에 그려 옮긴다)
	pub(crate) has_volume_targets: bool,
	/// 선을 OpenGL 처럼 화소의 길로 그릴 수 있는지. (VK_EXT_line_rasterization, 없으면 폭이 1 인 네모로 덮는 GPU 에서 선의 끝 화소가 하나 다를 수 있다)
	pub(crate) has_bresenham_lines: bool,
	/// 파이프라인 하나에 동적 자리로 걸 수 있는 유니폼 블록의 수. (넘는 것은 자리까지 서술자에 적는다)
	pub(crate) maximum_dynamic_block_count: usize,
	/// GPU 시각의 눈금 하나의 나노초. (재지 못하는 큐면 None)
	pub(crate) timestamp_period: Option<f32>,
	/// 시각에서 뜻이 있는 비트.
	pub(crate) timestamp_mask: u64,
}

/// 장치와 큐. (여러 스레드가 나눠 쥔다)
pub(crate) struct Gpu {
	pub(crate) device: ash::Device,
	pub(crate) instance: ash::Instance,
	debug_reporter: Option<DebugReporter>,
	/// 물건에 이름을 붙이는 함수. (검사 층을 켰을 때만)
	debug_device: Option<ash::ext::debug_utils::Device>,
	pub(crate) physical_device: vk::PhysicalDevice,
	pub(crate) queue: vk::Queue,
	pub(crate) queue_family: u32,
	pub(crate) limits: vk::PhysicalDeviceLimits,
	pub(crate) memory_properties: vk::PhysicalDeviceMemoryProperties,
	pub(crate) features: GpuFeatures,
	pub(crate) formats: FormatTable,
	pub(crate) name: String,
	pub(crate) pipeline_cache: vk::PipelineCache,
	/// 로더. (장치와 인스턴스를 버린 뒤에 닫는다)
	pub(crate) entry: ash::Entry,
}

/// 쓸 수 있는 GPU 하나.
struct Candidate {
	physical_device: vk::PhysicalDevice,
	properties: vk::PhysicalDeviceProperties,
	name: String,
	queue_family: u32,
	timestamp_bit_count: u32,
}

/// 이 장치의 잘못이 아니라 적지도 세지도 않는 글. (Metal 위에서 도는 드라이버에서만 나온다)
/// - 앞의 둘: 검사 층은 시험 중인 확장(VK_KHR_portability_subset)을 모르고 지어져, 규격이 켜라고 한 확장과 구조체를 모른다고 적는다.
/// - 셋째: Metal 은 띠를 끊는 색인을 끄지 못한다. 엔진의 다른 장치도 그 색인으로 그리지 않는다.
/// - 넷째: MoltenVK 는 섞기를 끈 정수 판에도 섞는다고 적는다. (판을 여럿 건 파이프라인에서, 섞기를 끈 것을 적어 보고 확인했다) 정말 섞게 지었으면 검사 층이 따로 적는다.
const KNOWN_MESSAGE_LIST: [&str; 4] = ["unknown VkStructureType (1000163000)", "VK_KHR_portability_subset is not a known extension string", "Metal does not support disabling primitive restart", "VK_ERROR_FEATURE_NOT_PRESENT: Blending is enabled for attachment"];

//==============================================================================
/// 검사 층의 글을 표준 오류에 적고 세기.
//==============================================================================
unsafe extern "system" fn report_message(severity: vk::DebugUtilsMessageSeverityFlagsEXT, _kind: vk::DebugUtilsMessageTypeFlagsEXT, data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>, user_data: *mut c_void) -> vk::Bool32 {
	// SAFETY: 층이 부르는 동안 살아 있는 글과, 메신저보다 오래 사는 셈의 자리다.
	unsafe {
		if let (Some(data), Some(message_count)) = (data.as_ref(), user_data.cast::<MessageCount>().as_ref()) {
			let text = data.message_as_c_str().map_or_else(Default::default, CStr::to_string_lossy);
			if KNOWN_MESSAGE_LIST.iter().any(|known_text| text.contains(known_text)) {
				return vk::FALSE;
			}
			message_count.count.fetch_add(1, Ordering::Relaxed);
			eprintln!("Vulkan 검사 층: {} {}", if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) { "오류" } else { "경고" }, text);
		}
	}
	vk::FALSE
}

//==============================================================================
/// 로더 열기. (환경 변수 VANILLA_VULKAN_LIBRARY 가 있으면 그 파일, 없으면 운영체제가 찾는 이름)
//==============================================================================
fn open_loader() -> Result<ash::Entry, String> {
	let library_path = std::env::var_os("VANILLA_VULKAN_LIBRARY").filter(|path| !path.is_empty());
	// SAFETY: Vulkan 의 로더는 여는 것만으로 다른 것을 건드리지 않는다.
	let result = unsafe {
		match &library_path {
			Some(library_path) => ash::Entry::load_from(library_path),
			None => ash::Entry::load(),
		}
	};
	result.map_err(|error| format!("Vulkan 장치: Vulkan 로더를 열지 못했습니다. ({}) 그래픽 드라이버를 깔거나, 로더의 경로를 환경 변수 VANILLA_VULKAN_LIBRARY 로 줍니다.", error))
}

//==============================================================================
/// 이름 하나가 목록에 있는지.
//==============================================================================
fn has_name(name_list: &[&CStr], name: &CStr) -> bool {
	name_list.contains(&name)
}

//==============================================================================
/// 인스턴스 짓기.
///
/// # 인자
/// - `entry`: 로더.
/// - `debug_level`: 0 이면 검사 층을 끄고, 1 이면 켜고, 2 면 명령 사이의 차례까지 본다.
/// - `window_target`: 붙일 창. (없으면 창에 드는 확장을 켜지 않는다)
///
/// # 돌려줌
/// 인스턴스와, 검사 층을 켰는지.
//==============================================================================
fn create_instance(entry: &ash::Entry, debug_level: u32, window_target: Option<&WindowTarget>) -> Result<(ash::Instance, bool), String> {
	// SAFETY: 로더의 물음들이고, 받은 목록은 이 함수가 쥔다.
	unsafe {
		// 1.0 의 로더에는 판을 묻는 함수가 없다.
		let api_version = entry.try_enumerate_instance_version().ok().flatten().unwrap_or(vk::API_VERSION_1_0);
		if api_version < MINIMUM_API_VERSION {
			return Err(format!("Vulkan 장치: 로더가 Vulkan 1.1 을 받지 않습니다. (받는 것 {}.{}) 그래픽 드라이버를 새로 깝니다.", vk::api_version_major(api_version), vk::api_version_minor(api_version)));
		}
		let extension_list = explain("인스턴스의 확장 묻기", entry.enumerate_instance_extension_properties(None))?;
		let extension_name_list: Vec<&CStr> = extension_list.iter().filter_map(|extension| extension.extension_name_as_c_str().ok()).collect();
		let layer_list = if debug_level > 0 { explain("층 묻기", entry.enumerate_instance_layer_properties())? } else { Vec::new() };
		let has_layer = layer_list.iter().any(|layer| layer.layer_name_as_c_str() == Ok(VALIDATION_LAYER_NAME));
		if debug_level > 0 && !has_layer {
			eprintln!("Vulkan 장치: 검사 층({})이 없습니다. Vulkan SDK 를 깔거나 VK_LAYER_PATH 로 자리를 알려 줍니다.", VALIDATION_LAYER_NAME.to_string_lossy());
		}
		let layer_extension_list = if has_layer { explain("검사 층의 확장 묻기", entry.enumerate_instance_extension_properties(Some(VALIDATION_LAYER_NAME)))? } else { Vec::new() };
		let layer_extension_name_list: Vec<&CStr> = layer_extension_list.iter().filter_map(|extension| extension.extension_name_as_c_str().ok()).collect();
		let mut enabled_name_list: Vec<*const std::ffi::c_char> = Vec::new();
		let mut flags = vk::InstanceCreateFlags::empty();
		// 옮기는 층(맥의 MoltenVK)은 이 확장을 켜야 목록에 나온다.
		if has_name(&extension_name_list, ash::khr::portability_enumeration::NAME) {
			enabled_name_list.push(ash::khr::portability_enumeration::NAME.as_ptr());
			flags |= vk::InstanceCreateFlags::ENUMERATE_PORTABILITY_KHR;
		}
		if let Some(window_target) = window_target {
			for name in [ash::khr::surface::NAME, window_target.get_extension_name()] {
				if !has_name(&extension_name_list, name) {
					return Err(format!("Vulkan 장치: 로더와 드라이버가 이 창에 붙는 확장 {} 을 받지 않습니다.", name.to_string_lossy()));
				}
				enabled_name_list.push(name.as_ptr());
			}
		}
		let has_reporter = has_layer && (has_name(&extension_name_list, ash::ext::debug_utils::NAME) || has_name(&layer_extension_name_list, ash::ext::debug_utils::NAME));
		if has_reporter {
			enabled_name_list.push(ash::ext::debug_utils::NAME.as_ptr());
		}
		let has_layer_settings = has_layer && has_name(&layer_extension_name_list, ash::ext::layer_settings::NAME);
		if has_layer_settings {
			enabled_name_list.push(ash::ext::layer_settings::NAME.as_ptr());
		}
		let application_information = vk::ApplicationInfo::default().engine_name(c"vanilla-engine").api_version(MINIMUM_API_VERSION);
		let layer_name_list: &[*const std::ffi::c_char] = if has_layer { &[VALIDATION_LAYER_NAME.as_ptr()] } else { &[] };
		let is_synchronization_checked = vk::Bool32::from(debug_level > 1);
		let setting_list = [vk::LayerSettingEXT {
			p_layer_name: VALIDATION_LAYER_NAME.as_ptr(),
			p_setting_name: c"validate_sync".as_ptr(),
			ty: vk::LayerSettingTypeEXT::BOOL32,
			value_count: 1,
			p_values: (&raw const is_synchronization_checked).cast(),
			..Default::default()
		}];
		let mut layer_settings = vk::LayerSettingsCreateInfoEXT::default().settings(&setting_list);
		let mut information = vk::InstanceCreateInfo::default().application_info(&application_information).enabled_extension_names(&enabled_name_list).enabled_layer_names(layer_name_list).flags(flags);
		if has_layer_settings {
			information = information.push_next(&mut layer_settings);
		}
		Ok((explain("인스턴스 짓기", entry.create_instance(&information, None))?, has_reporter))
	}
}

//==============================================================================
/// 검사 층의 글을 받기 시작하기.
//==============================================================================
fn open_debug_reporter(entry: &ash::Entry, instance: &ash::Instance) -> Result<DebugReporter, String> {
	let loader = ash::ext::debug_utils::Instance::new(entry, instance);
	let message_count = Box::new(MessageCount::default());
	let information = vk::DebugUtilsMessengerCreateInfoEXT::default()
		.message_severity(vk::DebugUtilsMessageSeverityFlagsEXT::WARNING | vk::DebugUtilsMessageSeverityFlagsEXT::ERROR)
		.message_type(vk::DebugUtilsMessageTypeFlagsEXT::GENERAL | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE)
		.pfn_user_callback(Some(report_message))
		.user_data((&raw const *message_count).cast_mut().cast());
	// SAFETY: 셈의 자리는 상자 안이라 움직이지 않고, 메신저를 버린 뒤에 놓인다.
	let messenger = explain("검사 층의 글 받기", unsafe { loader.create_debug_utils_messenger(&information, None) })?;
	Ok(DebugReporter { loader, messenger, message_count })
}

//==============================================================================
/// 갈래마다의 차례. (작은 것부터 고른다)
//==============================================================================
fn read_kind_order(kind: vk::PhysicalDeviceType) -> u32 {
	match kind {
		vk::PhysicalDeviceType::DISCRETE_GPU => 0,
		vk::PhysicalDeviceType::INTEGRATED_GPU => 1,
		vk::PhysicalDeviceType::VIRTUAL_GPU => 2,
		vk::PhysicalDeviceType::CPU => 4,
		_ => 3,
	}
}

//==============================================================================
/// 쓸 GPU 고르기. (먼저 써 볼 것부터. 따로 단 GPU 가 먼저이고, 환경 변수 VANILLA_VULKAN_ADAPTER 를 주면 이름에 그 글이 든 것만 본다)
/// - CPU 로 흉내 내는 것(lavapipe)은 창에 붙일 때는 이름으로 고른 때만 쓴다. Vulkan 의 드라이버가 그것뿐인 기계에서 진짜 GPU 의 OpenGL 을 버리지 않고, 드라이버를 까는 동안 그것으로 되살아나지 않는다. 창 없이 지을 때는 그것 하나뿐이면 쓴다.
/// - 표면을 주면 그 창에 넘길 수 있는 것만 본다. 그리는 큐가 넘기기도 하는 것이라야 한다. (데스크탑의 드라이버는 모두 그렇다)
//==============================================================================
fn list_candidates(instance: &ash::Instance, surface: Option<&WindowSurface>) -> Result<Vec<Candidate>, String> {
	let wanted_name = std::env::var("VANILLA_VULKAN_ADAPTER").ok().filter(|name| !name.is_empty()).map(|name| name.to_lowercase());
	// SAFETY: 이 인스턴스의 물음들이다.
	unsafe {
		let device_list = explain("GPU 의 목록 받기", instance.enumerate_physical_devices())?;
		let is_single = device_list.len() == 1;
		let mut reason_list = Vec::new();
		let mut candidate_list = Vec::new();
		for physical_device in device_list {
			let properties = instance.get_physical_device_properties(physical_device);
			let name = properties.device_name_as_c_str().map_or_else(|_| String::from("?"), |name| name.to_string_lossy().into_owned());
			if wanted_name.as_ref().is_some_and(|wanted_name| !name.to_lowercase().contains(wanted_name)) {
				reason_list.push(format!("{} (VANILLA_VULKAN_ADAPTER 의 이름이 아니다)", name));
				continue;
			}
			if properties.device_type == vk::PhysicalDeviceType::CPU && wanted_name.is_none() && (surface.is_some() || !is_single) {
				reason_list.push(format!("{} (소프트웨어 GPU 라 쓰지 않는다. 쓰려면 VANILLA_VULKAN_ADAPTER 로 이름을 준다)", name));
				continue;
			}
			if properties.api_version < MINIMUM_API_VERSION {
				reason_list.push(format!("{} (Vulkan {}.{} 까지만 받는다)", name, vk::api_version_major(properties.api_version), vk::api_version_minor(properties.api_version)));
				continue;
			}
			let family_list = instance.get_physical_device_queue_family_properties(physical_device);
			let can_present = |queue_family: usize| surface.is_none_or(|surface| surface.supports_queue(physical_device, queue_family as u32));
			let Some((queue_family, family)) = family_list.iter().enumerate().find(|(queue_family, family)| family.queue_flags.contains(vk::QueueFlags::GRAPHICS) && can_present(*queue_family)) else {
				reason_list.push(format!("{} ({})", name, if surface.is_some() { "이 창에 넘길 수 있는 그리는 큐가 없다" } else { "그리는 큐가 없다" }));
				continue;
			};
			if surface.is_some() {
				let extension_list = instance.enumerate_device_extension_properties(physical_device).unwrap_or_default();
				if !extension_list.iter().any(|extension| extension.extension_name_as_c_str() == Ok(ash::khr::swapchain::NAME)) {
					reason_list.push(format!("{} (창에 넘기는 확장 VK_KHR_swapchain 이 없다)", name));
					continue;
				}
			}
			candidate_list.push(Candidate { physical_device, properties, name, queue_family: queue_family as u32, timestamp_bit_count: family.timestamp_valid_bits });
		}
		// 같은 갈래면 드라이버가 준 차례를 지킨다.
		candidate_list.sort_by_key(|candidate| read_kind_order(candidate.properties.device_type));
		if candidate_list.is_empty() {
			return Err(format!("Vulkan 장치: 이 기계에는 Vulkan 1.1 을 쓸 수 있는 GPU 가 없습니다. {}", reason_list.join(", ")));
		}
		Ok(candidate_list)
	}
}

//==============================================================================
/// 앞의 것부터 열어 처음 열린 것. (열지 못한 것은 까닭을 표준 오류에 적고 다음으로 넘어간다)
///
/// # 인자
/// - `candidate_list`: 써 볼 것들.
/// - `open`: 여는 함수.
///
/// # 돌려줌
/// 처음 열린 것. 하나도 열지 못했으면 마지막 것의 까닭.
//==============================================================================
fn open_first<C, T>(candidate_list: Vec<C>, mut open: impl FnMut(C) -> Result<T, String>) -> Result<T, String> {
	let mut last_error = String::new();
	for candidate in candidate_list {
		if !last_error.is_empty() {
			eprintln!("{} 다음 GPU 를 써 봅니다.", last_error);
		}
		match open(candidate) {
			Ok(opened) => {
				return Ok(opened);
			}
			Err(error) => {
				last_error = error;
			}
		}
	}
	Err(last_error)
}

impl Gpu {
	//==============================================================================
	/// 로더를 열고 GPU 를 골라 장치 짓기. (고른 GPU 에서 짓지 못하면 다음 것으로 짓는다)
	///
	/// # 인자
	/// - `window_target`: 붙일 창. (창 없이 지으면 None)
	///
	/// # 돌려줌
	/// 장치와, 창을 주었으면 그 표면. Vulkan 1.1 을 받는 GPU 가 없거나 창에 붙이지 못하면 까닭.
	//==============================================================================
	pub(crate) fn open(window_target: Option<WindowTarget>) -> Result<(Arc<Gpu>, Option<WindowSurface>), String> {
		let debug_level = std::env::var("VANILLA_VULKAN_DEBUG").ok().and_then(|value| value.parse::<u32>().ok()).unwrap_or(0);
		let entry = open_loader()?;
		let (instance, has_reporter) = create_instance(&entry, debug_level, window_target.as_ref())?;
		let surface = window_target.map(|window_target| WindowSurface::new(&entry, &instance, window_target)).transpose();
		let result = surface.and_then(|surface| open_first(list_candidates(&instance, surface.as_ref())?, |candidate| Gpu::create(&entry, &instance, has_reporter, surface.as_ref(), candidate)).map(|gpu| (gpu, surface)));
		match result {
			Ok((gpu, surface)) => {
				Ok((Arc::new(gpu), surface))
			}
			Err(error) => {
				// SAFETY: 인스턴스에서 나온 것은 모두 버렸다.
				unsafe {
					instance.destroy_instance(None);
				}
				Err(error)
			}
		}
	}

	//==============================================================================
	/// 고른 GPU 로 장치 짓기. (짓지 못하면 인스턴스는 부르는 쪽이 버린다)
	//==============================================================================
	fn create(entry: &ash::Entry, instance: &ash::Instance, has_reporter: bool, surface: Option<&WindowSurface>, candidate: Candidate) -> Result<Gpu, String> {
		let Candidate { physical_device, properties, name, queue_family, timestamp_bit_count } = candidate;
		let debug_reporter = if has_reporter { Some(open_debug_reporter(entry, instance)?) } else { None };
		// 있으면 나은 것을 모두 없다고 치는 시험. (이것으로도 같은 그림이 나와야 한다)
		let is_minimal = std::env::var("VANILLA_VULKAN_MINIMAL").is_ok_and(|value| value == "1");
		// SAFETY: 이 GPU 의 물음들이고, 이어 붙인 구조체는 부르는 동안 산다.
		let created = unsafe {
			let supported = instance.get_physical_device_features(physical_device);
			let extension_list = explain("장치의 확장 묻기", instance.enumerate_device_extension_properties(physical_device));
			extension_list.and_then(|extension_list| {
				let is_portable = extension_list.iter().any(|extension| extension.extension_name_as_c_str() == Ok(ash::khr::portability_subset::NAME));
				let mut portability = vk::PhysicalDevicePortabilitySubsetFeaturesKHR::default();
				if is_portable {
					let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut portability);
					instance.get_physical_device_features2(physical_device, &mut features);
				}
				portability.p_next = std::ptr::null_mut();
				let mut line_support = vk::PhysicalDeviceLineRasterizationFeaturesEXT::default();
				if !is_minimal && extension_list.iter().any(|extension| extension.extension_name_as_c_str() == Ok(ash::ext::line_rasterization::NAME)) {
					let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut line_support);
					instance.get_physical_device_features2(physical_device, &mut features);
				}
				let has_bresenham_lines = line_support.bresenham_lines == vk::TRUE;
				let mut line_features = vk::PhysicalDeviceLineRasterizationFeaturesEXT::default().bresenham_lines(true);
				let enabled = vk::PhysicalDeviceFeatures {
					// 버퍼 밖을 읽는 그리기가 다른 메모리를 읽지 않게 한다. (모든 GPU 가 받는다, Direct3D 와 WebGL 도 그렇게 지킨다)
					robust_buffer_access: vk::TRUE,
					independent_blend: supported.independent_blend,
					sampler_anisotropy: supported.sampler_anisotropy,
					large_points: supported.large_points,
					texture_compression_bc: supported.texture_compression_bc,
					texture_compression_etc2: supported.texture_compression_etc2,
					texture_compression_astc_ldr: supported.texture_compression_astc_ldr,
					..Default::default()
				};
				// 옮기는 층은 이 확장을 반드시 켜야 하고, 되는 것을 그대로 켠다.
				let portability_name = is_portable.then_some(ash::khr::portability_subset::NAME.as_ptr());
				let extension_name_list: Vec<*const std::ffi::c_char> = portability_name.into_iter().chain(surface.map(|_| ash::khr::swapchain::NAME.as_ptr())).chain(has_bresenham_lines.then_some(ash::ext::line_rasterization::NAME.as_ptr())).collect();
				let queue_list = [vk::DeviceQueueCreateInfo::default().queue_family_index(queue_family).queue_priorities(&[1.0])];
				let mut information = vk::DeviceCreateInfo::default().queue_create_infos(&queue_list).enabled_features(&enabled).enabled_extension_names(&extension_name_list);
				if is_portable {
					information = information.push_next(&mut portability);
				}
				if has_bresenham_lines {
					information = information.push_next(&mut line_features);
				}
				let device = explain(&format!("{} 로 장치 짓기", name), instance.create_device(physical_device, &information, None))?;
				Ok((device, supported, is_portable, portability.image_view2_d_on3_d_image == vk::TRUE, has_bresenham_lines))
			})
		};
		let destroy_reporter = |debug_reporter: &Option<DebugReporter>| {
			if let Some(reporter) = debug_reporter {
				// SAFETY: 막 지은 것을 한 번 버린다.
				unsafe {
					reporter.loader.destroy_debug_utils_messenger(reporter.messenger, None);
				}
			}
		};
		let (device, supported, is_portable, has_portable_volume_targets, has_bresenham_lines) = created.inspect_err(|_| destroy_reporter(&debug_reporter))?;
		// SAFETY: 이 장치의 것들이고, 큐는 장치와 함께 산다.
		let (queue, pipeline_cache) = unsafe { (device.get_device_queue(queue_family, 0), device.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None).unwrap_or(vk::PipelineCache::null())) };
		let limits = properties.limits;
		let features = GpuFeatures {
			has_independent_blend: supported.independent_blend == vk::TRUE,
			maximum_anisotropy: (supported.sampler_anisotropy == vk::TRUE).then_some(limits.max_sampler_anisotropy),
			has_scaled_attributes: !is_minimal && {
				// SAFETY: 이 GPU 의 물음이다.
				let format_properties = unsafe { instance.get_physical_device_format_properties(physical_device, vk::Format::R16G16B16A16_USCALED) };
				format_properties.buffer_features.contains(vk::FormatFeatureFlags::VERTEX_BUFFER)
			},
			has_volume_targets: !is_minimal && (!is_portable || has_portable_volume_targets),
			has_bresenham_lines,
			maximum_dynamic_block_count: if is_minimal { 1 } else { limits.max_descriptor_set_uniform_buffers_dynamic as usize },
			timestamp_period: (timestamp_bit_count > 0 && limits.timestamp_period > 0.0).then_some(limits.timestamp_period),
			timestamp_mask: if timestamp_bit_count >= 64 { u64::MAX } else { (1 << timestamp_bit_count) - 1 },
		};
		Ok(Gpu {
			debug_device: debug_reporter.is_some().then(|| ash::ext::debug_utils::Device::new(instance, &device)),
			// SAFETY: 이 GPU 의 물음이다.
			memory_properties: unsafe { instance.get_physical_device_memory_properties(physical_device) },
			formats: FormatTable::new(instance, physical_device),
			device,
			instance: instance.clone(),
			debug_reporter,
			physical_device,
			queue,
			queue_family,
			limits,
			features,
			name,
			pipeline_cache,
			entry: entry.clone(),
		})
	}

	//==============================================================================
	/// 검사 층이 준 글의 수. (켜지 않았으면 0)
	//==============================================================================
	pub(crate) fn read_message_count(&self) -> u64 {
		self.debug_reporter.as_ref().map_or(0, |reporter| reporter.message_count.count.load(Ordering::Relaxed))
	}

	//==============================================================================
	/// 물건에 이름 붙이기. (디버그 도구와 검사 층의 글에 보인다, 검사 층을 켰을 때만)
	//==============================================================================
	pub(crate) fn set_label<H: vk::Handle>(&self, handle: H, label: &str) {
		let Some(debug_device) = &self.debug_device else {
			return;
		};
		let label = CString::new(label.replace('\0', " ")).unwrap_or_default();
		// SAFETY: 살아 있는 물건이고 글은 부르는 동안만 읽힌다.
		unsafe {
			let _ = debug_device.set_debug_utils_object_name(&vk::DebugUtilsObjectNameInfoEXT::default().object_handle(handle).object_name(&label));
		}
	}
}

impl Drop for Gpu {
	//==============================================================================
	/// 버리기. (여기서 나온 것은 모두 먼저 버렸고 GPU 는 쉬고 있다)
	//==============================================================================
	fn drop(&mut self) {
		// SAFETY: 이 장치에서 나온 것은 모두 이것을 쥐고 있어 이미 버려졌다.
		unsafe {
			self.device.destroy_pipeline_cache(self.pipeline_cache, None);
			self.device.destroy_device(None);
			if let Some(reporter) = &self.debug_reporter {
				reporter.loader.destroy_debug_utils_messenger(reporter.messenger, None);
			}
			self.instance.destroy_instance(None);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 앞의 것을 열지 못하면 다음 것을 차례로 열어 보고, 열린 뒤의 것은 건드리지 않는다.
	//==============================================================================
	#[test]
	fn opens_the_next_gpu_after_a_failure() {
		let run = |usable_list: &[u32]| {
			let mut tried_list = Vec::new();
			let result = open_first(vec![0, 1, 2], |candidate| {
				tried_list.push(candidate);
				if usable_list.contains(&candidate) { Ok(candidate) } else { Err(format!("{} 번은 열지 못했습니다.", candidate)) }
			});
			(result, tried_list)
		};
		assert_eq!(run(&[0, 1, 2]), (Ok(0), vec![0]));
		assert_eq!(run(&[2]), (Ok(2), vec![0, 1, 2]));
		assert_eq!(run(&[]), (Err(String::from("2 번은 열지 못했습니다.")), vec![0, 1, 2]));
	}

	//==============================================================================
	/// 따로 단 GPU 가 먼저이고 소프트웨어 GPU 가 맨 뒤다.
	//==============================================================================
	#[test]
	fn discrete_gpus_come_first() {
		use vk::PhysicalDeviceType as Kind;
		let mut kind_list = vec![Kind::CPU, Kind::OTHER, Kind::VIRTUAL_GPU, Kind::INTEGRATED_GPU, Kind::DISCRETE_GPU];
		kind_list.sort_by_key(|kind| read_kind_order(*kind));
		assert!(kind_list == [Kind::DISCRETE_GPU, Kind::INTEGRATED_GPU, Kind::VIRTUAL_GPU, Kind::OTHER, Kind::CPU]);
	}
}
